# GPU package: window features (pkgs/gpu/src/vx_window.h, window.vx)

Setters (`set_cursor_locked/visible/icon`, `set_fullscreen`) return false from C -> `WindowError.Unsupported`.
The C struct holds the requested state; platforms reapply it on focus. macOS is a stub (TODO in the header):
needs a Mac to implement and test.

Gotchas found by live testing:
- Event queue: `vx_window_poll` drops only the events the previous poll returned. Win32 sends WM_SIZE
  synchronously inside SetWindowPos (between polls); clearing the queue at poll start lost `Resized`.
- X11 + XInput2: while grabbed, every XI_RawMotion arrives twice (same time/serial/values); one copy of each
  pair is dropped.
- X11: dlclose(libXi) only after XCloseDisplay (libXi registers a close hook; otherwise segfault on exit).
- X11: XkbSetDetectableAutoRepeat so repeats are presses only; clear `keys[]` on focus loss. FocusIn/Out with
  mode NotifyGrab/Ungrab are ignored.
- Wayland: key repeat is client side (repeat_info + monotonic clock in poll). Lock = pointer-constraints
  (persistent) + relative-pointer (unaccelerated values); cursor = cursor-shape-v1 (no wl_cursor theme
  fallback, so hide/icons are Unsupported without it). Protocol tables are hand written.
- `WindowDesc` flags are `fixed_size`, `borderless`, `transparent`, `high_dpi` (zero = the usual window; the
  design's `resizable`/`decorated` were inverted so that `WindowDesc {..}` literals keep working). Linux only.
  - X11: `WM_NORMAL_HINTS` min = max (removed around fullscreen, or WMs refuse it), `_MOTIF_WM_HINTS`, a
    32-bit visual window, `scale_factor` from `Xft.dpi` (`fb_scale` stays 1). Titles need `_NET_WM_NAME`
    (`XStoreName` is Latin-1).
  - Wayland: without `zxdg_decoration_manager_v1` set to server side, KWin draws **no** decorations (GNOME
    never does). Opaque windows must set an opaque region, or alpha < 1 shows the desktop (GL especially).
    `high_dpi` = integer `wl_output.scale` + `set_buffer_scale`; `fb_scale` multiplies `size()`.
- Text and modifiers: `vx_xkb` dlopens libxkbcommon. Wayland: keymap fd -> state; modifiers by name
  (`Shift`, `Control`, `Mod1`, `Mod4`) mapped to X11 state bits; repeats also emit `CharInput`. X11:
  `XLookupString` keysym. Both feed an xkb compose table chosen from `LC_ALL/LC_CTYPE/LANG` (no `setlocale`,
  so no XIM / IME). No text with Ctrl or Super held; control characters are dropped.
- `vx_window_wait` = poll + `poll(2)` on the display fd (bounded by the next Wayland key repeat);
  `POLLHUP` closes the window. Headless returns at once. macOS naps 5 ms.
- Transparency also needs `SurfaceConfig.transparent`: Vulkan picks a non-opaque `compositeAlpha`; OpenGL
  tries EGL configs until one accepts the window's visual (exactly 8 bits per channel first: EGL sorts 10-bit
  configs first, which shifted colours). A failed EGL window surface is now an error, not a silent success.

## Testing live without touching the desktop
`dbus-run-session kwin_wayland --virtual --xwayland --socket <name> --exit-with-session <script>` with
KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 gives a private compositor. Inject real input with a small libwayland
client for `org_kde_kwin_fake_input` (v4: pointer_motion=1, button=2, pointer_motion_absolute=9,
keyboard_key=10; it drives XWayland clients too). The app must present frames or its Wayland window never
maps. Check cursor images on X11 with XFixesGetCursorImage, Wayland with WAYLAND_DEBUG=client.
The default virtual output ignores `kwin_wayland --scale`; set it inside the session with
`kscreen-doctor output.1.scale.2` (it persists in `XDG_CONFIG_HOME`: use a fresh one). `spectacle -b -n -f
-o x.png` takes screenshots there. A `us(intl)` layout (`XKB_DEFAULT_VARIANT=intl`) gives dead keys.

Win32 runs under wine with DISPLAY unset (winewayland driver). Wine's x11 driver got no injected pointer
input at all; use a fresh `wineserver -k` between compositor sessions.

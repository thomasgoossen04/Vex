# Windows, events, and input

Before we draw anything to the screen, we need an OS window and a loop that keeps the application
alive while responding to keyboard and mouse input. `gpu.window` handles Wayland and X11 on Linux,
Win32 on Windows, Cocoa on macOS, and a built-in **headless** mode for automated tests.

On macOS, `win.size()` and mouse coordinates are in physical (Retina) pixels and
`win.scale_factor()` is `1.0`, the same as on Windows, so `win.size()` is always the right
swapchain size. Cmd+Q and Cmd+W close the window.

## Opening a window

The quickest way to open a resizable, decorated window is `window.open`:

```vex ignore
mut window.Window win = window.open("My Engine", 1280, 720).expect("window failed");
defer win.destroy();
```

To start fullscreen or headless, pass a `WindowDesc` to `window.create(...)`, or call
`window.open_headless(w, h)` in tests. VSync is chosen on the swapchain instead, with
`SurfaceConfig.present_mode` (`PresentMode.Fifo`, the default, is VSync).

A `WindowDesc` also has these flags. Left out, you get the usual window. They work on Linux; Windows
and macOS ignore them for now:

| Flag | Effect |
|------|--------|
| `fixed_size` | The user cannot resize the window. |
| `borderless` | No title bar or borders (GNOME's Wayland compositor never draws any). |
| `transparent` | The desktop shows through where your premultiplied alpha is below 1. Also set `SurfaceConfig.transparent`. |
| `high_dpi` | Full resolution on scaled desktops: create and resize the swapchain with `win.framebuffer_size()`. `MouseMove` and `Resized` stay in the units of `win.size()`. |

```vex
module main;

import std.core.*;
import gpu.window;

int main() {
    mut window.Window win = window.open_headless(800, 600).expect("window failed");
    defer win.destroy();

    window.Extent2D sz = win.size();
    assert_eq(sz.width, 800 as u32);
    assert_eq(sz.height, 600 as u32);
    return 0;
}
```

## Cursor, mouse look and fullscreen

For a first-person camera, **lock** the cursor and **hide** it. While locked the cursor stays in
place and `MouseMove.dx`/`dy` carry raw, unaccelerated mouse motion, so you can turn forever. The
lock is released while the window is unfocused and taken again afterwards.

Each setter returns a `Status`, because not every platform can do everything. Decide what your game
does without the feature instead of assuming it worked:

```vex
module main;

import std.core.*;
import std.log;
import gpu.window;

void start_mouse_look(mut window.Window* win) {
    if (win.set_cursor_locked(true).is_err()) {
        log.warn("mouse look is not available here");
        return;
    }
    if (win.set_cursor_visible(false).is_err()) log.warn("the cursor stays visible");
}

int main() {
    mut window.Window win = window.open_headless(640, 480).expect("window failed");
    defer win.destroy();

    start_mouse_look(&mut win);
    assert(win.is_cursor_locked());

    win.set_fullscreen(true).expect("fullscreen");           // borderless, on the current monitor
    win.set_cursor_icon(window.CursorIcon.Crosshair).expect("cursor icon");
    return 0;
}
```

`set_fullscreen` takes effect asynchronously: handle `Event.Resized` and resize the swapchain, as
for any other resize. Held keys arrive as further `KeyDown` events with `repeat: true`; ignore those
for one-shot actions such as jumping.

| Platform | Cursor lock | Hide / icons | Fullscreen | Key repeat flag |
|----------|-------------|--------------|------------|-----------------|
| Linux, Wayland | needs pointer-constraints and relative-pointer | needs cursor-shape | yes | yes |
| Linux, X11 | needs XInput2 (`libXi`) | yes | yes | yes |
| Windows | yes | yes | yes | yes |
| macOS | not yet | not yet | not yet | not yet (always `false`) |

An unsupported setter returns `WindowError.Unsupported`. Headless windows accept every setter and
only record the state.

## Typing text

`KeyDown` tells you which key went down, for controls. For text, use `Event.CharInput`: it carries
the Unicode code point the user typed, following their keyboard layout, Shift, AltGr, dead keys and
key repeat. Control keys such as Enter or Backspace produce no `CharInput`, and neither do shortcuts
with Ctrl or the Super key. On Linux this uses `libxkbcommon`, loaded at run time. Input methods
for languages such as Chinese or Japanese are not supported there yet.

## The game loop and polling events

Unlike a command-line program that runs once and exits, a graphical application runs a **frame loop**
(typically 60 to 144 times per second):

1. **Poll events** from the OS (window close, resize, key presses, mouse movement).
2. **Update** your simulation or camera using elapsed time (`dt`).
3. **Render** a frame on the GPU and present it to the window.

`win.poll_events()` returns a zero-allocation `@view` slice of `Event` values received since the
previous frame. A tool that only redraws when something happens should sleep instead of spinning:
`win.wait_events()` blocks until there is at least one event, and
`win.wait_events_timeout(time.from_ms(500))` also wakes up after a while, for a blinking caret. Use Vex's `match` to handle the events you care about:

```vex
module main;

import std.core.*;
import gpu.window;

int main() {
    mut window.Window win = window.open_headless(640, 480).expect("window failed");
    defer win.destroy();

    mut u32 win_w = 640;
    mut u32 win_h = 480;
    mut int frames = 0;

    while (win.is_open() && frames < 3) {
        for (ev in win.poll_events()) {
            match (ev) {
                window.Event.Closed => win.close(),
                window.Event.Resized { width, height } => {
                    win_w = width;
                    win_h = height;
                },
                window.Event.KeyDown { key, mods, repeat } => {
                    _ = mods;
                    _ = repeat;
                    if (key == window.Key.Escape) win.close();
                },
                else => {},
            }
        }
        frames += 1;
    }

    assert_eq(win_w, 640 as u32);
    assert_eq(win_h, 480 as u32);
    return 0;
}
```

> **Note:** Remember that in Vex, `break;` inside a `match` arm only exits the `match`, not the
> enclosing `while` loop — calling `win.close()` is the cleanest way to end the loop!

## Live input queries

Events are great for one-shot actions (like pressing `Escape` to pause or clicking a button), while
continuous movement (like holding `W`/`A`/`S`/`D` to walk) is easier with live state queries:

- `win.key_down(window.Key.W)` — `true` while the key is held down.
- `win.mouse_down(window.MouseButton.Left)` — `true` while the mouse button is held down.
- `win.mouse_pos()` — current cursor position as a `std.math.vec.Vec2`.

## Connecting a window to a GPU surface

To draw into a window, pass `win.native_surface()` into `dev.create_surface(...)`:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;
import gpu.window;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    mut window.Window win = window.open_headless(640, 480).expect("window");
    defer win.destroy();

    mut gpu.Surface surface = dev.create_surface(
        win.native_surface(),
        SurfaceConfig { width: 640, height: 480, present_mode: PresentMode.Fifo }
    ).expect("surface");
    defer surface.destroy();

    Frame frame = surface.acquire_frame().expect("frame");
    surface.present(frame).expect("present");
    return 0;
}
```

`PresentMode.Fifo` (the default) enables VSync so frames synchronize cleanly with your monitor's
refresh rate without tearing.

Next: [The graphics pipeline & shaders](guide:gpu/the-graphics-pipeline).

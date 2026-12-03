/* vx_window.h: zero-dependency cross-platform windowing & input shim for `gpu.window`.
 *
 * Dynamically loads libX11.so.6 / libwayland-client on Linux (no xorg-dev headers needed), uses
 * Win32 on Windows, drives Cocoa (AppKit) through the Objective-C runtime on macOS (`vx_objc.h`,
 * no SDK needed), and supports headless mode everywhere for CI tests.
 *
 * On macOS, `width`/`height` and mouse coordinates are in backing pixels (Retina-sharp) and
 * `scale_factor` stays 1.0, matching the Win32 convention so `win.size()` sizes the swapchain.
 */
#ifndef VX_WINDOW_H
#define VX_WINDOW_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#else
#include <dlfcn.h>
#include <poll.h>
#include <sys/mman.h>
#include <time.h>
#endif
#if defined(__APPLE__)
#include "vx_objc.h"
#endif

/* Native surface kinds matching `gpu.backend.NativeSurface.kind` */
#define VX_WIN_SURFACE_NONE    0u
#define VX_WIN_SURFACE_X11     1u
#define VX_WIN_SURFACE_WAYLAND 2u
#define VX_WIN_SURFACE_WIN32   3u
#define VX_WIN_SURFACE_COCOA   4u

/* Event types */
#define VX_EV_NONE       0u
#define VX_EV_CLOSED     1u
#define VX_EV_RESIZED    2u
#define VX_EV_MOVED      3u
#define VX_EV_FOCUSED    4u
#define VX_EV_KEY_DOWN   5u
#define VX_EV_KEY_UP     6u
#define VX_EV_CHAR       7u
#define VX_EV_MOUSE_MOVE 8u
#define VX_EV_MOUSE_DOWN 9u
#define VX_EV_MOUSE_UP   10u
#define VX_EV_MOUSE_WHEEL 11u

/* Design notes: docs/internals/gpu-window.md in the Vex repository. */
/* Cursor icons, in the order of `gpu.window.CursorIcon` */
#define VX_CURSOR_DEFAULT     0u
#define VX_CURSOR_POINTER     1u
#define VX_CURSOR_TEXT        2u
#define VX_CURSOR_CROSSHAIR   3u
#define VX_CURSOR_MOVE        4u
#define VX_CURSOR_RESIZE_NS   5u
#define VX_CURSOR_RESIZE_EW   6u
#define VX_CURSOR_NOT_ALLOWED 7u
#define VX_CURSOR_COUNT       8u

/* `vx_window_create` flags, from `gpu.window.WindowDesc`. Linux honours them. */
#define VX_WIN_FIXED_SIZE  1u
#define VX_WIN_BORDERLESS  2u
#define VX_WIN_TRANSPARENT 4u
#define VX_WIN_HIGH_DPI    8u

#define VX_WIN_MAX_OUTPUTS 16
#define VX_WIN_MAX_EVENTS 256
#define VX_WIN_MAX_KEYS   256

typedef struct vx_win_event {
    uint32_t kind;
    uint32_t u0;
    uint32_t u1;
    int32_t  i0;
    int32_t  i1;
    float    f0;
    float    f1;
    float    f2;
    float    f3;
} vx_win_event;

typedef struct vx_win_native {
    uint32_t kind;
    size_t   display;
    size_t   window;
    uint32_t width;
    uint32_t height;
} vx_win_native;

#if !defined(_WIN32) && !defined(__APPLE__)
/* Minimal Wayland client ABI definitions (no <wayland-client.h> required at compile time) */
struct wl_display;
struct wl_proxy;
struct wl_interface;

typedef struct vx_wl_message {
    const char* name;
    const char* signature;
    const struct wl_interface** types;
} vx_wl_message;

typedef struct vx_wl_interface {
    const char* name;
    int version;
    int method_count;
    const vx_wl_message* methods;
    int event_count;
    const vx_wl_message* events;
} vx_wl_interface;

typedef struct vx_wl_array {
    size_t size;
    size_t alloc;
    void* data;
} vx_wl_array;

typedef struct vx_wl_registry_listener {
    void (*global)(void* data, struct wl_proxy* reg, uint32_t name, const char* iface, uint32_t version);
    void (*global_remove)(void* data, struct wl_proxy* reg, uint32_t name);
} vx_wl_registry_listener;

typedef struct vx_wl_api {
    void* lib;
    struct wl_display* (*wl_display_connect)(const char*);
    void (*wl_display_disconnect)(struct wl_display*);
    int (*wl_display_get_fd)(struct wl_display*);
    int (*wl_display_roundtrip)(struct wl_display*);
    int (*wl_display_dispatch_pending)(struct wl_display*);
    int (*wl_display_prepare_read)(struct wl_display*);
    void (*wl_display_cancel_read)(struct wl_display*);
    int (*wl_display_read_events)(struct wl_display*);
    int (*wl_display_flush)(struct wl_display*);
    struct wl_proxy* (*wl_proxy_marshal_constructor)(struct wl_proxy*, uint32_t, const void*, ...);
    struct wl_proxy* (*wl_proxy_marshal_constructor_versioned)(struct wl_proxy*, uint32_t, const void*, uint32_t, ...);
    void (*wl_proxy_marshal)(struct wl_proxy*, uint32_t, ...);
    int (*wl_proxy_add_listener)(struct wl_proxy*, void (**)(void), void*);
    void (*wl_proxy_destroy)(struct wl_proxy*);
    const void* wl_registry_interface;
    const void* wl_compositor_interface;
    const void* wl_surface_interface;
    const void* wl_seat_interface;
    const void* wl_pointer_interface;
    const void* wl_keyboard_interface;
    const void* wl_region_interface;
    const void* wl_output_interface;
} vx_wl_api;

static inline bool vx_wl_load_sym(void* lib, void* dst, const char* name) {
    void* p = dlsym(lib, name);
    if (!p) return false;
    memcpy(dst, &p, sizeof(void*));
    return true;
}

static inline bool vx_wl_load(vx_wl_api* api) {
    memset(api, 0, sizeof(*api));
    api->lib = dlopen("libwayland-client.so.0", RTLD_LAZY | RTLD_LOCAL);
    if (!api->lib) api->lib = dlopen("libwayland-client.so", RTLD_LAZY | RTLD_LOCAL);
    if (!api->lib) return false;
    bool ok = true;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_connect, "wl_display_connect")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_disconnect, "wl_display_disconnect")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_get_fd, "wl_display_get_fd")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_roundtrip, "wl_display_roundtrip")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_dispatch_pending, "wl_display_dispatch_pending")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_prepare_read, "wl_display_prepare_read")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_cancel_read, "wl_display_cancel_read")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_read_events, "wl_display_read_events")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_display_flush, "wl_display_flush")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_proxy_marshal_constructor, "wl_proxy_marshal_constructor")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_proxy_marshal_constructor_versioned, "wl_proxy_marshal_constructor_versioned")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_proxy_marshal, "wl_proxy_marshal")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_proxy_add_listener, "wl_proxy_add_listener")) ok = false;
    if (!vx_wl_load_sym(api->lib, &api->wl_proxy_destroy, "wl_proxy_destroy")) ok = false;
    api->wl_registry_interface = dlsym(api->lib, "wl_registry_interface");
    api->wl_compositor_interface = dlsym(api->lib, "wl_compositor_interface");
    api->wl_surface_interface = dlsym(api->lib, "wl_surface_interface");
    api->wl_seat_interface = dlsym(api->lib, "wl_seat_interface");
    api->wl_pointer_interface = dlsym(api->lib, "wl_pointer_interface");
    api->wl_keyboard_interface = dlsym(api->lib, "wl_keyboard_interface");
    api->wl_region_interface = dlsym(api->lib, "wl_region_interface");
    api->wl_output_interface = dlsym(api->lib, "wl_output_interface");
    if (!ok || !api->wl_registry_interface || !api->wl_compositor_interface || !api->wl_surface_interface) {
        dlclose(api->lib);
        api->lib = NULL;
        return false;
    }
    return true;
}

/* Inline xdg-shell v1 protocol interface definitions (no xdg-shell-client-protocol.h needed) */
static const struct wl_interface* vx_xdg_null_types[4] = { NULL, NULL, NULL, NULL };

static const vx_wl_message vx_xdg_toplevel_requests[14] = {
    { "destroy", "", vx_xdg_null_types },
    { "set_parent", "?o", vx_xdg_null_types },
    { "set_title", "s", vx_xdg_null_types },
    { "set_app_id", "s", vx_xdg_null_types },
    { "show_window_menu", "ouii", vx_xdg_null_types },
    { "move", "ou", vx_xdg_null_types },
    { "resize", "ouu", vx_xdg_null_types },
    { "set_max_size", "ii", vx_xdg_null_types },
    { "set_min_size", "ii", vx_xdg_null_types },
    { "set_maximized", "", vx_xdg_null_types },
    { "unset_maximized", "", vx_xdg_null_types },
    { "set_fullscreen", "?o", vx_xdg_null_types },
    { "unset_fullscreen", "", vx_xdg_null_types },
    { "set_minimized", "", vx_xdg_null_types }
};
static const vx_wl_message vx_xdg_toplevel_events[2] = {
    { "configure", "iia", vx_xdg_null_types },
    { "close", "", vx_xdg_null_types }
};
static const vx_wl_interface vx_xdg_toplevel_interface = {
    "xdg_toplevel", 1, 14, vx_xdg_toplevel_requests, 2, vx_xdg_toplevel_events
};

static const struct wl_interface* vx_xdg_get_toplevel_types[1] = {
    (const struct wl_interface*)&vx_xdg_toplevel_interface
};
static const vx_wl_message vx_xdg_surface_requests[5] = {
    { "destroy", "", vx_xdg_null_types },
    { "get_toplevel", "n", vx_xdg_get_toplevel_types },
    { "get_popup", "n?oo", vx_xdg_null_types },
    { "set_window_geometry", "iiii", vx_xdg_null_types },
    { "ack_configure", "u", vx_xdg_null_types }
};
static const vx_wl_message vx_xdg_surface_events[1] = {
    { "configure", "u", vx_xdg_null_types }
};
static const vx_wl_interface vx_xdg_surface_interface = {
    "xdg_surface", 1, 5, vx_xdg_surface_requests, 1, vx_xdg_surface_events
};

static const struct wl_interface* vx_xdg_get_surf_types[2] = {
    (const struct wl_interface*)&vx_xdg_surface_interface, NULL
};
static const vx_wl_message vx_xdg_wm_base_requests[4] = {
    { "destroy", "", vx_xdg_null_types },
    { "create_positioner", "n", vx_xdg_null_types },
    { "get_xdg_surface", "no", vx_xdg_get_surf_types },
    { "pong", "u", vx_xdg_null_types }
};
static const vx_wl_message vx_xdg_wm_base_events[1] = {
    { "ping", "u", vx_xdg_null_types }
};
static const vx_wl_interface vx_xdg_wm_base_interface = {
    "xdg_wm_base", 1, 4, vx_xdg_wm_base_requests, 1, vx_xdg_wm_base_events
};

/* xdg-decoration: asks the compositor to draw the title bar and borders. */
static const struct wl_interface* vx_decoration_null_types[2] = { NULL, NULL };
static const vx_wl_message vx_toplevel_decoration_requests[3] = {
    { "destroy", "", vx_decoration_null_types },
    { "set_mode", "u", vx_decoration_null_types },
    { "unset_mode", "", vx_decoration_null_types }
};
static const vx_wl_message vx_toplevel_decoration_events[1] = { { "configure", "u", vx_decoration_null_types } };
static const vx_wl_interface vx_toplevel_decoration_interface = {
    "zxdg_toplevel_decoration_v1", 1, 3, vx_toplevel_decoration_requests, 1, vx_toplevel_decoration_events
};
static const struct wl_interface* vx_get_decoration_types[2] = {
    (const struct wl_interface*)&vx_toplevel_decoration_interface,
    (const struct wl_interface*)&vx_xdg_toplevel_interface
};
static const vx_wl_message vx_decoration_manager_requests[2] = {
    { "destroy", "", vx_decoration_null_types },
    { "get_toplevel_decoration", "no", vx_get_decoration_types }
};
static const vx_wl_interface vx_decoration_manager_interface = {
    "zxdg_decoration_manager_v1", 1, 2, vx_decoration_manager_requests, 0, NULL
};

/* pointer-constraints, relative-pointer and cursor-shape protocols (mouse lock and cursor icons) */
static const struct wl_interface* vx_wl_no_types[8] = { NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL };

static const vx_wl_message vx_locked_pointer_requests[3] = {
    { "destroy", "", vx_wl_no_types },
    { "set_cursor_position_hint", "ff", vx_wl_no_types },
    { "set_region", "?o", vx_wl_no_types }
};
static const vx_wl_message vx_locked_pointer_events[2] = {
    { "locked", "", vx_wl_no_types },
    { "unlocked", "", vx_wl_no_types }
};
static const vx_wl_interface vx_locked_pointer_interface = {
    "zwp_locked_pointer_v1", 1, 3, vx_locked_pointer_requests, 2, vx_locked_pointer_events
};
static const vx_wl_message vx_pointer_constraints_requests[3] = {
    { "destroy", "", vx_wl_no_types },
    { "lock_pointer", "noo?ou", vx_wl_no_types },
    { "confine_pointer", "noo?ou", vx_wl_no_types }
};
static const vx_wl_interface vx_pointer_constraints_interface = {
    "zwp_pointer_constraints_v1", 1, 3, vx_pointer_constraints_requests, 0, NULL
};

static const vx_wl_message vx_relative_pointer_requests[1] = { { "destroy", "", vx_wl_no_types } };
static const vx_wl_message vx_relative_pointer_events[1] = { { "relative_motion", "uuffff", vx_wl_no_types } };
static const vx_wl_interface vx_relative_pointer_interface = {
    "zwp_relative_pointer_v1", 1, 1, vx_relative_pointer_requests, 1, vx_relative_pointer_events
};
static const vx_wl_message vx_relative_manager_requests[2] = {
    { "destroy", "", vx_wl_no_types },
    { "get_relative_pointer", "no", vx_wl_no_types }
};
static const vx_wl_interface vx_relative_manager_interface = {
    "zwp_relative_pointer_manager_v1", 1, 2, vx_relative_manager_requests, 0, NULL
};

static const vx_wl_message vx_cursor_device_requests[2] = {
    { "destroy", "", vx_wl_no_types },
    { "set_shape", "uu", vx_wl_no_types }
};
static const vx_wl_interface vx_cursor_device_interface = {
    "wp_cursor_shape_device_v1", 1, 2, vx_cursor_device_requests, 0, NULL
};
static const vx_wl_message vx_cursor_manager_requests[3] = {
    { "destroy", "", vx_wl_no_types },
    { "get_pointer", "no", vx_wl_no_types },
    { "get_tablet_tool_v2", "no", vx_wl_no_types }
};
static const vx_wl_interface vx_cursor_manager_interface = {
    "wp_cursor_shape_manager_v1", 1, 3, vx_cursor_manager_requests, 0, NULL
};

/* Map Linux evdev keycodes (Wayland wl_keyboard.key) to Vex Key enum */
static inline uint32_t vx_wl_map_evdev_key(uint32_t code) {
    switch (code) {
        case 30: return 1;  case 48: return 2;  case 46: return 3;  case 32: return 4;  /* A-D */
        case 18: return 5;  case 33: return 6;  case 34: return 7;  case 35: return 8;  /* E-H */
        case 23: return 9;  case 36: return 10; case 37: return 11; case 38: return 12; /* I-L */
        case 50: return 13; case 49: return 14; case 24: return 15; case 25: return 16; /* M-P */
        case 16: return 17; case 19: return 18; case 31: return 19; case 20: return 20; /* Q-T */
        case 22: return 21; case 47: return 22; case 17: return 23; case 45: return 24; /* U-X */
        case 21: return 25; case 44: return 26; /* Y-Z */
        case 11: return 27; case 2:  return 28; case 3:  return 29; case 4:  return 30; /* 0-3 */
        case 5:  return 31; case 6:  return 32; case 7:  return 33; case 8:  return 34; /* 4-7 */
        case 9:  return 35; case 10: return 36; /* 8-9 */
        case 1:   return 37; /* Escape */
        case 28:  return 38; /* Enter */
        case 57:  return 39; /* Space */
        case 15:  return 40; /* Tab */
        case 14:  return 41; /* Backspace */
        case 105: return 42; /* Left */
        case 106: return 43; /* Right */
        case 103: return 44; /* Up */
        case 108: return 45; /* Down */
        case 42:  return 46; /* LShift */
        case 54:  return 47; /* RShift */
        case 29:  return 48; /* LCtrl */
        case 97:  return 49; /* RCtrl */
        case 56:  return 50; /* LAlt */
        case 100: return 51; /* RAlt */
        default:
            if (code >= 59 && code <= 68) return 52u + (code - 59u); /* F1-F10 */
            if (code == 87) return 62; /* F11 */
            if (code == 88) return 63; /* F12 */
            return 0;
    }
}

/* libxkbcommon, loaded at run time: keymaps, modifiers, keysym to text and compose (dead keys).
 * Optional: without it there are no Wayland modifiers and only basic X11 text. */
typedef struct vx_xkb {
    void* lib;
    void* (*context_new)(int);
    void (*context_unref)(void*);
    void* (*keymap_new_from_string)(void*, const char*, int, int);
    void (*keymap_unref)(void*);
    void* (*state_new)(void*);
    void (*state_unref)(void*);
    int (*state_update_mask)(void*, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
    uint32_t (*state_key_get_one_sym)(void*, uint32_t);
    int (*state_mod_name_is_active)(void*, const char*, int);
    uint32_t (*keysym_to_utf32)(uint32_t);
    void* (*compose_table_new_from_locale)(void*, const char*, int);
    void (*compose_table_unref)(void*);
    void* (*compose_state_new)(void*, int);
    void (*compose_state_unref)(void*);
    int (*compose_state_feed)(void*, uint32_t);
    int (*compose_state_get_status)(void*);
    int (*compose_state_get_utf8)(void*, char*, size_t);
    void (*compose_state_reset)(void*);
    void* context;
    void* keymap;
    void* state;
    void* compose_table;
    void* compose_state;
} vx_xkb;

static inline bool vx_xkb_sym(void* lib, void* dst, const char* name) {
    void* p = dlsym(lib, name);
    if (!p) return false;
    memcpy(dst, &p, sizeof(void*));
    return true;
}

static inline void vx_xkb_load(vx_xkb* x) {
    memset(x, 0, sizeof(*x));
    x->lib = dlopen("libxkbcommon.so.0", RTLD_LAZY | RTLD_LOCAL);
    if (!x->lib) return;
#define VX_XKB(field, name) vx_xkb_sym(x->lib, &x->field, name)
    bool ok = VX_XKB(context_new, "xkb_context_new") && VX_XKB(context_unref, "xkb_context_unref") &&
        VX_XKB(keymap_new_from_string, "xkb_keymap_new_from_string") && VX_XKB(keymap_unref, "xkb_keymap_unref") &&
        VX_XKB(state_new, "xkb_state_new") && VX_XKB(state_unref, "xkb_state_unref") &&
        VX_XKB(state_update_mask, "xkb_state_update_mask") &&
        VX_XKB(state_key_get_one_sym, "xkb_state_key_get_one_sym") &&
        VX_XKB(state_mod_name_is_active, "xkb_state_mod_name_is_active") &&
        VX_XKB(keysym_to_utf32, "xkb_keysym_to_utf32") &&
        VX_XKB(compose_table_new_from_locale, "xkb_compose_table_new_from_locale") &&
        VX_XKB(compose_table_unref, "xkb_compose_table_unref") &&
        VX_XKB(compose_state_new, "xkb_compose_state_new") && VX_XKB(compose_state_unref, "xkb_compose_state_unref") &&
        VX_XKB(compose_state_feed, "xkb_compose_state_feed") &&
        VX_XKB(compose_state_get_status, "xkb_compose_state_get_status") &&
        VX_XKB(compose_state_get_utf8, "xkb_compose_state_get_utf8") &&
        VX_XKB(compose_state_reset, "xkb_compose_state_reset");
#undef VX_XKB
    if (ok) x->context = x->context_new(0);
    if (!ok || !x->context) {
        dlclose(x->lib);
        memset(x, 0, sizeof(*x));
        return;
    }
    /* The user's locale selects the compose table; the process locale stays untouched. */
    const char* locale = getenv("LC_ALL");
    if (!locale || !locale[0]) locale = getenv("LC_CTYPE");
    if (!locale || !locale[0]) locale = getenv("LANG");
    if (!locale || !locale[0]) locale = "C";
    x->compose_table = x->compose_table_new_from_locale(x->context, locale, 0);
    if (x->compose_table) x->compose_state = x->compose_state_new(x->compose_table, 0);
}

static inline void vx_xkb_unload(vx_xkb* x) {
    if (!x->lib) return;
    if (x->compose_state) x->compose_state_unref(x->compose_state);
    if (x->compose_table) x->compose_table_unref(x->compose_table);
    if (x->state) x->state_unref(x->state);
    if (x->keymap) x->keymap_unref(x->keymap);
    if (x->context) x->context_unref(x->context);
    dlclose(x->lib);
    memset(x, 0, sizeof(*x));
}

/* Minimal X11 ABI definitions (no <X11/Xlib.h> required at compile time) */
typedef unsigned long vx_xid;
typedef unsigned long vx_atom;
typedef struct vx_xdisplay vx_xdisplay;

typedef struct vx_xanyevent {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid window;
} vx_xanyevent;

typedef struct vx_xkeyevent {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid window;
    vx_xid root;
    vx_xid subwindow;
    unsigned long time;
    int x, y;
    int x_root, y_root;
    unsigned int state;
    unsigned int keycode;
    int same_screen;
} vx_xkeyevent;

typedef struct vx_xbuttonevent {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid window;
    vx_xid root;
    vx_xid subwindow;
    unsigned long time;
    int x, y;
    int x_root, y_root;
    unsigned int state;
    unsigned int button;
    int same_screen;
} vx_xbuttonevent;

typedef struct vx_xmotionevent {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid window;
    vx_xid root;
    vx_xid subwindow;
    unsigned long time;
    int x, y;
    int x_root, y_root;
    unsigned int state;
    char is_hint;
    int same_screen;
} vx_xmotionevent;

typedef struct vx_xconfigureevent {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid event;
    vx_xid window;
    int x, y;
    int width, height;
    int border_width;
    vx_xid above;
    int override_redirect;
} vx_xconfigureevent;

typedef struct vx_xclientmessage {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid window;
    vx_atom message_type;
    int format;
    union {
        char b[20];
        short s[10];
        long l[5];
    } data;
} vx_xclientmessage;

typedef struct vx_xfocusevent {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    vx_xid window;
    int mode;
    int detail;
} vx_xfocusevent;

typedef struct vx_xcookie {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    int extension;
    int evtype;
    unsigned int cookie;
    void* data;
} vx_xcookie;

/* XInput2 (libXi): raw, unaccelerated mouse motion while the cursor is locked */
typedef struct vx_xi_event_mask {
    int deviceid;
    int mask_len;
    unsigned char* mask;
} vx_xi_event_mask;

typedef struct vx_xi_raw_event {
    int type;
    unsigned long serial;
    int send_event;
    vx_xdisplay* display;
    int extension;
    int evtype;
    unsigned long time;
    int deviceid;
    int sourceid;
    int detail;
    int flags;
    struct { int mask_len; unsigned char* mask; double* values; } valuators;
    double* raw_values;
} vx_xi_raw_event;

typedef struct vx_xcolor {
    unsigned long pixel;
    unsigned short red, green, blue;
    char flags;
    char pad;
} vx_xcolor;

typedef struct vx_xsize_hints {
    long flags;
    int x, y, width, height;
    int min_width, min_height, max_width, max_height;
    int width_inc, height_inc;
    struct { int x, y; } min_aspect, max_aspect;
    int base_width, base_height, win_gravity;
} vx_xsize_hints;

typedef struct vx_xset_window_attributes {
    unsigned long background_pixmap, background_pixel, border_pixmap, border_pixel;
    int bit_gravity, win_gravity, backing_store;
    unsigned long backing_planes, backing_pixel;
    int save_under;
    long event_mask, do_not_propagate_mask;
    int override_redirect;
    unsigned long colormap, cursor;
} vx_xset_window_attributes;

typedef struct vx_xvisual_info {
    void* visual;
    unsigned long visualid;
    int screen, depth, c_class;
    unsigned long red_mask, green_mask, blue_mask;
    int colormap_size, bits_per_rgb;
} vx_xvisual_info;

typedef union vx_xevent {
    int type;
    vx_xfocusevent xfocus;
    vx_xcookie xcookie;
    vx_xanyevent xany;
    vx_xkeyevent xkey;
    vx_xbuttonevent xbutton;
    vx_xmotionevent xmotion;
    vx_xconfigureevent xconfigure;
    vx_xclientmessage xclient;
    long pad[24];
} vx_xevent;

typedef struct vx_x11_api {
    void* lib;
    vx_xdisplay* (*XOpenDisplay)(const char*);
    int (*XCloseDisplay)(vx_xdisplay*);
    int (*XDefaultScreen)(vx_xdisplay*);
    vx_xid (*XRootWindow)(vx_xdisplay*, int);
    unsigned long (*XBlackPixel)(vx_xdisplay*, int);
    unsigned long (*XWhitePixel)(vx_xdisplay*, int);
    vx_xid (*XCreateSimpleWindow)(vx_xdisplay*, vx_xid, int, int, unsigned int, unsigned int, unsigned int, unsigned long, unsigned long);
    int (*XDestroyWindow)(vx_xdisplay*, vx_xid);
    int (*XMapWindow)(vx_xdisplay*, vx_xid);
    int (*XStoreName)(vx_xdisplay*, vx_xid, const char*);
    int (*XSelectInput)(vx_xdisplay*, vx_xid, long);
    int (*XPending)(vx_xdisplay*);
    int (*XNextEvent)(vx_xdisplay*, vx_xevent*);
    int (*XFlush)(vx_xdisplay*);
    vx_atom (*XInternAtom)(vx_xdisplay*, const char*, int);
    int (*XSetWMProtocols)(vx_xdisplay*, vx_xid, vx_atom*, int);
    unsigned long (*XLookupKeysym)(vx_xkeyevent*, int);
    int (*XDefineCursor)(vx_xdisplay*, vx_xid, vx_xid);
    int (*XUndefineCursor)(vx_xdisplay*, vx_xid);
    vx_xid (*XCreateFontCursor)(vx_xdisplay*, unsigned int);
    vx_xid (*XCreateBitmapFromData)(vx_xdisplay*, vx_xid, const char*, unsigned int, unsigned int);
    vx_xid (*XCreatePixmapCursor)(vx_xdisplay*, vx_xid, vx_xid, vx_xcolor*, vx_xcolor*, unsigned int, unsigned int);
    int (*XFreePixmap)(vx_xdisplay*, vx_xid);
    int (*XFreeCursor)(vx_xdisplay*, vx_xid);
    int (*XGrabPointer)(vx_xdisplay*, vx_xid, int, unsigned int, int, int, vx_xid, vx_xid, unsigned long);
    int (*XUngrabPointer)(vx_xdisplay*, unsigned long);
    int (*XWarpPointer)(vx_xdisplay*, vx_xid, vx_xid, int, int, unsigned int, unsigned int, int, int);
    int (*XSendEvent)(vx_xdisplay*, vx_xid, int, long, vx_xevent*);
    int (*XkbSetDetectableAutoRepeat)(vx_xdisplay*, int, int*);
    int (*XQueryExtension)(vx_xdisplay*, const char*, int*, int*, int*);
    int (*XGetEventData)(vx_xdisplay*, vx_xcookie*);
    void (*XFreeEventData)(vx_xdisplay*, vx_xcookie*);
    int (*XConnectionNumber)(vx_xdisplay*);
    int (*XLookupString)(vx_xkeyevent*, char*, int, unsigned long*, void*);
    void (*XSetWMNormalHints)(vx_xdisplay*, vx_xid, vx_xsize_hints*);
    int (*XChangeProperty)(vx_xdisplay*, vx_xid, vx_atom, vx_atom, int, int, const unsigned char*, int);
    int (*XMatchVisualInfo)(vx_xdisplay*, int, int, int, vx_xvisual_info*);
    vx_xid (*XCreateColormap)(vx_xdisplay*, vx_xid, void*, int);
    int (*XFreeColormap)(vx_xdisplay*, vx_xid);
    vx_xid (*XCreateWindow)(vx_xdisplay*, vx_xid, int, int, unsigned int, unsigned int, unsigned int, int,
                            unsigned int, void*, unsigned long, vx_xset_window_attributes*);
    char* (*XResourceManagerString)(vx_xdisplay*);
    void* xi_lib;
    int (*XIQueryVersion)(vx_xdisplay*, int*, int*);
    int (*XISelectEvents)(vx_xdisplay*, vx_xid, vx_xi_event_mask*, int);
} vx_x11_api;

static inline bool vx_x11_load_sym(void* lib, void* dst, const char* name) {
    void* p = dlsym(lib, name);
    if (!p) return false;
    memcpy(dst, &p, sizeof(void*));
    return true;
}

static inline bool vx_x11_load(vx_x11_api* api) {
    memset(api, 0, sizeof(*api));
    api->lib = dlopen("libX11.so.6", RTLD_LAZY | RTLD_LOCAL);
    if (!api->lib) api->lib = dlopen("libX11.so", RTLD_LAZY | RTLD_LOCAL);
    if (!api->lib) return false;
    bool ok =
        vx_x11_load_sym(api->lib, &api->XOpenDisplay, "XOpenDisplay") &&
        vx_x11_load_sym(api->lib, &api->XCloseDisplay, "XCloseDisplay") &&
        vx_x11_load_sym(api->lib, &api->XDefaultScreen, "XDefaultScreen") &&
        vx_x11_load_sym(api->lib, &api->XRootWindow, "XRootWindow") &&
        vx_x11_load_sym(api->lib, &api->XBlackPixel, "XBlackPixel") &&
        vx_x11_load_sym(api->lib, &api->XWhitePixel, "XWhitePixel") &&
        vx_x11_load_sym(api->lib, &api->XCreateSimpleWindow, "XCreateSimpleWindow") &&
        vx_x11_load_sym(api->lib, &api->XDestroyWindow, "XDestroyWindow") &&
        vx_x11_load_sym(api->lib, &api->XMapWindow, "XMapWindow") &&
        vx_x11_load_sym(api->lib, &api->XStoreName, "XStoreName") &&
        vx_x11_load_sym(api->lib, &api->XSelectInput, "XSelectInput") &&
        vx_x11_load_sym(api->lib, &api->XPending, "XPending") &&
        vx_x11_load_sym(api->lib, &api->XNextEvent, "XNextEvent") &&
        vx_x11_load_sym(api->lib, &api->XFlush, "XFlush") &&
        vx_x11_load_sym(api->lib, &api->XInternAtom, "XInternAtom") &&
        vx_x11_load_sym(api->lib, &api->XSetWMProtocols, "XSetWMProtocols") &&
        vx_x11_load_sym(api->lib, &api->XLookupKeysym, "XLookupKeysym") &&
        vx_x11_load_sym(api->lib, &api->XDefineCursor, "XDefineCursor") &&
        vx_x11_load_sym(api->lib, &api->XUndefineCursor, "XUndefineCursor") &&
        vx_x11_load_sym(api->lib, &api->XCreateFontCursor, "XCreateFontCursor") &&
        vx_x11_load_sym(api->lib, &api->XCreateBitmapFromData, "XCreateBitmapFromData") &&
        vx_x11_load_sym(api->lib, &api->XCreatePixmapCursor, "XCreatePixmapCursor") &&
        vx_x11_load_sym(api->lib, &api->XFreePixmap, "XFreePixmap") &&
        vx_x11_load_sym(api->lib, &api->XFreeCursor, "XFreeCursor") &&
        vx_x11_load_sym(api->lib, &api->XGrabPointer, "XGrabPointer") &&
        vx_x11_load_sym(api->lib, &api->XUngrabPointer, "XUngrabPointer") &&
        vx_x11_load_sym(api->lib, &api->XWarpPointer, "XWarpPointer") &&
        vx_x11_load_sym(api->lib, &api->XSendEvent, "XSendEvent") &&
        vx_x11_load_sym(api->lib, &api->XkbSetDetectableAutoRepeat, "XkbSetDetectableAutoRepeat") &&
        vx_x11_load_sym(api->lib, &api->XQueryExtension, "XQueryExtension") &&
        vx_x11_load_sym(api->lib, &api->XGetEventData, "XGetEventData") &&
        vx_x11_load_sym(api->lib, &api->XFreeEventData, "XFreeEventData") &&
        vx_x11_load_sym(api->lib, &api->XConnectionNumber, "XConnectionNumber") &&
        vx_x11_load_sym(api->lib, &api->XLookupString, "XLookupString") &&
        vx_x11_load_sym(api->lib, &api->XSetWMNormalHints, "XSetWMNormalHints") &&
        vx_x11_load_sym(api->lib, &api->XChangeProperty, "XChangeProperty") &&
        vx_x11_load_sym(api->lib, &api->XMatchVisualInfo, "XMatchVisualInfo") &&
        vx_x11_load_sym(api->lib, &api->XCreateColormap, "XCreateColormap") &&
        vx_x11_load_sym(api->lib, &api->XFreeColormap, "XFreeColormap") &&
        vx_x11_load_sym(api->lib, &api->XCreateWindow, "XCreateWindow") &&
        vx_x11_load_sym(api->lib, &api->XResourceManagerString, "XResourceManagerString");
    if (ok) {
        /* Optional: without XInput2 the cursor cannot be locked. */
        api->xi_lib = dlopen("libXi.so.6", RTLD_LAZY | RTLD_LOCAL);
        if (api->xi_lib && !(vx_x11_load_sym(api->xi_lib, &api->XIQueryVersion, "XIQueryVersion") &&
                             vx_x11_load_sym(api->xi_lib, &api->XISelectEvents, "XISelectEvents"))) {
            dlclose(api->xi_lib);
            api->xi_lib = NULL;
        }
    }
    if (!ok) {
        dlclose(api->lib);
        api->lib = NULL;
    }
    return ok;
}

static inline uint32_t vx_x11_map_keysym(unsigned long ks) {
    if (ks >= 'a' && ks <= 'z') return (uint32_t)(1 + (ks - 'a'));
    if (ks >= 'A' && ks <= 'Z') return (uint32_t)(1 + (ks - 'A'));
    if (ks >= '0' && ks <= '9') return (uint32_t)(27 + (ks - '0'));
    if (ks == 0xFF1B) return 37; /* Escape */
    if (ks == 0xFF0D) return 38; /* Enter */
    if (ks == 0x0020) return 39; /* Space */
    if (ks == 0xFF09) return 40; /* Tab */
    if (ks == 0xFF08) return 41; /* Backspace */
    if (ks == 0xFF51) return 42; /* Left */
    if (ks == 0xFF53) return 43; /* Right */
    if (ks == 0xFF52) return 44; /* Up */
    if (ks == 0xFF54) return 45; /* Down */
    if (ks == 0xFFE1) return 46; /* LShift */
    if (ks == 0xFFE2) return 47; /* RShift */
    if (ks == 0xFFE3) return 48; /* LCtrl */
    if (ks == 0xFFE4) return 49; /* RCtrl */
    if (ks == 0xFFE9) return 50; /* LAlt */
    if (ks == 0xFFEA) return 51; /* RAlt */
    if (ks >= 0xFFBE && ks <= 0xFFC9) return (uint32_t)(52 + (ks - 0xFFBE)); /* F1-F12 */
    return 0;
}
#endif

typedef struct vx_window {
    bool open;
    bool headless;
    uint32_t width;
    uint32_t height;
    float scale_factor;
    float mouse_x;
    float mouse_y;
    bool keys[VX_WIN_MAX_KEYS];
    bool mouse_buttons[8];
    vx_win_event events[VX_WIN_MAX_EVENTS];
    size_t event_count;
    size_t events_returned; /* how many of them the last poll handed out */
    bool redraw_requested;
    /* Requested cursor and fullscreen state; the platform applies it, again after refocusing. */
    bool cursor_locked;
    bool cursor_hidden;
    uint32_t cursor_icon;
    bool fullscreen;
    uint32_t flags;    /* VX_WIN_* */
    uint32_t fb_scale; /* framebuffer pixels per unit of `width` / `height` */
#if !defined(_WIN32) && !defined(__APPLE__)
    vx_xkb xkb;
    uint32_t wl_mods; /* active modifiers, as X11 state bits */
    struct wl_proxy* wl_decoration_mgr;
    struct wl_proxy* wl_decoration;
    struct { struct wl_proxy* proxy; int32_t scale; bool entered; } wl_outputs[VX_WIN_MAX_OUTPUTS];
    uint32_t wl_output_count;
    vx_xid x_colormap;
    bool is_wayland;
    bool wl_configured;
    vx_wl_api wl;
    struct wl_display* wl_dpy;
    struct wl_proxy* wl_reg;
    struct wl_proxy* wl_comp;
    struct wl_proxy* wl_surf;
    struct wl_proxy* wl_wm_base;
    struct wl_proxy* wl_xdg_surf;
    struct wl_proxy* wl_toplevel;
    struct wl_proxy* wl_seat;
    struct wl_proxy* wl_pointer;
    struct wl_proxy* wl_keyboard;
    vx_x11_api x11;
    vx_xdisplay* x_dpy;
    vx_xid x_win;
    vx_atom wm_delete;
    bool x_focused;
    bool x_grabbed;
    bool x_motion_known;
    int xi_opcode; /* 0 = XInput2 unavailable */
    vx_xid x_cursors[VX_CURSOR_COUNT];
    vx_xid x_blank_cursor;
    bool xi_expect_copy;
    unsigned long xi_last_time;
    unsigned long xi_last_serial;
    double xi_last_delta[2];
    /* Wayland mouse lock, cursor and key repeat */
    struct wl_proxy* wl_constraints;
    struct wl_proxy* wl_relative_mgr;
    struct wl_proxy* wl_cursor_mgr;
    struct wl_proxy* wl_cursor_dev;
    struct wl_proxy* wl_locked;
    struct wl_proxy* wl_relative;
    bool wl_lock_active;
    bool wl_pointer_inside;
    uint32_t wl_enter_serial;
    uint32_t windowed_width;
    uint32_t windowed_height;
    int32_t repeat_rate;  /* keys per second, 0 = no repeat */
    int32_t repeat_delay; /* milliseconds */
    uint32_t repeat_code; /* evdev code of the repeating key, 0 = none */
    uint32_t repeat_key;
    int64_t repeat_next_ms;
#elif defined(_WIN32)
    HWND hwnd;
    HINSTANCE hinst;
    bool mouse_init;
    LONG_PTR windowed_style;
    WINDOWPLACEMENT windowed_placement;
    bool raw_abs_known;
    LONG raw_abs_x;
    LONG raw_abs_y;
#elif defined(__APPLE__)
    vx_id ns_app;
    vx_id ns_window;
    vx_id ns_view;
    double backing_scale;
    bool mouse_init;
    bool focused;
#endif
} vx_window;

static inline void vx_win_push_event(vx_window* w, vx_win_event ev) {
    if (w->event_count < VX_WIN_MAX_EVENTS) {
        w->events[w->event_count++] = ev;
    }
}

static inline void vx_win_push_motion(vx_window* w, float dx, float dy) {
    vx_win_event e = {0};
    e.kind = VX_EV_MOUSE_MOVE;
    e.f0 = w->mouse_x;
    e.f1 = w->mouse_y;
    e.f2 = dx;
    e.f3 = dy;
    vx_win_push_event(w, e);
}

#if defined(_WIN32)
static inline const wchar_t* vx_win32_cursor_id(uint32_t icon) {
    /* IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_CROSS, IDC_SIZEALL, IDC_SIZENS, IDC_SIZEWE, IDC_NO */
    static const uint16_t ids[VX_CURSOR_COUNT] = { 32512, 32649, 32513, 32515, 32646, 32645, 32644, 32648 };
    return MAKEINTRESOURCEW(ids[icon < VX_CURSOR_COUNT ? icon : 0]);
}

static inline void vx_win32_update_cursor(const vx_window* w) {
    SetCursor(w->cursor_hidden ? NULL : LoadCursorW(NULL, vx_win32_cursor_id(w->cursor_icon)));
}

/* Pins the cursor to the centre of the client area while locked and focused. */
static inline void vx_win32_apply_clip(vx_window* w) {
    if (!w->cursor_locked || GetFocus() != w->hwnd) return;
    RECT cr;
    if (!GetClientRect(w->hwnd, &cr)) return;
    POINT c = { (cr.right - cr.left) / 2, (cr.bottom - cr.top) / 2 };
    w->mouse_x = (float)c.x;
    w->mouse_y = (float)c.y;
    ClientToScreen(w->hwnd, &c);
    RECT clip = { c.x, c.y, c.x + 1, c.y + 1 };
    SetCursorPos(c.x, c.y);
    ClipCursor(&clip);
}

static inline bool vx_win32_register_raw_mouse(HWND hwnd, bool enable) {
    RAWINPUTDEVICE dev;
    dev.usUsagePage = 0x01; /* generic desktop */
    dev.usUsage = 0x02;     /* mouse */
    dev.dwFlags = enable ? 0 : RIDEV_REMOVE;
    dev.hwndTarget = enable ? hwnd : NULL;
    return RegisterRawInputDevices(&dev, 1, sizeof(dev)) != 0;
}

static inline void vx_win32_raw_input(vx_window* w, HRAWINPUT handle) {
    RAWINPUT raw;
    UINT size = sizeof(raw);
    if (!w->cursor_locked) return;
    if (GetRawInputData(handle, RID_INPUT, &raw, &size, sizeof(RAWINPUTHEADER)) == (UINT)-1) return;
    if (raw.header.dwType != RIM_TYPEMOUSE) return;
    LONG x = raw.data.mouse.lLastX;
    LONG y = raw.data.mouse.lLastY;
    if (raw.data.mouse.usFlags & MOUSE_MOVE_ABSOLUTE) {
        /* Remote desktop and some virtual machines report positions: use their differences. */
        LONG dx = w->raw_abs_known ? x - w->raw_abs_x : 0;
        LONG dy = w->raw_abs_known ? y - w->raw_abs_y : 0;
        w->raw_abs_known = true;
        w->raw_abs_x = x;
        w->raw_abs_y = y;
        x = dx;
        y = dy;
    }
    if (x != 0 || y != 0) vx_win_push_motion(w, (float)x, (float)y);
}

static inline uint32_t vx_win32_map_vk(WPARAM vk, LPARAM lp) {
    if (vk >= 'A' && vk <= 'Z') return (uint32_t)(1 + (vk - 'A'));
    if (vk >= '0' && vk <= '9') return (uint32_t)(27 + (vk - '0'));
    switch (vk) {
        case VK_ESCAPE: return 37;
        case VK_RETURN: return 38;
        case VK_SPACE:  return 39;
        case VK_TAB:    return 40;
        case VK_BACK:   return 41;
        case VK_LEFT:   return 42;
        case VK_RIGHT:  return 43;
        case VK_UP:     return 44;
        case VK_DOWN:   return 45;
        case VK_LSHIFT: return 46;
        case VK_RSHIFT: return 47;
        case VK_SHIFT: {
            UINT sc = (UINT)((lp >> 16) & 0xFF);
            UINT ex = MapVirtualKeyA(sc, 3 /* MAPVK_VSC_TO_VK_EX */);
            return ex == VK_RSHIFT ? 47u : 46u;
        }
        case VK_LCONTROL: return 48;
        case VK_RCONTROL: return 49;
        case VK_CONTROL:  return (lp & (1L << 24)) ? 49u : 48u;
        case VK_LMENU:    return 50;
        case VK_RMENU:    return 51;
        case VK_MENU:     return (lp & (1L << 24)) ? 51u : 50u;
        default:
            if (vk >= VK_F1 && vk <= VK_F12) return (uint32_t)(52 + (vk - VK_F1));
            return 0;
    }
}

static inline uint32_t vx_win32_mods(void) {
    uint32_t m = 0;
    if (GetKeyState(VK_SHIFT) & 0x8000)   m |= 1u;
    if (GetKeyState(VK_CONTROL) & 0x8000) m |= 4u;
    if (GetKeyState(VK_MENU) & 0x8000)    m |= 8u;
    if ((GetKeyState(VK_LWIN) & 0x8000) || (GetKeyState(VK_RWIN) & 0x8000)) m |= 64u;
    return m;
}

static inline int vx_win32_utf8_to_wide(const char* src, wchar_t* dst, int dst_cap) {
    if (!src || !dst || dst_cap <= 0) return 0;
    int n = MultiByteToWideChar(CP_UTF8, 0, src, -1, dst, dst_cap);
    if (n <= 0) {
        dst[0] = L'\0';
        return 0;
    }
    return n;
}

static LRESULT CALLBACK vx_win32_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    vx_window* w = (vx_window*)(uintptr_t)GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if (!w) return DefWindowProcW(hwnd, msg, wp, lp);

    switch (msg) {
        case WM_CLOSE: {
            w->open = false;
            vx_win_event e = {0};
            e.kind = VX_EV_CLOSED;
            vx_win_push_event(w, e);
            return 0;
        }
        case WM_DESTROY: {
            w->open = false;
            return 0;
        }
        case WM_ERASEBKGND:
            return 1;
        case WM_INPUT:
            vx_win32_raw_input(w, (HRAWINPUT)lp);
            return DefWindowProcW(hwnd, msg, wp, lp);
        case WM_SETCURSOR:
            if ((lp & 0xFFFF) == HTCLIENT) {
                vx_win32_update_cursor(w);
                return TRUE;
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        case WM_SIZE: {
            uint32_t nw = (uint32_t)(lp & 0xFFFFu);
            uint32_t nh = (uint32_t)((lp >> 16) & 0xFFFFu);
            if (nw > 0 && nh > 0 && (nw != w->width || nh != w->height)) {
                w->width = nw;
                w->height = nh;
                vx_win_event e = {0};
                e.kind = VX_EV_RESIZED;
                e.u0 = nw;
                e.u1 = nh;
                vx_win_push_event(w, e);
            }
            vx_win32_apply_clip(w);
            return 0;
        }
        case WM_MOVE: {
            vx_win32_apply_clip(w);
            vx_win_event e = {0};
            e.kind = VX_EV_MOVED;
            e.i0 = (int32_t)(short)(lp & 0xFFFFu);
            e.i1 = (int32_t)(short)((lp >> 16) & 0xFFFFu);
            vx_win_push_event(w, e);
            return 0;
        }
        case WM_SETFOCUS:
        case WM_KILLFOCUS: {
            if (msg == WM_SETFOCUS) {
                vx_win32_apply_clip(w);
            } else {
                if (w->cursor_locked) ClipCursor(NULL);
                memset(w->keys, 0, sizeof(w->keys)); /* releases are not delivered while unfocused */
            }
            vx_win_event e = {0};
            e.kind = VX_EV_FOCUSED;
            e.u0 = (msg == WM_SETFOCUS) ? 1u : 0u;
            vx_win_push_event(w, e);
            return 0;
        }
        case WM_KEYDOWN:
        case WM_SYSKEYDOWN:
        case WM_KEYUP:
        case WM_SYSKEYUP: {
            bool down = (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN);
            uint32_t k = vx_win32_map_vk(wp, lp);
            if (k < VX_WIN_MAX_KEYS) w->keys[k] = down;
            vx_win_event e = {0};
            e.kind = down ? VX_EV_KEY_DOWN : VX_EV_KEY_UP;
            e.u0 = k;
            e.u1 = vx_win32_mods();
            e.i0 = (down && (lp & (1L << 30))) ? 1 : 0; /* previous state was down: auto-repeat */
            vx_win_push_event(w, e);
            if (msg == WM_SYSKEYDOWN && wp == VK_F4) {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            return 0;
        }
        case WM_CHAR: {
            vx_win_event e = {0};
            e.kind = VX_EV_CHAR;
            e.u0 = (uint32_t)wp;
            vx_win_push_event(w, e);
            return 0;
        }
        case WM_MOUSEMOVE: {
            if (w->cursor_locked) return 0; /* motion comes from WM_INPUT */
            float nx = (float)(short)(lp & 0xFFFFu);
            float ny = (float)(short)((lp >> 16) & 0xFFFFu);
            float dx = w->mouse_init ? (nx - w->mouse_x) : 0.0f;
            float dy = w->mouse_init ? (ny - w->mouse_y) : 0.0f;
            w->mouse_init = true;
            w->mouse_x = nx;
            w->mouse_y = ny;
            vx_win_event e = {0};
            e.kind = VX_EV_MOUSE_MOVE;
            e.f0 = nx;
            e.f1 = ny;
            e.f2 = dx;
            e.f3 = dy;
            vx_win_push_event(w, e);
            return 0;
        }
        case WM_LBUTTONDOWN:
        case WM_LBUTTONUP:
        case WM_RBUTTONDOWN:
        case WM_RBUTTONUP:
        case WM_MBUTTONDOWN:
        case WM_MBUTTONUP:
        case WM_XBUTTONDOWN:
        case WM_XBUTTONUP: {
            bool down = (msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN ||
                         msg == WM_MBUTTONDOWN || msg == WM_XBUTTONDOWN);
            uint32_t mb = 0;
            if (msg == WM_RBUTTONDOWN || msg == WM_RBUTTONUP) mb = 1;
            else if (msg == WM_MBUTTONDOWN || msg == WM_MBUTTONUP) mb = 2;
            else if (msg == WM_XBUTTONDOWN || msg == WM_XBUTTONUP) {
                mb = (((wp >> 16) & 0xFFFFu) == 1u) ? 3u : 4u;
            }
            float x = (float)(short)(lp & 0xFFFFu);
            float y = (float)(short)((lp >> 16) & 0xFFFFu);
            w->mouse_x = x;
            w->mouse_y = y;
            w->mouse_init = true;
            if (mb < 8) w->mouse_buttons[mb] = down;
            vx_win_event e = {0};
            e.kind = down ? VX_EV_MOUSE_DOWN : VX_EV_MOUSE_UP;
            e.u0 = mb;
            e.f0 = x;
            e.f1 = y;
            vx_win_push_event(w, e);
            return (msg == WM_XBUTTONDOWN || msg == WM_XBUTTONUP) ? TRUE : 0;
        }
        case WM_MOUSEWHEEL: {
            float dy = (float)(short)((wp >> 16) & 0xFFFFu) / 120.0f;
            vx_win_event e = {0};
            e.kind = VX_EV_MOUSE_WHEEL;
            e.f1 = dy;
            vx_win_push_event(w, e);
            return 0;
        }
        default:
            return DefWindowProcW(hwnd, msg, wp, lp);
    }
}
#endif

#if !defined(_WIN32) && !defined(__APPLE__)
/* X11 modifier bits, which `gpu.window.Modifiers` is decoded from. */
#define VX_MOD_SHIFT 1u
#define VX_MOD_CTRL  4u
#define VX_MOD_ALT   8u
#define VX_MOD_SUPER 64u

static inline void vx_win_push_char(vx_window* w, uint32_t codepoint) {
    /* Control characters are keys, not text. */
    if (codepoint < 0x20u || (codepoint >= 0x7Fu && codepoint < 0xA0u)) return;
    vx_win_event e = {0};
    e.kind = VX_EV_CHAR;
    e.u0 = codepoint;
    vx_win_push_event(w, e);
}

static inline void vx_win_push_utf8(vx_window* w, const char* text) {
    const unsigned char* p = (const unsigned char*)text;
    while (*p) {
        uint32_t cp = *p;
        int more = 0;
        if (cp >= 0xF0u) { cp &= 0x07u; more = 3; }
        else if (cp >= 0xE0u) { cp &= 0x0Fu; more = 2; }
        else if (cp >= 0xC0u) { cp &= 0x1Fu; more = 1; }
        p++;
        for (int i = 0; i < more && (*p & 0xC0u) == 0x80u; i++) cp = (cp << 6) | (*p++ & 0x3Fu);
        vx_win_push_char(w, cp);
    }
}

/* The `CharInput` events of one key press that produced `keysym` with modifiers `mods`. */
static inline void vx_win_text_input(vx_window* w, uint32_t keysym, uint32_t mods) {
    if (keysym == 0 || (mods & (VX_MOD_CTRL | VX_MOD_SUPER))) return;
    vx_xkb* x = &w->xkb;
    if (x->compose_state && x->compose_state_feed(x->compose_state, keysym) == 1 /* ACCEPTED */) {
        int status = x->compose_state_get_status(x->compose_state);
        if (status == 1 /* COMPOSING */) return;
        if (status == 2 /* COMPOSED */) {
            char buf[64];
            if (x->compose_state_get_utf8(x->compose_state, buf, sizeof(buf)) > 0) vx_win_push_utf8(w, buf);
            x->compose_state_reset(x->compose_state);
            return;
        }
        if (status == 3 /* CANCELLED */) {
            x->compose_state_reset(x->compose_state);
            return;
        }
    }
    uint32_t cp = 0;
    if (x->lib) cp = x->keysym_to_utf32(keysym);
    else if ((keysym >= 0x20u && keysym <= 0x7Eu) || (keysym >= 0xA0u && keysym <= 0xFFu)) cp = keysym;
    else if ((keysym & 0xFF000000u) == 0x01000000u) cp = keysym & 0x00FFFFFFu;
    if (cp) vx_win_push_char(w, cp);
}

static inline void vx_wl_push_resized(vx_window* w) {
    vx_win_event e = {0};
    e.kind = VX_EV_RESIZED;
    e.u0 = w->width;
    e.u1 = w->height;
    vx_win_push_event(w, e);
}

/* An opaque window says so, so that the alpha of its buffers cannot let the desktop show through. */
static inline void vx_wl_update_opaque_region(vx_window* w) {
    if ((w->flags & VX_WIN_TRANSPARENT) || !w->wl.wl_region_interface || !w->wl_surf) return;
    struct wl_proxy* region = w->wl.wl_proxy_marshal_constructor(
        w->wl_comp, 1u /* CREATE_REGION */, w->wl.wl_region_interface, NULL
    );
    if (!region) return;
    w->wl.wl_proxy_marshal(region, 1u /* WL_REGION_ADD */, 0, 0, (int32_t)w->width, (int32_t)w->height);
    w->wl.wl_proxy_marshal(w->wl_surf, 4u /* SET_OPAQUE_REGION */, region);
    w->wl.wl_proxy_marshal(region, 0u /* destroy */);
    w->wl.wl_proxy_destroy(region);
}

/* A high DPI window renders at the largest scale of the outputs it is on; before it is mapped, of
 * all outputs. */
static inline void vx_wl_update_scale(vx_window* w, bool notify) {
    if (!(w->flags & VX_WIN_HIGH_DPI) || !w->wl_surf) return;
    int32_t scale = 0, any = 1;
    for (uint32_t i = 0; i < w->wl_output_count; i++) {
        if (w->wl_outputs[i].entered && w->wl_outputs[i].scale > scale) scale = w->wl_outputs[i].scale;
        if (w->wl_outputs[i].scale > any) any = w->wl_outputs[i].scale;
    }
    if (scale == 0) scale = any;
    if ((uint32_t)scale == w->fb_scale) return;
    w->fb_scale = (uint32_t)scale;
    w->scale_factor = (float)scale;
    w->wl.wl_proxy_marshal(w->wl_surf, 8u /* SET_BUFFER_SCALE */, scale);
    if (notify) vx_wl_push_resized(w);
}

static inline void vx_wl_output_geometry(void* data, struct wl_proxy* output, int32_t x, int32_t y, int32_t pw, int32_t ph,
                                         int32_t subpixel, const char* make, const char* model, int32_t transform) {
    (void)data; (void)output; (void)x; (void)y; (void)pw; (void)ph; (void)subpixel; (void)make; (void)model; (void)transform;
}
static inline void vx_wl_output_mode(void* data, struct wl_proxy* output, uint32_t flags, int32_t w, int32_t h, int32_t refresh) {
    (void)data; (void)output; (void)flags; (void)w; (void)h; (void)refresh;
}
static inline void vx_wl_output_done(void* data, struct wl_proxy* output) {
    (void)output;
    vx_wl_update_scale((vx_window*)data, true);
}
static inline void vx_wl_output_scale(void* data, struct wl_proxy* output, int32_t factor) {
    vx_window* w = (vx_window*)data;
    for (uint32_t i = 0; i < w->wl_output_count; i++) {
        if (w->wl_outputs[i].proxy == output) w->wl_outputs[i].scale = factor;
    }
}

static inline void vx_wl_surface_output(vx_window* w, struct wl_proxy* output, bool entered) {
    for (uint32_t i = 0; i < w->wl_output_count; i++) {
        if (w->wl_outputs[i].proxy == output) w->wl_outputs[i].entered = entered;
    }
    vx_wl_update_scale(w, true);
}
static inline void vx_wl_surface_enter(void* data, struct wl_proxy* surf, struct wl_proxy* output) {
    (void)surf;
    vx_wl_surface_output((vx_window*)data, output, true);
}
static inline void vx_wl_surface_leave(void* data, struct wl_proxy* surf, struct wl_proxy* output) {
    (void)surf;
    vx_wl_surface_output((vx_window*)data, output, false);
}

/* The compositor has the last word on who draws decorations. */
static inline void vx_wl_decoration_configure(void* data, struct wl_proxy* decoration, uint32_t mode) {
    (void)data; (void)decoration; (void)mode;
}

/* Fixes the size of a `VX_WIN_FIXED_SIZE` window at `width` x `height`; 0 x 0 frees it again. */
static inline void vx_wl_size_limits(vx_window* w, uint32_t width, uint32_t height) {
    if (!(w->flags & VX_WIN_FIXED_SIZE) || !w->wl_toplevel) return;
    w->wl.wl_proxy_marshal(w->wl_toplevel, 7u /* SET_MAX_SIZE */, (int32_t)width, (int32_t)height);
    w->wl.wl_proxy_marshal(w->wl_toplevel, 8u /* SET_MIN_SIZE */, (int32_t)width, (int32_t)height);
}

static inline void vx_wl_wm_ping(void* data, struct wl_proxy* wm_base, uint32_t serial) {
    vx_window* w = (vx_window*)data;
    w->wl.wl_proxy_marshal(wm_base, 3u /* XDG_WM_BASE_PONG */, serial);
}

static inline void vx_wl_xdg_surf_configure(void* data, struct wl_proxy* xdg_surf, uint32_t serial) {
    vx_window* w = (vx_window*)data;
    w->wl.wl_proxy_marshal(xdg_surf, 4u /* XDG_SURFACE_ACK_CONFIGURE */, serial);
    w->wl_configured = true;
}

static inline void vx_wl_toplevel_configure(void* data, struct wl_proxy* tl, int32_t width, int32_t height, vx_wl_array* states) {
    (void)tl; (void)states;
    vx_window* w = (vx_window*)data;
    /* A zero size leaves the choice to us: after fullscreen, restore the windowed size. */
    if (width == 0 && height == 0 && !w->fullscreen && w->windowed_width > 0) {
        width = (int32_t)w->windowed_width;
        height = (int32_t)w->windowed_height;
        w->windowed_width = 0;
    }
    if (width > 0 && height > 0) {
        uint32_t nw = (uint32_t)width;
        uint32_t nh = (uint32_t)height;
        if (nw != w->width || nh != w->height) {
            w->width = nw;
            w->height = nh;
            vx_wl_update_opaque_region(w);
            vx_wl_push_resized(w);
        }
    }
}

static inline void vx_wl_toplevel_close(void* data, struct wl_proxy* tl) {
    (void)tl;
    vx_window* w = (vx_window*)data;
    w->open = false;
    vx_win_event e = {0};
    e.kind = VX_EV_CLOSED;
    vx_win_push_event(w, e);
}

/* The cursor is ours to set only while the pointer is over the surface. */
static inline void vx_wl_apply_cursor(vx_window* w) {
    static const uint32_t shapes[VX_CURSOR_COUNT] = { 1, 4, 9, 8, 13, 27, 26, 15 };
    if (!w->wl_pointer || !w->wl_pointer_inside) return;
    if (w->cursor_hidden) {
        w->wl.wl_proxy_marshal(w->wl_pointer, 0u /* WL_POINTER_SET_CURSOR */, w->wl_enter_serial, NULL, 0, 0);
        return;
    }
    if (!w->wl_cursor_mgr) return;
    if (!w->wl_cursor_dev) {
        w->wl_cursor_dev = w->wl.wl_proxy_marshal_constructor(
            w->wl_cursor_mgr, 1u /* GET_POINTER */, &vx_cursor_device_interface, NULL, w->wl_pointer
        );
    }
    if (w->wl_cursor_dev) {
        w->wl.wl_proxy_marshal(w->wl_cursor_dev, 1u /* SET_SHAPE */, w->wl_enter_serial, shapes[w->cursor_icon]);
    }
}

static inline void vx_wl_lock_locked(void* data, struct wl_proxy* lock) {
    (void)lock;
    ((vx_window*)data)->wl_lock_active = true;
}
static inline void vx_wl_lock_unlocked(void* data, struct wl_proxy* lock) {
    (void)lock;
    ((vx_window*)data)->wl_lock_active = false;
}

static inline void vx_wl_relative_motion(void* data, struct wl_proxy* rel, uint32_t time_hi, uint32_t time_lo,
                                         int32_t dx, int32_t dy, int32_t raw_dx, int32_t raw_dy) {
    (void)rel; (void)time_hi; (void)time_lo; (void)dx; (void)dy;
    vx_window* w = (vx_window*)data;
    if (w->wl_lock_active) vx_win_push_motion(w, (float)raw_dx / 256.0f, (float)raw_dy / 256.0f);
}

static inline void vx_wl_destroy_object(vx_window* w, struct wl_proxy** object) {
    if (!*object) return;
    w->wl.wl_proxy_marshal(*object, 0u /* destroy */);
    w->wl.wl_proxy_destroy(*object);
    *object = NULL;
}

static inline void vx_wl_unlock(vx_window* w) {
    vx_wl_destroy_object(w, &w->wl_relative);
    vx_wl_destroy_object(w, &w->wl_locked);
    w->wl_lock_active = false;
}

static inline bool vx_wl_lock(vx_window* w) {
    if (w->wl_locked) return true;
    if (!w->wl_constraints || !w->wl_relative_mgr || !w->wl_pointer) return false;
    w->wl_relative = w->wl.wl_proxy_marshal_constructor(
        w->wl_relative_mgr, 1u /* GET_RELATIVE_POINTER */, &vx_relative_pointer_interface, NULL, w->wl_pointer
    );
    /* A persistent lock: the compositor releases it on focus loss and takes it again afterwards. */
    w->wl_locked = w->wl.wl_proxy_marshal_constructor(
        w->wl_constraints, 1u /* LOCK_POINTER */, &vx_locked_pointer_interface, NULL,
        w->wl_surf, w->wl_pointer, NULL, 2u
    );
    if (!w->wl_relative || !w->wl_locked) {
        vx_wl_unlock(w);
        return false;
    }
    static void (*rel_fns[1])(void);
    void* r0 = (void*)vx_wl_relative_motion; memcpy(&rel_fns[0], &r0, sizeof(void*));
    w->wl.wl_proxy_add_listener(w->wl_relative, rel_fns, w);
    static void (*lock_fns[2])(void);
    void* l0 = (void*)vx_wl_lock_locked;   memcpy(&lock_fns[0], &l0, sizeof(void*));
    void* l1 = (void*)vx_wl_lock_unlocked; memcpy(&lock_fns[1], &l1, sizeof(void*));
    w->wl.wl_proxy_add_listener(w->wl_locked, lock_fns, w);
    return true;
}

static inline int64_t vx_wl_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* The keysym of evdev key `code` under the current layout and modifiers, 0 without a keymap. */
static inline uint32_t vx_wl_keysym(vx_window* w, uint32_t code) {
    return w->xkb.state ? w->xkb.state_key_get_one_sym(w->xkb.state, code + 8u) : 0u;
}

/* Wayland leaves key repeat to the client. */
static inline void vx_wl_repeat_keys(vx_window* w) {
    if (w->repeat_code == 0 || w->repeat_rate <= 0) return;
    int64_t now = vx_wl_now_ms();
    int64_t interval = 1000 / w->repeat_rate;
    if (interval < 1) interval = 1;
    for (int i = 0; i < 4 && now >= w->repeat_next_ms; i++) {
        vx_win_event e = {0};
        e.kind = VX_EV_KEY_DOWN;
        e.u0 = w->repeat_key;
        e.u1 = w->wl_mods;
        e.i0 = 1;
        vx_win_push_event(w, e);
        vx_win_text_input(w, vx_wl_keysym(w, w->repeat_code), w->wl_mods);
        w->repeat_next_ms += interval;
    }
    /* After a long stall, drop the backlog instead of replaying it. */
    if (now >= w->repeat_next_ms) w->repeat_next_ms = now + interval;
}

static inline void vx_wl_ptr_enter(void* data, struct wl_proxy* ptr, uint32_t serial, struct wl_proxy* surf, int32_t sx, int32_t sy) {
    (void)ptr; (void)surf;
    vx_window* w = (vx_window*)data;
    w->wl_pointer_inside = true;
    w->wl_enter_serial = serial;
    vx_wl_apply_cursor(w);
    w->mouse_x = (float)sx / 256.0f;
    w->mouse_y = (float)sy / 256.0f;
}

static inline void vx_wl_ptr_leave(void* data, struct wl_proxy* ptr, uint32_t serial, struct wl_proxy* surf) {
    (void)ptr; (void)serial; (void)surf;
    ((vx_window*)data)->wl_pointer_inside = false;
}

static inline void vx_wl_ptr_motion(void* data, struct wl_proxy* ptr, uint32_t time, int32_t sx, int32_t sy) {
    (void)ptr; (void)time;
    vx_window* w = (vx_window*)data;
    float nx = (float)sx / 256.0f;
    float ny = (float)sy / 256.0f;
    float dx = nx - w->mouse_x;
    float dy = ny - w->mouse_y;
    w->mouse_x = nx;
    w->mouse_y = ny;
    vx_win_event e = {0};
    e.kind = VX_EV_MOUSE_MOVE;
    e.f0 = nx; e.f1 = ny; e.f2 = dx; e.f3 = dy;
    vx_win_push_event(w, e);
}

static inline void vx_wl_ptr_button(void* data, struct wl_proxy* ptr, uint32_t serial, uint32_t time, uint32_t btn, uint32_t state) {
    (void)ptr; (void)serial; (void)time;
    vx_window* w = (vx_window*)data;
    bool down = (state != 0u);
    uint32_t mb = (btn == 0x110u) ? 0u : (btn == 0x111u) ? 1u : (btn == 0x112u) ? 2u : 3u;
    if (mb < 8) w->mouse_buttons[mb] = down;
    vx_win_event e = {0};
    e.kind = down ? VX_EV_MOUSE_DOWN : VX_EV_MOUSE_UP;
    e.u0 = mb;
    e.f0 = w->mouse_x;
    e.f1 = w->mouse_y;
    vx_win_push_event(w, e);
}

static inline void vx_wl_ptr_axis(void* data, struct wl_proxy* ptr, uint32_t time, uint32_t axis, int32_t value) {
    (void)ptr; (void)time;
    vx_window* w = (vx_window*)data;
    vx_win_event e = {0};
    e.kind = VX_EV_MOUSE_WHEEL;
    float v = -(float)value / 256.0f;
    if (axis == 0u) e.f1 = v; else e.f0 = v;
    vx_win_push_event(w, e);
}

static inline void vx_wl_ptr_frame(void* data, struct wl_proxy* ptr) { (void)data; (void)ptr; }
static inline void vx_wl_ptr_axis_source(void* data, struct wl_proxy* ptr, uint32_t src) { (void)data; (void)ptr; (void)src; }
static inline void vx_wl_ptr_axis_stop(void* data, struct wl_proxy* ptr, uint32_t time, uint32_t axis) { (void)data; (void)ptr; (void)time; (void)axis; }
static inline void vx_wl_ptr_axis_discrete(void* data, struct wl_proxy* ptr, uint32_t axis, int32_t disc) { (void)data; (void)ptr; (void)axis; (void)disc; }

static inline void vx_wl_kb_keymap(void* data, struct wl_proxy* kb, uint32_t fmt, int32_t fd, uint32_t size) {
    (void)kb;
    vx_window* w = (vx_window*)data;
    vx_xkb* x = &w->xkb;
    if (fd < 0) return;
    if (x->lib && fmt == 1u /* XKB_V1 */ && size > 0) {
        void* text = mmap(NULL, size, PROT_READ, MAP_PRIVATE, fd, 0);
        if (text != MAP_FAILED) {
            void* keymap = x->keymap_new_from_string(x->context, (const char*)text, 1 /* TEXT_V1 */, 0);
            munmap(text, size);
            void* state = keymap ? x->state_new(keymap) : NULL;
            if (state) {
                if (x->state) x->state_unref(x->state);
                if (x->keymap) x->keymap_unref(x->keymap);
                x->keymap = keymap;
                x->state = state;
            } else if (keymap) {
                x->keymap_unref(keymap);
            }
        }
    }
    extern int close(int);
    close(fd);
}
static inline void vx_wl_kb_enter(void* data, struct wl_proxy* kb, uint32_t serial, struct wl_proxy* surf, vx_wl_array* keys) {
    (void)kb; (void)serial; (void)surf; (void)keys;
    vx_window* w = (vx_window*)data;
    vx_win_event e = {0};
    e.kind = VX_EV_FOCUSED;
    e.u0 = 1u;
    vx_win_push_event(w, e);
}
static inline void vx_wl_kb_leave(void* data, struct wl_proxy* kb, uint32_t serial, struct wl_proxy* surf) {
    (void)kb; (void)serial; (void)surf;
    vx_window* w = (vx_window*)data;
    w->repeat_code = 0;
    memset(w->keys, 0, sizeof(w->keys)); /* releases are not delivered while unfocused */
    vx_win_event e = {0};
    e.kind = VX_EV_FOCUSED;
    e.u0 = 0u;
    vx_win_push_event(w, e);
}
static inline void vx_wl_kb_key(void* data, struct wl_proxy* kb, uint32_t serial, uint32_t time, uint32_t key, uint32_t state) {
    (void)kb; (void)serial; (void)time;
    vx_window* w = (vx_window*)data;
    uint32_t k = vx_wl_map_evdev_key(key);
    bool down = (state != 0u);
    if (k != 0u && k < VX_WIN_MAX_KEYS) w->keys[k] = down;
    bool modifier = k >= 46u && k <= 51u;
    if (down && !modifier) {
        w->repeat_code = key;
        w->repeat_key = k;
        w->repeat_next_ms = vx_wl_now_ms() + w->repeat_delay;
    } else if (!down && key == w->repeat_code) {
        w->repeat_code = 0;
    }
    vx_win_event e = {0};
    e.kind = down ? VX_EV_KEY_DOWN : VX_EV_KEY_UP;
    e.u0 = k;
    e.u1 = w->wl_mods;
    vx_win_push_event(w, e);
    if (down && !modifier) vx_win_text_input(w, vx_wl_keysym(w, key), w->wl_mods);
}
static inline void vx_wl_kb_modifiers(void* data, struct wl_proxy* kb, uint32_t serial, uint32_t dep, uint32_t lat, uint32_t lck, uint32_t grp) {
    (void)kb; (void)serial;
    vx_window* w = (vx_window*)data;
    vx_xkb* x = &w->xkb;
    if (!x->state) return;
    x->state_update_mask(x->state, dep, lat, lck, 0, 0, grp);
    static const struct { const char* name; uint32_t bit; } mods[4] = {
        { "Shift", VX_MOD_SHIFT }, { "Control", VX_MOD_CTRL }, { "Mod1", VX_MOD_ALT }, { "Mod4", VX_MOD_SUPER }
    };
    w->wl_mods = 0;
    for (int i = 0; i < 4; i++) {
        if (x->state_mod_name_is_active(x->state, mods[i].name, 1 << 3 /* EFFECTIVE */) > 0) w->wl_mods |= mods[i].bit;
    }
}
static inline void vx_wl_kb_repeat_info(void* data, struct wl_proxy* kb, int32_t rate, int32_t delay) {
    (void)kb;
    vx_window* w = (vx_window*)data;
    w->repeat_rate = rate;
    w->repeat_delay = delay;
}

static inline void vx_wl_seat_caps(void* data, struct wl_proxy* seat, uint32_t caps) {
    vx_window* w = (vx_window*)data;
    if ((caps & 1u) && !w->wl_pointer && w->wl.wl_pointer_interface) {
        w->wl_pointer = w->wl.wl_proxy_marshal_constructor(
            seat, 0u /* WL_SEAT_GET_POINTER */, w->wl.wl_pointer_interface, NULL
        );
        if (w->wl_pointer) {
            static void (*ptr_fns[9])(void);
            void* p0 = (void*)vx_wl_ptr_enter;         memcpy(&ptr_fns[0], &p0, sizeof(void*));
            void* p1 = (void*)vx_wl_ptr_leave;         memcpy(&ptr_fns[1], &p1, sizeof(void*));
            void* p2 = (void*)vx_wl_ptr_motion;        memcpy(&ptr_fns[2], &p2, sizeof(void*));
            void* p3 = (void*)vx_wl_ptr_button;        memcpy(&ptr_fns[3], &p3, sizeof(void*));
            void* p4 = (void*)vx_wl_ptr_axis;          memcpy(&ptr_fns[4], &p4, sizeof(void*));
            void* p5 = (void*)vx_wl_ptr_frame;         memcpy(&ptr_fns[5], &p5, sizeof(void*));
            void* p6 = (void*)vx_wl_ptr_axis_source;   memcpy(&ptr_fns[6], &p6, sizeof(void*));
            void* p7 = (void*)vx_wl_ptr_axis_stop;     memcpy(&ptr_fns[7], &p7, sizeof(void*));
            void* p8 = (void*)vx_wl_ptr_axis_discrete; memcpy(&ptr_fns[8], &p8, sizeof(void*));
            w->wl.wl_proxy_add_listener(w->wl_pointer, ptr_fns, w);
        }
    }
    if ((caps & 2u) && !w->wl_keyboard && w->wl.wl_keyboard_interface) {
        w->wl_keyboard = w->wl.wl_proxy_marshal_constructor(
            seat, 1u /* WL_SEAT_GET_KEYBOARD */, w->wl.wl_keyboard_interface, NULL
        );
        if (w->wl_keyboard) {
            static void (*kb_fns[6])(void);
            void* k0 = (void*)vx_wl_kb_keymap;      memcpy(&kb_fns[0], &k0, sizeof(void*));
            void* k1 = (void*)vx_wl_kb_enter;       memcpy(&kb_fns[1], &k1, sizeof(void*));
            void* k2 = (void*)vx_wl_kb_leave;       memcpy(&kb_fns[2], &k2, sizeof(void*));
            void* k3 = (void*)vx_wl_kb_key;         memcpy(&kb_fns[3], &k3, sizeof(void*));
            void* k4 = (void*)vx_wl_kb_modifiers;   memcpy(&kb_fns[4], &k4, sizeof(void*));
            void* k5 = (void*)vx_wl_kb_repeat_info; memcpy(&kb_fns[5], &k5, sizeof(void*));
            w->wl.wl_proxy_add_listener(w->wl_keyboard, kb_fns, w);
        }
    }
}

static inline void vx_wl_seat_name(void* data, struct wl_proxy* seat, const char* name) {
    (void)data; (void)seat; (void)name;
}

static inline void vx_wl_reg_global(void* data, struct wl_proxy* reg, uint32_t name, const char* iface, uint32_t version) {
    vx_window* w = (vx_window*)data;
    if (strcmp(iface, "wl_compositor") == 0 && !w->wl_comp) {
        uint32_t ver = version < 4u ? version : 4u;
        w->wl_comp = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u /* WL_REGISTRY_BIND */, w->wl.wl_compositor_interface, ver, name, iface, ver, NULL
        );
    } else if (strcmp(iface, "xdg_wm_base") == 0 && !w->wl_wm_base) {
        w->wl_wm_base = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, &vx_xdg_wm_base_interface, 1u, name, iface, 1u, NULL
        );
        if (w->wl_wm_base) {
            static void (*wm_fns[1])(void);
            void* f0 = (void*)vx_wl_wm_ping;
            memcpy(&wm_fns[0], &f0, sizeof(void*));
            w->wl.wl_proxy_add_listener(w->wl_wm_base, wm_fns, w);
        }
    } else if (strcmp(iface, "zxdg_decoration_manager_v1") == 0 && !w->wl_decoration_mgr) {
        w->wl_decoration_mgr = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, &vx_decoration_manager_interface, 1u, name, iface, 1u, NULL
        );
    } else if (strcmp(iface, "wl_output") == 0 && version >= 2u && w->wl.wl_output_interface &&
               w->wl_output_count < VX_WIN_MAX_OUTPUTS) {
        struct wl_proxy* output = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, w->wl.wl_output_interface, 2u, name, iface, 2u, NULL
        );
        if (output) {
            uint32_t i = w->wl_output_count++;
            w->wl_outputs[i].proxy = output;
            w->wl_outputs[i].scale = 1;
            static void (*out_fns[4])(void);
            void* o0 = (void*)vx_wl_output_geometry; memcpy(&out_fns[0], &o0, sizeof(void*));
            void* o1 = (void*)vx_wl_output_mode;     memcpy(&out_fns[1], &o1, sizeof(void*));
            void* o2 = (void*)vx_wl_output_done;     memcpy(&out_fns[2], &o2, sizeof(void*));
            void* o3 = (void*)vx_wl_output_scale;    memcpy(&out_fns[3], &o3, sizeof(void*));
            w->wl.wl_proxy_add_listener(output, out_fns, w);
        }
    } else if (strcmp(iface, "zwp_pointer_constraints_v1") == 0 && !w->wl_constraints) {
        w->wl_constraints = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, &vx_pointer_constraints_interface, 1u, name, iface, 1u, NULL
        );
    } else if (strcmp(iface, "zwp_relative_pointer_manager_v1") == 0 && !w->wl_relative_mgr) {
        w->wl_relative_mgr = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, &vx_relative_manager_interface, 1u, name, iface, 1u, NULL
        );
    } else if (strcmp(iface, "wp_cursor_shape_manager_v1") == 0 && !w->wl_cursor_mgr) {
        w->wl_cursor_mgr = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, &vx_cursor_manager_interface, 1u, name, iface, 1u, NULL
        );
    } else if (strcmp(iface, "wl_seat") == 0 && !w->wl_seat && w->wl.wl_seat_interface) {
        uint32_t ver = version < 5u ? version : 5u;
        w->wl_seat = w->wl.wl_proxy_marshal_constructor_versioned(
            reg, 0u, w->wl.wl_seat_interface, ver, name, iface, ver, NULL
        );
        if (w->wl_seat) {
            static void (*seat_fns[2])(void);
            void* s0 = (void*)vx_wl_seat_caps; memcpy(&seat_fns[0], &s0, sizeof(void*));
            void* s1 = (void*)vx_wl_seat_name; memcpy(&seat_fns[1], &s1, sizeof(void*));
            w->wl.wl_proxy_add_listener(w->wl_seat, seat_fns, w);
        }
    }
}

static inline void vx_wl_reg_remove(void* data, struct wl_proxy* reg, uint32_t name) {
    (void)data; (void)reg; (void)name;
}

/* ---- X11 mouse lock, cursor and fullscreen ---- */

/* Asks for XInput2 raw motion; leaves `xi_opcode` 0 when the server or libXi cannot provide it. */
static inline void vx_x11_init_raw_motion(vx_window* w, vx_xid root) {
    int opcode = 0, first_event = 0, first_error = 0;
    if (!w->x11.xi_lib) return;
    if (!w->x11.XQueryExtension(w->x_dpy, "XInputExtension", &opcode, &first_event, &first_error)) return;
    int major = 2, minor = 2; /* 2.1+ delivers raw events even during pointer grabs */
    if (w->x11.XIQueryVersion(w->x_dpy, &major, &minor) != 0) return;
    unsigned char bits[3] = { 0, 0, 0 };
    bits[17 >> 3] |= (unsigned char)(1u << (17 & 7)); /* XI_RawMotion */
    vx_xi_event_mask mask = { 1 /* XIAllMasterDevices */, (int)sizeof(bits), bits };
    if (w->x11.XISelectEvents(w->x_dpy, root, &mask, 1) == 0) w->xi_opcode = opcode;
}

static inline void vx_x11_center_pointer(vx_window* w) {
    int cx = (int)(w->width / 2u);
    int cy = (int)(w->height / 2u);
    w->mouse_x = (float)cx;
    w->mouse_y = (float)cy;
    w->x11.XWarpPointer(w->x_dpy, 0, w->x_win, 0, 0, 0, 0, cx, cy);
}

/* Grabs the pointer once the window has focus; a grab can fail right after mapping, so poll retries. */
static inline void vx_x11_apply_lock(vx_window* w) {
    bool want = w->cursor_locked && w->x_focused;
    if (want && !w->x_grabbed) {
        unsigned int mask = (1u << 2) | (1u << 3) | (1u << 6); /* button press/release, motion */
        if (w->x11.XGrabPointer(w->x_dpy, w->x_win, 1, mask, 1, 1, w->x_win, 0, 0) == 0) {
            w->x_grabbed = true;
            vx_x11_center_pointer(w);
        }
    } else if (!want && w->x_grabbed) {
        w->x11.XUngrabPointer(w->x_dpy, 0);
        w->x_grabbed = false;
        w->x_motion_known = false;
    }
}

static inline void vx_x11_apply_cursor(vx_window* w) {
    /* X cursor font glyphs: hand2, xterm, crosshair, fleur, sb_v/h_double_arrow, X_cursor */
    static const unsigned int glyphs[VX_CURSOR_COUNT] = { 68, 60, 152, 34, 52, 116, 108, 0 };
    vx_xid cursor = 0;
    if (w->cursor_hidden) {
        if (!w->x_blank_cursor) {
            static const char empty[1] = { 0 };
            vx_xcolor black;
            memset(&black, 0, sizeof(black));
            vx_xid pixmap = w->x11.XCreateBitmapFromData(w->x_dpy, w->x_win, empty, 1, 1);
            w->x_blank_cursor = w->x11.XCreatePixmapCursor(w->x_dpy, pixmap, pixmap, &black, &black, 0, 0);
            w->x11.XFreePixmap(w->x_dpy, pixmap);
        }
        cursor = w->x_blank_cursor;
    } else if (w->cursor_icon != VX_CURSOR_DEFAULT) {
        uint32_t i = w->cursor_icon;
        if (!w->x_cursors[i]) w->x_cursors[i] = w->x11.XCreateFontCursor(w->x_dpy, glyphs[i]);
        cursor = w->x_cursors[i];
    }
    if (cursor) w->x11.XDefineCursor(w->x_dpy, w->x_win, cursor);
    else w->x11.XUndefineCursor(w->x_dpy, w->x_win);
}

/* Pins the minimum and maximum size of a `VX_WIN_FIXED_SIZE` window, or frees them: window
 * managers refuse to make a window with pinned sizes fullscreen. */
static inline void vx_x11_size_hints(vx_window* w, bool pinned, uint32_t width, uint32_t height) {
    if (!(w->flags & VX_WIN_FIXED_SIZE)) return;
    vx_xsize_hints hints;
    memset(&hints, 0, sizeof(hints));
    if (pinned) {
        hints.flags = (1L << 4) | (1L << 5); /* PMinSize | PMaxSize */
        hints.min_width = hints.max_width = (int)width;
        hints.min_height = hints.max_height = (int)height;
    }
    w->x11.XSetWMNormalHints(w->x_dpy, w->x_win, &hints);
}

/* `XStoreName` takes Latin-1; window managers read the UTF-8 `_NET_WM_NAME`. */
static inline void vx_x11_set_title(vx_window* w, const char* title) {
    w->x11.XStoreName(w->x_dpy, w->x_win, title);
    vx_atom name = w->x11.XInternAtom(w->x_dpy, "_NET_WM_NAME", 0);
    vx_atom utf8 = w->x11.XInternAtom(w->x_dpy, "UTF8_STRING", 0);
    w->x11.XChangeProperty(w->x_dpy, w->x_win, name, utf8, 8, 0 /* PropModeReplace */,
                           (const unsigned char*)title, (int)strlen(title));
}

static inline void vx_x11_remove_decorations(vx_window* w) {
    /* Motif hints: only the decorations field is meaningful, and it is none. */
    long hints[5] = { 2 /* MWM_HINTS_DECORATIONS */, 0, 0, 0, 0 };
    vx_atom motif = w->x11.XInternAtom(w->x_dpy, "_MOTIF_WM_HINTS", 0);
    w->x11.XChangeProperty(w->x_dpy, w->x_win, motif, motif, 32, 0 /* PropModeReplace */,
                           (const unsigned char*)hints, 5);
}

/* The desktop's UI scale from the `Xft.dpi` resource (96 dpi = 1.0). X11 sizes are pixels already. */
static inline float vx_x11_scale_factor(vx_window* w) {
    const char* resources = w->x11.XResourceManagerString(w->x_dpy);
    const char* at = resources ? strstr(resources, "Xft.dpi:") : NULL;
    if (!at) return 1.0f;
    double dpi = strtod(at + 8, NULL);
    return dpi >= 48.0 && dpi <= 960.0 ? (float)(dpi / 96.0) : 1.0f;
}

/* A window with a 32-bit visual, whose alpha a compositing window manager shows through; 0 when
 * the server has none. */
static inline vx_xid vx_x11_create_argb_window(vx_window* w, int screen, vx_xid root) {
    vx_xvisual_info info;
    memset(&info, 0, sizeof(info));
    if (!w->x11.XMatchVisualInfo(w->x_dpy, screen, 32, 4 /* TrueColor */, &info)) return 0;
    w->x_colormap = w->x11.XCreateColormap(w->x_dpy, root, info.visual, 0 /* AllocNone */);
    vx_xset_window_attributes attrs;
    memset(&attrs, 0, sizeof(attrs));
    attrs.colormap = w->x_colormap;
    unsigned long mask = (1UL << 1) | (1UL << 3) | (1UL << 13); /* back pixel, border pixel, colormap */
    return w->x11.XCreateWindow(w->x_dpy, root, 0, 0, w->width, w->height, 0, 32, 1 /* InputOutput */,
                                info.visual, mask, &attrs);
}

static inline void vx_x11_request_fullscreen(vx_window* w, bool fullscreen) {
    vx_xevent ev;
    memset(&ev, 0, sizeof(ev));
    ev.xclient.type = 33; /* ClientMessage */
    ev.xclient.window = w->x_win;
    ev.xclient.message_type = w->x11.XInternAtom(w->x_dpy, "_NET_WM_STATE", 0);
    ev.xclient.format = 32;
    ev.xclient.data.l[0] = fullscreen ? 1 : 0; /* _NET_WM_STATE_ADD / _REMOVE */
    ev.xclient.data.l[1] = (long)w->x11.XInternAtom(w->x_dpy, "_NET_WM_STATE_FULLSCREEN", 0);
    ev.xclient.data.l[3] = 1; /* a normal application */
    vx_xid root = w->x11.XRootWindow(w->x_dpy, w->x11.XDefaultScreen(w->x_dpy));
    w->x11.XSendEvent(w->x_dpy, root, 0, (1L << 19) | (1L << 20), &ev);
}

static inline void vx_x11_raw_motion(vx_window* w, vx_xevent* ev) {
    if (ev->xcookie.extension != w->xi_opcode || !w->x11.XGetEventData(w->x_dpy, &ev->xcookie)) return;
    if (ev->xcookie.evtype == 17 /* XI_RawMotion */ && w->x_grabbed) {
        const vx_xi_raw_event* raw = (const vx_xi_raw_event*)ev->xcookie.data;
        const double* value = raw->raw_values;
        double delta[2] = { 0.0, 0.0 };
        for (int axis = 0; axis < 2 && axis < raw->valuators.mask_len * 8; axis++) {
            if (raw->valuators.mask[axis >> 3] & (1u << (axis & 7))) delta[axis] = *value++;
        }
        /* While we hold the grab the server can send every raw event twice (once for the grab,
         * once for the root window selection): skip the identical second copy. */
        bool copy = w->xi_expect_copy && raw->time == w->xi_last_time && raw->serial == w->xi_last_serial &&
                    delta[0] == w->xi_last_delta[0] && delta[1] == w->xi_last_delta[1];
        w->xi_expect_copy = !copy;
        w->xi_last_time = raw->time;
        w->xi_last_serial = raw->serial;
        w->xi_last_delta[0] = delta[0];
        w->xi_last_delta[1] = delta[1];
        if (!copy && (delta[0] != 0.0 || delta[1] != 0.0)) vx_win_push_motion(w, (float)delta[0], (float)delta[1]);
    }
    w->x11.XFreeEventData(w->x_dpy, &ev->xcookie);
}
#endif


#if defined(__APPLE__)
/* macOS virtual key codes (kVK_*) -> `gpu.window.Key` numbering */
static inline uint32_t vx_cocoa_map_key(uint16_t kc) {
    static const uint8_t letters[26] = {
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E,
        0x2D, 0x1F, 0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
    };
    static const uint8_t digits[10] = { 0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19 };
    static const uint8_t fkeys[12] = { 0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F };
    for (uint32_t i = 0; i < 26; i++) if (letters[i] == kc) return 1 + i;
    for (uint32_t i = 0; i < 10; i++) if (digits[i] == kc) return 27 + i;
    for (uint32_t i = 0; i < 12; i++) if (fkeys[i] == kc) return 52 + i;
    switch (kc) {
        case 0x35: return 37; /* Escape */
        case 0x24: case 0x4C: return 38; /* Return / keypad Enter */
        case 0x31: return 39; /* Space */
        case 0x30: return 40; /* Tab */
        case 0x33: return 41; /* Delete (Backspace) */
        case 0x7B: return 42; /* Left */
        case 0x7C: return 43; /* Right */
        case 0x7E: return 44; /* Up */
        case 0x7D: return 45; /* Down */
        case 0x38: return 46; /* LShift */
        case 0x3C: return 47; /* RShift */
        case 0x3B: return 48; /* LCtrl */
        case 0x3E: return 49; /* RCtrl */
        case 0x3A: return 50; /* LOption */
        case 0x3D: return 51; /* ROption */
        default: return 0;
    }
}

/* NSEventModifierFlags -> shift=1, ctrl=4, alt=8, super=64 (same mask as Win32 / X11) */
static inline uint32_t vx_cocoa_mods(unsigned long flags) {
    uint32_t m = 0;
    if (flags & (1ul << 17)) m |= 1u;
    if (flags & (1ul << 18)) m |= 4u;
    if (flags & (1ul << 19)) m |= 8u;
    if (flags & (1ul << 20)) m |= 64u;
    return m;
}

/* Mouse position of `ev` in top-left-origin content-view pixels. */
static inline void vx_cocoa_mouse_pos(vx_window* w, vx_id ev, float* x, float* y) {
    vx_cg_point p = VX_MSG0(vx_cg_point, ev, "locationInWindow");
    p = VX_MSG2(vx_cg_point, w->ns_view, "convertPoint:fromView:", vx_cg_point, p, vx_id, NULL);
    vx_cg_rect b = vx_objc_msg_rect(w->ns_view, "bounds");
    *x = (float)(p.x * w->backing_scale);
    *y = (float)((b.size.h - p.y) * w->backing_scale);
}

/* Re-reads the content size / backing scale and queues a resize event when they changed. */
static inline void vx_cocoa_sync_size(vx_window* w, bool emit) {
    vx_cg_rect b = vx_objc_msg_rect(w->ns_view, "bounds");
    double scale = VX_MSG0(double, w->ns_window, "backingScaleFactor");
    if (scale <= 0.0) scale = 1.0;
    w->backing_scale = scale;
    uint32_t nw = (uint32_t)(b.size.w * scale + 0.5);
    uint32_t nh = (uint32_t)(b.size.h * scale + 0.5);
    if (nw == 0 || nh == 0 || (nw == w->width && nh == w->height)) return;
    w->width = nw;
    w->height = nh;
    if (emit) {
        vx_win_event e = {0};
        e.kind = VX_EV_RESIZED;
        e.u0 = nw;
        e.u1 = nh;
        vx_win_push_event(w, e);
    }
}

/* Translates one NSEvent; returns true when it must also be forwarded with `sendEvent:`. */
static inline bool vx_cocoa_handle_event(vx_window* w, vx_id ev) {
    unsigned long type = VX_MSG0(unsigned long, ev, "type");
    unsigned long flags = VX_MSG0(unsigned long, ev, "modifierFlags");
    switch (type) {
        case 10: /* KeyDown */
        case 11: { /* KeyUp */
            bool down = type == 10;
            uint16_t kc = VX_MSG0(unsigned short, ev, "keyCode");
            uint32_t k = vx_cocoa_map_key(kc);
            bool cmd = (flags & (1ul << 20)) != 0;
            if (down && cmd && (kc == 0x0C /* Q */ || kc == 0x0D /* W */)) {
                w->open = false;
                vx_win_event e = {0};
                e.kind = VX_EV_CLOSED;
                vx_win_push_event(w, e);
                return false;
            }
            if (k < VX_WIN_MAX_KEYS) w->keys[k] = down;
            vx_win_event e = {0};
            e.kind = down ? VX_EV_KEY_DOWN : VX_EV_KEY_UP;
            e.u0 = k;
            e.u1 = vx_cocoa_mods(flags);
            vx_win_push_event(w, e);
            if (down && !cmd) {
                const char* chars = VX_MSG0(const char*, VX_MSG0(vx_id, ev, "characters"), "UTF8String");
                const unsigned char* s = (const unsigned char*)(chars ? chars : "");
                while (*s) {
                    uint32_t cp = *s++;
                    int extra = cp >= 0xF0 ? 3 : cp >= 0xE0 ? 2 : cp >= 0xC0 ? 1 : 0;
                    if (extra) cp &= 0x3Fu >> extra;
                    for (int i = 0; i < extra && (*s & 0xC0) == 0x80; i++) cp = (cp << 6) | (*s++ & 0x3Fu);
                    if (cp == 0x7F) cp = 8; /* Backspace, as on Win32 */
                    if (cp >= 0xF700 && cp <= 0xF8FF) continue; /* function-key private use area */
                    vx_win_event ce = {0};
                    ce.kind = VX_EV_CHAR;
                    ce.u0 = cp;
                    vx_win_push_event(w, ce);
                }
            }
            return cmd; /* let AppKit see Cmd shortcuts; plain keys would only beep */
        }
        case 12: { /* FlagsChanged: modifier keys report no KeyDown / KeyUp */
            uint16_t kc = VX_MSG0(unsigned short, ev, "keyCode");
            uint32_t k = vx_cocoa_map_key(kc);
            /* NX_DEVICE* bits distinguish left / right modifiers */
            unsigned long bit = 0;
            switch (kc) {
                case 0x38: bit = 0x2; break;    /* LShift */
                case 0x3C: bit = 0x4; break;    /* RShift */
                case 0x3B: bit = 0x1; break;    /* LCtrl */
                case 0x3E: bit = 0x2000; break; /* RCtrl */
                case 0x3A: bit = 0x20; break;   /* LOption */
                case 0x3D: bit = 0x40; break;   /* ROption */
                default: break;
            }
            if (k == 0 || bit == 0) return true;
            bool down = (flags & bit) != 0;
            if (k < VX_WIN_MAX_KEYS) w->keys[k] = down;
            vx_win_event e = {0};
            e.kind = down ? VX_EV_KEY_DOWN : VX_EV_KEY_UP;
            e.u0 = k;
            e.u1 = vx_cocoa_mods(flags);
            vx_win_push_event(w, e);
            return true;
        }
        case 5: case 6: case 7: case 27: { /* MouseMoved, Left/Right/OtherMouseDragged */
            if (VX_MSG0(vx_id, ev, "window") != w->ns_window) return true;
            float nx, ny;
            vx_cocoa_mouse_pos(w, ev, &nx, &ny);
            vx_win_event e = {0};
            e.kind = VX_EV_MOUSE_MOVE;
            e.f0 = nx;
            e.f1 = ny;
            e.f2 = w->mouse_init ? nx - w->mouse_x : 0.0f;
            e.f3 = w->mouse_init ? ny - w->mouse_y : 0.0f;
            w->mouse_init = true;
            w->mouse_x = nx;
            w->mouse_y = ny;
            vx_win_push_event(w, e);
            return true;
        }
        case 1: case 2: case 3: case 4: case 25: case 26: { /* Left/Right/Other MouseDown/Up */
            if (VX_MSG0(vx_id, ev, "window") != w->ns_window) return true;
            bool down = type == 1 || type == 3 || type == 25;
            uint32_t mb = 0;
            if (type == 3 || type == 4) mb = 1;
            else if (type == 25 || type == 26) {
                long bn = VX_MSG0(long, ev, "buttonNumber");
                mb = bn == 2 ? 2u : bn == 3 ? 3u : 4u;
            }
            float x, y;
            vx_cocoa_mouse_pos(w, ev, &x, &y);
            vx_cg_rect b = vx_objc_msg_rect(w->ns_view, "bounds");
            /* Clicks on the title bar / outside the content area belong to the window manager */
            if (down && (y < 0.0f || y > (float)(b.size.h * w->backing_scale))) return true;
            w->mouse_x = x;
            w->mouse_y = y;
            w->mouse_init = true;
            if (mb < 8) w->mouse_buttons[mb] = down;
            vx_win_event e = {0};
            e.kind = down ? VX_EV_MOUSE_DOWN : VX_EV_MOUSE_UP;
            e.u0 = mb;
            e.f0 = x;
            e.f1 = y;
            vx_win_push_event(w, e);
            return true;
        }
        case 22: { /* ScrollWheel */
            double dx = VX_MSG0(double, ev, "scrollingDeltaX");
            double dy = VX_MSG0(double, ev, "scrollingDeltaY");
            /* Trackpads report pixel deltas; scale them to roughly one unit per wheel notch */
            if (VX_MSG0(bool, ev, "hasPreciseScrollingDeltas")) {
                dx /= 10.0;
                dy /= 10.0;
            }
            vx_win_event e = {0};
            e.kind = VX_EV_MOUSE_WHEEL;
            e.f0 = (float)dx;
            e.f1 = (float)dy;
            vx_win_push_event(w, e);
            return true;
        }
        default:
            return true;
    }
}
#endif
static inline vx_window* vx_window_create(
    const char* title,
    uint32_t width,
    uint32_t height,
    bool headless,
    uint32_t flags
) {
    vx_window* w = (vx_window*)calloc(1, sizeof(vx_window));
    if (!w) return NULL;
    w->open = true;
    w->width = width > 0 ? width : 800;
    w->height = height > 0 ? height : 600;
    w->scale_factor = 1.0f;
    w->headless = headless;
    w->flags = flags;
    w->fb_scale = 1;

    if (headless) return w;
#if !defined(_WIN32) && !defined(__APPLE__)
    w->repeat_rate = 25;
    w->repeat_delay = 600;
    vx_xkb_load(&w->xkb);
#endif

#if !defined(_WIN32) && !defined(__APPLE__)
    /* Use Wayland when requested (VEX_WAYLAND=1) or when DISPLAY is unavailable; otherwise use X11/XWayland.
     * Both X11 and native Wayland (xdg-shell + wl_seat pointer/keyboard) are supported on Linux. */
    if (getenv("WAYLAND_DISPLAY") && (getenv("VEX_WAYLAND") || !getenv("DISPLAY")) && vx_wl_load(&w->wl)) {
        w->wl_dpy = w->wl.wl_display_connect(NULL);
        if (w->wl_dpy) {
            w->wl_reg = w->wl.wl_proxy_marshal_constructor(
                (struct wl_proxy*)w->wl_dpy, 1u /* WL_DISPLAY_GET_REGISTRY */, w->wl.wl_registry_interface, NULL
            );
            if (w->wl_reg) {
                static void (*reg_fns[2])(void);
                void* r0 = (void*)vx_wl_reg_global; memcpy(&reg_fns[0], &r0, sizeof(void*));
                void* r1 = (void*)vx_wl_reg_remove; memcpy(&reg_fns[1], &r1, sizeof(void*));
                w->wl.wl_proxy_add_listener(w->wl_reg, reg_fns, w);
                w->wl.wl_display_roundtrip(w->wl_dpy);
                /* Second roundtrip to receive wl_seat capabilities */
                w->wl.wl_display_roundtrip(w->wl_dpy);
                if (w->wl_comp) {
                    w->wl_surf = w->wl.wl_proxy_marshal_constructor(
                        w->wl_comp, 0u /* WL_COMPOSITOR_CREATE_SURFACE */, w->wl.wl_surface_interface, NULL
                    );
                    if (w->wl_surf) {
                        static void (*surf_fns[2])(void);
                        void* s0 = (void*)vx_wl_surface_enter; memcpy(&surf_fns[0], &s0, sizeof(void*));
                        void* s1 = (void*)vx_wl_surface_leave; memcpy(&surf_fns[1], &s1, sizeof(void*));
                        w->wl.wl_proxy_add_listener(w->wl_surf, surf_fns, w);
                    }
                }
                if (w->wl_surf && w->wl_wm_base) {
                    w->wl_xdg_surf = w->wl.wl_proxy_marshal_constructor(
                        w->wl_wm_base, 2u /* XDG_WM_BASE_GET_XDG_SURFACE */, &vx_xdg_surface_interface, NULL, w->wl_surf
                    );
                    if (w->wl_xdg_surf) {
                        static void (*xs_fns[1])(void);
                        void* x0 = (void*)vx_wl_xdg_surf_configure;
                        memcpy(&xs_fns[0], &x0, sizeof(void*));
                        w->wl.wl_proxy_add_listener(w->wl_xdg_surf, xs_fns, w);
                        w->wl_toplevel = w->wl.wl_proxy_marshal_constructor(
                            w->wl_xdg_surf, 1u /* XDG_SURFACE_GET_TOPLEVEL */, &vx_xdg_toplevel_interface, NULL
                        );
                        if (w->wl_toplevel) {
                            static void (*tl_fns[2])(void);
                            void* t0 = (void*)vx_wl_toplevel_configure; memcpy(&tl_fns[0], &t0, sizeof(void*));
                            void* t1 = (void*)vx_wl_toplevel_close;     memcpy(&tl_fns[1], &t1, sizeof(void*));
                            w->wl.wl_proxy_add_listener(w->wl_toplevel, tl_fns, w);
                            if (title) {
                                w->wl.wl_proxy_marshal(w->wl_toplevel, 2u /* XDG_TOPLEVEL_SET_TITLE */, title);
                            }
                            w->wl.wl_proxy_marshal(w->wl_toplevel, 3u /* XDG_TOPLEVEL_SET_APP_ID */, "vex");
                            vx_wl_size_limits(w, w->width, w->height);
                            /* Without this protocol the compositor draws no decorations at all. */
                            if (w->wl_decoration_mgr) {
                                w->wl_decoration = w->wl.wl_proxy_marshal_constructor(
                                    w->wl_decoration_mgr, 1u /* GET_TOPLEVEL_DECORATION */,
                                    &vx_toplevel_decoration_interface, NULL, w->wl_toplevel
                                );
                                if (w->wl_decoration) {
                                    static void (*deco_fns[1])(void);
                                    void* d0 = (void*)vx_wl_decoration_configure;
                                    memcpy(&deco_fns[0], &d0, sizeof(void*));
                                    w->wl.wl_proxy_add_listener(w->wl_decoration, deco_fns, w);
                                    uint32_t mode = (w->flags & VX_WIN_BORDERLESS) ? 1u /* client */ : 2u /* server */;
                                    w->wl.wl_proxy_marshal(w->wl_decoration, 1u /* SET_MODE */, mode);
                                }
                            }
                            vx_wl_update_opaque_region(w);
                            vx_wl_update_scale(w, false);
                            w->wl.wl_proxy_marshal(w->wl_surf, 6u /* WL_SURFACE_COMMIT */);
                            w->wl.wl_display_roundtrip(w->wl_dpy);
                        }
                    }
                }
            }
            if (w->wl_surf) {
                w->wl.wl_display_flush(w->wl_dpy);
                w->is_wayland = true;
                return w;
            }
            if (w->wl_toplevel) w->wl.wl_proxy_destroy(w->wl_toplevel);
            if (w->wl_xdg_surf) w->wl.wl_proxy_destroy(w->wl_xdg_surf);
            if (w->wl_wm_base) w->wl.wl_proxy_destroy(w->wl_wm_base);
            if (w->wl_pointer) w->wl.wl_proxy_destroy(w->wl_pointer);
            if (w->wl_keyboard) w->wl.wl_proxy_destroy(w->wl_keyboard);
            if (w->wl_seat) w->wl.wl_proxy_destroy(w->wl_seat);
            if (w->wl_comp) w->wl.wl_proxy_destroy(w->wl_comp);
            if (w->wl_reg) w->wl.wl_proxy_destroy(w->wl_reg);
            w->wl.wl_display_disconnect(w->wl_dpy);
            w->wl_dpy = NULL;
        }
        dlclose(w->wl.lib);
        w->wl.lib = NULL;
    }
    if (vx_x11_load(&w->x11)) {
        w->x_dpy = w->x11.XOpenDisplay(NULL);
        if (w->x_dpy) {
            int scr = w->x11.XDefaultScreen(w->x_dpy);
            vx_xid root = w->x11.XRootWindow(w->x_dpy, scr);
            w->x_win = 0;
            if (w->flags & VX_WIN_TRANSPARENT) w->x_win = vx_x11_create_argb_window(w, scr, root);
            if (!w->x_win) {
                w->x_win = w->x11.XCreateSimpleWindow(
                    w->x_dpy, root, 0, 0, w->width, w->height, 0,
                    w->x11.XBlackPixel(w->x_dpy, scr),
                    w->x11.XBlackPixel(w->x_dpy, scr)
                );
            }
            long mask = (1L << 0) | (1L << 1) | (1L << 2) | (1L << 3) |
                        (1L << 6) | (1L << 17) | (1L << 21);
            w->x11.XSelectInput(w->x_dpy, w->x_win, mask);
            /* Held keys then repeat as presses without fake releases in between. */
            w->x11.XkbSetDetectableAutoRepeat(w->x_dpy, 1, NULL);
            vx_x11_init_raw_motion(w, root);
            w->wm_delete = w->x11.XInternAtom(w->x_dpy, "WM_DELETE_WINDOW", 0);
            w->x11.XSetWMProtocols(w->x_dpy, w->x_win, &w->wm_delete, 1);
            if (title) vx_x11_set_title(w, title);
            vx_x11_size_hints(w, true, w->width, w->height);
            if (w->flags & VX_WIN_BORDERLESS) vx_x11_remove_decorations(w);
            if (w->flags & VX_WIN_HIGH_DPI) w->scale_factor = vx_x11_scale_factor(w);
            w->x11.XMapWindow(w->x_dpy, w->x_win);
            w->x11.XFlush(w->x_dpy);
            return w;
        }
        dlclose(w->x11.lib);
        w->x11.lib = NULL;
    }
    /* Graceful fallback to headless if no display server is running */
    w->headless = true;
    return w;
#elif defined(_WIN32)
    w->hinst = GetModuleHandleW(NULL);
    const wchar_t* cls_name = L"VexGpuWindowClass";
    WNDCLASSEXW wc;
    memset(&wc, 0, sizeof(wc));
    wc.cbSize = sizeof(wc);
    if (!GetClassInfoExW(w->hinst, cls_name, &wc)) {
        memset(&wc, 0, sizeof(wc));
        wc.cbSize = sizeof(wc);
        wc.style = CS_HREDRAW | CS_VREDRAW | CS_OWNDC;
        wc.lpfnWndProc = vx_win32_wndproc;
        wc.hInstance = w->hinst;
        wc.hCursor = LoadCursorW(NULL, MAKEINTRESOURCEW(32512)); /* IDC_ARROW */
        wc.lpszClassName = cls_name;
        RegisterClassExW(&wc);
    }
    wchar_t wtitle[256];
    vx_win32_utf8_to_wide(title ? title : "Vex", wtitle, 256);
    DWORD style = WS_OVERLAPPEDWINDOW;
    RECT rc = { 0, 0, (LONG)w->width, (LONG)w->height };
    AdjustWindowRectEx(&rc, style, FALSE, 0);
    w->hwnd = CreateWindowExW(
        0, cls_name, wtitle, style,
        CW_USEDEFAULT, CW_USEDEFAULT, rc.right - rc.left, rc.bottom - rc.top,
        NULL, NULL, w->hinst, NULL
    );
    if (!w->hwnd) {
        w->headless = true;
        return w;
    }
    SetWindowLongPtrW(w->hwnd, GWLP_USERDATA, (LONG_PTR)(uintptr_t)w);
    ShowWindow(w->hwnd, SW_SHOW);
    UpdateWindow(w->hwnd);
    RECT cr;
    if (GetClientRect(w->hwnd, &cr)) {
        if (cr.right > cr.left) w->width = (uint32_t)(cr.right - cr.left);
        if (cr.bottom > cr.top) w->height = (uint32_t)(cr.bottom - cr.top);
    }
    return w;
#elif defined(__APPLE__)
    if (!vx_objc_load() || !vx_objc.appkit_lib) {
        w->headless = true;
        return w;
    }
    void* pool = vx_objc_pool_push();
    vx_id app = VX_MSG0(vx_id, VX_CLS("NSApplication"), "sharedApplication");
    static bool launched = false;
    if (!launched) {
        launched = true;
        /* Regular activation policy: Dock icon + key focus for an unbundled command-line binary */
        VX_MSG1(bool, app, "setActivationPolicy:", long, 0l);
        VX_MSG0(void, app, "finishLaunching");
    }
    vx_cg_rect r = { { 0.0, 0.0 }, { (double)w->width, (double)w->height } };
    unsigned long style = 1ul | 2ul | 4ul | 8ul; /* Titled | Closable | Miniaturizable | Resizable */
    vx_id win = VX_MSG0(vx_id, VX_CLS("NSWindow"), "alloc");
    win = VX_MSG4(vx_id, win, "initWithContentRect:styleMask:backing:defer:",
                  vx_cg_rect, r, unsigned long, style, unsigned long, 2ul /* Buffered */, bool, false);
    if (!win) {
        vx_objc_pool_pop(pool);
        w->headless = true;
        return w;
    }
    const char* t = title ? title : "Vex";
    VX_MSG1(void, win, "setReleasedWhenClosed:", bool, false);
    VX_MSG1(void, win, "setTitle:", vx_id, vx_objc_str(t, strlen(t)));
    VX_MSG1(void, win, "setAcceptsMouseMovedEvents:", bool, true);
    VX_MSG0(void, win, "center");
    VX_MSG1(void, win, "makeKeyAndOrderFront:", vx_id, NULL);
    VX_MSG1(void, app, "activateIgnoringOtherApps:", bool, true);
    w->ns_app = app;
    w->ns_window = win;
    w->ns_view = vx_objc_retain(VX_MSG0(vx_id, win, "contentView"));
    w->width = 0;
    w->height = 0;
    vx_cocoa_sync_size(w, false);
    w->focused = true;
    vx_objc_pool_pop(pool);
    return w;
#else
    (void)title;
    w->headless = true;
    return w;
#endif
}

static inline void vx_window_destroy(vx_window* w) {
    if (!w) return;
#if !defined(_WIN32) && !defined(__APPLE__)
    if (!w->headless && w->is_wayland && w->wl_dpy) {
        vx_wl_unlock(w);
        if (w->wl_decoration) vx_wl_destroy_object(w, &w->wl_decoration);
        if (w->wl_decoration_mgr) vx_wl_destroy_object(w, &w->wl_decoration_mgr);
        for (uint32_t i = 0; i < w->wl_output_count; i++) w->wl.wl_proxy_destroy(w->wl_outputs[i].proxy);
        vx_wl_destroy_object(w, &w->wl_cursor_dev);
        vx_wl_destroy_object(w, &w->wl_cursor_mgr);
        vx_wl_destroy_object(w, &w->wl_constraints);
        vx_wl_destroy_object(w, &w->wl_relative_mgr);
        if (w->wl_toplevel) w->wl.wl_proxy_destroy(w->wl_toplevel);
        if (w->wl_xdg_surf) w->wl.wl_proxy_destroy(w->wl_xdg_surf);
        if (w->wl_wm_base) w->wl.wl_proxy_destroy(w->wl_wm_base);
        if (w->wl_pointer) w->wl.wl_proxy_destroy(w->wl_pointer);
        if (w->wl_keyboard) w->wl.wl_proxy_destroy(w->wl_keyboard);
        if (w->wl_seat) w->wl.wl_proxy_destroy(w->wl_seat);
        if (w->wl_surf) w->wl.wl_proxy_destroy(w->wl_surf);
        if (w->wl_comp) w->wl.wl_proxy_destroy(w->wl_comp);
        if (w->wl_reg) w->wl.wl_proxy_destroy(w->wl_reg);
        w->wl.wl_display_disconnect(w->wl_dpy);
        if (w->wl.lib) dlclose(w->wl.lib);
    } else if (!w->headless && w->x_dpy) {
        for (uint32_t i = 0; i < VX_CURSOR_COUNT; i++) {
            if (w->x_cursors[i]) w->x11.XFreeCursor(w->x_dpy, w->x_cursors[i]);
        }
        if (w->x_blank_cursor) w->x11.XFreeCursor(w->x_dpy, w->x_blank_cursor);
        if (w->x_win) w->x11.XDestroyWindow(w->x_dpy, w->x_win);
        if (w->x_colormap) w->x11.XFreeColormap(w->x_dpy, w->x_colormap);
        w->x11.XCloseDisplay(w->x_dpy);
        /* After XCloseDisplay, which runs libXi's per-display cleanup. */
        if (w->x11.xi_lib) dlclose(w->x11.xi_lib);
        if (w->x11.lib) dlclose(w->x11.lib);
    }
    vx_xkb_unload(&w->xkb);
#elif defined(_WIN32)
    if (!w->headless && w->hwnd) {
        if (w->cursor_locked) {
            ClipCursor(NULL);
            vx_win32_register_raw_mouse(w->hwnd, false);
        }
        SetWindowLongPtrW(w->hwnd, GWLP_USERDATA, 0);
        DestroyWindow(w->hwnd);
        w->hwnd = NULL;
    }
#elif defined(__APPLE__)
    if (!w->headless && w->ns_window) {
        void* pool = vx_objc_pool_push();
        VX_MSG0(void, w->ns_window, "close");
        vx_objc_release(w->ns_view);
        vx_objc_release(w->ns_window);
        w->ns_view = NULL;
        w->ns_window = NULL;
        vx_objc_pool_pop(pool);
    }
#endif
    free(w);
}

static inline void vx_window_set_title(vx_window* w, const char* title) {
    if (!w || !title) return;
#if !defined(_WIN32) && !defined(__APPLE__)
    if (!w->headless && w->is_wayland && w->wl_toplevel) {
        w->wl.wl_proxy_marshal(w->wl_toplevel, 2u /* XDG_TOPLEVEL_SET_TITLE */, title);
        w->wl.wl_display_flush(w->wl_dpy);
    } else if (!w->headless && w->x_dpy && w->x_win) {
        vx_x11_set_title(w, title);
        w->x11.XFlush(w->x_dpy);
    }
#elif defined(_WIN32)
    if (!w->headless && w->hwnd) {
        wchar_t wtitle[256];
        vx_win32_utf8_to_wide(title, wtitle, 256);
        SetWindowTextW(w->hwnd, wtitle);
    }
#elif defined(__APPLE__)
    if (!w->headless && w->ns_window) {
        void* pool = vx_objc_pool_push();
        VX_MSG1(void, w->ns_window, "setTitle:", vx_id, vx_objc_str(title, strlen(title)));
        vx_objc_pool_pop(pool);
    }
#else
    (void)title;
#endif
}

/* Collects events into the queue. */
static inline void vx_window_pump(vx_window* w) {
#if !defined(_WIN32) && !defined(__APPLE__)
    if (w->is_wayland && w->wl_dpy) {
        w->wl.wl_display_dispatch_pending(w->wl_dpy);
        if (w->wl.wl_display_prepare_read(w->wl_dpy) == 0) {
            w->wl.wl_display_flush(w->wl_dpy);
            struct pollfd pfd = { w->wl.wl_display_get_fd(w->wl_dpy), POLLIN, 0 };
            if (poll(&pfd, 1, 0) > 0 && (pfd.revents & POLLIN)) {
                w->wl.wl_display_read_events(w->wl_dpy);
            } else {
                w->wl.wl_display_cancel_read(w->wl_dpy);
            }
        }
        w->wl.wl_display_dispatch_pending(w->wl_dpy);
        vx_wl_repeat_keys(w);
        w->wl.wl_display_flush(w->wl_dpy);
        return;
    }
    if (!w->x_dpy) return;
    while (w->x11.XPending(w->x_dpy) > 0) {
        vx_xevent ev;
        w->x11.XNextEvent(w->x_dpy, &ev);
        if (ev.type == 33) { /* ClientMessage */
            if ((vx_atom)ev.xclient.data.l[0] == w->wm_delete) {
                w->open = false;
                vx_win_event e = {0};
                e.kind = VX_EV_CLOSED;
                vx_win_push_event(w, e);
            }
        } else if (ev.type == 22) { /* ConfigureNotify */
            uint32_t nw = (uint32_t)ev.xconfigure.width;
            uint32_t nh = (uint32_t)ev.xconfigure.height;
            if (nw != w->width || nh != w->height) {
                w->width = nw;
                w->height = nh;
                vx_win_event e = {0};
                e.kind = VX_EV_RESIZED;
                e.u0 = nw;
                e.u1 = nh;
                vx_win_push_event(w, e);
            }
        } else if (ev.type == 2 || ev.type == 3) { /* KeyPress / KeyRelease */
            unsigned long ks = w->x11.XLookupKeysym(&ev.xkey, 0);
            uint32_t k = vx_x11_map_keysym(ks);
            bool down = (ev.type == 2);
            bool repeat = down && k != 0u && k < VX_WIN_MAX_KEYS && w->keys[k];
            if (k < VX_WIN_MAX_KEYS) w->keys[k] = down;
            vx_win_event e = {0};
            e.kind = down ? VX_EV_KEY_DOWN : VX_EV_KEY_UP;
            e.u0 = k;
            e.u1 = ev.xkey.state;
            e.i0 = repeat ? 1 : 0;
            vx_win_push_event(w, e);
            if (down) {
                /* The keysym with the layout, Shift and AltGr applied. */
                char unused[16];
                unsigned long sym = 0;
                w->x11.XLookupString(&ev.xkey, unused, (int)sizeof(unused), &sym, NULL);
                vx_win_text_input(w, (uint32_t)sym, ev.xkey.state);
            }
        } else if (ev.type == 4 || ev.type == 5) { /* ButtonPress / ButtonRelease */
            bool down = (ev.type == 4);
            uint32_t btn = ev.xbutton.button;
            if (btn == 4 || btn == 5) {
                if (down) {
                    vx_win_event e = {0};
                    e.kind = VX_EV_MOUSE_WHEEL;
                    e.f1 = (btn == 4) ? 1.0f : -1.0f;
                    vx_win_push_event(w, e);
                }
            } else {
                uint32_t mb = (btn == 1) ? 0u : (btn == 3) ? 1u : (btn == 2) ? 2u : 3u;
                if (mb < 8) w->mouse_buttons[mb] = down;
                vx_win_event e = {0};
                e.kind = down ? VX_EV_MOUSE_DOWN : VX_EV_MOUSE_UP;
                e.u0 = mb;
                e.f0 = (float)ev.xbutton.x;
                e.f1 = (float)ev.xbutton.y;
                vx_win_push_event(w, e);
            }
        } else if (ev.type == 6) { /* MotionNotify */
            if (w->x_grabbed) continue; /* locked: motion comes from XInput2 */
            float nx = (float)ev.xmotion.x;
            float ny = (float)ev.xmotion.y;
            float dx = w->x_motion_known ? nx - w->mouse_x : 0.0f;
            float dy = w->x_motion_known ? ny - w->mouse_y : 0.0f;
            w->x_motion_known = true;
            w->mouse_x = nx;
            w->mouse_y = ny;
            vx_win_push_motion(w, dx, dy);
        } else if (ev.type == 35) { /* GenericEvent */
            if (w->xi_opcode) vx_x11_raw_motion(w, &ev);
        } else if (ev.type == 9 || ev.type == 10) { /* FocusIn / FocusOut */
            if (ev.xfocus.mode == 1 || ev.xfocus.mode == 2) continue; /* caused by a grab */
            if (w->x_focused == (ev.type == 9)) continue;
            w->x_focused = ev.type == 9;
            if (!w->x_focused) memset(w->keys, 0, sizeof(w->keys));
            vx_x11_apply_lock(w);
            vx_win_event e = {0};
            e.kind = VX_EV_FOCUSED;
            e.u0 = (ev.type == 9) ? 1u : 0u;
            vx_win_push_event(w, e);
        }
    }
    if (w->cursor_locked) {
        vx_x11_apply_lock(w);
        if (w->x_grabbed) vx_x11_center_pointer(w); /* so that clicks stay inside the window */
        w->x11.XFlush(w->x_dpy);
    }
#elif defined(_WIN32)
    MSG msg;
    while (PeekMessageW(&msg, w->hwnd, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT) {
            w->open = false;
            vx_win_event e = {0};
            e.kind = VX_EV_CLOSED;
            vx_win_push_event(w, e);
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
#elif defined(__APPLE__)
    if (!w->ns_window) return;
    void* pool = vx_objc_pool_push();
    vx_id* mode_sym = (vx_id*)dlsym(vx_objc.foundation_lib, "NSDefaultRunLoopMode");
    vx_id mode = mode_sym && *mode_sym ? *mode_sym : vx_objc_str("kCFRunLoopDefaultMode", 21);
    vx_id distant_past = VX_MSG0(vx_id, VX_CLS("NSDate"), "distantPast");
    for (;;) {
        vx_id ev = VX_MSG4(vx_id, w->ns_app, "nextEventMatchingMask:untilDate:inMode:dequeue:",
                           unsigned long, ~0ul, vx_id, distant_past, vx_id, mode, bool, true);
        if (!ev) break;
        if (vx_cocoa_handle_event(w, ev)) VX_MSG1(void, w->ns_app, "sendEvent:", vx_id, ev);
    }
    VX_MSG0(void, w->ns_app, "updateWindows");
    if (w->open && !VX_MSG0(bool, w->ns_window, "isVisible") && !VX_MSG0(bool, w->ns_window, "isMiniaturized")) {
        /* The close button orders the window out (it is not released: setReleasedWhenClosed NO) */
        w->open = false;
        vx_win_event e = {0};
        e.kind = VX_EV_CLOSED;
        vx_win_push_event(w, e);
    }
    vx_cocoa_sync_size(w, true);
    bool focused = VX_MSG0(bool, w->ns_window, "isKeyWindow");
    if (focused != w->focused) {
        w->focused = focused;
        vx_win_event e = {0};
        e.kind = VX_EV_FOCUSED;
        e.u0 = focused ? 1u : 0u;
        vx_win_push_event(w, e);
    }
    vx_objc_pool_pop(pool);
#endif
}

static inline size_t vx_window_poll(vx_window* w) {
    if (!w) return 0;
    /* Drop only what the last poll returned. Events also arrive between polls: Win32 sends WM_SIZE
     * from inside SetWindowPos, for example while switching to fullscreen. */
    size_t kept = w->event_count - w->events_returned;
    memmove(w->events, w->events + w->events_returned, kept * sizeof(w->events[0]));
    w->event_count = kept;
    if (!w->headless) vx_window_pump(w);
    w->events_returned = w->event_count;
    return w->event_count;
}

static inline int64_t vx_win_now_ms(void) {
#if defined(_WIN32)
    return (int64_t)GetTickCount64();
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
#endif
}

/* Sleeps until the platform may have new input, at most `limit_ms` (-1: no limit). */
static inline void vx_window_block(vx_window* w, int64_t limit_ms) {
    if (limit_ms > 60000) limit_ms = 60000;
#if !defined(_WIN32) && !defined(__APPLE__)
    struct pollfd pfd = { -1, POLLIN, 0 };
    if (w->is_wayland && w->wl_dpy) {
        pfd.fd = w->wl.wl_display_get_fd(w->wl_dpy);
        /* Key repeat is ours to produce: wake up for the next one. */
        if (w->repeat_code != 0 && w->repeat_rate > 0) {
            int64_t next = w->repeat_next_ms - vx_win_now_ms();
            if (next < 0) next = 0;
            if (limit_ms < 0 || next < limit_ms) limit_ms = next;
        }
    } else if (w->x_dpy) {
        pfd.fd = w->x11.XConnectionNumber(w->x_dpy);
        /* A pending mouse lock is retried from the pump. */
        if (w->cursor_locked && !w->x_grabbed && w->x_focused && (limit_ms < 0 || limit_ms > 10)) limit_ms = 10;
    }
    if (poll(&pfd, 1, (int)limit_ms) > 0 && (pfd.revents & (POLLERR | POLLHUP))) {
        /* The display server is gone: without this, waiting would spin. */
        w->open = false;
        vx_win_event e = {0};
        e.kind = VX_EV_CLOSED;
        vx_win_push_event(w, e);
    }
#elif defined(_WIN32)
    (void)w;
    (void)MsgWaitForMultipleObjectsEx(0, NULL, limit_ms < 0 ? INFINITE : (DWORD)limit_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
#else
    (void)w;
    /* macOS: the pump does not block, so check again shortly. */
    struct timespec nap = { 0, (limit_ms >= 0 && limit_ms < 5 ? limit_ms : 5) * 1000000 };
    nanosleep(&nap, NULL);
#endif
}

/* `vx_window_poll` that first waits until there is at least one event, the window is closed or
 * `timeout_ms` passed (-1: no timeout). Headless windows never receive input and return at once. */
static inline size_t vx_window_wait(vx_window* w, int64_t timeout_ms) {
    if (!w) return 0;
    int64_t deadline = timeout_ms < 0 ? -1 : vx_win_now_ms() + timeout_ms;
    size_t n = vx_window_poll(w);
    while (n == 0 && w->open && !w->headless) {
        int64_t left = -1;
        if (deadline >= 0) {
            left = deadline - vx_win_now_ms();
            if (left <= 0) break;
        }
        vx_window_block(w, left);
        n = vx_window_poll(w);
    }
    return n;
}

/* The setters below return false when the platform cannot do it; headless windows only record the
 * state. TODO(macOS): implement them for Cocoa (CGAssociateMouseAndMouseCursorPosition,
 * NSCursor, toggleFullScreen:, NSEvent isARepeat); they need testing on a Mac. */

static inline bool vx_window_set_cursor_locked(vx_window* w, bool locked) {
    if (!w) return false;
    if (w->cursor_locked == locked) return true;
    if (w->headless) {
        w->cursor_locked = locked;
        return true;
    }
#if !defined(_WIN32) && !defined(__APPLE__)
    if (w->is_wayland) {
        if (locked && !vx_wl_lock(w)) return false;
        if (!locked) vx_wl_unlock(w);
        w->cursor_locked = locked;
        w->wl.wl_display_flush(w->wl_dpy);
        return true;
    }
    if (locked && !w->xi_opcode) return false;
    w->cursor_locked = locked;
    vx_x11_apply_lock(w);
    w->x11.XFlush(w->x_dpy);
    return true;
#elif defined(_WIN32)
    if (!vx_win32_register_raw_mouse(w->hwnd, locked) && locked) return false;
    w->cursor_locked = locked;
    w->raw_abs_known = false;
    w->mouse_init = false;
    if (locked) vx_win32_apply_clip(w);
    else ClipCursor(NULL);
    return true;
#else
    return false;
#endif
}

/* Applies `cursor_hidden` and `cursor_icon`. */
static inline bool vx_window_apply_cursor(vx_window* w) {
    if (w->headless) return true;
#if !defined(_WIN32) && !defined(__APPLE__)
    if (w->is_wayland) {
        vx_wl_apply_cursor(w);
        w->wl.wl_display_flush(w->wl_dpy);
    } else {
        vx_x11_apply_cursor(w);
        w->x11.XFlush(w->x_dpy);
    }
    return true;
#elif defined(_WIN32)
    POINT p;
    if (GetCursorPos(&p) && WindowFromPoint(p) == w->hwnd) vx_win32_update_cursor(w);
    return true;
#else
    return false;
#endif
}

/* Wayland needs the cursor-shape protocol to set an icon, or to bring a hidden cursor back. */
static inline bool vx_window_can_set_cursor(const vx_window* w) {
    if (w->headless) return true;
#if !defined(_WIN32) && !defined(__APPLE__)
    return !w->is_wayland || w->wl_cursor_mgr != NULL;
#elif defined(_WIN32)
    return true;
#else
    return false;
#endif
}

static inline bool vx_window_set_cursor_visible(vx_window* w, bool visible) {
    if (!w || !vx_window_can_set_cursor(w)) return false;
    w->cursor_hidden = !visible;
    return vx_window_apply_cursor(w);
}

static inline bool vx_window_set_cursor_icon(vx_window* w, uint32_t icon) {
    if (!w || icon >= VX_CURSOR_COUNT || !vx_window_can_set_cursor(w)) return false;
    w->cursor_icon = icon;
    return vx_window_apply_cursor(w);
}

static inline bool vx_window_set_fullscreen(vx_window* w, bool fullscreen) {
    if (!w) return false;
    if (w->fullscreen == fullscreen) return true;
    if (w->headless) {
        w->fullscreen = fullscreen;
        return true;
    }
#if !defined(_WIN32) && !defined(__APPLE__)
    w->fullscreen = fullscreen;
    if (w->is_wayland) {
        if (!w->wl_toplevel) return false;
        if (fullscreen) {
            vx_wl_size_limits(w, 0, 0);
            w->windowed_width = w->width;
            w->windowed_height = w->height;
            w->wl.wl_proxy_marshal(w->wl_toplevel, 11u /* SET_FULLSCREEN */, NULL);
        } else {
            w->wl.wl_proxy_marshal(w->wl_toplevel, 12u /* UNSET_FULLSCREEN */);
            vx_wl_size_limits(w, w->windowed_width, w->windowed_height);
        }
        w->wl.wl_display_flush(w->wl_dpy);
    } else {
        if (fullscreen) {
            w->windowed_width = w->width;
            w->windowed_height = w->height;
            vx_x11_size_hints(w, false, 0, 0);
        }
        vx_x11_request_fullscreen(w, fullscreen);
        if (!fullscreen) vx_x11_size_hints(w, true, w->windowed_width, w->windowed_height);
        w->x11.XFlush(w->x_dpy);
    }
    return true;
#elif defined(_WIN32)
    /* Borderless fullscreen on the window's current monitor. */
    if (fullscreen) {
        MONITORINFO mi;
        memset(&mi, 0, sizeof(mi));
        mi.cbSize = sizeof(mi);
        w->windowed_placement.length = sizeof(w->windowed_placement);
        if (!GetWindowPlacement(w->hwnd, &w->windowed_placement)) return false;
        if (!GetMonitorInfoW(MonitorFromWindow(w->hwnd, MONITOR_DEFAULTTONEAREST), &mi)) return false;
        w->windowed_style = GetWindowLongPtrW(w->hwnd, GWL_STYLE);
        w->fullscreen = true;
        SetWindowLongPtrW(w->hwnd, GWL_STYLE, w->windowed_style & ~(LONG_PTR)WS_OVERLAPPEDWINDOW);
        SetWindowPos(w->hwnd, HWND_TOP, mi.rcMonitor.left, mi.rcMonitor.top,
                     mi.rcMonitor.right - mi.rcMonitor.left, mi.rcMonitor.bottom - mi.rcMonitor.top,
                     SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    } else {
        w->fullscreen = false;
        SetWindowLongPtrW(w->hwnd, GWL_STYLE, w->windowed_style);
        SetWindowPlacement(w->hwnd, &w->windowed_placement);
        SetWindowPos(w->hwnd, NULL, 0, 0, 0, 0,
                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
    }
    return true;
#else
    return false;
#endif
}

static inline vx_win_event vx_window_event_at(const vx_window* w, size_t i) {
    vx_win_event empty = {0};
    if (!w || i >= w->event_count) return empty;
    return w->events[i];
}

static inline vx_win_native vx_window_native_surface(const vx_window* w) {
    vx_win_native ns = {0};
    if (!w) return ns;
    ns.width = w->width * w->fb_scale;
    ns.height = w->height * w->fb_scale;
    if (w->headless) {
        ns.kind = VX_WIN_SURFACE_NONE;
        return ns;
    }
#if !defined(_WIN32) && !defined(__APPLE__)
    if (w->is_wayland) {
        ns.kind = VX_WIN_SURFACE_WAYLAND;
        ns.display = (size_t)(uintptr_t)w->wl_dpy;
        ns.window = (size_t)(uintptr_t)w->wl_surf;
    } else {
        ns.kind = VX_WIN_SURFACE_X11;
        ns.display = (size_t)(uintptr_t)w->x_dpy;
        ns.window = (size_t)w->x_win;
    }
#elif defined(_WIN32)
    ns.kind = VX_WIN_SURFACE_WIN32;
    ns.display = (size_t)(uintptr_t)w->hinst;
    ns.window = (size_t)(uintptr_t)w->hwnd;
#elif defined(__APPLE__)
    ns.kind = VX_WIN_SURFACE_COCOA;
    ns.display = (size_t)(uintptr_t)w->ns_window;
    ns.window = (size_t)(uintptr_t)w->ns_view;
#endif
    return ns;
}

#endif /* VX_WINDOW_H */

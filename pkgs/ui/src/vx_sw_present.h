#ifndef VX_UI_SW_PRESENT_H
#define VX_UI_SW_PRESENT_H

#if !defined(_WIN32) && !defined(__APPLE__)
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>

typedef struct vx_sw_presenter {
    uint32_t kind;
    uintptr_t hwnd;
    uint8_t* bgra;
    size_t bgra_cap;
} vx_sw_presenter;

static inline int32_t vx_sw_init(vx_sw_presenter* p, uint32_t kind, uintptr_t display, uintptr_t window) {
    (void)display;
    memset(p, 0, sizeof(*p));
    p->kind = kind;
    p->hwnd = window;
    return 1;
}

static inline int32_t vx_sw_present(vx_sw_presenter* p, const uint8_t* rgba, uint32_t w, uint32_t h) {
    if (!p || !rgba || w == 0 || h == 0 || p->kind == 0) return 1;
    if (p->kind != 3 || !p->hwnd) return 0;
    size_t n = (size_t)w * (size_t)h;
    size_t bytes = n * 4;
    if (bytes > p->bgra_cap) {
        uint8_t* nb = (uint8_t*)realloc(p->bgra, bytes);
        if (!nb) return 0;
        p->bgra = nb;
        p->bgra_cap = bytes;
    }
    for (size_t i = 0; i < n; i++) {
        p->bgra[i * 4 + 0] = rgba[i * 4 + 2];
        p->bgra[i * 4 + 1] = rgba[i * 4 + 1];
        p->bgra[i * 4 + 2] = rgba[i * 4 + 0];
        p->bgra[i * 4 + 3] = 255;
    }
    HDC hdc = GetDC((HWND)p->hwnd);
    if (!hdc) return 0;
    BITMAPINFO bmi;
    memset(&bmi, 0, sizeof(bmi));
    bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth = (LONG)w;
    bmi.bmiHeader.biHeight = -(LONG)h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    typedef int (WINAPI *vx_stretch_dibits_fn)(
        HDC, int, int, int, int, int, int, int, int,
        const VOID*, const BITMAPINFO*, UINT, DWORD);
    static vx_stretch_dibits_fn p_stretch = NULL;
    if (!p_stretch) {
        HMODULE gdi = LoadLibraryA("gdi32.dll");
        if (gdi) p_stretch = (vx_stretch_dibits_fn)(void*)GetProcAddress(gdi, "StretchDIBits");
    }
    if (p_stretch) {
        p_stretch(hdc, 0, 0, (int)w, (int)h, 0, 0, (int)w, (int)h, p->bgra, &bmi, DIB_RGB_COLORS, SRCCOPY);
    }
    ReleaseDC((HWND)p->hwnd, hdc);
    return 1;
}

static inline void vx_sw_destroy(vx_sw_presenter* p) {
    if (!p) return;
    free(p->bgra);
    memset(p, 0, sizeof(*p));
}

#elif defined(__APPLE__)
#include <CoreGraphics/CoreGraphics.h>
#include <objc/message.h>
#include <objc/runtime.h>

typedef struct vx_sw_presenter {
    uint32_t kind;
    uintptr_t nsview;
} vx_sw_presenter;

static inline int32_t vx_sw_init(vx_sw_presenter* p, uint32_t kind, uintptr_t display, uintptr_t window) {
    (void)display;
    memset(p, 0, sizeof(*p));
    p->kind = kind;
    p->nsview = window;
    if (kind == 4 && window) {
        ((void (*)(id, SEL, BOOL))objc_msgSend)((id)window, sel_registerName("setWantsLayer:"), 1);
    }
    return 1;
}

static inline int32_t vx_sw_present(vx_sw_presenter* p, const uint8_t* rgba, uint32_t w, uint32_t h) {
    if (!p || !rgba || w == 0 || h == 0 || p->kind == 0) return 1;
    if (p->kind != 4 || !p->nsview) return 0;
    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGDataProviderRef prov = CGDataProviderCreateWithData(NULL, rgba, (size_t)w * (size_t)h * 4, NULL);
    CGImageRef img = CGImageCreate(w, h, 8, 32, (size_t)w * 4, cs,
                                   kCGBitmapByteOrderDefault | kCGImageAlphaNoneSkipLast,
                                   prov, NULL, false, kCGRenderingIntentDefault);
    id layer = ((id (*)(id, SEL))objc_msgSend)((id)p->nsview, sel_registerName("layer"));
    if (layer && img) {
        ((void (*)(id, SEL, id))objc_msgSend)(layer, sel_registerName("setContents:"), (id)img);
    }
    if (img) CGImageRelease(img);
    if (prov) CGDataProviderRelease(prov);
    if (cs) CGColorSpaceRelease(cs);
    return 1;
}

static inline void vx_sw_destroy(vx_sw_presenter* p) {
    if (p) memset(p, 0, sizeof(*p));
}

#else
/* Linux / BSD: dynamic X11 (kind == 1) and Wayland wl_shm (kind == 2), zero SDK deps. */
#include <dlfcn.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Minimal X11 image struct layout (Xlib.h) */
typedef struct vx_ximage_hdr {
    int width, height;
    int xoffset;
    int format;
    char* data;
    int byte_order;
    int bitmap_unit;
    int bitmap_bit_order;
    int bitmap_pad;
    int depth;
    int bytes_per_line;
    int bits_per_pixel;
    unsigned long red_mask;
    unsigned long green_mask;
    unsigned long blue_mask;
    char* obdata;
} vx_ximage_hdr;

/* Minimal Wayland proxy / registry listener types */
struct vx_wl_proxy;
struct vx_wl_interface;

typedef struct vx_wl_reg_listener {
    void (*global)(void* data, struct vx_wl_proxy* reg, uint32_t name, const char* iface, uint32_t version);
    void (*global_remove)(void* data, struct vx_wl_proxy* reg, uint32_t name);
} vx_wl_reg_listener;

typedef struct vx_sw_presenter {
    uint32_t kind;
    uintptr_t display;
    uintptr_t window;

    /* X11 state */
    void* x11_lib;
    int (*XDefaultScreen)(void*);
    void* (*XDefaultVisual)(void*, int);
    int (*XDefaultDepth)(void*, int);
    void* (*XDefaultGC)(void*, int);
    vx_ximage_hdr* (*XCreateImage)(void*, void*, unsigned int, int, int, char*, unsigned int, unsigned int, int, int);
    int (*XPutImage)(void*, unsigned long, void*, vx_ximage_hdr*, int, int, int, int, unsigned int, unsigned int);
    int (*XFlush)(void*);
    int (*XFree)(void*);
    uint8_t* x11_bgra;
    size_t x11_cap;

    /* Wayland wl_shm state */
    void* wl_lib;
    struct vx_wl_proxy* (*wl_proxy_marshal_constructor)(struct vx_wl_proxy*, uint32_t, const struct vx_wl_interface*, ...);
    struct vx_wl_proxy* (*wl_proxy_marshal_constructor_versioned)(struct vx_wl_proxy*, uint32_t, const struct vx_wl_interface*, uint32_t, ...);
    void (*wl_proxy_marshal)(struct vx_wl_proxy*, uint32_t, ...);
    int (*wl_proxy_add_listener)(struct vx_wl_proxy*, void (**)(void), void*);
    void (*wl_proxy_destroy)(struct vx_wl_proxy*);
    int (*wl_display_roundtrip)(void*);
    int (*wl_display_flush)(void*);
    const struct vx_wl_interface* wl_registry_iface;
    const struct vx_wl_interface* wl_shm_iface;
    const struct vx_wl_interface* wl_shm_pool_iface;
    const struct vx_wl_interface* wl_buffer_iface;
    struct vx_wl_proxy* wl_registry;
    struct vx_wl_proxy* wl_shm;
    struct vx_wl_proxy* wl_pool;
    struct vx_wl_proxy* wl_buf;
    int shm_fd;
    uint8_t* shm_map;
    size_t shm_size;
    uint32_t shm_w;
    uint32_t shm_h;
} vx_sw_presenter;

static void vx_sw_wl_global(void* data, struct vx_wl_proxy* reg, uint32_t name, const char* iface, uint32_t version) {
    vx_sw_presenter* p = (vx_sw_presenter*)data;
    if (strcmp(iface, "wl_shm") == 0 && !p->wl_shm && p->wl_shm_iface) {
        uint32_t ver = version > 1 ? 1 : version;
        p->wl_shm = p->wl_proxy_marshal_constructor_versioned(
            reg, 0u /* wl_registry.bind */, p->wl_shm_iface, ver, name, iface, ver, NULL
        );
    }
}

static void vx_sw_wl_global_remove(void* data, struct vx_wl_proxy* reg, uint32_t name) {
    (void)data;
    (void)reg;
    (void)name;
}

static inline int vx_sw_create_anon_file(size_t size) {
    int fd = -1;
#ifdef __NR_memfd_create
    fd = (int)syscall(__NR_memfd_create, "vx_ui_sw", 0u);
#endif
    if (fd < 0) {
        char path[] = "/tmp/vx_ui_sw_XXXXXX";
        fd = mkstemp(path);
        if (fd >= 0) unlink(path);
    }
    if (fd >= 0 && ftruncate(fd, (off_t)size) != 0) {
        close(fd);
        return -1;
    }
    return fd;
}

static inline void vx_sw_wl_free_buf(vx_sw_presenter* p) {
    if (p->wl_buf && p->wl_proxy_destroy) {
        p->wl_proxy_destroy(p->wl_buf);
        p->wl_buf = NULL;
    }
    if (p->wl_pool && p->wl_proxy_destroy) {
        p->wl_proxy_destroy(p->wl_pool);
        p->wl_pool = NULL;
    }
    if (p->shm_map && p->shm_size > 0) {
        munmap(p->shm_map, p->shm_size);
        p->shm_map = NULL;
        p->shm_size = 0;
    }
    if (p->shm_fd >= 0) {
        close(p->shm_fd);
        p->shm_fd = -1;
    }
    p->shm_w = 0;
    p->shm_h = 0;
}

static inline int32_t vx_sw_init(vx_sw_presenter* p, uint32_t kind, uintptr_t display, uintptr_t window) {
    memset(p, 0, sizeof(*p));
    p->kind = kind;
    p->display = display;
    p->window = window;
    p->shm_fd = -1;

    if (kind == 0) return 1;

    if (kind == 1) {
        p->x11_lib = dlopen("libX11.so.6", RTLD_LAZY);
        if (!p->x11_lib) p->x11_lib = dlopen("libX11.so", RTLD_LAZY);
        if (!p->x11_lib) return 0;
        *(void**)(&p->XDefaultScreen) = dlsym(p->x11_lib, "XDefaultScreen");
        *(void**)(&p->XDefaultVisual) = dlsym(p->x11_lib, "XDefaultVisual");
        *(void**)(&p->XDefaultDepth) = dlsym(p->x11_lib, "XDefaultDepth");
        *(void**)(&p->XDefaultGC) = dlsym(p->x11_lib, "XDefaultGC");
        *(void**)(&p->XCreateImage) = dlsym(p->x11_lib, "XCreateImage");
        *(void**)(&p->XPutImage) = dlsym(p->x11_lib, "XPutImage");
        *(void**)(&p->XFlush) = dlsym(p->x11_lib, "XFlush");
        *(void**)(&p->XFree) = dlsym(p->x11_lib, "XFree");
        return (p->XCreateImage && p->XPutImage && p->XFlush) ? 1 : 0;
    }

    if (kind == 2) {
        p->wl_lib = dlopen("libwayland-client.so.0", RTLD_LAZY);
        if (!p->wl_lib) return 0;
        *(void**)(&p->wl_proxy_marshal_constructor) = dlsym(p->wl_lib, "wl_proxy_marshal_constructor");
        *(void**)(&p->wl_proxy_marshal_constructor_versioned) = dlsym(p->wl_lib, "wl_proxy_marshal_constructor_versioned");
        *(void**)(&p->wl_proxy_marshal) = dlsym(p->wl_lib, "wl_proxy_marshal");
        *(void**)(&p->wl_proxy_add_listener) = dlsym(p->wl_lib, "wl_proxy_add_listener");
        *(void**)(&p->wl_proxy_destroy) = dlsym(p->wl_lib, "wl_proxy_destroy");
        *(void**)(&p->wl_display_roundtrip) = dlsym(p->wl_lib, "wl_display_roundtrip");
        *(void**)(&p->wl_display_flush) = dlsym(p->wl_lib, "wl_display_flush");
        p->wl_registry_iface = (const struct vx_wl_interface*)dlsym(p->wl_lib, "wl_registry_interface");
        p->wl_shm_iface = (const struct vx_wl_interface*)dlsym(p->wl_lib, "wl_shm_interface");
        p->wl_shm_pool_iface = (const struct vx_wl_interface*)dlsym(p->wl_lib, "wl_shm_pool_interface");
        p->wl_buffer_iface = (const struct vx_wl_interface*)dlsym(p->wl_lib, "wl_buffer_interface");
        if (!p->wl_proxy_marshal_constructor || !p->wl_proxy_marshal || !p->wl_display_roundtrip || !p->wl_registry_iface) {
            return 0;
        }
        p->wl_registry = p->wl_proxy_marshal_constructor(
            (struct vx_wl_proxy*)display, 1u /* wl_display.get_registry */, p->wl_registry_iface, NULL
        );
        if (!p->wl_registry) return 0;
        static const vx_wl_reg_listener listener = { vx_sw_wl_global, vx_sw_wl_global_remove };
        p->wl_proxy_add_listener(p->wl_registry, (void (**)(void))(uintptr_t)&listener, p);
        p->wl_display_roundtrip((void*)display);
        return p->wl_shm != NULL ? 1 : 0;
    }

    return 0;
}

static inline int32_t vx_sw_present(vx_sw_presenter* p, const uint8_t* rgba, uint32_t w, uint32_t h) {
    if (!p || !rgba || w == 0 || h == 0 || p->kind == 0) return 1;

    if (p->kind == 1) {
        size_t n = (size_t)w * (size_t)h;
        size_t bytes = n * 4;
        if (bytes > p->x11_cap) {
            uint8_t* nb = (uint8_t*)realloc(p->x11_bgra, bytes);
            if (!nb) return 0;
            p->x11_bgra = nb;
            p->x11_cap = bytes;
        }
        for (size_t i = 0; i < n; i++) {
            p->x11_bgra[i * 4 + 0] = rgba[i * 4 + 2];
            p->x11_bgra[i * 4 + 1] = rgba[i * 4 + 1];
            p->x11_bgra[i * 4 + 2] = rgba[i * 4 + 0];
            p->x11_bgra[i * 4 + 3] = 255;
        }
        void* dpy = (void*)p->display;
        int scr = p->XDefaultScreen(dpy);
        void* vis = p->XDefaultVisual(dpy, scr);
        int depth = p->XDefaultDepth(dpy, scr);
        void* gc = p->XDefaultGC(dpy, scr);
        vx_ximage_hdr* img = p->XCreateImage(dpy, vis, (unsigned int)depth, 2 /* ZPixmap */, 0,
                                             (char*)p->x11_bgra, w, h, 32, (int)(w * 4));
        if (!img) return 0;
        p->XPutImage(dpy, (unsigned long)p->window, gc, img, 0, 0, 0, 0, w, h);
        img->data = NULL;
        p->XFree(img);
        p->XFlush(dpy);
        return 1;
    }

    if (p->kind == 2 && p->wl_shm) {
        size_t stride = (size_t)w * 4;
        size_t bytes = stride * (size_t)h;
        if (p->shm_w != w || p->shm_h != h || !p->wl_buf) {
            vx_sw_wl_free_buf(p);
            int fd = vx_sw_create_anon_file(bytes);
            if (fd < 0) return 0;
            uint8_t* map = (uint8_t*)mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
            if (map == MAP_FAILED) {
                close(fd);
                return 0;
            }
            struct vx_wl_proxy* pool = p->wl_proxy_marshal_constructor(
                p->wl_shm, 0u /* wl_shm.create_pool */, p->wl_shm_pool_iface, NULL, fd, (int32_t)bytes
            );
            if (!pool) {
                munmap(map, bytes);
                close(fd);
                return 0;
            }
            struct vx_wl_proxy* buf = p->wl_proxy_marshal_constructor(
                pool, 0u /* wl_shm_pool.create_buffer */, p->wl_buffer_iface,
                NULL, 0, (int32_t)w, (int32_t)h, (int32_t)stride, 1u /* WL_SHM_FORMAT_XRGB8888 */
            );
            if (!buf) {
                p->wl_proxy_destroy(pool);
                munmap(map, bytes);
                close(fd);
                return 0;
            }
            p->shm_fd = fd;
            p->shm_map = map;
            p->shm_size = bytes;
            p->wl_pool = pool;
            p->wl_buf = buf;
            p->shm_w = w;
            p->shm_h = h;
        }
        size_t n = (size_t)w * (size_t)h;
        for (size_t i = 0; i < n; i++) {
            p->shm_map[i * 4 + 0] = rgba[i * 4 + 2];
            p->shm_map[i * 4 + 1] = rgba[i * 4 + 1];
            p->shm_map[i * 4 + 2] = rgba[i * 4 + 0];
            p->shm_map[i * 4 + 3] = 255;
        }
        struct vx_wl_proxy* surf = (struct vx_wl_proxy*)p->window;
        p->wl_proxy_marshal(surf, 1u /* wl_surface.attach */, p->wl_buf, 0, 0);
        p->wl_proxy_marshal(surf, 2u /* wl_surface.damage */, 0, 0, (int32_t)w, (int32_t)h);
        p->wl_proxy_marshal(surf, 6u /* wl_surface.commit */);
        p->wl_display_flush((void*)p->display);
        return 1;
    }

    return 0;
}

static inline void vx_sw_destroy(vx_sw_presenter* p) {
    if (!p) return;
    vx_sw_wl_free_buf(p);
    if (p->wl_shm && p->wl_proxy_destroy) p->wl_proxy_destroy(p->wl_shm);
    if (p->wl_registry && p->wl_proxy_destroy) p->wl_proxy_destroy(p->wl_registry);
    if (p->wl_lib) dlclose(p->wl_lib);
    free(p->x11_bgra);
    if (p->x11_lib) dlclose(p->x11_lib);
    memset(p, 0, sizeof(*p));
    p->shm_fd = -1;
}
#endif

#endif

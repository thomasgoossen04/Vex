/* vx_objc.h: zero-dependency Objective-C runtime shim for `vx_window.h` (Cocoa) and `vx_metal.h`.
 *
 * Plain C23: dynamically loads libobjc and the system frameworks (Foundation, AppKit, QuartzCore,
 * Metal) on macOS and sends messages through `objc_msgSend` cast to the exact prototype of each
 * call, so no Objective-C compiler, SDK headers, or `-framework` link flags are needed. On other
 * platforms `vx_objc_load()` returns false and nothing else is touched.
 */
#ifndef VX_OBJC_H
#define VX_OBJC_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#if defined(__APPLE__)
#include <dlfcn.h>
#endif

typedef void* vx_id;
typedef void* vx_sel;

/* CoreGraphics / Foundation / Metal value types passed or returned by value */
typedef struct vx_cg_point { double x; double y; } vx_cg_point;
typedef struct vx_cg_size { double w; double h; } vx_cg_size;
typedef struct vx_cg_rect { vx_cg_point origin; vx_cg_size size; } vx_cg_rect;
typedef struct vx_mtl_size { unsigned long w; unsigned long h; unsigned long d; } vx_mtl_size;
typedef struct vx_mtl_origin { unsigned long x; unsigned long y; unsigned long z; } vx_mtl_origin;
typedef struct vx_mtl_clear_color { double r; double g; double b; double a; } vx_mtl_clear_color;
typedef struct vx_mtl_viewport { double x; double y; double w; double h; double znear; double zfar; } vx_mtl_viewport;
typedef struct vx_mtl_scissor { unsigned long x; unsigned long y; unsigned long w; unsigned long h; } vx_mtl_scissor;
typedef struct vx_mtl_as_sizes { unsigned long as_size; unsigned long build_scratch; unsigned long refit_scratch; } vx_mtl_as_sizes;

typedef struct vx_objc_api {
    bool tried;
    bool ok;
    void* objc_lib;
    void* foundation_lib;
    void* appkit_lib;
    void* quartz_lib;
    void* metal_lib;
    void* msg_send;
    void* msg_send_stret;
    vx_sel (*sel_registerName)(const char*);
    vx_id (*objc_getClass)(const char*);
    void* (*objc_autoreleasePoolPush)(void);
    void (*objc_autoreleasePoolPop)(void*);
    vx_id (*MTLCreateSystemDefaultDevice)(void);
    vx_id (*MTLCopyAllDevices)(void);
} vx_objc_api;

/* One copy per translation unit; every TU loads the same process-wide libraries. */
static vx_objc_api vx_objc;

/* Loads libobjc + Foundation/AppKit/QuartzCore/Metal (AppKit and Metal are optional). */
static inline bool vx_objc_load(void) {
    if (vx_objc.tried) return vx_objc.ok;
    vx_objc.tried = true;
#if defined(__APPLE__)
    vx_objc.objc_lib = dlopen("/usr/lib/libobjc.A.dylib", RTLD_LAZY | RTLD_GLOBAL);
    if (!vx_objc.objc_lib) return false;
    vx_objc.foundation_lib = dlopen("/System/Library/Frameworks/Foundation.framework/Foundation", RTLD_LAZY | RTLD_GLOBAL);
    vx_objc.appkit_lib = dlopen("/System/Library/Frameworks/AppKit.framework/AppKit", RTLD_LAZY | RTLD_GLOBAL);
    vx_objc.quartz_lib = dlopen("/System/Library/Frameworks/QuartzCore.framework/QuartzCore", RTLD_LAZY | RTLD_GLOBAL);
    vx_objc.metal_lib = dlopen("/System/Library/Frameworks/Metal.framework/Metal", RTLD_LAZY | RTLD_GLOBAL);
    vx_objc.msg_send = dlsym(vx_objc.objc_lib, "objc_msgSend");
    vx_objc.msg_send_stret = dlsym(vx_objc.objc_lib, "objc_msgSend_stret");
    void* p;
    p = dlsym(vx_objc.objc_lib, "sel_registerName"); memcpy(&vx_objc.sel_registerName, &p, sizeof(p));
    p = dlsym(vx_objc.objc_lib, "objc_getClass"); memcpy(&vx_objc.objc_getClass, &p, sizeof(p));
    p = dlsym(vx_objc.objc_lib, "objc_autoreleasePoolPush"); memcpy(&vx_objc.objc_autoreleasePoolPush, &p, sizeof(p));
    p = dlsym(vx_objc.objc_lib, "objc_autoreleasePoolPop"); memcpy(&vx_objc.objc_autoreleasePoolPop, &p, sizeof(p));
    if (vx_objc.metal_lib) {
        p = dlsym(vx_objc.metal_lib, "MTLCreateSystemDefaultDevice"); memcpy(&vx_objc.MTLCreateSystemDefaultDevice, &p, sizeof(p));
        p = dlsym(vx_objc.metal_lib, "MTLCopyAllDevices"); memcpy(&vx_objc.MTLCopyAllDevices, &p, sizeof(p));
    }
    vx_objc.ok = vx_objc.msg_send && vx_objc.sel_registerName && vx_objc.objc_getClass &&
                 vx_objc.objc_autoreleasePoolPush && vx_objc.objc_autoreleasePoolPop && vx_objc.foundation_lib;
#endif
    return vx_objc.ok;
}

#define VX_SEL(name) (vx_objc.sel_registerName(name))
#define VX_CLS(name) ((vx_id)vx_objc.objc_getClass(name))

/* Typed message sends: `VX_MSGn(ReturnType, receiver, "selector:", ArgType1, arg1, ...)`. */
#define VX_MSG0(R, o, s) \
    (((R (*)(vx_id, vx_sel))vx_objc.msg_send)((vx_id)(o), VX_SEL(s)))
#define VX_MSG1(R, o, s, T1, a1) \
    (((R (*)(vx_id, vx_sel, T1))vx_objc.msg_send)((vx_id)(o), VX_SEL(s), (a1)))
#define VX_MSG2(R, o, s, T1, a1, T2, a2) \
    (((R (*)(vx_id, vx_sel, T1, T2))vx_objc.msg_send)((vx_id)(o), VX_SEL(s), (a1), (a2)))
#define VX_MSG3(R, o, s, T1, a1, T2, a2, T3, a3) \
    (((R (*)(vx_id, vx_sel, T1, T2, T3))vx_objc.msg_send)((vx_id)(o), VX_SEL(s), (a1), (a2), (a3)))
#define VX_MSG4(R, o, s, T1, a1, T2, a2, T3, a3, T4, a4) \
    (((R (*)(vx_id, vx_sel, T1, T2, T3, T4))vx_objc.msg_send)((vx_id)(o), VX_SEL(s), (a1), (a2), (a3), (a4)))
#define VX_MSG5(R, o, s, T1, a1, T2, a2, T3, a3, T4, a4, T5, a5) \
    (((R (*)(vx_id, vx_sel, T1, T2, T3, T4, T5))vx_objc.msg_send)((vx_id)(o), VX_SEL(s), (a1), (a2), (a3), (a4), (a5)))

static inline vx_id vx_objc_retain(vx_id o) { if (o) VX_MSG0(vx_id, o, "retain"); return o; }
static inline void vx_objc_release(vx_id o) { if (o) VX_MSG0(void, o, "release"); }
static inline void* vx_objc_pool_push(void) { return vx_objc.objc_autoreleasePoolPush(); }
static inline void vx_objc_pool_pop(void* pool) { if (pool) vx_objc.objc_autoreleasePoolPop(pool); }

/* `[[Class alloc] init]` / `[Class new]` (returns a +1 reference). */
static inline vx_id vx_objc_new(const char* cls) {
    vx_id c = VX_CLS(cls);
    return c ? VX_MSG0(vx_id, c, "new") : NULL;
}

/* Autoreleased NSString from UTF-8 bytes (need not be NUL-terminated). */
static inline vx_id vx_objc_str(const char* utf8, size_t len) {
    vx_id s = VX_MSG0(vx_id, VX_CLS("NSString"), "alloc");
    s = VX_MSG3(vx_id, s, "initWithBytes:length:encoding:", const void*, utf8, unsigned long, (unsigned long)len, unsigned long, 4ul /* NSUTF8StringEncoding */);
    return s ? VX_MSG0(vx_id, s, "autorelease") : NULL;
}

/* Copies an NSString into `dst` (always NUL-terminated). */
static inline void vx_objc_copy_str(vx_id nsstr, char* dst, size_t cap) {
    if (!dst || cap == 0) return;
    dst[0] = '\0';
    if (!nsstr) return;
    const char* u = VX_MSG0(const char*, nsstr, "UTF8String");
    if (!u) return;
    size_t n = strlen(u);
    if (n >= cap) n = cap - 1;
    memcpy(dst, u, n);
    dst[n] = '\0';
}

static inline bool vx_objc_responds(vx_id o, const char* sel) {
    return o && VX_MSG1(bool, o, "respondsToSelector:", vx_sel, VX_SEL(sel));
}

/* Struct returns larger than two registers go through `objc_msgSend_stret` on x86_64. */
static inline vx_cg_rect vx_objc_msg_rect(vx_id o, const char* sel) {
    vx_cg_rect r = {0};
    if (!o) return r;
#if defined(__x86_64__)
    ((void (*)(vx_cg_rect*, vx_id, vx_sel))vx_objc.msg_send_stret)(&r, o, VX_SEL(sel));
#else
    r = ((vx_cg_rect (*)(vx_id, vx_sel))vx_objc.msg_send)(o, VX_SEL(sel));
#endif
    return r;
}

static inline vx_mtl_as_sizes vx_objc_msg_as_sizes(vx_id o, const char* sel, vx_id arg) {
    vx_mtl_as_sizes r = {0};
    if (!o) return r;
#if defined(__x86_64__)
    ((void (*)(vx_mtl_as_sizes*, vx_id, vx_sel, vx_id))vx_objc.msg_send_stret)(&r, o, VX_SEL(sel), arg);
#else
    r = ((vx_mtl_as_sizes (*)(vx_id, vx_sel, vx_id))vx_objc.msg_send)(o, VX_SEL(sel), arg);
#endif
    return r;
}

#endif /* VX_OBJC_H */

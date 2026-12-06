/* vx_web_wasm.h: WebAssembly reactor bridge for interactive static web bundles (`pkgs/ui`).
 *
 * Exports a minimal C ABI (`vx_web_alloc`, `vx_web_free`, `vx_web_start`, `vx_web_event`,
 * `vx_web_result_ptr`, `vx_web_result_len`) and imports the `vx` storage functions so the browser's `index.html` loader can mount
 * and drive a compiled Vex `ui.View` directly in WebAssembly with zero server.
 */
#ifndef VX_WEB_WASM_H
#define VX_WEB_WASM_H

#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef void (*vx_wasm_init_fn)(float w, float h);
typedef void (*vx_wasm_event_fn)(const uint8_t* ptr, size_t len);

#if defined(_WIN32)
#define VX_WASM_SHARED __attribute__((selectany))
#else
#define VX_WASM_SHARED __attribute__((weak))
#endif

typedef struct vx_wasm_bridge_t {
    vx_wasm_init_fn init_fn;
    vx_wasm_event_fn event_fn;
    uint8_t* out_buf;
    size_t out_len;
} vx_wasm_bridge_t;

VX_WASM_SHARED vx_wasm_bridge_t vx_wasm_bridge;

static inline void vx_wasm_register(vx_wasm_init_fn init_fn, vx_wasm_event_fn event_fn) {
    vx_wasm_bridge.init_fn = init_fn;
    vx_wasm_bridge.event_fn = event_fn;
}

static inline void vx_wasm_set_result(const uint8_t* ptr, size_t len) {
    free(vx_wasm_bridge.out_buf);
    vx_wasm_bridge.out_buf = NULL;
    vx_wasm_bridge.out_len = 0;
    if (len > 0 && ptr) {
        vx_wasm_bridge.out_buf = (uint8_t*)malloc(len);
        if (vx_wasm_bridge.out_buf) {
            memcpy(vx_wasm_bridge.out_buf, ptr, len);
            vx_wasm_bridge.out_len = len;
        }
    }
}

#if defined(__wasm__)
extern int main(int argc, char** argv);

/* Browser Web Storage bridge, implemented by the loader page (`vx` import namespace). `area` is 0 for
 * localStorage and 1 for sessionStorage. Lengths are in bytes; `*_get` / `*_key` return the full length
 * (which may exceed `cap`: call again with a larger buffer) or -1 when absent. */
#define VX_JS_IMPORT(name) __attribute__((import_module("vx"), import_name(name)))
VX_JS_IMPORT("storage_get") int vx_js_storage_get(int area, const uint8_t* key, size_t klen, uint8_t* out, size_t cap);
VX_JS_IMPORT("storage_set") int vx_js_storage_set(int area, const uint8_t* key, size_t klen, const uint8_t* val, size_t vlen);
VX_JS_IMPORT("storage_remove") void vx_js_storage_remove(int area, const uint8_t* key, size_t klen);
VX_JS_IMPORT("storage_count") int vx_js_storage_count(int area, const uint8_t* prefix, size_t plen);
VX_JS_IMPORT("storage_key") int vx_js_storage_key(int area, const uint8_t* prefix, size_t plen, int index, uint8_t* out, size_t cap);
VX_JS_IMPORT("storage_clear") void vx_js_storage_clear(int area, const uint8_t* prefix, size_t plen);


__attribute__((weak, export_name("vx_web_alloc")))
uint8_t* vx_web_alloc(size_t n) {
    return (uint8_t*)malloc(n ? n : 1);
}

__attribute__((weak, export_name("vx_web_free")))
void vx_web_free(uint8_t* p) {
    free(p);
}

__attribute__((weak, export_name("vx_web_start")))
void vx_web_start(float w, float h) {
    if (!vx_wasm_bridge.init_fn) {
        static char arg0[] = "app";
        char* argv_buf[2] = { arg0, NULL };
        (void)main(1, argv_buf);
    }
    if (vx_wasm_bridge.init_fn) {
        vx_wasm_bridge.init_fn(w, h);
    }
}

__attribute__((weak, export_name("vx_web_event")))
void vx_web_event(const uint8_t* ptr, size_t len) {
    if (vx_wasm_bridge.event_fn) {
        vx_wasm_bridge.event_fn(ptr, len);
    }
}

__attribute__((weak, export_name("vx_web_result_ptr")))
const uint8_t* vx_web_result_ptr(void) {
    return vx_wasm_bridge.out_buf;
}

__attribute__((weak, export_name("vx_web_result_len")))
size_t vx_web_result_len(void) {
    return vx_wasm_bridge.out_len;
}
#endif

#endif

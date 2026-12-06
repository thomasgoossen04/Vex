/* vx_ui_shader_registry.h: embedded portable UI shader registry for `ui_shader module` programs.
 *
 * Populated at startup by `__attribute__((constructor))` snippets emitted by
 * `pkgs/ui/emitters/ui_shader/`. Holds compiled WGSL (WebGPU) and GLSL ES 3.00 (WebGL2)
 * sources for future web backends alongside the native C23 CPU/GPU entry point.
 */
#ifndef VX_UI_SHADER_REGISTRY_H
#define VX_UI_SHADER_REGISTRY_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#if defined(_WIN32)
#define VX_UI_SHADER_SHARED __attribute__((selectany))
#else
#define VX_UI_SHADER_SHARED __attribute__((weak))
#endif

typedef struct vx_ui_shader_desc {
    const char* module_name;
    const char* entry_name;
    const char* wgsl_src;
    size_t wgsl_len;
    const char* glsl_es_src;
    size_t glsl_es_len;
} vx_ui_shader_desc;

#define VX_UI_MAX_SHADERS 256

typedef struct vx_ui_shader_registry_t {
    vx_ui_shader_desc entries[VX_UI_MAX_SHADERS];
    size_t count;
} vx_ui_shader_registry_t;

VX_UI_SHADER_SHARED vx_ui_shader_registry_t vx_ui_shader_reg;

static inline void vx_ui_register_shader(const vx_ui_shader_desc* desc) {
    if (!desc) return;
    for (size_t i = 0; i < vx_ui_shader_reg.count; i++) {
        if (strcmp(vx_ui_shader_reg.entries[i].module_name, desc->module_name) == 0 &&
            strcmp(vx_ui_shader_reg.entries[i].entry_name, desc->entry_name) == 0) {
            vx_ui_shader_reg.entries[i] = *desc;
            return;
        }
    }
    if (vx_ui_shader_reg.count < VX_UI_MAX_SHADERS) {
        vx_ui_shader_reg.entries[vx_ui_shader_reg.count++] = *desc;
    }
}

static inline const vx_ui_shader_desc* vx_ui_find_shader(
    const char* mod, size_t mod_len,
    const char* entry, size_t entry_len
) {
    for (size_t i = 0; i < vx_ui_shader_reg.count; i++) {
        const vx_ui_shader_desc* d = &vx_ui_shader_reg.entries[i];
        if (strlen(d->module_name) == mod_len &&
            memcmp(d->module_name, mod, mod_len) == 0 &&
            strlen(d->entry_name) == entry_len &&
            memcmp(d->entry_name, entry, entry_len) == 0) {
            return d;
        }
    }
    return NULL;
}

static inline size_t vx_ui_shader_count(void) {
    return vx_ui_shader_reg.count;
}

#endif

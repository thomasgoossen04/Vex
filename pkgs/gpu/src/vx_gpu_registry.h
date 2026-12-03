/* vx_gpu_registry.h: embedded shader registry for `gpu module` programs.
 *
 * Zero external dependencies. Populated at startup by `__attribute__((constructor))`
 * snippets emitted by `pkgs/gpu/emitters/gpu/`. Uses weak/selectany linkage so
 * split/incremental debug builds share one registry across translation units.
 */
#ifndef VX_GPU_REGISTRY_H
#define VX_GPU_REGISTRY_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#if defined(_WIN32)
#define VX_GPU_SHARED __attribute__((selectany))
#else
#define VX_GPU_SHARED __attribute__((weak))
#endif

#define VX_GPU_STAGE_VERTEX      0u
#define VX_GPU_STAGE_FRAGMENT    1u
#define VX_GPU_STAGE_COMPUTE     2u
#define VX_GPU_STAGE_RAY_GEN     3u
#define VX_GPU_STAGE_MISS        4u
#define VX_GPU_STAGE_CLOSEST_HIT 5u
#define VX_GPU_STAGE_ANY_HIT     6u

#define VX_GPU_BINDING_BUFFER  0u
#define VX_GPU_BINDING_TEXTURE 1u
#define VX_GPU_BINDING_SAMPLER 2u
#define VX_GPU_BINDING_TLAS    3u

typedef struct vx_gpu_handle_binding {
    uint32_t offset;
    uint32_t kind;
    uint32_t slot;
    uint32_t pad;
} vx_gpu_handle_binding;

typedef struct vx_gpu_vertex_attr {
    uint32_t location;
    uint32_t offset;
    uint32_t components;
    uint32_t format; /* 0 = f32, 1 = i32, 2 = u32 */
} vx_gpu_vertex_attr;

typedef struct vx_gpu_shader_desc {
    const char* module_name;
    const char* entry_name;
    uint32_t stage;
    uint32_t local_x;
    uint32_t local_y;
    uint32_t local_z;
    uint32_t push_size;
    const uint32_t* spirv_words;
    size_t spirv_len;
    const char* glsl_src;
    size_t glsl_len;
    const char* hlsl_src;
    size_t hlsl_len;
    const vx_gpu_handle_binding* bindings;
    size_t binding_count;
    const vx_gpu_vertex_attr* vertex_attrs;
    size_t vertex_attr_count;
    uint32_t vertex_stride;
    const char* msl_src;
    size_t msl_len;
} vx_gpu_shader_desc;

#define VX_GPU_MAX_SHADERS 512

typedef struct vx_gpu_shader_registry_t {
    vx_gpu_shader_desc entries[VX_GPU_MAX_SHADERS];
    size_t count;
} vx_gpu_shader_registry_t;

VX_GPU_SHARED vx_gpu_shader_registry_t vx_gpu_shader_reg;

static inline void vx_gpu_register_shader(const vx_gpu_shader_desc* desc) {
    if (!desc) return;
    for (size_t i = 0; i < vx_gpu_shader_reg.count; i++) {
        if (strcmp(vx_gpu_shader_reg.entries[i].module_name, desc->module_name) == 0 &&
            strcmp(vx_gpu_shader_reg.entries[i].entry_name, desc->entry_name) == 0) {
            vx_gpu_shader_reg.entries[i] = *desc;
            return;
        }
    }
    if (vx_gpu_shader_reg.count < VX_GPU_MAX_SHADERS) {
        vx_gpu_shader_reg.entries[vx_gpu_shader_reg.count++] = *desc;
    }
}

static inline const vx_gpu_shader_desc* vx_gpu_find_shader(
    const char* mod, size_t mod_len,
    const char* entry, size_t entry_len
) {
    for (size_t i = 0; i < vx_gpu_shader_reg.count; i++) {
        const vx_gpu_shader_desc* d = &vx_gpu_shader_reg.entries[i];
        if (strlen(d->module_name) == mod_len &&
            memcmp(d->module_name, mod, mod_len) == 0 &&
            strlen(d->entry_name) == entry_len &&
            memcmp(d->entry_name, entry, entry_len) == 0) {
            return d;
        }
    }
    return NULL;
}

static inline size_t vx_gpu_shader_count(void) {
    return vx_gpu_shader_reg.count;
}

static inline const vx_gpu_shader_desc* vx_gpu_shader_at(size_t i) {
    if (i >= vx_gpu_shader_reg.count) return NULL;
    return &vx_gpu_shader_reg.entries[i];
}

#endif /* VX_GPU_REGISTRY_H */

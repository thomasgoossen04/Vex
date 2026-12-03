/* vx_metal.h: zero-dependency Metal backend shim for `gpu.backends.metal`.
 *
 * Plain C23 over the Objective-C runtime (`../vx_objc.h`): Metal.framework and QuartzCore are
 * loaded with dlopen at runtime, so no SDK headers, Objective-C compiler, or framework link flags
 * are needed. Supports rasterization, compute, textures & samplers, depth buffers, offscreen
 * render passes, GPU buffer copies, CAMetalLayer swapchains on Cocoa `NSView`s, and inline
 * hardware raytracing (primitive/instance acceleration structures + MSL `intersector`).
 * `vx_metal_create` returns NULL on non-Apple platforms.
 *
 * Argument table layout (mirrors `emitters/gpu/msl.vx`): push bytes at buffer 0, storage buffers at
 * buffer 1 + slot, TLAS at buffer 17 + slot, vertex buffers at buffer 24 + slot, textures at
 * texture slot, samplers at sampler slot.
 */
#ifndef VX_METAL_H
#define VX_METAL_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../vx_gpu_registry.h"
#include "../vx_objc.h"

#define VX_MTL_MAX_RES        512u
#define VX_MTL_SWAPCHAIN_TEX  0x7F000000u
#define VX_MTL_BUF_BASE       1u
#define VX_MTL_TLAS_BASE      17u
#define VX_MTL_VB_BASE        24u
#define VX_MTL_MAX_VARIANTS   4u
#define VX_MTL_MAX_BINDINGS   32u

/* Metal enum values used below */
#define VX_MTL_PIX_INVALID          0ul
#define VX_MTL_PIX_R32F             55ul
#define VX_MTL_PIX_RG16F            65ul
#define VX_MTL_PIX_RGBA8            70ul
#define VX_MTL_PIX_RGBA8_SRGB       71ul
#define VX_MTL_PIX_BGRA8            80ul
#define VX_MTL_PIX_BGRA8_SRGB       81ul
#define VX_MTL_PIX_RGBA16F          115ul
#define VX_MTL_PIX_RGBA32F          125ul
#define VX_MTL_PIX_D32F             252ul
#define VX_MTL_PIX_D24S8            255ul
#define VX_MTL_PIX_D32F_S8          260ul
#define VX_MTL_STORAGE_SHARED       0ul
#define VX_MTL_STORAGE_PRIVATE      2ul
#define VX_MTL_RES_STORAGE_PRIVATE  (2ul << 4)
#define VX_MTL_USAGE_READ           1ul
#define VX_MTL_USAGE_WRITE          2ul
#define VX_MTL_USAGE_RT             4ul
#define VX_MTL_CB_STATUS_ERROR      5ul

#define VX_MTL_ENC_NONE    0u
#define VX_MTL_ENC_RENDER  1u
#define VX_MTL_ENC_COMPUTE 2u
#define VX_MTL_ENC_BLIT    3u
#define VX_MTL_ENC_ACCEL   4u

typedef struct vx_metal_rt_inst_in {
    const float* transform;
    uint32_t custom_index;
    uint8_t mask;
    uint32_t sbt_offset;
    uint32_t blas_handle;
} vx_metal_rt_inst_in;

/* `MTLAccelerationStructureUserIDInstanceDescriptor` (68 bytes, 4-byte aligned) */
typedef struct vx_mtl_user_instance {
    float transform[4][3]; /* MTLPackedFloat4x3: four packed columns */
    uint32_t options;
    uint32_t mask;
    uint32_t intersection_function_table_offset;
    uint32_t acceleration_structure_index;
    uint32_t user_id;
} vx_mtl_user_instance;

typedef struct vx_mtl_buf_slot {
    bool alive;
    vx_id buf;
    size_t size;
    bool shared;
} vx_mtl_buf_slot;

typedef struct vx_mtl_tex_slot {
    bool alive;
    vx_id tex;
    uint32_t width;
    uint32_t height;
    unsigned long pixfmt;
    uint32_t bpp;
    bool is_depth;
} vx_mtl_tex_slot;

typedef struct vx_mtl_smp_slot {
    bool alive;
    vx_id smp;
} vx_mtl_smp_slot;

typedef struct vx_mtl_pso_variant {
    unsigned long color_fmt;
    unsigned long depth_fmt;
    vx_id pso;
} vx_mtl_pso_variant;

typedef struct vx_mtl_pipe_slot {
    bool alive;
    bool is_compute;
    vx_id cpso;
    vx_id rp_desc;
    vx_mtl_pso_variant variants[VX_MTL_MAX_VARIANTS];
    uint32_t variant_count;
    vx_id depth_state;
    unsigned long prim_type;
    unsigned long cull;
    unsigned long winding;
    unsigned long fill;
    uint32_t local[3];
    uint32_t vs_push_size;
    uint32_t fs_push_size;
    vx_gpu_handle_binding vs_bindings[VX_MTL_MAX_BINDINGS];
    size_t vs_binding_count;
    vx_gpu_handle_binding fs_bindings[VX_MTL_MAX_BINDINGS];
    size_t fs_binding_count;
} vx_mtl_pipe_slot;

typedef struct vx_mtl_blas_slot {
    bool alive;
    vx_id as;
    vx_id scratch;
    vx_id desc;
} vx_mtl_blas_slot;

typedef struct vx_mtl_tlas_slot {
    bool alive;
    vx_id as;
    vx_id scratch;
    vx_id inst_buf;
    vx_id blas_array;
    uint32_t max_instances;
} vx_mtl_tlas_slot;

typedef struct vx_metal_ctx {
    vx_id dev;
    vx_id queue;
    bool unified_memory;
    bool has_rt;
    bool has_rt_render;
    char device_name[256];
    char last_error[2048];

    /* Command recording state */
    vx_id cb;
    vx_id enc;
    uint32_t enc_kind;
    vx_id last_cb;
    unsigned long pass_color_fmt;
    unsigned long pass_depth_fmt;
    uint32_t pass_w;
    uint32_t pass_h;
    uint32_t bound_pipe;
    uint8_t push[256];
    size_t push_len;
    uint32_t vb_handle[8];
    size_t vb_offset[8];
    uint32_t ib_handle;
    size_t ib_offset;
    bool ib_u16;

    /* Swapchain */
    vx_id layer;
    vx_id view;
    vx_id drawable;
    vx_id drawable_tex;
    unsigned long swap_fmt;
    uint32_t swap_w;
    uint32_t swap_h;

    vx_mtl_buf_slot buffers[VX_MTL_MAX_RES];
    uint32_t buf_count;
    vx_mtl_tex_slot textures[VX_MTL_MAX_RES];
    uint32_t tex_count;
    vx_mtl_smp_slot samplers[VX_MTL_MAX_RES];
    uint32_t smp_count;
    vx_mtl_pipe_slot pipes[VX_MTL_MAX_RES];
    uint32_t pipe_count;
    vx_mtl_blas_slot blases[VX_MTL_MAX_RES];
    uint32_t blas_count;
    vx_mtl_tlas_slot tlases[VX_MTL_MAX_RES];
    uint32_t tlas_count;
} vx_metal_ctx;

/* ----- Helpers ----- */

static inline uint32_t vx_mtl_pack(uint32_t idx1) {
    return (1u << 24) | (idx1 & 0x00FFFFFFu);
}

/* Slot index for `handle`, or UINT32_MAX when `handle` is 0. */
static inline uint32_t vx_mtl_slot(uint32_t handle) {
    return handle == 0 ? 0xFFFFFFFFu : (handle & 0x00FFFFFFu) - 1u;
}

static inline void vx_mtl_set_error(vx_metal_ctx* c, const char* prefix, vx_id nserror) {
    if (!c) return;
    size_t n = strlen(prefix);
    if (n >= sizeof(c->last_error)) n = sizeof(c->last_error) - 1;
    memcpy(c->last_error, prefix, n);
    c->last_error[n] = '\0';
    if (nserror && n + 2 < sizeof(c->last_error)) {
        c->last_error[n++] = ':';
        c->last_error[n++] = ' ';
        vx_objc_copy_str(VX_MSG0(vx_id, nserror, "localizedDescription"), c->last_error + n, sizeof(c->last_error) - n);
    }
}

static inline unsigned long vx_mtl_pixfmt(uint32_t code, uint32_t* out_bpp, bool* out_depth) {
    uint32_t bpp = 4;
    bool depth = false;
    unsigned long f = VX_MTL_PIX_RGBA8;
    switch (code) {
        case 0: f = VX_MTL_PIX_RGBA8; break;
        case 1: f = VX_MTL_PIX_RGBA8_SRGB; break;
        case 2: f = VX_MTL_PIX_BGRA8; break;
        case 3: f = VX_MTL_PIX_RGBA16F; bpp = 8; break;
        case 4: f = VX_MTL_PIX_RGBA32F; bpp = 16; break;
        case 5: f = VX_MTL_PIX_R32F; break;
        case 6: f = VX_MTL_PIX_RG16F; break;
        case 7: f = VX_MTL_PIX_D32F; depth = true; break;
        /* Apple GPUs lack Depth24Unorm_Stencil8; Depth32Float_Stencil8 is universally supported. */
        case 8: f = VX_MTL_PIX_D32F_S8; bpp = 8; depth = true; break;
        default: break;
    }
    if (out_bpp) *out_bpp = bpp;
    if (out_depth) *out_depth = depth;
    return f;
}

static inline bool vx_mtl_has_stencil(unsigned long pixfmt) {
    return pixfmt == VX_MTL_PIX_D32F_S8 || pixfmt == VX_MTL_PIX_D24S8;
}

static inline void vx_mtl_end_encoder(vx_metal_ctx* c) {
    if (!c || !c->enc) return;
    VX_MSG0(void, c->enc, "endEncoding");
    vx_objc_release(c->enc);
    c->enc = NULL;
    c->enc_kind = VX_MTL_ENC_NONE;
}

/* Ends the open encoder unless it already is of `kind`, then opens one of `kind` on `c->cb`. */
static inline bool vx_mtl_ensure_encoder(vx_metal_ctx* c, uint32_t kind) {
    if (!c || !c->cb) return false;
    if (c->enc && c->enc_kind == kind) return true;
    vx_mtl_end_encoder(c);
    void* pool = vx_objc_pool_push();
    vx_id e = NULL;
    if (kind == VX_MTL_ENC_COMPUTE) e = VX_MSG0(vx_id, c->cb, "computeCommandEncoder");
    else if (kind == VX_MTL_ENC_BLIT) e = VX_MSG0(vx_id, c->cb, "blitCommandEncoder");
    else if (kind == VX_MTL_ENC_ACCEL) e = VX_MSG0(vx_id, c->cb, "accelerationStructureCommandEncoder");
    c->enc = vx_objc_retain(e);
    vx_objc_pool_pop(pool);
    c->enc_kind = c->enc ? kind : VX_MTL_ENC_NONE;
    return c->enc != NULL;
}

static inline void vx_mtl_track_commit(vx_metal_ctx* c, vx_id cb) {
    vx_objc_release(c->last_cb);
    c->last_cb = vx_objc_retain(cb);
}

static inline void vx_metal_wait_idle(vx_metal_ctx* c) {
    if (!c || !c->last_cb) return;
    VX_MSG0(void, c->last_cb, "waitUntilCompleted");
}

/* Runs `blit` work on a one-off command buffer and waits for it (used for uploads/readbacks). */
static inline vx_id vx_mtl_imm_begin(vx_metal_ctx* c) {
    vx_id cb = vx_objc_retain(VX_MSG0(vx_id, c->queue, "commandBuffer"));
    if (!cb) return NULL;
    return cb;
}

static inline bool vx_mtl_imm_finish(vx_metal_ctx* c, vx_id cb) {
    VX_MSG0(void, cb, "commit");
    VX_MSG0(void, cb, "waitUntilCompleted");
    bool ok = VX_MSG0(unsigned long, cb, "status") != VX_MTL_CB_STATUS_ERROR;
    if (!ok) vx_mtl_set_error(c, "Metal command buffer failed", VX_MSG0(vx_id, cb, "error"));
    vx_mtl_track_commit(c, cb);
    vx_objc_release(cb);
    return ok;
}

static inline vx_id vx_mtl_new_buffer(vx_metal_ctx* c, size_t size, unsigned long options) {
    unsigned long n = size > 0 ? (unsigned long)size : 16ul;
    return VX_MSG2(vx_id, c->dev, "newBufferWithLength:options:", unsigned long, n, unsigned long, options);
}

static inline vx_id vx_mtl_buffer(vx_metal_ctx* c, uint32_t handle) {
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->buf_count || !c->buffers[s].alive) return NULL;
    return c->buffers[s].buf;
}

static inline vx_id vx_mtl_texture(vx_metal_ctx* c, uint32_t handle) {
    if ((handle & 0xFF000000u) == VX_MTL_SWAPCHAIN_TEX) return c->drawable_tex;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->tex_count || !c->textures[s].alive) return NULL;
    return c->textures[s].tex;
}

/* ----- Device ----- */

static inline void vx_metal_destroy(vx_metal_ctx* c);

static inline vx_metal_ctx* vx_metal_create(uint32_t power_pref, int32_t adapter_index) {
    if (!vx_objc_load() || !vx_objc.MTLCreateSystemDefaultDevice) return NULL;
    void* pool = vx_objc_pool_push();
    vx_id dev = NULL;
    if (vx_objc.MTLCopyAllDevices) {
        vx_id all = vx_objc.MTLCopyAllDevices();
        unsigned long n = all ? VX_MSG0(unsigned long, all, "count") : 0;
        if (adapter_index >= 0 && (unsigned long)adapter_index < n) {
            dev = vx_objc_retain(VX_MSG1(vx_id, all, "objectAtIndex:", unsigned long, (unsigned long)adapter_index));
        } else if (power_pref == 1) {
            for (unsigned long i = 0; i < n && !dev; i++) {
                vx_id d = VX_MSG1(vx_id, all, "objectAtIndex:", unsigned long, i);
                if (VX_MSG0(bool, d, "isLowPower")) dev = vx_objc_retain(d);
            }
        }
        vx_objc_release(all);
    }
    if (!dev) dev = vx_objc.MTLCreateSystemDefaultDevice();
    if (!dev) {
        vx_objc_pool_pop(pool);
        return NULL;
    }
    vx_metal_ctx* c = (vx_metal_ctx*)calloc(1, sizeof(vx_metal_ctx));
    if (!c) {
        vx_objc_release(dev);
        vx_objc_pool_pop(pool);
        return NULL;
    }
    c->dev = dev;
    c->queue = VX_MSG0(vx_id, dev, "newCommandQueue");
    if (!c->queue) {
        vx_objc_pool_pop(pool);
        vx_metal_destroy(c);
        return NULL;
    }
    vx_objc_copy_str(VX_MSG0(vx_id, dev, "name"), c->device_name, sizeof(c->device_name));
    if (c->device_name[0] == '\0') snprintf(c->device_name, sizeof(c->device_name), "Metal");
    c->unified_memory = vx_objc_responds(dev, "hasUnifiedMemory") && VX_MSG0(bool, dev, "hasUnifiedMemory");
    c->has_rt = vx_objc_responds(dev, "supportsRaytracing") && VX_MSG0(bool, dev, "supportsRaytracing");
    c->has_rt_render = c->has_rt && vx_objc_responds(dev, "supportsRaytracingFromRender") &&
                       VX_MSG0(bool, dev, "supportsRaytracingFromRender");
    c->swap_fmt = VX_MTL_PIX_BGRA8;
    vx_objc_pool_pop(pool);
    return c;
}

static inline void vx_metal_destroy_surface(vx_metal_ctx* c) {
    if (!c) return;
    vx_metal_wait_idle(c);
    vx_objc_release(c->drawable);
    c->drawable = NULL;
    c->drawable_tex = NULL;
    if (c->layer && c->view) {
        VX_MSG1(void, c->view, "setLayer:", vx_id, NULL);
    }
    vx_objc_release(c->layer);
    vx_objc_release(c->view);
    c->layer = NULL;
    c->view = NULL;
}

static inline void vx_metal_destroy(vx_metal_ctx* c) {
    if (!c) return;
    vx_mtl_end_encoder(c);
    vx_objc_release(c->cb);
    c->cb = NULL;
    vx_metal_wait_idle(c);
    vx_metal_destroy_surface(c);
    for (uint32_t i = 0; i < c->buf_count; i++) if (c->buffers[i].alive) vx_objc_release(c->buffers[i].buf);
    for (uint32_t i = 0; i < c->tex_count; i++) if (c->textures[i].alive) vx_objc_release(c->textures[i].tex);
    for (uint32_t i = 0; i < c->smp_count; i++) if (c->samplers[i].alive) vx_objc_release(c->samplers[i].smp);
    for (uint32_t i = 0; i < c->pipe_count; i++) {
        vx_mtl_pipe_slot* p = &c->pipes[i];
        if (!p->alive) continue;
        vx_objc_release(p->cpso);
        vx_objc_release(p->rp_desc);
        vx_objc_release(p->depth_state);
        for (uint32_t v = 0; v < p->variant_count; v++) vx_objc_release(p->variants[v].pso);
    }
    for (uint32_t i = 0; i < c->blas_count; i++) {
        if (!c->blases[i].alive) continue;
        vx_objc_release(c->blases[i].as);
        vx_objc_release(c->blases[i].scratch);
        vx_objc_release(c->blases[i].desc);
    }
    for (uint32_t i = 0; i < c->tlas_count; i++) {
        if (!c->tlases[i].alive) continue;
        vx_objc_release(c->tlases[i].as);
        vx_objc_release(c->tlases[i].scratch);
        vx_objc_release(c->tlases[i].inst_buf);
        vx_objc_release(c->tlases[i].blas_array);
    }
    vx_objc_release(c->last_cb);
    vx_objc_release(c->queue);
    vx_objc_release(c->dev);
    free(c);
}

static inline const char* vx_metal_device_name(const vx_metal_ctx* c) { return c ? c->device_name : ""; }
static inline const char* vx_metal_last_error(const vx_metal_ctx* c) { return c ? c->last_error : ""; }
static inline bool vx_metal_has_ray_query(const vx_metal_ctx* c) { return c ? c->has_rt : false; }
static inline uint32_t vx_metal_swap_w(const vx_metal_ctx* c) { return c ? c->swap_w : 0; }
static inline uint32_t vx_metal_swap_h(const vx_metal_ctx* c) { return c ? c->swap_h : 0; }

/* ----- Buffers ----- */

static inline uint32_t vx_metal_create_buffer(vx_metal_ctx* c, size_t size_bytes, uint32_t usage, uint32_t location) {
    (void)usage;
    if (!c || !c->dev) return 0;
    uint32_t slot = c->buf_count;
    for (uint32_t i = 0; i < c->buf_count; i++) {
        if (!c->buffers[i].alive) { slot = i; break; }
    }
    if (slot >= VX_MTL_MAX_RES) return 0;
    /* Unified memory: everything is CPU-visible. Discrete GPUs: GPU-only buffers live in VRAM. */
    bool shared = c->unified_memory || location != 0;
    vx_id buf = vx_mtl_new_buffer(c, size_bytes, shared ? 0ul : VX_MTL_RES_STORAGE_PRIVATE);
    if (!buf) return 0;
    if (shared) memset(VX_MSG0(void*, buf, "contents"), 0, size_bytes > 0 ? size_bytes : 16);
    c->buffers[slot].alive = true;
    c->buffers[slot].buf = buf;
    c->buffers[slot].size = size_bytes;
    c->buffers[slot].shared = shared;
    if (slot == c->buf_count) c->buf_count++;
    return vx_mtl_pack(slot + 1);
}

static inline void vx_metal_destroy_buffer(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->buf_count || !c->buffers[s].alive) return;
    vx_objc_release(c->buffers[s].buf);
    c->buffers[s].alive = false;
    c->buffers[s].buf = NULL;
}

static inline bool vx_metal_write_buffer(vx_metal_ctx* c, uint32_t handle, size_t offset, const void* data, size_t len) {
    if (!c) return false;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->buf_count || !c->buffers[s].alive) return false;
    vx_mtl_buf_slot* b = &c->buffers[s];
    if (len == 0) return true;
    if (offset + len > b->size) return false;
    /* Buffer writes are synchronous: never overwrite data a submitted command buffer may still read. */
    vx_metal_wait_idle(c);
    if (b->shared) {
        memcpy((uint8_t*)VX_MSG0(void*, b->buf, "contents") + offset, data, len);
        return true;
    }
    void* pool = vx_objc_pool_push();
    vx_id stg = vx_mtl_new_buffer(c, len, 0ul);
    bool ok = false;
    if (stg) {
        memcpy(VX_MSG0(void*, stg, "contents"), data, len);
        vx_id cb = vx_mtl_imm_begin(c);
        if (cb) {
            vx_id blit = VX_MSG0(vx_id, cb, "blitCommandEncoder");
            VX_MSG5(void, blit, "copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:",
                    vx_id, stg, unsigned long, 0ul, vx_id, b->buf, unsigned long, (unsigned long)offset, unsigned long, (unsigned long)len);
            VX_MSG0(void, blit, "endEncoding");
            ok = vx_mtl_imm_finish(c, cb);
        }
        vx_objc_release(stg);
    }
    vx_objc_pool_pop(pool);
    return ok;
}

static inline bool vx_metal_read_buffer(vx_metal_ctx* c, uint32_t handle, size_t offset, void* dst, size_t len) {
    if (!c) return false;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->buf_count || !c->buffers[s].alive) return false;
    vx_mtl_buf_slot* b = &c->buffers[s];
    if (len == 0) return true;
    if (offset + len > b->size) return false;
    vx_metal_wait_idle(c);
    if (b->shared) {
        memcpy(dst, (const uint8_t*)VX_MSG0(void*, b->buf, "contents") + offset, len);
        return true;
    }
    void* pool = vx_objc_pool_push();
    vx_id stg = vx_mtl_new_buffer(c, len, 0ul);
    bool ok = false;
    if (stg) {
        vx_id cb = vx_mtl_imm_begin(c);
        if (cb) {
            vx_id blit = VX_MSG0(vx_id, cb, "blitCommandEncoder");
            VX_MSG5(void, blit, "copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:",
                    vx_id, b->buf, unsigned long, (unsigned long)offset, vx_id, stg, unsigned long, 0ul, unsigned long, (unsigned long)len);
            VX_MSG0(void, blit, "endEncoding");
            ok = vx_mtl_imm_finish(c, cb);
            if (ok) memcpy(dst, VX_MSG0(void*, stg, "contents"), len);
        }
        vx_objc_release(stg);
    }
    vx_objc_pool_pop(pool);
    return ok;
}

/* ----- Textures & Samplers ----- */

static inline uint32_t vx_metal_create_texture(vx_metal_ctx* c, uint32_t w, uint32_t h, uint32_t fmt_code, uint32_t usage) {
    if (!c || !c->dev || w == 0 || h == 0) return 0;
    uint32_t slot = c->tex_count;
    for (uint32_t i = 0; i < c->tex_count; i++) {
        if (!c->textures[i].alive) { slot = i; break; }
    }
    if (slot >= VX_MTL_MAX_RES) return 0;
    uint32_t bpp = 4;
    bool is_depth = false;
    unsigned long pf = vx_mtl_pixfmt(fmt_code, &bpp, &is_depth);
    if (usage == 0) usage = (1u << 0) | (1u << 5); /* TEX_SAMPLED | TEX_TRANSFER_DST */

    void* pool = vx_objc_pool_push();
    vx_id td = VX_MSG4(vx_id, VX_CLS("MTLTextureDescriptor"), "texture2DDescriptorWithPixelFormat:width:height:mipmapped:",
                       unsigned long, pf, unsigned long, (unsigned long)w, unsigned long, (unsigned long)h, bool, false);
    unsigned long mu = VX_MTL_USAGE_READ;
    if (usage & (1u << 1)) mu |= VX_MTL_USAGE_WRITE;            /* TEX_STORAGE */
    if (usage & ((1u << 2) | (1u << 3))) mu |= VX_MTL_USAGE_RT;  /* TEX_COLOR/DEPTH_ATTACHMENT */
    if (is_depth) mu |= VX_MTL_USAGE_RT;
    VX_MSG1(void, td, "setUsage:", unsigned long, mu);
    VX_MSG1(void, td, "setStorageMode:", unsigned long, VX_MTL_STORAGE_PRIVATE);
    vx_id tex = VX_MSG1(vx_id, c->dev, "newTextureWithDescriptor:", vx_id, td);
    vx_objc_pool_pop(pool);
    if (!tex) return 0;

    vx_mtl_tex_slot* t = &c->textures[slot];
    memset(t, 0, sizeof(*t));
    t->alive = true;
    t->tex = tex;
    t->width = w;
    t->height = h;
    t->pixfmt = pf;
    t->bpp = bpp;
    t->is_depth = is_depth;
    if (slot == c->tex_count) c->tex_count++;
    return vx_mtl_pack(slot + 1);
}

static inline void vx_metal_destroy_texture(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->tex_count || !c->textures[s].alive) return;
    vx_objc_release(c->textures[s].tex);
    c->textures[s].alive = false;
    c->textures[s].tex = NULL;
}

static inline bool vx_metal_write_texture(vx_metal_ctx* c, uint32_t handle, const void* data, size_t len) {
    if (!c || !data) return false;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->tex_count || !c->textures[s].alive) return false;
    vx_mtl_tex_slot* t = &c->textures[s];
    if (t->is_depth) return false;
    size_t row = (size_t)t->width * t->bpp;
    size_t total = row * t->height;
    if (len < total) return false;
    vx_metal_wait_idle(c);
    void* pool = vx_objc_pool_push();
    bool ok = false;
    vx_id stg = vx_mtl_new_buffer(c, total, 0ul);
    if (stg) {
        memcpy(VX_MSG0(void*, stg, "contents"), data, total);
        vx_id cb = vx_mtl_imm_begin(c);
        if (cb) {
            vx_id blit = VX_MSG0(vx_id, cb, "blitCommandEncoder");
            vx_mtl_size sz = { t->width, t->height, 1 };
            vx_mtl_origin org = { 0, 0, 0 };
            ((void (*)(vx_id, vx_sel, vx_id, unsigned long, unsigned long, unsigned long, vx_mtl_size, vx_id, unsigned long, unsigned long, vx_mtl_origin))vx_objc.msg_send)(
                blit, VX_SEL("copyFromBuffer:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:toTexture:destinationSlice:destinationLevel:destinationOrigin:"),
                stg, 0ul, (unsigned long)row, (unsigned long)total, sz, t->tex, 0ul, 0ul, org);
            VX_MSG0(void, blit, "endEncoding");
            ok = vx_mtl_imm_finish(c, cb);
        }
        vx_objc_release(stg);
    }
    vx_objc_pool_pop(pool);
    return ok;
}

static inline bool vx_metal_read_texture(vx_metal_ctx* c, uint32_t handle, void* dst, size_t dst_len) {
    if (!c || !dst) return false;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->tex_count || !c->textures[s].alive) return false;
    vx_mtl_tex_slot* t = &c->textures[s];
    if (t->is_depth) return false;
    size_t row = (size_t)t->width * t->bpp;
    size_t total = row * t->height;
    vx_metal_wait_idle(c);
    void* pool = vx_objc_pool_push();
    bool ok = false;
    vx_id stg = vx_mtl_new_buffer(c, total, 0ul);
    if (stg) {
        vx_id cb = vx_mtl_imm_begin(c);
        if (cb) {
            vx_id blit = VX_MSG0(vx_id, cb, "blitCommandEncoder");
            vx_mtl_size sz = { t->width, t->height, 1 };
            vx_mtl_origin org = { 0, 0, 0 };
            ((void (*)(vx_id, vx_sel, vx_id, unsigned long, unsigned long, vx_mtl_origin, vx_mtl_size, vx_id, unsigned long, unsigned long, unsigned long))vx_objc.msg_send)(
                blit, VX_SEL("copyFromTexture:sourceSlice:sourceLevel:sourceOrigin:sourceSize:toBuffer:destinationOffset:destinationBytesPerRow:destinationBytesPerImage:"),
                t->tex, 0ul, 0ul, org, sz, stg, 0ul, (unsigned long)row, (unsigned long)total);
            VX_MSG0(void, blit, "endEncoding");
            ok = vx_mtl_imm_finish(c, cb);
            if (ok) memcpy(dst, VX_MSG0(void*, stg, "contents"), dst_len < total ? dst_len : total);
        }
        vx_objc_release(stg);
    }
    vx_objc_pool_pop(pool);
    return ok;
}

static inline uint32_t vx_metal_create_sampler(vx_metal_ctx* c, uint32_t mag, uint32_t min, uint32_t mip,
                                               uint32_t wrap_u, uint32_t wrap_v, uint32_t wrap_w, uint32_t max_aniso) {
    if (!c || !c->dev) return 0;
    uint32_t slot = c->smp_count;
    for (uint32_t i = 0; i < c->smp_count; i++) {
        if (!c->samplers[i].alive) { slot = i; break; }
    }
    if (slot >= VX_MTL_MAX_RES) return 0;
    /* Vex: Linear=0, Nearest=1. Metal: Nearest=0, Linear=1 (mip: Nearest=1, Linear=2). */
    /* Vex: Repeat=0, ClampToEdge=1, MirroredRepeat=2. Metal: Clamp=0, Repeat=2, Mirror=3. */
    static const unsigned long addr[3] = { 2ul, 0ul, 3ul };
    vx_id sd = vx_objc_new("MTLSamplerDescriptor");
    if (!sd) return 0;
    VX_MSG1(void, sd, "setMagFilter:", unsigned long, mag == 1 ? 0ul : 1ul);
    VX_MSG1(void, sd, "setMinFilter:", unsigned long, min == 1 ? 0ul : 1ul);
    VX_MSG1(void, sd, "setMipFilter:", unsigned long, mip == 1 ? 1ul : 2ul);
    VX_MSG1(void, sd, "setSAddressMode:", unsigned long, addr[wrap_u < 3 ? wrap_u : 0]);
    VX_MSG1(void, sd, "setTAddressMode:", unsigned long, addr[wrap_v < 3 ? wrap_v : 0]);
    VX_MSG1(void, sd, "setRAddressMode:", unsigned long, addr[wrap_w < 3 ? wrap_w : 0]);
    if (max_aniso > 1) VX_MSG1(void, sd, "setMaxAnisotropy:", unsigned long, (unsigned long)(max_aniso > 16 ? 16 : max_aniso));
    vx_id smp = VX_MSG1(vx_id, c->dev, "newSamplerStateWithDescriptor:", vx_id, sd);
    vx_objc_release(sd);
    if (!smp) return 0;
    c->samplers[slot].alive = true;
    c->samplers[slot].smp = smp;
    if (slot == c->smp_count) c->smp_count++;
    return vx_mtl_pack(slot + 1);
}

static inline void vx_metal_destroy_sampler(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->smp_count || !c->samplers[s].alive) return;
    vx_objc_release(c->samplers[s].smp);
    c->samplers[s].alive = false;
    c->samplers[s].smp = NULL;
}

/* ----- Pipelines ----- */

/* Compiles MSL `src` and returns the +1 `vx_main` MTLFunction (NULL + `last_error` on failure). */
static inline vx_id vx_mtl_compile(vx_metal_ctx* c, const char* src, size_t len) {
    void* pool = vx_objc_pool_push();
    vx_id err = NULL;
    vx_id lib = ((vx_id (*)(vx_id, vx_sel, vx_id, vx_id, vx_id*))vx_objc.msg_send)(
        c->dev, VX_SEL("newLibraryWithSource:options:error:"), vx_objc_str(src, len), NULL, &err);
    vx_id fn = NULL;
    if (!lib) {
        vx_mtl_set_error(c, "Metal shader compilation failed", err);
    } else {
        fn = VX_MSG1(vx_id, lib, "newFunctionWithName:", vx_id, vx_objc_str("vx_main", 7));
        if (!fn) vx_mtl_set_error(c, "Metal shader has no `vx_main` entry point", NULL);
        vx_objc_release(lib);
    }
    vx_objc_pool_pop(pool);
    return fn;
}

static inline uint32_t vx_mtl_alloc_pipe(vx_metal_ctx* c) {
    uint32_t slot = c->pipe_count;
    for (uint32_t i = 0; i < c->pipe_count; i++) {
        if (!c->pipes[i].alive) { slot = i; break; }
    }
    return slot;
}

static inline void vx_mtl_copy_bindings(const vx_gpu_shader_desc* d, vx_gpu_handle_binding* dst, size_t* count, uint32_t* push_size) {
    *count = 0;
    *push_size = 0;
    if (!d) return;
    *push_size = d->push_size;
    size_t n = d->binding_count < VX_MTL_MAX_BINDINGS ? d->binding_count : VX_MTL_MAX_BINDINGS;
    if (n > 0 && d->bindings) memcpy(dst, d->bindings, n * sizeof(vx_gpu_handle_binding));
    *count = n;
}

/* Returns the PSO for the current pass formats, creating and caching a variant on demand. */
static inline vx_id vx_mtl_pso_for(vx_metal_ctx* c, vx_mtl_pipe_slot* p, unsigned long color_fmt, unsigned long depth_fmt) {
    for (uint32_t i = 0; i < p->variant_count; i++) {
        if (p->variants[i].color_fmt == color_fmt && p->variants[i].depth_fmt == depth_fmt) return p->variants[i].pso;
    }
    void* pool = vx_objc_pool_push();
    vx_id att = VX_MSG1(vx_id, VX_MSG0(vx_id, p->rp_desc, "colorAttachments"), "objectAtIndexedSubscript:", unsigned long, 0ul);
    VX_MSG1(void, att, "setPixelFormat:", unsigned long, color_fmt);
    VX_MSG1(void, p->rp_desc, "setDepthAttachmentPixelFormat:", unsigned long, depth_fmt);
    VX_MSG1(void, p->rp_desc, "setStencilAttachmentPixelFormat:", unsigned long, vx_mtl_has_stencil(depth_fmt) ? depth_fmt : VX_MTL_PIX_INVALID);
    vx_id err = NULL;
    vx_id pso = ((vx_id (*)(vx_id, vx_sel, vx_id, vx_id*))vx_objc.msg_send)(
        c->dev, VX_SEL("newRenderPipelineStateWithDescriptor:error:"), p->rp_desc, &err);
    if (!pso) vx_mtl_set_error(c, "Metal render pipeline creation failed", err);
    vx_objc_pool_pop(pool);
    if (!pso) return NULL;
    uint32_t vi = p->variant_count;
    if (vi >= VX_MTL_MAX_VARIANTS) {
        vi = VX_MTL_MAX_VARIANTS - 1;
        vx_objc_release(p->variants[vi].pso);
    } else {
        p->variant_count++;
    }
    p->variants[vi].color_fmt = color_fmt;
    p->variants[vi].depth_fmt = depth_fmt;
    p->variants[vi].pso = pso;
    return pso;
}

static inline unsigned long vx_mtl_vattr_fmt(uint32_t comps, uint32_t fmt) {
    /* MTLVertexFormat: Float=28..Float4=31, Int=32..Int4=35, UInt=36..UInt4=39 */
    if (comps < 1) comps = 1;
    if (comps > 4) comps = 4;
    unsigned long base = fmt == 1 ? 32ul : fmt == 2 ? 36ul : 28ul;
    return base + (comps - 1);
}

static inline unsigned long vx_mtl_cmp(uint32_t cmp) {
    /* Vex: Less, LessOrEqual, Equal, Greater, GreaterOrEqual, NotEqual, Always, Never */
    static const unsigned long map[8] = { 1ul, 3ul, 2ul, 4ul, 6ul, 5ul, 7ul, 0ul };
    return map[cmp < 8 ? cmp : 0];
}

static inline uint32_t vx_metal_create_raster_pipeline(
    vx_metal_ctx* c,
    const char* vs_src, size_t vs_len,
    const char* fs_src, size_t fs_len,
    const vx_gpu_shader_desc* vs_desc,
    const vx_gpu_shader_desc* fs_desc,
    uint32_t topology,
    uint32_t cull,
    uint32_t front_face,
    bool wireframe,
    uint32_t blend_mode,
    bool depth_test,
    bool depth_write,
    uint32_t depth_cmp,
    uint32_t color_fmt,
    bool has_depth,
    uint32_t depth_fmt
) {
    if (!c || !c->dev) return 0;
    uint32_t slot = vx_mtl_alloc_pipe(c);
    if (slot >= VX_MTL_MAX_RES) return 0;
    vx_id vs = vx_mtl_compile(c, vs_src, vs_len);
    if (!vs) return 0;
    vx_id fs = vx_mtl_compile(c, fs_src, fs_len);
    if (!fs) { vx_objc_release(vs); return 0; }

    void* pool = vx_objc_pool_push();
    vx_id rp = vx_objc_new("MTLRenderPipelineDescriptor");
    VX_MSG1(void, rp, "setVertexFunction:", vx_id, vs);
    VX_MSG1(void, rp, "setFragmentFunction:", vx_id, fs);
    vx_objc_release(vs);
    vx_objc_release(fs);

    if (vs_desc && vs_desc->vertex_attr_count > 0 && vs_desc->vertex_attrs) {
        vx_id vd = VX_MSG0(vx_id, VX_CLS("MTLVertexDescriptor"), "vertexDescriptor");
        vx_id attrs = VX_MSG0(vx_id, vd, "attributes");
        for (size_t i = 0; i < vs_desc->vertex_attr_count; i++) {
            const vx_gpu_vertex_attr* va = &vs_desc->vertex_attrs[i];
            vx_id a = VX_MSG1(vx_id, attrs, "objectAtIndexedSubscript:", unsigned long, (unsigned long)va->location);
            VX_MSG1(void, a, "setFormat:", unsigned long, vx_mtl_vattr_fmt(va->components, va->format));
            VX_MSG1(void, a, "setOffset:", unsigned long, (unsigned long)va->offset);
            VX_MSG1(void, a, "setBufferIndex:", unsigned long, (unsigned long)VX_MTL_VB_BASE);
        }
        vx_id lay = VX_MSG1(vx_id, VX_MSG0(vx_id, vd, "layouts"), "objectAtIndexedSubscript:", unsigned long, (unsigned long)VX_MTL_VB_BASE);
        VX_MSG1(void, lay, "setStride:", unsigned long, (unsigned long)(vs_desc->vertex_stride > 0 ? vs_desc->vertex_stride : 4));
        VX_MSG1(void, lay, "setStepFunction:", unsigned long, 1ul /* PerVertex */);
        VX_MSG1(void, lay, "setStepRate:", unsigned long, 1ul);
        VX_MSG1(void, rp, "setVertexDescriptor:", vx_id, vd);
    }

    vx_id att = VX_MSG1(vx_id, VX_MSG0(vx_id, rp, "colorAttachments"), "objectAtIndexedSubscript:", unsigned long, 0ul);
    if (blend_mode >= 1 && blend_mode <= 3) {
        /* MTLBlendFactor: One=1, SourceAlpha=4, OneMinusSourceAlpha=5 */
        unsigned long src = blend_mode == 1 ? 4ul : 1ul;
        unsigned long dst = blend_mode == 2 ? 1ul : 5ul;
        VX_MSG1(void, att, "setBlendingEnabled:", bool, true);
        VX_MSG1(void, att, "setSourceRGBBlendFactor:", unsigned long, src);
        VX_MSG1(void, att, "setDestinationRGBBlendFactor:", unsigned long, dst);
        VX_MSG1(void, att, "setSourceAlphaBlendFactor:", unsigned long, 1ul);
        VX_MSG1(void, att, "setDestinationAlphaBlendFactor:", unsigned long, dst);
    }

    vx_id dsd = vx_objc_new("MTLDepthStencilDescriptor");
    VX_MSG1(void, dsd, "setDepthCompareFunction:", unsigned long, depth_test ? vx_mtl_cmp(depth_cmp) : 7ul /* Always */);
    VX_MSG1(void, dsd, "setDepthWriteEnabled:", bool, depth_test && depth_write);
    vx_id ds_state = VX_MSG1(vx_id, c->dev, "newDepthStencilStateWithDescriptor:", vx_id, dsd);
    vx_objc_release(dsd);
    vx_objc_pool_pop(pool);

    vx_mtl_pipe_slot* p = &c->pipes[slot];
    memset(p, 0, sizeof(*p));
    p->rp_desc = rp;
    p->depth_state = ds_state;
    /* Topology: TriangleList, TriangleStrip, LineList, LineStrip, PointList -> MTLPrimitiveType */
    static const unsigned long prim[5] = { 3ul, 4ul, 1ul, 2ul, 0ul };
    p->prim_type = prim[topology < 5 ? topology : 0];
    p->cull = cull == 1 ? 2ul : cull == 2 ? 1ul : 0ul;
    p->winding = front_face == 0 ? 1ul /* CounterClockwise */ : 0ul;
    p->fill = wireframe ? 1ul : 0ul;
    vx_mtl_copy_bindings(vs_desc, p->vs_bindings, &p->vs_binding_count, &p->vs_push_size);
    vx_mtl_copy_bindings(fs_desc, p->fs_bindings, &p->fs_binding_count, &p->fs_push_size);

    /* Build the declared-format variant now so shader/pipeline errors surface at creation. */
    unsigned long cf = color_fmt == 0xFFFFFFFFu ? c->swap_fmt : vx_mtl_pixfmt(color_fmt, NULL, NULL);
    unsigned long df = has_depth ? vx_mtl_pixfmt(depth_fmt, NULL, NULL) : VX_MTL_PIX_INVALID;
    if (!vx_mtl_pso_for(c, p, cf, df)) {
        vx_objc_release(p->rp_desc);
        vx_objc_release(p->depth_state);
        memset(p, 0, sizeof(*p));
        return 0;
    }
    p->alive = true;
    if (slot == c->pipe_count) c->pipe_count++;
    return vx_mtl_pack(slot + 1);
}

static inline uint32_t vx_metal_create_compute_pipeline(vx_metal_ctx* c, const char* cs_src, size_t cs_len, const vx_gpu_shader_desc* cs_desc) {
    if (!c || !c->dev) return 0;
    uint32_t slot = vx_mtl_alloc_pipe(c);
    if (slot >= VX_MTL_MAX_RES) return 0;
    vx_id fn = vx_mtl_compile(c, cs_src, cs_len);
    if (!fn) return 0;
    void* pool = vx_objc_pool_push();
    vx_id err = NULL;
    vx_id cpso = ((vx_id (*)(vx_id, vx_sel, vx_id, vx_id*))vx_objc.msg_send)(
        c->dev, VX_SEL("newComputePipelineStateWithFunction:error:"), fn, &err);
    if (!cpso) vx_mtl_set_error(c, "Metal compute pipeline creation failed", err);
    vx_objc_pool_pop(pool);
    vx_objc_release(fn);
    if (!cpso) return 0;
    vx_mtl_pipe_slot* p = &c->pipes[slot];
    memset(p, 0, sizeof(*p));
    p->alive = true;
    p->is_compute = true;
    p->cpso = cpso;
    p->local[0] = cs_desc && cs_desc->local_x > 0 ? cs_desc->local_x : 1;
    p->local[1] = cs_desc && cs_desc->local_y > 0 ? cs_desc->local_y : 1;
    p->local[2] = cs_desc && cs_desc->local_z > 0 ? cs_desc->local_z : 1;
    vx_mtl_copy_bindings(cs_desc, p->vs_bindings, &p->vs_binding_count, &p->vs_push_size);
    if (slot == c->pipe_count) c->pipe_count++;
    return vx_mtl_pack(slot + 1);
}

static inline void vx_metal_destroy_pipeline(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->pipe_count || !c->pipes[s].alive) return;
    vx_mtl_pipe_slot* p = &c->pipes[s];
    vx_objc_release(p->cpso);
    vx_objc_release(p->rp_desc);
    vx_objc_release(p->depth_state);
    for (uint32_t v = 0; v < p->variant_count; v++) vx_objc_release(p->variants[v].pso);
    memset(p, 0, sizeof(*p));
    if (c->bound_pipe == handle) c->bound_pipe = 0;
}

/* ----- Acceleration Structures ----- */

static inline uint32_t vx_metal_create_blas(
    vx_metal_ctx* c,
    uint32_t vbuf, uint32_t vstride, uint32_t vcount,
    uint32_t ibuf, uint32_t icount, bool opaque
) {
    if (!c || !c->has_rt) return 0;
    vx_id vb = vx_mtl_buffer(c, vbuf);
    if (!vb || vstride == 0) return 0;
    vx_id ib = ibuf != 0 && icount > 0 ? vx_mtl_buffer(c, ibuf) : NULL;
    uint32_t slot = c->blas_count;
    for (uint32_t i = 0; i < c->blas_count; i++) {
        if (!c->blases[i].alive) { slot = i; break; }
    }
    if (slot >= VX_MTL_MAX_RES) return 0;

    void* pool = vx_objc_pool_push();
    vx_id geom = VX_MSG0(vx_id, VX_CLS("MTLAccelerationStructureTriangleGeometryDescriptor"), "descriptor");
    VX_MSG1(void, geom, "setVertexBuffer:", vx_id, vb);
    VX_MSG1(void, geom, "setVertexBufferOffset:", unsigned long, 0ul);
    VX_MSG1(void, geom, "setVertexStride:", unsigned long, (unsigned long)vstride);
    if (ib) {
        VX_MSG1(void, geom, "setIndexBuffer:", vx_id, ib);
        VX_MSG1(void, geom, "setIndexBufferOffset:", unsigned long, 0ul);
        VX_MSG1(void, geom, "setIndexType:", unsigned long, 1ul /* UInt32 */);
        VX_MSG1(void, geom, "setTriangleCount:", unsigned long, (unsigned long)(icount / 3));
    } else {
        VX_MSG1(void, geom, "setTriangleCount:", unsigned long, (unsigned long)(vcount / 3));
    }
    VX_MSG1(void, geom, "setOpaque:", bool, opaque);
    vx_id desc = VX_MSG0(vx_id, VX_CLS("MTLPrimitiveAccelerationStructureDescriptor"), "descriptor");
    vx_id arr = VX_MSG1(vx_id, VX_CLS("NSArray"), "arrayWithObject:", vx_id, geom);
    VX_MSG1(void, desc, "setGeometryDescriptors:", vx_id, arr);
    vx_mtl_as_sizes sz = vx_objc_msg_as_sizes(c->dev, "accelerationStructureSizesWithDescriptor:", desc);
    vx_id as = sz.as_size > 0 ? VX_MSG1(vx_id, c->dev, "newAccelerationStructureWithSize:", unsigned long, sz.as_size) : NULL;
    vx_id scratch = as ? vx_mtl_new_buffer(c, sz.build_scratch, VX_MTL_RES_STORAGE_PRIVATE) : NULL;
    vx_objc_retain(desc);
    vx_objc_pool_pop(pool);
    if (!as || !scratch) {
        vx_objc_release(as);
        vx_objc_release(scratch);
        vx_objc_release(desc);
        return 0;
    }
    c->blases[slot].alive = true;
    c->blases[slot].as = as;
    c->blases[slot].scratch = scratch;
    c->blases[slot].desc = desc;
    if (slot == c->blas_count) c->blas_count++;
    return vx_mtl_pack(slot + 1);
}

static inline void vx_metal_destroy_blas(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->blas_count || !c->blases[s].alive) return;
    vx_metal_wait_idle(c);
    vx_objc_release(c->blases[s].as);
    vx_objc_release(c->blases[s].scratch);
    vx_objc_release(c->blases[s].desc);
    memset(&c->blases[s], 0, sizeof(c->blases[s]));
}

static inline uint32_t vx_metal_create_tlas(vx_metal_ctx* c, uint32_t max_instances) {
    if (!c || !c->has_rt) return 0;
    if (max_instances == 0) max_instances = 1;
    uint32_t slot = c->tlas_count;
    for (uint32_t i = 0; i < c->tlas_count; i++) {
        if (!c->tlases[i].alive) { slot = i; break; }
    }
    if (slot >= VX_MTL_MAX_RES) return 0;
    void* pool = vx_objc_pool_push();
    vx_id inst_buf = vx_mtl_new_buffer(c, (size_t)max_instances * sizeof(vx_mtl_user_instance), 0ul);
    vx_id desc = VX_MSG0(vx_id, VX_CLS("MTLInstanceAccelerationStructureDescriptor"), "descriptor");
    VX_MSG1(void, desc, "setInstanceDescriptorBuffer:", vx_id, inst_buf);
    VX_MSG1(void, desc, "setInstanceDescriptorStride:", unsigned long, (unsigned long)sizeof(vx_mtl_user_instance));
    VX_MSG1(void, desc, "setInstanceDescriptorType:", unsigned long, 1ul /* UserID */);
    VX_MSG1(void, desc, "setInstanceCount:", unsigned long, (unsigned long)max_instances);
    vx_mtl_as_sizes sz = vx_objc_msg_as_sizes(c->dev, "accelerationStructureSizesWithDescriptor:", desc);
    vx_id as = sz.as_size > 0 ? VX_MSG1(vx_id, c->dev, "newAccelerationStructureWithSize:", unsigned long, sz.as_size) : NULL;
    vx_id scratch = as ? vx_mtl_new_buffer(c, sz.build_scratch, VX_MTL_RES_STORAGE_PRIVATE) : NULL;
    vx_objc_pool_pop(pool);
    if (!inst_buf || !as || !scratch) {
        vx_objc_release(inst_buf);
        vx_objc_release(as);
        vx_objc_release(scratch);
        return 0;
    }
    vx_mtl_tlas_slot* t = &c->tlases[slot];
    memset(t, 0, sizeof(*t));
    t->alive = true;
    t->as = as;
    t->scratch = scratch;
    t->inst_buf = inst_buf;
    t->max_instances = max_instances;
    if (slot == c->tlas_count) c->tlas_count++;
    return vx_mtl_pack(slot + 1);
}

static inline void vx_metal_destroy_tlas(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    uint32_t s = vx_mtl_slot(handle);
    if (s >= c->tlas_count || !c->tlases[s].alive) return;
    vx_metal_wait_idle(c);
    vx_mtl_tlas_slot* t = &c->tlases[s];
    vx_objc_release(t->as);
    vx_objc_release(t->scratch);
    vx_objc_release(t->inst_buf);
    vx_objc_release(t->blas_array);
    memset(t, 0, sizeof(*t));
}

/* ----- Surfaces (CAMetalLayer on a Cocoa NSView) ----- */

static inline uint32_t vx_metal_create_surface(vx_metal_ctx* c, uint32_t kind, size_t view, uint32_t w, uint32_t h, uint32_t present_mode, uint32_t fmt_code) {
    if (!c || !c->dev) return 0;
    if (kind != 4u /* Cocoa */ || view == 0) {
        /* Headless: frames render to nothing, like the other backends' surfaceless mode. */
        c->swap_w = w;
        c->swap_h = h;
        return 1;
    }
    vx_metal_destroy_surface(c);
    void* pool = vx_objc_pool_push();
    vx_id v = (vx_id)(uintptr_t)view;
    vx_id layer = vx_objc_retain(VX_MSG0(vx_id, VX_CLS("CAMetalLayer"), "layer"));
    if (!layer) {
        vx_objc_pool_pop(pool);
        return 0;
    }
    c->swap_fmt = fmt_code == 1 ? VX_MTL_PIX_BGRA8_SRGB : VX_MTL_PIX_BGRA8;
    VX_MSG1(void, layer, "setDevice:", vx_id, c->dev);
    VX_MSG1(void, layer, "setPixelFormat:", unsigned long, c->swap_fmt);
    VX_MSG1(void, layer, "setFramebufferOnly:", bool, true);
    if (vx_objc_responds(layer, "setDisplaySyncEnabled:")) {
        VX_MSG1(void, layer, "setDisplaySyncEnabled:", bool, present_mode != 2u);
    }
    vx_id win = VX_MSG0(vx_id, v, "window");
    double scale = win ? VX_MSG0(double, win, "backingScaleFactor") : 1.0;
    VX_MSG1(void, layer, "setContentsScale:", double, scale > 0.0 ? scale : 1.0);
    vx_cg_size ds = { (double)(w > 0 ? w : 1), (double)(h > 0 ? h : 1) };
    VX_MSG1(void, layer, "setDrawableSize:", vx_cg_size, ds);
    VX_MSG1(void, v, "setLayer:", vx_id, layer);
    VX_MSG1(void, v, "setWantsLayer:", bool, true);
    vx_objc_pool_pop(pool);
    c->layer = layer;
    c->view = vx_objc_retain(v);
    c->swap_w = w;
    c->swap_h = h;
    return 1;
}

static inline bool vx_metal_resize_surface(vx_metal_ctx* c, uint32_t w, uint32_t h) {
    if (!c) return false;
    if (w == 0 || h == 0) return true;
    c->swap_w = w;
    c->swap_h = h;
    if (!c->layer) return true;
    vx_cg_size ds = { (double)w, (double)h };
    VX_MSG1(void, c->layer, "setDrawableSize:", vx_cg_size, ds);
    return true;
}

static inline bool vx_metal_acquire_frame(vx_metal_ctx* c, uint32_t* out_idx) {
    if (!c || !out_idx) return false;
    *out_idx = 0;
    vx_objc_release(c->drawable);
    c->drawable = NULL;
    c->drawable_tex = NULL;
    if (!c->layer) return true;
    void* pool = vx_objc_pool_push();
    vx_id d = VX_MSG0(vx_id, c->layer, "nextDrawable");
    c->drawable = vx_objc_retain(d);
    c->drawable_tex = d ? VX_MSG0(vx_id, d, "texture") : NULL;
    vx_objc_pool_pop(pool);
    return c->drawable != NULL;
}

static inline bool vx_metal_present(vx_metal_ctx* c) {
    if (!c) return false;
    if (!c->drawable) return true;
    void* pool = vx_objc_pool_push();
    vx_id cb = VX_MSG0(vx_id, c->queue, "commandBuffer");
    bool ok = cb != NULL;
    if (cb) {
        VX_MSG1(void, cb, "presentDrawable:", vx_id, c->drawable);
        VX_MSG0(void, cb, "commit");
        vx_mtl_track_commit(c, cb);
    }
    vx_objc_pool_pop(pool);
    vx_objc_release(c->drawable);
    c->drawable = NULL;
    c->drawable_tex = NULL;
    return ok;
}

/* ----- Command Recording & Submission ----- */

static inline void vx_metal_cmd_begin(vx_metal_ctx* c) {
    if (!c) return;
    vx_mtl_end_encoder(c);
    vx_objc_release(c->cb);
    void* pool = vx_objc_pool_push();
    c->cb = vx_objc_retain(VX_MSG0(vx_id, c->queue, "commandBuffer"));
    vx_objc_pool_pop(pool);
    c->bound_pipe = 0;
    c->push_len = 0;
    c->ib_handle = 0;
    memset(c->vb_handle, 0, sizeof(c->vb_handle));
}

static inline void vx_metal_cmd_begin_render_pass(
    vx_metal_ctx* c,
    uint32_t color_tex, bool clear_color, float r, float g, float b, float a,
    uint32_t depth_tex, bool clear_depth, float depth_val
) {
    if (!c || !c->cb) return;
    vx_mtl_end_encoder(c);
    void* pool = vx_objc_pool_push();
    vx_id rpd = VX_MSG0(vx_id, VX_CLS("MTLRenderPassDescriptor"), "renderPassDescriptor");
    c->pass_color_fmt = VX_MTL_PIX_INVALID;
    c->pass_depth_fmt = VX_MTL_PIX_INVALID;
    c->pass_w = c->swap_w > 0 ? c->swap_w : 16;
    c->pass_h = c->swap_h > 0 ? c->swap_h : 16;

    vx_id ctex = color_tex != 0 ? vx_mtl_texture(c, color_tex) : NULL;
    if (ctex) {
        if ((color_tex & 0xFF000000u) == VX_MTL_SWAPCHAIN_TEX) {
            c->pass_color_fmt = c->swap_fmt;
        } else {
            vx_mtl_tex_slot* t = &c->textures[vx_mtl_slot(color_tex)];
            c->pass_color_fmt = t->pixfmt;
        }
        c->pass_w = (uint32_t)VX_MSG0(unsigned long, ctex, "width");
        c->pass_h = (uint32_t)VX_MSG0(unsigned long, ctex, "height");
        vx_id att = VX_MSG1(vx_id, VX_MSG0(vx_id, rpd, "colorAttachments"), "objectAtIndexedSubscript:", unsigned long, 0ul);
        VX_MSG1(void, att, "setTexture:", vx_id, ctex);
        VX_MSG1(void, att, "setLoadAction:", unsigned long, clear_color ? 2ul : 1ul);
        VX_MSG1(void, att, "setStoreAction:", unsigned long, 1ul);
        vx_mtl_clear_color cc = { r, g, b, a };
        VX_MSG1(void, att, "setClearColor:", vx_mtl_clear_color, cc);
    }
    uint32_t ds = vx_mtl_slot(depth_tex);
    if (ds < c->tex_count && c->textures[ds].alive && c->textures[ds].is_depth) {
        vx_mtl_tex_slot* dt = &c->textures[ds];
        c->pass_depth_fmt = dt->pixfmt;
        if (!ctex) {
            c->pass_w = dt->width;
            c->pass_h = dt->height;
        }
        vx_id da = VX_MSG0(vx_id, rpd, "depthAttachment");
        VX_MSG1(void, da, "setTexture:", vx_id, dt->tex);
        VX_MSG1(void, da, "setLoadAction:", unsigned long, clear_depth ? 2ul : 1ul);
        VX_MSG1(void, da, "setStoreAction:", unsigned long, 1ul);
        VX_MSG1(void, da, "setClearDepth:", double, (double)depth_val);
        if (vx_mtl_has_stencil(dt->pixfmt)) {
            vx_id sa = VX_MSG0(vx_id, rpd, "stencilAttachment");
            VX_MSG1(void, sa, "setTexture:", vx_id, dt->tex);
            VX_MSG1(void, sa, "setLoadAction:", unsigned long, 2ul);
            VX_MSG1(void, sa, "setStoreAction:", unsigned long, 0ul);
        }
    }
    c->enc = vx_objc_retain(VX_MSG1(vx_id, c->cb, "renderCommandEncoderWithDescriptor:", vx_id, rpd));
    vx_objc_pool_pop(pool);
    c->enc_kind = c->enc ? VX_MTL_ENC_RENDER : VX_MTL_ENC_NONE;
}

static inline void vx_metal_cmd_end_render_pass(vx_metal_ctx* c) {
    if (!c || c->enc_kind != VX_MTL_ENC_RENDER) return;
    vx_mtl_end_encoder(c);
}

static inline void vx_metal_cmd_set_viewport(vx_metal_ctx* c, float x, float y, float w, float h, float min_d, float max_d) {
    if (!c || c->enc_kind != VX_MTL_ENC_RENDER) return;
    vx_mtl_viewport vp = { x, y, w, h, min_d, max_d };
    VX_MSG1(void, c->enc, "setViewport:", vx_mtl_viewport, vp);
}

static inline void vx_metal_cmd_set_scissor(vx_metal_ctx* c, int32_t x, int32_t y, uint32_t w, uint32_t h) {
    if (!c || c->enc_kind != VX_MTL_ENC_RENDER) return;
    /* Metal rejects scissor rects outside the attachment; clamp like D3D/Vulkan clip silently. */
    int64_t x0 = x < 0 ? 0 : x, y0 = y < 0 ? 0 : y;
    int64_t x1 = (int64_t)x + w, y1 = (int64_t)y + h;
    if (x1 > (int64_t)c->pass_w) x1 = c->pass_w;
    if (y1 > (int64_t)c->pass_h) y1 = c->pass_h;
    if (x0 > x1) x0 = x1;
    if (y0 > y1) y0 = y1;
    vx_mtl_scissor sc = { (unsigned long)x0, (unsigned long)y0, (unsigned long)(x1 - x0), (unsigned long)(y1 - y0) };
    VX_MSG1(void, c->enc, "setScissorRect:", vx_mtl_scissor, sc);
}

static inline void vx_metal_cmd_bind_pipeline(vx_metal_ctx* c, uint32_t handle) {
    if (!c) return;
    c->bound_pipe = handle;
}

static inline void vx_metal_cmd_push_constants(vx_metal_ctx* c, const uint8_t* data, size_t len) {
    if (!c || !data) return;
    size_t n = len <= sizeof(c->push) ? len : sizeof(c->push);
    memset(c->push, 0, sizeof(c->push));
    memcpy(c->push, data, n);
    c->push_len = n;
}

static inline uint32_t vx_mtl_push_u32(vx_metal_ctx* c, uint32_t off) {
    uint32_t v = 0;
    if ((size_t)off + 4 <= sizeof(c->push)) memcpy(&v, c->push + off, 4);
    return v;
}

/* Marks every BLAS referenced by `t` resident for the current encoder (required for instance ASes). */
static inline void vx_mtl_use_blases(vx_metal_ctx* c, vx_mtl_tlas_slot* t, bool render) {
    if (!t->blas_array) return;
    unsigned long n = VX_MSG0(unsigned long, t->blas_array, "count");
    for (unsigned long i = 0; i < n; i++) {
        vx_id as = VX_MSG1(vx_id, t->blas_array, "objectAtIndex:", unsigned long, i);
        if (render) VX_MSG3(void, c->enc, "useResource:usage:stages:", vx_id, as, unsigned long, VX_MTL_USAGE_READ, unsigned long, 3ul);
        else VX_MSG2(void, c->enc, "useResource:usage:", vx_id, as, unsigned long, VX_MTL_USAGE_READ);
    }
}

/* Binds the push bytes and every handle they reference for one stage of the bound pipeline.
 * `stage`: 0 = vertex, 1 = fragment, 2 = compute. */
static inline void vx_mtl_bind_stage(vx_metal_ctx* c, const vx_gpu_handle_binding* bindings, size_t count, uint32_t push_size, uint32_t stage) {
    static const char* bytes_sel[3] = { "setVertexBytes:length:atIndex:", "setFragmentBytes:length:atIndex:", "setBytes:length:atIndex:" };
    static const char* buf_sel[3] = { "setVertexBuffer:offset:atIndex:", "setFragmentBuffer:offset:atIndex:", "setBuffer:offset:atIndex:" };
    static const char* tex_sel[3] = { "setVertexTexture:atIndex:", "setFragmentTexture:atIndex:", "setTexture:atIndex:" };
    static const char* smp_sel[3] = { "setVertexSamplerState:atIndex:", "setFragmentSamplerState:atIndex:", "setSamplerState:atIndex:" };
    static const char* as_sel[3] = { "setVertexAccelerationStructure:atBufferIndex:", "setFragmentAccelerationStructure:atBufferIndex:", "setAccelerationStructure:atBufferIndex:" };
    if (push_size > 0) {
        unsigned long n = ((unsigned long)push_size + 15ul) & ~15ul;
        if (n > sizeof(c->push)) n = sizeof(c->push);
        VX_MSG3(void, c->enc, bytes_sel[stage], const void*, c->push, unsigned long, n, unsigned long, 0ul);
    }
    for (size_t i = 0; i < count; i++) {
        const vx_gpu_handle_binding* b = &bindings[i];
        uint32_t h = vx_mtl_push_u32(c, b->offset);
        if (h == 0) continue;
        if (b->kind == VX_GPU_BINDING_BUFFER) {
            vx_id buf = vx_mtl_buffer(c, h);
            if (buf) VX_MSG3(void, c->enc, buf_sel[stage], vx_id, buf, unsigned long, 0ul, unsigned long, (unsigned long)(VX_MTL_BUF_BASE + b->slot));
        } else if (b->kind == VX_GPU_BINDING_TEXTURE) {
            vx_id tex = vx_mtl_texture(c, h);
            if (tex) VX_MSG2(void, c->enc, tex_sel[stage], vx_id, tex, unsigned long, (unsigned long)b->slot);
        } else if (b->kind == VX_GPU_BINDING_SAMPLER) {
            uint32_t s = vx_mtl_slot(h);
            if (s < c->smp_count && c->samplers[s].alive) {
                VX_MSG2(void, c->enc, smp_sel[stage], vx_id, c->samplers[s].smp, unsigned long, (unsigned long)b->slot);
            }
        } else if (b->kind == VX_GPU_BINDING_TLAS) {
            uint32_t s = vx_mtl_slot(h);
            if (s < c->tlas_count && c->tlases[s].alive) {
                VX_MSG2(void, c->enc, as_sel[stage], vx_id, c->tlases[s].as, unsigned long, (unsigned long)(VX_MTL_TLAS_BASE + b->slot));
                vx_mtl_use_blases(c, &c->tlases[s], stage != 2);
            }
        }
    }
}

/* Applies the bound raster pipeline, push constants, resources, and vertex buffers before a draw. */
static inline bool vx_mtl_flush_render(vx_metal_ctx* c) {
    if (!c || c->enc_kind != VX_MTL_ENC_RENDER) return false;
    uint32_t s = vx_mtl_slot(c->bound_pipe);
    if (s >= c->pipe_count || !c->pipes[s].alive || c->pipes[s].is_compute) return false;
    vx_mtl_pipe_slot* p = &c->pipes[s];
    vx_id pso = vx_mtl_pso_for(c, p, c->pass_color_fmt, c->pass_depth_fmt);
    if (!pso) return false;
    VX_MSG1(void, c->enc, "setRenderPipelineState:", vx_id, pso);
    VX_MSG1(void, c->enc, "setDepthStencilState:", vx_id, p->depth_state);
    VX_MSG1(void, c->enc, "setCullMode:", unsigned long, p->cull);
    VX_MSG1(void, c->enc, "setFrontFacingWinding:", unsigned long, p->winding);
    VX_MSG1(void, c->enc, "setTriangleFillMode:", unsigned long, p->fill);
    vx_mtl_bind_stage(c, p->vs_bindings, p->vs_binding_count, p->vs_push_size, 0);
    vx_mtl_bind_stage(c, p->fs_bindings, p->fs_binding_count, p->fs_push_size, 1);
    for (uint32_t i = 0; i < 8; i++) {
        vx_id vb = c->vb_handle[i] ? vx_mtl_buffer(c, c->vb_handle[i]) : NULL;
        if (vb) {
            VX_MSG3(void, c->enc, "setVertexBuffer:offset:atIndex:", vx_id, vb, unsigned long, (unsigned long)c->vb_offset[i], unsigned long, (unsigned long)(VX_MTL_VB_BASE + i));
        }
    }
    return true;
}

static inline void vx_metal_cmd_bind_vertex_buffer(vx_metal_ctx* c, uint32_t slot_idx, uint32_t handle, size_t offset) {
    if (!c || slot_idx >= 8) return;
    c->vb_handle[slot_idx] = handle;
    c->vb_offset[slot_idx] = offset;
}

static inline void vx_metal_cmd_bind_index_buffer(vx_metal_ctx* c, uint32_t handle, size_t offset, uint32_t is_u16) {
    if (!c) return;
    c->ib_handle = handle;
    c->ib_offset = offset;
    c->ib_u16 = is_u16 != 0;
}

static inline void vx_metal_cmd_draw(vx_metal_ctx* c, uint32_t vc, uint32_t ic, uint32_t fv, uint32_t fi) {
    if (!vx_mtl_flush_render(c) || vc == 0 || ic == 0) return;
    vx_mtl_pipe_slot* p = &c->pipes[vx_mtl_slot(c->bound_pipe)];
    VX_MSG5(void, c->enc, "drawPrimitives:vertexStart:vertexCount:instanceCount:baseInstance:",
            unsigned long, p->prim_type, unsigned long, (unsigned long)fv, unsigned long, (unsigned long)vc,
            unsigned long, (unsigned long)ic, unsigned long, (unsigned long)fi);
}

static inline void vx_metal_cmd_draw_indexed(vx_metal_ctx* c, uint32_t icount, uint32_t inst, uint32_t first, int32_t vo, uint32_t finst) {
    if (!vx_mtl_flush_render(c) || icount == 0 || inst == 0) return;
    vx_id ib = vx_mtl_buffer(c, c->ib_handle);
    if (!ib) return;
    vx_mtl_pipe_slot* p = &c->pipes[vx_mtl_slot(c->bound_pipe)];
    unsigned long isz = c->ib_u16 ? 2ul : 4ul;
    ((void (*)(vx_id, vx_sel, unsigned long, unsigned long, unsigned long, vx_id, unsigned long, unsigned long, long, unsigned long))vx_objc.msg_send)(
        c->enc, VX_SEL("drawIndexedPrimitives:indexCount:indexType:indexBuffer:indexBufferOffset:instanceCount:baseVertex:baseInstance:"),
        p->prim_type, (unsigned long)icount, c->ib_u16 ? 0ul : 1ul, ib,
        (unsigned long)c->ib_offset + (unsigned long)first * isz, (unsigned long)inst, (long)vo, (unsigned long)finst);
}

static inline void vx_metal_cmd_dispatch(vx_metal_ctx* c, uint32_t gx, uint32_t gy, uint32_t gz) {
    if (!c || !c->cb || c->enc_kind == VX_MTL_ENC_RENDER) return;
    uint32_t s = vx_mtl_slot(c->bound_pipe);
    if (s >= c->pipe_count || !c->pipes[s].alive || !c->pipes[s].is_compute) return;
    if (gx == 0 || gy == 0 || gz == 0) return;
    if (!vx_mtl_ensure_encoder(c, VX_MTL_ENC_COMPUTE)) return;
    vx_mtl_pipe_slot* p = &c->pipes[s];
    VX_MSG1(void, c->enc, "setComputePipelineState:", vx_id, p->cpso);
    vx_mtl_bind_stage(c, p->vs_bindings, p->vs_binding_count, p->vs_push_size, 2);
    vx_mtl_size groups = { gx, gy, gz };
    vx_mtl_size threads = { p->local[0], p->local[1], p->local[2] };
    VX_MSG2(void, c->enc, "dispatchThreadgroups:threadsPerThreadgroup:", vx_mtl_size, groups, vx_mtl_size, threads);
}

static inline void vx_metal_cmd_build_blas(vx_metal_ctx* c, uint32_t blas_handle) {
    if (!c || !c->cb || c->enc_kind == VX_MTL_ENC_RENDER) return;
    uint32_t s = vx_mtl_slot(blas_handle);
    if (s >= c->blas_count || !c->blases[s].alive) return;
    if (!vx_mtl_ensure_encoder(c, VX_MTL_ENC_ACCEL)) return;
    vx_mtl_blas_slot* b = &c->blases[s];
    VX_MSG4(void, c->enc, "buildAccelerationStructure:descriptor:scratchBuffer:scratchBufferOffset:",
            vx_id, b->as, vx_id, b->desc, vx_id, b->scratch, unsigned long, 0ul);
    /* Separate encoders give each build its own hazard-tracked dependency on prior builds. */
    vx_mtl_end_encoder(c);
}

static inline void vx_metal_cmd_build_tlas(vx_metal_ctx* c, uint32_t tlas_handle, const vx_metal_rt_inst_in* insts, size_t count) {
    if (!c || !c->cb || c->enc_kind == VX_MTL_ENC_RENDER) return;
    uint32_t s = vx_mtl_slot(tlas_handle);
    if (s >= c->tlas_count || !c->tlases[s].alive) return;
    vx_mtl_tlas_slot* t = &c->tlases[s];
    uint32_t n = (uint32_t)(count < t->max_instances ? count : t->max_instances);

    void* pool = vx_objc_pool_push();
    vx_id arr = VX_MSG0(vx_id, VX_CLS("NSMutableArray"), "array");
    vx_mtl_user_instance* dst = (vx_mtl_user_instance*)VX_MSG0(void*, t->inst_buf, "contents");
    uint32_t written = 0;
    for (uint32_t i = 0; i < n && insts; i++) {
        uint32_t bs = vx_mtl_slot(insts[i].blas_handle);
        if (bs >= c->blas_count || !c->blases[bs].alive) continue;
        vx_id blas = c->blases[bs].as;
        unsigned long idx = VX_MSG1(unsigned long, arr, "indexOfObject:", vx_id, blas);
        if (idx >= VX_MSG0(unsigned long, arr, "count")) { /* NSNotFound */
            VX_MSG1(void, arr, "addObject:", vx_id, blas);
            idx = VX_MSG0(unsigned long, arr, "count") - 1;
        }
        vx_mtl_user_instance* d = &dst[written++];
        memset(d, 0, sizeof(*d));
        /* Row-major 3x4 input -> four packed float3 columns */
        for (int col = 0; col < 4; col++) {
            for (int row = 0; row < 3; row++) d->transform[col][row] = insts[i].transform[row * 4 + col];
        }
        d->options = 1u << 0; /* DisableTriangleCulling (DXR / Vulkan default) */
        d->mask = insts[i].mask;
        d->acceleration_structure_index = (uint32_t)idx;
        d->user_id = insts[i].custom_index;
    }
    vx_objc_release(t->blas_array);
    t->blas_array = vx_objc_retain(arr);

    vx_id desc = VX_MSG0(vx_id, VX_CLS("MTLInstanceAccelerationStructureDescriptor"), "descriptor");
    VX_MSG1(void, desc, "setInstanceDescriptorBuffer:", vx_id, t->inst_buf);
    VX_MSG1(void, desc, "setInstanceDescriptorStride:", unsigned long, (unsigned long)sizeof(vx_mtl_user_instance));
    VX_MSG1(void, desc, "setInstanceDescriptorType:", unsigned long, 1ul /* UserID */);
    VX_MSG1(void, desc, "setInstanceCount:", unsigned long, (unsigned long)written);
    VX_MSG1(void, desc, "setInstancedAccelerationStructures:", vx_id, arr);
    if (vx_mtl_ensure_encoder(c, VX_MTL_ENC_ACCEL)) {
        VX_MSG4(void, c->enc, "buildAccelerationStructure:descriptor:scratchBuffer:scratchBufferOffset:",
                vx_id, t->as, vx_id, desc, vx_id, t->scratch, unsigned long, 0ul);
        vx_mtl_end_encoder(c);
    }
    vx_objc_pool_pop(pool);
}

static inline void vx_metal_cmd_copy_buffer(vx_metal_ctx* c, uint32_t src, size_t src_off, uint32_t dst, size_t dst_off, size_t size) {
    if (!c || !c->cb || size == 0 || c->enc_kind == VX_MTL_ENC_RENDER) return;
    vx_id sb = vx_mtl_buffer(c, src);
    vx_id db = vx_mtl_buffer(c, dst);
    if (!sb || !db) return;
    if (!vx_mtl_ensure_encoder(c, VX_MTL_ENC_BLIT)) return;
    VX_MSG5(void, c->enc, "copyFromBuffer:sourceOffset:toBuffer:destinationOffset:size:",
            vx_id, sb, unsigned long, (unsigned long)src_off, vx_id, db, unsigned long, (unsigned long)dst_off, unsigned long, (unsigned long)size);
}

static inline void vx_metal_cmd_barrier(vx_metal_ctx* c) {
    /* Metal tracks hazards between encoders; closing the encoder orders everything before it. */
    if (!c || c->enc_kind == VX_MTL_ENC_RENDER) return;
    vx_mtl_end_encoder(c);
}

static inline bool vx_metal_cmd_submit(vx_metal_ctx* c, bool wait) {
    if (!c || !c->cb) return false;
    vx_mtl_end_encoder(c);
    vx_id cb = c->cb;
    c->cb = NULL;
    VX_MSG0(void, cb, "commit");
    vx_mtl_track_commit(c, cb);
    bool ok = true;
    if (wait) {
        VX_MSG0(void, cb, "waitUntilCompleted");
        if (VX_MSG0(unsigned long, cb, "status") == VX_MTL_CB_STATUS_ERROR) {
            vx_mtl_set_error(c, "Metal command buffer failed", VX_MSG0(vx_id, cb, "error"));
            ok = false;
        }
    }
    vx_objc_release(cb);
    return ok;
}

#endif /* VX_METAL_H */

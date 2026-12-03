/* vx_d3d_common.h: declarations shared by the Direct3D 11 and Direct3D 12 shims
 * (vx_d3d11.h, vx_d3d12.h): the format table, texture region resolution, the blit shaders and the
 * structs both Vex backends fill in. The plain structs also exist on non-Windows targets so the
 * backends type-check there.
 */
#ifndef VX_D3D_COMMON_H
#define VX_D3D_COMMON_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Command lists that can be open or in flight at once. */
#define VX_D3D_MAX_LISTS      64u
#define VX_D3D_MAX_QUERY_SETS 64u
#define VX_D3D_VERTEX_SLOTS   8u

/* A bound vertex buffer. The stride belongs to the pipeline, so bindings are kept and applied
 * again when a raster pipeline is bound: either may be bound first. */
typedef struct vx_d3d_vertex_binding {
    uint32_t buffer;
    size_t offset;
} vx_d3d_vertex_binding;

/* Pipeline state beyond the original argument list: MSAA and stencil. Ops and compare functions
 * use the Vex enum order (`StencilOp`, `CompareOp`). */
typedef struct vx_d3d_raster_ext {
    uint32_t samples;
    bool stencil;
    uint32_t front_fail, front_depth_fail, front_pass, front_cmp;
    uint32_t back_fail, back_depth_fail, back_pass, back_cmp;
    uint32_t read_mask, write_mask;
} vx_d3d_raster_ext;

/* A `TextureRegion` (0 sizes mean "the rest of the mip level"). */
typedef struct vx_d3d_region_in {
    uint32_t mip, base_layer, layer_count, x, y, z, width, height, depth;
} vx_d3d_region_in;

/* Arguments of a render pass. Load ops: 0 = clear, 1 = load, 2 = don't care. */
typedef struct vx_d3d_pass_in {
    uint32_t color_tex;
    uint32_t resolve_tex;
    uint32_t color_load;
    float r, g, b, a;
    uint32_t depth_tex;
    uint32_t depth_load;
    float clear_depth;
    uint32_t stencil_load;
    uint32_t clear_stencil;
} vx_d3d_pass_in;

#if defined(_WIN32)

typedef struct vx_d3d_format {
    DXGI_FORMAT resource;  /* resource format (typeless for depth formats, so they can be sampled) */
    DXGI_FORMAT view;      /* SRV format, and RTV format for color formats */
    DXGI_FORMAT dsv;       /* depth-stencil view format (UNKNOWN for color formats) */
    DXGI_FORMAT copy;      /* footprint format of buffer <-> texture copies */
    uint32_t block_bytes;  /* bytes per texel block as copied (depth formats: the depth plane only) */
    uint32_t block;        /* block width and height in texels */
    bool depth;
    bool stencil;
} vx_d3d_format;

/* Indexed by `gpu.backend.format_code`. Returns false for formats D3D does not have (ASTC). */
static inline bool vx_d3d_format_info(uint32_t code, vx_d3d_format* out) {
#define VX_COLOR(f, bytes) { f, f, DXGI_FORMAT_UNKNOWN, f, bytes, 1u, false, false }
#define VX_BC(f, bytes)    { f, f, DXGI_FORMAT_UNKNOWN, f, bytes, 4u, false, false }
    static const vx_d3d_format table[28] = {
        VX_COLOR(DXGI_FORMAT_R8G8B8A8_UNORM, 4),
        VX_COLOR(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, 4),
        VX_COLOR(DXGI_FORMAT_B8G8R8A8_UNORM, 4),
        VX_COLOR(DXGI_FORMAT_R16G16B16A16_FLOAT, 8),
        VX_COLOR(DXGI_FORMAT_R32G32B32A32_FLOAT, 16),
        VX_COLOR(DXGI_FORMAT_R32_FLOAT, 4),
        VX_COLOR(DXGI_FORMAT_R16G16_FLOAT, 4),
        { DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_TYPELESS, 4, 1, true, false },
        { DXGI_FORMAT_R24G8_TYPELESS, DXGI_FORMAT_R24_UNORM_X8_TYPELESS, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_R32_TYPELESS, 4, 1, true, true },
        VX_COLOR(DXGI_FORMAT_R8_UNORM, 1),
        VX_COLOR(DXGI_FORMAT_R8G8_UNORM, 2),
        VX_COLOR(DXGI_FORMAT_R16_FLOAT, 2),
        VX_COLOR(DXGI_FORMAT_R32_UINT, 4),
        VX_COLOR(DXGI_FORMAT_R32G32_FLOAT, 8),
        VX_COLOR(DXGI_FORMAT_R11G11B10_FLOAT, 4),
        VX_COLOR(DXGI_FORMAT_R10G10B10A2_UNORM, 4),
        VX_COLOR(DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, 4),
        { DXGI_FORMAT_R16_TYPELESS, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_R16_TYPELESS, 2, 1, true, false },
        { DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_R32_TYPELESS, 4, 1, true, true },
        VX_BC(DXGI_FORMAT_BC1_UNORM, 8),
        VX_BC(DXGI_FORMAT_BC1_UNORM_SRGB, 8),
        VX_BC(DXGI_FORMAT_BC3_UNORM, 16),
        VX_BC(DXGI_FORMAT_BC3_UNORM_SRGB, 16),
        VX_BC(DXGI_FORMAT_BC4_UNORM, 8),
        VX_BC(DXGI_FORMAT_BC5_UNORM, 16),
        VX_BC(DXGI_FORMAT_BC6H_UF16, 16),
        VX_BC(DXGI_FORMAT_BC7_UNORM, 16),
        VX_BC(DXGI_FORMAT_BC7_UNORM_SRGB, 16),
    };
#undef VX_COLOR
#undef VX_BC
    if (code >= 28u) return false;
    *out = table[code];
    return true;
}

/* True when texels can be copied between the two formats (the same typeless family). */
static inline bool vx_d3d_copy_compatible(uint32_t a, uint32_t b) {
    static const uint32_t pairs[5][2] = { { 0, 1 }, { 2, 16 }, { 19, 20 }, { 21, 22 }, { 26, 27 } };
    if (a == b) return true;
    for (int i = 0; i < 5; i++) {
        if ((a == pairs[i][0] && b == pairs[i][1]) || (b == pairs[i][0] && a == pairs[i][1])) return true;
    }
    return false;
}

static inline uint32_t vx_d3d_mip_dim(uint32_t base, uint32_t mip) {
    uint32_t e = mip < 32u ? base >> mip : 0u;
    return e ? e : 1u;
}

static inline uint32_t vx_d3d_full_mips(uint32_t w, uint32_t h, uint32_t d) {
    uint32_t m = w > h ? w : h;
    if (d > m) m = d;
    uint32_t n = 1;
    while (m > 1) { m >>= 1; n++; }
    return n;
}

static inline uint32_t vx_d3d_align(uint32_t v, uint32_t a) { return (v + a - 1u) / a * a; }

/* The shape of a texture, as far as region resolution cares. */
typedef struct vx_d3d_shape {
    uint32_t width, height, depth, layers, mips, block;
} vx_d3d_shape;

/* A region with every default filled in. */
typedef struct vx_d3d_region {
    uint32_t mip, base_layer, layers;
    uint32_t x, y, z, w, h, d;
    uint32_t mip_w, mip_h, mip_d;
} vx_d3d_region;

/* Resolves `r` against a texture; false when it does not fit (the command is then dropped). */
static inline bool vx_d3d_resolve_region(const vx_d3d_shape* t, const vx_d3d_region_in* r, vx_d3d_region* o) {
    if (!r || r->mip >= t->mips) return false;
    o->mip = r->mip;
    o->mip_w = vx_d3d_mip_dim(t->width, r->mip);
    o->mip_h = vx_d3d_mip_dim(t->height, r->mip);
    o->mip_d = vx_d3d_mip_dim(t->depth, r->mip);
    if (r->x >= o->mip_w || r->y >= o->mip_h || r->z >= o->mip_d) return false;
    o->base_layer = r->base_layer;
    o->layers = r->layer_count ? r->layer_count : 1u;
    if (o->base_layer >= t->layers || o->layers > t->layers - o->base_layer) return false;
    o->x = r->x; o->y = r->y; o->z = r->z;
    o->w = r->width ? r->width : o->mip_w - r->x;
    o->h = r->height ? r->height : o->mip_h - r->y;
    o->d = r->depth ? r->depth : o->mip_d - r->z;
    if (o->w > o->mip_w - o->x || o->h > o->mip_h - o->y || o->d > o->mip_d - o->z) return false;
    /* Block-compressed regions start on a block and cover whole blocks or reach the mip edge. */
    if (t->block > 1) {
        if (o->x % t->block || o->y % t->block) return false;
        if ((o->w % t->block && o->x + o->w != o->mip_w) || (o->h % t->block && o->y + o->h != o->mip_h)) return false;
    }
    return true;
}

static inline bool vx_d3d_region_is_full(const vx_d3d_region* r) {
    return r->x == 0 && r->y == 0 && r->z == 0 && r->w == r->mip_w && r->h == r->mip_h && r->d == r->mip_d;
}

/* How the texel rows of a region are laid out in a user buffer. */
typedef struct vx_d3d_buf_layout {
    uint32_t row_bytes;      /* bytes of texel data per block row */
    uint32_t rows;           /* block rows per slice */
    uint32_t slices;         /* depth slices per layer */
    uint64_t pitch;          /* bytes between rows in the buffer */
    uint64_t rows_per_image; /* rows between slices / layers in the buffer */
    uint64_t total;          /* bytes from the start offset to the end of the last row */
} vx_d3d_buf_layout;

static inline bool vx_d3d_buffer_layout(const vx_d3d_format* f, const vx_d3d_region* r,
                                        uint32_t bytes_per_row, uint32_t rows_per_image, vx_d3d_buf_layout* o) {
    o->row_bytes = (r->w + f->block - 1u) / f->block * f->block_bytes;
    o->rows = (r->h + f->block - 1u) / f->block;
    o->slices = r->d;
    o->pitch = bytes_per_row ? bytes_per_row : o->row_bytes;
    o->rows_per_image = rows_per_image ? rows_per_image : o->rows;
    if (o->pitch < o->row_bytes || o->rows_per_image < o->rows) return false;
    uint64_t images = (uint64_t)r->layers * (uint64_t)r->d;
    o->total = (images - 1u) * o->rows_per_image * o->pitch + (uint64_t)(o->rows - 1u) * o->pitch + o->row_bytes;
    return true;
}

/* UTF-8 (not NUL-terminated) -> NUL-terminated UTF-16, truncated to the buffer. */
static inline uint32_t vx_d3d_label(const char* label, size_t len, WCHAR* out, uint32_t cap) {
    int n = 0;
    if (label && len > 0) {
        if (len > 255) {
            len = 255;
            while (len > 0 && ((unsigned char)label[len] & 0xC0u) == 0x80u) len--;
        }
        n = MultiByteToWideChar(CP_UTF8, 0, label, (int)len, out, (int)cap - 1);
        if (n < 0) n = 0;
    }
    out[n] = 0;
    return (uint32_t)n;
}

/* Blits are a full-screen triangle sampling one mip level of the source (a one-slice 2D array, or
 * a volume when compiled with VX_BLIT_3D). The viewport selects the destination region. */
typedef struct vx_d3d_blit_consts {
    float rect[4];   /* source UV origin (xy) and size (zw) */
    float w_coord;   /* source W coordinate for volumes */
    float use_point; /* non-zero selects the point sampler */
    float pad[2];
} vx_d3d_blit_consts;

static const char VX_D3D_BLIT_HLSL[] =
    "cbuffer B : register(b0) { float4 rect; float w_coord; float use_point; float2 pad; };\n"
    "#ifdef VX_BLIT_3D\n"
    "Texture3D src : register(t0);\n"
    "#else\n"
    "Texture2DArray src : register(t0);\n"
    "#endif\n"
    "SamplerState linear_smp : register(s0);\n"
    "SamplerState point_smp : register(s1);\n"
    "struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };\n"
    "V vs_main(uint id : SV_VertexID) {\n"
    "    float2 t = float2((id << 1) & 2, id & 2);\n"
    "    V o;\n"
    "    o.pos = float4(t * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);\n"
    "    o.uv = rect.xy + t * rect.zw;\n"
    "    return o;\n"
    "}\n"
    "float4 ps_main(V i) : SV_Target0 {\n"
    "#ifdef VX_BLIT_3D\n"
    "    float3 c = float3(i.uv, w_coord);\n"
    "#else\n"
    "    float3 c = float3(i.uv, 0.0);\n"
    "#endif\n"
    "    if (use_point != 0.0) return src.SampleLevel(point_smp, c, 0.0);\n"
    "    return src.SampleLevel(linear_smp, c, 0.0);\n"
    "}\n";

#endif /* _WIN32 */
#endif /* VX_D3D_COMMON_H */

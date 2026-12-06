#ifndef VX_UI_FONT_H
#define VX_UI_FONT_H

#include <stdint.h>
#include <stddef.h>
#include <string.h>

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#pragma GCC diagnostic ignored "-Wsign-conversion"
#pragma GCC diagnostic ignored "-Wconversion"
#pragma GCC diagnostic ignored "-Wdouble-promotion"
#pragma GCC diagnostic ignored "-Wshadow"
#pragma GCC diagnostic ignored "-Wpedantic"
#pragma GCC diagnostic ignored "-Wimplicit-fallthrough"
#pragma GCC diagnostic ignored "-Wmissing-field-initializers"
#endif

#define STB_RECT_PACK_IMPLEMENTATION
#define STBRP_STATIC
#include "stb_rect_pack.h"

#define STB_TRUETYPE_IMPLEMENTATION
#define STBTT_STATIC
#include "stb_truetype.h"

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

#define VX_FONT_ATLAS_W 1024
#define VX_FONT_ATLAS_H 1024
#define VX_FONT_FIRST_CHAR 32
#define VX_FONT_GLYPH_COUNT 95
#define VX_FONT_TIER_COUNT 4

typedef struct vx_glyph_info {
    float u0;
    float v0;
    float u1;
    float v1;
    float xoff;
    float yoff;
    float w;
    float h;
    float xadvance;
} vx_glyph_info;

typedef struct vx_font_atlas {
    float ascent;
    float descent;
    float line_gap;
    float tier_px[VX_FONT_TIER_COUNT];
    vx_glyph_info glyphs[VX_FONT_TIER_COUNT][VX_FONT_GLYPH_COUNT];
    uint8_t alpha[VX_FONT_ATLAS_W * VX_FONT_ATLAS_H];
    int32_t ready;
} vx_font_atlas;

static inline int32_t vx_font_bake(const uint8_t* ttf_data, vx_font_atlas* out) {
    if (!ttf_data || !out) return 0;
    memset(out, 0, sizeof(*out));

    stbtt_fontinfo info;
    if (!stbtt_InitFont(&info, ttf_data, 0)) {
        return 0;
    }

    int ascent = 0, descent = 0, line_gap = 0;
    stbtt_GetFontVMetrics(&info, &ascent, &descent, &line_gap);
    float unit_scale = stbtt_ScaleForPixelHeight(&info, 1.0f);
    out->ascent = (float)ascent * unit_scale;
    out->descent = (float)descent * unit_scale;
    out->line_gap = (float)line_gap * unit_scale;

    static const float TIERS[VX_FONT_TIER_COUNT] = { 16.0f, 24.0f, 32.0f, 48.0f };
    for (int t = 0; t < VX_FONT_TIER_COUNT; t++) {
        out->tier_px[t] = TIERS[t];
    }

    stbtt_pack_context pc;
    if (!stbtt_PackBegin(&pc, out->alpha, VX_FONT_ATLAS_W, VX_FONT_ATLAS_H, 0, 2, NULL)) {
        return 0;
    }
    stbtt_PackSetOversampling(&pc, 2, 2);

    stbtt_packedchar packed[VX_FONT_TIER_COUNT][VX_FONT_GLYPH_COUNT];
    stbtt_pack_range ranges[VX_FONT_TIER_COUNT];
    for (int t = 0; t < VX_FONT_TIER_COUNT; t++) {
        ranges[t].font_size = TIERS[t];
        ranges[t].first_unicode_codepoint_in_range = VX_FONT_FIRST_CHAR;
        ranges[t].array_of_unicode_codepoints = NULL;
        ranges[t].num_chars = VX_FONT_GLYPH_COUNT;
        ranges[t].chardata_for_range = packed[t];
        ranges[t].h_oversample = 2;
        ranges[t].v_oversample = 2;
    }

    int ok = stbtt_PackFontRanges(&pc, ttf_data, 0, ranges, VX_FONT_TIER_COUNT);
    stbtt_PackEnd(&pc);
    if (!ok) {
        return 0;
    }

    float inv_w = 1.0f / (float)VX_FONT_ATLAS_W;
    float inv_h = 1.0f / (float)VX_FONT_ATLAS_H;

    for (int t = 0; t < VX_FONT_TIER_COUNT; t++) {
        float inv_px = 1.0f / TIERS[t];
        for (int i = 0; i < VX_FONT_GLYPH_COUNT; i++) {
            stbtt_packedchar p = packed[t][i];
            vx_glyph_info g;
            g.u0 = (float)p.x0 * inv_w;
            g.v0 = (float)p.y0 * inv_h;
            g.u1 = (float)p.x1 * inv_w;
            g.v1 = (float)p.y1 * inv_h;
            g.xoff = p.xoff * inv_px;
            g.yoff = p.yoff * inv_px;
            g.w = (p.xoff2 - p.xoff) * inv_px;
            g.h = (p.yoff2 - p.yoff) * inv_px;
            g.xadvance = p.xadvance * inv_px;
            out->glyphs[t][i] = g;
        }
    }

    out->ready = 1;
    return 1;
}

static inline int32_t vx_font_pick_tier(float pixel_size) {
    if (pixel_size <= 19.0f) return 0;
    if (pixel_size <= 28.0f) return 1;
    if (pixel_size <= 40.0f) return 2;
    return 3;
}

static inline void vx_font_to_rgba8(const vx_font_atlas* atlas, uint8_t* rgba_out, size_t out_len) {
    if (!atlas || !rgba_out) return;
    size_t n = (size_t)VX_FONT_ATLAS_W * (size_t)VX_FONT_ATLAS_H;
    if (out_len < n * 4) n = out_len / 4;
    for (size_t i = 0; i < n; i++) {
        rgba_out[i * 4 + 0] = 255;
        rgba_out[i * 4 + 1] = 255;
        rgba_out[i * 4 + 2] = 255;
        rgba_out[i * 4 + 3] = atlas->alpha[i];
    }
}

static inline float vx_font_sample_alpha(const vx_font_atlas* atlas, float u, float v) {
    if (!atlas || !atlas->ready) return 0.0f;
    float fx = u * (float)VX_FONT_ATLAS_W - 0.5f;
    float fy = v * (float)VX_FONT_ATLAS_H - 0.5f;
    int x0 = (int)fx;
    int y0 = (int)fy;
    float tx = fx - (float)x0;
    float ty = fy - (float)y0;
    if (tx < 0.0f) tx = 0.0f;
    if (ty < 0.0f) ty = 0.0f;
    int x1 = x0 + 1;
    int y1 = y0 + 1;

    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x1 >= VX_FONT_ATLAS_W) x1 = VX_FONT_ATLAS_W - 1;
    if (y1 >= VX_FONT_ATLAS_H) y1 = VX_FONT_ATLAS_H - 1;
    if (x0 >= VX_FONT_ATLAS_W) x0 = VX_FONT_ATLAS_W - 1;
    if (y0 >= VX_FONT_ATLAS_H) y0 = VX_FONT_ATLAS_H - 1;

    float a00 = (float)atlas->alpha[y0 * VX_FONT_ATLAS_W + x0] * (1.0f / 255.0f);
    float a10 = (float)atlas->alpha[y0 * VX_FONT_ATLAS_W + x1] * (1.0f / 255.0f);
    float a01 = (float)atlas->alpha[y1 * VX_FONT_ATLAS_W + x0] * (1.0f / 255.0f);
    float a11 = (float)atlas->alpha[y1 * VX_FONT_ATLAS_W + x1] * (1.0f / 255.0f);

    float top = a00 + (a10 - a00) * tx;
    float bot = a01 + (a11 - a01) * tx;
    return top + (bot - top) * ty;
}

#endif

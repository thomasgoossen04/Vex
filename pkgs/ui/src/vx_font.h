#ifndef VX_UI_FONT_H
#define VX_UI_FONT_H

#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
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

#define STB_TRUETYPE_IMPLEMENTATION
#define STBTT_STATIC
#include "stb_truetype.h"

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

// A glyph atlas filled on demand. Glyphs come from the primary font (Inter unless replaced); characters it
// lacks fall back to fonts installed on the system, which are read only when first needed.
#define VX_FONT_ATLAS_W 2048
#define VX_FONT_ATLAS_H 2048
#define VX_FONT_TIER_COUNT 4
#define VX_FONT_OVERSAMPLE 2
#define VX_FONT_SLOTS 8192  // hash slots, power of two
#define VX_FONT_MAX_FONTS 14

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

typedef struct vx_font_file {
    stbtt_fontinfo info;
    uint8_t* owned;  // bytes read from disk
    int state;       // 0 untried, 1 usable, -1 unavailable
} vx_font_file;

typedef struct vx_glyph_slot {
    uint64_t key;  // 0 = empty
    vx_glyph_info info;
} vx_glyph_slot;

typedef struct vx_font_atlas {
    float ascent;
    float descent;
    float line_gap;
    vx_font_file primary;
    vx_font_file fallback[VX_FONT_MAX_FONTS];
    vx_font_file mono[3];
    vx_glyph_slot slots[VX_FONT_SLOTS];
    int used_slots;
    int shelf_x, shelf_y, shelf_h;
    uint32_t revision;  // bumped whenever `alpha` changes
    uint32_t resets;    // bumped when the atlas overflowed and was emptied
    uint8_t alpha[VX_FONT_ATLAS_W * VX_FONT_ATLAS_H];
    int32_t ready;
} vx_font_atlas;

static const float VX_FONT_TIERS[VX_FONT_TIER_COUNT] = { 16.0f, 24.0f, 32.0f, 48.0f };

static const char* const VX_FONT_FALLBACKS[] = {
#if defined(_WIN32)
    "C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\seguisym.ttf", "C:\\Windows\\Fonts\\msyh.ttc",
    "C:\\Windows\\Fonts\\msgothic.ttc", "C:\\Windows\\Fonts\\malgun.ttf", "C:\\Windows\\Fonts\\arial.ttf",
#elif defined(__APPLE__)
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/System/Library/Fonts/Apple Symbols.ttf",
    "/System/Library/Fonts/PingFang.ttc", "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
#else
    "/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf", "/usr/share/fonts/noto/NotoSansHebrew-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansThai-Regular.ttf", "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf",
#endif
};

static const char* const VX_FONT_MONO[] = {
#if defined(_WIN32)
    "C:\\Windows\\Fonts\\consola.ttf", "C:\\Windows\\Fonts\\cour.ttf",
#elif defined(__APPLE__)
    "/System/Library/Fonts/Menlo.ttc", "/System/Library/Fonts/Monaco.ttf",
#else
    "/usr/share/fonts/noto/NotoSansMono-Regular.ttf", "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
#endif
};

static inline int vx_font_open_bytes(vx_font_file* f, const uint8_t* data) {
    int offset = stbtt_GetFontOffsetForIndex(data, 0);
    f->state = (offset >= 0 && stbtt_InitFont(&f->info, data, offset)) ? 1 : -1;
    return f->state == 1;
}

static inline int vx_font_open_path(vx_font_file* f, const char* path) {
    if (f->state != 0) return f->state == 1;
    f->state = -1;
#if !defined(__wasm__)
    FILE* fp = fopen(path, "rb");
    if (!fp) return 0;
    long size = 0;
    if (fseek(fp, 0, SEEK_END) == 0) size = ftell(fp);
    if (size > 0 && size < (64L << 20) && fseek(fp, 0, SEEK_SET) == 0) {
        uint8_t* data = (uint8_t*)malloc((size_t)size);
        if (data && fread(data, 1, (size_t)size, fp) == (size_t)size && vx_font_open_bytes(f, data)) {
            f->owned = data;
        } else {
            free(data);
            f->state = -1;
        }
    }
    fclose(fp);
#else
    (void)path;
#endif
    return f->state == 1;
}

static inline void vx_font_reset_cache(vx_font_atlas* a) {
    memset(a->slots, 0, sizeof(a->slots));
    memset(a->alpha, 0, sizeof(a->alpha));
    a->used_slots = 0;
    a->shelf_x = 1;
    a->shelf_y = 1;
    a->shelf_h = 0;
    a->revision++;
}

// Make a copy of `ttf_data` the primary font; on failure the previous one stays.
static inline int32_t vx_font_bake(const uint8_t* ttf_data, size_t len, vx_font_atlas* out) {
    if (!ttf_data || !out || len < 64) return 0;
    uint8_t* copy = (uint8_t*)malloc(len);
    if (!copy) return 0;
    memcpy(copy, ttf_data, len);
    vx_font_file f;
    memset(&f, 0, sizeof(f));
    if (!vx_font_open_bytes(&f, copy)) {
        free(copy);
        return 0;
    }
    f.owned = copy;
    free(out->primary.owned);
    out->primary = f;
    int ascent = 0, descent = 0, line_gap = 0;
    stbtt_GetFontVMetrics(&out->primary.info, &ascent, &descent, &line_gap);
    float unit_scale = stbtt_ScaleForPixelHeight(&out->primary.info, 1.0f);
    out->ascent = (float)ascent * unit_scale;
    out->descent = (float)descent * unit_scale;
    out->line_gap = (float)line_gap * unit_scale;
    vx_font_reset_cache(out);
    out->resets++;
    out->ready = 1;
    return 1;
}

static inline int32_t vx_font_pick_tier(float pixel_size) {
    if (pixel_size <= 19.0f) return 0;
    if (pixel_size <= 28.0f) return 1;
    if (pixel_size <= 40.0f) return 2;
    return 3;
}

static inline stbtt_fontinfo* vx_font_for(vx_font_atlas* a, uint32_t cp, int mono, int* glyph, int* font_id) {
    if (mono) {
        for (int i = 0; i < (int)(sizeof(VX_FONT_MONO) / sizeof(VX_FONT_MONO[0])) && i < 3; i++) {
            if (vx_font_open_path(&a->mono[i], VX_FONT_MONO[i])) {
                int g = stbtt_FindGlyphIndex(&a->mono[i].info, (int)cp);
                if (g) { *glyph = g; *font_id = 1 + i; return &a->mono[i].info; }
            }
        }
    }
    int g = stbtt_FindGlyphIndex(&a->primary.info, (int)cp);
    if (g) { *glyph = g; *font_id = 0; return &a->primary.info; }
    int count = (int)(sizeof(VX_FONT_FALLBACKS) / sizeof(VX_FONT_FALLBACKS[0]));
    for (int i = 0; i < count && i < VX_FONT_MAX_FONTS; i++) {
        if (!vx_font_open_path(&a->fallback[i], VX_FONT_FALLBACKS[i])) continue;
        g = stbtt_FindGlyphIndex(&a->fallback[i].info, (int)cp);
        if (g) { *glyph = g; *font_id = 4 + i; return &a->fallback[i].info; }
    }
    *glyph = 0;
    *font_id = 0;
    return &a->primary.info;
}

// The glyph of `cp` at `tier`, rasterizing it on first use. Offsets and sizes are per pixel of font size.
static inline vx_glyph_info vx_font_glyph(vx_font_atlas* a, uint32_t cp, int32_t tier, int32_t mono) {
    vx_glyph_info none;
    memset(&none, 0, sizeof(none));
    if (!a || !a->ready || tier < 0 || tier >= VX_FONT_TIER_COUNT) return none;
    // Joiners, variation selectors and other invisible format characters take no room.
    if (cp == 0x00AD || cp == 0x034F || cp == 0xFEFF || (cp >= 0x200B && cp <= 0x200F) ||
        (cp >= 0x2060 && cp <= 0x2064) || (cp >= 0xFE00 && cp <= 0xFE0F)) return none;
    if (cp < 32 || cp == 0x00A0 || cp == 0x2007 || cp == 0x202F) cp = 32;

    uint64_t key = ((uint64_t)cp << 8) | ((uint64_t)tier << 2) | ((uint64_t)(mono != 0) << 1) | 1u;
    uint32_t slot = (uint32_t)((key * 0x9E3779B97F4A7C15ull) >> 40) & (VX_FONT_SLOTS - 1);
    while (a->slots[slot].key != 0) {
        if (a->slots[slot].key == key) return a->slots[slot].info;
        slot = (slot + 1) & (VX_FONT_SLOTS - 1);
    }
    if (a->used_slots >= VX_FONT_SLOTS * 3 / 4) {
        vx_font_reset_cache(a);
        a->resets++;
        return vx_font_glyph(a, cp, tier, mono);
    }

    int glyph = 0, font_id = 0;
    stbtt_fontinfo* info = vx_font_for(a, cp, mono, &glyph, &font_id);
    float px = VX_FONT_TIERS[tier];
    float scale = stbtt_ScaleForPixelHeight(info, px);
    int advance = 0, lsb = 0;
    stbtt_GetGlyphHMetrics(info, glyph, &advance, &lsb);
    vx_glyph_info out = none;
    out.xadvance = (float)advance * scale / px;

    const int os = VX_FONT_OVERSAMPLE;
    int x0 = 0, y0 = 0, x1 = 0, y1 = 0;
    stbtt_GetGlyphBitmapBoxSubpixel(info, glyph, scale * (float)os, scale * (float)os, 0.0f, 0.0f, &x0, &y0, &x1, &y1);
    int w = x1 - x0, h = y1 - y0;
    if (w > 0 && h > 0 && cp != 32 && w < 512 && h < 512) {
        int bw = w + os - 1, bh = h + os - 1;
        if (a->shelf_x + bw + 2 > VX_FONT_ATLAS_W) {
            a->shelf_x = 1;
            a->shelf_y += a->shelf_h + 2;
            a->shelf_h = 0;
        }
        if (a->shelf_y + bh + 2 > VX_FONT_ATLAS_H) {
            vx_font_reset_cache(a);
            a->resets++;
            return vx_font_glyph(a, cp, tier, mono);
        }
        float sub_x = 0.0f, sub_y = 0.0f;
        uint8_t* dst = a->alpha + (size_t)a->shelf_y * VX_FONT_ATLAS_W + a->shelf_x;
        stbtt_MakeGlyphBitmapSubpixelPrefilter(info, dst, bw, bh, VX_FONT_ATLAS_W, scale * (float)os,
                                               scale * (float)os, 0.0f, 0.0f, os, os, &sub_x, &sub_y, glyph);
        out.u0 = (float)a->shelf_x / (float)VX_FONT_ATLAS_W;
        out.v0 = (float)a->shelf_y / (float)VX_FONT_ATLAS_H;
        out.u1 = (float)(a->shelf_x + bw) / (float)VX_FONT_ATLAS_W;
        out.v1 = (float)(a->shelf_y + bh) / (float)VX_FONT_ATLAS_H;
        out.xoff = ((float)x0 / (float)os + sub_x) / px;
        out.yoff = ((float)y0 / (float)os + sub_y) / px;
        out.w = (float)bw / (float)os / px;
        out.h = (float)bh / (float)os / px;
        a->shelf_x += bw + 2;
        if (bh > a->shelf_h) a->shelf_h = bh;
        a->revision++;
    }

    a->slots[slot].key = key;
    a->slots[slot].info = out;
    a->used_slots++;
    return out;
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

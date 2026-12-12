// C interface between `uic.html_engine` and the litehtml engine (`native/vx_html.cpp`, built with the `html`
// feature). A document is laid out once into a list of boxes, text runs and images that Vex turns into `ui`
// elements.
#ifndef VX_HTML_H
#define VX_HTML_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define VX_HTML_RECT 0
#define VX_HTML_TEXT 1
#define VX_HTML_IMAGE 2

typedef struct vx_html_item {
    int32_t kind;
    float x, y, w, h;
    float clip_x, clip_y, clip_w, clip_h;  // clip_w < 0: not clipped
    uint32_t color;                        // 0xRRGGBBAA
    uint32_t border_color;
    float border_width;
    float radius;
    float size;    // text: font size
    int32_t face;  // text: `ui.font` face flags
    int32_t image; // image: index for vx_html_image
    int32_t text_offset;
    int32_t text_len;
} vx_html_item;

typedef struct vx_html_link {
    float x, y, w, h;
    int32_t link;  // index for vx_html_url
} vx_html_link;

typedef struct vx_html_image_info {
    uint64_t key;
    uint32_t width, height;
    const uint8_t* rgba;
} vx_html_image_info;

typedef float (*vx_html_measure_fn)(uint8_t* text, size_t len, float size, int32_t face);

typedef struct vx_html_doc vx_html_doc;

// Lay out `html` at `width` logical pixels, or return the cached result. NULL if the document is refused
// (too large or deeply nested) or the engine fails.
vx_html_doc* vx_html_layout(uint8_t* html, size_t len, float width, float text_size, int32_t remote_images,
                            float ascent_ratio, vx_html_measure_fn measure);
float vx_html_width(vx_html_doc* doc);
float vx_html_height(vx_html_doc* doc);
size_t vx_html_item_count(vx_html_doc* doc);
vx_html_item vx_html_item_at(vx_html_doc* doc, size_t i);
uint8_t* vx_html_text(vx_html_doc* doc);
size_t vx_html_link_count(vx_html_doc* doc);
vx_html_link vx_html_link_at(vx_html_doc* doc, size_t i);
size_t vx_html_url_count(vx_html_doc* doc);
// The URL of link `index`; the result is `*len` bytes.
uint8_t* vx_html_url(vx_html_doc* doc, size_t index, size_t* len);
// The URLs of the laid-out document with this source, if it is still cached.
vx_html_doc* vx_html_find(uint8_t* html, size_t len);
vx_html_image_info vx_html_image(vx_html_doc* doc, int32_t index);

// Remote images. `vx_html_wanted` copies the next URL nobody is fetching yet into `out` and returns its
// length (0: none). Hand the bytes (or `len` 0 on failure) to `vx_html_provide`; both are thread-safe.
size_t vx_html_wanted(vx_html_doc* doc, uint8_t* out, size_t cap);
void vx_html_provide(uint8_t* url, size_t url_len, uint8_t* data, size_t len);
// Images being fetched.
int32_t vx_html_pending(void);

#ifdef __cplusplus
}
#endif

#endif

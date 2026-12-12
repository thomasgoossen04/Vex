// litehtml container that records a display list instead of drawing. See `src/vx_html.h`.
#include <litehtml.h>
#include <litehtml/render_item.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <list>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <vector>

#include "vx_html.h"

#define STB_IMAGE_IMPLEMENTATION
#define STBI_NO_STDIO
#define STBI_ONLY_PNG
#define STBI_ONLY_JPEG
#define STBI_ONLY_GIF
#define STBI_ONLY_BMP
#define STBI_MAX_DIMENSIONS 4096
#include "stb_image.h"

namespace {

// Limits on untrusted input.
constexpr size_t kMaxSource = 3u << 20;          // bytes of markup, inline images included
constexpr int kMaxDepth = 200;                   // open elements (litehtml recurses)
constexpr size_t kMaxItems = 20000;
constexpr size_t kMaxImageBytes = 96u << 20;     // decoded pixels kept
constexpr size_t kMaxRemoteImages = 60;
constexpr size_t kCachedDocs = 4;

// --- Images, shared by all documents ---

struct Image {
    uint64_t key = 0;
    uint32_t width = 0, height = 0;
    std::vector<uint8_t> rgba;  // empty: failed or not an image
};

std::mutex g_images_lock;
std::map<std::string, std::shared_ptr<Image>> g_images;
std::set<std::string> g_fetching;
size_t g_image_bytes = 0;
uint64_t g_next_key = 1;
uint64_t g_image_generation = 1;  // bumped when a fetched image arrives, so documents are laid out again

std::shared_ptr<Image> decode(const uint8_t* data, size_t len) {
    auto image = std::make_shared<Image>();
    int w = 0, h = 0, n = 0;
    if (data && len > 0 && len < (16u << 20) && stbi_info_from_memory(data, (int)len, &w, &h, &n) && w > 0 &&
        h > 0 && (size_t)w * (size_t)h <= (16u << 20)) {
        if (stbi_uc* pixels = stbi_load_from_memory(data, (int)len, &w, &h, &n, 4)) {
            image->width = (uint32_t)w;
            image->height = (uint32_t)h;
            image->rgba.assign(pixels, pixels + (size_t)w * (size_t)h * 4);
            stbi_image_free(pixels);
        }
    }
    return image;
}

// Call with `g_images_lock` held. Documents keep their own references, so evicting is safe.
void store_image(const std::string& src, std::shared_ptr<Image> image) {
    if (g_image_bytes + image->rgba.size() > kMaxImageBytes || g_images.size() > 400) {
        g_images.clear();
        g_image_bytes = 0;
    }
    image->key = g_next_key++;
    g_image_bytes += image->rgba.size();
    g_images[src] = std::move(image);
}

bool base64_decode(const char* in, size_t len, std::vector<uint8_t>& out) {
    uint32_t acc = 0;
    int bits = 0;
    out.reserve(len / 4 * 3);
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)in[i];
        int v;
        if (c >= 'A' && c <= 'Z') v = c - 'A';
        else if (c >= 'a' && c <= 'z') v = c - 'a' + 26;
        else if (c >= '0' && c <= '9') v = c - '0' + 52;
        else if (c == '+') v = 62;
        else if (c == '/') v = 63;
        else if (c == '=') break;
        else if (c <= ' ') continue;
        else return false;
        acc = (acc << 6) | (uint32_t)v;
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out.push_back((uint8_t)(acc >> bits));
        }
    }
    return true;
}

bool starts_with(const std::string& s, const char* prefix) { return s.compare(0, strlen(prefix), prefix) == 0; }

bool is_remote(const std::string& url) { return starts_with(url, "https://") || starts_with(url, "http://"); }

uint32_t rgba_of(const litehtml::web_color& c, float opacity) {
    float a = (float)c.alpha * opacity;
    return ((uint32_t)c.red << 24) | ((uint32_t)c.green << 16) | ((uint32_t)c.blue << 8) |
           (uint32_t)std::max(0.0f, std::min(255.0f, a));
}

float px(litehtml::pixel_t v) { return (float)v.value(); }

struct Font {
    float size = 14;
    int face = 0;
    int decoration = 0;
};

struct Clip {
    float x, y, w, h;
};

}  // namespace

struct vx_html_doc : public litehtml::document_container {
    // Cache key.
    std::string source;
    float width = 0, text_size = 0;
    int remote = 0;
    uint64_t generation = 0;

    // Result.
    float doc_width = 0, doc_height = 0;
    std::vector<vx_html_item> items;
    std::vector<vx_html_link> links;
    std::vector<std::string> urls;
    std::string text;
    std::vector<std::shared_ptr<Image>> images;
    std::vector<std::string> wanted;

    // Layout state.
    vx_html_measure_fn measure = nullptr;
    float ascent_ratio = 0.95f;
    std::vector<std::unique_ptr<Font>> fonts;
    std::vector<Clip> clips;
    std::vector<float> opacity{1.0f};

    float measure_text(const char* s, size_t len, const Font& f) {
        return len ? measure((uint8_t*)s, len, f.size, f.face) : 0.0f;
    }

    void push_item(vx_html_item item) {
        if (items.size() >= kMaxItems) return;
        item.clip_w = -1;
        if (!clips.empty()) {
            const Clip& c = clips.back();
            if (item.x >= c.x + c.w || item.y >= c.y + c.h || item.x + item.w <= c.x || item.y + item.h <= c.y) return;
            item.clip_x = c.x;
            item.clip_y = c.y;
            item.clip_w = c.w;
            item.clip_h = c.h;
        }
        items.push_back(item);
    }

    void rect(float x, float y, float w, float h, uint32_t color, float radius = 0, uint32_t border = 0,
              float border_width = 0) {
        if (w <= 0 || h <= 0 || ((color & 0xFF) == 0 && (border & 0xFF) == 0)) return;
        vx_html_item it{};
        it.kind = VX_HTML_RECT;
        it.x = x;
        it.y = y;
        it.w = w;
        it.h = h;
        it.color = color;
        it.radius = radius;
        it.border_color = border;
        it.border_width = border_width;
        push_item(it);
    }

    // --- Fonts and text ---

    litehtml::uint_ptr create_font(const litehtml::font_description& d, const litehtml::document*,
                                   litehtml::font_metrics* fm) override {
        auto f = std::make_unique<Font>();
        f->size = std::max(1.0f, std::min(200.0f, px(d.size)));
        if (d.weight >= 600) f->face |= 1;
        if (d.style == litehtml::font_style_italic) f->face |= 2;
        std::string family = d.family;
        std::transform(family.begin(), family.end(), family.begin(), [](unsigned char c) { return std::tolower(c); });
        if (family.find("mono") != std::string::npos || family.find("courier") != std::string::npos ||
            family.find("consolas") != std::string::npos) {
            f->face |= 4;
        }
        f->decoration = d.decoration_line;
        if (fm) {
            float height = std::round(f->size * 1.3f);
            float ascent = std::round((height - f->size) * 0.5f + f->size * ascent_ratio);
            fm->font_size = d.size;
            fm->height = height;
            fm->ascent = ascent;
            fm->descent = height - ascent;
            fm->line_height = height;
            fm->x_height = f->size * 0.53f;
            fm->ch_width = measure_text("0", 1, *f);
            fm->draw_spaces = true;
            fm->sub_shift = f->size * 0.2f;
            fm->super_shift = f->size * 0.35f;
        }
        fonts.push_back(std::move(f));
        return (litehtml::uint_ptr)fonts.size();
    }
    void delete_font(litehtml::uint_ptr) override {}

    const Font& font_of(litehtml::uint_ptr h) {
        static const Font fallback;
        return (h >= 1 && h <= fonts.size()) ? *fonts[h - 1] : fallback;
    }

    litehtml::pixel_t text_width(const char* s, litehtml::uint_ptr h) override {
        return measure_text(s, strlen(s), font_of(h));
    }

    void draw_text(litehtml::uint_ptr, const char* s, litehtml::uint_ptr h, litehtml::web_color color,
                   const litehtml::position& pos, const litehtml::clipping*) override {
        const Font& f = font_of(h);
        size_t len = strlen(s);
        float x = px(pos.x), y = px(pos.y), w = px(pos.width), height = px(pos.height);
        uint32_t c = rgba_of(color, opacity.back());
        float line = std::max(1.0f, f.size / 14.0f);
        if (f.decoration & litehtml::text_decoration_line_underline) {
            rect(x, y + std::round((height - f.size) * 0.5f + f.size * ascent_ratio) + line, w, line, c);
        }
        if (f.decoration & litehtml::text_decoration_line_line_through) {
            rect(x, y + height * 0.5f, w, line, c);
        }
        if (!len) return;
        // Where a `ui` label must start so that its baseline is where litehtml expects it.
        float baseline = std::round((height - f.size) * 0.5f + f.size * ascent_ratio);
        float top = y + baseline - (f.size * 0.175f + f.size * ascent_ratio);

        // Join runs on the same line in the same style, so a sentence is one selectable label.
        if (!items.empty()) {
            vx_html_item& prev = items.back();
            bool same_clip = clips.empty() ? prev.clip_w < 0
                                           : (prev.clip_w == clips.back().w && prev.clip_x == clips.back().x &&
                                              prev.clip_y == clips.back().y && prev.clip_h == clips.back().h);
            if (prev.kind == VX_HTML_TEXT && prev.size == f.size && prev.face == f.face && prev.color == c &&
                std::fabs(prev.y - top) < 0.5f && std::fabs(prev.x + prev.w - x) < 1.0f && same_clip &&
                (size_t)(prev.text_offset + prev.text_len) == text.size()) {
                text.append(s, len);
                prev.text_len += (int32_t)len;
                prev.w = x + w - prev.x;
                return;
            }
        }
        vx_html_item it{};
        it.kind = VX_HTML_TEXT;
        it.x = x;
        it.y = top;
        it.w = w;
        it.h = f.size * 1.35f;
        it.color = c;
        it.size = f.size;
        it.face = f.face;
        it.text_offset = (int32_t)text.size();
        it.text_len = (int32_t)len;
        text.append(s, len);
        push_item(it);
    }

    litehtml::pixel_t pt_to_px(float pt) const override { return pt * 96.0f / 72.0f; }
    litehtml::pixel_t get_default_font_size() const override { return text_size; }
    const char* get_default_font_name() const override { return "sans-serif"; }

    void draw_list_marker(litehtml::uint_ptr, const litehtml::list_marker& m, const litehtml::clipping*) override {
        float x = px(m.pos.x), y = px(m.pos.y), w = px(m.pos.width), h = px(m.pos.height);
        uint32_t c = rgba_of(m.color, opacity.back());
        if (m.marker_type == litehtml::list_style_type_circle) {
            rect(x, y, w, h, 0, w * 0.5f, c, 1);
        } else if (m.marker_type == litehtml::list_style_type_square) {
            rect(x, y, w, h, c);
        } else if (m.marker_type == litehtml::list_style_type_disc) {
            rect(x, y, w, h, c, w * 0.5f);
        }
    }

    // --- Images ---

    // Index into `images`, plus one; 0 while there is nothing to draw.
    litehtml::uint_ptr load_image(const std::string& src, const std::string&, bool) override {
        std::lock_guard<std::mutex> guard(g_images_lock);
        auto found = g_images.find(src);
        if (found == g_images.end()) {
            if (starts_with(src, "data:image/")) {
                size_t comma = src.find(',');
                if (comma == std::string::npos || src.substr(0, comma).find(";base64") == std::string::npos) return 0;
                std::vector<uint8_t> bytes;
                if (!base64_decode(src.data() + comma + 1, src.size() - comma - 1, bytes)) return 0;
                store_image(src, decode(bytes.data(), bytes.size()));
                found = g_images.find(src);
            } else {
                if (remote && is_remote(src) && src.size() < 4000 && wanted.size() < kMaxRemoteImages &&
                    !g_fetching.count(src)) {
                    wanted.push_back(src);
                }
                return 0;
            }
        }
        if (found->second->rgba.empty() || (!remote && is_remote(src))) return 0;
        for (size_t i = 0; i < images.size(); i++) {
            if (images[i] == found->second) return i + 1;
        }
        images.push_back(found->second);
        return images.size();
    }

    void get_image_size(litehtml::uint_ptr id, litehtml::size& sz) override {
        if (id >= 1 && id <= images.size()) {
            sz.width = (float)images[id - 1]->width;
            sz.height = (float)images[id - 1]->height;
        }
    }

    void draw_image(litehtml::uint_ptr, const litehtml::background_layer& layer, litehtml::uint_ptr id,
                    const litehtml::clipping*) override {
        if (id < 1 || id > images.size()) return;
        vx_html_item it{};
        it.kind = VX_HTML_IMAGE;
        it.x = px(layer.origin_box.x);
        it.y = px(layer.origin_box.y);
        it.w = px(layer.origin_box.width);
        it.h = px(layer.origin_box.height);
        it.image = (int32_t)id - 1;
        it.color = (uint32_t)(255.0f * opacity.back());
        if (it.w > 0 && it.h > 0) push_item(it);
    }

    // --- Boxes ---

    void fill(const litehtml::background_layer& layer, const litehtml::web_color& color) {
        const litehtml::position& b = layer.border_box;
        // The page background is the white sheet the caller draws.
        rect(px(b.x), px(b.y), px(b.width), px(b.height), rgba_of(color, opacity.back()),
             px(layer.border_radius.top_left_x));
    }
    void draw_solid_fill(litehtml::uint_ptr, const litehtml::background_layer& layer, const litehtml::web_color& color,
                         const litehtml::clipping*) override {
        fill(layer, color);
    }
    // Gradients are flattened to their first color.
    void draw_linear_gradient(litehtml::uint_ptr, const litehtml::background_layer& layer,
                              const litehtml::background_layer::linear_gradient& g, const litehtml::clipping*) override {
        if (!g.color_points.empty()) fill(layer, g.color_points.front().color);
    }
    void draw_radial_gradient(litehtml::uint_ptr, const litehtml::background_layer& layer,
                              const litehtml::background_layer::radial_gradient& g, const litehtml::clipping*) override {
        if (!g.color_points.empty()) fill(layer, g.color_points.front().color);
    }
    void draw_conic_gradient(litehtml::uint_ptr, const litehtml::background_layer& layer,
                             const litehtml::background_layer::conic_gradient& g, const litehtml::clipping*) override {
        if (!g.color_points.empty()) fill(layer, g.color_points.front().color);
    }

    void draw_borders(litehtml::uint_ptr, const litehtml::borders& b, const litehtml::position& pos, bool,
                      const litehtml::clipping*) override {
        auto visible = [](const litehtml::border& s) {
            return px(s.width) > 0 && s.style != litehtml::border_style_none && s.style != litehtml::border_style_hidden;
        };
        float x = px(pos.x), y = px(pos.y), w = px(pos.width), h = px(pos.height);
        float o = opacity.back();
        float radius = px(b.radius.top_left_x);
        bool uniform = visible(b.top) && visible(b.left) && visible(b.right) && visible(b.bottom) &&
                       px(b.top.width) == px(b.left.width) && px(b.top.width) == px(b.right.width) &&
                       px(b.top.width) == px(b.bottom.width) && rgba_of(b.top.color, o) == rgba_of(b.left.color, o) &&
                       rgba_of(b.top.color, o) == rgba_of(b.bottom.color, o);
        if (uniform) {
            rect(x, y, w, h, 0, radius, rgba_of(b.top.color, o), px(b.top.width));
            return;
        }
        if (visible(b.top)) rect(x, y, w, px(b.top.width), rgba_of(b.top.color, o));
        if (visible(b.bottom)) rect(x, y + h - px(b.bottom.width), w, px(b.bottom.width), rgba_of(b.bottom.color, o));
        if (visible(b.left)) rect(x, y, px(b.left.width), h, rgba_of(b.left.color, o));
        if (visible(b.right)) rect(x + w - px(b.right.width), y, px(b.right.width), h, rgba_of(b.right.color, o));
    }

    void set_clip(const litehtml::position& pos) {
        Clip c{px(pos.x), px(pos.y), px(pos.width), px(pos.height)};
        clips.push_back(c);
    }
    void push_opacity(litehtml::uint_ptr, float o) override { opacity.push_back(opacity.back() * o); }
    void pop_opacity(litehtml::uint_ptr) override {
        if (opacity.size() > 1) opacity.pop_back();
    }

    void draw_combobox_marker(litehtml::uint_ptr, const litehtml::position&, const litehtml::web_color&,
                              const litehtml::clipping*) override {}
    void draw_checkbox_marker(litehtml::uint_ptr, const litehtml::position&, const litehtml::web_color&,
                              const litehtml::clipping*) override {}

    // --- Document ---

    void set_caption(const char*) override {}
    void set_base_url(const char*) override {}
    void link(const std::shared_ptr<litehtml::document>&, const litehtml::element::ptr&) override {}
    void on_anchor_click(const char*, const litehtml::element::ptr&) override {}
    void on_mouse_event(const litehtml::element::ptr&, litehtml::mouse_event) override {}
    void set_cursor(const char*) override {}
    void transform_text(std::string& s, litehtml::text_transform tt) override {
        bool start = true;
        for (char& c : s) {
            unsigned char u = (unsigned char)c;
            if (tt == litehtml::text_transform_uppercase) c = (char)std::toupper(u);
            else if (tt == litehtml::text_transform_lowercase) c = (char)std::tolower(u);
            else if (tt == litehtml::text_transform_capitalize && start) c = (char)std::toupper(u);
            start = std::isspace(u);
        }
    }
    // External stylesheets are never loaded.
    void import_css(std::string& css, const std::string&, std::string&) override { css.clear(); }
    void get_viewport(litehtml::position& v) const override {
        v.x = 0;
        v.y = 0;
        v.width = width;
        v.height = 2000;
    }
    litehtml::element::ptr create_element(const char*, const litehtml::string_map&,
                                          const std::shared_ptr<litehtml::document>&) override {
        return nullptr;
    }
    void get_media_features(litehtml::media_features& m) const override {
        m.type = litehtml::media_type_screen;
        m.width = width;
        m.height = 2000;
        m.device_width = width;
        m.device_height = 2000;
        m.color = 8;
        m.resolution = 96;
    }
    void get_language(std::string& language, std::string& culture) const override {
        language = "en";
        culture = "";
    }
};

namespace {

std::list<std::unique_ptr<vx_html_doc>> g_docs;  // most recently used first

// A cheap upper bound on element nesting: litehtml recurses over the tree.
bool too_deep(const std::string& s) {
    static const char* const voids[] = {"br", "img", "hr", "meta", "input", "link", "area", "base",
                                        "col", "embed", "source", "wbr", "p", "li", "td", "th", "tr"};
    int depth = 0;
    for (size_t i = 0; i + 1 < s.size(); i++) {
        if (s[i] != '<') continue;
        bool closing = s[i + 1] == '/';
        size_t j = i + 1 + (closing ? 1 : 0);
        std::string name;
        while (j < s.size() && std::isalnum((unsigned char)s[j]) && name.size() < 16) {
            name += (char)std::tolower((unsigned char)s[j++]);
        }
        if (name.empty()) continue;
        bool is_void = false;
        for (const char* v : voids) is_void = is_void || name == v;
        if (is_void) continue;
        size_t end = s.find('>', j);
        if (end != std::string::npos && s[end - 1] == '/') continue;
        depth += closing ? -1 : 1;
        if (depth < 0) depth = 0;
        if (depth > kMaxDepth) return true;
    }
    return false;
}

void collect_links(vx_html_doc& d, const litehtml::document::ptr& doc) {
    for (const auto& el : doc->root()->select_all("a[href]")) {
        const char* href = el->get_attr("href");
        if (!href) continue;
        std::string url = href;
        url.erase(0, url.find_first_not_of(" \t\r\n"));
        url.erase(url.find_last_not_of(" \t\r\n") + 1);
        bool control = std::any_of(url.begin(), url.end(), [](unsigned char c) { return c < 32 || c == 127; });
        std::string scheme = url.substr(0, url.find(':'));
        std::transform(scheme.begin(), scheme.end(), scheme.begin(), [](unsigned char c) { return std::tolower(c); });
        if (control || (scheme != "http" && scheme != "https" && scheme != "mailto")) continue;
        url.replace(0, scheme.size(), scheme);
        int32_t index = (int32_t)d.urls.size();
        bool boxed = false;
        el->run_on_renderers([&](const std::shared_ptr<litehtml::render_item>& item) {
            item->get_rendering_boxes(
                [&](const litehtml::position& p) {
                    if (px(p.width) > 0 && px(p.height) > 0 && d.links.size() < 2000) {
                        d.links.push_back({px(p.x), px(p.y), px(p.width), px(p.height), index});
                        boxed = true;
                    }
                },
                false);
            return true;
        });
        if (boxed) d.urls.push_back(url);
    }
}

bool layout(vx_html_doc& d) {
    // Defaults browsers have and litehtml's sheet lacks; the document's own styles still win.
    std::string master = std::string(litehtml::master_css) + "\ntable{text-align:left}\nth{text-align:inherit}\n";
    auto doc = litehtml::document::createFromString(d.source, &d, master);
    if (!doc) return false;
    doc->render(d.width);
    float wanted = px(doc->width());
    // Fixed-width mail wider than the view is laid out at its own width and scaled down by the caller.
    if (wanted > d.width + 1 && wanted < 2000) {
        d.width = wanted;
        doc->render(d.width);
    }
    d.doc_width = d.width;
    d.doc_height = px(doc->height());
    litehtml::position all(0, 0, d.width, std::max(d.doc_height, 1.0f));
    doc->draw(0, 0, 0, &all);
    collect_links(d, doc);
    return true;
}

vx_html_doc* find_doc(const uint8_t* html, size_t len) {
    for (auto& d : g_docs) {
        if (d->source.size() == len && memcmp(d->source.data(), html, len) == 0) return d.get();
    }
    return nullptr;
}

}  // namespace

extern "C" {

vx_html_doc* vx_html_layout(uint8_t* html, size_t len, float width, float text_size, int32_t remote,
                            float ascent_ratio, vx_html_measure_fn measure) {
    if (!html || len == 0 || len > kMaxSource || !measure || !(width >= 40)) return nullptr;
    uint64_t generation;
    {
        std::lock_guard<std::mutex> guard(g_images_lock);
        generation = g_image_generation;
    }
    for (auto it = g_docs.begin(); it != g_docs.end(); ++it) {
        vx_html_doc& d = **it;
        // `doc_width` exceeds the requested width when the mail is wider than the view.
        if (d.source.size() == len && d.remote == remote && d.text_size == text_size && d.generation == generation &&
            std::fabs(d.doc_width - std::max(width, d.doc_width)) < 1 && d.width >= width - 1 &&
            memcmp(d.source.data(), html, len) == 0) {
            if (it != g_docs.begin()) g_docs.splice(g_docs.begin(), g_docs, it);
            return g_docs.front().get();
        }
    }
    try {
        std::string source((const char*)html, len);
        if (too_deep(source)) return nullptr;
        for (auto it = g_docs.begin(); it != g_docs.end();) {
            it = (*it)->source == source ? g_docs.erase(it) : std::next(it);
        }
        auto d = std::make_unique<vx_html_doc>();
        d->source = std::move(source);
        d->width = std::floor(width);
        d->text_size = text_size;
        d->remote = remote;
        d->generation = generation;
        d->ascent_ratio = ascent_ratio;
        d->measure = measure;
        if (!layout(*d)) return nullptr;
        g_docs.push_front(std::move(d));
        while (g_docs.size() > kCachedDocs) g_docs.pop_back();
        return g_docs.front().get();
    } catch (...) {
        return nullptr;
    }
}

vx_html_doc* vx_html_find(uint8_t* html, size_t len) { return html ? find_doc(html, len) : nullptr; }
float vx_html_width(vx_html_doc* d) { return d->doc_width; }
float vx_html_height(vx_html_doc* d) { return d->doc_height; }
size_t vx_html_item_count(vx_html_doc* d) { return d->items.size(); }
vx_html_item vx_html_item_at(vx_html_doc* d, size_t i) { return d->items[i]; }
uint8_t* vx_html_text(vx_html_doc* d) { return (uint8_t*)d->text.data(); }
size_t vx_html_link_count(vx_html_doc* d) { return d->links.size(); }
vx_html_link vx_html_link_at(vx_html_doc* d, size_t i) { return d->links[i]; }
size_t vx_html_url_count(vx_html_doc* d) { return d->urls.size(); }
uint8_t* vx_html_url(vx_html_doc* d, size_t i, size_t* len) {
    *len = d->urls[i].size();
    return (uint8_t*)d->urls[i].data();
}

vx_html_image_info vx_html_image(vx_html_doc* d, int32_t index) {
    vx_html_image_info info{0, 0, 0, nullptr};
    if (index >= 0 && (size_t)index < d->images.size()) {
        const Image& image = *d->images[index];
        info = {image.key, image.width, image.height, image.rgba.data()};
    }
    return info;
}

size_t vx_html_wanted(vx_html_doc* d, uint8_t* out, size_t cap) {
    std::lock_guard<std::mutex> guard(g_images_lock);
    while (!d->wanted.empty()) {
        std::string url = std::move(d->wanted.back());
        d->wanted.pop_back();
        if (url.size() > cap || g_fetching.count(url) || g_images.count(url)) continue;
        g_fetching.insert(url);
        memcpy(out, url.data(), url.size());
        return url.size();
    }
    return 0;
}

void vx_html_provide(uint8_t* url, size_t url_len, uint8_t* data, size_t len) {
    std::string src((const char*)url, url_len);
    std::shared_ptr<Image> image = decode(data, len);
    std::lock_guard<std::mutex> guard(g_images_lock);
    g_fetching.erase(src);
    store_image(src, std::move(image));
    g_image_generation++;
}

int32_t vx_html_pending(void) {
    std::lock_guard<std::mutex> guard(g_images_lock);
    return (int32_t)g_fetching.size();
}

}  // extern "C"

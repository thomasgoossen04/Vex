#ifndef VX_UI_CLIPBOARD_H
#define VX_UI_CLIPBOARD_H

#if !defined(_WIN32)
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#else
#include <stdio.h>
#endif

/* Process-local fallback clipboard (always populated; used directly in headless/CI tests). */
static char* g_vx_clip_buf = NULL;
static size_t g_vx_clip_len = 0;

static inline void vx_clip_store_local(const uint8_t* data, size_t len) {
    char* nb = (char*)realloc(g_vx_clip_buf, len + 1);
    if (!nb) return;
    if (len > 0 && data) memcpy(nb, data, len);
    nb[len] = '\0';
    g_vx_clip_buf = nb;
    g_vx_clip_len = len;
}

static inline void vx_clipboard_set(const uint8_t* data, size_t len, int32_t use_os) {
    vx_clip_store_local(data, len);
    if (!use_os) return;
#if defined(_WIN32)
    if (OpenClipboard(NULL)) {
        EmptyClipboard();
        HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE, len + 1);
        if (h) {
            char* dst = (char*)GlobalLock(h);
            if (dst) {
                if (len > 0 && data) memcpy(dst, data, len);
                dst[len] = '\0';
                GlobalUnlock(h);
                SetClipboardData(CF_TEXT, h);
            } else {
                GlobalFree(h);
            }
        }
        CloseClipboard();
    }
#elif defined(__APPLE__)
    FILE* f = popen("pbcopy", "w");
    if (f) {
        if (len > 0 && data) fwrite(data, 1, len, f);
        pclose(f);
    }
#elif defined(__wasm__)
    /* Local process buffer only in WebAssembly. */
#else
    const char* cmd = getenv("WAYLAND_DISPLAY")
        ? "wl-copy 2>/dev/null"
        : "xclip -selection clipboard 2>/dev/null || xsel --clipboard --input 2>/dev/null";
    FILE* f = popen(cmd, "w");
    if (f) {
        if (len > 0 && data) fwrite(data, 1, len, f);
        pclose(f);
    }
#endif
}

static inline size_t vx_clipboard_get(uint8_t* out, size_t cap, int32_t use_os) {
    if (!out || cap == 0) return 0;
    if (use_os) {
#if defined(_WIN32)
        if (OpenClipboard(NULL)) {
            HANDLE h = GetClipboardData(CF_TEXT);
            if (h) {
                const char* src = (const char*)GlobalLock(h);
                if (src) {
                    size_t n = strlen(src);
                    if (n > cap) n = cap;
                    memcpy(out, src, n);
                    GlobalUnlock(h);
                    CloseClipboard();
                    return n;
                }
            }
            CloseClipboard();
        }
#elif defined(__APPLE__)
        FILE* f = popen("pbpaste", "r");
        if (f) {
            size_t n = fread(out, 1, cap, f);
            pclose(f);
            if (n > 0) return n;
        }
#elif defined(__wasm__)
        /* Local process buffer only in WebAssembly. */
#else
        const char* cmd = getenv("WAYLAND_DISPLAY")
            ? "wl-paste --no-newline 2>/dev/null"
            : "xclip -o -selection clipboard 2>/dev/null || xsel --clipboard --output 2>/dev/null";
        FILE* f = popen(cmd, "r");
        if (f) {
            size_t n = fread(out, 1, cap, f);
            pclose(f);
            if (n > 0) return n;
        }
#endif
    }
    if (!g_vx_clip_buf || g_vx_clip_len == 0) return 0;
    size_t n = g_vx_clip_len < cap ? g_vx_clip_len : cap;
    memcpy(out, g_vx_clip_buf, n);
    return n;
}

#endif

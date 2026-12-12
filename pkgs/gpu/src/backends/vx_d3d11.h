/* vx_d3d11.h: zero-dependency DirectX 11 backend shim for `gpu.backends.d3d11`.
 *
 * Dynamically loads d3d11.dll, dxgi.dll, and d3dcompiler_47.dll at runtime on Windows
 * (no import libraries or Windows SDK required at compile time). Compiles cleanly as a
 * no-op stub on non-Windows targets.
 */
#ifndef VX_D3D11_H
#define VX_D3D11_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../vx_gpu_registry.h"

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef COBJMACROS
#define COBJMACROS
#endif
#ifndef WIDL_C_INLINE_WRAPPERS
#define WIDL_C_INLINE_WRAPPERS
#endif
#include <windows.h>
#include <dxgi1_2.h>
#include <d3d11_1.h>
#include <d3dcompiler.h>
#endif

#include "vx_d3d_common.h"

#if defined(_WIN32)

static const GUID VX_D3D11_IID_IDXGIFactory1   = { 0x770aae78, 0xf26f, 0x4dba, { 0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87 } };
static const GUID VX_D3D11_IID_ID3DUserDefinedAnnotation = { 0xb2daad8b, 0x03d4, 0x4dbf, { 0x95, 0xeb, 0x32, 0xab, 0x4b, 0x63, 0xd0, 0xab } };
static const GUID VX_D3D11_IID_ID3D11Texture2D = { 0x6f15aaf2, 0xd208, 0x4e89, { 0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c } };

#define VX_D3D11_MAX_RES       512u
#define VX_D3D11_SWAPCHAIN_TEX 0x7F000001u

typedef HRESULT (WINAPI *vx_pfn_D3D11CreateDevice)(
    IDXGIAdapter*, D3D_DRIVER_TYPE, HMODULE, UINT,
    const D3D_FEATURE_LEVEL*, UINT, UINT,
    ID3D11Device**, D3D_FEATURE_LEVEL*, ID3D11DeviceContext**
);
typedef HRESULT (WINAPI *vx_pfn_CreateDXGIFactory1)(REFIID, void**);
typedef HRESULT (WINAPI *vx_pfn_D3DCompile)(
    LPCVOID, SIZE_T, LPCSTR, const D3D_SHADER_MACRO*, ID3DInclude*,
    LPCSTR, LPCSTR, UINT, UINT, ID3DBlob**, ID3DBlob**
);

typedef struct vx_d3d11_buf_slot {
    bool alive;
    ID3D11Buffer* buf;
    ID3D11ShaderResourceView* srv;
    ID3D11UnorderedAccessView* uav;
    size_t size;
    size_t alloc_size;
} vx_d3d11_buf_slot;

typedef struct vx_d3d11_tex_slot {
    bool alive;
    ID3D11Resource* res;           /* ID3D11Texture3D when dim == 1, else ID3D11Texture2D */
    ID3D11ShaderResourceView* srv; /* 2D single-sample textures only: what shaders sample */
    ID3D11RenderTargetView* rtv;   /* mip 0, layer 0 */
    ID3D11DepthStencilView* dsv;   /* mip 0, layer 0 */
    vx_d3d_format fmt;
    uint32_t fmt_code;
    uint32_t width;
    uint32_t height;
    uint32_t depth;
    uint32_t layers;
    uint32_t mips;
    uint32_t samples;
    uint32_t dim; /* 0 = 2D, 1 = 3D, 2 = cube, 3 = 2D array */
} vx_d3d11_tex_slot;

typedef struct vx_d3d11_smp_slot {
    bool alive;
    ID3D11SamplerState* smp;
} vx_d3d11_smp_slot;

typedef struct vx_d3d11_pipe_slot {
    bool alive;
    bool is_compute;
    ID3D11VertexShader* vs;
    ID3D11PixelShader* ps;
    ID3D11ComputeShader* cs;
    ID3D11InputLayout* input_layout;
    ID3D11BlendState* blend_state;
    ID3D11DepthStencilState* depth_state;
    ID3D11RasterizerState* raster_state;
    D3D11_PRIMITIVE_TOPOLOGY topology;
    uint32_t vertex_stride;
    vx_gpu_handle_binding bindings[32];
    size_t binding_count;
} vx_d3d11_pipe_slot;

/* Commands run on the immediate context as they are recorded; a list id only tracks which
 * recordings are open. */
typedef struct vx_d3d11_list_slot {
    bool recording;
    uint32_t gen;
    uint32_t debug_depth;
} vx_d3d11_list_slot;

typedef struct vx_d3d11_query_set {
    bool alive;
    uint32_t count;
    ID3D11Query** stamps;
    ID3D11Query** disjoints;
    bool* written;
} vx_d3d11_query_set;

#define VX_D3D11_FENCE_RING 64u

typedef struct vx_d3d11_ctx {
    HMODULE d3d11_lib;
    HMODULE dxgi_lib;
    HMODULE d3dcomp_lib;
    vx_pfn_D3D11CreateDevice fn_D3D11CreateDevice;
    vx_pfn_CreateDXGIFactory1 fn_CreateDXGIFactory1;
    vx_pfn_D3DCompile fn_D3DCompile;

    IDXGIFactory1* factory;
    ID3D11Device* dev;
    ID3D11DeviceContext* imm;
    ID3DUserDefinedAnnotation* annotation;
    D3D_FEATURE_LEVEL feature_level;

    ID3D11Buffer* push_cbuf;

    /* Submission timeline: one event query per submission in flight. */
    ID3D11Query* fences[VX_D3D11_FENCE_RING];
    ID3D11Query* idle_query;
    uint64_t submitted;
    uint64_t completed;

    vx_d3d11_list_slot lists[VX_D3D_MAX_LISTS];
    vx_d3d11_query_set query_sets[VX_D3D_MAX_QUERY_SETS];

    /* Blits (created on first use) */
    ID3D11VertexShader* blit_vs;
    ID3D11PixelShader* blit_ps[2]; /* [volume] */
    ID3D11Buffer* blit_cbuf;
    ID3D11SamplerState* blit_smp[2]; /* linear, point */
    ID3D11RasterizerState* blit_raster;

    /* Window / Swapchain */
    HWND child_hwnd;
    IDXGISwapChain* swapchain;
    ID3D11RenderTargetView* swap_rtv;
    uint32_t swap_w;
    uint32_t swap_h;
    uint32_t present_mode;
    uint32_t frame_idx;

    /* Bound state */
    uint32_t bound_pipe;
    vx_d3d_vertex_binding vertex[VX_D3D_VERTEX_SLOTS];
    uint32_t stencil_ref;
    uint8_t push[256];
    uint32_t push_len;

    bool in_pass;
    uint32_t pass_color;
    uint32_t pass_resolve;

    char device_name[256];
    char last_error[512];

    vx_d3d11_buf_slot buffers[VX_D3D11_MAX_RES];
    uint32_t buf_count;
    vx_d3d11_tex_slot textures[VX_D3D11_MAX_RES];
    uint32_t tex_count;
    vx_d3d11_smp_slot samplers[VX_D3D11_MAX_RES];
    uint32_t smp_count;
    vx_d3d11_pipe_slot pipes[VX_D3D11_MAX_RES];
    uint32_t pipe_count;
} vx_d3d11_ctx;

static LRESULT CALLBACK vx_d3d11_child_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_NCHITTEST) return HTTRANSPARENT;
    if (msg == WM_ERASEBKGND) return 1;
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static inline uint32_t vx_d3d11_pack(uint32_t idx1, uint32_t gen) {
    return ((gen & 0xFFu) << 24) | (idx1 & 0x00FFFFFFu);
}

static inline void vx_d3d11_wide_to_utf8(const WCHAR* src, char* dst, size_t dst_cap) {
    if (!src || !dst || dst_cap == 0) return;
    int n = WideCharToMultiByte(CP_UTF8, 0, src, -1, dst, (int)dst_cap, NULL, NULL);
    if (n <= 0) dst[0] = '\0';
}

static inline void vx_d3d11_destroy(vx_d3d11_ctx* c);
static inline void vx_d3d11_release_texture(vx_d3d11_tex_slot* t);
static inline void vx_d3d11_release_query_set(vx_d3d11_query_set* q);
static inline bool vx_d3d11_read_buffer(vx_d3d11_ctx* c, uint32_t handle, size_t offset, void* dst, size_t len);

static inline vx_d3d11_ctx* vx_d3d11_create(uint32_t power_pref, int32_t adapter_index) {
    vx_d3d11_ctx* c = (vx_d3d11_ctx*)calloc(1, sizeof(vx_d3d11_ctx));
    if (!c) return NULL;

    c->d3d11_lib = LoadLibraryA("d3d11.dll");
    c->dxgi_lib = LoadLibraryA("dxgi.dll");
    c->d3dcomp_lib = LoadLibraryA("d3dcompiler_47.dll");
    if (!c->d3d11_lib || !c->dxgi_lib || !c->d3dcomp_lib) {
        if (c->d3d11_lib) FreeLibrary(c->d3d11_lib);
        if (c->dxgi_lib) FreeLibrary(c->dxgi_lib);
        if (c->d3dcomp_lib) FreeLibrary(c->d3dcomp_lib);
        free(c);
        return NULL;
    }

    FARPROC p1 = GetProcAddress(c->d3d11_lib, "D3D11CreateDevice");
    FARPROC p2 = GetProcAddress(c->dxgi_lib, "CreateDXGIFactory1");
    FARPROC p3 = GetProcAddress(c->d3dcomp_lib, "D3DCompile");
    if (!p1 || !p2 || !p3) {
        FreeLibrary(c->d3d11_lib);
        FreeLibrary(c->dxgi_lib);
        FreeLibrary(c->d3dcomp_lib);
        free(c);
        return NULL;
    }
    memcpy(&c->fn_D3D11CreateDevice, &p1, sizeof(p1));
    memcpy(&c->fn_CreateDXGIFactory1, &p2, sizeof(p2));
    memcpy(&c->fn_D3DCompile, &p3, sizeof(p3));

    if (FAILED(c->fn_CreateDXGIFactory1(&VX_D3D11_IID_IDXGIFactory1, (void**)&c->factory))) {
        FreeLibrary(c->d3d11_lib);
        FreeLibrary(c->dxgi_lib);
        FreeLibrary(c->d3dcomp_lib);
        free(c);
        return NULL;
    }

    IDXGIAdapter1* chosen = NULL;
    SIZE_T best_score = 0;
    bool have_best = false;
    for (UINT i = 0; i < 16; i++) {
        IDXGIAdapter1* ad = NULL;
        if (IDXGIFactory1_EnumAdapters1(c->factory, i, &ad) == DXGI_ERROR_NOT_FOUND) break;
        if (!ad) break;
        DXGI_ADAPTER_DESC1 desc;
        memset(&desc, 0, sizeof(desc));
        IDXGIAdapter1_GetDesc1(ad, &desc);
        if (adapter_index >= 0) {
            if ((int32_t)i == adapter_index) {
                chosen = ad;
                break;
            }
            IDXGIAdapter1_Release(ad);
            continue;
        }
        bool is_sw = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0;
        SIZE_T score = desc.DedicatedVideoMemory;
        if (is_sw) score = 0;
        if (!have_best ||
            (power_pref == 0 && !is_sw && score > best_score) ||
            (power_pref == 1 && !is_sw && (best_score == 0 || (score > 0 && score < best_score)))) {
            if (chosen) IDXGIAdapter1_Release(chosen);
            chosen = ad;
            best_score = score;
            have_best = true;
        } else {
            IDXGIAdapter1_Release(ad);
        }
    }

    const D3D_FEATURE_LEVEL levels[] = { D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0 };
    HRESULT hr = E_FAIL;
    if (chosen) {
        DXGI_ADAPTER_DESC1 desc;
        memset(&desc, 0, sizeof(desc));
        IDXGIAdapter1_GetDesc1(chosen, &desc);
        vx_d3d11_wide_to_utf8(desc.Description, c->device_name, sizeof(c->device_name));
        hr = c->fn_D3D11CreateDevice(
            (IDXGIAdapter*)chosen, D3D_DRIVER_TYPE_UNKNOWN, NULL, 0,
            levels, 2, D3D11_SDK_VERSION,
            &c->dev, &c->feature_level, &c->imm
        );
        IDXGIAdapter1_Release(chosen);
    }
    if (FAILED(hr)) {
        hr = c->fn_D3D11CreateDevice(
            NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0,
            levels, 2, D3D11_SDK_VERSION,
            &c->dev, &c->feature_level, &c->imm
        );
    }
    if (FAILED(hr)) {
        hr = c->fn_D3D11CreateDevice(
            NULL, D3D_DRIVER_TYPE_WARP, NULL, 0,
            levels, 2, D3D11_SDK_VERSION,
            &c->dev, &c->feature_level, &c->imm
        );
        if (SUCCEEDED(hr)) snprintf(c->device_name, sizeof(c->device_name), "Microsoft Basic Render Driver (WARP)");
    }
    if (FAILED(hr) || !c->dev || !c->imm) {
        if (c->factory) IDXGIFactory1_Release(c->factory);
        FreeLibrary(c->d3d11_lib);
        FreeLibrary(c->dxgi_lib);
        FreeLibrary(c->d3dcomp_lib);
        free(c);
        return NULL;
    }
    if (c->device_name[0] == '\0') {
        snprintf(c->device_name, sizeof(c->device_name), "DirectX 11 GPU");
    }

    D3D11_BUFFER_DESC cbd;
    memset(&cbd, 0, sizeof(cbd));
    cbd.ByteWidth = 256;
    cbd.Usage = D3D11_USAGE_DEFAULT;
    cbd.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
    ID3D11Device_CreateBuffer(c->dev, &cbd, NULL, &c->push_cbuf);

    D3D11_QUERY_DESC event_query = { D3D11_QUERY_EVENT, 0 };
    bool queries_ok = SUCCEEDED(ID3D11Device_CreateQuery(c->dev, &event_query, &c->idle_query));
    for (uint32_t i = 0; queries_ok && i < VX_D3D11_FENCE_RING; i++) {
        queries_ok = SUCCEEDED(ID3D11Device_CreateQuery(c->dev, &event_query, &c->fences[i]));
    }
    if (!queries_ok) {
        vx_d3d11_destroy(c);
        return NULL;
    }
    ID3D11DeviceContext_QueryInterface(c->imm, &VX_D3D11_IID_ID3DUserDefinedAnnotation, (void**)&c->annotation);
    return c;
}

static inline void vx_d3d11_destroy_surface(vx_d3d11_ctx* c) {
    if (!c) return;
    if (c->imm) {
        ID3D11DeviceContext_OMSetRenderTargets(c->imm, 0, NULL, NULL);
        ID3D11DeviceContext_Flush(c->imm);
    }
    if (c->swap_rtv) { ID3D11RenderTargetView_Release(c->swap_rtv); c->swap_rtv = NULL; }
    if (c->swapchain) { IDXGISwapChain_Release(c->swapchain); c->swapchain = NULL; }
    if (c->child_hwnd) { DestroyWindow(c->child_hwnd); c->child_hwnd = NULL; }
}

static inline void vx_d3d11_destroy(vx_d3d11_ctx* c) {
    if (!c) return;
    vx_d3d11_destroy_surface(c);
    for (uint32_t i = 0; i < c->pipe_count; i++) {
        if (c->pipes[i].alive) {
            if (c->pipes[i].vs) ID3D11VertexShader_Release(c->pipes[i].vs);
            if (c->pipes[i].ps) ID3D11PixelShader_Release(c->pipes[i].ps);
            if (c->pipes[i].cs) ID3D11ComputeShader_Release(c->pipes[i].cs);
            if (c->pipes[i].input_layout) ID3D11InputLayout_Release(c->pipes[i].input_layout);
            if (c->pipes[i].blend_state) ID3D11BlendState_Release(c->pipes[i].blend_state);
            if (c->pipes[i].depth_state) ID3D11DepthStencilState_Release(c->pipes[i].depth_state);
            if (c->pipes[i].raster_state) ID3D11RasterizerState_Release(c->pipes[i].raster_state);
            c->pipes[i].alive = false;
        }
    }
    for (uint32_t i = 0; i < c->smp_count; i++) {
        if (c->samplers[i].alive && c->samplers[i].smp) ID3D11SamplerState_Release(c->samplers[i].smp);
    }
    for (uint32_t i = 0; i < c->tex_count; i++) {
        if (c->textures[i].alive) vx_d3d11_release_texture(&c->textures[i]);
    }
    for (uint32_t i = 0; i < VX_D3D_MAX_QUERY_SETS; i++) {
        if (c->query_sets[i].alive) vx_d3d11_release_query_set(&c->query_sets[i]);
    }
    for (uint32_t i = 0; i < VX_D3D11_FENCE_RING; i++) {
        if (c->fences[i]) ID3D11Query_Release(c->fences[i]);
    }
    if (c->idle_query) ID3D11Query_Release(c->idle_query);
    if (c->blit_vs) ID3D11VertexShader_Release(c->blit_vs);
    for (int i = 0; i < 2; i++) {
        if (c->blit_ps[i]) ID3D11PixelShader_Release(c->blit_ps[i]);
        if (c->blit_smp[i]) ID3D11SamplerState_Release(c->blit_smp[i]);
    }
    if (c->blit_cbuf) ID3D11Buffer_Release(c->blit_cbuf);
    if (c->blit_raster) ID3D11RasterizerState_Release(c->blit_raster);
    if (c->annotation) ID3DUserDefinedAnnotation_Release(c->annotation);
    for (uint32_t i = 0; i < c->buf_count; i++) {
        if (c->buffers[i].alive) {
            if (c->buffers[i].srv) ID3D11ShaderResourceView_Release(c->buffers[i].srv);
            if (c->buffers[i].uav) ID3D11UnorderedAccessView_Release(c->buffers[i].uav);
            if (c->buffers[i].buf) ID3D11Buffer_Release(c->buffers[i].buf);
        }
    }
    if (c->push_cbuf) ID3D11Buffer_Release(c->push_cbuf);
    if (c->imm) ID3D11DeviceContext_Release(c->imm);
    if (c->dev) ID3D11Device_Release(c->dev);
    if (c->factory) IDXGIFactory1_Release(c->factory);
    if (c->d3d11_lib) FreeLibrary(c->d3d11_lib);
    if (c->dxgi_lib) FreeLibrary(c->dxgi_lib);
    if (c->d3dcomp_lib) FreeLibrary(c->d3dcomp_lib);
    free(c);
}

static inline void vx_d3d11_wait_idle(vx_d3d11_ctx* c) {
    if (!c || !c->imm || !c->idle_query) return;
    ID3D11DeviceContext_End(c->imm, (ID3D11Asynchronous*)c->idle_query);
    ID3D11DeviceContext_Flush(c->imm);
    BOOL done = FALSE;
    while (ID3D11DeviceContext_GetData(c->imm, (ID3D11Asynchronous*)c->idle_query, &done, sizeof(done), 0) == S_FALSE) {
        SwitchToThread();
    }
}

static inline const char* vx_d3d11_device_name(const vx_d3d11_ctx* c) {
    return c ? c->device_name : "";
}

static inline const char* vx_d3d11_last_error(const vx_d3d11_ctx* c) {
    return c ? c->last_error : "";
}

static inline uint32_t vx_d3d11_swap_w(const vx_d3d11_ctx* c) { return c ? c->swap_w : 0; }
static inline uint32_t vx_d3d11_swap_h(const vx_d3d11_ctx* c) { return c ? c->swap_h : 0; }

/* ----- Buffers ----- */

static inline uint32_t vx_d3d11_create_buffer(vx_d3d11_ctx* c, size_t size_bytes, uint32_t usage) {
    if (!c || !c->dev || c->buf_count >= VX_D3D11_MAX_RES) return 0;
    size_t alloc_sz = size_bytes > 0 ? ((size_bytes + 15u) & ~(size_t)15u) : 16u;
    D3D11_BUFFER_DESC bd;
    memset(&bd, 0, sizeof(bd));
    bd.ByteWidth = (UINT)alloc_sz;
    bd.Usage = D3D11_USAGE_DEFAULT;
    bd.BindFlags = D3D11_BIND_VERTEX_BUFFER | D3D11_BIND_INDEX_BUFFER |
                   D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_UNORDERED_ACCESS;
    bd.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS | D3D11_RESOURCE_MISC_DRAWINDIRECT_ARGS;
    (void)usage;

    ID3D11Buffer* buf = NULL;
    if (FAILED(ID3D11Device_CreateBuffer(c->dev, &bd, NULL, &buf))) return 0;

    ID3D11UnorderedAccessView* uav = NULL;
    D3D11_UNORDERED_ACCESS_VIEW_DESC ud;
    memset(&ud, 0, sizeof(ud));
    ud.Format = DXGI_FORMAT_R32_TYPELESS;
    ud.ViewDimension = D3D11_UAV_DIMENSION_BUFFER;
    ud.Buffer.FirstElement = 0;
    ud.Buffer.NumElements = (UINT)(alloc_sz / 4u);
    ud.Buffer.Flags = D3D11_BUFFER_UAV_FLAG_RAW;
    ID3D11Device_CreateUnorderedAccessView(c->dev, (ID3D11Resource*)buf, &ud, &uav);

    ID3D11ShaderResourceView* srv = NULL;
    D3D11_SHADER_RESOURCE_VIEW_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.Format = DXGI_FORMAT_R32_TYPELESS;
    sd.ViewDimension = D3D11_SRV_DIMENSION_BUFFEREX;
    sd.BufferEx.FirstElement = 0;
    sd.BufferEx.NumElements = (UINT)(alloc_sz / 4u);
    sd.BufferEx.Flags = D3D11_BUFFEREX_SRV_FLAG_RAW;
    ID3D11Device_CreateShaderResourceView(c->dev, (ID3D11Resource*)buf, &sd, &srv);

    uint32_t slot = c->buf_count++;
    c->buffers[slot].alive = true;
    c->buffers[slot].buf = buf;
    c->buffers[slot].uav = uav;
    c->buffers[slot].srv = srv;
    c->buffers[slot].size = size_bytes;
    c->buffers[slot].alloc_size = alloc_sz;
    return vx_d3d11_pack(slot + 1, 1);
}

static inline void vx_d3d11_destroy_buffer(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->buf_count && c->buffers[slot].alive) {
        if (c->buffers[slot].srv) ID3D11ShaderResourceView_Release(c->buffers[slot].srv);
        if (c->buffers[slot].uav) ID3D11UnorderedAccessView_Release(c->buffers[slot].uav);
        if (c->buffers[slot].buf) ID3D11Buffer_Release(c->buffers[slot].buf);
        c->buffers[slot].alive = false;
    }
}

static inline bool vx_d3d11_write_buffer(vx_d3d11_ctx* c, uint32_t handle, size_t offset, const void* data, size_t len) {
    if (!c || !c->imm || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    if (offset > c->buffers[slot].alloc_size || len > c->buffers[slot].alloc_size - offset) return false;
    D3D11_BOX box = { (UINT)offset, 0, 0, (UINT)(offset + len), 1, 1 };
    ID3D11DeviceContext_UpdateSubresource(c->imm, (ID3D11Resource*)c->buffers[slot].buf, 0, &box, data, 0, 0);
    return true;
}

static inline bool vx_d3d11_read_buffer(vx_d3d11_ctx* c, uint32_t handle, size_t offset, void* dst, size_t len) {
    if (!c || !c->dev || !c->imm || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    if (offset > c->buffers[slot].alloc_size || len > c->buffers[slot].alloc_size - offset) return false;

    D3D11_BUFFER_DESC bd;
    memset(&bd, 0, sizeof(bd));
    bd.ByteWidth = (UINT)len;
    bd.Usage = D3D11_USAGE_STAGING;
    bd.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ID3D11Buffer* stg = NULL;
    if (FAILED(ID3D11Device_CreateBuffer(c->dev, &bd, NULL, &stg))) return false;

    D3D11_BOX box = { (UINT)offset, 0, 0, (UINT)(offset + len), 1, 1 };
    ID3D11DeviceContext_CopySubresourceRegion(c->imm, (ID3D11Resource*)stg, 0, 0, 0, 0, (ID3D11Resource*)c->buffers[slot].buf, 0, &box);
    D3D11_MAPPED_SUBRESOURCE mapped;
    memset(&mapped, 0, sizeof(mapped));
    bool ok = false;
    if (SUCCEEDED(ID3D11DeviceContext_Map(c->imm, (ID3D11Resource*)stg, 0, D3D11_MAP_READ, 0, &mapped))) {
        memcpy(dst, mapped.pData, len);
        ID3D11DeviceContext_Unmap(c->imm, (ID3D11Resource*)stg, 0);
        ok = true;
    }
    ID3D11Buffer_Release(stg);
    return ok;
}

/* ----- Textures & Samplers ----- */

static inline vx_d3d11_tex_slot* vx_d3d11_tex(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0 || handle == VX_D3D11_SWAPCHAIN_TEX) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->tex_count || !c->textures[slot].alive) return NULL;
    return &c->textures[slot];
}

static inline vx_d3d11_buf_slot* vx_d3d11_buf(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return NULL;
    return &c->buffers[slot];
}

static inline UINT vx_d3d11_format_support(vx_d3d11_ctx* c, DXGI_FORMAT format) {
    UINT support = 0;
    if (FAILED(ID3D11Device_CheckFormatSupport(c->dev, format, &support))) return 0;
    return support;
}

static inline bool vx_d3d11_sample_count_ok(vx_d3d11_ctx* c, DXGI_FORMAT format, uint32_t samples) {
    if (samples <= 1) return true;
    if (samples != 2 && samples != 4 && samples != 8) return false;
    UINT quality = 0;
    if (FAILED(ID3D11Device_CheckMultisampleQualityLevels(c->dev, format, samples, &quality))) return false;
    return quality > 0;
}

/* Highest sample count usable for RGBA8 color together with a D32 depth attachment. */
static inline uint32_t vx_d3d11_max_samples(vx_d3d11_ctx* c) {
    if (!c) return 1;
    for (uint32_t n = 8; n > 1; n /= 2) {
        if (vx_d3d11_sample_count_ok(c, DXGI_FORMAT_R8G8B8A8_UNORM, n) && vx_d3d11_sample_count_ok(c, DXGI_FORMAT_D32_FLOAT, n)) return n;
    }
    return 1;
}

static inline bool vx_d3d11_format_supported(vx_d3d11_ctx* c, uint32_t fmt_code, uint32_t usage, uint32_t samples) {
    vx_d3d_format f;
    if (!c || !vx_d3d_format_info(fmt_code, &f)) return false;
    DXGI_FORMAT target = f.depth ? f.dsv : f.view;
    UINT support = vx_d3d11_format_support(c, target);
    if (!(support & D3D11_FORMAT_SUPPORT_TEXTURE2D)) return false;
    if (f.depth && !(support & D3D11_FORMAT_SUPPORT_DEPTH_STENCIL)) return false;
    if ((usage & (1u << 2)) && !f.depth && (f.block > 1 || !(support & D3D11_FORMAT_SUPPORT_RENDER_TARGET))) return false;
    if ((usage & (1u << 3)) && !f.depth) return false;
    if (samples > 1 && (f.block > 1 || !vx_d3d11_sample_count_ok(c, target, samples))) return false;
    return true;
}

/* A render target view of one mip level and layer (or depth slice of a volume). */
static inline ID3D11RenderTargetView* vx_d3d11_make_rtv(vx_d3d11_ctx* c, const vx_d3d11_tex_slot* t, uint32_t mip, uint32_t layer) {
    D3D11_RENDER_TARGET_VIEW_DESC vd;
    memset(&vd, 0, sizeof(vd));
    vd.Format = t->fmt.view;
    if (t->dim == 1) {
        vd.ViewDimension = D3D11_RTV_DIMENSION_TEXTURE3D;
        vd.Texture3D.MipSlice = mip;
        vd.Texture3D.FirstWSlice = layer;
        vd.Texture3D.WSize = 1;
    } else if (t->samples > 1) {
        vd.ViewDimension = D3D11_RTV_DIMENSION_TEXTURE2DMS;
    } else {
        vd.ViewDimension = D3D11_RTV_DIMENSION_TEXTURE2DARRAY;
        vd.Texture2DArray.MipSlice = mip;
        vd.Texture2DArray.FirstArraySlice = layer;
        vd.Texture2DArray.ArraySize = 1;
    }
    ID3D11RenderTargetView* rtv = NULL;
    if (FAILED(ID3D11Device_CreateRenderTargetView(c->dev, t->res, &vd, &rtv))) return NULL;
    return rtv;
}

static inline void vx_d3d11_release_texture(vx_d3d11_tex_slot* t) {
    if (t->srv) ID3D11ShaderResourceView_Release(t->srv);
    if (t->rtv) ID3D11RenderTargetView_Release(t->rtv);
    if (t->dsv) ID3D11DepthStencilView_Release(t->dsv);
    if (t->res) ID3D11Resource_Release(t->res);
    memset(t, 0, sizeof(*t));
}

/* Creates a Texture2D / Texture3D resource; `usage` is D3D11_USAGE_DEFAULT or _STAGING. */
static inline ID3D11Resource* vx_d3d11_make_resource(
    vx_d3d11_ctx* c, bool volume, uint32_t w, uint32_t h, uint32_t depth, uint32_t layers, uint32_t mips,
    uint32_t samples, DXGI_FORMAT format, D3D11_USAGE usage, UINT bind, UINT cpu, UINT misc
) {
    if (volume) {
        D3D11_TEXTURE3D_DESC td;
        memset(&td, 0, sizeof(td));
        td.Width = w;
        td.Height = h;
        td.Depth = depth;
        td.MipLevels = mips;
        td.Format = format;
        td.Usage = usage;
        td.BindFlags = bind;
        td.CPUAccessFlags = cpu;
        ID3D11Texture3D* tex = NULL;
        if (FAILED(ID3D11Device_CreateTexture3D(c->dev, &td, NULL, &tex))) return NULL;
        return (ID3D11Resource*)tex;
    }
    D3D11_TEXTURE2D_DESC td;
    memset(&td, 0, sizeof(td));
    td.Width = w;
    td.Height = h;
    td.MipLevels = mips;
    td.ArraySize = layers;
    td.Format = format;
    td.SampleDesc.Count = samples;
    td.Usage = usage;
    td.BindFlags = bind;
    td.CPUAccessFlags = cpu;
    td.MiscFlags = misc;
    ID3D11Texture2D* tex = NULL;
    if (FAILED(ID3D11Device_CreateTexture2D(c->dev, &td, NULL, &tex))) return NULL;
    return (ID3D11Resource*)tex;
}

static inline uint32_t vx_d3d11_create_texture(
    vx_d3d11_ctx* c, uint32_t w, uint32_t h, uint32_t depth_or_layers, uint32_t mips, uint32_t dim,
    uint32_t fmt_code, uint32_t usage, uint32_t samples
) {
    if (!c || !c->dev || c->tex_count >= VX_D3D11_MAX_RES || w == 0 || h == 0) return 0;
    vx_d3d_format f;
    if (!vx_d3d_format_info(fmt_code, &f)) return 0;
    uint32_t n = depth_or_layers > 0 ? depth_or_layers : 1;
    uint32_t depth = dim == 1 ? n : 1;
    uint32_t layers = dim == 1 ? 1 : n;
    if (dim == 2 && layers < 6) layers = 6;
    uint32_t levels = mips > 0 ? mips : 1;
    uint32_t ns = samples > 0 ? samples : 1;
    if (levels > vx_d3d_full_mips(w, h, depth)) return 0;
    if (ns > 1 && (levels > 1 || dim != 0)) return 0;
    if (dim == 1 && f.depth) return 0;
    if (dim == 2 && w != h) return 0;
    (void)usage;

    bool renderable = !f.depth && f.block == 1 && (vx_d3d11_format_support(c, f.view) & D3D11_FORMAT_SUPPORT_RENDER_TARGET) != 0;
    if (ns > 1 && !f.depth && !renderable) return 0;
    UINT bind = 0;
    if (f.depth) bind = D3D11_BIND_DEPTH_STENCIL | (ns == 1 ? D3D11_BIND_SHADER_RESOURCE : 0);
    else bind = D3D11_BIND_SHADER_RESOURCE | (renderable ? D3D11_BIND_RENDER_TARGET : 0);

    vx_d3d11_tex_slot t;
    memset(&t, 0, sizeof(t));
    t.fmt = f;
    t.fmt_code = fmt_code;
    t.width = w;
    t.height = h;
    t.depth = depth;
    t.layers = layers;
    t.mips = levels;
    t.samples = ns;
    t.dim = dim;
    t.res = vx_d3d11_make_resource(c, dim == 1, w, h, depth, layers, levels, ns, f.resource, D3D11_USAGE_DEFAULT, bind, 0,
                                   dim == 2 && layers % 6 == 0 ? D3D11_RESOURCE_MISC_TEXTURECUBE : 0);
    if (!t.res) return 0;

    if (f.depth) {
        D3D11_DEPTH_STENCIL_VIEW_DESC vd;
        memset(&vd, 0, sizeof(vd));
        vd.Format = f.dsv;
        if (ns > 1) {
            vd.ViewDimension = D3D11_DSV_DIMENSION_TEXTURE2DMS;
        } else {
            vd.ViewDimension = D3D11_DSV_DIMENSION_TEXTURE2DARRAY;
            vd.Texture2DArray.ArraySize = 1;
        }
        if (FAILED(ID3D11Device_CreateDepthStencilView(c->dev, t.res, &vd, &t.dsv))) {
            vx_d3d11_release_texture(&t);
            return 0;
        }
    } else if (renderable) {
        t.rtv = vx_d3d11_make_rtv(c, &t, 0, 0);
    }
    if (dim == 0 && layers == 1 && ns == 1) {
        D3D11_SHADER_RESOURCE_VIEW_DESC sd;
        memset(&sd, 0, sizeof(sd));
        sd.Format = f.view;
        sd.ViewDimension = D3D11_SRV_DIMENSION_TEXTURE2D;
        sd.Texture2D.MipLevels = levels;
        ID3D11Device_CreateShaderResourceView(c->dev, t.res, &sd, &t.srv);
    }

    uint32_t slot = c->tex_count++;
    t.alive = true;
    c->textures[slot] = t;
    return vx_d3d11_pack(slot + 1, 1);
}

static inline void vx_d3d11_destroy_texture(vx_d3d11_ctx* c, uint32_t handle) {
    vx_d3d11_tex_slot* t = vx_d3d11_tex(c, handle);
    if (t) vx_d3d11_release_texture(t);
}

static inline vx_d3d_shape vx_d3d11_shape(const vx_d3d11_tex_slot* t) {
    vx_d3d_shape s = { t->width, t->height, t->depth, t->layers, t->mips, t->fmt.block };
    return s;
}

static inline UINT vx_d3d11_subresource(const vx_d3d11_tex_slot* t, uint32_t mip, uint32_t layer) {
    return mip + layer * t->mips;
}

static inline D3D11_BOX vx_d3d11_region_box(const vx_d3d11_tex_slot* t, const vx_d3d_region* r) {
    D3D11_BOX box = {
        r->x, r->y, r->z,
        r->x + vx_d3d_align(r->w, t->fmt.block), r->y + vx_d3d_align(r->h, t->fmt.block), r->z + r->d
    };
    return box;
}

/* Reads one layer of region `r` into `out`: `row_bytes` per block row, rows `pitch` bytes apart,
 * slices `rows_per_image` rows apart. Depth formats yield their depth plane only. Stalls until the
 * GPU has finished the source. Depth textures must be read a whole subresource at a time. */
static inline bool vx_d3d11_read_region(
    vx_d3d11_ctx* c, const vx_d3d11_tex_slot* t, const vx_d3d_region* r, uint32_t layer,
    uint8_t* out, const vx_d3d_buf_layout* lay, size_t out_len
) {
    bool volume = t->dim == 1;
    uint32_t sw = vx_d3d_align(r->w, t->fmt.block);
    uint32_t sh = vx_d3d_align(r->h, t->fmt.block);
    ID3D11Resource* stg = vx_d3d11_make_resource(c, volume, sw, sh, r->d, 1, 1, 1, t->fmt.resource,
                                                 D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0);
    if (!stg) return false;
    D3D11_BOX box = vx_d3d11_region_box(t, r);
    ID3D11DeviceContext_CopySubresourceRegion(c->imm, stg, 0, 0, 0, 0, t->res, vx_d3d11_subresource(t, r->mip, layer),
                                              t->fmt.depth ? NULL : &box);
    D3D11_MAPPED_SUBRESOURCE mapped;
    memset(&mapped, 0, sizeof(mapped));
    bool ok = SUCCEEDED(ID3D11DeviceContext_Map(c->imm, stg, 0, D3D11_MAP_READ, 0, &mapped));
    if (ok) {
        uint32_t texel = t->fmt_code == 18u ? 8u : t->fmt.block_bytes; /* D32S8 interleaves stencil */
        for (uint32_t z = 0; z < lay->slices; z++) {
            for (uint32_t y = 0; y < lay->rows; y++) {
                uint64_t off = ((uint64_t)z * lay->rows_per_image + y) * lay->pitch;
                if (off >= out_len) continue;
                size_t take = out_len - off < lay->row_bytes ? (size_t)(out_len - off) : lay->row_bytes;
                const uint8_t* in = (const uint8_t*)mapped.pData + (size_t)z * mapped.DepthPitch + (size_t)y * mapped.RowPitch;
                if (t->fmt.stencil) {
                    for (size_t x = 0; x * t->fmt.block_bytes + t->fmt.block_bytes <= take; x++) {
                        uint32_t value = 0;
                        memcpy(&value, in + x * texel, 4);
                        if (t->fmt_code == 8u) value &= 0x00FFFFFFu; /* D24S8: stencil in the top byte */
                        memcpy(out + off + x * 4, &value, 4);
                    }
                } else {
                    memcpy(out + off, in, take);
                }
            }
        }
        ID3D11DeviceContext_Unmap(c->imm, stg, 0);
    }
    ID3D11Resource_Release(stg);
    return ok;
}

static inline void vx_d3d11_update_region(vx_d3d11_ctx* c, const vx_d3d11_tex_slot* t, const vx_d3d_region* r, uint32_t layer,
                                          const void* data, uint32_t row_pitch, uint32_t depth_pitch) {
    D3D11_BOX box = vx_d3d11_region_box(t, r);
    ID3D11DeviceContext_UpdateSubresource(c->imm, t->res, vx_d3d11_subresource(t, r->mip, layer),
                                          vx_d3d_region_is_full(r) ? NULL : &box, data, row_pitch, depth_pitch);
}

/* Resolves one whole subresource and its tightly packed layout. */
static inline bool vx_d3d11_whole(vx_d3d11_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer,
                                  vx_d3d11_tex_slot** out_t, vx_d3d_region* r, vx_d3d_buf_layout* lay) {
    vx_d3d11_tex_slot* t = vx_d3d11_tex(c, handle);
    if (!t || t->samples > 1) return false;
    vx_d3d_shape shape = vx_d3d11_shape(t);
    vx_d3d_region_in in = { mip, layer, 1, 0, 0, 0, 0, 0, 0 };
    if (!vx_d3d_resolve_region(&shape, &in, r)) return false;
    *out_t = t;
    return vx_d3d_buffer_layout(&t->fmt, r, 0, 0, lay);
}

static inline bool vx_d3d11_write_texture(vx_d3d11_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, const void* data, size_t len) {
    vx_d3d11_tex_slot* t = NULL;
    vx_d3d_region r;
    vx_d3d_buf_layout lay;
    if (!data || !vx_d3d11_whole(c, handle, mip, layer, &t, &r, &lay)) return false;
    /* Direct3D 11 cannot write depth-stencil resources from the CPU. */
    if (t->fmt.depth || len < lay.total) return false;
    vx_d3d11_update_region(c, t, &r, layer, data, lay.row_bytes, lay.row_bytes * lay.rows);
    return true;
}

static inline bool vx_d3d11_read_texture(vx_d3d11_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, void* dst, size_t len) {
    vx_d3d11_tex_slot* t = NULL;
    vx_d3d_region r;
    vx_d3d_buf_layout lay;
    if (!dst || !vx_d3d11_whole(c, handle, mip, layer, &t, &r, &lay)) return false;
    return vx_d3d11_read_region(c, t, &r, layer, (uint8_t*)dst, &lay, len);
}

static inline uint32_t vx_d3d11_create_sampler(vx_d3d11_ctx* c, uint32_t mag, uint32_t min, uint32_t wrap_u, uint32_t wrap_v) {
    if (!c || !c->dev || c->smp_count >= VX_D3D11_MAX_RES) return 0;
    D3D11_SAMPLER_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.Filter = (mag == 0 && min == 0) ? D3D11_FILTER_MIN_MAG_MIP_LINEAR : D3D11_FILTER_MIN_MAG_MIP_POINT;
    sd.AddressU = wrap_u == 1 ? D3D11_TEXTURE_ADDRESS_CLAMP : (wrap_u == 2 ? D3D11_TEXTURE_ADDRESS_MIRROR : D3D11_TEXTURE_ADDRESS_WRAP);
    sd.AddressV = wrap_v == 1 ? D3D11_TEXTURE_ADDRESS_CLAMP : (wrap_v == 2 ? D3D11_TEXTURE_ADDRESS_MIRROR : D3D11_TEXTURE_ADDRESS_WRAP);
    sd.AddressW = sd.AddressU;
    sd.ComparisonFunc = D3D11_COMPARISON_NEVER;
    sd.MaxLOD = D3D11_FLOAT32_MAX;

    ID3D11SamplerState* smp = NULL;
    if (FAILED(ID3D11Device_CreateSamplerState(c->dev, &sd, &smp))) return 0;
    uint32_t slot = c->smp_count++;
    c->samplers[slot].alive = true;
    c->samplers[slot].smp = smp;
    return vx_d3d11_pack(slot + 1, 1);
}

static inline void vx_d3d11_destroy_sampler(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->smp_count && c->samplers[slot].alive) {
        if (c->samplers[slot].smp) ID3D11SamplerState_Release(c->samplers[slot].smp);
        c->samplers[slot].alive = false;
    }
}

/* ----- Pipelines ----- */

static inline ID3DBlob* vx_d3d11_compile_hlsl(vx_d3d11_ctx* c, const char* src, size_t len, const char* target) {
    ID3DBlob* code = NULL;
    ID3DBlob* errs = NULL;
    HRESULT hr = c->fn_D3DCompile(src, len, "vex_shader.hlsl", NULL, NULL, "main", target, D3DCOMPILE_OPTIMIZATION_LEVEL1, 0, &code, &errs);
    if (FAILED(hr)) {
        if (errs) {
            const char* msg = (const char*)ID3D10Blob_GetBufferPointer(errs);
            snprintf(c->last_error, sizeof(c->last_error), "%s", msg ? msg : "D3DCompile failed");
            ID3D10Blob_Release(errs);
        } else {
            snprintf(c->last_error, sizeof(c->last_error), "D3DCompile failed (0x%08lx)", (unsigned long)hr);
        }
        if (code) ID3D10Blob_Release(code);
        return NULL;
    }
    if (errs) ID3D10Blob_Release(errs);
    return code;
}

static inline DXGI_FORMAT vx_d3d11_vattr_fmt(uint32_t comps, uint32_t fmt) {
    if (fmt == 1) {
        if (comps == 2) return DXGI_FORMAT_R32G32_SINT;
        if (comps == 3) return DXGI_FORMAT_R32G32B32_SINT;
        if (comps == 4) return DXGI_FORMAT_R32G32B32A32_SINT;
        return DXGI_FORMAT_R32_SINT;
    }
    if (fmt == 2) {
        if (comps == 2) return DXGI_FORMAT_R32G32_UINT;
        if (comps == 3) return DXGI_FORMAT_R32G32B32_UINT;
        if (comps == 4) return DXGI_FORMAT_R32G32B32A32_UINT;
        return DXGI_FORMAT_R32_UINT;
    }
    if (comps == 2) return DXGI_FORMAT_R32G32_FLOAT;
    if (comps == 3) return DXGI_FORMAT_R32G32B32_FLOAT;
    if (comps == 4) return DXGI_FORMAT_R32G32B32A32_FLOAT;
    return DXGI_FORMAT_R32_FLOAT;
}

static inline D3D11_COMPARISON_FUNC vx_d3d11_cmp(uint32_t cmp) {
    switch (cmp) {
        case 0: return D3D11_COMPARISON_LESS;
        case 1: return D3D11_COMPARISON_LESS_EQUAL;
        case 2: return D3D11_COMPARISON_EQUAL;
        case 3: return D3D11_COMPARISON_GREATER;
        case 4: return D3D11_COMPARISON_GREATER_EQUAL;
        case 5: return D3D11_COMPARISON_NOT_EQUAL;
        case 6: return D3D11_COMPARISON_ALWAYS;
        case 7: return D3D11_COMPARISON_NEVER;
        default: return D3D11_COMPARISON_LESS;
    }
}

/* `gpu.backend.StencilOp` in declaration order. */
static inline D3D11_STENCIL_OP vx_d3d11_stencil_op(uint32_t op) {
    switch (op) {
        case 1: return D3D11_STENCIL_OP_ZERO;
        case 2: return D3D11_STENCIL_OP_REPLACE;
        case 3: return D3D11_STENCIL_OP_INCR_SAT;
        case 4: return D3D11_STENCIL_OP_DECR_SAT;
        case 5: return D3D11_STENCIL_OP_INVERT;
        case 6: return D3D11_STENCIL_OP_INCR;
        case 7: return D3D11_STENCIL_OP_DECR;
        default: return D3D11_STENCIL_OP_KEEP;
    }
}

static inline uint32_t vx_d3d11_create_raster_pipeline(
    vx_d3d11_ctx* c,
    const char* vs_src, size_t vs_len,
    const char* ps_src, size_t ps_len,
    const vx_gpu_shader_desc* vs_desc,
    const vx_gpu_shader_desc* ps_desc,
    uint32_t topology,
    uint32_t cull,
    uint32_t front_face,
    bool wireframe,
    uint32_t blend_mode,
    bool depth_test,
    bool depth_write,
    uint32_t depth_cmp,
    const vx_d3d_raster_ext* ext
) {
    if (!c || !c->dev || !ext || c->pipe_count >= VX_D3D11_MAX_RES) return 0;
    ID3DBlob* vs_blob = vx_d3d11_compile_hlsl(c, vs_src, vs_len, "vs_5_0");
    if (!vs_blob) return 0;
    ID3DBlob* ps_blob = vx_d3d11_compile_hlsl(c, ps_src, ps_len, "ps_5_0");
    if (!ps_blob) { ID3D10Blob_Release(vs_blob); return 0; }

    ID3D11VertexShader* vs = NULL;
    ID3D11PixelShader* ps = NULL;
    HRESULT hr1 = ID3D11Device_CreateVertexShader(c->dev, ID3D10Blob_GetBufferPointer(vs_blob), ID3D10Blob_GetBufferSize(vs_blob), NULL, &vs);
    HRESULT hr2 = ID3D11Device_CreatePixelShader(c->dev, ID3D10Blob_GetBufferPointer(ps_blob), ID3D10Blob_GetBufferSize(ps_blob), NULL, &ps);
    ID3D10Blob_Release(ps_blob);
    if (FAILED(hr1) || FAILED(hr2)) {
        if (vs) ID3D11VertexShader_Release(vs);
        if (ps) ID3D11PixelShader_Release(ps);
        ID3D10Blob_Release(vs_blob);
        return 0;
    }

    ID3D11InputLayout* layout = NULL;
    if (vs_desc && vs_desc->vertex_attr_count > 0 && vs_desc->vertex_attrs) {
        D3D11_INPUT_ELEMENT_DESC elems[16];
        size_t n = vs_desc->vertex_attr_count < 16 ? vs_desc->vertex_attr_count : 16;
        for (size_t i = 0; i < n; i++) {
            memset(&elems[i], 0, sizeof(elems[i]));
            elems[i].SemanticName = "TEXCOORD";
            elems[i].SemanticIndex = vs_desc->vertex_attrs[i].location;
            elems[i].Format = vx_d3d11_vattr_fmt(vs_desc->vertex_attrs[i].components, vs_desc->vertex_attrs[i].format);
            elems[i].InputSlot = 0;
            elems[i].AlignedByteOffset = vs_desc->vertex_attrs[i].offset;
            elems[i].InputSlotClass = D3D11_INPUT_PER_VERTEX_DATA;
        }
        ID3D11Device_CreateInputLayout(c->dev, elems, (UINT)n, ID3D10Blob_GetBufferPointer(vs_blob), ID3D10Blob_GetBufferSize(vs_blob), &layout);
    }
    ID3D10Blob_Release(vs_blob);

    D3D11_BLEND_DESC bd;
    memset(&bd, 0, sizeof(bd));
    bd.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL;
    if (blend_mode == 1) {
        bd.RenderTarget[0].BlendEnable = TRUE;
        bd.RenderTarget[0].SrcBlend = D3D11_BLEND_SRC_ALPHA;
        bd.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
        bd.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
        bd.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
        bd.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
        bd.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    } else if (blend_mode == 2) {
        bd.RenderTarget[0].BlendEnable = TRUE;
        bd.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
        bd.RenderTarget[0].DestBlend = D3D11_BLEND_ONE;
        bd.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
        bd.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
        bd.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_ONE;
        bd.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    } else if (blend_mode == 3) {
        bd.RenderTarget[0].BlendEnable = TRUE;
        bd.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
        bd.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
        bd.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
        bd.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
        bd.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
        bd.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    }
    ID3D11BlendState* blend_state = NULL;
    ID3D11Device_CreateBlendState(c->dev, &bd, &blend_state);

    D3D11_DEPTH_STENCIL_DESC dsd;
    memset(&dsd, 0, sizeof(dsd));
    dsd.DepthEnable = depth_test ? TRUE : FALSE;
    dsd.DepthWriteMask = depth_write ? D3D11_DEPTH_WRITE_MASK_ALL : D3D11_DEPTH_WRITE_MASK_ZERO;
    dsd.DepthFunc = vx_d3d11_cmp(depth_cmp);
    if (ext->stencil) {
        dsd.StencilEnable = TRUE;
        dsd.StencilReadMask = (UINT8)(ext->read_mask ? ext->read_mask : 0xFFu);
        dsd.StencilWriteMask = (UINT8)(ext->write_mask ? ext->write_mask : 0xFFu);
        dsd.FrontFace.StencilFailOp = vx_d3d11_stencil_op(ext->front_fail);
        dsd.FrontFace.StencilDepthFailOp = vx_d3d11_stencil_op(ext->front_depth_fail);
        dsd.FrontFace.StencilPassOp = vx_d3d11_stencil_op(ext->front_pass);
        dsd.FrontFace.StencilFunc = vx_d3d11_cmp(ext->front_cmp);
        dsd.BackFace.StencilFailOp = vx_d3d11_stencil_op(ext->back_fail);
        dsd.BackFace.StencilDepthFailOp = vx_d3d11_stencil_op(ext->back_depth_fail);
        dsd.BackFace.StencilPassOp = vx_d3d11_stencil_op(ext->back_pass);
        dsd.BackFace.StencilFunc = vx_d3d11_cmp(ext->back_cmp);
    }
    ID3D11DepthStencilState* depth_state = NULL;
    ID3D11Device_CreateDepthStencilState(c->dev, &dsd, &depth_state);

    D3D11_RASTERIZER_DESC rd;
    memset(&rd, 0, sizeof(rd));
    rd.FillMode = wireframe ? D3D11_FILL_WIREFRAME : D3D11_FILL_SOLID;
    rd.CullMode = cull == 1 ? D3D11_CULL_BACK : (cull == 2 ? D3D11_CULL_FRONT : D3D11_CULL_NONE);
    rd.FrontCounterClockwise = (front_face == 0) ? TRUE : FALSE;
    rd.DepthClipEnable = TRUE;
    rd.ScissorEnable = TRUE;
    rd.MultisampleEnable = ext->samples > 1 ? TRUE : FALSE;
    ID3D11RasterizerState* raster_state = NULL;
    ID3D11Device_CreateRasterizerState(c->dev, &rd, &raster_state);

    D3D11_PRIMITIVE_TOPOLOGY topo = D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
    if (topology == 1) topo = D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
    else if (topology == 2) topo = D3D11_PRIMITIVE_TOPOLOGY_LINELIST;
    else if (topology == 3) topo = D3D11_PRIMITIVE_TOPOLOGY_LINESTRIP;
    else if (topology == 4) topo = D3D11_PRIMITIVE_TOPOLOGY_POINTLIST;

    uint32_t slot = c->pipe_count++;
    vx_d3d11_pipe_slot* slotp = &c->pipes[slot];
    memset(slotp, 0, sizeof(*slotp));
    slotp->alive = true;
    slotp->is_compute = false;
    slotp->vs = vs;
    slotp->ps = ps;
    slotp->input_layout = layout;
    slotp->blend_state = blend_state;
    slotp->depth_state = depth_state;
    slotp->raster_state = raster_state;
    slotp->topology = topo;
    if (vs_desc) {
        slotp->vertex_stride = vs_desc->vertex_stride;
        size_t bn = vs_desc->binding_count < 32 ? vs_desc->binding_count : 32;
        slotp->binding_count = bn;
        if (bn > 0 && vs_desc->bindings) memcpy(slotp->bindings, vs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    if (ps_desc && slotp->binding_count == 0) {
        size_t bn = ps_desc->binding_count < 32 ? ps_desc->binding_count : 32;
        slotp->binding_count = bn;
        if (bn > 0 && ps_desc->bindings) memcpy(slotp->bindings, ps_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    return vx_d3d11_pack(slot + 1, 1);
}

static inline uint32_t vx_d3d11_create_compute_pipeline(
    vx_d3d11_ctx* c,
    const char* cs_src, size_t cs_len,
    const vx_gpu_shader_desc* cs_desc
) {
    if (!c || !c->dev || c->pipe_count >= VX_D3D11_MAX_RES) return 0;
    ID3DBlob* cs_blob = vx_d3d11_compile_hlsl(c, cs_src, cs_len, "cs_5_0");
    if (!cs_blob) return 0;

    ID3D11ComputeShader* cs = NULL;
    HRESULT hr = ID3D11Device_CreateComputeShader(c->dev, ID3D10Blob_GetBufferPointer(cs_blob), ID3D10Blob_GetBufferSize(cs_blob), NULL, &cs);
    ID3D10Blob_Release(cs_blob);
    if (FAILED(hr) || !cs) return 0;

    uint32_t slot = c->pipe_count++;
    vx_d3d11_pipe_slot* slotp = &c->pipes[slot];
    memset(slotp, 0, sizeof(*slotp));
    slotp->alive = true;
    slotp->is_compute = true;
    slotp->cs = cs;
    if (cs_desc) {
        size_t bn = cs_desc->binding_count < 32 ? cs_desc->binding_count : 32;
        slotp->binding_count = bn;
        if (bn > 0 && cs_desc->bindings) memcpy(slotp->bindings, cs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    return vx_d3d11_pack(slot + 1, 1);
}

static inline void vx_d3d11_destroy_pipeline(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive) {
        if (c->pipes[slot].vs) ID3D11VertexShader_Release(c->pipes[slot].vs);
        if (c->pipes[slot].ps) ID3D11PixelShader_Release(c->pipes[slot].ps);
        if (c->pipes[slot].cs) ID3D11ComputeShader_Release(c->pipes[slot].cs);
        if (c->pipes[slot].input_layout) ID3D11InputLayout_Release(c->pipes[slot].input_layout);
        if (c->pipes[slot].blend_state) ID3D11BlendState_Release(c->pipes[slot].blend_state);
        if (c->pipes[slot].depth_state) ID3D11DepthStencilState_Release(c->pipes[slot].depth_state);
        if (c->pipes[slot].raster_state) ID3D11RasterizerState_Release(c->pipes[slot].raster_state);
        c->pipes[slot].alive = false;
    }
}

/* ----- Swapchain / Surface ----- */

static inline bool vx_d3d11_rebuild_swap_rtv(vx_d3d11_ctx* c) {
    if (c->swap_rtv) { ID3D11RenderTargetView_Release(c->swap_rtv); c->swap_rtv = NULL; }
    ID3D11Texture2D* back = NULL;
    if (FAILED(IDXGISwapChain_GetBuffer(c->swapchain, 0, &VX_D3D11_IID_ID3D11Texture2D, (void**)&back))) return false;
    HRESULT hr = ID3D11Device_CreateRenderTargetView(c->dev, (ID3D11Resource*)back, NULL, &c->swap_rtv);
    ID3D11Texture2D_Release(back);
    return SUCCEEDED(hr);
}

static inline uint32_t vx_d3d11_create_surface(vx_d3d11_ctx* c, uint32_t kind, size_t win, uint32_t w, uint32_t h, uint32_t present_mode) {
    if (!c || !c->factory || !c->dev) return 0;
    c->swap_w = w > 0 ? w : 800;
    c->swap_h = h > 0 ? h : 600;
    c->present_mode = present_mode;
    c->frame_idx = 0;
    if (kind != 3u || win == 0) return vx_d3d11_pack(1, 1);

    HWND parent = (HWND)(uintptr_t)win;
    HINSTANCE hinst = GetModuleHandleA(NULL);
    const char* cls_name = "VexD3D11SurfaceChildClass";
    WNDCLASSEXA wc;
    memset(&wc, 0, sizeof(wc));
    wc.cbSize = sizeof(wc);
    if (!GetClassInfoExA(hinst, cls_name, &wc)) {
        memset(&wc, 0, sizeof(wc));
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = vx_d3d11_child_wndproc;
        wc.hInstance = hinst;
        wc.lpszClassName = cls_name;
        RegisterClassExA(&wc);
    }
    HWND child = CreateWindowExA(
        0, cls_name, "", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
        0, 0, (int)c->swap_w, (int)c->swap_h,
        parent, NULL, hinst, NULL
    );
    if (!child) return 0;
    c->child_hwnd = child;

    DXGI_SWAP_CHAIN_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.BufferCount = 2;
    sd.BufferDesc.Width = c->swap_w;
    sd.BufferDesc.Height = c->swap_h;
    sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.OutputWindow = child;
    sd.SampleDesc.Count = 1;
    sd.Windowed = TRUE;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    HRESULT hr = IDXGIFactory1_CreateSwapChain(c->factory, (IUnknown*)c->dev, &sd, &c->swapchain);
    if (FAILED(hr)) {
        sd.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
        hr = IDXGIFactory1_CreateSwapChain(c->factory, (IUnknown*)c->dev, &sd, &c->swapchain);
    }
    if (FAILED(hr) || !c->swapchain || !vx_d3d11_rebuild_swap_rtv(c)) {
        vx_d3d11_destroy_surface(c);
        return 0;
    }
    return vx_d3d11_pack(1, 1);
}

static inline bool vx_d3d11_resize_surface(vx_d3d11_ctx* c, uint32_t w, uint32_t h) {
    if (!c) return false;
    if (w == 0 || h == 0) return true;
    c->swap_w = w;
    c->swap_h = h;
    if (c->child_hwnd) MoveWindow(c->child_hwnd, 0, 0, (int)w, (int)h, FALSE);
    if (!c->swapchain) return true;
    ID3D11DeviceContext_OMSetRenderTargets(c->imm, 0, NULL, NULL);
    if (c->swap_rtv) { ID3D11RenderTargetView_Release(c->swap_rtv); c->swap_rtv = NULL; }
    if (FAILED(IDXGISwapChain_ResizeBuffers(c->swapchain, 0, w, h, DXGI_FORMAT_UNKNOWN, 0))) return false;
    return vx_d3d11_rebuild_swap_rtv(c);
}

static inline bool vx_d3d11_present(vx_d3d11_ctx* c) {
    if (!c) return false;
    if (!c->swapchain) return true;
    UINT sync = (c->present_mode == 2u) ? 0u : 1u;
    HRESULT hr = IDXGISwapChain_Present(c->swapchain, sync, 0);
    return SUCCEEDED(hr);
}

/* ----- Submission timeline ----- */

/* Highest finished submission. */
static inline uint64_t vx_d3d11_completed_value(vx_d3d11_ctx* c) {
    if (!c || !c->imm) return 0;
    while (c->completed < c->submitted) {
        BOOL done = FALSE;
        ID3D11Query* q = c->fences[(c->completed + 1) % VX_D3D11_FENCE_RING];
        if (ID3D11DeviceContext_GetData(c->imm, (ID3D11Asynchronous*)q, &done, sizeof(done), 0) != S_OK) break;
        c->completed++;
    }
    return c->completed;
}

/* Returns 0 = done, 1 = timed out (or the device is gone), 2 = never submitted. */
static inline uint32_t vx_d3d11_wait_value(vx_d3d11_ctx* c, uint64_t value, uint64_t timeout_ns) {
    if (!c || value > c->submitted) return 2;
    bool forever = timeout_ns == UINT64_MAX;
    uint64_t timeout_ms = forever ? 0 : timeout_ns / 1000000u + (timeout_ns % 1000000u ? 1u : 0u);
    uint64_t start = GetTickCount64();
    while (vx_d3d11_completed_value(c) < value) {
        if (!forever && GetTickCount64() - start >= timeout_ms) return 1;
        if (FAILED(ID3D11Device_GetDeviceRemovedReason(c->dev))) return 1;
        SwitchToThread();
    }
    return 0;
}

/* ----- Command lists ----- */

static inline vx_d3d11_list_slot* vx_d3d11_list(vx_d3d11_ctx* c, uint32_t cmd) {
    uint32_t idx = cmd & 0xFFu;
    if (!c || idx == 0 || idx > VX_D3D_MAX_LISTS) return NULL;
    vx_d3d11_list_slot* L = &c->lists[idx - 1];
    if (!L->recording || L->gen != (cmd >> 8)) return NULL;
    return L;
}

static inline uint32_t vx_d3d11_cmd_begin(vx_d3d11_ctx* c) {
    if (!c || !c->imm) return 0;
    for (uint32_t i = 0; i < VX_D3D_MAX_LISTS; i++) {
        vx_d3d11_list_slot* L = &c->lists[i];
        if (L->recording) continue;
        L->gen = (L->gen % 0xFFFFFFu) + 1u;
        L->recording = true;
        L->debug_depth = 0;
        c->stencil_ref = 0;
        return (L->gen << 8) | (i + 1);
    }
    return 0;
}

/* ----- Render passes ----- */

static inline void vx_d3d11_unbind_shader_resources(vx_d3d11_ctx* c) {
    ID3D11ShaderResourceView* none[16] = {0};
    ID3D11DeviceContext_VSSetShaderResources(c->imm, 0, 16, none);
    ID3D11DeviceContext_PSSetShaderResources(c->imm, 0, 16, none);
    ID3D11DeviceContext_CSSetShaderResources(c->imm, 0, 16, none);
}

static inline void vx_d3d11_end_render_pass(vx_d3d11_ctx* c);

static inline void vx_d3d11_begin_render_pass(vx_d3d11_ctx* c, const vx_d3d_pass_in* p) {
    if (!c || !c->imm || !p) return;
    if (c->in_pass) vx_d3d11_end_render_pass(c);
    /* A texture sampled by the previous work may be an attachment now. */
    vx_d3d11_unbind_shader_resources(c);

    ID3D11RenderTargetView* rtv = NULL;
    ID3D11DepthStencilView* dsv = NULL;
    uint32_t w = c->swap_w > 0 ? c->swap_w : 16;
    uint32_t h = c->swap_h > 0 ? c->swap_h : 16;

    if (p->color_tex == VX_D3D11_SWAPCHAIN_TEX) {
        rtv = c->swap_rtv;
    } else {
        vx_d3d11_tex_slot* t = vx_d3d11_tex(c, p->color_tex);
        if (t && t->rtv) {
            rtv = t->rtv;
            w = t->width;
            h = t->height;
        }
    }
    vx_d3d11_tex_slot* dt = vx_d3d11_tex(c, p->depth_tex);
    if (dt && dt->dsv) {
        dsv = dt->dsv;
        if (!rtv) { w = dt->width; h = dt->height; }
    }

    ID3D11DeviceContext_OMSetRenderTargets(c->imm, rtv ? 1 : 0, rtv ? &rtv : NULL, dsv);
    if (rtv && p->color_load == 0) {
        float col[4] = { p->r, p->g, p->b, p->a };
        ID3D11DeviceContext_ClearRenderTargetView(c->imm, rtv, col);
    }
    if (dsv) {
        UINT flags = 0;
        if (p->depth_load == 0) flags |= D3D11_CLEAR_DEPTH;
        if (dt->fmt.stencil && p->stencil_load == 0) flags |= D3D11_CLEAR_STENCIL;
        if (flags) ID3D11DeviceContext_ClearDepthStencilView(c->imm, dsv, flags, p->clear_depth, (UINT8)p->clear_stencil);
    }
    c->in_pass = true;
    c->pass_color = p->color_tex;
    c->pass_resolve = p->resolve_tex;

    D3D11_VIEWPORT vp = { 0.0f, 0.0f, (float)w, (float)h, 0.0f, 1.0f };
    D3D11_RECT sc = { 0, 0, (LONG)w, (LONG)h };
    ID3D11DeviceContext_RSSetViewports(c->imm, 1, &vp);
    ID3D11DeviceContext_RSSetScissorRects(c->imm, 1, &sc);
}

/* MSAA resolve at the end of a pass; the target must have the source's format and size. */
static inline void vx_d3d11_resolve(vx_d3d11_ctx* c, uint32_t src_handle, uint32_t dst_handle) {
    vx_d3d11_tex_slot* s = vx_d3d11_tex(c, src_handle);
    if (!s || s->samples <= 1) return;
    if (dst_handle == VX_D3D11_SWAPCHAIN_TEX) {
        if (!c->swapchain || s->fmt.view != DXGI_FORMAT_R8G8B8A8_UNORM || s->width != c->swap_w || s->height != c->swap_h) return;
        ID3D11Texture2D* back = NULL;
        if (FAILED(IDXGISwapChain_GetBuffer(c->swapchain, 0, &VX_D3D11_IID_ID3D11Texture2D, (void**)&back))) return;
        ID3D11DeviceContext_ResolveSubresource(c->imm, (ID3D11Resource*)back, 0, s->res, 0, s->fmt.view);
        ID3D11Texture2D_Release(back);
        return;
    }
    vx_d3d11_tex_slot* d = vx_d3d11_tex(c, dst_handle);
    if (!d || d->samples > 1 || d->fmt_code != s->fmt_code || d->width != s->width || d->height != s->height) return;
    ID3D11DeviceContext_ResolveSubresource(c->imm, d->res, 0, s->res, 0, s->fmt.view);
}

static inline void vx_d3d11_end_render_pass(vx_d3d11_ctx* c) {
    if (!c || !c->imm || !c->in_pass) return;
    ID3D11DeviceContext_OMSetRenderTargets(c->imm, 0, NULL, NULL);
    if (c->pass_resolve != 0) vx_d3d11_resolve(c, c->pass_color, c->pass_resolve);
    c->pass_color = c->pass_resolve = 0;
    c->in_pass = false;
}

static inline void vx_d3d11_set_viewport(vx_d3d11_ctx* c, float x, float y, float w, float h, float min_d, float max_d) {
    if (!c || !c->imm) return;
    D3D11_VIEWPORT vp = { x, y, w, h, min_d, max_d };
    ID3D11DeviceContext_RSSetViewports(c->imm, 1, &vp);
}

static inline void vx_d3d11_set_scissor(vx_d3d11_ctx* c, int32_t x, int32_t y, uint32_t w, uint32_t h) {
    if (!c || !c->imm) return;
    D3D11_RECT sc = { (LONG)x, (LONG)y, (LONG)(x + (int32_t)w), (LONG)(y + (int32_t)h) };
    ID3D11DeviceContext_RSSetScissorRects(c->imm, 1, &sc);
}

/* ----- Pipelines, push constants & draws ----- */

static inline const vx_d3d11_pipe_slot* vx_d3d11_pipe(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->pipe_count || !c->pipes[slot].alive) return NULL;
    return &c->pipes[slot];
}

static inline void vx_d3d11_apply_vertex_buffer(vx_d3d11_ctx* c, uint32_t slot_idx, uint32_t stride) {
    vx_d3d11_buf_slot* b = vx_d3d11_buf(c, c->vertex[slot_idx].buffer);
    if (!b) return;
    UINT offset = (UINT)c->vertex[slot_idx].offset;
    ID3D11DeviceContext_IASetVertexBuffers(c->imm, slot_idx, 1, &b->buf, &stride, &offset);
}

static inline void vx_d3d11_bind_pipeline(vx_d3d11_ctx* c, uint32_t handle) {
    const vx_d3d11_pipe_slot* ps = vx_d3d11_pipe(c, handle);
    if (!ps) return;
    c->bound_pipe = handle;
    if (ps->is_compute) {
        ID3D11DeviceContext_CSSetShader(c->imm, ps->cs, NULL, 0);
    } else {
        for (uint32_t i = 0; i < VX_D3D_VERTEX_SLOTS; i++) vx_d3d11_apply_vertex_buffer(c, i, ps->vertex_stride);
        ID3D11DeviceContext_VSSetShader(c->imm, ps->vs, NULL, 0);
        ID3D11DeviceContext_PSSetShader(c->imm, ps->ps, NULL, 0);
        ID3D11DeviceContext_IASetInputLayout(c->imm, ps->input_layout);
        ID3D11DeviceContext_IASetPrimitiveTopology(c->imm, ps->topology);
        float blend_factor[4] = { 0.0f, 0.0f, 0.0f, 0.0f };
        ID3D11DeviceContext_OMSetBlendState(c->imm, ps->blend_state, blend_factor, 0xFFFFFFFFu);
        ID3D11DeviceContext_OMSetDepthStencilState(c->imm, ps->depth_state, c->stencil_ref);
        ID3D11DeviceContext_RSSetState(c->imm, ps->raster_state);
    }
}

static inline void vx_d3d11_set_stencil_reference(vx_d3d11_ctx* c, uint32_t reference) {
    if (!c || !c->imm) return;
    c->stencil_ref = reference;
    const vx_d3d11_pipe_slot* ps = vx_d3d11_pipe(c, c->bound_pipe);
    if (ps && !ps->is_compute) ID3D11DeviceContext_OMSetDepthStencilState(c->imm, ps->depth_state, reference);
}

/* Binds the stored push constants and the resources they name. */
static inline void vx_d3d11_apply_push(vx_d3d11_ctx* c) {
    if (!c->push_cbuf || c->push_len == 0) return;
    ID3D11DeviceContext_UpdateSubresource(c->imm, (ID3D11Resource*)c->push_cbuf, 0, NULL, c->push, 0, 0);
    ID3D11DeviceContext_VSSetConstantBuffers(c->imm, 0, 1, &c->push_cbuf);
    ID3D11DeviceContext_PSSetConstantBuffers(c->imm, 0, 1, &c->push_cbuf);
    ID3D11DeviceContext_CSSetConstantBuffers(c->imm, 0, 1, &c->push_cbuf);

    const vx_d3d11_pipe_slot* ps = vx_d3d11_pipe(c, c->bound_pipe);
    if (!ps) return;
    for (size_t i = 0; i < ps->binding_count; i++) {
        const vx_gpu_handle_binding* b = &ps->bindings[i];
        if ((size_t)b->offset + 4 > c->push_len) continue;
        uint32_t handle = 0;
        memcpy(&handle, c->push + b->offset, 4);
        if (handle == 0) continue;
        uint32_t rslot = (handle & 0x00FFFFFFu) - 1;
        if (b->kind == VX_GPU_BINDING_TEXTURE) {
            vx_d3d11_tex_slot* t = vx_d3d11_tex(c, handle);
            if (t && t->srv) {
                ID3D11DeviceContext_VSSetShaderResources(c->imm, b->slot, 1, &t->srv);
                ID3D11DeviceContext_PSSetShaderResources(c->imm, b->slot, 1, &t->srv);
                ID3D11DeviceContext_CSSetShaderResources(c->imm, b->slot, 1, &t->srv);
            }
        } else if (b->kind == VX_GPU_BINDING_SAMPLER) {
            if (rslot < c->smp_count && c->samplers[rslot].alive && c->samplers[rslot].smp) {
                ID3D11SamplerState* smp = c->samplers[rslot].smp;
                ID3D11DeviceContext_VSSetSamplers(c->imm, b->slot, 1, &smp);
                ID3D11DeviceContext_PSSetSamplers(c->imm, b->slot, 1, &smp);
                ID3D11DeviceContext_CSSetSamplers(c->imm, b->slot, 1, &smp);
            }
        } else if (b->kind == VX_GPU_BINDING_BUFFER) {
            /* Registers start at u1: u0 belongs to the pixel shader's render target. */
            if (rslot < c->buf_count && c->buffers[rslot].alive && c->buffers[rslot].uav) {
                ID3D11UnorderedAccessView* uav = c->buffers[rslot].uav;
                if (ps->is_compute) {
                    ID3D11DeviceContext_CSSetUnorderedAccessViews(c->imm, b->slot + 1, 1, &uav, NULL);
                } else {
                    ID3D11DeviceContext_OMSetRenderTargetsAndUnorderedAccessViews(c->imm,
                        D3D11_KEEP_RENDER_TARGETS_AND_DEPTH_STENCIL, NULL, NULL, b->slot + 1, 1, &uav, NULL);
                }
            }
        }
    }
}

static inline void vx_d3d11_push_constants(vx_d3d11_ctx* c, const uint8_t* data, size_t len) {
    if (!c || !c->imm || !data || len == 0) return;
    if (len > 256) len = 256;
    memset(c->push, 0, sizeof(c->push));
    memcpy(c->push, data, len);
    c->push_len = (uint32_t)len;
    vx_d3d11_apply_push(c);
}

static inline void vx_d3d11_bind_vertex_buffer(vx_d3d11_ctx* c, uint32_t slot_idx, uint32_t handle, size_t offset) {
    if (!c || !c->imm || slot_idx >= VX_D3D_VERTEX_SLOTS) return;
    c->vertex[slot_idx].buffer = handle;
    c->vertex[slot_idx].offset = offset;
    const vx_d3d11_pipe_slot* ps = vx_d3d11_pipe(c, c->bound_pipe);
    if (ps && !ps->is_compute) vx_d3d11_apply_vertex_buffer(c, slot_idx, ps->vertex_stride);
}

static inline void vx_d3d11_bind_index_buffer(vx_d3d11_ctx* c, uint32_t handle, size_t offset, uint32_t is_u16) {
    vx_d3d11_buf_slot* b = vx_d3d11_buf(c, handle);
    if (!b) return;
    ID3D11DeviceContext_IASetIndexBuffer(c->imm, b->buf, is_u16 ? DXGI_FORMAT_R16_UINT : DXGI_FORMAT_R32_UINT, (UINT)offset);
}

static inline void vx_d3d11_draw(vx_d3d11_ctx* c, uint32_t vc, uint32_t ic, uint32_t fv, uint32_t fi) {
    if (!c || !c->imm) return;
    ID3D11DeviceContext_DrawInstanced(c->imm, vc, ic, fv, fi);
}

static inline void vx_d3d11_draw_indexed(vx_d3d11_ctx* c, uint32_t ic, uint32_t inst, uint32_t fi, int32_t vo, uint32_t finst) {
    if (!c || !c->imm) return;
    ID3D11DeviceContext_DrawIndexedInstanced(c->imm, ic, inst, fi, vo, finst);
}

/* Unbinds CS UAVs so later reads and bindings never hit D3D11 resource hazards. */
static inline void vx_d3d11_unbind_uavs(vx_d3d11_ctx* c) {
    ID3D11UnorderedAccessView* none[8] = {0};
    ID3D11DeviceContext_CSSetUnorderedAccessViews(c->imm, 0, 8, none, NULL);
}

static inline void vx_d3d11_dispatch(vx_d3d11_ctx* c, uint32_t gx, uint32_t gy, uint32_t gz) {
    if (!c || !c->imm) return;
    ID3D11DeviceContext_Dispatch(c->imm, gx, gy, gz);
    vx_d3d11_unbind_uavs(c);
}

/* ----- Indirect draws & dispatch ----- */

/* One API call per record; Direct3D 11 has no GPU-written draw count. */
static inline void vx_d3d11_draw_indirect(vx_d3d11_ctx* c, bool indexed, uint32_t args, size_t offset, uint32_t draw_count, uint32_t stride) {
    vx_d3d11_buf_slot* ab = vx_d3d11_buf(c, args);
    uint32_t record = indexed ? 20u : 16u;
    if (!ab || draw_count == 0 || stride < record || stride % 4 || offset % 4) return;
    if ((uint64_t)offset + (uint64_t)(draw_count - 1) * stride + record > ab->alloc_size) return;
    for (uint32_t i = 0; i < draw_count; i++) {
        UINT at = (UINT)(offset + (size_t)i * stride);
        if (indexed) ID3D11DeviceContext_DrawIndexedInstancedIndirect(c->imm, ab->buf, at);
        else ID3D11DeviceContext_DrawInstancedIndirect(c->imm, ab->buf, at);
    }
}

static inline void vx_d3d11_dispatch_indirect(vx_d3d11_ctx* c, uint32_t args, size_t offset) {
    vx_d3d11_buf_slot* ab = vx_d3d11_buf(c, args);
    if (!ab || offset % 4 || (uint64_t)offset + 12 > ab->alloc_size) return;
    ID3D11DeviceContext_DispatchIndirect(c->imm, ab->buf, (UINT)offset);
    vx_d3d11_unbind_uavs(c);
}

/* ----- Copies ----- */

static inline void vx_d3d11_copy_buffer(vx_d3d11_ctx* c, uint32_t src, size_t src_off, uint32_t dst, size_t dst_off, size_t size) {
    vx_d3d11_buf_slot* s = vx_d3d11_buf(c, src);
    vx_d3d11_buf_slot* d = vx_d3d11_buf(c, dst);
    if (!s || !d || size == 0) return;
    if ((uint64_t)src_off + size > s->alloc_size || (uint64_t)dst_off + size > d->alloc_size) return;
    D3D11_BOX box = { (UINT)src_off, 0, 0, (UINT)(src_off + size), 1, 1 };
    ID3D11Buffer* from = s->buf;
    ID3D11Buffer* tmp = NULL;
    if (s == d) {
        /* A resource cannot be copied into itself: go through a temporary. */
        D3D11_BUFFER_DESC bd;
        memset(&bd, 0, sizeof(bd));
        bd.ByteWidth = (UINT)size;
        bd.Usage = D3D11_USAGE_DEFAULT;
        bd.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        if (FAILED(ID3D11Device_CreateBuffer(c->dev, &bd, NULL, &tmp))) return;
        ID3D11DeviceContext_CopySubresourceRegion(c->imm, (ID3D11Resource*)tmp, 0, 0, 0, 0, (ID3D11Resource*)s->buf, 0, &box);
        from = tmp;
        box.left = 0;
        box.right = (UINT)size;
    }
    ID3D11DeviceContext_CopySubresourceRegion(c->imm, (ID3D11Resource*)d->buf, 0, (UINT)dst_off, 0, 0, (ID3D11Resource*)from, 0, &box);
    if (tmp) ID3D11Buffer_Release(tmp);
}

/* Direct3D 11 has no buffer <-> texture copy: the texels pass through CPU memory, which stalls
 * until the GPU has finished writing the source. */
static inline void vx_d3d11_copy_buffer_to_texture(vx_d3d11_ctx* c, uint32_t buf, size_t offset, uint32_t bytes_per_row,
                                                   uint32_t rows_per_image, uint32_t tex, const vx_d3d_region_in* region) {
    vx_d3d11_buf_slot* b = vx_d3d11_buf(c, buf);
    vx_d3d11_tex_slot* t = vx_d3d11_tex(c, tex);
    if (!b || !t || c->in_pass || t->samples > 1 || t->fmt.depth) return;
    vx_d3d_shape shape = vx_d3d11_shape(t);
    vx_d3d_region r;
    if (!vx_d3d_resolve_region(&shape, region, &r)) return;
    vx_d3d_buf_layout lay;
    if (!vx_d3d_buffer_layout(&t->fmt, &r, bytes_per_row, rows_per_image, &lay)) return;
    if ((uint64_t)offset + lay.total > b->alloc_size) return;
    uint8_t* data = (uint8_t*)malloc((size_t)lay.total);
    if (!data) return;
    if (vx_d3d11_read_buffer(c, buf, offset, data, (size_t)lay.total)) {
        for (uint32_t layer = 0; layer < r.layers; layer++) {
            size_t base = (size_t)((uint64_t)layer * lay.slices * lay.rows_per_image * lay.pitch);
            vx_d3d11_update_region(c, t, &r, r.base_layer + layer, data + base,
                                   (uint32_t)lay.pitch, (uint32_t)(lay.rows_per_image * lay.pitch));
        }
    }
    free(data);
}

static inline void vx_d3d11_copy_texture_to_buffer(vx_d3d11_ctx* c, uint32_t tex, const vx_d3d_region_in* region, uint32_t buf,
                                                   size_t offset, uint32_t bytes_per_row, uint32_t rows_per_image) {
    vx_d3d11_buf_slot* b = vx_d3d11_buf(c, buf);
    vx_d3d11_tex_slot* t = vx_d3d11_tex(c, tex);
    if (!b || !t || c->in_pass || t->samples > 1) return;
    vx_d3d_shape shape = vx_d3d11_shape(t);
    vx_d3d_region r;
    if (!vx_d3d_resolve_region(&shape, region, &r)) return;
    if (t->fmt.depth && !vx_d3d_region_is_full(&r)) return;
    vx_d3d_buf_layout lay;
    if (!vx_d3d_buffer_layout(&t->fmt, &r, bytes_per_row, rows_per_image, &lay)) return;
    if ((uint64_t)offset + lay.total > b->alloc_size) return;

    vx_d3d_buf_layout tight;
    if (!vx_d3d_buffer_layout(&t->fmt, &r, 0, 0, &tight)) return;
    size_t slice_bytes = (size_t)tight.row_bytes * tight.rows;
    uint8_t* data = (uint8_t*)malloc(slice_bytes * tight.slices);
    if (!data) return;
    for (uint32_t layer = 0; layer < r.layers; layer++) {
        if (!vx_d3d11_read_region(c, t, &r, r.base_layer + layer, data, &tight, slice_bytes * tight.slices)) break;
        /* Only the texel rows are written: bytes between rows keep their contents. */
        for (uint32_t z = 0; z < lay.slices; z++) {
            for (uint32_t y = 0; y < lay.rows; y++) {
                uint64_t row = (((uint64_t)layer * lay.slices + z) * lay.rows_per_image + y) * lay.pitch;
                D3D11_BOX box = { (UINT)(offset + row), 0, 0, (UINT)(offset + row + lay.row_bytes), 1, 1 };
                ID3D11DeviceContext_UpdateSubresource(c->imm, (ID3D11Resource*)b->buf, 0, &box,
                                                      data + (size_t)z * slice_bytes + (size_t)y * tight.row_bytes, 0, 0);
            }
        }
    }
    free(data);
}

static inline void vx_d3d11_copy_texture(vx_d3d11_ctx* c, uint32_t src, const vx_d3d_region_in* sr, uint32_t dst, const vx_d3d_region_in* dr) {
    vx_d3d11_tex_slot* s = vx_d3d11_tex(c, src);
    vx_d3d11_tex_slot* d = vx_d3d11_tex(c, dst);
    if (!s || !d || !sr || !dr || c->in_pass) return;
    vx_d3d_shape ss = vx_d3d11_shape(s);
    vx_d3d_shape ds = vx_d3d11_shape(d);
    vx_d3d_region a, b;
    if (!vx_d3d_resolve_region(&ss, sr, &a)) return;
    vx_d3d_region_in dr2 = *dr;
    dr2.width = a.w; dr2.height = a.h; dr2.depth = a.d;
    dr2.layer_count = a.layers;
    if (!vx_d3d_resolve_region(&ds, &dr2, &b)) return;
    if (s->samples != d->samples || !vx_d3d_copy_compatible(s->fmt_code, d->fmt_code)) return;
    bool whole_only = s->fmt.depth || s->samples > 1;
    if (whole_only && (!vx_d3d_region_is_full(&a) || !vx_d3d_region_is_full(&b))) return;
    if (s == d && a.mip == b.mip && a.base_layer < b.base_layer + b.layers && b.base_layer < a.base_layer + a.layers) return;
    D3D11_BOX box = vx_d3d11_region_box(s, &a);
    bool whole = vx_d3d_region_is_full(&a);
    for (uint32_t layer = 0; layer < a.layers; layer++) {
        ID3D11DeviceContext_CopySubresourceRegion(c->imm,
            d->res, vx_d3d11_subresource(d, b.mip, b.base_layer + layer), b.x, b.y, b.z,
            s->res, vx_d3d11_subresource(s, a.mip, a.base_layer + layer), whole ? NULL : &box);
    }
}

/* ----- Blits & mip generation ----- */

static inline bool vx_d3d11_blit_init(vx_d3d11_ctx* c) {
    if (c->blit_raster) return true;
    D3D_SHADER_MACRO macros[2];
    memset(macros, 0, sizeof(macros));
    macros[0].Name = "VX_BLIT_3D";
    macros[0].Definition = "1";
    for (int i = 0; i < 3; i++) {
        ID3DBlob* code = NULL;
        ID3DBlob* errs = NULL;
        HRESULT hr = c->fn_D3DCompile(VX_D3D_BLIT_HLSL, sizeof(VX_D3D_BLIT_HLSL) - 1, "vx_blit.hlsl", i == 2 ? macros : NULL,
                                      NULL, i == 0 ? "vs_main" : "ps_main", i == 0 ? "vs_5_0" : "ps_5_0",
                                      D3DCOMPILE_OPTIMIZATION_LEVEL1, 0, &code, &errs);
        if (errs) ID3D10Blob_Release(errs);
        if (FAILED(hr) || !code) return false;
        if (i == 0) hr = ID3D11Device_CreateVertexShader(c->dev, ID3D10Blob_GetBufferPointer(code), ID3D10Blob_GetBufferSize(code), NULL, &c->blit_vs);
        else hr = ID3D11Device_CreatePixelShader(c->dev, ID3D10Blob_GetBufferPointer(code), ID3D10Blob_GetBufferSize(code), NULL, &c->blit_ps[i - 1]);
        ID3D10Blob_Release(code);
        if (FAILED(hr)) return false;
    }
    D3D11_BUFFER_DESC bd;
    memset(&bd, 0, sizeof(bd));
    bd.ByteWidth = sizeof(vx_d3d_blit_consts);
    bd.Usage = D3D11_USAGE_DEFAULT;
    bd.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
    if (FAILED(ID3D11Device_CreateBuffer(c->dev, &bd, NULL, &c->blit_cbuf))) return false;
    for (int i = 0; i < 2; i++) {
        D3D11_SAMPLER_DESC sd;
        memset(&sd, 0, sizeof(sd));
        sd.Filter = i == 0 ? D3D11_FILTER_MIN_MAG_MIP_LINEAR : D3D11_FILTER_MIN_MAG_MIP_POINT;
        sd.AddressU = sd.AddressV = sd.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
        sd.ComparisonFunc = D3D11_COMPARISON_NEVER;
        sd.MaxLOD = D3D11_FLOAT32_MAX;
        if (FAILED(ID3D11Device_CreateSamplerState(c->dev, &sd, &c->blit_smp[i]))) return false;
    }
    D3D11_RASTERIZER_DESC rd;
    memset(&rd, 0, sizeof(rd));
    rd.FillMode = D3D11_FILL_SOLID;
    rd.CullMode = D3D11_CULL_NONE;
    rd.DepthClipEnable = TRUE;
    return SUCCEEDED(ID3D11Device_CreateRasterizerState(c->dev, &rd, &c->blit_raster));
}

/* Draws region `a` of one source layer into region `b` of one destination layer (volumes: every
 * slice of `b`). */
static inline void vx_d3d11_blit_layer(
    vx_d3d11_ctx* c,
    const vx_d3d11_tex_slot* s, const vx_d3d_region* a, uint32_t src_layer,
    const vx_d3d11_tex_slot* d, const vx_d3d_region* b, uint32_t dst_layer, bool point
) {
    bool volume = s->dim == 1;
    D3D11_SHADER_RESOURCE_VIEW_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.Format = s->fmt.view;
    if (volume) {
        sd.ViewDimension = D3D11_SRV_DIMENSION_TEXTURE3D;
        sd.Texture3D.MostDetailedMip = a->mip;
        sd.Texture3D.MipLevels = 1;
    } else {
        sd.ViewDimension = D3D11_SRV_DIMENSION_TEXTURE2DARRAY;
        sd.Texture2DArray.MostDetailedMip = a->mip;
        sd.Texture2DArray.MipLevels = 1;
        sd.Texture2DArray.FirstArraySlice = src_layer;
        sd.Texture2DArray.ArraySize = 1;
    }
    ID3D11ShaderResourceView* srv = NULL;
    if (FAILED(ID3D11Device_CreateShaderResourceView(c->dev, s->res, &sd, &srv))) return;

    uint32_t slices = d->dim == 1 ? b->d : 1u;
    for (uint32_t z = 0; z < slices; z++) {
        ID3D11RenderTargetView* rtv = vx_d3d11_make_rtv(c, d, b->mip, d->dim == 1 ? b->z + z : dst_layer);
        if (!rtv) break;
        vx_d3d_blit_consts k;
        memset(&k, 0, sizeof(k));
        k.rect[0] = (float)a->x / (float)a->mip_w;
        k.rect[1] = (float)a->y / (float)a->mip_h;
        k.rect[2] = (float)a->w / (float)a->mip_w;
        k.rect[3] = (float)a->h / (float)a->mip_h;
        k.w_coord = ((float)a->z + ((float)z + 0.5f) * (float)a->d / (float)slices) / (float)a->mip_d;
        k.use_point = point ? 1.0f : 0.0f;
        ID3D11DeviceContext_UpdateSubresource(c->imm, (ID3D11Resource*)c->blit_cbuf, 0, NULL, &k, 0, 0);

        vx_d3d11_unbind_shader_resources(c);
        ID3D11DeviceContext_OMSetRenderTargets(c->imm, 1, &rtv, NULL);
        ID3D11DeviceContext_OMSetBlendState(c->imm, NULL, NULL, 0xFFFFFFFFu);
        ID3D11DeviceContext_OMSetDepthStencilState(c->imm, NULL, 0);
        ID3D11DeviceContext_RSSetState(c->imm, c->blit_raster);
        D3D11_VIEWPORT vp = { (float)b->x, (float)b->y, (float)b->w, (float)b->h, 0.0f, 1.0f };
        ID3D11DeviceContext_RSSetViewports(c->imm, 1, &vp);
        ID3D11DeviceContext_IASetInputLayout(c->imm, NULL);
        ID3D11DeviceContext_IASetPrimitiveTopology(c->imm, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ID3D11DeviceContext_VSSetShader(c->imm, c->blit_vs, NULL, 0);
        ID3D11DeviceContext_PSSetShader(c->imm, c->blit_ps[volume], NULL, 0);
        ID3D11DeviceContext_VSSetConstantBuffers(c->imm, 0, 1, &c->blit_cbuf);
        ID3D11DeviceContext_PSSetConstantBuffers(c->imm, 0, 1, &c->blit_cbuf);
        ID3D11DeviceContext_PSSetShaderResources(c->imm, 0, 1, &srv);
        ID3D11DeviceContext_PSSetSamplers(c->imm, 0, 2, c->blit_smp);
        ID3D11DeviceContext_Draw(c->imm, 3, 0);

        vx_d3d11_unbind_shader_resources(c);
        ID3D11DeviceContext_OMSetRenderTargets(c->imm, 0, NULL, NULL);
        ID3D11RenderTargetView_Release(rtv);
    }
    ID3D11ShaderResourceView_Release(srv);
}

/* Puts back the pipeline state a blit replaced. */
static inline void vx_d3d11_after_blit(vx_d3d11_ctx* c) {
    if (c->bound_pipe != 0) vx_d3d11_bind_pipeline(c, c->bound_pipe);
    vx_d3d11_apply_push(c);
}

static inline bool vx_d3d11_blittable(const vx_d3d11_tex_slot* t) {
    return t->samples == 1 && t->fmt.block == 1 && !t->fmt.depth && t->fmt.view != DXGI_FORMAT_R32_UINT;
}

static inline void vx_d3d11_blit_texture(vx_d3d11_ctx* c, uint32_t src, const vx_d3d_region_in* sr,
                                         uint32_t dst, const vx_d3d_region_in* dr, uint32_t filter) {
    vx_d3d11_tex_slot* s = vx_d3d11_tex(c, src);
    vx_d3d11_tex_slot* d = vx_d3d11_tex(c, dst);
    if (!s || !d || c->in_pass) return;
    if (!vx_d3d11_blittable(s) || !vx_d3d11_blittable(d) || !d->rtv || !vx_d3d11_blit_init(c)) return;
    vx_d3d_shape ss = vx_d3d11_shape(s);
    vx_d3d_shape ds = vx_d3d11_shape(d);
    vx_d3d_region a, b;
    if (!vx_d3d_resolve_region(&ss, sr, &a) || !vx_d3d_resolve_region(&ds, dr, &b)) return;
    if (a.layers != b.layers || (s->dim == 1) != (d->dim == 1)) return;
    if (s == d && a.mip == b.mip && a.base_layer < b.base_layer + b.layers && b.base_layer < a.base_layer + a.layers) return;
    for (uint32_t layer = 0; layer < a.layers; layer++) {
        vx_d3d11_blit_layer(c, s, &a, a.base_layer + layer, d, &b, b.base_layer + layer, filter != 0);
    }
    vx_d3d11_after_blit(c);
}

static inline void vx_d3d11_generate_mipmaps(vx_d3d11_ctx* c, uint32_t tex) {
    vx_d3d11_tex_slot* t = vx_d3d11_tex(c, tex);
    if (!t || c->in_pass || t->mips < 2 || !vx_d3d11_blittable(t) || !t->rtv || !vx_d3d11_blit_init(c)) return;
    bool point = (vx_d3d11_format_support(c, t->fmt.view) & D3D11_FORMAT_SUPPORT_SHADER_SAMPLE) == 0;
    vx_d3d_shape shape = vx_d3d11_shape(t);
    for (uint32_t m = 1; m < t->mips; m++) {
        for (uint32_t layer = 0; layer < t->layers; layer++) {
            vx_d3d_region_in from = { m - 1, layer, 1, 0, 0, 0, 0, 0, 0 };
            vx_d3d_region_in to = { m, layer, 1, 0, 0, 0, 0, 0, 0 };
            vx_d3d_region a, b;
            if (!vx_d3d_resolve_region(&shape, &from, &a) || !vx_d3d_resolve_region(&shape, &to, &b)) continue;
            vx_d3d11_blit_layer(c, t, &a, layer, t, &b, layer, point);
        }
    }
    vx_d3d11_after_blit(c);
}

/* ----- Timestamp queries ----- */

static inline vx_d3d11_query_set* vx_d3d11_qs(vx_d3d11_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= VX_D3D_MAX_QUERY_SETS || !c->query_sets[slot].alive) return NULL;
    return &c->query_sets[slot];
}

static inline void vx_d3d11_release_query_set(vx_d3d11_query_set* q) {
    for (uint32_t i = 0; i < q->count; i++) {
        if (q->stamps && q->stamps[i]) ID3D11Query_Release(q->stamps[i]);
        if (q->disjoints && q->disjoints[i]) ID3D11Query_Release(q->disjoints[i]);
    }
    free(q->stamps);
    free(q->disjoints);
    free(q->written);
    memset(q, 0, sizeof(*q));
}

/* Each query has its own disjoint query, which reports the clock frequency of its timestamp. */
static inline uint32_t vx_d3d11_create_query_set(vx_d3d11_ctx* c, uint32_t count) {
    if (!c || !c->dev || count == 0 || count > 4096) return 0;
    for (uint32_t i = 0; i < VX_D3D_MAX_QUERY_SETS; i++) {
        vx_d3d11_query_set* q = &c->query_sets[i];
        if (q->alive) continue;
        q->count = count;
        q->stamps = (ID3D11Query**)calloc(count, sizeof(*q->stamps));
        q->disjoints = (ID3D11Query**)calloc(count, sizeof(*q->disjoints));
        q->written = (bool*)calloc(count, sizeof(*q->written));
        bool ok = q->stamps && q->disjoints && q->written;
        for (uint32_t k = 0; ok && k < count; k++) {
            D3D11_QUERY_DESC qd = { D3D11_QUERY_TIMESTAMP, 0 };
            ok = SUCCEEDED(ID3D11Device_CreateQuery(c->dev, &qd, &q->stamps[k]));
            qd.Query = D3D11_QUERY_TIMESTAMP_DISJOINT;
            ok = ok && SUCCEEDED(ID3D11Device_CreateQuery(c->dev, &qd, &q->disjoints[k]));
        }
        if (!ok) {
            vx_d3d11_release_query_set(q);
            return 0;
        }
        q->alive = true;
        return vx_d3d11_pack(i + 1, 1);
    }
    return 0;
}

static inline void vx_d3d11_destroy_query_set(vx_d3d11_ctx* c, uint32_t handle) {
    vx_d3d11_query_set* q = vx_d3d11_qs(c, handle);
    if (q) vx_d3d11_release_query_set(q);
}

static inline bool vx_d3d11_get_data(vx_d3d11_ctx* c, ID3D11Query* q, void* out, UINT size) {
    for (;;) {
        HRESULT hr = ID3D11DeviceContext_GetData(c->imm, (ID3D11Asynchronous*)q, out, size, 0);
        if (hr == S_OK) return true;
        if (FAILED(hr) || FAILED(ID3D11Device_GetDeviceRemovedReason(c->dev))) return false;
        SwitchToThread();
    }
}

/* Returns 0 = ok, 1 = not available (never written, or the GPU clock was disrupted),
 * 2 = invalid. Values are nanoseconds. */
static inline uint32_t vx_d3d11_read_query_results(vx_d3d11_ctx* c, uint32_t handle, uint32_t first, uint32_t count, uint64_t* out) {
    vx_d3d11_query_set* q = vx_d3d11_qs(c, handle);
    if (!q || !out || count == 0 || first >= q->count || count > q->count - first) return 2;
    for (uint32_t i = 0; i < count; i++) {
        if (!q->written[first + i]) return 1;
        D3D11_QUERY_DATA_TIMESTAMP_DISJOINT disjoint;
        UINT64 ticks = 0;
        if (!vx_d3d11_get_data(c, q->disjoints[first + i], &disjoint, sizeof(disjoint))) return 1;
        if (!vx_d3d11_get_data(c, q->stamps[first + i], &ticks, sizeof(ticks))) return 1;
        if (disjoint.Disjoint || disjoint.Frequency == 0) return 1;
        out[i] = (uint64_t)((double)ticks * (1000000000.0 / (double)disjoint.Frequency));
    }
    return 0;
}

static inline void vx_d3d11_reset_queries(vx_d3d11_ctx* c, uint32_t handle, uint32_t first, uint32_t count) {
    vx_d3d11_query_set* q = vx_d3d11_qs(c, handle);
    if (!q || first >= q->count) return;
    if (count == 0 || count > q->count - first) count = q->count - first;
    for (uint32_t i = first; i < first + count; i++) q->written[i] = false;
}

static inline void vx_d3d11_write_timestamp(vx_d3d11_ctx* c, uint32_t handle, uint32_t index) {
    vx_d3d11_query_set* q = vx_d3d11_qs(c, handle);
    if (!q || index >= q->count) return;
    ID3D11DeviceContext_Begin(c->imm, (ID3D11Asynchronous*)q->disjoints[index]);
    ID3D11DeviceContext_End(c->imm, (ID3D11Asynchronous*)q->stamps[index]);
    ID3D11DeviceContext_End(c->imm, (ID3D11Asynchronous*)q->disjoints[index]);
    q->written[index] = true;
}

/* ----- Debug labels (PIX / RenderDoc) ----- */

static inline bool vx_d3d11_has_debug_labels(const vx_d3d11_ctx* c) { return c && c->annotation; }

static inline void vx_d3d11_push_debug_group(vx_d3d11_ctx* c, uint32_t cmd, const char* label, size_t len) {
    vx_d3d11_list_slot* L = vx_d3d11_list(c, cmd);
    if (!L || !c->annotation) return;
    WCHAR w[256];
    vx_d3d_label(label, len, w, 256);
    ID3DUserDefinedAnnotation_BeginEvent(c->annotation, w);
    L->debug_depth++;
}

static inline void vx_d3d11_pop_debug_group(vx_d3d11_ctx* c, uint32_t cmd) {
    vx_d3d11_list_slot* L = vx_d3d11_list(c, cmd);
    if (!L || !c->annotation || L->debug_depth == 0) return;
    ID3DUserDefinedAnnotation_EndEvent(c->annotation);
    L->debug_depth--;
}

static inline void vx_d3d11_insert_debug_marker(vx_d3d11_ctx* c, uint32_t cmd, const char* label, size_t len) {
    if (!vx_d3d11_list(c, cmd) || !c->annotation) return;
    WCHAR w[256];
    vx_d3d_label(label, len, w, 256);
    ID3DUserDefinedAnnotation_SetMarker(c->annotation, w);
}

/* ----- Closing lists ----- */

/* Closes the list: an open render pass ends and its debug groups are popped. */
static inline void vx_d3d11_close_list(vx_d3d11_ctx* c, uint32_t cmd) {
    vx_d3d11_list_slot* L = vx_d3d11_list(c, cmd);
    if (!L) return;
    if (c->in_pass) vx_d3d11_end_render_pass(c);
    while (L->debug_depth > 0) vx_d3d11_pop_debug_group(c, cmd);
    L->recording = false;
}

/* The commands have already run, so discarding only releases the list. */
static inline void vx_d3d11_cmd_discard(vx_d3d11_ctx* c, uint32_t cmd) {
    vx_d3d11_close_list(c, cmd);
}

/* Returns the batch's submission value; 0 when a list id is not recording (or repeated). */
static inline uint64_t vx_d3d11_cmd_submit(vx_d3d11_ctx* c, const uint32_t* cmds, size_t n, bool wait) {
    if (!c || !cmds || n == 0 || n > VX_D3D_MAX_LISTS) return 0;
    for (size_t i = 0; i < n; i++) {
        if (!vx_d3d11_list(c, cmds[i])) return 0;
        for (size_t j = 0; j < i; j++) if (cmds[j] == cmds[i]) return 0;
    }
    for (size_t i = 0; i < n; i++) vx_d3d11_close_list(c, cmds[i]);
    uint64_t value = c->submitted + 1;
    /* Reusing a fence slot waits for the submission that used it last. */
    if (value > VX_D3D11_FENCE_RING) (void)vx_d3d11_wait_value(c, value - VX_D3D11_FENCE_RING, UINT64_MAX);
    ID3D11DeviceContext_End(c->imm, (ID3D11Asynchronous*)c->fences[value % VX_D3D11_FENCE_RING]);
    ID3D11DeviceContext_Flush(c->imm);
    c->submitted = value;
    if (wait) (void)vx_d3d11_wait_value(c, value, UINT64_MAX);
    return value;
}

#else /* Non-Windows stubs */

typedef struct vx_d3d11_ctx { int dummy; } vx_d3d11_ctx;
static inline vx_d3d11_ctx* vx_d3d11_create(uint32_t p, int32_t a) { (void)p; (void)a; return NULL; }
static inline void vx_d3d11_destroy(vx_d3d11_ctx* c) { (void)c; }
static inline void vx_d3d11_wait_idle(vx_d3d11_ctx* c) { (void)c; }
static inline const char* vx_d3d11_device_name(const vx_d3d11_ctx* c) { (void)c; return ""; }
static inline const char* vx_d3d11_last_error(const vx_d3d11_ctx* c) { (void)c; return ""; }
static inline uint32_t vx_d3d11_swap_w(const vx_d3d11_ctx* c) { (void)c; return 0; }
static inline uint32_t vx_d3d11_swap_h(const vx_d3d11_ctx* c) { (void)c; return 0; }
static inline uint32_t vx_d3d11_create_buffer(vx_d3d11_ctx* c, size_t s, uint32_t u) { (void)c; (void)s; (void)u; return 0; }
static inline void vx_d3d11_destroy_buffer(vx_d3d11_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline bool vx_d3d11_write_buffer(vx_d3d11_ctx* c, uint32_t h, size_t o, const void* d, size_t l) { (void)c; (void)h; (void)o; (void)d; (void)l; return false; }
static inline bool vx_d3d11_read_buffer(vx_d3d11_ctx* c, uint32_t h, size_t o, void* d, size_t l) { (void)c; (void)h; (void)o; (void)d; (void)l; return false; }
static inline uint32_t vx_d3d11_create_texture(vx_d3d11_ctx* c, uint32_t w, uint32_t h, uint32_t n, uint32_t m, uint32_t d, uint32_t f, uint32_t u, uint32_t s) { (void)c; (void)w; (void)h; (void)n; (void)m; (void)d; (void)f; (void)u; (void)s; return 0; }
static inline void vx_d3d11_destroy_texture(vx_d3d11_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline bool vx_d3d11_write_texture(vx_d3d11_ctx* c, uint32_t h, uint32_t m, uint32_t y, const void* d, size_t l) { (void)c; (void)h; (void)m; (void)y; (void)d; (void)l; return false; }
static inline bool vx_d3d11_read_texture(vx_d3d11_ctx* c, uint32_t h, uint32_t m, uint32_t y, void* d, size_t l) { (void)c; (void)h; (void)m; (void)y; (void)d; (void)l; return false; }
static inline uint32_t vx_d3d11_create_sampler(vx_d3d11_ctx* c, uint32_t a, uint32_t b, uint32_t d, uint32_t e) { (void)c; (void)a; (void)b; (void)d; (void)e; return 0; }
static inline void vx_d3d11_destroy_sampler(vx_d3d11_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d11_create_raster_pipeline(vx_d3d11_ctx* c, const char* vs, size_t vl, const char* ps, size_t pl, const vx_gpu_shader_desc* vd, const vx_gpu_shader_desc* pd, uint32_t t, uint32_t cu, uint32_t ff, bool wf, uint32_t bm, bool dt, bool dw, uint32_t dc, const vx_d3d_raster_ext* ext) {
    (void)ext; (void)c; (void)vs; (void)vl; (void)ps; (void)pl; (void)vd; (void)pd; (void)t; (void)cu; (void)ff; (void)wf; (void)bm; (void)dt; (void)dw; (void)dc; return 0;
}
static inline uint32_t vx_d3d11_create_compute_pipeline(vx_d3d11_ctx* c, const char* cs, size_t cl, const vx_gpu_shader_desc* cd) { (void)c; (void)cs; (void)cl; (void)cd; return 0; }
static inline void vx_d3d11_destroy_pipeline(vx_d3d11_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d11_create_surface(vx_d3d11_ctx* c, uint32_t k, size_t w, uint32_t sw, uint32_t sh, uint32_t pm) { (void)c; (void)k; (void)w; (void)sw; (void)sh; (void)pm; return 0; }
static inline bool vx_d3d11_resize_surface(vx_d3d11_ctx* c, uint32_t w, uint32_t h) { (void)c; (void)w; (void)h; return false; }
static inline bool vx_d3d11_present(vx_d3d11_ctx* c) { (void)c; return false; }
static inline void vx_d3d11_destroy_surface(vx_d3d11_ctx* c) { (void)c; }
static inline uint32_t vx_d3d11_max_samples(vx_d3d11_ctx* c) { (void)c; return 1; }
static inline bool vx_d3d11_has_debug_labels(const vx_d3d11_ctx* c) { (void)c; return false; }
static inline bool vx_d3d11_format_supported(vx_d3d11_ctx* c, uint32_t f, uint32_t u, uint32_t s) { (void)c; (void)f; (void)u; (void)s; return false; }
static inline uint64_t vx_d3d11_completed_value(vx_d3d11_ctx* c) { (void)c; return 0; }
static inline uint32_t vx_d3d11_wait_value(vx_d3d11_ctx* c, uint64_t v, uint64_t t) { (void)c; (void)v; (void)t; return 2; }
static inline uint32_t vx_d3d11_create_query_set(vx_d3d11_ctx* c, uint32_t n) { (void)c; (void)n; return 0; }
static inline void vx_d3d11_destroy_query_set(vx_d3d11_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d11_read_query_results(vx_d3d11_ctx* c, uint32_t h, uint32_t f, uint32_t n, uint64_t* o) { (void)c; (void)h; (void)f; (void)n; (void)o; return 2; }
static inline uint32_t vx_d3d11_cmd_begin(vx_d3d11_ctx* c) { (void)c; return 0; }
static inline void vx_d3d11_cmd_discard(vx_d3d11_ctx* c, uint32_t l) { (void)c; (void)l; }
static inline void vx_d3d11_begin_render_pass(vx_d3d11_ctx* c, const vx_d3d_pass_in* p) { (void)c; (void)p; }
static inline void vx_d3d11_end_render_pass(vx_d3d11_ctx* c) { (void)c; }
static inline void vx_d3d11_set_viewport(vx_d3d11_ctx* c, float x, float y, float w, float h, float n, float f) { (void)c; (void)x; (void)y; (void)w; (void)h; (void)n; (void)f; }
static inline void vx_d3d11_set_scissor(vx_d3d11_ctx* c, int32_t x, int32_t y, uint32_t w, uint32_t h) { (void)c; (void)x; (void)y; (void)w; (void)h; }
static inline void vx_d3d11_set_stencil_reference(vx_d3d11_ctx* c, uint32_t r) { (void)c; (void)r; }
static inline void vx_d3d11_bind_pipeline(vx_d3d11_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline void vx_d3d11_push_constants(vx_d3d11_ctx* c, const uint8_t* d, size_t l) { (void)c; (void)d; (void)l; }
static inline void vx_d3d11_bind_vertex_buffer(vx_d3d11_ctx* c, uint32_t s, uint32_t h, size_t o) { (void)c; (void)s; (void)h; (void)o; }
static inline void vx_d3d11_bind_index_buffer(vx_d3d11_ctx* c, uint32_t h, size_t o, uint32_t u) { (void)c; (void)h; (void)o; (void)u; }
static inline void vx_d3d11_draw(vx_d3d11_ctx* c, uint32_t vc, uint32_t ic, uint32_t fv, uint32_t fi) { (void)c; (void)vc; (void)ic; (void)fv; (void)fi; }
static inline void vx_d3d11_draw_indexed(vx_d3d11_ctx* c, uint32_t ic, uint32_t inst, uint32_t fi, int32_t vo, uint32_t finst) { (void)c; (void)ic; (void)inst; (void)fi; (void)vo; (void)finst; }
static inline void vx_d3d11_dispatch(vx_d3d11_ctx* c, uint32_t x, uint32_t y, uint32_t z) { (void)c; (void)x; (void)y; (void)z; }
static inline void vx_d3d11_draw_indirect(vx_d3d11_ctx* c, bool ix, uint32_t a, size_t o, uint32_t n, uint32_t s) { (void)c; (void)ix; (void)a; (void)o; (void)n; (void)s; }
static inline void vx_d3d11_dispatch_indirect(vx_d3d11_ctx* c, uint32_t a, size_t o) { (void)c; (void)a; (void)o; }
static inline void vx_d3d11_copy_buffer(vx_d3d11_ctx* c, uint32_t s, size_t so, uint32_t d, size_t doff, size_t sz) { (void)c; (void)s; (void)so; (void)d; (void)doff; (void)sz; }
static inline void vx_d3d11_copy_buffer_to_texture(vx_d3d11_ctx* c, uint32_t b, size_t o, uint32_t pr, uint32_t ri, uint32_t t, const vx_d3d_region_in* r) { (void)c; (void)b; (void)o; (void)pr; (void)ri; (void)t; (void)r; }
static inline void vx_d3d11_copy_texture_to_buffer(vx_d3d11_ctx* c, uint32_t t, const vx_d3d_region_in* r, uint32_t b, size_t o, uint32_t pr, uint32_t ri) { (void)c; (void)t; (void)r; (void)b; (void)o; (void)pr; (void)ri; }
static inline void vx_d3d11_copy_texture(vx_d3d11_ctx* c, uint32_t s, const vx_d3d_region_in* sr, uint32_t d, const vx_d3d_region_in* dr) { (void)c; (void)s; (void)sr; (void)d; (void)dr; }
static inline void vx_d3d11_blit_texture(vx_d3d11_ctx* c, uint32_t s, const vx_d3d_region_in* sr, uint32_t d, const vx_d3d_region_in* dr, uint32_t f) { (void)c; (void)s; (void)sr; (void)d; (void)dr; (void)f; }
static inline void vx_d3d11_generate_mipmaps(vx_d3d11_ctx* c, uint32_t t) { (void)c; (void)t; }
static inline void vx_d3d11_reset_queries(vx_d3d11_ctx* c, uint32_t h, uint32_t f, uint32_t n) { (void)c; (void)h; (void)f; (void)n; }
static inline void vx_d3d11_write_timestamp(vx_d3d11_ctx* c, uint32_t h, uint32_t i) { (void)c; (void)h; (void)i; }
static inline void vx_d3d11_push_debug_group(vx_d3d11_ctx* c, uint32_t l, const char* s, size_t n) { (void)c; (void)l; (void)s; (void)n; }
static inline void vx_d3d11_pop_debug_group(vx_d3d11_ctx* c, uint32_t l) { (void)c; (void)l; }
static inline void vx_d3d11_insert_debug_marker(vx_d3d11_ctx* c, uint32_t l, const char* s, size_t n) { (void)c; (void)l; (void)s; (void)n; }
static inline uint64_t vx_d3d11_cmd_submit(vx_d3d11_ctx* c, const uint32_t* l, size_t n, bool w) { (void)c; (void)l; (void)n; (void)w; return 0; }

#endif /* _WIN32 */
#endif /* VX_D3D11_H */

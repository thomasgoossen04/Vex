/* vx_d3d12.h: zero-dependency DirectX 12 backend shim for `gpu.backends.d3d12`.
 *
 * Dynamically loads d3d12.dll, dxgi.dll, and d3dcompiler_47.dll at runtime on Windows
 * (no import libraries or Windows SDK required at compile time). Supports rasterization,
 * compute shaders (`cs_5_0`), textures & samplers, depth buffers, offscreen render passes,
 * GPU buffer copies, and Win32 DXGI flip-model swapchains. Compiles as a no-op stub on
 * non-Windows platforms.
 */
#ifndef VX_D3D12_H
#define VX_D3D12_H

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
#include <dxgi1_4.h>
#include <d3d12.h>
#include <d3dcompiler.h>
#endif

#include "vx_d3d_common.h"

#if defined(_WIN32)

static const GUID VX_D3D12_IID_IDXGIFactory4             = { 0x1bc6ea02, 0xef36, 0x464f, { 0xbf, 0x0c, 0x21, 0xca, 0x39, 0xe5, 0x16, 0x8a } };
static const GUID VX_D3D12_IID_IDXGISwapChain3           = { 0x94d99bdb, 0xf1f8, 0x4ab0, { 0xb2, 0x36, 0x7d, 0xa0, 0x17, 0x0e, 0xda, 0xb1 } };
static const GUID VX_D3D12_IID_ID3D12Device              = { 0x189819f1, 0x1db6, 0x4b57, { 0xbe, 0x54, 0x18, 0x21, 0x33, 0x9b, 0x85, 0xf7 } };
static const GUID VX_D3D12_IID_ID3D12CommandQueue        = { 0x0ec870a6, 0x5d7e, 0x4c22, { 0x8c, 0xfc, 0x5b, 0xaa, 0xe0, 0x76, 0x16, 0xed } };
static const GUID VX_D3D12_IID_ID3D12CommandAllocator    = { 0x6102dee4, 0xaf59, 0x4b09, { 0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24 } };
static const GUID VX_D3D12_IID_ID3D12GraphicsCommandList = { 0x5b160d0f, 0xac1b, 0x4185, { 0x8b, 0xa8, 0xb3, 0xae, 0x42, 0xa5, 0xa4, 0x55 } };
static const GUID VX_D3D12_IID_ID3D12Fence               = { 0x0a753dcf, 0xc4d8, 0x4b91, { 0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76 } };
static const GUID VX_D3D12_IID_ID3D12DescriptorHeap      = { 0x8efb471d, 0x616c, 0x4f49, { 0x90, 0xf7, 0x12, 0x7b, 0xb7, 0x63, 0xfa, 0x51 } };
static const GUID VX_D3D12_IID_ID3D12RootSignature       = { 0xc54a6b66, 0x72df, 0x4ee8, { 0x8b, 0xe5, 0xa9, 0x46, 0xa1, 0x42, 0x92, 0x14 } };
static const GUID VX_D3D12_IID_ID3D12PipelineState       = { 0x765a30f3, 0xf624, 0x4c6f, { 0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45 } };
static const GUID VX_D3D12_IID_ID3D12Resource            = { 0x696442be, 0xa72e, 0x4059, { 0xbc, 0x79, 0x5b, 0x5c, 0x98, 0x04, 0x0f, 0xad } };
static const GUID VX_D3D12_IID_ID3D12Device5             = { 0x8b4f173b, 0x2fea, 0x4b80, { 0x8f, 0x58, 0x43, 0x07, 0x19, 0x1a, 0xb9, 0x5d } };
static const GUID VX_D3D12_IID_ID3D12GraphicsCommandList4 = { 0x8754318e, 0xd3a9, 0x4541, { 0x98, 0xcf, 0x64, 0x5b, 0x50, 0xdc, 0x48, 0x74 } };

static const GUID VX_D3D12_IID_ID3D12CommandSignature    = { 0xc36a797c, 0xec80, 0x4f0a, { 0x89, 0x85, 0xa7, 0xb2, 0x47, 0x50, 0x82, 0xd1 } };
static const GUID VX_D3D12_IID_ID3D12QueryHeap           = { 0x0d9658ae, 0xed45, 0x469e, { 0xa6, 0x1d, 0x97, 0x0e, 0xc5, 0x83, 0xca, 0xb4 } };

static const GUID VX_D3D12_CLSID_DxcCompiler             = { 0x73e22d93, 0xe6ce, 0x47f3, { 0xb5, 0xbf, 0xf0, 0x66, 0x4f, 0x39, 0xc1, 0xb0 } };
static const GUID VX_D3D12_IID_IDxcCompiler3             = { 0x228b4687, 0x5a6a, 0x4730, { 0x90, 0x0c, 0x97, 0x02, 0xb2, 0x20, 0x3f, 0x54 } };
static const GUID VX_D3D12_IID_IDxcResult                = { 0x58346cda, 0xdde7, 0x4497, { 0x94, 0x61, 0x6f, 0x87, 0xaf, 0x5e, 0x06, 0x59 } };
static const GUID VX_D3D12_IID_IDxcBlob                  = { 0x8ba5fb08, 0x5195, 0x40e2, { 0xac, 0x58, 0x0d, 0x98, 0x9c, 0x3a, 0x01, 0x02 } };

#define VX_D3D12_MAX_RES            512u
#define VX_D3D12_SWAPCHAIN_TEX_BASE 0x7F000000u
#define VX_D3D12_SWAP_BUFFERS       2u
#define VX_D3D12_TABLE_SLOTS        16u
#define VX_D3D12_TLAS_SLOTS         8u
#define VX_D3D12_PER_DRAW_SRV_UAV   (VX_D3D12_TABLE_SLOTS * 2u + VX_D3D12_TLAS_SLOTS)
#define VX_D3D12_DRAWS_PER_PAGE     128u
#define VX_D3D12_BLIT_RTV           7u
#define VX_D3D12_CPU_SRV_CAP        2048u

/* Pure-C COM vtables for DXC (`dxcompiler.dll`) to compile SM 6.5 DXIL for DXR 1.1 */
typedef struct vx_DxcBuffer {
    const void* Ptr;
    SIZE_T Size;
    UINT Encoding;
} vx_DxcBuffer;

typedef struct vx_IDxcBlob vx_IDxcBlob;
typedef struct vx_IDxcBlobVtbl {
    HRESULT (STDMETHODCALLTYPE *QueryInterface)(vx_IDxcBlob*, REFIID, void**);
    ULONG   (STDMETHODCALLTYPE *AddRef)(vx_IDxcBlob*);
    ULONG   (STDMETHODCALLTYPE *Release)(vx_IDxcBlob*);
    void*   (STDMETHODCALLTYPE *GetBufferPointer)(vx_IDxcBlob*);
    SIZE_T  (STDMETHODCALLTYPE *GetBufferSize)(vx_IDxcBlob*);
} vx_IDxcBlobVtbl;
struct vx_IDxcBlob { const vx_IDxcBlobVtbl* lpVtbl; };

typedef struct vx_IDxcResult vx_IDxcResult;
typedef struct vx_IDxcResultVtbl {
    HRESULT (STDMETHODCALLTYPE *QueryInterface)(vx_IDxcResult*, REFIID, void**);
    ULONG   (STDMETHODCALLTYPE *AddRef)(vx_IDxcResult*);
    ULONG   (STDMETHODCALLTYPE *Release)(vx_IDxcResult*);
    HRESULT (STDMETHODCALLTYPE *GetStatus)(vx_IDxcResult*, HRESULT*);
    HRESULT (STDMETHODCALLTYPE *GetResult)(vx_IDxcResult*, vx_IDxcBlob**);
    HRESULT (STDMETHODCALLTYPE *GetErrorBuffer)(vx_IDxcResult*, vx_IDxcBlob**);
    BOOL    (STDMETHODCALLTYPE *HasOutput)(vx_IDxcResult*, UINT32);
    HRESULT (STDMETHODCALLTYPE *GetOutput)(vx_IDxcResult*, UINT32, REFIID, void**, vx_IDxcBlob**);
} vx_IDxcResultVtbl;
struct vx_IDxcResult { const vx_IDxcResultVtbl* lpVtbl; };

typedef struct vx_IDxcCompiler3 vx_IDxcCompiler3;
typedef struct vx_IDxcCompiler3Vtbl {
    HRESULT (STDMETHODCALLTYPE *QueryInterface)(vx_IDxcCompiler3*, REFIID, void**);
    ULONG   (STDMETHODCALLTYPE *AddRef)(vx_IDxcCompiler3*);
    ULONG   (STDMETHODCALLTYPE *Release)(vx_IDxcCompiler3*);
    HRESULT (STDMETHODCALLTYPE *Compile)(vx_IDxcCompiler3*, const vx_DxcBuffer*, const WCHAR**, UINT32, void*, REFIID, void**);
} vx_IDxcCompiler3Vtbl;
struct vx_IDxcCompiler3 { const vx_IDxcCompiler3Vtbl* lpVtbl; };

typedef HRESULT (WINAPI *vx_pfn_DxcCreateInstance)(REFCLSID, REFIID, void**);

typedef struct vx_d3d12_bytecode {
    const void* data;
    size_t size;
    ID3DBlob* fxc_blob;
    vx_IDxcBlob* dxc_blob;
} vx_d3d12_bytecode;

typedef struct vx_d3d12_rt_inst_in {
    const float* transform;
    uint32_t custom_index;
    uint8_t mask;
    uint32_t sbt_offset;
    uint32_t blas_handle;
} vx_d3d12_rt_inst_in;

typedef HRESULT (WINAPI *vx_pfn_D3D12CreateDevice)(IUnknown*, D3D_FEATURE_LEVEL, REFIID, void**);
typedef HRESULT (WINAPI *vx_pfn_D3D12SerializeRootSignature)(const D3D12_ROOT_SIGNATURE_DESC*, D3D_ROOT_SIGNATURE_VERSION, ID3DBlob**, ID3DBlob**);
typedef HRESULT (WINAPI *vx_pfn_CreateDXGIFactory1_12)(REFIID, void**);
typedef HRESULT (WINAPI *vx_pfn_D3DCompile_12)(
    LPCVOID, SIZE_T, LPCSTR, const D3D_SHADER_MACRO*, ID3DInclude*,
    LPCSTR, LPCSTR, UINT, UINT, ID3DBlob**, ID3DBlob**
);

typedef struct vx_d3d12_buf_slot {
    bool alive;
    ID3D12Resource* res;
    size_t size;
    size_t alloc_size;
    uint32_t uav_cpu_idx;
} vx_d3d12_buf_slot;

typedef struct vx_d3d12_tex_slot {
    bool alive;
    ID3D12Resource* res;
    /* The state the texture is in between commands. Every command that needs another one
     * transitions back afterwards, so command lists can be submitted in any order. */
    D3D12_RESOURCE_STATES resting;
    vx_d3d_format fmt;
    uint32_t fmt_code;
    uint32_t width;
    uint32_t height;
    uint32_t depth;
    uint32_t layers;
    uint32_t mips;
    uint32_t samples;
    uint32_t dim; /* 0 = 2D, 1 = 3D, 2 = cube, 3 = 2D array */
    uint32_t rtv_idx;
    uint32_t dsv_idx;
    uint32_t srv_cpu_idx;
} vx_d3d12_tex_slot;

typedef struct vx_d3d12_smp_slot {
    bool alive;
    uint32_t smp_cpu_idx;
} vx_d3d12_smp_slot;

typedef struct vx_d3d12_pipe_slot {
    bool alive;
    bool is_compute;
    ID3D12PipelineState* pso;
    D3D12_PRIMITIVE_TOPOLOGY topology;
    uint32_t vertex_stride;
    vx_gpu_handle_binding bindings[32];
    size_t binding_count;
} vx_d3d12_pipe_slot;

typedef struct vx_d3d12_blas_slot {
    bool alive;
    ID3D12Resource* result_buf;
    ID3D12Resource* scratch_buf;
    uint32_t vert_buf_handle;
    uint32_t vert_stride;
    uint32_t vert_count;
    uint32_t idx_buf_handle;
    uint32_t idx_count;
    bool opaque;
} vx_d3d12_blas_slot;

typedef struct vx_d3d12_tlas_slot {
    bool alive;
    ID3D12Resource* result_buf;
    ID3D12Resource* scratch_buf;
    uint32_t max_instances;
    uint32_t srv_cpu_idx;
} vx_d3d12_tlas_slot;

/* Per-draw memory of a command list: a push-constant slot and shader-visible descriptor tables
 * for each of VX_D3D12_DRAWS_PER_PAGE draws. A list allocates pages as it needs them. */
typedef struct vx_d3d12_page {
    ID3D12Resource* upload;
    uint8_t* mapped;
    ID3D12DescriptorHeap* srv_heap;
    ID3D12DescriptorHeap* smp_heap;
} vx_d3d12_page;

/* A query reset or write, applied to the query set when its list is submitted. */
typedef struct vx_d3d12_query_op {
    uint32_t set;
    uint32_t first;
    uint32_t count;
    bool write;
} vx_d3d12_query_op;

typedef struct vx_d3d12_cmdlist {
    ID3D12CommandAllocator* alloc;
    ID3D12GraphicsCommandList* cl;
    ID3D12GraphicsCommandList4* cl4;
    uint32_t state; /* 0 = free, 1 = recording, 2 = in flight */
    uint32_t gen;
    uint64_t value; /* submission value while in flight */

    vx_d3d12_page* pages;
    uint32_t page_count;
    uint32_t draw_cursor;
    uint32_t heap_page; /* page whose descriptor heaps are set */

    ID3D12Resource** temps; /* released once the GPU is done with the list */
    uint32_t temp_count;
    uint32_t temp_cap;
    vx_d3d12_query_op* qops;
    uint32_t qop_count;
    uint32_t qop_cap;

    /* Buffer states in this list. Buffers are in COMMON (0) between lists. */
    D3D12_RESOURCE_STATES buf_state[VX_D3D12_MAX_RES];
    uint16_t touched[VX_D3D12_MAX_RES];
    bool is_touched[VX_D3D12_MAX_RES];
    uint32_t touched_count;

    uint32_t bound_pipe;
    vx_d3d_vertex_binding vertex[VX_D3D_VERTEX_SLOTS];
    uint8_t push[256];
    uint32_t push_len;

    bool in_pass;
    uint32_t pass_color;
    uint32_t pass_resolve;
    uint32_t pass_depth;
    uint32_t debug_depth;
} vx_d3d12_cmdlist;

typedef struct vx_d3d12_query_set {
    bool alive;
    uint32_t count;
    ID3D12QueryHeap* heap;
    ID3D12Resource* readback;
    const uint64_t* mapped;
    uint64_t* values; /* submission that last wrote each query; 0 = never */
} vx_d3d12_query_set;

typedef struct vx_d3d12_cmd_sig {
    uint32_t kind; /* 0 = draw, 1 = indexed draw, 2 = dispatch */
    uint32_t stride;
    ID3D12CommandSignature* sig;
} vx_d3d12_cmd_sig;

typedef struct vx_d3d12_blit_pso {
    DXGI_FORMAT format;
    bool volume;
    ID3D12PipelineState* pso;
} vx_d3d12_blit_pso;

typedef struct vx_d3d12_ctx {
    HMODULE d3d12_lib;
    HMODULE dxgi_lib;
    HMODULE d3dcomp_lib;
    HMODULE dxil_lib;
    HMODULE dxc_lib;
    vx_pfn_D3D12CreateDevice fn_D3D12CreateDevice;
    vx_pfn_D3D12SerializeRootSignature fn_D3D12SerializeRootSignature;
    vx_pfn_CreateDXGIFactory1_12 fn_CreateDXGIFactory1;
    vx_pfn_D3DCompile_12 fn_D3DCompile;
    vx_IDxcCompiler3* dxc_compiler;
    bool has_dxc;
    bool has_ray_query;

    IDXGIFactory4* factory;
    ID3D12Device* dev;
    ID3D12Device5* dev5;
    ID3D12CommandQueue* queue;
    ID3D12CommandAllocator* imm_alloc;
    ID3D12GraphicsCommandList* imm_list;
    ID3D12Fence* fence; /* wait_idle */
    HANDLE fence_event;
    uint64_t fence_value;

    /* Submission timeline: signaled with the value of each submission. */
    ID3D12Fence* sub_fence;
    HANDLE sub_event;
    uint64_t submitted;

    vx_d3d12_cmdlist* lists[VX_D3D_MAX_LISTS];

    ID3D12RootSignature* root_sig;

    /* Descriptor heaps (CPU side; shader-visible ones belong to command list pages) */
    ID3D12DescriptorHeap* rtv_heap;
    ID3D12DescriptorHeap* dsv_heap;
    ID3D12DescriptorHeap* cpu_srv_uav_heap;
    ID3D12DescriptorHeap* cpu_smp_heap;
    UINT rtv_inc;
    UINT dsv_inc;
    UINT srv_inc;
    UINT smp_inc;
    uint32_t next_rtv;
    uint32_t next_dsv;
    uint32_t next_cpu_srv;
    uint32_t next_cpu_smp;
    uint32_t null_srv_idx;
    uint32_t null_uav_idx;
    uint32_t null_tlas_idx;
    uint32_t null_smp_idx;

    /* Blits (created on first use) */
    ID3D12RootSignature* blit_root_sig;
    ID3DBlob* blit_vs;
    ID3DBlob* blit_ps[2]; /* [volume] */
    vx_d3d12_blit_pso blit_psos[64];
    uint32_t blit_pso_count;

    vx_d3d12_cmd_sig cmd_sigs[32];
    uint32_t cmd_sig_count;

    vx_d3d12_query_set query_sets[VX_D3D_MAX_QUERY_SETS];
    uint64_t timestamp_frequency;

    /* Swapchain */
    HWND child_hwnd;
    IDXGISwapChain3* swapchain;
    ID3D12Resource* swap_res[VX_D3D12_SWAP_BUFFERS];
    uint32_t swap_w;
    uint32_t swap_h;
    uint32_t present_mode;

    char device_name[256];
    char last_error[512];

    vx_d3d12_buf_slot buffers[VX_D3D12_MAX_RES];
    uint32_t buf_count;
    vx_d3d12_tex_slot textures[VX_D3D12_MAX_RES];
    uint32_t tex_count;
    vx_d3d12_smp_slot samplers[VX_D3D12_MAX_RES];
    uint32_t smp_count;
    vx_d3d12_pipe_slot pipes[VX_D3D12_MAX_RES];
    uint32_t pipe_count;
    vx_d3d12_blas_slot blases[VX_D3D12_MAX_RES];
    uint32_t blas_count;
    vx_d3d12_tlas_slot tlases[VX_D3D12_MAX_RES];
    uint32_t tlas_count;
} vx_d3d12_ctx;

static LRESULT CALLBACK vx_d3d12_child_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_NCHITTEST) return HTTRANSPARENT;
    if (msg == WM_ERASEBKGND) return 1;
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static inline uint32_t vx_d3d12_pack(uint32_t idx1, uint32_t gen) {
    return ((gen & 0xFFu) << 24) | (idx1 & 0x00FFFFFFu);
}

static inline D3D12_CPU_DESCRIPTOR_HANDLE vx_d3d12_cpu_handle(ID3D12DescriptorHeap* heap, UINT inc, uint32_t idx) {
    D3D12_CPU_DESCRIPTOR_HANDLE h = ID3D12DescriptorHeap_GetCPUDescriptorHandleForHeapStart(heap);
    h.ptr += (SIZE_T)idx * (SIZE_T)inc;
    return h;
}

static inline D3D12_GPU_DESCRIPTOR_HANDLE vx_d3d12_gpu_handle(ID3D12DescriptorHeap* heap, UINT inc, uint32_t idx) {
    D3D12_GPU_DESCRIPTOR_HANDLE h = ID3D12DescriptorHeap_GetGPUDescriptorHandleForHeapStart(heap);
    h.ptr += (UINT64)idx * (UINT64)inc;
    return h;
}

static inline void vx_d3d12_wait_idle(vx_d3d12_ctx* c) {
    if (!c || !c->queue || !c->fence) return;
    c->fence_value++;
    ID3D12CommandQueue_Signal(c->queue, c->fence, c->fence_value);
    if (ID3D12Fence_GetCompletedValue(c->fence) < c->fence_value) {
        ID3D12Fence_SetEventOnCompletion(c->fence, c->fence_value, c->fence_event);
        WaitForSingleObject(c->fence_event, INFINITE);
    }
}

/* One transition of `sub` (or all subresources); does nothing when the states match. */
static inline void vx_d3d12_barrier_sub(ID3D12GraphicsCommandList* cl, ID3D12Resource* res, UINT sub,
                                        D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after) {
    if (!cl || !res || before == after) return;
    D3D12_RESOURCE_BARRIER b;
    memset(&b, 0, sizeof(b));
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    b.Transition.pResource = res;
    b.Transition.StateBefore = before;
    b.Transition.StateAfter = after;
    b.Transition.Subresource = sub;
    ID3D12GraphicsCommandList_ResourceBarrier(cl, 1, &b);
}

static inline void vx_d3d12_barrier_all(ID3D12GraphicsCommandList* cl, ID3D12Resource* res,
                                        D3D12_RESOURCE_STATES before, D3D12_RESOURCE_STATES after) {
    vx_d3d12_barrier_sub(cl, res, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, before, after);
}

static inline void vx_d3d12_uav_barrier(ID3D12GraphicsCommandList* cl, ID3D12Resource* res) {
    D3D12_RESOURCE_BARRIER b;
    memset(&b, 0, sizeof(b));
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_UAV;
    b.UAV.pResource = res;
    ID3D12GraphicsCommandList_ResourceBarrier(cl, 1, &b);
}


static inline void vx_d3d12_wide_to_utf8(const WCHAR* src, char* dst, size_t dst_cap) {
    if (!src || !dst || dst_cap == 0) return;
    int n = WideCharToMultiByte(CP_UTF8, 0, src, -1, dst, (int)dst_cap, NULL, NULL);
    if (n <= 0) dst[0] = '\0';
}

static inline ID3D12Resource* vx_d3d12_alloc_buf_res(vx_d3d12_ctx* c, size_t bytes, D3D12_HEAP_TYPE heap_ty, D3D12_RESOURCE_FLAGS flags, D3D12_RESOURCE_STATES init_state) {
    D3D12_HEAP_PROPERTIES hp;
    memset(&hp, 0, sizeof(hp));
    hp.Type = heap_ty;
    D3D12_RESOURCE_DESC rd;
    memset(&rd, 0, sizeof(rd));
    rd.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    rd.Width = (UINT64)(bytes > 0 ? bytes : 16);
    rd.Height = 1;
    rd.DepthOrArraySize = 1;
    rd.MipLevels = 1;
    rd.Format = DXGI_FORMAT_UNKNOWN;
    rd.SampleDesc.Count = 1;
    rd.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    rd.Flags = flags;
    ID3D12Resource* res = NULL;
    if (FAILED(ID3D12Device_CreateCommittedResource(c->dev, &hp, D3D12_HEAP_FLAG_NONE, &rd, init_state, NULL, &VX_D3D12_IID_ID3D12Resource, (void**)&res))) {
        return NULL;
    }
    return res;
}

static inline void vx_d3d12_try_load_dxc(vx_d3d12_ctx* c) {
    /* Try standard DLL search path first, then known Windows system/driver DXC locations. */
    const char* dirs[4];
    int dir_n = 0;
    const char* env_dir = getenv("VEX_DXC_DIR");
    if (env_dir && env_dir[0]) dirs[dir_n++] = env_dir;
    dirs[dir_n++] = "";
    dirs[dir_n++] = "C:\\Windows\\System32\\Microsoft-Edge-WebView\\";
    dirs[dir_n++] = "C:\\Program Files\\NVIDIA Corporation\\NVIDIA App\\CEF\\";

    for (int i = 0; i < dir_n; i++) {
        char p_dxil[512];
        char p_dxc[512];
        if (dirs[i][0] == '\0') {
            snprintf(p_dxil, sizeof(p_dxil), "dxil.dll");
            snprintf(p_dxc, sizeof(p_dxc), "dxcompiler.dll");
        } else {
            size_t dl = strlen(dirs[i]);
            bool slash = (dl > 0 && (dirs[i][dl - 1] == '\\' || dirs[i][dl - 1] == '/'));
            snprintf(p_dxil, sizeof(p_dxil), "%s%sdxil.dll", dirs[i], slash ? "" : "\\");
            snprintf(p_dxc, sizeof(p_dxc), "%s%sdxcompiler.dll", dirs[i], slash ? "" : "\\");
        }
        HMODULE h_dxil = LoadLibraryA(p_dxil);
        HMODULE h_dxc = LoadLibraryA(p_dxc);
        if (h_dxc) {
            FARPROC fp = GetProcAddress(h_dxc, "DxcCreateInstance");
            if (fp) {
                vx_pfn_DxcCreateInstance fn_create = NULL;
                memcpy(&fn_create, &fp, sizeof(fp));
                vx_IDxcCompiler3* comp = NULL;
                if (SUCCEEDED(fn_create(&VX_D3D12_CLSID_DxcCompiler, &VX_D3D12_IID_IDxcCompiler3, (void**)&comp)) && comp) {
                    c->dxil_lib = h_dxil;
                    c->dxc_lib = h_dxc;
                    c->dxc_compiler = comp;
                    c->has_dxc = true;
                    return;
                }
            }
            FreeLibrary(h_dxc);
        }
        if (h_dxil) FreeLibrary(h_dxil);
    }
}

static inline void vx_d3d12_destroy(vx_d3d12_ctx* c);
static inline void vx_d3d12_free_list(vx_d3d12_cmdlist* L);
static inline void vx_d3d12_release_query_set(vx_d3d12_query_set* q);

static inline vx_d3d12_ctx* vx_d3d12_create(uint32_t power_pref, int32_t adapter_index) {
    vx_d3d12_ctx* c = (vx_d3d12_ctx*)calloc(1, sizeof(vx_d3d12_ctx));
    if (!c) return NULL;

    c->d3d12_lib = LoadLibraryA("d3d12.dll");
    c->dxgi_lib = LoadLibraryA("dxgi.dll");
    c->d3dcomp_lib = LoadLibraryA("d3dcompiler_47.dll");
    if (!c->d3d12_lib || !c->dxgi_lib || !c->d3dcomp_lib) {
        vx_d3d12_destroy(c);
        return NULL;
    }

    FARPROC p1 = GetProcAddress(c->d3d12_lib, "D3D12CreateDevice");
    FARPROC p2 = GetProcAddress(c->d3d12_lib, "D3D12SerializeRootSignature");
    FARPROC p3 = GetProcAddress(c->dxgi_lib, "CreateDXGIFactory1");
    FARPROC p4 = GetProcAddress(c->d3dcomp_lib, "D3DCompile");
    if (!p1 || !p2 || !p3 || !p4) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    memcpy(&c->fn_D3D12CreateDevice, &p1, sizeof(p1));
    memcpy(&c->fn_D3D12SerializeRootSignature, &p2, sizeof(p2));
    memcpy(&c->fn_CreateDXGIFactory1, &p3, sizeof(p3));
    memcpy(&c->fn_D3DCompile, &p4, sizeof(p4));

    if (FAILED(c->fn_CreateDXGIFactory1(&VX_D3D12_IID_IDXGIFactory4, (void**)&c->factory))) {
        vx_d3d12_destroy(c);
        return NULL;
    }

    IDXGIAdapter1* chosen = NULL;
    SIZE_T best_score = 0;
    bool have_best = false;
    for (UINT i = 0; i < 16; i++) {
        IDXGIAdapter1* ad = NULL;
        if (IDXGIFactory4_EnumAdapters1(c->factory, i, &ad) == DXGI_ERROR_NOT_FOUND) break;
        if (!ad) break;
        DXGI_ADAPTER_DESC1 desc;
        memset(&desc, 0, sizeof(desc));
        IDXGIAdapter1_GetDesc1(ad, &desc);
        if (adapter_index >= 0) {
            if ((int32_t)i == adapter_index) { chosen = ad; break; }
            IDXGIAdapter1_Release(ad);
            continue;
        }
        bool is_sw = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0;
        SIZE_T score = is_sw ? 0 : desc.DedicatedVideoMemory;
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

    HRESULT hr = E_FAIL;
    if (chosen) {
        DXGI_ADAPTER_DESC1 desc;
        memset(&desc, 0, sizeof(desc));
        IDXGIAdapter1_GetDesc1(chosen, &desc);
        vx_d3d12_wide_to_utf8(desc.Description, c->device_name, sizeof(c->device_name));
        hr = c->fn_D3D12CreateDevice((IUnknown*)chosen, D3D_FEATURE_LEVEL_11_0, &VX_D3D12_IID_ID3D12Device, (void**)&c->dev);
        IDXGIAdapter1_Release(chosen);
    }
    if (FAILED(hr)) {
        hr = c->fn_D3D12CreateDevice(NULL, D3D_FEATURE_LEVEL_11_0, &VX_D3D12_IID_ID3D12Device, (void**)&c->dev);
    }
    if (FAILED(hr) || !c->dev) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    if (c->device_name[0] == '\0') snprintf(c->device_name, sizeof(c->device_name), "DirectX 12 GPU");

    D3D12_COMMAND_QUEUE_DESC qd;
    memset(&qd, 0, sizeof(qd));
    qd.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    if (FAILED(ID3D12Device_CreateCommandQueue(c->dev, &qd, &VX_D3D12_IID_ID3D12CommandQueue, (void**)&c->queue))) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    if (FAILED(ID3D12Device_CreateCommandAllocator(c->dev, D3D12_COMMAND_LIST_TYPE_DIRECT, &VX_D3D12_IID_ID3D12CommandAllocator, (void**)&c->imm_alloc)) ||
        FAILED(ID3D12Device_CreateCommandList(c->dev, 0, D3D12_COMMAND_LIST_TYPE_DIRECT, c->imm_alloc, NULL, &VX_D3D12_IID_ID3D12GraphicsCommandList, (void**)&c->imm_list))) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    ID3D12GraphicsCommandList_Close(c->imm_list);

    /* Probe DXR 1.1 hardware raytracing + DXC compiler */
    vx_d3d12_try_load_dxc(c);
    ID3D12Device_QueryInterface(c->dev, &VX_D3D12_IID_ID3D12Device5, (void**)&c->dev5);
    ID3D12GraphicsCommandList4* probe4 = NULL;
    ID3D12GraphicsCommandList_QueryInterface(c->imm_list, &VX_D3D12_IID_ID3D12GraphicsCommandList4, (void**)&probe4);
    if (c->dev5 && probe4 && c->has_dxc) {
        D3D12_FEATURE_DATA_D3D12_OPTIONS5 opt5;
        memset(&opt5, 0, sizeof(opt5));
        if (SUCCEEDED(ID3D12Device_CheckFeatureSupport(c->dev, D3D12_FEATURE_D3D12_OPTIONS5, &opt5, sizeof(opt5)))) {
            if (opt5.RaytracingTier >= D3D12_RAYTRACING_TIER_1_1) {
                c->has_ray_query = true;
            }
        }
    }

    if (FAILED(ID3D12Device_CreateFence(c->dev, 0, D3D12_FENCE_FLAG_NONE, &VX_D3D12_IID_ID3D12Fence, (void**)&c->fence))) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    c->fence_event = CreateEventA(NULL, FALSE, FALSE, NULL);
    if (!c->fence_event) {
        vx_d3d12_destroy(c);
        return NULL;
    }

    if (probe4) ID3D12GraphicsCommandList4_Release(probe4);

    if (FAILED(ID3D12Device_CreateFence(c->dev, 0, D3D12_FENCE_FLAG_NONE, &VX_D3D12_IID_ID3D12Fence, (void**)&c->sub_fence))) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    c->sub_event = CreateEventA(NULL, FALSE, FALSE, NULL);
    if (!c->sub_event) {
        vx_d3d12_destroy(c);
        return NULL;
    }
    UINT64 frequency = 0;
    if (SUCCEEDED(ID3D12CommandQueue_GetTimestampFrequency(c->queue, &frequency))) c->timestamp_frequency = frequency;

    /* Descriptor heaps */
    D3D12_DESCRIPTOR_HEAP_DESC hd;
    memset(&hd, 0, sizeof(hd));
    hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV;
    hd.NumDescriptors = 512;
    if (FAILED(ID3D12Device_CreateDescriptorHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12DescriptorHeap, (void**)&c->rtv_heap))) { vx_d3d12_destroy(c); return NULL; }
    hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV;
    hd.NumDescriptors = 128;
    if (FAILED(ID3D12Device_CreateDescriptorHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12DescriptorHeap, (void**)&c->dsv_heap))) { vx_d3d12_destroy(c); return NULL; }
    hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
    hd.NumDescriptors = VX_D3D12_CPU_SRV_CAP;
    hd.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_NONE;
    if (FAILED(ID3D12Device_CreateDescriptorHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12DescriptorHeap, (void**)&c->cpu_srv_uav_heap))) { vx_d3d12_destroy(c); return NULL; }
    hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER;
    hd.NumDescriptors = 512;
    hd.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_NONE;
    if (FAILED(ID3D12Device_CreateDescriptorHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12DescriptorHeap, (void**)&c->cpu_smp_heap))) { vx_d3d12_destroy(c); return NULL; }

    c->rtv_inc = ID3D12Device_GetDescriptorHandleIncrementSize(c->dev, D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
    c->dsv_inc = ID3D12Device_GetDescriptorHandleIncrementSize(c->dev, D3D12_DESCRIPTOR_HEAP_TYPE_DSV);
    c->srv_inc = ID3D12Device_GetDescriptorHandleIncrementSize(c->dev, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    c->smp_inc = ID3D12Device_GetDescriptorHandleIncrementSize(c->dev, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
    c->next_rtv = 8; /* slots 0..7 reserved for swapchain */
    c->next_dsv = 0;

    /* Populate null descriptors at indices 0, 1, 2 (SRV, UAV, TLAS) and 0 (Sampler) */
    c->null_srv_idx = 0;
    c->null_uav_idx = 1;
    c->null_tlas_idx = 0;
    c->next_cpu_srv = 2;
    D3D12_SHADER_RESOURCE_VIEW_DESC nsrv;
    memset(&nsrv, 0, sizeof(nsrv));
    nsrv.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    nsrv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    nsrv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    nsrv.Texture2D.MipLevels = 1;
    ID3D12Device_CreateShaderResourceView(c->dev, NULL, &nsrv, vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, c->null_srv_idx));

    D3D12_UNORDERED_ACCESS_VIEW_DESC nuav;
    memset(&nuav, 0, sizeof(nuav));
    nuav.Format = DXGI_FORMAT_R32_TYPELESS;
    nuav.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    nuav.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    ID3D12Device_CreateUnorderedAccessView(c->dev, NULL, NULL, &nuav, vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, c->null_uav_idx));

    if (c->has_ray_query) {
        c->null_tlas_idx = c->next_cpu_srv++;
        D3D12_SHADER_RESOURCE_VIEW_DESC ntlas;
        memset(&ntlas, 0, sizeof(ntlas));
        ntlas.Format = DXGI_FORMAT_UNKNOWN;
        ntlas.ViewDimension = D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE;
        ntlas.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        ntlas.RaytracingAccelerationStructure.Location = 0;
        ID3D12Device_CreateShaderResourceView(c->dev, NULL, &ntlas, vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, c->null_tlas_idx));
    }

    c->null_smp_idx = 0;
    c->next_cpu_smp = 1;
    D3D12_SAMPLER_DESC nsmp;
    memset(&nsmp, 0, sizeof(nsmp));
    nsmp.Filter = D3D12_FILTER_MIN_MAG_MIP_LINEAR;
    nsmp.AddressU = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
    nsmp.AddressV = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
    nsmp.AddressW = D3D12_TEXTURE_ADDRESS_MODE_WRAP;
    nsmp.ComparisonFunc = D3D12_COMPARISON_FUNC_NEVER;
    nsmp.MaxLOD = D3D12_FLOAT32_MAX;
    ID3D12Device_CreateSampler(c->dev, &nsmp, vx_d3d12_cpu_handle(c->cpu_smp_heap, c->smp_inc, c->null_smp_idx));

    /* Global Root Signature:
     *   param 0: CBV b0 (push constants)
     *   param 1: SRV descriptor table t0..t15, space0 (textures)
     *   param 2: UAV descriptor table u1..u16, space0 (storage buffers; u0 is the pixel shader's render target)
     *   param 3: Sampler descriptor table s0..s15, space0 (samplers)
     *   param 4: SRV descriptor table t0..t7, space1 (raytracing TLASes)
     */
    D3D12_DESCRIPTOR_RANGE r_srv  = { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, VX_D3D12_TABLE_SLOTS, 0, 0, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND };
    D3D12_DESCRIPTOR_RANGE r_uav  = { D3D12_DESCRIPTOR_RANGE_TYPE_UAV, VX_D3D12_TABLE_SLOTS, 1, 0, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND };
    D3D12_DESCRIPTOR_RANGE r_smp  = { D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, VX_D3D12_TABLE_SLOTS, 0, 0, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND };
    D3D12_DESCRIPTOR_RANGE r_tlas = { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, VX_D3D12_TLAS_SLOTS, 0, 1, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND };

    D3D12_ROOT_PARAMETER params[5];
    memset(params, 0, sizeof(params));
    params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV;
    params[0].Descriptor.ShaderRegister = 0;
    params[0].Descriptor.RegisterSpace = 0;
    params[0].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;

    params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    params[1].DescriptorTable.NumDescriptorRanges = 1;
    params[1].DescriptorTable.pDescriptorRanges = &r_srv;
    params[1].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;

    params[2].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    params[2].DescriptorTable.NumDescriptorRanges = 1;
    params[2].DescriptorTable.pDescriptorRanges = &r_uav;
    params[2].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;

    params[3].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    params[3].DescriptorTable.NumDescriptorRanges = 1;
    params[3].DescriptorTable.pDescriptorRanges = &r_smp;
    params[3].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;

    params[4].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    params[4].DescriptorTable.NumDescriptorRanges = 1;
    params[4].DescriptorTable.pDescriptorRanges = &r_tlas;
    params[4].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;

    D3D12_ROOT_SIGNATURE_DESC rsd;
    memset(&rsd, 0, sizeof(rsd));
    rsd.NumParameters = 5;
    rsd.pParameters = params;
    rsd.Flags = D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT;

    ID3DBlob* sig_blob = NULL;
    ID3DBlob* err_blob = NULL;
    hr = c->fn_D3D12SerializeRootSignature(&rsd, D3D_ROOT_SIGNATURE_VERSION_1, &sig_blob, &err_blob);
    if (err_blob) ID3D10Blob_Release(err_blob);
    if (FAILED(hr) || !sig_blob) { vx_d3d12_destroy(c); return NULL; }
    hr = ID3D12Device_CreateRootSignature(c->dev, 0, ID3D10Blob_GetBufferPointer(sig_blob), ID3D10Blob_GetBufferSize(sig_blob), &VX_D3D12_IID_ID3D12RootSignature, (void**)&c->root_sig);
    ID3D10Blob_Release(sig_blob);
    if (FAILED(hr) || !c->root_sig) { vx_d3d12_destroy(c); return NULL; }

    return c;
}

static inline void vx_d3d12_destroy_surface(vx_d3d12_ctx* c) {
    if (!c) return;
    vx_d3d12_wait_idle(c);
    for (uint32_t i = 0; i < VX_D3D12_SWAP_BUFFERS; i++) {
        if (c->swap_res[i]) { ID3D12Resource_Release(c->swap_res[i]); c->swap_res[i] = NULL; }
    }
    if (c->swapchain) { IDXGISwapChain3_Release(c->swapchain); c->swapchain = NULL; }
    if (c->child_hwnd) { DestroyWindow(c->child_hwnd); c->child_hwnd = NULL; }
}

static inline void vx_d3d12_destroy(vx_d3d12_ctx* c) {
    if (!c) return;
    vx_d3d12_wait_idle(c);
    vx_d3d12_destroy_surface(c);
    for (uint32_t i = 0; i < c->tlas_count; i++) {
        if (c->tlases[i].alive) {
            if (c->tlases[i].scratch_buf) ID3D12Resource_Release(c->tlases[i].scratch_buf);
            if (c->tlases[i].result_buf) ID3D12Resource_Release(c->tlases[i].result_buf);
        }
    }
    for (uint32_t i = 0; i < c->blas_count; i++) {
        if (c->blases[i].alive) {
            if (c->blases[i].scratch_buf) ID3D12Resource_Release(c->blases[i].scratch_buf);
            if (c->blases[i].result_buf) ID3D12Resource_Release(c->blases[i].result_buf);
        }
    }
    for (uint32_t i = 0; i < c->pipe_count; i++) {
        if (c->pipes[i].alive && c->pipes[i].pso) ID3D12PipelineState_Release(c->pipes[i].pso);
    }
    for (uint32_t i = 0; i < c->tex_count; i++) {
        if (c->textures[i].alive && c->textures[i].res) ID3D12Resource_Release(c->textures[i].res);
    }
    for (uint32_t i = 0; i < c->buf_count; i++) {
        if (c->buffers[i].alive && c->buffers[i].res) ID3D12Resource_Release(c->buffers[i].res);
    }
    for (uint32_t i = 0; i < VX_D3D_MAX_LISTS; i++) {
        vx_d3d12_free_list(c->lists[i]);
        c->lists[i] = NULL;
    }
    for (uint32_t i = 0; i < VX_D3D_MAX_QUERY_SETS; i++) {
        if (c->query_sets[i].alive) vx_d3d12_release_query_set(&c->query_sets[i]);
    }
    for (uint32_t i = 0; i < c->cmd_sig_count; i++) ID3D12CommandSignature_Release(c->cmd_sigs[i].sig);
    for (uint32_t i = 0; i < c->blit_pso_count; i++) ID3D12PipelineState_Release(c->blit_psos[i].pso);
    if (c->blit_root_sig) ID3D12RootSignature_Release(c->blit_root_sig);
    if (c->blit_vs) ID3D10Blob_Release(c->blit_vs);
    for (int i = 0; i < 2; i++) if (c->blit_ps[i]) ID3D10Blob_Release(c->blit_ps[i]);
    if (c->sub_event) CloseHandle(c->sub_event);
    if (c->sub_fence) ID3D12Fence_Release(c->sub_fence);
    if (c->root_sig) ID3D12RootSignature_Release(c->root_sig);
    if (c->rtv_heap) ID3D12DescriptorHeap_Release(c->rtv_heap);
    if (c->dsv_heap) ID3D12DescriptorHeap_Release(c->dsv_heap);
    if (c->cpu_srv_uav_heap) ID3D12DescriptorHeap_Release(c->cpu_srv_uav_heap);
    if (c->cpu_smp_heap) ID3D12DescriptorHeap_Release(c->cpu_smp_heap);
    if (c->fence_event) CloseHandle(c->fence_event);
    if (c->fence) ID3D12Fence_Release(c->fence);
    if (c->imm_list) ID3D12GraphicsCommandList_Release(c->imm_list);
    if (c->imm_alloc) ID3D12CommandAllocator_Release(c->imm_alloc);
    if (c->queue) ID3D12CommandQueue_Release(c->queue);
    if (c->dev5) ID3D12Device5_Release(c->dev5);
    if (c->dev) ID3D12Device_Release(c->dev);
    if (c->factory) IDXGIFactory4_Release(c->factory);
    if (c->dxc_compiler) c->dxc_compiler->lpVtbl->Release(c->dxc_compiler);
    if (c->dxc_lib) FreeLibrary(c->dxc_lib);
    if (c->dxil_lib) FreeLibrary(c->dxil_lib);
    if (c->d3d12_lib) FreeLibrary(c->d3d12_lib);
    if (c->dxgi_lib) FreeLibrary(c->dxgi_lib);
    if (c->d3dcomp_lib) FreeLibrary(c->d3dcomp_lib);
    free(c);
}

static inline const char* vx_d3d12_device_name(const vx_d3d12_ctx* c) { return c ? c->device_name : ""; }
static inline const char* vx_d3d12_last_error(const vx_d3d12_ctx* c) { return c ? c->last_error : ""; }
static inline bool vx_d3d12_has_ray_query(const vx_d3d12_ctx* c) { return c ? c->has_ray_query : false; }
static inline uint32_t vx_d3d12_swap_w(const vx_d3d12_ctx* c) { return c ? c->swap_w : 0; }
static inline uint32_t vx_d3d12_swap_h(const vx_d3d12_ctx* c) { return c ? c->swap_h : 0; }

/* ----- Immediate helper for synchronous upload/readback ----- */

static inline bool vx_d3d12_imm_begin(vx_d3d12_ctx* c) {
    if (FAILED(ID3D12CommandAllocator_Reset(c->imm_alloc))) return false;
    if (FAILED(ID3D12GraphicsCommandList_Reset(c->imm_list, c->imm_alloc, NULL))) return false;
    return true;
}

static inline bool vx_d3d12_imm_submit(vx_d3d12_ctx* c) {
    if (FAILED(ID3D12GraphicsCommandList_Close(c->imm_list))) return false;
    ID3D12CommandList* lists[1] = { (ID3D12CommandList*)c->imm_list };
    ID3D12CommandQueue_ExecuteCommandLists(c->queue, 1, lists);
    vx_d3d12_wait_idle(c);
    return SUCCEEDED(ID3D12Device_GetDeviceRemovedReason(c->dev));
}

/* ----- Buffers ----- */

static inline uint32_t vx_d3d12_create_buffer(vx_d3d12_ctx* c, size_t size_bytes, uint32_t usage) {
    (void)usage;
    if (!c || !c->dev || c->buf_count >= VX_D3D12_MAX_RES || c->next_cpu_srv >= VX_D3D12_CPU_SRV_CAP) return 0;
    size_t alloc_sz = size_bytes > 0 ? ((size_bytes + 15u) & ~(size_t)15u) : 16u;
    ID3D12Resource* res = vx_d3d12_alloc_buf_res(c, alloc_sz, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
    if (!res) return 0;

    uint32_t uav_idx = c->next_cpu_srv++;
    D3D12_UNORDERED_ACCESS_VIEW_DESC ud;
    memset(&ud, 0, sizeof(ud));
    ud.Format = DXGI_FORMAT_R32_TYPELESS;
    ud.ViewDimension = D3D12_UAV_DIMENSION_BUFFER;
    ud.Buffer.FirstElement = 0;
    ud.Buffer.NumElements = (UINT)(alloc_sz / 4u);
    ud.Buffer.Flags = D3D12_BUFFER_UAV_FLAG_RAW;
    ID3D12Device_CreateUnorderedAccessView(c->dev, res, NULL, &ud, vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, uav_idx));

    uint32_t slot = c->buf_count++;
    c->buffers[slot].alive = true;
    c->buffers[slot].res = res;
    c->buffers[slot].size = size_bytes;
    c->buffers[slot].alloc_size = alloc_sz;
    c->buffers[slot].uav_cpu_idx = uav_idx;
    return vx_d3d12_pack(slot + 1, 1);
}

static inline void vx_d3d12_destroy_buffer(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->buf_count && c->buffers[slot].alive) {
        vx_d3d12_wait_idle(c);
        if (c->buffers[slot].res) ID3D12Resource_Release(c->buffers[slot].res);
        c->buffers[slot].alive = false;
    }
}

static inline bool vx_d3d12_write_buffer(vx_d3d12_ctx* c, uint32_t handle, size_t offset, const void* data, size_t len) {
    if (!c || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    if (offset > c->buffers[slot].alloc_size || len > c->buffers[slot].alloc_size - offset) return false;

    ID3D12Resource* stg = vx_d3d12_alloc_buf_res(c, len, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    if (!stg) return false;
    void* ptr = NULL;
    D3D12_RANGE rr = { 0, 0 };
    if (FAILED(ID3D12Resource_Map(stg, 0, &rr, &ptr))) { ID3D12Resource_Release(stg); return false; }
    memcpy(ptr, data, len);
    ID3D12Resource_Unmap(stg, 0, NULL);

    if (!vx_d3d12_imm_begin(c)) { ID3D12Resource_Release(stg); return false; }
    vx_d3d12_barrier_all(c->imm_list, c->buffers[slot].res, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList_CopyBufferRegion(c->imm_list, c->buffers[slot].res, (UINT64)offset, stg, 0, (UINT64)len);
    vx_d3d12_barrier_all(c->imm_list, c->buffers[slot].res, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
    vx_d3d12_imm_submit(c);
    ID3D12Resource_Release(stg);
    return true;
}

static inline bool vx_d3d12_read_buffer(vx_d3d12_ctx* c, uint32_t handle, size_t offset, void* dst, size_t len) {
    if (!c || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    if (offset > c->buffers[slot].alloc_size || len > c->buffers[slot].alloc_size - offset) return false;

    ID3D12Resource* stg = vx_d3d12_alloc_buf_res(c, len, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    if (!stg) return false;
    if (!vx_d3d12_imm_begin(c)) { ID3D12Resource_Release(stg); return false; }
    vx_d3d12_barrier_all(c->imm_list, c->buffers[slot].res, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE);
    ID3D12GraphicsCommandList_CopyBufferRegion(c->imm_list, stg, 0, c->buffers[slot].res, (UINT64)offset, (UINT64)len);
    vx_d3d12_barrier_all(c->imm_list, c->buffers[slot].res, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON);
    vx_d3d12_imm_submit(c);

    void* ptr = NULL;
    D3D12_RANGE rr = { 0, len };
    bool ok = false;
    if (SUCCEEDED(ID3D12Resource_Map(stg, 0, &rr, &ptr))) {
        memcpy(dst, ptr, len);
        D3D12_RANGE wr = { 0, 0 };
        ID3D12Resource_Unmap(stg, 0, &wr);
        ok = true;
    }
    ID3D12Resource_Release(stg);
    return ok;
}

/* ----- Textures & Samplers ----- */

#define VX_D3D12_STATE_SHADER_READ \
    ((D3D12_RESOURCE_STATES)(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE))

static inline vx_d3d12_tex_slot* vx_d3d12_tex(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0 || (handle & 0xFF000000u) == VX_D3D12_SWAPCHAIN_TEX_BASE) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->tex_count || !c->textures[slot].alive) return NULL;
    return &c->textures[slot];
}

static inline vx_d3d12_buf_slot* vx_d3d12_buf(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return NULL;
    return &c->buffers[slot];
}

static inline UINT vx_d3d12_format_support(vx_d3d12_ctx* c, DXGI_FORMAT format) {
    D3D12_FEATURE_DATA_FORMAT_SUPPORT fs;
    memset(&fs, 0, sizeof(fs));
    fs.Format = format;
    if (FAILED(ID3D12Device_CheckFeatureSupport(c->dev, D3D12_FEATURE_FORMAT_SUPPORT, &fs, sizeof(fs)))) return 0;
    return (UINT)fs.Support1;
}

static inline bool vx_d3d12_sample_count_ok(vx_d3d12_ctx* c, DXGI_FORMAT format, uint32_t samples) {
    if (samples <= 1) return true;
    if (samples != 2 && samples != 4 && samples != 8) return false;
    D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS q;
    memset(&q, 0, sizeof(q));
    q.Format = format;
    q.SampleCount = samples;
    if (FAILED(ID3D12Device_CheckFeatureSupport(c->dev, D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, &q, sizeof(q)))) return false;
    return q.NumQualityLevels > 0;
}

/* Highest sample count usable for RGBA8 color together with a D32 depth attachment. */
static inline uint32_t vx_d3d12_max_samples(vx_d3d12_ctx* c) {
    if (!c) return 1;
    for (uint32_t n = 8; n > 1; n /= 2) {
        if (vx_d3d12_sample_count_ok(c, DXGI_FORMAT_R8G8B8A8_UNORM, n) && vx_d3d12_sample_count_ok(c, DXGI_FORMAT_D32_FLOAT, n)) return n;
    }
    return 1;
}

static inline bool vx_d3d12_format_supported(vx_d3d12_ctx* c, uint32_t fmt_code, uint32_t usage, uint32_t samples) {
    vx_d3d_format f;
    if (!c || !vx_d3d_format_info(fmt_code, &f)) return false;
    DXGI_FORMAT target = f.depth ? f.dsv : f.view;
    UINT support = vx_d3d12_format_support(c, target);
    if (!(support & D3D12_FORMAT_SUPPORT1_TEXTURE2D)) return false;
    if (f.depth && !(support & D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL)) return false;
    if ((usage & (1u << 2)) && !f.depth && (f.block > 1 || !(support & D3D12_FORMAT_SUPPORT1_RENDER_TARGET))) return false;
    if ((usage & (1u << 3)) && !f.depth) return false;
    if (samples > 1 && (f.block > 1 || !vx_d3d12_sample_count_ok(c, target, samples))) return false;
    return true;
}

/* Views of one mip level and layer (or depth slice of a volume). */
static inline void vx_d3d12_make_rtv(vx_d3d12_ctx* c, const vx_d3d12_tex_slot* t, uint32_t mip, uint32_t layer, uint32_t idx) {
    D3D12_RENDER_TARGET_VIEW_DESC vd;
    memset(&vd, 0, sizeof(vd));
    vd.Format = t->fmt.view;
    if (t->dim == 1) {
        vd.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE3D;
        vd.Texture3D.MipSlice = mip;
        vd.Texture3D.FirstWSlice = layer;
        vd.Texture3D.WSize = 1;
    } else if (t->samples > 1) {
        vd.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DMS;
    } else {
        vd.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
        vd.Texture2DArray.MipSlice = mip;
        vd.Texture2DArray.FirstArraySlice = layer;
        vd.Texture2DArray.ArraySize = 1;
    }
    ID3D12Device_CreateRenderTargetView(c->dev, t->res, &vd, vx_d3d12_cpu_handle(c->rtv_heap, c->rtv_inc, idx));
}

static inline void vx_d3d12_make_dsv(vx_d3d12_ctx* c, const vx_d3d12_tex_slot* t, uint32_t idx) {
    D3D12_DEPTH_STENCIL_VIEW_DESC vd;
    memset(&vd, 0, sizeof(vd));
    vd.Format = t->fmt.dsv;
    if (t->samples > 1) {
        vd.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DMS;
    } else {
        vd.ViewDimension = D3D12_DSV_DIMENSION_TEXTURE2DARRAY;
        vd.Texture2DArray.ArraySize = 1;
    }
    ID3D12Device_CreateDepthStencilView(c->dev, t->res, &vd, vx_d3d12_cpu_handle(c->dsv_heap, c->dsv_inc, idx));
}

static inline uint32_t vx_d3d12_create_texture(
    vx_d3d12_ctx* c, uint32_t w, uint32_t h, uint32_t depth_or_layers, uint32_t mips, uint32_t dim,
    uint32_t fmt_code, uint32_t usage, uint32_t samples
) {
    if (!c || !c->dev || c->tex_count >= VX_D3D12_MAX_RES || w == 0 || h == 0) return 0;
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

    D3D12_HEAP_PROPERTIES hp;
    memset(&hp, 0, sizeof(hp));
    hp.Type = D3D12_HEAP_TYPE_DEFAULT;

    D3D12_RESOURCE_DESC rd;
    memset(&rd, 0, sizeof(rd));
    rd.Dimension = dim == 1 ? D3D12_RESOURCE_DIMENSION_TEXTURE3D : D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    rd.Width = w;
    rd.Height = h;
    rd.DepthOrArraySize = (UINT16)(dim == 1 ? depth : layers);
    rd.MipLevels = (UINT16)levels;
    rd.Format = f.resource;
    rd.SampleDesc.Count = ns;

    bool renderable = !f.depth && f.block == 1 && (vx_d3d12_format_support(c, f.view) & D3D12_FORMAT_SUPPORT1_RENDER_TARGET) != 0;
    if (f.depth) rd.Flags = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    else if (renderable) rd.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
    if (ns > 1 && !f.depth && !renderable) return 0;
    (void)usage;

    D3D12_RESOURCE_STATES resting = VX_D3D12_STATE_SHADER_READ;
    if (ns > 1) resting = f.depth ? D3D12_RESOURCE_STATE_DEPTH_WRITE : D3D12_RESOURCE_STATE_RENDER_TARGET;
    else if (f.depth && dim != 0) resting = D3D12_RESOURCE_STATE_DEPTH_WRITE;

    ID3D12Resource* res = NULL;
    if (FAILED(ID3D12Device_CreateCommittedResource(c->dev, &hp, D3D12_HEAP_FLAG_NONE, &rd, resting, NULL, &VX_D3D12_IID_ID3D12Resource, (void**)&res))) {
        return 0;
    }

    uint32_t slot = c->tex_count++;
    vx_d3d12_tex_slot* t = &c->textures[slot];
    memset(t, 0, sizeof(*t));
    t->alive = true;
    t->res = res;
    t->resting = resting;
    t->fmt = f;
    t->fmt_code = fmt_code;
    t->width = w;
    t->height = h;
    t->depth = depth;
    t->layers = layers;
    t->mips = levels;
    t->samples = ns;
    t->dim = dim;
    t->rtv_idx = 0xFFFFFFFFu;
    t->dsv_idx = 0xFFFFFFFFu;
    t->srv_cpu_idx = c->null_srv_idx;

    if (f.depth) {
        if (c->next_dsv < 128) {
            t->dsv_idx = c->next_dsv++;
            vx_d3d12_make_dsv(c, t, t->dsv_idx);
        }
    } else if (renderable && c->next_rtv < 512) {
        t->rtv_idx = c->next_rtv++;
        vx_d3d12_make_rtv(c, t, 0, 0, t->rtv_idx);
    }
    /* Shaders sample 2D, single-sample textures. */
    if (dim == 0 && layers == 1 && ns == 1 && c->next_cpu_srv < VX_D3D12_CPU_SRV_CAP) {
        t->srv_cpu_idx = c->next_cpu_srv++;
        D3D12_SHADER_RESOURCE_VIEW_DESC sd;
        memset(&sd, 0, sizeof(sd));
        sd.Format = f.view;
        sd.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
        sd.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        sd.Texture2D.MipLevels = levels;
        ID3D12Device_CreateShaderResourceView(c->dev, res, &sd, vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, t->srv_cpu_idx));
    }
    return vx_d3d12_pack(slot + 1, 1);
}

static inline void vx_d3d12_destroy_texture(vx_d3d12_ctx* c, uint32_t handle) {
    vx_d3d12_tex_slot* t = vx_d3d12_tex(c, handle);
    if (!t) return;
    vx_d3d12_wait_idle(c);
    if (t->res) ID3D12Resource_Release(t->res);
    t->alive = false;
}

static inline vx_d3d_shape vx_d3d12_shape(const vx_d3d12_tex_slot* t) {
    vx_d3d_shape s = { t->width, t->height, t->depth, t->layers, t->mips, t->fmt.block };
    return s;
}

static inline UINT vx_d3d12_subresource(const vx_d3d12_tex_slot* t, uint32_t mip, uint32_t layer, uint32_t plane) {
    return mip + layer * t->mips + plane * t->mips * t->layers;
}

/* Copies one footprint (`r->d` slices of one layer) between `buf` and subresource `sub`. Depth
 * subresources can only be copied whole, so they never use a box or a destination offset. */
static inline void vx_d3d12_copy_footprint(
    ID3D12GraphicsCommandList* cl, const vx_d3d12_tex_slot* t, UINT sub, const vx_d3d_region* r,
    ID3D12Resource* buf, uint64_t buf_offset, uint32_t row_pitch, bool to_texture
) {
    D3D12_TEXTURE_COPY_LOCATION tex_loc;
    memset(&tex_loc, 0, sizeof(tex_loc));
    tex_loc.pResource = t->res;
    tex_loc.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    tex_loc.SubresourceIndex = sub;

    D3D12_TEXTURE_COPY_LOCATION buf_loc;
    memset(&buf_loc, 0, sizeof(buf_loc));
    buf_loc.pResource = buf;
    buf_loc.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    buf_loc.PlacedFootprint.Offset = buf_offset;
    buf_loc.PlacedFootprint.Footprint.Format = t->fmt.copy;
    buf_loc.PlacedFootprint.Footprint.Width = vx_d3d_align(r->w, t->fmt.block);
    buf_loc.PlacedFootprint.Footprint.Height = vx_d3d_align(r->h, t->fmt.block);
    buf_loc.PlacedFootprint.Footprint.Depth = r->d;
    buf_loc.PlacedFootprint.Footprint.RowPitch = row_pitch;

    if (to_texture) {
        ID3D12GraphicsCommandList_CopyTextureRegion(cl, &tex_loc, r->x, r->y, r->z, &buf_loc, NULL);
    } else {
        D3D12_BOX box = {
            r->x, r->y, r->z,
            r->x + vx_d3d_align(r->w, t->fmt.block), r->y + vx_d3d_align(r->h, t->fmt.block), r->z + r->d
        };
        bool whole = t->fmt.depth || vx_d3d_region_is_full(r);
        ID3D12GraphicsCommandList_CopyTextureRegion(cl, &buf_loc, 0, 0, 0, &tex_loc, whole ? NULL : &box);
    }
}

/* Synchronous upload / readback of one whole subresource (tightly packed texels). */
static inline bool vx_d3d12_transfer_texture(vx_d3d12_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer,
                                             const void* src, void* dst, size_t len) {
    vx_d3d12_tex_slot* t = vx_d3d12_tex(c, handle);
    if (!t || t->samples > 1) return false;
    vx_d3d_shape shape = vx_d3d12_shape(t);
    vx_d3d_region_in in = { mip, layer, 1, 0, 0, 0, 0, 0, 0 };
    vx_d3d_region r;
    if (!vx_d3d_resolve_region(&shape, &in, &r)) return false;
    vx_d3d_buf_layout lay;
    if (!vx_d3d_buffer_layout(&t->fmt, &r, 0, 0, &lay)) return false;
    size_t total_rows = (size_t)lay.rows * (size_t)lay.slices;
    size_t tight = total_rows * (size_t)lay.row_bytes;
    bool upload = src != NULL;
    if (upload && len < tight) return false;

    uint32_t row_pitch = vx_d3d_align(lay.row_bytes, 256);
    size_t staging_size = (size_t)row_pitch * total_rows;
    ID3D12Resource* stg = vx_d3d12_alloc_buf_res(c, staging_size,
        upload ? D3D12_HEAP_TYPE_UPLOAD : D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE,
        upload ? D3D12_RESOURCE_STATE_GENERIC_READ : D3D12_RESOURCE_STATE_COPY_DEST);
    if (!stg) return false;

    if (upload) {
        uint8_t* ptr = NULL;
        D3D12_RANGE none = { 0, 0 };
        if (FAILED(ID3D12Resource_Map(stg, 0, &none, (void**)&ptr))) { ID3D12Resource_Release(stg); return false; }
        for (size_t y = 0; y < total_rows; y++) {
            memcpy(ptr + y * row_pitch, (const uint8_t*)src + y * lay.row_bytes, lay.row_bytes);
        }
        ID3D12Resource_Unmap(stg, 0, NULL);
    }

    if (!vx_d3d12_imm_begin(c)) { ID3D12Resource_Release(stg); return false; }
    D3D12_RESOURCE_STATES copy_state = upload ? D3D12_RESOURCE_STATE_COPY_DEST : D3D12_RESOURCE_STATE_COPY_SOURCE;
    vx_d3d12_barrier_all(c->imm_list, t->res, t->resting, copy_state);
    vx_d3d12_copy_footprint(c->imm_list, t, vx_d3d12_subresource(t, mip, layer, 0), &r, stg, 0, row_pitch, upload);
    vx_d3d12_barrier_all(c->imm_list, t->res, copy_state, t->resting);
    bool ok = vx_d3d12_imm_submit(c);

    if (ok && !upload) {
        const uint8_t* ptr = NULL;
        D3D12_RANGE all = { 0, staging_size };
        ok = SUCCEEDED(ID3D12Resource_Map(stg, 0, &all, (void**)&ptr));
        if (ok) {
            for (size_t y = 0; y < total_rows; y++) {
                size_t off = y * lay.row_bytes;
                if (off >= len) break;
                size_t take = len - off < lay.row_bytes ? len - off : lay.row_bytes;
                memcpy((uint8_t*)dst + off, ptr + y * row_pitch, take);
            }
            D3D12_RANGE none = { 0, 0 };
            ID3D12Resource_Unmap(stg, 0, &none);
        }
    }
    ID3D12Resource_Release(stg);
    return ok;
}

static inline bool vx_d3d12_write_texture(vx_d3d12_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, const void* data, size_t len) {
    if (!data) return false;
    return vx_d3d12_transfer_texture(c, handle, mip, layer, data, NULL, len);
}

static inline bool vx_d3d12_read_texture(vx_d3d12_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, void* dst, size_t len) {
    if (!dst) return false;
    return vx_d3d12_transfer_texture(c, handle, mip, layer, NULL, dst, len);
}

static inline uint32_t vx_d3d12_create_sampler(vx_d3d12_ctx* c, uint32_t mag, uint32_t min, uint32_t wrap_u, uint32_t wrap_v) {
    if (!c || !c->dev || c->smp_count >= VX_D3D12_MAX_RES || c->next_cpu_smp >= 512) return 0;
    D3D12_SAMPLER_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.Filter = (mag == 0 && min == 0) ? D3D12_FILTER_MIN_MAG_MIP_LINEAR : D3D12_FILTER_MIN_MAG_MIP_POINT;
    sd.AddressU = wrap_u == 1 ? D3D12_TEXTURE_ADDRESS_MODE_CLAMP : (wrap_u == 2 ? D3D12_TEXTURE_ADDRESS_MODE_MIRROR : D3D12_TEXTURE_ADDRESS_MODE_WRAP);
    sd.AddressV = wrap_v == 1 ? D3D12_TEXTURE_ADDRESS_MODE_CLAMP : (wrap_v == 2 ? D3D12_TEXTURE_ADDRESS_MODE_MIRROR : D3D12_TEXTURE_ADDRESS_MODE_WRAP);
    sd.AddressW = sd.AddressU;
    sd.ComparisonFunc = D3D12_COMPARISON_FUNC_NEVER;
    sd.MaxLOD = D3D12_FLOAT32_MAX;

    uint32_t idx = c->next_cpu_smp++;
    ID3D12Device_CreateSampler(c->dev, &sd, vx_d3d12_cpu_handle(c->cpu_smp_heap, c->smp_inc, idx));
    uint32_t slot = c->smp_count++;
    c->samplers[slot].alive = true;
    c->samplers[slot].smp_cpu_idx = idx;
    return vx_d3d12_pack(slot + 1, 1);
}

static inline void vx_d3d12_destroy_sampler(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->smp_count) c->samplers[slot].alive = false;
}

/* ----- Pipelines ----- */

static inline bool vx_d3d12_src_needs_sm65(const char* src, size_t len) {
    if (!src || len == 0) return false;
    return strstr(src, "RayQuery") != NULL || strstr(src, "RaytracingAccelerationStructure") != NULL;
}

static inline void vx_d3d12_free_bytecode(vx_d3d12_bytecode* bc) {
    if (!bc) return;
    if (bc->fxc_blob) { ID3D10Blob_Release(bc->fxc_blob); bc->fxc_blob = NULL; }
    if (bc->dxc_blob) { bc->dxc_blob->lpVtbl->Release(bc->dxc_blob); bc->dxc_blob = NULL; }
    bc->data = NULL;
    bc->size = 0;
}

static inline bool vx_d3d12_compile_hlsl(vx_d3d12_ctx* c, const char* src, size_t len, const char* target_sm5, const WCHAR* target_sm65, bool use_dxc, vx_d3d12_bytecode* out) {
    memset(out, 0, sizeof(*out));
    if (use_dxc) {
        if (!c->has_dxc || !c->dxc_compiler) {
            snprintf(c->last_error, sizeof(c->last_error), "DXC (dxcompiler.dll) is required for Shader Model 6.5 / DXR 1.1 shaders");
            return false;
        }
        vx_DxcBuffer buf;
        buf.Ptr = src;
        buf.Size = len;
        buf.Encoding = 65001u; /* DXC_CP_UTF8 */
        const WCHAR* args[] = { L"-E", L"main", L"-T", target_sm65, L"-O3" };
        vx_IDxcResult* res = NULL;
        HRESULT hr = c->dxc_compiler->lpVtbl->Compile(c->dxc_compiler, &buf, args, 5, NULL, &VX_D3D12_IID_IDxcResult, (void**)&res);
        if (FAILED(hr) || !res) {
            snprintf(c->last_error, sizeof(c->last_error), "DXC Compile call failed (0x%08lx)", (unsigned long)hr);
            return false;
        }
        HRESULT status = E_FAIL;
        res->lpVtbl->GetStatus(res, &status);
        if (FAILED(status)) {
            vx_IDxcBlob* errb = NULL;
            if (SUCCEEDED(res->lpVtbl->GetOutput(res, 2u /* DXC_OUT_ERRORS */, &VX_D3D12_IID_IDxcBlob, (void**)&errb, NULL)) && errb) {
                const char* msg = (const char*)errb->lpVtbl->GetBufferPointer(errb);
                snprintf(c->last_error, sizeof(c->last_error), "%s", msg ? msg : "DXC compile failed");
                errb->lpVtbl->Release(errb);
            } else {
                snprintf(c->last_error, sizeof(c->last_error), "DXC compile failed (0x%08lx)", (unsigned long)status);
            }
            res->lpVtbl->Release(res);
            return false;
        }
        vx_IDxcBlob* obj = NULL;
        hr = res->lpVtbl->GetOutput(res, 1u /* DXC_OUT_OBJECT */, &VX_D3D12_IID_IDxcBlob, (void**)&obj, NULL);
        res->lpVtbl->Release(res);
        if (FAILED(hr) || !obj || obj->lpVtbl->GetBufferSize(obj) == 0) {
            if (obj) obj->lpVtbl->Release(obj);
            snprintf(c->last_error, sizeof(c->last_error), "DXC produced empty DXIL output");
            return false;
        }
        out->dxc_blob = obj;
        out->data = obj->lpVtbl->GetBufferPointer(obj);
        out->size = obj->lpVtbl->GetBufferSize(obj);
        return true;
    }

    ID3DBlob* code = NULL;
    ID3DBlob* errs = NULL;
    HRESULT hr = c->fn_D3DCompile(src, len, "vex_shader.hlsl", NULL, NULL, "main", target_sm5, D3DCOMPILE_OPTIMIZATION_LEVEL1, 0, &code, &errs);
    if (FAILED(hr)) {
        if (errs) {
            const char* msg = (const char*)ID3D10Blob_GetBufferPointer(errs);
            snprintf(c->last_error, sizeof(c->last_error), "%s", msg ? msg : "D3DCompile failed");
            ID3D10Blob_Release(errs);
        } else {
            snprintf(c->last_error, sizeof(c->last_error), "D3DCompile failed (0x%08lx)", (unsigned long)hr);
        }
        if (code) ID3D10Blob_Release(code);
        return false;
    }
    if (errs) ID3D10Blob_Release(errs);
    out->fxc_blob = code;
    out->data = ID3D10Blob_GetBufferPointer(code);
    out->size = ID3D10Blob_GetBufferSize(code);
    return true;
}

static inline DXGI_FORMAT vx_d3d12_vattr_fmt(uint32_t comps, uint32_t fmt) {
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

static inline D3D12_COMPARISON_FUNC vx_d3d12_cmp(uint32_t cmp) {
    switch (cmp) {
        case 0: return D3D12_COMPARISON_FUNC_LESS;
        case 1: return D3D12_COMPARISON_FUNC_LESS_EQUAL;
        case 2: return D3D12_COMPARISON_FUNC_EQUAL;
        case 3: return D3D12_COMPARISON_FUNC_GREATER;
        case 4: return D3D12_COMPARISON_FUNC_GREATER_EQUAL;
        case 5: return D3D12_COMPARISON_FUNC_NOT_EQUAL;
        case 6: return D3D12_COMPARISON_FUNC_ALWAYS;
        case 7: return D3D12_COMPARISON_FUNC_NEVER;
        default: return D3D12_COMPARISON_FUNC_LESS;
    }
}

/* `gpu.backend.StencilOp` in declaration order. */
static inline D3D12_STENCIL_OP vx_d3d12_stencil_op(uint32_t op) {
    switch (op) {
        case 1: return D3D12_STENCIL_OP_ZERO;
        case 2: return D3D12_STENCIL_OP_REPLACE;
        case 3: return D3D12_STENCIL_OP_INCR_SAT;
        case 4: return D3D12_STENCIL_OP_DECR_SAT;
        case 5: return D3D12_STENCIL_OP_INVERT;
        case 6: return D3D12_STENCIL_OP_INCR;
        case 7: return D3D12_STENCIL_OP_DECR;
        default: return D3D12_STENCIL_OP_KEEP;
    }
}

static inline uint32_t vx_d3d12_create_raster_pipeline(
    vx_d3d12_ctx* c,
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
    uint32_t color_fmt,
    bool has_depth,
    uint32_t depth_fmt,
    const vx_d3d_raster_ext* ext
) {
    if (!c || !c->dev || !ext || c->pipe_count >= VX_D3D12_MAX_RES) return 0;
    uint32_t samples = ext->samples > 0 ? ext->samples : 1;
    vx_d3d_format color_info, depth_info;
    memset(&color_info, 0, sizeof(color_info));
    memset(&depth_info, 0, sizeof(depth_info));
    if ((color_fmt != 0xFFFFFFFFu && !vx_d3d_format_info(color_fmt, &color_info)) ||
        (has_depth && !vx_d3d_format_info(depth_fmt, &depth_info))) {
        snprintf(c->last_error, sizeof(c->last_error), "attachment format not supported by Direct3D");
        return 0;
    }
    bool use_dxc = vx_d3d12_src_needs_sm65(vs_src, vs_len) || vx_d3d12_src_needs_sm65(ps_src, ps_len);
    vx_d3d12_bytecode vs_bc, ps_bc;
    if (!vx_d3d12_compile_hlsl(c, vs_src, vs_len, "vs_5_0", L"vs_6_5", use_dxc, &vs_bc)) return 0;
    if (!vx_d3d12_compile_hlsl(c, ps_src, ps_len, "ps_5_0", L"ps_6_5", use_dxc, &ps_bc)) {
        vx_d3d12_free_bytecode(&vs_bc);
        return 0;
    }

    D3D12_INPUT_ELEMENT_DESC elems[16];
    UINT num_elems = 0;
    if (vs_desc && vs_desc->vertex_attr_count > 0 && vs_desc->vertex_attrs) {
        size_t n = vs_desc->vertex_attr_count < 16 ? vs_desc->vertex_attr_count : 16;
        num_elems = (UINT)n;
        for (size_t i = 0; i < n; i++) {
            memset(&elems[i], 0, sizeof(elems[i]));
            elems[i].SemanticName = "TEXCOORD";
            elems[i].SemanticIndex = vs_desc->vertex_attrs[i].location;
            elems[i].Format = vx_d3d12_vattr_fmt(vs_desc->vertex_attrs[i].components, vs_desc->vertex_attrs[i].format);
            elems[i].InputSlot = 0;
            elems[i].AlignedByteOffset = vs_desc->vertex_attrs[i].offset;
            elems[i].InputSlotClass = D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA;
        }
    }

    D3D12_GRAPHICS_PIPELINE_STATE_DESC pso_desc;
    memset(&pso_desc, 0, sizeof(pso_desc));
    pso_desc.pRootSignature = c->root_sig;
    pso_desc.VS.pShaderBytecode = vs_bc.data;
    pso_desc.VS.BytecodeLength = vs_bc.size;
    pso_desc.PS.pShaderBytecode = ps_bc.data;
    pso_desc.PS.BytecodeLength = ps_bc.size;
    pso_desc.InputLayout.pInputElementDescs = num_elems > 0 ? elems : NULL;
    pso_desc.InputLayout.NumElements = num_elems;

    pso_desc.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    if (blend_mode == 1) {
        pso_desc.BlendState.RenderTarget[0].BlendEnable = TRUE;
        pso_desc.BlendState.RenderTarget[0].SrcBlend = D3D12_BLEND_SRC_ALPHA;
        pso_desc.BlendState.RenderTarget[0].DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
        pso_desc.BlendState.RenderTarget[0].BlendOp = D3D12_BLEND_OP_ADD;
        pso_desc.BlendState.RenderTarget[0].SrcBlendAlpha = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].DestBlendAlpha = D3D12_BLEND_INV_SRC_ALPHA;
        pso_desc.BlendState.RenderTarget[0].BlendOpAlpha = D3D12_BLEND_OP_ADD;
    } else if (blend_mode == 2) {
        pso_desc.BlendState.RenderTarget[0].BlendEnable = TRUE;
        pso_desc.BlendState.RenderTarget[0].SrcBlend = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].DestBlend = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].BlendOp = D3D12_BLEND_OP_ADD;
        pso_desc.BlendState.RenderTarget[0].SrcBlendAlpha = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].DestBlendAlpha = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].BlendOpAlpha = D3D12_BLEND_OP_ADD;
    } else if (blend_mode == 3) {
        pso_desc.BlendState.RenderTarget[0].BlendEnable = TRUE;
        pso_desc.BlendState.RenderTarget[0].SrcBlend = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
        pso_desc.BlendState.RenderTarget[0].BlendOp = D3D12_BLEND_OP_ADD;
        pso_desc.BlendState.RenderTarget[0].SrcBlendAlpha = D3D12_BLEND_ONE;
        pso_desc.BlendState.RenderTarget[0].DestBlendAlpha = D3D12_BLEND_INV_SRC_ALPHA;
        pso_desc.BlendState.RenderTarget[0].BlendOpAlpha = D3D12_BLEND_OP_ADD;
    }
    pso_desc.SampleMask = 0xFFFFFFFFu;
    pso_desc.RasterizerState.FillMode = wireframe ? D3D12_FILL_MODE_WIREFRAME : D3D12_FILL_MODE_SOLID;
    pso_desc.RasterizerState.CullMode = cull == 1 ? D3D12_CULL_MODE_BACK : (cull == 2 ? D3D12_CULL_MODE_FRONT : D3D12_CULL_MODE_NONE);
    pso_desc.RasterizerState.FrontCounterClockwise = (front_face == 0) ? TRUE : FALSE;
    pso_desc.RasterizerState.DepthClipEnable = TRUE;

    pso_desc.DepthStencilState.DepthEnable = depth_test ? TRUE : FALSE;
    pso_desc.DepthStencilState.DepthWriteMask = depth_write ? D3D12_DEPTH_WRITE_MASK_ALL : D3D12_DEPTH_WRITE_MASK_ZERO;
    pso_desc.DepthStencilState.DepthFunc = vx_d3d12_cmp(depth_cmp);
    if (ext->stencil) {
        pso_desc.DepthStencilState.StencilEnable = TRUE;
        pso_desc.DepthStencilState.StencilReadMask = (UINT8)(ext->read_mask ? ext->read_mask : 0xFFu);
        pso_desc.DepthStencilState.StencilWriteMask = (UINT8)(ext->write_mask ? ext->write_mask : 0xFFu);
        pso_desc.DepthStencilState.FrontFace.StencilFailOp = vx_d3d12_stencil_op(ext->front_fail);
        pso_desc.DepthStencilState.FrontFace.StencilDepthFailOp = vx_d3d12_stencil_op(ext->front_depth_fail);
        pso_desc.DepthStencilState.FrontFace.StencilPassOp = vx_d3d12_stencil_op(ext->front_pass);
        pso_desc.DepthStencilState.FrontFace.StencilFunc = vx_d3d12_cmp(ext->front_cmp);
        pso_desc.DepthStencilState.BackFace.StencilFailOp = vx_d3d12_stencil_op(ext->back_fail);
        pso_desc.DepthStencilState.BackFace.StencilDepthFailOp = vx_d3d12_stencil_op(ext->back_depth_fail);
        pso_desc.DepthStencilState.BackFace.StencilPassOp = vx_d3d12_stencil_op(ext->back_pass);
        pso_desc.DepthStencilState.BackFace.StencilFunc = vx_d3d12_cmp(ext->back_cmp);
    }

    D3D12_PRIMITIVE_TOPOLOGY topo = D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
    pso_desc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    if (topology == 1) { topo = D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP; pso_desc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE; }
    else if (topology == 2) { topo = D3D_PRIMITIVE_TOPOLOGY_LINELIST; pso_desc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE; }
    else if (topology == 3) { topo = D3D_PRIMITIVE_TOPOLOGY_LINESTRIP; pso_desc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE; }
    else if (topology == 4) { topo = D3D_PRIMITIVE_TOPOLOGY_POINTLIST; pso_desc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT; }

    pso_desc.NumRenderTargets = 1;
    pso_desc.RTVFormats[0] = (color_fmt == 0xFFFFFFFFu) ? DXGI_FORMAT_R8G8B8A8_UNORM : color_info.view;
    pso_desc.DSVFormat = has_depth ? depth_info.dsv : DXGI_FORMAT_UNKNOWN;
    pso_desc.SampleDesc.Count = samples;
    pso_desc.RasterizerState.MultisampleEnable = samples > 1 ? TRUE : FALSE;

    ID3D12PipelineState* pso = NULL;
    HRESULT hr = ID3D12Device_CreateGraphicsPipelineState(c->dev, &pso_desc, &VX_D3D12_IID_ID3D12PipelineState, (void**)&pso);
    vx_d3d12_free_bytecode(&vs_bc);
    vx_d3d12_free_bytecode(&ps_bc);
    if (FAILED(hr) || !pso) {
        snprintf(c->last_error, sizeof(c->last_error), "CreateGraphicsPipelineState failed (0x%08lx)", (unsigned long)hr);
        return 0;
    }

    uint32_t slot = c->pipe_count++;
    vx_d3d12_pipe_slot* ps = &c->pipes[slot];
    memset(ps, 0, sizeof(*ps));
    ps->alive = true;
    ps->is_compute = false;
    ps->pso = pso;
    ps->topology = topo;
    if (vs_desc) {
        ps->vertex_stride = vs_desc->vertex_stride;
        size_t bn = vs_desc->binding_count < 32 ? vs_desc->binding_count : 32;
        ps->binding_count = bn;
        if (bn > 0 && vs_desc->bindings) memcpy(ps->bindings, vs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    if (ps_desc && ps_desc->bindings) {
        for (size_t i = 0; i < ps_desc->binding_count && ps->binding_count < 32; i++) {
            const vx_gpu_handle_binding* b = &ps_desc->bindings[i];
            bool dup = false;
            for (size_t j = 0; j < ps->binding_count; j++) {
                if (ps->bindings[j].offset == b->offset && ps->bindings[j].kind == b->kind && ps->bindings[j].slot == b->slot) {
                    dup = true;
                    break;
                }
            }
            if (!dup) ps->bindings[ps->binding_count++] = *b;
        }
    }
    return vx_d3d12_pack(slot + 1, 1);
}

static inline uint32_t vx_d3d12_create_compute_pipeline(
    vx_d3d12_ctx* c,
    const char* cs_src, size_t cs_len,
    const vx_gpu_shader_desc* cs_desc
) {
    if (!c || !c->dev || c->pipe_count >= VX_D3D12_MAX_RES) return 0;
    bool use_dxc = vx_d3d12_src_needs_sm65(cs_src, cs_len);
    vx_d3d12_bytecode cs_bc;
    if (!vx_d3d12_compile_hlsl(c, cs_src, cs_len, "cs_5_0", L"cs_6_5", use_dxc, &cs_bc)) return 0;

    D3D12_COMPUTE_PIPELINE_STATE_DESC cd;
    memset(&cd, 0, sizeof(cd));
    cd.pRootSignature = c->root_sig;
    cd.CS.pShaderBytecode = cs_bc.data;
    cd.CS.BytecodeLength = cs_bc.size;

    ID3D12PipelineState* pso = NULL;
    HRESULT hr = ID3D12Device_CreateComputePipelineState(c->dev, &cd, &VX_D3D12_IID_ID3D12PipelineState, (void**)&pso);
    vx_d3d12_free_bytecode(&cs_bc);
    if (FAILED(hr) || !pso) {
        snprintf(c->last_error, sizeof(c->last_error), "CreateComputePipelineState failed (0x%08lx)", (unsigned long)hr);
        return 0;
    }

    uint32_t slot = c->pipe_count++;
    vx_d3d12_pipe_slot* ps = &c->pipes[slot];
    memset(ps, 0, sizeof(*ps));
    ps->alive = true;
    ps->is_compute = true;
    ps->pso = pso;
    if (cs_desc) {
        size_t bn = cs_desc->binding_count < 32 ? cs_desc->binding_count : 32;
        ps->binding_count = bn;
        if (bn > 0 && cs_desc->bindings) memcpy(ps->bindings, cs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    return vx_d3d12_pack(slot + 1, 1);
}

static inline void vx_d3d12_destroy_pipeline(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive) {
        vx_d3d12_wait_idle(c);
        if (c->pipes[slot].pso) ID3D12PipelineState_Release(c->pipes[slot].pso);
        c->pipes[slot].alive = false;
    }
}

/* ----- Hardware Raytracing Acceleration Structures (DXR 1.1) ----- */

static inline uint32_t vx_d3d12_create_blas(
    vx_d3d12_ctx* c,
    uint32_t vbuf_h, uint32_t vstride, uint32_t vcount,
    uint32_t ibuf_h, uint32_t icount, bool opaque
) {
    if (!c || !c->has_ray_query || !c->dev5 || c->blas_count >= VX_D3D12_MAX_RES || vbuf_h == 0) return 0;
    uint32_t vs = (vbuf_h & 0x00FFFFFFu) - 1;
    if (vs >= c->buf_count || !c->buffers[vs].alive) return 0;

    D3D12_RAYTRACING_GEOMETRY_DESC geom;
    memset(&geom, 0, sizeof(geom));
    geom.Type = D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES;
    geom.Flags = opaque ? D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE : D3D12_RAYTRACING_GEOMETRY_FLAG_NONE;
    geom.Triangles.VertexFormat = DXGI_FORMAT_R32G32B32_FLOAT;
    geom.Triangles.VertexCount = vcount;
    geom.Triangles.VertexBuffer.StartAddress = ID3D12Resource_GetGPUVirtualAddress(c->buffers[vs].res);
    geom.Triangles.VertexBuffer.StrideInBytes = vstride;
    if (ibuf_h != 0 && icount > 0) {
        uint32_t is = (ibuf_h & 0x00FFFFFFu) - 1;
        if (is < c->buf_count && c->buffers[is].alive) {
            geom.Triangles.IndexFormat = DXGI_FORMAT_R32_UINT;
            geom.Triangles.IndexCount = icount;
            geom.Triangles.IndexBuffer = ID3D12Resource_GetGPUVirtualAddress(c->buffers[is].res);
        }
    }

    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS inputs;
    memset(&inputs, 0, sizeof(inputs));
    inputs.Type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL;
    inputs.Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE;
    inputs.NumDescs = 1;
    inputs.DescsLayout = D3D12_ELEMENTS_LAYOUT_ARRAY;
    inputs.pGeometryDescs = &geom;

    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO info;
    memset(&info, 0, sizeof(info));
    ID3D12Device5_GetRaytracingAccelerationStructurePrebuildInfo(c->dev5, &inputs, &info);
    size_t res_sz = (size_t)((info.ResultDataMaxSizeInBytes + 255u) & ~(UINT64)255u);
    size_t scr_sz = (size_t)((info.ScratchDataSizeInBytes + 255u) & ~(UINT64)255u);
    if (res_sz < 256u) res_sz = 256u;
    if (scr_sz < 256u) scr_sz = 256u;

    ID3D12Resource* res_buf = vx_d3d12_alloc_buf_res(c, res_sz, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE);
    if (!res_buf) return 0;
    ID3D12Resource* scr_buf = vx_d3d12_alloc_buf_res(c, scr_sz, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    if (!scr_buf) {
        ID3D12Resource_Release(res_buf);
        return 0;
    }

    uint32_t slot = c->blas_count++;
    c->blases[slot].alive = true;
    c->blases[slot].result_buf = res_buf;
    c->blases[slot].scratch_buf = scr_buf;
    c->blases[slot].vert_buf_handle = vbuf_h;
    c->blases[slot].vert_stride = vstride;
    c->blases[slot].vert_count = vcount;
    c->blases[slot].idx_buf_handle = ibuf_h;
    c->blases[slot].idx_count = icount;
    c->blases[slot].opaque = opaque;
    return vx_d3d12_pack(slot + 1, 1);
}

static inline void vx_d3d12_destroy_blas(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->blas_count && c->blases[slot].alive) {
        vx_d3d12_wait_idle(c);
        if (c->blases[slot].scratch_buf) ID3D12Resource_Release(c->blases[slot].scratch_buf);
        if (c->blases[slot].result_buf) ID3D12Resource_Release(c->blases[slot].result_buf);
        c->blases[slot].alive = false;
    }
}

static inline uint32_t vx_d3d12_create_tlas(vx_d3d12_ctx* c, uint32_t max_instances) {
    if (!c || !c->has_ray_query || !c->dev5 || c->tlas_count >= VX_D3D12_MAX_RES || c->next_cpu_srv >= VX_D3D12_CPU_SRV_CAP) return 0;
    uint32_t max_inst = max_instances > 0 ? max_instances : 1u;

    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS inputs;
    memset(&inputs, 0, sizeof(inputs));
    inputs.Type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL;
    inputs.Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE;
    inputs.NumDescs = max_inst;
    inputs.DescsLayout = D3D12_ELEMENTS_LAYOUT_ARRAY;

    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO info;
    memset(&info, 0, sizeof(info));
    ID3D12Device5_GetRaytracingAccelerationStructurePrebuildInfo(c->dev5, &inputs, &info);
    size_t res_sz = (size_t)((info.ResultDataMaxSizeInBytes + 255u) & ~(UINT64)255u);
    size_t scr_sz = (size_t)((info.ScratchDataSizeInBytes + 255u) & ~(UINT64)255u);
    if (res_sz < 256u) res_sz = 256u;
    if (scr_sz < 256u) scr_sz = 256u;

    ID3D12Resource* res_buf = vx_d3d12_alloc_buf_res(c, res_sz, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE);
    ID3D12Resource* scr_buf = res_buf ? vx_d3d12_alloc_buf_res(c, scr_sz, D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS) : NULL;
    if (!res_buf || !scr_buf) {
        if (scr_buf) ID3D12Resource_Release(scr_buf);
        if (res_buf) ID3D12Resource_Release(res_buf);
        return 0;
    }

    uint32_t srv_idx = c->next_cpu_srv++;
    D3D12_SHADER_RESOURCE_VIEW_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.Format = DXGI_FORMAT_UNKNOWN;
    sd.ViewDimension = D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE;
    sd.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    sd.RaytracingAccelerationStructure.Location = ID3D12Resource_GetGPUVirtualAddress(res_buf);
    ID3D12Device_CreateShaderResourceView(c->dev, NULL, &sd, vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, srv_idx));

    uint32_t slot = c->tlas_count++;
    c->tlases[slot].alive = true;
    c->tlases[slot].result_buf = res_buf;
    c->tlases[slot].scratch_buf = scr_buf;
    c->tlases[slot].max_instances = max_inst;
    c->tlases[slot].srv_cpu_idx = srv_idx;
    return vx_d3d12_pack(slot + 1, 1);
}

static inline void vx_d3d12_destroy_tlas(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->tlas_count && c->tlases[slot].alive) {
        vx_d3d12_wait_idle(c);
        if (c->tlases[slot].scratch_buf) ID3D12Resource_Release(c->tlases[slot].scratch_buf);
        if (c->tlases[slot].result_buf) ID3D12Resource_Release(c->tlases[slot].result_buf);
        c->tlases[slot].alive = false;
    }
}

/* ----- Swapchain / Surface ----- */

static inline bool vx_d3d12_rebuild_swap_rtvs(vx_d3d12_ctx* c) {
    for (uint32_t i = 0; i < VX_D3D12_SWAP_BUFFERS; i++) {
        if (c->swap_res[i]) { ID3D12Resource_Release(c->swap_res[i]); c->swap_res[i] = NULL; }
        if (FAILED(IDXGISwapChain3_GetBuffer(c->swapchain, i, &VX_D3D12_IID_ID3D12Resource, (void**)&c->swap_res[i]))) return false;
        ID3D12Device_CreateRenderTargetView(c->dev, c->swap_res[i], NULL, vx_d3d12_cpu_handle(c->rtv_heap, c->rtv_inc, i));
    }
    return true;
}

static inline uint32_t vx_d3d12_create_surface(vx_d3d12_ctx* c, uint32_t kind, size_t win, uint32_t w, uint32_t h, uint32_t present_mode) {
    if (!c || !c->factory || !c->queue) return 0;
    c->swap_w = w > 0 ? w : 800;
    c->swap_h = h > 0 ? h : 600;
    c->present_mode = present_mode;
    if (kind != 3u || win == 0) return vx_d3d12_pack(1, 1);

    HWND parent = (HWND)(uintptr_t)win;
    HINSTANCE hinst = GetModuleHandleA(NULL);
    const char* cls_name = "VexD3D12SurfaceChildClass";
    WNDCLASSEXA wc;
    memset(&wc, 0, sizeof(wc));
    wc.cbSize = sizeof(wc);
    if (!GetClassInfoExA(hinst, cls_name, &wc)) {
        memset(&wc, 0, sizeof(wc));
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = vx_d3d12_child_wndproc;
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

    DXGI_SWAP_CHAIN_DESC1 sd;
    memset(&sd, 0, sizeof(sd));
    sd.BufferCount = VX_D3D12_SWAP_BUFFERS;
    sd.Width = c->swap_w;
    sd.Height = c->swap_h;
    sd.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    sd.SampleDesc.Count = 1;

    IDXGISwapChain1* sc1 = NULL;
    HRESULT hr = IDXGIFactory4_CreateSwapChainForHwnd(c->factory, (IUnknown*)c->queue, child, &sd, NULL, NULL, &sc1);
    if (FAILED(hr) || !sc1) {
        vx_d3d12_destroy_surface(c);
        return 0;
    }
    hr = IDXGISwapChain1_QueryInterface(sc1, &VX_D3D12_IID_IDXGISwapChain3, (void**)&c->swapchain);
    IDXGISwapChain1_Release(sc1);
    if (FAILED(hr) || !c->swapchain || !vx_d3d12_rebuild_swap_rtvs(c)) {
        vx_d3d12_destroy_surface(c);
        return 0;
    }
    return vx_d3d12_pack(1, 1);
}

static inline bool vx_d3d12_resize_surface(vx_d3d12_ctx* c, uint32_t w, uint32_t h) {
    if (!c) return false;
    if (w == 0 || h == 0) return true;
    c->swap_w = w;
    c->swap_h = h;
    if (c->child_hwnd) MoveWindow(c->child_hwnd, 0, 0, (int)w, (int)h, FALSE);
    if (!c->swapchain) return true;
    vx_d3d12_wait_idle(c);
    for (uint32_t i = 0; i < VX_D3D12_SWAP_BUFFERS; i++) {
        if (c->swap_res[i]) { ID3D12Resource_Release(c->swap_res[i]); c->swap_res[i] = NULL; }
    }
    if (FAILED(IDXGISwapChain3_ResizeBuffers(c->swapchain, VX_D3D12_SWAP_BUFFERS, w, h, DXGI_FORMAT_R8G8B8A8_UNORM, 0))) return false;
    return vx_d3d12_rebuild_swap_rtvs(c);
}

static inline bool vx_d3d12_acquire_frame(vx_d3d12_ctx* c, uint32_t* out_idx) {
    if (!c || !out_idx) return false;
    if (!c->swapchain) { *out_idx = 0; return true; }
    *out_idx = IDXGISwapChain3_GetCurrentBackBufferIndex(c->swapchain);
    return true;
}

static inline bool vx_d3d12_present(vx_d3d12_ctx* c) {
    if (!c) return false;
    if (!c->swapchain) return true;
    UINT sync = (c->present_mode == 2u) ? 0u : 1u;
    HRESULT hr = IDXGISwapChain3_Present(c->swapchain, sync, 0);
    return SUCCEEDED(hr);
}

/* ----- Submission timeline ----- */

static inline void vx_d3d12_release_temps(vx_d3d12_cmdlist* L) {
    for (uint32_t i = 0; i < L->temp_count; i++) ID3D12Resource_Release(L->temps[i]);
    L->temp_count = 0;
}

/* Highest finished submission; frees the command lists the GPU is done with. */
static inline uint64_t vx_d3d12_completed_value(vx_d3d12_ctx* c) {
    if (!c || !c->sub_fence) return 0;
    uint64_t done = ID3D12Fence_GetCompletedValue(c->sub_fence);
    if (done > c->submitted) done = c->submitted; /* UINT64_MAX once the device is removed */
    for (uint32_t i = 0; i < VX_D3D_MAX_LISTS; i++) {
        vx_d3d12_cmdlist* L = c->lists[i];
        if (L && L->state == 2 && L->value <= done) {
            vx_d3d12_release_temps(L);
            L->state = 0;
        }
    }
    return done;
}

/* Returns 0 = done, 1 = timed out, 2 = never submitted. */
static inline uint32_t vx_d3d12_wait_value(vx_d3d12_ctx* c, uint64_t value, uint64_t timeout_ns) {
    if (!c || value > c->submitted) return 2;
    if (vx_d3d12_completed_value(c) >= value) return 0;
    bool forever = timeout_ns == UINT64_MAX;
    uint64_t timeout_ms = forever ? 0 : timeout_ns / 1000000u + (timeout_ns % 1000000u ? 1u : 0u);
    uint64_t start = GetTickCount64();
    if (FAILED(ID3D12Fence_SetEventOnCompletion(c->sub_fence, value, c->sub_event))) return 1;
    /* The event is shared by every wait, so an earlier one that timed out may still signal it. */
    while (vx_d3d12_completed_value(c) < value) {
        DWORD ms = INFINITE;
        if (!forever) {
            uint64_t elapsed = GetTickCount64() - start;
            if (elapsed >= timeout_ms) return 1;
            uint64_t left = timeout_ms - elapsed;
            ms = left > 0x7FFFFFFFu ? 0x7FFFFFFFu : (DWORD)left;
        }
        if (WaitForSingleObject(c->sub_event, ms) == WAIT_FAILED) return 1;
    }
    return 0;
}

/* ----- Command lists ----- */

static inline vx_d3d12_cmdlist* vx_d3d12_list(vx_d3d12_ctx* c, uint32_t cmd) {
    uint32_t idx = cmd & 0xFFu;
    if (!c || idx == 0 || idx > VX_D3D_MAX_LISTS) return NULL;
    vx_d3d12_cmdlist* L = c->lists[idx - 1];
    if (!L || L->state != 1 || L->gen != (cmd >> 8)) return NULL;
    return L;
}

static inline void vx_d3d12_free_list(vx_d3d12_cmdlist* L) {
    if (!L) return;
    vx_d3d12_release_temps(L);
    for (uint32_t i = 0; i < L->page_count; i++) {
        if (L->pages[i].upload) ID3D12Resource_Release(L->pages[i].upload);
        if (L->pages[i].srv_heap) ID3D12DescriptorHeap_Release(L->pages[i].srv_heap);
        if (L->pages[i].smp_heap) ID3D12DescriptorHeap_Release(L->pages[i].smp_heap);
    }
    free(L->pages);
    free(L->temps);
    free(L->qops);
    if (L->cl4) ID3D12GraphicsCommandList4_Release(L->cl4);
    if (L->cl) ID3D12GraphicsCommandList_Release(L->cl);
    if (L->alloc) ID3D12CommandAllocator_Release(L->alloc);
    free(L);
}

static inline uint32_t vx_d3d12_cmd_begin(vx_d3d12_ctx* c) {
    if (!c || !c->dev) return 0;
    (void)vx_d3d12_completed_value(c);
    int32_t slot = -1;
    for (int attempt = 0; attempt < 2 && slot < 0; attempt++) {
        for (uint32_t i = 0; i < VX_D3D_MAX_LISTS && slot < 0; i++) {
            if (!c->lists[i] || c->lists[i]->state == 0) slot = (int32_t)i;
        }
        if (slot < 0) {
            /* Every list is recording or in flight: wait for the oldest one in flight. */
            uint64_t oldest = UINT64_MAX;
            for (uint32_t i = 0; i < VX_D3D_MAX_LISTS; i++) {
                if (c->lists[i]->state == 2 && c->lists[i]->value < oldest) oldest = c->lists[i]->value;
            }
            if (oldest == UINT64_MAX || vx_d3d12_wait_value(c, oldest, UINT64_MAX) != 0) return 0;
        }
    }
    if (slot < 0) return 0;

    vx_d3d12_cmdlist* L = c->lists[slot];
    if (!L) {
        L = (vx_d3d12_cmdlist*)calloc(1, sizeof(*L));
        if (!L) return 0;
        if (FAILED(ID3D12Device_CreateCommandAllocator(c->dev, D3D12_COMMAND_LIST_TYPE_DIRECT, &VX_D3D12_IID_ID3D12CommandAllocator, (void**)&L->alloc)) ||
            FAILED(ID3D12Device_CreateCommandList(c->dev, 0, D3D12_COMMAND_LIST_TYPE_DIRECT, L->alloc, NULL, &VX_D3D12_IID_ID3D12GraphicsCommandList, (void**)&L->cl))) {
            vx_d3d12_free_list(L);
            return 0;
        }
        ID3D12GraphicsCommandList_QueryInterface(L->cl, &VX_D3D12_IID_ID3D12GraphicsCommandList4, (void**)&L->cl4);
        ID3D12GraphicsCommandList_Close(L->cl);
        c->lists[slot] = L;
    }
    if (FAILED(ID3D12CommandAllocator_Reset(L->alloc)) || FAILED(ID3D12GraphicsCommandList_Reset(L->cl, L->alloc, NULL))) return 0;

    L->gen = (L->gen % 0xFFFFFFu) + 1u;
    L->state = 1;
    L->value = 0;
    L->draw_cursor = 0;
    L->heap_page = UINT32_MAX;
    L->qop_count = 0;
    for (uint32_t i = 0; i < L->touched_count; i++) {
        L->buf_state[L->touched[i]] = D3D12_RESOURCE_STATE_COMMON;
        L->is_touched[L->touched[i]] = false;
    }
    L->touched_count = 0;
    L->bound_pipe = 0;
    memset(L->vertex, 0, sizeof(L->vertex));
    L->push_len = 0;
    L->in_pass = false;
    L->pass_color = L->pass_resolve = L->pass_depth = 0;
    L->debug_depth = 0;
    return (L->gen << 8) | (uint32_t)(slot + 1);
}

static inline void vx_d3d12_cmd_discard(vx_d3d12_ctx* c, uint32_t cmd) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L) return;
    ID3D12GraphicsCommandList_Close(L->cl);
    vx_d3d12_release_temps(L);
    L->state = 0;
}

static inline bool vx_d3d12_add_temp(vx_d3d12_cmdlist* L, ID3D12Resource* res) {
    if (L->temp_count == L->temp_cap) {
        uint32_t cap = L->temp_cap ? L->temp_cap * 2 : 16;
        ID3D12Resource** grown = (ID3D12Resource**)realloc(L->temps, cap * sizeof(*grown));
        if (!grown) return false;
        L->temps = grown;
        L->temp_cap = cap;
    }
    L->temps[L->temp_count++] = res;
    return true;
}

/* A buffer that lives until the list has finished on the GPU. */
static inline ID3D12Resource* vx_d3d12_temp_buf(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, size_t bytes,
                                                D3D12_HEAP_TYPE heap, D3D12_RESOURCE_STATES state) {
    ID3D12Resource* res = vx_d3d12_alloc_buf_res(c, bytes, heap, D3D12_RESOURCE_FLAG_NONE, state);
    if (!res) return NULL;
    if (!vx_d3d12_add_temp(L, res)) {
        ID3D12Resource_Release(res);
        return NULL;
    }
    return res;
}

/* Moves buffer `slot` into `state` within this list. */
static inline void vx_d3d12_buf_use(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, uint32_t slot, D3D12_RESOURCE_STATES state) {
    if (L->buf_state[slot] == state) return;
    vx_d3d12_barrier_all(L->cl, c->buffers[slot].res, L->buf_state[slot], state);
    L->buf_state[slot] = state;
    if (!L->is_touched[slot]) {
        L->is_touched[slot] = true;
        L->touched[L->touched_count++] = (uint16_t)slot;
    }
}

static inline void vx_d3d12_use_buffer(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, const vx_d3d12_buf_slot* b, D3D12_RESOURCE_STATES state) {
    vx_d3d12_buf_use(c, L, (uint32_t)(b - c->buffers), state);
}

/* Reserves the per-draw memory of the next draw or dispatch and binds its descriptor heaps. */
static inline bool vx_d3d12_next_draw(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, vx_d3d12_page** out_page, uint32_t* out_idx) {
    uint32_t p = L->draw_cursor / VX_D3D12_DRAWS_PER_PAGE;
    if (p >= L->page_count) {
        vx_d3d12_page* grown = (vx_d3d12_page*)realloc(L->pages, (L->page_count + 1) * sizeof(*grown));
        if (!grown) return false;
        L->pages = grown;
        vx_d3d12_page pg;
        memset(&pg, 0, sizeof(pg));
        D3D12_DESCRIPTOR_HEAP_DESC hd;
        memset(&hd, 0, sizeof(hd));
        hd.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
        hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        hd.NumDescriptors = VX_D3D12_DRAWS_PER_PAGE * VX_D3D12_PER_DRAW_SRV_UAV;
        bool ok = SUCCEEDED(ID3D12Device_CreateDescriptorHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12DescriptorHeap, (void**)&pg.srv_heap));
        hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER;
        hd.NumDescriptors = VX_D3D12_DRAWS_PER_PAGE * VX_D3D12_TABLE_SLOTS;
        ok = ok && SUCCEEDED(ID3D12Device_CreateDescriptorHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12DescriptorHeap, (void**)&pg.smp_heap));
        if (ok) pg.upload = vx_d3d12_alloc_buf_res(c, VX_D3D12_DRAWS_PER_PAGE * 256u, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        D3D12_RANGE none = { 0, 0 };
        ok = ok && pg.upload && SUCCEEDED(ID3D12Resource_Map(pg.upload, 0, &none, (void**)&pg.mapped));
        if (!ok) {
            if (pg.upload) ID3D12Resource_Release(pg.upload);
            if (pg.srv_heap) ID3D12DescriptorHeap_Release(pg.srv_heap);
            if (pg.smp_heap) ID3D12DescriptorHeap_Release(pg.smp_heap);
            return false;
        }
        L->pages[L->page_count++] = pg;
    }
    if (L->heap_page != p) {
        ID3D12DescriptorHeap* heaps[2] = { L->pages[p].srv_heap, L->pages[p].smp_heap };
        ID3D12GraphicsCommandList_SetDescriptorHeaps(L->cl, 2, heaps);
        L->heap_page = p;
    }
    *out_page = &L->pages[p];
    *out_idx = L->draw_cursor % VX_D3D12_DRAWS_PER_PAGE;
    L->draw_cursor++;
    return true;
}

/* ----- Render passes ----- */

static inline void vx_d3d12_cmd_end_render_pass(vx_d3d12_ctx* c, uint32_t cmd);

static inline void vx_d3d12_cmd_begin_render_pass(vx_d3d12_ctx* c, uint32_t cmd, const vx_d3d_pass_in* p) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || !p) return;
    if (L->in_pass) vx_d3d12_cmd_end_render_pass(c, cmd);

    D3D12_CPU_DESCRIPTOR_HANDLE rtv;
    bool has_rtv = false;
    uint32_t w = c->swap_w > 0 ? c->swap_w : 16;
    uint32_t h = c->swap_h > 0 ? c->swap_h : 16;

    if ((p->color_tex & 0xFF000000u) == VX_D3D12_SWAPCHAIN_TEX_BASE) {
        uint32_t idx = p->color_tex & 0x00FFFFFFu;
        if (idx < VX_D3D12_SWAP_BUFFERS && c->swap_res[idx]) {
            vx_d3d12_barrier_all(L->cl, c->swap_res[idx], D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET);
            rtv = vx_d3d12_cpu_handle(c->rtv_heap, c->rtv_inc, idx);
            has_rtv = true;
            L->pass_color = p->color_tex;
        }
    } else {
        vx_d3d12_tex_slot* t = vx_d3d12_tex(c, p->color_tex);
        if (t && t->rtv_idx != 0xFFFFFFFFu) {
            vx_d3d12_barrier_all(L->cl, t->res, t->resting, D3D12_RESOURCE_STATE_RENDER_TARGET);
            rtv = vx_d3d12_cpu_handle(c->rtv_heap, c->rtv_inc, t->rtv_idx);
            has_rtv = true;
            w = t->width;
            h = t->height;
            L->pass_color = p->color_tex;
        }
    }

    D3D12_CPU_DESCRIPTOR_HANDLE dsv;
    bool has_dsv = false;
    bool has_stencil = false;
    vx_d3d12_tex_slot* dt = vx_d3d12_tex(c, p->depth_tex);
    if (dt && dt->dsv_idx != 0xFFFFFFFFu) {
        vx_d3d12_barrier_all(L->cl, dt->res, dt->resting, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        dsv = vx_d3d12_cpu_handle(c->dsv_heap, c->dsv_inc, dt->dsv_idx);
        has_dsv = true;
        has_stencil = dt->fmt.stencil;
        L->pass_depth = p->depth_tex;
        if (!has_rtv) { w = dt->width; h = dt->height; }
    }
    L->pass_resolve = p->resolve_tex;
    L->in_pass = true;

    ID3D12GraphicsCommandList_OMSetRenderTargets(L->cl, has_rtv ? 1 : 0, has_rtv ? &rtv : NULL, FALSE, has_dsv ? &dsv : NULL);
    if (has_rtv && p->color_load == 0) {
        float col[4] = { p->r, p->g, p->b, p->a };
        ID3D12GraphicsCommandList_ClearRenderTargetView(L->cl, rtv, col, 0, NULL);
    }
    if (has_dsv) {
        D3D12_CLEAR_FLAGS flags = (D3D12_CLEAR_FLAGS)0;
        if (p->depth_load == 0) flags = (D3D12_CLEAR_FLAGS)(flags | D3D12_CLEAR_FLAG_DEPTH);
        if (has_stencil && p->stencil_load == 0) flags = (D3D12_CLEAR_FLAGS)(flags | D3D12_CLEAR_FLAG_STENCIL);
        if (flags) ID3D12GraphicsCommandList_ClearDepthStencilView(L->cl, dsv, flags, p->clear_depth, (UINT8)p->clear_stencil, 0, NULL);
    }

    D3D12_VIEWPORT vp = { 0.0f, 0.0f, (float)w, (float)h, 0.0f, 1.0f };
    D3D12_RECT sc = { 0, 0, (LONG)w, (LONG)h };
    ID3D12GraphicsCommandList_RSSetViewports(L->cl, 1, &vp);
    ID3D12GraphicsCommandList_RSSetScissorRects(L->cl, 1, &sc);
}

/* MSAA resolve at the end of a pass; the target must have the source's format and size. */
static inline void vx_d3d12_resolve(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, uint32_t src_handle, uint32_t dst_handle) {
    vx_d3d12_tex_slot* s = vx_d3d12_tex(c, src_handle);
    if (!s || s->samples <= 1) return;
    ID3D12Resource* dst = NULL;
    D3D12_RESOURCE_STATES dst_rest = D3D12_RESOURCE_STATE_PRESENT;
    if ((dst_handle & 0xFF000000u) == VX_D3D12_SWAPCHAIN_TEX_BASE) {
        uint32_t idx = dst_handle & 0x00FFFFFFu;
        if (idx >= VX_D3D12_SWAP_BUFFERS || s->fmt.view != DXGI_FORMAT_R8G8B8A8_UNORM) return;
        if (s->width != c->swap_w || s->height != c->swap_h) return;
        dst = c->swap_res[idx];
    } else {
        vx_d3d12_tex_slot* d = vx_d3d12_tex(c, dst_handle);
        if (!d || d->samples > 1 || d->fmt_code != s->fmt_code || d->width != s->width || d->height != s->height) return;
        dst = d->res;
        dst_rest = d->resting;
    }
    if (!dst) return;
    vx_d3d12_barrier_all(L->cl, s->res, s->resting, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
    vx_d3d12_barrier_sub(L->cl, dst, 0, dst_rest, D3D12_RESOURCE_STATE_RESOLVE_DEST);
    ID3D12GraphicsCommandList_ResolveSubresource(L->cl, dst, 0, s->res, 0, s->fmt.view);
    vx_d3d12_barrier_sub(L->cl, dst, 0, D3D12_RESOURCE_STATE_RESOLVE_DEST, dst_rest);
    vx_d3d12_barrier_all(L->cl, s->res, D3D12_RESOURCE_STATE_RESOLVE_SOURCE, s->resting);
}

static inline void vx_d3d12_cmd_end_render_pass(vx_d3d12_ctx* c, uint32_t cmd) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || !L->in_pass) return;
    if ((L->pass_color & 0xFF000000u) == VX_D3D12_SWAPCHAIN_TEX_BASE) {
        uint32_t idx = L->pass_color & 0x00FFFFFFu;
        if (idx < VX_D3D12_SWAP_BUFFERS && c->swap_res[idx]) {
            vx_d3d12_barrier_all(L->cl, c->swap_res[idx], D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT);
        }
    } else {
        vx_d3d12_tex_slot* t = vx_d3d12_tex(c, L->pass_color);
        if (t) vx_d3d12_barrier_all(L->cl, t->res, D3D12_RESOURCE_STATE_RENDER_TARGET, t->resting);
    }
    vx_d3d12_tex_slot* dt = vx_d3d12_tex(c, L->pass_depth);
    if (dt) vx_d3d12_barrier_all(L->cl, dt->res, D3D12_RESOURCE_STATE_DEPTH_WRITE, dt->resting);
    if (L->pass_resolve != 0) vx_d3d12_resolve(c, L, L->pass_color, L->pass_resolve);
    L->pass_color = L->pass_resolve = L->pass_depth = 0;
    L->in_pass = false;
}

static inline void vx_d3d12_cmd_set_viewport(vx_d3d12_ctx* c, uint32_t cmd, float x, float y, float w, float h, float min_d, float max_d) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L) return;
    D3D12_VIEWPORT vp = { x, y, w, h, min_d, max_d };
    ID3D12GraphicsCommandList_RSSetViewports(L->cl, 1, &vp);
}

static inline void vx_d3d12_cmd_set_scissor(vx_d3d12_ctx* c, uint32_t cmd, int32_t x, int32_t y, uint32_t w, uint32_t h) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L) return;
    D3D12_RECT sc = { (LONG)x, (LONG)y, (LONG)(x + (int32_t)w), (LONG)(y + (int32_t)h) };
    ID3D12GraphicsCommandList_RSSetScissorRects(L->cl, 1, &sc);
}

static inline void vx_d3d12_cmd_set_stencil_reference(vx_d3d12_ctx* c, uint32_t cmd, uint32_t reference) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (L) ID3D12GraphicsCommandList_OMSetStencilRef(L->cl, reference);
}

/* ----- Pipelines, push constants & draws ----- */

static inline const vx_d3d12_pipe_slot* vx_d3d12_pipe(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->pipe_count || !c->pipes[slot].alive) return NULL;
    return &c->pipes[slot];
}

static inline void vx_d3d12_apply_pipeline(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, const vx_d3d12_pipe_slot* ps) {
    if (ps->is_compute) {
        ID3D12GraphicsCommandList_SetComputeRootSignature(L->cl, c->root_sig);
        ID3D12GraphicsCommandList_SetPipelineState(L->cl, ps->pso);
    } else {
        ID3D12GraphicsCommandList_SetGraphicsRootSignature(L->cl, c->root_sig);
        ID3D12GraphicsCommandList_SetPipelineState(L->cl, ps->pso);
        ID3D12GraphicsCommandList_IASetPrimitiveTopology(L->cl, ps->topology);
    }
}

/* Sets vertex slot `slot_idx` with the stride of the bound raster pipeline, if there is one. */
static inline void vx_d3d12_apply_vertex_buffer(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L, uint32_t slot_idx) {
    const vx_d3d12_pipe_slot* ps = vx_d3d12_pipe(c, L->bound_pipe);
    vx_d3d12_buf_slot* b = vx_d3d12_buf(c, L->vertex[slot_idx].buffer);
    if (!ps || ps->is_compute || !b) return;
    size_t offset = L->vertex[slot_idx].offset;
    vx_d3d12_use_buffer(c, L, b, D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER);
    D3D12_VERTEX_BUFFER_VIEW vbv;
    vbv.BufferLocation = ID3D12Resource_GetGPUVirtualAddress(b->res) + (UINT64)offset;
    vbv.SizeInBytes = (UINT)(b->size > offset ? b->size - offset : 0);
    vbv.StrideInBytes = ps->vertex_stride;
    ID3D12GraphicsCommandList_IASetVertexBuffers(L->cl, slot_idx, 1, &vbv);
}

static inline void vx_d3d12_cmd_bind_pipeline(vx_d3d12_ctx* c, uint32_t cmd, uint32_t handle) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    const vx_d3d12_pipe_slot* ps = vx_d3d12_pipe(c, handle);
    if (!L || !ps) return;
    L->bound_pipe = handle;
    vx_d3d12_apply_pipeline(c, L, ps);
    for (uint32_t i = 0; i < VX_D3D_VERTEX_SLOTS; i++) vx_d3d12_apply_vertex_buffer(c, L, i);
}

/* Writes the list's push constants and the descriptors they name into fresh per-draw memory. */
static inline void vx_d3d12_apply_push(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L) {
    const vx_d3d12_pipe_slot* ps = vx_d3d12_pipe(c, L->bound_pipe);
    if (!ps || L->push_len == 0) return;
    vx_d3d12_page* pg = NULL;
    uint32_t draw_idx = 0;
    if (!vx_d3d12_next_draw(c, L, &pg, &draw_idx)) return;
    size_t len = L->push_len;

    memcpy(pg->mapped + (size_t)draw_idx * 256u, L->push, 256u);
    D3D12_GPU_VIRTUAL_ADDRESS cbv_addr = ID3D12Resource_GetGPUVirtualAddress(pg->upload) + (UINT64)draw_idx * 256u;

    uint32_t srv_base  = draw_idx * VX_D3D12_PER_DRAW_SRV_UAV;
    uint32_t uav_base  = srv_base + VX_D3D12_TABLE_SLOTS;
    uint32_t tlas_base = uav_base + VX_D3D12_TABLE_SLOTS;
    uint32_t smp_base  = draw_idx * VX_D3D12_TABLE_SLOTS;

    uint32_t srv_src[VX_D3D12_TABLE_SLOTS];
    uint32_t uav_src[VX_D3D12_TABLE_SLOTS];
    uint32_t smp_src[VX_D3D12_TABLE_SLOTS];
    uint32_t tlas_src[VX_D3D12_TLAS_SLOTS];
    for (uint32_t k = 0; k < VX_D3D12_TABLE_SLOTS; k++) {
        srv_src[k] = c->null_srv_idx;
        uav_src[k] = c->null_uav_idx;
        smp_src[k] = c->null_smp_idx;
    }
    for (uint32_t k = 0; k < VX_D3D12_TLAS_SLOTS; k++) {
        tlas_src[k] = c->null_tlas_idx;
    }

    for (size_t i = 0; i < ps->binding_count; i++) {
        const vx_gpu_handle_binding* b = &ps->bindings[i];
        if ((size_t)b->offset + 4 > len) continue;
        uint32_t handle = 0;
        memcpy(&handle, L->push + b->offset, 4);
        if (handle == 0) continue;
        uint32_t rslot = (handle & 0x00FFFFFFu) - 1;
        if (b->kind == VX_GPU_BINDING_TEXTURE && b->slot < VX_D3D12_TABLE_SLOTS) {
            vx_d3d12_tex_slot* t = vx_d3d12_tex(c, handle);
            if (t) srv_src[b->slot] = t->srv_cpu_idx;
        } else if (b->kind == VX_GPU_BINDING_SAMPLER && b->slot < VX_D3D12_TABLE_SLOTS) {
            if (rslot < c->smp_count && c->samplers[rslot].alive) {
                smp_src[b->slot] = c->samplers[rslot].smp_cpu_idx;
            }
        } else if (b->kind == VX_GPU_BINDING_BUFFER && b->slot < VX_D3D12_TABLE_SLOTS) {
            if (rslot < c->buf_count && c->buffers[rslot].alive) {
                vx_d3d12_buf_use(c, L, rslot, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
                uav_src[b->slot] = c->buffers[rslot].uav_cpu_idx;
            }
        } else if (b->kind == VX_GPU_BINDING_TLAS && b->slot < VX_D3D12_TLAS_SLOTS) {
            if (rslot < c->tlas_count && c->tlases[rslot].alive) {
                tlas_src[b->slot] = c->tlases[rslot].srv_cpu_idx;
            }
        }
    }

    for (uint32_t k = 0; k < VX_D3D12_TABLE_SLOTS; k++) {
        ID3D12Device_CopyDescriptorsSimple(c->dev, 1,
            vx_d3d12_cpu_handle(pg->srv_heap, c->srv_inc, srv_base + k),
            vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, srv_src[k]),
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        ID3D12Device_CopyDescriptorsSimple(c->dev, 1,
            vx_d3d12_cpu_handle(pg->srv_heap, c->srv_inc, uav_base + k),
            vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, uav_src[k]),
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        ID3D12Device_CopyDescriptorsSimple(c->dev, 1,
            vx_d3d12_cpu_handle(pg->smp_heap, c->smp_inc, smp_base + k),
            vx_d3d12_cpu_handle(c->cpu_smp_heap, c->smp_inc, smp_src[k]),
            D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
    }
    for (uint32_t k = 0; k < VX_D3D12_TLAS_SLOTS; k++) {
        ID3D12Device_CopyDescriptorsSimple(c->dev, 1,
            vx_d3d12_cpu_handle(pg->srv_heap, c->srv_inc, tlas_base + k),
            vx_d3d12_cpu_handle(c->cpu_srv_uav_heap, c->srv_inc, tlas_src[k]),
            D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
    }

    if (ps->is_compute) {
        ID3D12GraphicsCommandList_SetComputeRootConstantBufferView(L->cl, 0, cbv_addr);
        ID3D12GraphicsCommandList_SetComputeRootDescriptorTable(L->cl, 1, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, srv_base));
        ID3D12GraphicsCommandList_SetComputeRootDescriptorTable(L->cl, 2, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, uav_base));
        ID3D12GraphicsCommandList_SetComputeRootDescriptorTable(L->cl, 3, vx_d3d12_gpu_handle(pg->smp_heap, c->smp_inc, smp_base));
        ID3D12GraphicsCommandList_SetComputeRootDescriptorTable(L->cl, 4, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, tlas_base));
    } else {
        ID3D12GraphicsCommandList_SetGraphicsRootConstantBufferView(L->cl, 0, cbv_addr);
        ID3D12GraphicsCommandList_SetGraphicsRootDescriptorTable(L->cl, 1, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, srv_base));
        ID3D12GraphicsCommandList_SetGraphicsRootDescriptorTable(L->cl, 2, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, uav_base));
        ID3D12GraphicsCommandList_SetGraphicsRootDescriptorTable(L->cl, 3, vx_d3d12_gpu_handle(pg->smp_heap, c->smp_inc, smp_base));
        ID3D12GraphicsCommandList_SetGraphicsRootDescriptorTable(L->cl, 4, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, tlas_base));
    }
}

static inline void vx_d3d12_cmd_push_constants(vx_d3d12_ctx* c, uint32_t cmd, const uint8_t* data, size_t len) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || !data || len == 0) return;
    if (len > 256u) len = 256u;
    memset(L->push, 0, sizeof(L->push));
    memcpy(L->push, data, len);
    L->push_len = (uint32_t)len;
    vx_d3d12_apply_push(c, L);
}

static inline void vx_d3d12_cmd_bind_vertex_buffer(vx_d3d12_ctx* c, uint32_t cmd, uint32_t slot_idx, uint32_t handle, size_t offset) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || slot_idx >= VX_D3D_VERTEX_SLOTS) return;
    L->vertex[slot_idx].buffer = handle;
    L->vertex[slot_idx].offset = offset;
    vx_d3d12_apply_vertex_buffer(c, L, slot_idx);
}

static inline void vx_d3d12_cmd_bind_index_buffer(vx_d3d12_ctx* c, uint32_t cmd, uint32_t handle, size_t offset, uint32_t is_u16) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_buf_slot* b = vx_d3d12_buf(c, handle);
    if (!L || !b) return;
    vx_d3d12_use_buffer(c, L, b, D3D12_RESOURCE_STATE_INDEX_BUFFER);
    D3D12_INDEX_BUFFER_VIEW ibv;
    ibv.BufferLocation = ID3D12Resource_GetGPUVirtualAddress(b->res) + (UINT64)offset;
    ibv.SizeInBytes = (UINT)(b->size > offset ? b->size - offset : 0);
    ibv.Format = is_u16 ? DXGI_FORMAT_R16_UINT : DXGI_FORMAT_R32_UINT;
    ID3D12GraphicsCommandList_IASetIndexBuffer(L->cl, &ibv);
}

static inline void vx_d3d12_cmd_draw(vx_d3d12_ctx* c, uint32_t cmd, uint32_t vc, uint32_t ic, uint32_t fv, uint32_t fi) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (L) ID3D12GraphicsCommandList_DrawInstanced(L->cl, vc, ic, fv, fi);
}

static inline void vx_d3d12_cmd_draw_indexed(vx_d3d12_ctx* c, uint32_t cmd, uint32_t ic, uint32_t inst, uint32_t fi, int32_t vo, uint32_t finst) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (L) ID3D12GraphicsCommandList_DrawIndexedInstanced(L->cl, ic, inst, fi, vo, finst);
}

static inline void vx_d3d12_cmd_dispatch(vx_d3d12_ctx* c, uint32_t cmd, uint32_t gx, uint32_t gy, uint32_t gz) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (L) ID3D12GraphicsCommandList_Dispatch(L->cl, gx, gy, gz);
}

/* ----- Indirect draws & dispatch ----- */

static inline ID3D12CommandSignature* vx_d3d12_command_signature(vx_d3d12_ctx* c, uint32_t kind, uint32_t stride) {
    for (uint32_t i = 0; i < c->cmd_sig_count; i++) {
        if (c->cmd_sigs[i].kind == kind && c->cmd_sigs[i].stride == stride) return c->cmd_sigs[i].sig;
    }
    if (c->cmd_sig_count >= 32) return NULL;
    D3D12_INDIRECT_ARGUMENT_DESC arg;
    memset(&arg, 0, sizeof(arg));
    arg.Type = kind == 0 ? D3D12_INDIRECT_ARGUMENT_TYPE_DRAW
             : (kind == 1 ? D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED : D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH);
    D3D12_COMMAND_SIGNATURE_DESC sd;
    memset(&sd, 0, sizeof(sd));
    sd.ByteStride = stride;
    sd.NumArgumentDescs = 1;
    sd.pArgumentDescs = &arg;
    ID3D12CommandSignature* sig = NULL;
    if (FAILED(ID3D12Device_CreateCommandSignature(c->dev, &sd, NULL, &VX_D3D12_IID_ID3D12CommandSignature, (void**)&sig))) return NULL;
    c->cmd_sigs[c->cmd_sig_count].kind = kind;
    c->cmd_sigs[c->cmd_sig_count].stride = stride;
    c->cmd_sigs[c->cmd_sig_count].sig = sig;
    c->cmd_sig_count++;
    return sig;
}

static inline void vx_d3d12_cmd_execute_indirect(
    vx_d3d12_ctx* c, uint32_t cmd, uint32_t kind, uint32_t args, size_t offset,
    uint32_t draw_count, uint32_t stride, uint32_t count_buf, size_t count_offset
) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_buf_slot* ab = vx_d3d12_buf(c, args);
    if (!L || !ab || draw_count == 0) return;
    uint32_t record = kind == 0 ? 16u : (kind == 1 ? 20u : 12u);
    if (stride < record || stride % 4 || offset % 4) return;
    if ((uint64_t)offset + (uint64_t)(draw_count - 1) * stride + record > ab->alloc_size) return;
    vx_d3d12_buf_slot* cb = NULL;
    if (count_buf != 0) {
        cb = vx_d3d12_buf(c, count_buf);
        if (!cb || count_offset % 4 || (uint64_t)count_offset + 4 > cb->alloc_size) return;
    }
    ID3D12CommandSignature* sig = vx_d3d12_command_signature(c, kind, stride);
    if (!sig) return;
    vx_d3d12_use_buffer(c, L, ab, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT);
    if (cb) vx_d3d12_use_buffer(c, L, cb, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT);
    ID3D12GraphicsCommandList_ExecuteIndirect(L->cl, sig, draw_count, ab->res, (UINT64)offset, cb ? cb->res : NULL, (UINT64)count_offset);
}

static inline void vx_d3d12_cmd_draw_indirect(vx_d3d12_ctx* c, uint32_t cmd, bool indexed, uint32_t args, size_t offset,
                                              uint32_t draw_count, uint32_t stride, uint32_t count_buf, size_t count_offset) {
    vx_d3d12_cmd_execute_indirect(c, cmd, indexed ? 1u : 0u, args, offset, draw_count, stride, count_buf, count_offset);
}

static inline void vx_d3d12_cmd_dispatch_indirect(vx_d3d12_ctx* c, uint32_t cmd, uint32_t args, size_t offset) {
    vx_d3d12_cmd_execute_indirect(c, cmd, 2u, args, offset, 1, 12, 0, 0);
}

/* ----- Acceleration structure builds ----- */

static inline void vx_d3d12_cmd_build_blas(vx_d3d12_ctx* c, uint32_t cmd, uint32_t blas_handle) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || !L->cl4 || blas_handle == 0) return;
    uint32_t slot = (blas_handle & 0x00FFFFFFu) - 1;
    if (slot >= c->blas_count || !c->blases[slot].alive) return;
    vx_d3d12_blas_slot* b = &c->blases[slot];
    vx_d3d12_buf_slot* vb = vx_d3d12_buf(c, b->vert_buf_handle);
    if (!vb) return;

    vx_d3d12_use_buffer(c, L, vb, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);

    D3D12_RAYTRACING_GEOMETRY_DESC geom;
    memset(&geom, 0, sizeof(geom));
    geom.Type = D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES;
    geom.Flags = b->opaque ? D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE : D3D12_RAYTRACING_GEOMETRY_FLAG_NONE;
    geom.Triangles.VertexFormat = DXGI_FORMAT_R32G32B32_FLOAT;
    geom.Triangles.VertexCount = b->vert_count;
    geom.Triangles.VertexBuffer.StartAddress = ID3D12Resource_GetGPUVirtualAddress(vb->res);
    geom.Triangles.VertexBuffer.StrideInBytes = b->vert_stride;
    vx_d3d12_buf_slot* ib = vx_d3d12_buf(c, b->idx_buf_handle);
    if (ib && b->idx_count > 0) {
        vx_d3d12_use_buffer(c, L, ib, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        geom.Triangles.IndexFormat = DXGI_FORMAT_R32_UINT;
        geom.Triangles.IndexCount = b->idx_count;
        geom.Triangles.IndexBuffer = ID3D12Resource_GetGPUVirtualAddress(ib->res);
    }

    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC bd;
    memset(&bd, 0, sizeof(bd));
    bd.DestAccelerationStructureData = ID3D12Resource_GetGPUVirtualAddress(b->result_buf);
    bd.ScratchAccelerationStructureData = ID3D12Resource_GetGPUVirtualAddress(b->scratch_buf);
    bd.Inputs.Type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL;
    bd.Inputs.Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE;
    bd.Inputs.NumDescs = 1;
    bd.Inputs.DescsLayout = D3D12_ELEMENTS_LAYOUT_ARRAY;
    bd.Inputs.pGeometryDescs = &geom;

    /* An earlier build (possibly from another list in flight) may still use the scratch memory. */
    vx_d3d12_uav_barrier(L->cl, NULL);
    ID3D12GraphicsCommandList4_BuildRaytracingAccelerationStructure(L->cl4, &bd, 0, NULL);
    vx_d3d12_uav_barrier(L->cl, b->result_buf);
}

static inline void vx_d3d12_cmd_build_tlas(vx_d3d12_ctx* c, uint32_t cmd, uint32_t tlas_handle, const vx_d3d12_rt_inst_in* insts, size_t count) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || !L->cl4 || tlas_handle == 0) return;
    uint32_t slot = (tlas_handle & 0x00FFFFFFu) - 1;
    if (slot >= c->tlas_count || !c->tlases[slot].alive) return;
    vx_d3d12_tlas_slot* t = &c->tlases[slot];
    uint32_t n = (uint32_t)(count < t->max_instances ? count : t->max_instances);
    if (!insts) n = 0;

    /* Instance records are read when the GPU runs the build: each build gets its own copy. */
    ID3D12Resource* inst_buf = NULL;
    if (n > 0) {
        inst_buf = vx_d3d12_temp_buf(c, L, (size_t)n * sizeof(D3D12_RAYTRACING_INSTANCE_DESC), D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ);
        if (!inst_buf) return;
        D3D12_RAYTRACING_INSTANCE_DESC* dst = NULL;
        D3D12_RANGE none = { 0, 0 };
        if (FAILED(ID3D12Resource_Map(inst_buf, 0, &none, (void**)&dst))) return;
        for (uint32_t i = 0; i < n; i++) {
            memset(&dst[i], 0, sizeof(D3D12_RAYTRACING_INSTANCE_DESC));
            memcpy(dst[i].Transform, insts[i].transform, 12 * sizeof(float));
            dst[i].InstanceID = insts[i].custom_index & 0x00FFFFFFu;
            dst[i].InstanceMask = insts[i].mask;
            dst[i].InstanceContributionToHitGroupIndex = insts[i].sbt_offset & 0x00FFFFFFu;
            dst[i].Flags = D3D12_RAYTRACING_INSTANCE_FLAG_NONE;
            uint32_t bs = (insts[i].blas_handle & 0x00FFFFFFu) - 1;
            dst[i].AccelerationStructure = (bs < c->blas_count && c->blases[bs].alive)
                ? ID3D12Resource_GetGPUVirtualAddress(c->blases[bs].result_buf) : 0;
        }
        ID3D12Resource_Unmap(inst_buf, 0, NULL);
    }

    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC bd;
    memset(&bd, 0, sizeof(bd));
    bd.DestAccelerationStructureData = ID3D12Resource_GetGPUVirtualAddress(t->result_buf);
    bd.ScratchAccelerationStructureData = ID3D12Resource_GetGPUVirtualAddress(t->scratch_buf);
    bd.Inputs.Type = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL;
    bd.Inputs.Flags = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE;
    bd.Inputs.NumDescs = n;
    bd.Inputs.DescsLayout = D3D12_ELEMENTS_LAYOUT_ARRAY;
    bd.Inputs.InstanceDescs = inst_buf ? ID3D12Resource_GetGPUVirtualAddress(inst_buf) : 0;

    vx_d3d12_uav_barrier(L->cl, NULL);
    ID3D12GraphicsCommandList4_BuildRaytracingAccelerationStructure(L->cl4, &bd, 0, NULL);
    vx_d3d12_uav_barrier(L->cl, t->result_buf);
}

/* ----- Copies ----- */

static inline void vx_d3d12_cmd_copy_buffer(vx_d3d12_ctx* c, uint32_t cmd, uint32_t src, size_t src_off, uint32_t dst, size_t dst_off, size_t size) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_buf_slot* s = vx_d3d12_buf(c, src);
    vx_d3d12_buf_slot* d = vx_d3d12_buf(c, dst);
    if (!L || !s || !d || size == 0) return;
    if ((uint64_t)src_off + size > s->alloc_size || (uint64_t)dst_off + size > d->alloc_size) return;
    if (s == d) {
        /* One resource cannot be copy source and destination at once: go through a temporary. */
        ID3D12Resource* tmp = vx_d3d12_temp_buf(c, L, size, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
        if (!tmp) return;
        vx_d3d12_use_buffer(c, L, s, D3D12_RESOURCE_STATE_COPY_SOURCE);
        ID3D12GraphicsCommandList_CopyBufferRegion(L->cl, tmp, 0, s->res, (UINT64)src_off, (UINT64)size);
        vx_d3d12_barrier_all(L->cl, tmp, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        vx_d3d12_use_buffer(c, L, d, D3D12_RESOURCE_STATE_COPY_DEST);
        ID3D12GraphicsCommandList_CopyBufferRegion(L->cl, d->res, (UINT64)dst_off, tmp, 0, (UINT64)size);
        return;
    }
    vx_d3d12_use_buffer(c, L, s, D3D12_RESOURCE_STATE_COPY_SOURCE);
    vx_d3d12_use_buffer(c, L, d, D3D12_RESOURCE_STATE_COPY_DEST);
    ID3D12GraphicsCommandList_CopyBufferRegion(L->cl, d->res, (UINT64)dst_off, s->res, (UINT64)src_off, (UINT64)size);
}

/* D3D12 needs 256-byte row pitches and 512-byte offsets for texture footprints. Other layouts go
 * through a temporary buffer that is re-packed row by row on the GPU. */
static inline void vx_d3d12_cmd_buffer_texture(
    vx_d3d12_ctx* c, uint32_t cmd, uint32_t buf, size_t offset, uint32_t bytes_per_row, uint32_t rows_per_image,
    uint32_t tex, const vx_d3d_region_in* region, bool to_texture
) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_buf_slot* b = vx_d3d12_buf(c, buf);
    vx_d3d12_tex_slot* t = vx_d3d12_tex(c, tex);
    if (!L || L->in_pass || !b || !t || t->samples > 1) return;
    vx_d3d_shape shape = vx_d3d12_shape(t);
    vx_d3d_region r;
    if (!vx_d3d_resolve_region(&shape, region, &r)) return;
    if (t->fmt.depth && !vx_d3d_region_is_full(&r)) return;
    vx_d3d_buf_layout lay;
    if (!vx_d3d_buffer_layout(&t->fmt, &r, bytes_per_row, rows_per_image, &lay)) return;
    if ((uint64_t)offset + lay.total > b->alloc_size) return;

    D3D12_RESOURCE_STATES tex_state = to_texture ? D3D12_RESOURCE_STATE_COPY_DEST : D3D12_RESOURCE_STATE_COPY_SOURCE;
    vx_d3d12_use_buffer(c, L, b, to_texture ? D3D12_RESOURCE_STATE_COPY_SOURCE : D3D12_RESOURCE_STATE_COPY_DEST);
    vx_d3d12_barrier_all(L->cl, t->res, t->resting, tex_state);
    for (uint32_t layer = 0; layer < r.layers; layer++) {
        uint64_t base = (uint64_t)offset + (uint64_t)layer * lay.slices * lay.rows_per_image * lay.pitch;
        UINT sub = vx_d3d12_subresource(t, r.mip, r.base_layer + layer, 0);
        bool direct = lay.pitch % 256 == 0 && lay.pitch <= UINT32_MAX && base % 512 == 0 &&
                      (lay.slices == 1 || lay.rows_per_image == lay.rows);
        if (direct) {
            vx_d3d12_copy_footprint(L->cl, t, sub, &r, b->res, base, (uint32_t)lay.pitch, to_texture);
            continue;
        }
        uint32_t packed = vx_d3d_align(lay.row_bytes, 256);
        size_t tmp_size = (size_t)packed * lay.rows * lay.slices;
        ID3D12Resource* tmp = vx_d3d12_temp_buf(c, L, tmp_size, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON);
        if (!tmp) break;
        if (!to_texture) {
            vx_d3d12_copy_footprint(L->cl, t, sub, &r, tmp, 0, packed, false);
            vx_d3d12_barrier_all(L->cl, tmp, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
        }
        for (uint32_t z = 0; z < lay.slices; z++) {
            for (uint32_t y = 0; y < lay.rows; y++) {
                uint64_t user = base + ((uint64_t)z * lay.rows_per_image + y) * lay.pitch;
                uint64_t mine = ((uint64_t)z * lay.rows + y) * packed;
                if (to_texture) ID3D12GraphicsCommandList_CopyBufferRegion(L->cl, tmp, mine, b->res, user, lay.row_bytes);
                else ID3D12GraphicsCommandList_CopyBufferRegion(L->cl, b->res, user, tmp, mine, lay.row_bytes);
            }
        }
        if (to_texture) {
            vx_d3d12_barrier_all(L->cl, tmp, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE);
            vx_d3d12_copy_footprint(L->cl, t, sub, &r, tmp, 0, packed, true);
        }
    }
    vx_d3d12_barrier_all(L->cl, t->res, tex_state, t->resting);
}

static inline void vx_d3d12_cmd_copy_buffer_to_texture(vx_d3d12_ctx* c, uint32_t cmd, uint32_t buf, size_t offset,
    uint32_t bytes_per_row, uint32_t rows_per_image, uint32_t tex, const vx_d3d_region_in* r) {
    vx_d3d12_cmd_buffer_texture(c, cmd, buf, offset, bytes_per_row, rows_per_image, tex, r, true);
}

static inline void vx_d3d12_cmd_copy_texture_to_buffer(vx_d3d12_ctx* c, uint32_t cmd, uint32_t tex, const vx_d3d_region_in* r,
    uint32_t buf, size_t offset, uint32_t bytes_per_row, uint32_t rows_per_image) {
    vx_d3d12_cmd_buffer_texture(c, cmd, buf, offset, bytes_per_row, rows_per_image, tex, r, false);
}

static inline void vx_d3d12_cmd_copy_texture(vx_d3d12_ctx* c, uint32_t cmd, uint32_t src, const vx_d3d_region_in* sr,
                                             uint32_t dst, const vx_d3d_region_in* dr) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_tex_slot* s = vx_d3d12_tex(c, src);
    vx_d3d12_tex_slot* d = vx_d3d12_tex(c, dst);
    if (!L || L->in_pass || !s || !d || !sr || !dr) return;
    vx_d3d_shape ss = vx_d3d12_shape(s);
    vx_d3d_shape ds = vx_d3d12_shape(d);
    vx_d3d_region a, b;
    if (!vx_d3d_resolve_region(&ss, sr, &a)) return;
    vx_d3d_region_in dr2 = *dr;
    dr2.width = a.w; dr2.height = a.h; dr2.depth = a.d;
    dr2.layer_count = a.layers;
    if (!vx_d3d_resolve_region(&ds, &dr2, &b)) return;
    if (s->samples != d->samples || !vx_d3d_copy_compatible(s->fmt_code, d->fmt_code)) return;
    bool whole_only = s->fmt.depth || s->samples > 1;
    if (whole_only && (!vx_d3d_region_is_full(&a) || !vx_d3d_region_is_full(&b))) return;
    bool same = s == d;
    if (same && (s->fmt.depth || (a.mip == b.mip && a.base_layer < b.base_layer + b.layers && b.base_layer < a.base_layer + a.layers))) return;

    if (!same) {
        vx_d3d12_barrier_all(L->cl, s->res, s->resting, D3D12_RESOURCE_STATE_COPY_SOURCE);
        vx_d3d12_barrier_all(L->cl, d->res, d->resting, D3D12_RESOURCE_STATE_COPY_DEST);
    }
    uint32_t planes = s->fmt.stencil ? 2u : 1u;
    for (uint32_t layer = 0; layer < a.layers; layer++) {
        for (uint32_t plane = 0; plane < planes; plane++) {
            D3D12_TEXTURE_COPY_LOCATION from;
            memset(&from, 0, sizeof(from));
            from.pResource = s->res;
            from.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            from.SubresourceIndex = vx_d3d12_subresource(s, a.mip, a.base_layer + layer, plane);
            D3D12_TEXTURE_COPY_LOCATION to = from;
            to.pResource = d->res;
            to.SubresourceIndex = vx_d3d12_subresource(d, b.mip, b.base_layer + layer, plane);
            if (same) {
                vx_d3d12_barrier_sub(L->cl, s->res, from.SubresourceIndex, s->resting, D3D12_RESOURCE_STATE_COPY_SOURCE);
                vx_d3d12_barrier_sub(L->cl, s->res, to.SubresourceIndex, s->resting, D3D12_RESOURCE_STATE_COPY_DEST);
            }
            D3D12_BOX box = {
                a.x, a.y, a.z,
                a.x + vx_d3d_align(a.w, s->fmt.block), a.y + vx_d3d_align(a.h, s->fmt.block), a.z + a.d
            };
            bool whole = vx_d3d_region_is_full(&a);
            ID3D12GraphicsCommandList_CopyTextureRegion(L->cl, &to, b.x, b.y, b.z, &from, whole ? NULL : &box);
            if (same) {
                vx_d3d12_barrier_sub(L->cl, s->res, from.SubresourceIndex, D3D12_RESOURCE_STATE_COPY_SOURCE, s->resting);
                vx_d3d12_barrier_sub(L->cl, s->res, to.SubresourceIndex, D3D12_RESOURCE_STATE_COPY_DEST, s->resting);
            }
        }
    }
    if (!same) {
        vx_d3d12_barrier_all(L->cl, s->res, D3D12_RESOURCE_STATE_COPY_SOURCE, s->resting);
        vx_d3d12_barrier_all(L->cl, d->res, D3D12_RESOURCE_STATE_COPY_DEST, d->resting);
    }
}

/* ----- Blits & mip generation ----- */

static inline ID3DBlob* vx_d3d12_blit_shader(vx_d3d12_ctx* c, const char* entry, const char* target, bool volume) {
    D3D_SHADER_MACRO macros[2];
    memset(macros, 0, sizeof(macros));
    macros[0].Name = "VX_BLIT_3D";
    macros[0].Definition = "1";
    ID3DBlob* code = NULL;
    ID3DBlob* errs = NULL;
    HRESULT hr = c->fn_D3DCompile(VX_D3D_BLIT_HLSL, sizeof(VX_D3D_BLIT_HLSL) - 1, "vx_blit.hlsl", volume ? macros : NULL,
                                  NULL, entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL1, 0, &code, &errs);
    if (errs) ID3D10Blob_Release(errs);
    return SUCCEEDED(hr) ? code : NULL;
}

static inline bool vx_d3d12_blit_init(vx_d3d12_ctx* c) {
    if (c->blit_root_sig) return true;
    if (!c->blit_vs) c->blit_vs = vx_d3d12_blit_shader(c, "vs_main", "vs_5_0", false);
    if (!c->blit_ps[0]) c->blit_ps[0] = vx_d3d12_blit_shader(c, "ps_main", "ps_5_0", false);
    if (!c->blit_ps[1]) c->blit_ps[1] = vx_d3d12_blit_shader(c, "ps_main", "ps_5_0", true);
    if (!c->blit_vs || !c->blit_ps[0] || !c->blit_ps[1]) return false;

    D3D12_DESCRIPTOR_RANGE range = { D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 1, 0, 0, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND };
    D3D12_ROOT_PARAMETER params[2];
    memset(params, 0, sizeof(params));
    params[0].ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
    params[0].Constants.Num32BitValues = sizeof(vx_d3d_blit_consts) / 4;
    params[0].ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
    params[1].ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
    params[1].DescriptorTable.NumDescriptorRanges = 1;
    params[1].DescriptorTable.pDescriptorRanges = &range;
    params[1].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;

    D3D12_STATIC_SAMPLER_DESC smp[2];
    memset(smp, 0, sizeof(smp));
    for (int i = 0; i < 2; i++) {
        smp[i].Filter = i == 0 ? D3D12_FILTER_MIN_MAG_MIP_LINEAR : D3D12_FILTER_MIN_MAG_MIP_POINT;
        smp[i].AddressU = smp[i].AddressV = smp[i].AddressW = D3D12_TEXTURE_ADDRESS_MODE_CLAMP;
        smp[i].ComparisonFunc = D3D12_COMPARISON_FUNC_NEVER;
        smp[i].MaxLOD = D3D12_FLOAT32_MAX;
        smp[i].ShaderRegister = (UINT)i;
        smp[i].ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
    }
    D3D12_ROOT_SIGNATURE_DESC rsd;
    memset(&rsd, 0, sizeof(rsd));
    rsd.NumParameters = 2;
    rsd.pParameters = params;
    rsd.NumStaticSamplers = 2;
    rsd.pStaticSamplers = smp;

    ID3DBlob* sig = NULL;
    ID3DBlob* errs = NULL;
    HRESULT hr = c->fn_D3D12SerializeRootSignature(&rsd, D3D_ROOT_SIGNATURE_VERSION_1, &sig, &errs);
    if (errs) ID3D10Blob_Release(errs);
    if (FAILED(hr) || !sig) return false;
    hr = ID3D12Device_CreateRootSignature(c->dev, 0, ID3D10Blob_GetBufferPointer(sig), ID3D10Blob_GetBufferSize(sig), &VX_D3D12_IID_ID3D12RootSignature, (void**)&c->blit_root_sig);
    ID3D10Blob_Release(sig);
    return SUCCEEDED(hr);
}

static inline ID3D12PipelineState* vx_d3d12_blit_pipeline(vx_d3d12_ctx* c, DXGI_FORMAT format, bool volume) {
    for (uint32_t i = 0; i < c->blit_pso_count; i++) {
        if (c->blit_psos[i].format == format && c->blit_psos[i].volume == volume) return c->blit_psos[i].pso;
    }
    if (c->blit_pso_count >= 64 || !vx_d3d12_blit_init(c)) return NULL;
    D3D12_GRAPHICS_PIPELINE_STATE_DESC pd;
    memset(&pd, 0, sizeof(pd));
    pd.pRootSignature = c->blit_root_sig;
    pd.VS.pShaderBytecode = ID3D10Blob_GetBufferPointer(c->blit_vs);
    pd.VS.BytecodeLength = ID3D10Blob_GetBufferSize(c->blit_vs);
    pd.PS.pShaderBytecode = ID3D10Blob_GetBufferPointer(c->blit_ps[volume]);
    pd.PS.BytecodeLength = ID3D10Blob_GetBufferSize(c->blit_ps[volume]);
    pd.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL;
    pd.SampleMask = 0xFFFFFFFFu;
    pd.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
    pd.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    pd.RasterizerState.DepthClipEnable = TRUE;
    pd.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    pd.NumRenderTargets = 1;
    pd.RTVFormats[0] = format;
    pd.SampleDesc.Count = 1;
    ID3D12PipelineState* pso = NULL;
    if (FAILED(ID3D12Device_CreateGraphicsPipelineState(c->dev, &pd, &VX_D3D12_IID_ID3D12PipelineState, (void**)&pso))) return NULL;
    c->blit_psos[c->blit_pso_count].format = format;
    c->blit_psos[c->blit_pso_count].volume = volume;
    c->blit_psos[c->blit_pso_count].pso = pso;
    c->blit_pso_count++;
    return pso;
}

/* Draws region `a` of one source layer into region `b` of one destination layer (volumes: every
 * slice of `b`). Sources rest in a shader-readable state, so only the destination transitions. */
static inline void vx_d3d12_blit_layer(
    vx_d3d12_ctx* c, vx_d3d12_cmdlist* L,
    vx_d3d12_tex_slot* s, const vx_d3d_region* a, uint32_t src_layer,
    vx_d3d12_tex_slot* d, const vx_d3d_region* b, uint32_t dst_layer, bool point
) {
    bool volume = s->dim == 1;
    ID3D12PipelineState* pso = vx_d3d12_blit_pipeline(c, d->fmt.view, volume);
    if (!pso) return;
    UINT dst_sub = vx_d3d12_subresource(d, b->mip, dst_layer, 0);
    vx_d3d12_barrier_sub(L->cl, d->res, dst_sub, d->resting, D3D12_RESOURCE_STATE_RENDER_TARGET);
    uint32_t slices = d->dim == 1 ? b->d : 1u;
    for (uint32_t z = 0; z < slices; z++) {
        vx_d3d12_page* pg = NULL;
        uint32_t draw_idx = 0;
        if (!vx_d3d12_next_draw(c, L, &pg, &draw_idx)) break;
        uint32_t srv = draw_idx * VX_D3D12_PER_DRAW_SRV_UAV;

        D3D12_SHADER_RESOURCE_VIEW_DESC sd;
        memset(&sd, 0, sizeof(sd));
        sd.Format = s->fmt.view;
        sd.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
        if (volume) {
            sd.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE3D;
            sd.Texture3D.MostDetailedMip = a->mip;
            sd.Texture3D.MipLevels = 1;
        } else {
            sd.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
            sd.Texture2DArray.MostDetailedMip = a->mip;
            sd.Texture2DArray.MipLevels = 1;
            sd.Texture2DArray.FirstArraySlice = src_layer;
            sd.Texture2DArray.ArraySize = 1;
        }
        ID3D12Device_CreateShaderResourceView(c->dev, s->res, &sd, vx_d3d12_cpu_handle(pg->srv_heap, c->srv_inc, srv));
        /* RTV descriptors are read while recording, so one scratch slot serves every blit. */
        vx_d3d12_make_rtv(c, d, b->mip, d->dim == 1 ? b->z + z : dst_layer, VX_D3D12_BLIT_RTV);
        D3D12_CPU_DESCRIPTOR_HANDLE rtv = vx_d3d12_cpu_handle(c->rtv_heap, c->rtv_inc, VX_D3D12_BLIT_RTV);

        vx_d3d_blit_consts k;
        memset(&k, 0, sizeof(k));
        k.rect[0] = (float)a->x / (float)a->mip_w;
        k.rect[1] = (float)a->y / (float)a->mip_h;
        k.rect[2] = (float)a->w / (float)a->mip_w;
        k.rect[3] = (float)a->h / (float)a->mip_h;
        k.w_coord = ((float)a->z + ((float)z + 0.5f) * (float)a->d / (float)slices) / (float)a->mip_d;
        k.use_point = point ? 1.0f : 0.0f;

        ID3D12GraphicsCommandList_SetGraphicsRootSignature(L->cl, c->blit_root_sig);
        ID3D12GraphicsCommandList_SetPipelineState(L->cl, pso);
        ID3D12GraphicsCommandList_SetGraphicsRoot32BitConstants(L->cl, 0, sizeof(k) / 4, &k, 0);
        ID3D12GraphicsCommandList_SetGraphicsRootDescriptorTable(L->cl, 1, vx_d3d12_gpu_handle(pg->srv_heap, c->srv_inc, srv));
        ID3D12GraphicsCommandList_OMSetRenderTargets(L->cl, 1, &rtv, FALSE, NULL);
        D3D12_VIEWPORT vp = { (float)b->x, (float)b->y, (float)b->w, (float)b->h, 0.0f, 1.0f };
        D3D12_RECT sc = { (LONG)b->x, (LONG)b->y, (LONG)(b->x + b->w), (LONG)(b->y + b->h) };
        ID3D12GraphicsCommandList_RSSetViewports(L->cl, 1, &vp);
        ID3D12GraphicsCommandList_RSSetScissorRects(L->cl, 1, &sc);
        ID3D12GraphicsCommandList_IASetPrimitiveTopology(L->cl, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ID3D12GraphicsCommandList_DrawInstanced(L->cl, 3, 1, 0, 0);
    }
    vx_d3d12_barrier_sub(L->cl, d->res, dst_sub, D3D12_RESOURCE_STATE_RENDER_TARGET, d->resting);
}

/* Puts back the pipeline state a blit replaced. */
static inline void vx_d3d12_after_blit(vx_d3d12_ctx* c, vx_d3d12_cmdlist* L) {
    const vx_d3d12_pipe_slot* ps = vx_d3d12_pipe(c, L->bound_pipe);
    if (!ps) return;
    if (ps->is_compute) {
        ID3D12GraphicsCommandList_SetPipelineState(L->cl, ps->pso);
        /* The blit may have switched descriptor heaps: point the compute tables at fresh ones. */
        vx_d3d12_apply_push(c, L);
    } else {
        vx_d3d12_apply_pipeline(c, L, ps);
        vx_d3d12_apply_push(c, L);
    }
}

/* True when `t` can be drawn into / sampled by a blit. */
static inline bool vx_d3d12_blittable(const vx_d3d12_tex_slot* t) {
    return t->samples == 1 && t->fmt.block == 1 && !t->fmt.depth && t->fmt.view != DXGI_FORMAT_R32_UINT;
}

static inline void vx_d3d12_cmd_blit_texture(vx_d3d12_ctx* c, uint32_t cmd, uint32_t src, const vx_d3d_region_in* sr,
                                             uint32_t dst, const vx_d3d_region_in* dr, uint32_t filter) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_tex_slot* s = vx_d3d12_tex(c, src);
    vx_d3d12_tex_slot* d = vx_d3d12_tex(c, dst);
    if (!L || L->in_pass || !s || !d) return;
    if (!vx_d3d12_blittable(s) || !vx_d3d12_blittable(d) || d->rtv_idx == 0xFFFFFFFFu) return;
    vx_d3d_shape ss = vx_d3d12_shape(s);
    vx_d3d_shape ds = vx_d3d12_shape(d);
    vx_d3d_region a, b;
    if (!vx_d3d_resolve_region(&ss, sr, &a) || !vx_d3d_resolve_region(&ds, dr, &b)) return;
    if (a.layers != b.layers || (s->dim == 1) != (d->dim == 1)) return;
    if (s == d && a.mip == b.mip && a.base_layer < b.base_layer + b.layers && b.base_layer < a.base_layer + a.layers) return;
    for (uint32_t layer = 0; layer < a.layers; layer++) {
        vx_d3d12_blit_layer(c, L, s, &a, a.base_layer + layer, d, &b, b.base_layer + layer, filter != 0);
    }
    vx_d3d12_after_blit(c, L);
}

static inline void vx_d3d12_cmd_generate_mipmaps(vx_d3d12_ctx* c, uint32_t cmd, uint32_t tex) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_tex_slot* t = vx_d3d12_tex(c, tex);
    if (!L || L->in_pass || !t || t->mips < 2 || !vx_d3d12_blittable(t) || t->rtv_idx == 0xFFFFFFFFu) return;
    bool point = (vx_d3d12_format_support(c, t->fmt.view) & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE) == 0;
    vx_d3d_shape shape = vx_d3d12_shape(t);
    for (uint32_t m = 1; m < t->mips; m++) {
        for (uint32_t layer = 0; layer < t->layers; layer++) {
            vx_d3d_region_in from = { m - 1, layer, 1, 0, 0, 0, 0, 0, 0 };
            vx_d3d_region_in to = { m, layer, 1, 0, 0, 0, 0, 0, 0 };
            vx_d3d_region a, b;
            if (!vx_d3d_resolve_region(&shape, &from, &a) || !vx_d3d_resolve_region(&shape, &to, &b)) continue;
            vx_d3d12_blit_layer(c, L, t, &a, layer, t, &b, layer, point);
        }
    }
    vx_d3d12_after_blit(c, L);
}

/* ----- Barriers ----- */

static inline void vx_d3d12_cmd_barrier(vx_d3d12_ctx* c, uint32_t cmd) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (L) vx_d3d12_uav_barrier(L->cl, NULL);
}

/* Texture layouts follow the commands that use them, so only unordered-access writes need
 * synchronising here. Values are `gpu.backend.ResourceState` in declaration order. */
static inline void vx_d3d12_cmd_texture_barrier(vx_d3d12_ctx* c, uint32_t cmd, uint32_t tex, uint32_t before, uint32_t after) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_tex_slot* t = vx_d3d12_tex(c, tex);
    (void)after;
    if (L && t && before == 5u /* ShaderWrite */) vx_d3d12_uav_barrier(L->cl, NULL);
}

static inline void vx_d3d12_cmd_buffer_barrier(vx_d3d12_ctx* c, uint32_t cmd, uint32_t buf, uint32_t before, uint32_t after) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_buf_slot* b = vx_d3d12_buf(c, buf);
    if (!L || !b) return;
    D3D12_RESOURCE_STATES state = D3D12_RESOURCE_STATE_COMMON;
    switch (after) {
        case 4: case 5: state = D3D12_RESOURCE_STATE_UNORDERED_ACCESS; break; /* shaders use UAVs */
        case 6: state = D3D12_RESOURCE_STATE_COPY_SOURCE; break;
        case 7: state = D3D12_RESOURCE_STATE_COPY_DEST; break;
        case 9: state = D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT; break;
        case 10: state = D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER; break;
        case 11: state = D3D12_RESOURCE_STATE_INDEX_BUFFER; break;
        default: break;
    }
    /* Writes followed by more shader access need a UAV barrier; any other change of use is
     * synchronised by the state transition. */
    if (before == 5u && state == D3D12_RESOURCE_STATE_UNORDERED_ACCESS) vx_d3d12_uav_barrier(L->cl, b->res);
    vx_d3d12_use_buffer(c, L, b, state);
}

/* ----- Timestamp queries ----- */

static inline vx_d3d12_query_set* vx_d3d12_qs(vx_d3d12_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= VX_D3D_MAX_QUERY_SETS || !c->query_sets[slot].alive) return NULL;
    return &c->query_sets[slot];
}

static inline bool vx_d3d12_has_timestamps(const vx_d3d12_ctx* c) { return c && c->timestamp_frequency > 0; }

static inline void vx_d3d12_release_query_set(vx_d3d12_query_set* q) {
    if (q->heap) ID3D12QueryHeap_Release(q->heap);
    if (q->readback) ID3D12Resource_Release(q->readback);
    free(q->values);
    memset(q, 0, sizeof(*q));
}

static inline uint32_t vx_d3d12_create_query_set(vx_d3d12_ctx* c, uint32_t count) {
    if (!vx_d3d12_has_timestamps(c) || count == 0 || count > 4096) return 0;
    for (uint32_t i = 0; i < VX_D3D_MAX_QUERY_SETS; i++) {
        vx_d3d12_query_set* q = &c->query_sets[i];
        if (q->alive) continue;
        D3D12_QUERY_HEAP_DESC hd;
        memset(&hd, 0, sizeof(hd));
        hd.Type = D3D12_QUERY_HEAP_TYPE_TIMESTAMP;
        hd.Count = count;
        bool ok = SUCCEEDED(ID3D12Device_CreateQueryHeap(c->dev, &hd, &VX_D3D12_IID_ID3D12QueryHeap, (void**)&q->heap));
        if (ok) q->readback = vx_d3d12_alloc_buf_res(c, (size_t)count * 8u, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        q->values = (uint64_t*)calloc(count, sizeof(uint64_t));
        void* ptr = NULL;
        ok = ok && q->readback && q->values && SUCCEEDED(ID3D12Resource_Map(q->readback, 0, NULL, &ptr));
        if (!ok) {
            vx_d3d12_release_query_set(q);
            return 0;
        }
        q->mapped = (const uint64_t*)ptr;
        q->count = count;
        q->alive = true;
        return vx_d3d12_pack(i + 1, 1);
    }
    return 0;
}

static inline void vx_d3d12_destroy_query_set(vx_d3d12_ctx* c, uint32_t handle) {
    vx_d3d12_query_set* q = vx_d3d12_qs(c, handle);
    if (!q) return;
    vx_d3d12_wait_idle(c);
    vx_d3d12_release_query_set(q);
}

/* Returns 0 = ok, 1 = not written by a submitted list, 2 = invalid. Values are nanoseconds. */
static inline uint32_t vx_d3d12_read_query_results(vx_d3d12_ctx* c, uint32_t handle, uint32_t first, uint32_t count, uint64_t* out) {
    vx_d3d12_query_set* q = vx_d3d12_qs(c, handle);
    if (!q || !out || count == 0 || first >= q->count || count > q->count - first) return 2;
    for (uint32_t i = 0; i < count; i++) {
        uint64_t value = q->values[first + i];
        if (value == 0 || vx_d3d12_wait_value(c, value, UINT64_MAX) != 0) return 1;
        out[i] = (uint64_t)((double)q->mapped[first + i] * (1000000000.0 / (double)c->timestamp_frequency));
    }
    return 0;
}

static inline void vx_d3d12_add_query_op(vx_d3d12_cmdlist* L, uint32_t set, uint32_t first, uint32_t count, bool write) {
    if (L->qop_count == L->qop_cap) {
        uint32_t cap = L->qop_cap ? L->qop_cap * 2 : 16;
        vx_d3d12_query_op* grown = (vx_d3d12_query_op*)realloc(L->qops, cap * sizeof(*grown));
        if (!grown) return;
        L->qops = grown;
        L->qop_cap = cap;
    }
    vx_d3d12_query_op op = { set, first, count, write };
    L->qops[L->qop_count++] = op;
}

static inline void vx_d3d12_cmd_reset_queries(vx_d3d12_ctx* c, uint32_t cmd, uint32_t handle, uint32_t first, uint32_t count) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_query_set* q = vx_d3d12_qs(c, handle);
    if (!L || !q || first >= q->count) return;
    if (count == 0 || count > q->count - first) count = q->count - first;
    vx_d3d12_add_query_op(L, handle, first, count, false);
}

static inline void vx_d3d12_cmd_write_timestamp(vx_d3d12_ctx* c, uint32_t cmd, uint32_t handle, uint32_t index) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    vx_d3d12_query_set* q = vx_d3d12_qs(c, handle);
    if (!L || !q || index >= q->count) return;
    ID3D12GraphicsCommandList_EndQuery(L->cl, q->heap, D3D12_QUERY_TYPE_TIMESTAMP, index);
    ID3D12GraphicsCommandList_ResolveQueryData(L->cl, q->heap, D3D12_QUERY_TYPE_TIMESTAMP, index, 1, q->readback, (UINT64)index * 8u);
    vx_d3d12_add_query_op(L, handle, index, 1, true);
}

/* ----- Debug labels (PIX / RenderDoc) ----- */

/* Event metadata 0 is the legacy PIX encoding: a NUL-terminated UTF-16 string. */
static inline void vx_d3d12_cmd_push_debug_group(vx_d3d12_ctx* c, uint32_t cmd, const char* label, size_t len) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L) return;
    WCHAR w[256];
    uint32_t n = vx_d3d_label(label, len, w, 256);
    ID3D12GraphicsCommandList_BeginEvent(L->cl, 0, w, (n + 1) * (UINT)sizeof(WCHAR));
    L->debug_depth++;
}

static inline void vx_d3d12_cmd_pop_debug_group(vx_d3d12_ctx* c, uint32_t cmd) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L || L->debug_depth == 0) return;
    ID3D12GraphicsCommandList_EndEvent(L->cl);
    L->debug_depth--;
}

static inline void vx_d3d12_cmd_insert_debug_marker(vx_d3d12_ctx* c, uint32_t cmd, const char* label, size_t len) {
    vx_d3d12_cmdlist* L = vx_d3d12_list(c, cmd);
    if (!L) return;
    WCHAR w[256];
    uint32_t n = vx_d3d_label(label, len, w, 256);
    ID3D12GraphicsCommandList_SetMarker(L->cl, 0, w, (n + 1) * (UINT)sizeof(WCHAR));
}

/* ----- Submission ----- */

/* Executes the lists in order as one batch and returns its submission value; 0 when a list id is
 * not recording (or repeated), UINT64_MAX when the device rejected the work. */
static inline uint64_t vx_d3d12_cmd_submit(vx_d3d12_ctx* c, const uint32_t* cmds, size_t n, bool wait) {
    if (!c || !cmds || n == 0 || n > VX_D3D_MAX_LISTS) return 0;
    vx_d3d12_cmdlist* lists[VX_D3D_MAX_LISTS];
    for (size_t i = 0; i < n; i++) {
        lists[i] = vx_d3d12_list(c, cmds[i]);
        if (!lists[i]) return 0;
        for (size_t j = 0; j < i; j++) if (lists[j] == lists[i]) return 0;
    }
    ID3D12CommandList* raw[VX_D3D_MAX_LISTS];
    bool closed = true;
    for (size_t i = 0; i < n; i++) {
        vx_d3d12_cmdlist* L = lists[i];
        if (L->in_pass) vx_d3d12_cmd_end_render_pass(c, cmds[i]);
        while (L->debug_depth > 0) vx_d3d12_cmd_pop_debug_group(c, cmds[i]);
        for (uint32_t k = 0; k < L->touched_count; k++) {
            uint32_t slot = L->touched[k];
            if (c->buffers[slot].alive) vx_d3d12_buf_use(c, L, slot, D3D12_RESOURCE_STATE_COMMON);
        }
        if (FAILED(ID3D12GraphicsCommandList_Close(L->cl))) closed = false;
        raw[i] = (ID3D12CommandList*)L->cl;
    }
    if (!closed) {
        snprintf(c->last_error, sizeof(c->last_error), "a command list contains an invalid command");
        for (size_t i = 0; i < n; i++) {
            vx_d3d12_release_temps(lists[i]);
            lists[i]->state = 0;
        }
        return UINT64_MAX;
    }
    ID3D12CommandQueue_ExecuteCommandLists(c->queue, (UINT)n, raw);
    uint64_t value = c->submitted + 1;
    if (FAILED(ID3D12CommandQueue_Signal(c->queue, c->sub_fence, value)) || FAILED(ID3D12Device_GetDeviceRemovedReason(c->dev))) {
        snprintf(c->last_error, sizeof(c->last_error), "device removed (0x%08lx)", (unsigned long)ID3D12Device_GetDeviceRemovedReason(c->dev));
        return UINT64_MAX;
    }
    c->submitted = value;
    for (size_t i = 0; i < n; i++) {
        vx_d3d12_cmdlist* L = lists[i];
        for (uint32_t k = 0; k < L->qop_count; k++) {
            const vx_d3d12_query_op* op = &L->qops[k];
            vx_d3d12_query_set* q = vx_d3d12_qs(c, op->set);
            if (!q) continue;
            for (uint32_t j = op->first; j < op->first + op->count && j < q->count; j++) q->values[j] = op->write ? value : 0;
        }
        L->state = 2;
        L->value = value;
    }
    if (wait && vx_d3d12_wait_value(c, value, UINT64_MAX) != 0) return UINT64_MAX;
    return value;
}

#else /* Non-Windows stubs */

typedef struct vx_d3d12_ctx { int dummy; } vx_d3d12_ctx;
typedef struct vx_d3d12_rt_inst_in {
    const float* transform;
    uint32_t custom_index;
    uint8_t mask;
    uint32_t sbt_offset;
    uint32_t blas_handle;
} vx_d3d12_rt_inst_in;
static inline vx_d3d12_ctx* vx_d3d12_create(uint32_t p, int32_t a) { (void)p; (void)a; return NULL; }
static inline void vx_d3d12_destroy(vx_d3d12_ctx* c) { (void)c; }
static inline void vx_d3d12_wait_idle(vx_d3d12_ctx* c) { (void)c; }
static inline const char* vx_d3d12_device_name(const vx_d3d12_ctx* c) { (void)c; return ""; }
static inline const char* vx_d3d12_last_error(const vx_d3d12_ctx* c) { (void)c; return ""; }
static inline bool vx_d3d12_has_ray_query(const vx_d3d12_ctx* c) { (void)c; return false; }
static inline uint32_t vx_d3d12_swap_w(const vx_d3d12_ctx* c) { (void)c; return 0; }
static inline uint32_t vx_d3d12_swap_h(const vx_d3d12_ctx* c) { (void)c; return 0; }
static inline uint32_t vx_d3d12_create_buffer(vx_d3d12_ctx* c, size_t s, uint32_t u) { (void)c; (void)s; (void)u; return 0; }
static inline void vx_d3d12_destroy_buffer(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline bool vx_d3d12_write_buffer(vx_d3d12_ctx* c, uint32_t h, size_t o, const void* d, size_t l) { (void)c; (void)h; (void)o; (void)d; (void)l; return false; }
static inline bool vx_d3d12_read_buffer(vx_d3d12_ctx* c, uint32_t h, size_t o, void* d, size_t l) { (void)c; (void)h; (void)o; (void)d; (void)l; return false; }
static inline uint32_t vx_d3d12_create_texture(vx_d3d12_ctx* c, uint32_t w, uint32_t h, uint32_t n, uint32_t m, uint32_t d, uint32_t f, uint32_t u, uint32_t s) { (void)c; (void)w; (void)h; (void)n; (void)m; (void)d; (void)f; (void)u; (void)s; return 0; }
static inline void vx_d3d12_destroy_texture(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline bool vx_d3d12_write_texture(vx_d3d12_ctx* c, uint32_t h, uint32_t m, uint32_t y, const void* d, size_t l) { (void)c; (void)h; (void)m; (void)y; (void)d; (void)l; return false; }
static inline bool vx_d3d12_read_texture(vx_d3d12_ctx* c, uint32_t h, uint32_t m, uint32_t y, void* d, size_t l) { (void)c; (void)h; (void)m; (void)y; (void)d; (void)l; return false; }
static inline uint32_t vx_d3d12_create_sampler(vx_d3d12_ctx* c, uint32_t a, uint32_t b, uint32_t d, uint32_t e) { (void)c; (void)a; (void)b; (void)d; (void)e; return 0; }
static inline void vx_d3d12_destroy_sampler(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d12_create_raster_pipeline(vx_d3d12_ctx* c, const char* vs, size_t vl, const char* ps, size_t pl, const vx_gpu_shader_desc* vd, const vx_gpu_shader_desc* pd, uint32_t t, uint32_t cu, uint32_t ff, bool wf, uint32_t bm, bool dt, bool dw, uint32_t dc, uint32_t cf, bool hd, uint32_t df, const vx_d3d_raster_ext* ext) {
    (void)c; (void)vs; (void)vl; (void)ps; (void)pl; (void)vd; (void)pd; (void)t; (void)cu; (void)ff; (void)wf; (void)bm; (void)dt; (void)dw; (void)dc; (void)cf; (void)hd; (void)df; (void)ext; return 0;
}
static inline uint32_t vx_d3d12_create_compute_pipeline(vx_d3d12_ctx* c, const char* cs, size_t cl, const vx_gpu_shader_desc* cd) { (void)c; (void)cs; (void)cl; (void)cd; return 0; }
static inline void vx_d3d12_destroy_pipeline(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d12_create_blas(vx_d3d12_ctx* c, uint32_t vb, uint32_t vs, uint32_t vc, uint32_t ib, uint32_t ic, bool op) { (void)c; (void)vb; (void)vs; (void)vc; (void)ib; (void)ic; (void)op; return 0; }
static inline void vx_d3d12_destroy_blas(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d12_create_tlas(vx_d3d12_ctx* c, uint32_t m) { (void)c; (void)m; return 0; }
static inline void vx_d3d12_destroy_tlas(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d12_create_surface(vx_d3d12_ctx* c, uint32_t k, size_t w, uint32_t sw, uint32_t sh, uint32_t pm) { (void)c; (void)k; (void)w; (void)sw; (void)sh; (void)pm; return 0; }
static inline bool vx_d3d12_resize_surface(vx_d3d12_ctx* c, uint32_t w, uint32_t h) { (void)c; (void)w; (void)h; return false; }
static inline bool vx_d3d12_acquire_frame(vx_d3d12_ctx* c, uint32_t* idx) { (void)c; (void)idx; return false; }
static inline bool vx_d3d12_present(vx_d3d12_ctx* c) { (void)c; return false; }
static inline void vx_d3d12_destroy_surface(vx_d3d12_ctx* c) { (void)c; }
static inline uint32_t vx_d3d12_max_samples(vx_d3d12_ctx* c) { (void)c; return 1; }
static inline bool vx_d3d12_has_timestamps(const vx_d3d12_ctx* c) { (void)c; return false; }
static inline bool vx_d3d12_format_supported(vx_d3d12_ctx* c, uint32_t f, uint32_t u, uint32_t s) { (void)c; (void)f; (void)u; (void)s; return false; }
static inline uint64_t vx_d3d12_completed_value(vx_d3d12_ctx* c) { (void)c; return 0; }
static inline uint32_t vx_d3d12_wait_value(vx_d3d12_ctx* c, uint64_t v, uint64_t t) { (void)c; (void)v; (void)t; return 2; }
static inline uint32_t vx_d3d12_create_query_set(vx_d3d12_ctx* c, uint32_t n) { (void)c; (void)n; return 0; }
static inline void vx_d3d12_destroy_query_set(vx_d3d12_ctx* c, uint32_t h) { (void)c; (void)h; }
static inline uint32_t vx_d3d12_read_query_results(vx_d3d12_ctx* c, uint32_t h, uint32_t f, uint32_t n, uint64_t* o) { (void)c; (void)h; (void)f; (void)n; (void)o; return 2; }
static inline uint32_t vx_d3d12_cmd_begin(vx_d3d12_ctx* c) { (void)c; return 0; }
static inline void vx_d3d12_cmd_discard(vx_d3d12_ctx* c, uint32_t l) { (void)c; (void)l; }
static inline void vx_d3d12_cmd_begin_render_pass(vx_d3d12_ctx* c, uint32_t l, const vx_d3d_pass_in* p) { (void)c; (void)l; (void)p; }
static inline void vx_d3d12_cmd_end_render_pass(vx_d3d12_ctx* c, uint32_t l) { (void)c; (void)l; }
static inline void vx_d3d12_cmd_set_viewport(vx_d3d12_ctx* c, uint32_t l, float x, float y, float w, float h, float n, float f) { (void)c; (void)l; (void)x; (void)y; (void)w; (void)h; (void)n; (void)f; }
static inline void vx_d3d12_cmd_set_scissor(vx_d3d12_ctx* c, uint32_t l, int32_t x, int32_t y, uint32_t w, uint32_t h) { (void)c; (void)l; (void)x; (void)y; (void)w; (void)h; }
static inline void vx_d3d12_cmd_set_stencil_reference(vx_d3d12_ctx* c, uint32_t l, uint32_t r) { (void)c; (void)l; (void)r; }
static inline void vx_d3d12_cmd_bind_pipeline(vx_d3d12_ctx* c, uint32_t l, uint32_t h) { (void)c; (void)l; (void)h; }
static inline void vx_d3d12_cmd_push_constants(vx_d3d12_ctx* c, uint32_t l, const uint8_t* d, size_t n) { (void)c; (void)l; (void)d; (void)n; }
static inline void vx_d3d12_cmd_bind_vertex_buffer(vx_d3d12_ctx* c, uint32_t l, uint32_t s, uint32_t h, size_t o) { (void)c; (void)l; (void)s; (void)h; (void)o; }
static inline void vx_d3d12_cmd_bind_index_buffer(vx_d3d12_ctx* c, uint32_t l, uint32_t h, size_t o, uint32_t u) { (void)c; (void)l; (void)h; (void)o; (void)u; }
static inline void vx_d3d12_cmd_draw(vx_d3d12_ctx* c, uint32_t l, uint32_t vc, uint32_t ic, uint32_t fv, uint32_t fi) { (void)c; (void)l; (void)vc; (void)ic; (void)fv; (void)fi; }
static inline void vx_d3d12_cmd_draw_indexed(vx_d3d12_ctx* c, uint32_t l, uint32_t ic, uint32_t inst, uint32_t fi, int32_t vo, uint32_t finst) { (void)c; (void)l; (void)ic; (void)inst; (void)fi; (void)vo; (void)finst; }
static inline void vx_d3d12_cmd_dispatch(vx_d3d12_ctx* c, uint32_t l, uint32_t x, uint32_t y, uint32_t z) { (void)c; (void)l; (void)x; (void)y; (void)z; }
static inline void vx_d3d12_cmd_draw_indirect(vx_d3d12_ctx* c, uint32_t l, bool ix, uint32_t a, size_t o, uint32_t n, uint32_t s, uint32_t cb, size_t co) { (void)c; (void)l; (void)ix; (void)a; (void)o; (void)n; (void)s; (void)cb; (void)co; }
static inline void vx_d3d12_cmd_dispatch_indirect(vx_d3d12_ctx* c, uint32_t l, uint32_t a, size_t o) { (void)c; (void)l; (void)a; (void)o; }
static inline void vx_d3d12_cmd_build_blas(vx_d3d12_ctx* c, uint32_t l, uint32_t b) { (void)c; (void)l; (void)b; }
static inline void vx_d3d12_cmd_build_tlas(vx_d3d12_ctx* c, uint32_t l, uint32_t t, const vx_d3d12_rt_inst_in* i, size_t n) { (void)c; (void)l; (void)t; (void)i; (void)n; }
static inline void vx_d3d12_cmd_copy_buffer(vx_d3d12_ctx* c, uint32_t l, uint32_t s, size_t so, uint32_t d, size_t doff, size_t sz) { (void)c; (void)l; (void)s; (void)so; (void)d; (void)doff; (void)sz; }
static inline void vx_d3d12_cmd_copy_buffer_to_texture(vx_d3d12_ctx* c, uint32_t l, uint32_t b, size_t o, uint32_t pr, uint32_t ri, uint32_t t, const vx_d3d_region_in* r) { (void)c; (void)l; (void)b; (void)o; (void)pr; (void)ri; (void)t; (void)r; }
static inline void vx_d3d12_cmd_copy_texture_to_buffer(vx_d3d12_ctx* c, uint32_t l, uint32_t t, const vx_d3d_region_in* r, uint32_t b, size_t o, uint32_t pr, uint32_t ri) { (void)c; (void)l; (void)t; (void)r; (void)b; (void)o; (void)pr; (void)ri; }
static inline void vx_d3d12_cmd_copy_texture(vx_d3d12_ctx* c, uint32_t l, uint32_t s, const vx_d3d_region_in* sr, uint32_t d, const vx_d3d_region_in* dr) { (void)c; (void)l; (void)s; (void)sr; (void)d; (void)dr; }
static inline void vx_d3d12_cmd_blit_texture(vx_d3d12_ctx* c, uint32_t l, uint32_t s, const vx_d3d_region_in* sr, uint32_t d, const vx_d3d_region_in* dr, uint32_t f) { (void)c; (void)l; (void)s; (void)sr; (void)d; (void)dr; (void)f; }
static inline void vx_d3d12_cmd_generate_mipmaps(vx_d3d12_ctx* c, uint32_t l, uint32_t t) { (void)c; (void)l; (void)t; }
static inline void vx_d3d12_cmd_barrier(vx_d3d12_ctx* c, uint32_t l) { (void)c; (void)l; }
static inline void vx_d3d12_cmd_texture_barrier(vx_d3d12_ctx* c, uint32_t l, uint32_t t, uint32_t b, uint32_t a) { (void)c; (void)l; (void)t; (void)b; (void)a; }
static inline void vx_d3d12_cmd_buffer_barrier(vx_d3d12_ctx* c, uint32_t l, uint32_t h, uint32_t b, uint32_t a) { (void)c; (void)l; (void)h; (void)b; (void)a; }
static inline void vx_d3d12_cmd_reset_queries(vx_d3d12_ctx* c, uint32_t l, uint32_t h, uint32_t f, uint32_t n) { (void)c; (void)l; (void)h; (void)f; (void)n; }
static inline void vx_d3d12_cmd_write_timestamp(vx_d3d12_ctx* c, uint32_t l, uint32_t h, uint32_t i) { (void)c; (void)l; (void)h; (void)i; }
static inline void vx_d3d12_cmd_push_debug_group(vx_d3d12_ctx* c, uint32_t l, const char* s, size_t n) { (void)c; (void)l; (void)s; (void)n; }
static inline void vx_d3d12_cmd_pop_debug_group(vx_d3d12_ctx* c, uint32_t l) { (void)c; (void)l; }
static inline void vx_d3d12_cmd_insert_debug_marker(vx_d3d12_ctx* c, uint32_t l, const char* s, size_t n) { (void)c; (void)l; (void)s; (void)n; }
static inline uint64_t vx_d3d12_cmd_submit(vx_d3d12_ctx* c, const uint32_t* l, size_t n, bool w) { (void)c; (void)l; (void)n; (void)w; return 0; }

#endif /* _WIN32 */
#endif /* VX_D3D12_H */

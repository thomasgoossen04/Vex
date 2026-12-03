/* vx_compute.h: runtime for `compute module` programs (OpenCL and CUDA via dynamic loading).
 *
 * Zero compile-time SDK dependency: `libOpenCL` and `libcuda` + `libnvrtc` are loaded at runtime
 * via dlopen/LoadLibrary. State is shared across translation units (weak / selectany) so split
 * debug builds see every registered compute module.
 */
#ifndef VX_COMPUTE_RUNTIME_H
#define VX_COMPUTE_RUNTIME_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#if !defined(_WIN32) && !defined(_DEFAULT_SOURCE)
#define _DEFAULT_SOURCE
#endif

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#define VX_COMPUTE_SHARED __attribute__((selectany))
typedef HMODULE vx_cl_lib_t;
static inline vx_cl_lib_t vx_dlopen(const char* name) { return LoadLibraryA(name); }
static inline void* vx_dlsym(vx_cl_lib_t lib, const char* sym) {
    FARPROC p = GetProcAddress(lib, sym);
    void* out = NULL;
    memcpy(&out, &p, sizeof(out));
    return out;
}
#else
#include <dlfcn.h>
#define VX_COMPUTE_SHARED __attribute__((weak))
typedef void* vx_cl_lib_t;
static inline vx_cl_lib_t vx_dlopen(const char* name) { return dlopen(name, RTLD_LAZY | RTLD_LOCAL); }
static inline void* vx_dlsym(vx_cl_lib_t lib, const char* sym) { return dlsym(lib, sym); }
#endif

#define VX_LOAD_SYM(lib, fn, name) do { \
    void* _vx_p = vx_dlsym((lib), (name)); \
    if (!_vx_p) return false; \
    memcpy(&(fn), &_vx_p, sizeof(fn)); \
} while (0)

#define VX_COMPUTE_BACKEND_AUTO   0
#define VX_COMPUTE_BACKEND_OPENCL 1
#define VX_COMPUTE_BACKEND_CUDA   2

/* ----- Module source registry (populated by `compute` emitter constructors) ----- */

typedef struct vx_compute_mod_entry {
    const char* name;
    const char* backend;
    const char* source;
    size_t len;
} vx_compute_mod_entry;

#define VX_COMPUTE_MAX_MODS 128

typedef struct vx_compute_registry_t {
    vx_compute_mod_entry entries[VX_COMPUTE_MAX_MODS];
    size_t count;
    char last_error[8192];
} vx_compute_registry_t;

VX_COMPUTE_SHARED vx_compute_registry_t vx_compute_reg;

static inline void vx_compute_set_err(const char* msg) {
    if (!msg) msg = "unknown compute error";
    size_t n = strlen(msg);
    if (n >= sizeof(vx_compute_reg.last_error)) n = sizeof(vx_compute_reg.last_error) - 1;
    memcpy(vx_compute_reg.last_error, msg, n);
    vx_compute_reg.last_error[n] = '\0';
}

static inline const char* vx_compute_last_error(void) {
    return vx_compute_reg.last_error;
}

static inline void vx_compute_register(const char* name, const char* backend, const char* source, size_t len) {
    for (size_t i = 0; i < vx_compute_reg.count; i++) {
        if (strcmp(vx_compute_reg.entries[i].name, name) == 0) {
            vx_compute_reg.entries[i].backend = backend;
            vx_compute_reg.entries[i].source = source;
            vx_compute_reg.entries[i].len = len;
            return;
        }
    }
    if (vx_compute_reg.count < VX_COMPUTE_MAX_MODS) {
        vx_compute_reg.entries[vx_compute_reg.count].name = name;
        vx_compute_reg.entries[vx_compute_reg.count].backend = backend;
        vx_compute_reg.entries[vx_compute_reg.count].source = source;
        vx_compute_reg.entries[vx_compute_reg.count].len = len;
        vx_compute_reg.count += 1;
    }
}

static inline const vx_compute_mod_entry* vx_compute_find_mod(const char* name) {
    for (size_t i = 0; i < vx_compute_reg.count; i++) {
        if (strcmp(vx_compute_reg.entries[i].name, name) == 0) {
            return &vx_compute_reg.entries[i];
        }
    }
    return NULL;
}

/* ----- Minimal OpenCL 1.2 ABI ----- */

typedef int32_t  vx_cl_int;
typedef uint32_t vx_cl_uint;
typedef uint64_t vx_cl_ulong;
typedef uint64_t vx_cl_bitfield;
typedef void*    vx_cl_platform_id;
typedef void*    vx_cl_device_id;
typedef void*    vx_cl_context;
typedef void*    vx_cl_command_queue;
typedef void*    vx_cl_mem;
typedef void*    vx_cl_program;
typedef void*    vx_cl_kernel;
typedef void*    vx_cl_event;

#define VX_CL_SUCCESS                    0
#define VX_CL_DEVICE_TYPE_GPU            (1ULL << 2)
#define VX_CL_DEVICE_TYPE_ALL            0xFFFFFFFFULL
#define VX_CL_DEVICE_NAME                0x102B
#define VX_CL_DEVICE_DOUBLE_FP_CONFIG    0x1032
#define VX_CL_MEM_READ_WRITE             (1ULL << 0)
#define VX_CL_PROGRAM_BUILD_LOG          0x1183
#define VX_CL_TRUE                       1

typedef struct vx_cl_api {
    bool loaded;
    vx_cl_lib_t lib;
    vx_cl_int (*GetPlatformIDs)(vx_cl_uint, vx_cl_platform_id*, vx_cl_uint*);
    vx_cl_int (*GetDeviceIDs)(vx_cl_platform_id, vx_cl_bitfield, vx_cl_uint, vx_cl_device_id*, vx_cl_uint*);
    vx_cl_int (*GetDeviceInfo)(vx_cl_device_id, vx_cl_uint, size_t, void*, size_t*);
    vx_cl_context (*CreateContext)(const intptr_t*, vx_cl_uint, const vx_cl_device_id*, void*, void*, vx_cl_int*);
    vx_cl_int (*ReleaseContext)(vx_cl_context);
    vx_cl_command_queue (*CreateCommandQueue)(vx_cl_context, vx_cl_device_id, vx_cl_bitfield, vx_cl_int*);
    vx_cl_int (*ReleaseCommandQueue)(vx_cl_command_queue);
    vx_cl_program (*CreateProgramWithSource)(vx_cl_context, vx_cl_uint, const char**, const size_t*, vx_cl_int*);
    vx_cl_int (*BuildProgram)(vx_cl_program, vx_cl_uint, const vx_cl_device_id*, const char*, void*, void*);
    vx_cl_int (*GetProgramBuildInfo)(vx_cl_program, vx_cl_device_id, vx_cl_uint, size_t, void*, size_t*);
    vx_cl_int (*ReleaseProgram)(vx_cl_program);
    vx_cl_mem (*CreateBuffer)(vx_cl_context, vx_cl_bitfield, size_t, void*, vx_cl_int*);
    vx_cl_int (*ReleaseMemObject)(vx_cl_mem);
    vx_cl_int (*EnqueueWriteBuffer)(vx_cl_command_queue, vx_cl_mem, vx_cl_uint, size_t, size_t, const void*, vx_cl_uint, const vx_cl_event*, vx_cl_event*);
    vx_cl_int (*EnqueueReadBuffer)(vx_cl_command_queue, vx_cl_mem, vx_cl_uint, size_t, size_t, void*, vx_cl_uint, const vx_cl_event*, vx_cl_event*);
    vx_cl_kernel (*CreateKernel)(vx_cl_program, const char*, vx_cl_int*);
    vx_cl_int (*ReleaseKernel)(vx_cl_kernel);
    vx_cl_int (*SetKernelArg)(vx_cl_kernel, vx_cl_uint, size_t, const void*);
    vx_cl_int (*EnqueueNDRangeKernel)(vx_cl_command_queue, vx_cl_kernel, vx_cl_uint, const size_t*, const size_t*, const size_t*, vx_cl_uint, const vx_cl_event*, vx_cl_event*);
    vx_cl_int (*Finish)(vx_cl_command_queue);
} vx_cl_api;

VX_COMPUTE_SHARED vx_cl_api vx_cl;

static inline bool vx_cl_load(void) {
    if (vx_cl.loaded) return true;
#if defined(_WIN32)
    const char* names[] = { "OpenCL.dll", NULL };
#elif defined(__APPLE__)
    const char* names[] = { "/System/Library/Frameworks/OpenCL.framework/OpenCL", "libOpenCL.dylib", NULL };
#else
    const char* names[] = { "libOpenCL.so.1", "libOpenCL.so", NULL };
#endif
    vx_cl_lib_t lib = NULL;
    for (int i = 0; names[i] != NULL; i++) {
        lib = vx_dlopen(names[i]);
        if (lib) break;
    }
    if (!lib) {
        vx_compute_set_err("cannot load OpenCL runtime library (libOpenCL)");
        return false;
    }
    vx_cl.lib = lib;
    VX_LOAD_SYM(lib, vx_cl.GetPlatformIDs, "clGetPlatformIDs");
    VX_LOAD_SYM(lib, vx_cl.GetDeviceIDs, "clGetDeviceIDs");
    VX_LOAD_SYM(lib, vx_cl.GetDeviceInfo, "clGetDeviceInfo");
    VX_LOAD_SYM(lib, vx_cl.CreateContext, "clCreateContext");
    VX_LOAD_SYM(lib, vx_cl.ReleaseContext, "clReleaseContext");
    VX_LOAD_SYM(lib, vx_cl.CreateCommandQueue, "clCreateCommandQueue");
    VX_LOAD_SYM(lib, vx_cl.ReleaseCommandQueue, "clReleaseCommandQueue");
    VX_LOAD_SYM(lib, vx_cl.CreateProgramWithSource, "clCreateProgramWithSource");
    VX_LOAD_SYM(lib, vx_cl.BuildProgram, "clBuildProgram");
    VX_LOAD_SYM(lib, vx_cl.GetProgramBuildInfo, "clGetProgramBuildInfo");
    VX_LOAD_SYM(lib, vx_cl.ReleaseProgram, "clReleaseProgram");
    VX_LOAD_SYM(lib, vx_cl.CreateBuffer, "clCreateBuffer");
    VX_LOAD_SYM(lib, vx_cl.ReleaseMemObject, "clReleaseMemObject");
    VX_LOAD_SYM(lib, vx_cl.EnqueueWriteBuffer, "clEnqueueWriteBuffer");
    VX_LOAD_SYM(lib, vx_cl.EnqueueReadBuffer, "clEnqueueReadBuffer");
    VX_LOAD_SYM(lib, vx_cl.CreateKernel, "clCreateKernel");
    VX_LOAD_SYM(lib, vx_cl.ReleaseKernel, "clReleaseKernel");
    VX_LOAD_SYM(lib, vx_cl.SetKernelArg, "clSetKernelArg");
    VX_LOAD_SYM(lib, vx_cl.EnqueueNDRangeKernel, "clEnqueueNDRangeKernel");
    VX_LOAD_SYM(lib, vx_cl.Finish, "clFinish");
    vx_cl.loaded = true;
    return true;
}

/* ----- Minimal CUDA Driver API + NVRTC ABI ----- */

typedef int      vx_cu_result;
typedef int      vx_cu_device;
typedef void*    vx_cu_context;
typedef void*    vx_cu_module;
typedef void*    vx_cu_function;
typedef uint64_t vx_cu_deviceptr;
typedef void*    vx_nvrtc_prog;
typedef int      vx_nvrtc_result;

#define VX_CUDA_SUCCESS 0
#define VX_NVRTC_SUCCESS 0
#define VX_CU_ATTR_CC_MAJOR 75
#define VX_CU_ATTR_CC_MINOR 76

typedef struct vx_cu_api {
    bool loaded;
    vx_cl_lib_t cu_lib;
    vx_cl_lib_t nvrtc_lib;
    vx_cu_result (*Init)(unsigned int);
    vx_cu_result (*DeviceGetCount)(int*);
    vx_cu_result (*DeviceGet)(vx_cu_device*, int);
    vx_cu_result (*DeviceGetName)(char*, int, vx_cu_device);
    vx_cu_result (*DeviceGetAttribute)(int*, int, vx_cu_device);
    vx_cu_result (*CtxCreate)(vx_cu_context*, unsigned int, vx_cu_device);
    vx_cu_result (*CtxDestroy)(vx_cu_context);
    vx_cu_result (*CtxSetCurrent)(vx_cu_context);
    vx_cu_result (*ModuleLoadData)(vx_cu_module*, const void*);
    vx_cu_result (*ModuleUnload)(vx_cu_module);
    vx_cu_result (*ModuleGetFunction)(vx_cu_function*, vx_cu_module, const char*);
    vx_cu_result (*MemAlloc)(vx_cu_deviceptr*, size_t);
    vx_cu_result (*MemFree)(vx_cu_deviceptr);
    vx_cu_result (*MemcpyHtoD)(vx_cu_deviceptr, const void*, size_t);
    vx_cu_result (*MemcpyDtoH)(void*, vx_cu_deviceptr, size_t);
    vx_cu_result (*LaunchKernel)(vx_cu_function, unsigned int, unsigned int, unsigned int, unsigned int, unsigned int, unsigned int, unsigned int, void*, void**, void**);
    vx_cu_result (*CtxSynchronize)(void);
    vx_cu_result (*GetErrorString)(vx_cu_result, const char**);
    vx_nvrtc_result (*nvrtcCreateProgram)(vx_nvrtc_prog*, const char*, const char*, int, const char* const*, const char* const*);
    vx_nvrtc_result (*nvrtcCompileProgram)(vx_nvrtc_prog, int, const char* const*);
    vx_nvrtc_result (*nvrtcGetProgramLogSize)(vx_nvrtc_prog, size_t*);
    vx_nvrtc_result (*nvrtcGetProgramLog)(vx_nvrtc_prog, char*);
    vx_nvrtc_result (*nvrtcGetPTXSize)(vx_nvrtc_prog, size_t*);
    vx_nvrtc_result (*nvrtcGetPTX)(vx_nvrtc_prog, char*);
    vx_nvrtc_result (*nvrtcDestroyProgram)(vx_nvrtc_prog*);
} vx_cu_api;

VX_COMPUTE_SHARED vx_cu_api vx_cu;

static inline bool vx_cu_load(void) {
    if (vx_cu.loaded) return true;
#if defined(_WIN32)
    const char* cu_names[] = { "nvcuda.dll", NULL };
    const char* nvrtc_names[] = { "nvrtc64_130_0.dll", "nvrtc64_120_0.dll", "nvrtc64_112_0.dll", NULL };
#else
    const char* cu_names[] = { "libcuda.so.1", "libcuda.so", NULL };
    const char* nvrtc_names[] = { "libnvrtc.so", "libnvrtc.so.13", "libnvrtc.so.12", "libnvrtc.so.11.2", NULL };
#endif
    vx_cl_lib_t cu_lib = NULL;
    for (int i = 0; cu_names[i] != NULL; i++) {
        cu_lib = vx_dlopen(cu_names[i]);
        if (cu_lib) break;
    }
    if (!cu_lib) {
        vx_compute_set_err("cannot load CUDA driver library (libcuda)");
        return false;
    }
    vx_cl_lib_t nvrtc_lib = NULL;
    for (int i = 0; nvrtc_names[i] != NULL; i++) {
        nvrtc_lib = vx_dlopen(nvrtc_names[i]);
        if (nvrtc_lib) break;
    }
    if (!nvrtc_lib) {
        vx_compute_set_err("cannot load CUDA NVRTC library (libnvrtc)");
        return false;
    }
    vx_cu.cu_lib = cu_lib;
    vx_cu.nvrtc_lib = nvrtc_lib;
    VX_LOAD_SYM(cu_lib, vx_cu.Init, "cuInit");
    VX_LOAD_SYM(cu_lib, vx_cu.DeviceGetCount, "cuDeviceGetCount");
    VX_LOAD_SYM(cu_lib, vx_cu.DeviceGet, "cuDeviceGet");
    VX_LOAD_SYM(cu_lib, vx_cu.DeviceGetName, "cuDeviceGetName");
    VX_LOAD_SYM(cu_lib, vx_cu.DeviceGetAttribute, "cuDeviceGetAttribute");
    VX_LOAD_SYM(cu_lib, vx_cu.CtxCreate, "cuCtxCreate_v2");
    VX_LOAD_SYM(cu_lib, vx_cu.CtxDestroy, "cuCtxDestroy_v2");
    VX_LOAD_SYM(cu_lib, vx_cu.CtxSetCurrent, "cuCtxSetCurrent");
    VX_LOAD_SYM(cu_lib, vx_cu.ModuleLoadData, "cuModuleLoadData");
    VX_LOAD_SYM(cu_lib, vx_cu.ModuleUnload, "cuModuleUnload");
    VX_LOAD_SYM(cu_lib, vx_cu.ModuleGetFunction, "cuModuleGetFunction");
    VX_LOAD_SYM(cu_lib, vx_cu.MemAlloc, "cuMemAlloc_v2");
    VX_LOAD_SYM(cu_lib, vx_cu.MemFree, "cuMemFree_v2");
    VX_LOAD_SYM(cu_lib, vx_cu.MemcpyHtoD, "cuMemcpyHtoD_v2");
    VX_LOAD_SYM(cu_lib, vx_cu.MemcpyDtoH, "cuMemcpyDtoH_v2");
    VX_LOAD_SYM(cu_lib, vx_cu.LaunchKernel, "cuLaunchKernel");
    VX_LOAD_SYM(cu_lib, vx_cu.CtxSynchronize, "cuCtxSynchronize");
    VX_LOAD_SYM(cu_lib, vx_cu.GetErrorString, "cuGetErrorString");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcCreateProgram, "nvrtcCreateProgram");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcCompileProgram, "nvrtcCompileProgram");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcGetProgramLogSize, "nvrtcGetProgramLogSize");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcGetProgramLog, "nvrtcGetProgramLog");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcGetPTXSize, "nvrtcGetPTXSize");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcGetPTX, "nvrtcGetPTX");
    VX_LOAD_SYM(nvrtc_lib, vx_cu.nvrtcDestroyProgram, "nvrtcDestroyProgram");
    vx_cu.loaded = true;
    return true;
}

static inline void vx_cu_set_err(const char* prefix, vx_cu_result r) {
    const char* s = NULL;
    if (vx_cu.GetErrorString) vx_cu.GetErrorString(r, &s);
    char buf[512];
    snprintf(buf, sizeof(buf), "%s: %s (code %d)", prefix, s ? s : "cuda error", r);
    vx_compute_set_err(buf);
}

/* ----- Unified handles ----- */

typedef struct vx_compute_device {
    int backend; /* VX_COMPUTE_BACKEND_OPENCL or VX_COMPUTE_BACKEND_CUDA */
    char name[256];
    bool supports_f64;
    /* OpenCL */
    vx_cl_device_id cl_dev;
    vx_cl_context cl_ctx;
    vx_cl_command_queue cl_queue;
    /* CUDA */
    vx_cu_device cu_dev;
    vx_cu_context cu_ctx;
    int cu_cc_major;
    int cu_cc_minor;
} vx_compute_device;

typedef struct vx_compute_program {
    vx_compute_device* dev;
    vx_cl_program cl_prog;
    vx_cu_module cu_mod;
} vx_compute_program;

typedef struct vx_compute_buffer {
    vx_compute_device* dev;
    size_t bytes;
    uint64_t count;
    vx_cl_mem cl_mem;
    vx_cu_deviceptr cu_ptr;
} vx_compute_buffer;

#define VX_COMPUTE_MAX_ARGS 64

typedef struct vx_compute_kernel {
    vx_compute_device* dev;
    vx_cl_kernel cl_kernel;
    vx_cu_function cu_func;
    uint32_t arg_idx;
    uint64_t cu_storage[VX_COMPUTE_MAX_ARGS];
    void* cu_params[VX_COMPUTE_MAX_ARGS];
} vx_compute_kernel;

static inline vx_compute_device* vx_compute_create_opencl(void) {
    if (!vx_cl_load()) return NULL;
    vx_cl_uint nplat = 0;
    if (vx_cl.GetPlatformIDs(0, NULL, &nplat) != VX_CL_SUCCESS || nplat == 0) {
        vx_compute_set_err("no OpenCL platforms found");
        return NULL;
    }
    vx_cl_platform_id* plats = (vx_cl_platform_id*)calloc(nplat, sizeof(vx_cl_platform_id));
    if (!plats) return NULL;
    vx_cl.GetPlatformIDs(nplat, plats, NULL);
    vx_cl_device_id dev_id = NULL;
    for (vx_cl_uint i = 0; i < nplat && !dev_id; i++) {
        vx_cl_uint ndev = 0;
        if (vx_cl.GetDeviceIDs(plats[i], VX_CL_DEVICE_TYPE_GPU, 1, &dev_id, &ndev) == VX_CL_SUCCESS && ndev > 0) {
            break;
        }
        dev_id = NULL;
    }
    for (vx_cl_uint i = 0; i < nplat && !dev_id; i++) {
        vx_cl_uint ndev = 0;
        if (vx_cl.GetDeviceIDs(plats[i], VX_CL_DEVICE_TYPE_ALL, 1, &dev_id, &ndev) == VX_CL_SUCCESS && ndev > 0) {
            break;
        }
        dev_id = NULL;
    }
    free(plats);
    if (!dev_id) {
        vx_compute_set_err("no OpenCL devices found");
        return NULL;
    }
    vx_cl_int err = 0;
    vx_cl_context ctx = vx_cl.CreateContext(NULL, 1, &dev_id, NULL, NULL, &err);
    if (!ctx || err != VX_CL_SUCCESS) {
        vx_compute_set_err("clCreateContext failed");
        return NULL;
    }
    vx_cl_command_queue q = vx_cl.CreateCommandQueue(ctx, dev_id, 0, &err);
    if (!q || err != VX_CL_SUCCESS) {
        vx_cl.ReleaseContext(ctx);
        vx_compute_set_err("clCreateCommandQueue failed");
        return NULL;
    }
    vx_compute_device* d = (vx_compute_device*)calloc(1, sizeof(vx_compute_device));
    if (!d) {
        vx_cl.ReleaseCommandQueue(q);
        vx_cl.ReleaseContext(ctx);
        return NULL;
    }
    d->backend = VX_COMPUTE_BACKEND_OPENCL;
    d->cl_dev = dev_id;
    d->cl_ctx = ctx;
    d->cl_queue = q;
    vx_cl.GetDeviceInfo(dev_id, VX_CL_DEVICE_NAME, sizeof(d->name) - 1, d->name, NULL);
    vx_cl_ulong fp64_cfg = 0;
    if (vx_cl.GetDeviceInfo(dev_id, VX_CL_DEVICE_DOUBLE_FP_CONFIG, sizeof(fp64_cfg), &fp64_cfg, NULL) == VX_CL_SUCCESS) {
        d->supports_f64 = (fp64_cfg != 0);
    }
    return d;
}

static inline vx_compute_device* vx_compute_create_cuda(void) {
    if (!vx_cu_load()) return NULL;
    vx_cu_result r = vx_cu.Init(0);
    if (r != VX_CUDA_SUCCESS) {
        vx_cu_set_err("cuInit", r);
        return NULL;
    }
    int count = 0;
    r = vx_cu.DeviceGetCount(&count);
    if (r != VX_CUDA_SUCCESS || count <= 0) {
        vx_compute_set_err("no CUDA devices found");
        return NULL;
    }
    vx_cu_device dev = 0;
    r = vx_cu.DeviceGet(&dev, 0);
    if (r != VX_CUDA_SUCCESS) {
        vx_cu_set_err("cuDeviceGet", r);
        return NULL;
    }
    vx_cu_context ctx = NULL;
    r = vx_cu.CtxCreate(&ctx, 0, dev);
    if (r != VX_CUDA_SUCCESS || !ctx) {
        vx_cu_set_err("cuCtxCreate", r);
        return NULL;
    }
    vx_compute_device* d = (vx_compute_device*)calloc(1, sizeof(vx_compute_device));
    if (!d) {
        vx_cu.CtxDestroy(ctx);
        return NULL;
    }
    d->backend = VX_COMPUTE_BACKEND_CUDA;
    d->cu_dev = dev;
    d->cu_ctx = ctx;
    vx_cu.DeviceGetName(d->name, (int)sizeof(d->name) - 1, dev);
    vx_cu.DeviceGetAttribute(&d->cu_cc_major, VX_CU_ATTR_CC_MAJOR, dev);
    vx_cu.DeviceGetAttribute(&d->cu_cc_minor, VX_CU_ATTR_CC_MINOR, dev);
    d->supports_f64 = (d->cu_cc_major > 1) || (d->cu_cc_major == 1 && d->cu_cc_minor >= 3);
    return d;
}

static inline vx_compute_device* vx_compute_device_create(int backend_pref) {
    if (backend_pref == VX_COMPUTE_BACKEND_OPENCL) return vx_compute_create_opencl();
    if (backend_pref == VX_COMPUTE_BACKEND_CUDA) return vx_compute_create_cuda();
    /* Auto: if any registered compute module was compiled for cuda, prefer CUDA. */
    bool prefer_cuda = false;
    for (size_t i = 0; i < vx_compute_reg.count; i++) {
        if (strcmp(vx_compute_reg.entries[i].backend, "cuda") == 0) {
            prefer_cuda = true;
            break;
        }
    }
    if (prefer_cuda) {
        vx_compute_device* d = vx_compute_create_cuda();
        if (d) return d;
        return vx_compute_create_opencl();
    }
    vx_compute_device* d = vx_compute_create_opencl();
    if (d) return d;
    return vx_compute_create_cuda();
}

static inline void vx_compute_device_destroy(vx_compute_device* d) {
    if (!d) return;
    if (d->backend == VX_COMPUTE_BACKEND_OPENCL) {
        if (d->cl_queue) vx_cl.ReleaseCommandQueue(d->cl_queue);
        if (d->cl_ctx) vx_cl.ReleaseContext(d->cl_ctx);
    } else if (d->backend == VX_COMPUTE_BACKEND_CUDA) {
        if (d->cu_ctx) vx_cu.CtxDestroy(d->cu_ctx);
    }
    free(d);
}

static inline const char* vx_compute_device_name(const vx_compute_device* d) {
    return d ? d->name : "";
}

static inline const char* vx_compute_device_backend_name(const vx_compute_device* d) {
    if (!d) return "none";
    return d->backend == VX_COMPUTE_BACKEND_CUDA ? "cuda" : "opencl";
}

static inline bool vx_compute_device_supports_f64(const vx_compute_device* d) {
    return d ? d->supports_f64 : false;
}

static inline vx_compute_program* vx_compute_program_compile(vx_compute_device* d, const char* src, size_t len) {
    if (!d || !src) return NULL;
    if (d->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = 0;
        vx_cl_program prog = vx_cl.CreateProgramWithSource(d->cl_ctx, 1, &src, &len, &err);
        if (!prog || err != VX_CL_SUCCESS) {
            vx_compute_set_err("clCreateProgramWithSource failed");
            return NULL;
        }
        err = vx_cl.BuildProgram(prog, 1, &d->cl_dev, "", NULL, NULL);
        if (err != VX_CL_SUCCESS) {
            size_t log_sz = 0;
            vx_cl.GetProgramBuildInfo(prog, d->cl_dev, VX_CL_PROGRAM_BUILD_LOG, 0, NULL, &log_sz);
            if (log_sz > 0) {
                char* log = (char*)malloc(log_sz + 1);
                if (log) {
                    vx_cl.GetProgramBuildInfo(prog, d->cl_dev, VX_CL_PROGRAM_BUILD_LOG, log_sz, log, NULL);
                    log[log_sz] = '\0';
                    vx_compute_set_err(log);
                    free(log);
                }
            } else {
                vx_compute_set_err("clBuildProgram failed");
            }
            vx_cl.ReleaseProgram(prog);
            return NULL;
        }
        vx_compute_program* p = (vx_compute_program*)calloc(1, sizeof(vx_compute_program));
        if (!p) { vx_cl.ReleaseProgram(prog); return NULL; }
        p->dev = d;
        p->cl_prog = prog;
        return p;
    } else {
        vx_cu.CtxSetCurrent(d->cu_ctx);
        vx_nvrtc_prog nprog = NULL;
        vx_nvrtc_result nr = vx_cu.nvrtcCreateProgram(&nprog, src, "kernel.cu", 0, NULL, NULL);
        if (nr != VX_NVRTC_SUCCESS) {
            vx_compute_set_err("nvrtcCreateProgram failed");
            return NULL;
        }
        char arch[64];
        snprintf(arch, sizeof(arch), "--gpu-architecture=compute_%d%d", d->cu_cc_major, d->cu_cc_minor);
        const char* opts[1] = { arch };
        nr = vx_cu.nvrtcCompileProgram(nprog, 1, opts);
        if (nr != VX_NVRTC_SUCCESS) {
            size_t log_sz = 0;
            vx_cu.nvrtcGetProgramLogSize(nprog, &log_sz);
            if (log_sz > 0) {
                char* log = (char*)malloc(log_sz + 1);
                if (log) {
                    vx_cu.nvrtcGetProgramLog(nprog, log);
                    log[log_sz] = '\0';
                    vx_compute_set_err(log);
                    free(log);
                }
            } else {
                vx_compute_set_err("nvrtcCompileProgram failed");
            }
            vx_cu.nvrtcDestroyProgram(&nprog);
            return NULL;
        }
        size_t ptx_sz = 0;
        vx_cu.nvrtcGetPTXSize(nprog, &ptx_sz);
        char* ptx = (char*)malloc(ptx_sz + 1);
        if (!ptx) { vx_cu.nvrtcDestroyProgram(&nprog); return NULL; }
        vx_cu.nvrtcGetPTX(nprog, ptx);
        ptx[ptx_sz] = '\0';
        vx_cu.nvrtcDestroyProgram(&nprog);

        vx_cu_module mod = NULL;
        vx_cu_result cr = vx_cu.ModuleLoadData(&mod, ptx);
        free(ptx);
        if (cr != VX_CUDA_SUCCESS || !mod) {
            vx_cu_set_err("cuModuleLoadData", cr);
            return NULL;
        }
        vx_compute_program* p = (vx_compute_program*)calloc(1, sizeof(vx_compute_program));
        if (!p) { vx_cu.ModuleUnload(mod); return NULL; }
        p->dev = d;
        p->cu_mod = mod;
        return p;
    }
}

static inline vx_compute_program* vx_compute_program_load(vx_compute_device* d, const char* mod_name) {
    const vx_compute_mod_entry* e = vx_compute_find_mod(mod_name);
    if (!e) {
        char buf[256];
        snprintf(buf, sizeof(buf), "compute module `%s` is not registered (did you `import %s;`?)", mod_name, mod_name);
        vx_compute_set_err(buf);
        return NULL;
    }
    const char* dev_backend = vx_compute_device_backend_name(d);
    if (strcmp(e->backend, dev_backend) != 0) {
        char buf[256];
        snprintf(buf, sizeof(buf), "compute module `%s` was compiled for `%s`, but device uses `%s`", mod_name, e->backend, dev_backend);
        vx_compute_set_err(buf);
        return NULL;
    }
    return vx_compute_program_compile(d, e->source, e->len);
}

static inline void vx_compute_program_destroy(vx_compute_program* p) {
    if (!p) return;
    if (p->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        if (p->cl_prog) vx_cl.ReleaseProgram(p->cl_prog);
    } else {
        if (p->cu_mod) vx_cu.ModuleUnload(p->cu_mod);
    }
    free(p);
}

static inline vx_compute_buffer* vx_compute_buffer_alloc(vx_compute_device* d, size_t bytes, uint64_t count) {
    if (!d) return NULL;
    size_t alloc_bytes = bytes > 0 ? bytes : 1;
    vx_compute_buffer* b = (vx_compute_buffer*)calloc(1, sizeof(vx_compute_buffer));
    if (!b) return NULL;
    b->dev = d;
    b->bytes = bytes;
    b->count = count;
    if (d->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = 0;
        b->cl_mem = vx_cl.CreateBuffer(d->cl_ctx, VX_CL_MEM_READ_WRITE, alloc_bytes, NULL, &err);
        if (!b->cl_mem || err != VX_CL_SUCCESS) {
            free(b);
            vx_compute_set_err("clCreateBuffer failed");
            return NULL;
        }
    } else {
        vx_cu.CtxSetCurrent(d->cu_ctx);
        vx_cu_result cr = vx_cu.MemAlloc(&b->cu_ptr, alloc_bytes);
        if (cr != VX_CUDA_SUCCESS) {
            free(b);
            vx_cu_set_err("cuMemAlloc", cr);
            return NULL;
        }
    }
    return b;
}

static inline void vx_compute_buffer_destroy(vx_compute_buffer* b) {
    if (!b) return;
    if (b->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        if (b->cl_mem) vx_cl.ReleaseMemObject(b->cl_mem);
    } else {
        if (b->cu_ptr) vx_cu.MemFree(b->cu_ptr);
    }
    free(b);
}

static inline bool vx_compute_buffer_write(vx_compute_buffer* b, const void* src, size_t bytes) {
    if (!b || !src) return false;
    if (bytes == 0) return true;
    if (bytes > b->bytes) {
        vx_compute_set_err("buffer write exceeds buffer size");
        return false;
    }
    if (b->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = vx_cl.EnqueueWriteBuffer(b->dev->cl_queue, b->cl_mem, VX_CL_TRUE, 0, bytes, src, 0, NULL, NULL);
        if (err != VX_CL_SUCCESS) { vx_compute_set_err("clEnqueueWriteBuffer failed"); return false; }
        return true;
    } else {
        vx_cu.CtxSetCurrent(b->dev->cu_ctx);
        vx_cu_result cr = vx_cu.MemcpyHtoD(b->cu_ptr, src, bytes);
        if (cr != VX_CUDA_SUCCESS) { vx_cu_set_err("cuMemcpyHtoD", cr); return false; }
        return true;
    }
}

static inline bool vx_compute_buffer_read(const vx_compute_buffer* b, void* dst, size_t bytes) {
    if (!b || !dst) return false;
    if (bytes == 0) return true;
    if (bytes > b->bytes) {
        vx_compute_set_err("buffer read exceeds buffer size");
        return false;
    }
    if (b->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = vx_cl.EnqueueReadBuffer(b->dev->cl_queue, b->cl_mem, VX_CL_TRUE, 0, bytes, dst, 0, NULL, NULL);
        if (err != VX_CL_SUCCESS) { vx_compute_set_err("clEnqueueReadBuffer failed"); return false; }
        return true;
    } else {
        vx_cu.CtxSetCurrent(b->dev->cu_ctx);
        vx_cu_result cr = vx_cu.MemcpyDtoH(dst, b->cu_ptr, bytes);
        if (cr != VX_CUDA_SUCCESS) { vx_cu_set_err("cuMemcpyDtoH", cr); return false; }
        return true;
    }
}

static inline vx_compute_kernel* vx_compute_kernel_create(vx_compute_program* p, const char* name) {
    if (!p || !name) return NULL;
    vx_compute_kernel* k = (vx_compute_kernel*)calloc(1, sizeof(vx_compute_kernel));
    if (!k) return NULL;
    k->dev = p->dev;
    if (p->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = 0;
        k->cl_kernel = vx_cl.CreateKernel(p->cl_prog, name, &err);
        if (!k->cl_kernel || err != VX_CL_SUCCESS) {
            free(k);
            vx_compute_set_err("clCreateKernel failed (check kernel name)");
            return NULL;
        }
    } else {
        vx_cu.CtxSetCurrent(p->dev->cu_ctx);
        vx_cu_result cr = vx_cu.ModuleGetFunction(&k->cu_func, p->cu_mod, name);
        if (cr != VX_CUDA_SUCCESS || !k->cu_func) {
            free(k);
            vx_cu_set_err("cuModuleGetFunction", cr);
            return NULL;
        }
    }
    return k;
}

static inline void vx_compute_kernel_destroy(vx_compute_kernel* k) {
    if (!k) return;
    if (k->dev->backend == VX_COMPUTE_BACKEND_OPENCL && k->cl_kernel) {
        vx_cl.ReleaseKernel(k->cl_kernel);
    }
    free(k);
}

static inline void vx_compute_kernel_reset_args(vx_compute_kernel* k) {
    if (k) k->arg_idx = 0;
}

static inline bool vx_compute_kernel_push_scalar(vx_compute_kernel* k, const void* val, size_t sz) {
    if (!k || k->arg_idx >= VX_COMPUTE_MAX_ARGS || sz > sizeof(uint64_t)) return false;
    if (k->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = vx_cl.SetKernelArg(k->cl_kernel, k->arg_idx, sz, val);
        if (err != VX_CL_SUCCESS) { vx_compute_set_err("clSetKernelArg failed"); return false; }
        k->arg_idx += 1;
        return true;
    } else {
        k->cu_storage[k->arg_idx] = 0;
        memcpy(&k->cu_storage[k->arg_idx], val, sz);
        k->cu_params[k->arg_idx] = &k->cu_storage[k->arg_idx];
        k->arg_idx += 1;
        return true;
    }
}

static inline bool vx_compute_kernel_push_buf(vx_compute_kernel* k, const vx_compute_buffer* b) {
    if (!k || !b || k->arg_idx + 2 > VX_COMPUTE_MAX_ARGS) return false;
    if (k->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        vx_cl_int err = vx_cl.SetKernelArg(k->cl_kernel, k->arg_idx, sizeof(vx_cl_mem), &b->cl_mem);
        if (err != VX_CL_SUCCESS) { vx_compute_set_err("clSetKernelArg (buf) failed"); return false; }
        k->arg_idx += 1;
        return vx_compute_kernel_push_scalar(k, &b->count, sizeof(uint64_t));
    } else {
        k->cu_storage[k->arg_idx] = (uint64_t)b->cu_ptr;
        k->cu_params[k->arg_idx] = &k->cu_storage[k->arg_idx];
        k->arg_idx += 1;
        return vx_compute_kernel_push_scalar(k, &b->count, sizeof(uint64_t));
    }
}

static inline bool vx_compute_kernel_push_i32(vx_compute_kernel* k, int32_t v) { return vx_compute_kernel_push_scalar(k, &v, sizeof(v)); }
static inline bool vx_compute_kernel_push_u32(vx_compute_kernel* k, uint32_t v) { return vx_compute_kernel_push_scalar(k, &v, sizeof(v)); }
static inline bool vx_compute_kernel_push_i64(vx_compute_kernel* k, int64_t v) { return vx_compute_kernel_push_scalar(k, &v, sizeof(v)); }
static inline bool vx_compute_kernel_push_u64(vx_compute_kernel* k, uint64_t v) { return vx_compute_kernel_push_scalar(k, &v, sizeof(v)); }
static inline bool vx_compute_kernel_push_f32(vx_compute_kernel* k, float v) { return vx_compute_kernel_push_scalar(k, &v, sizeof(v)); }
static inline bool vx_compute_kernel_push_f64(vx_compute_kernel* k, double v) { return vx_compute_kernel_push_scalar(k, &v, sizeof(v)); }

static inline bool vx_compute_kernel_dispatch(vx_compute_kernel* k, size_t global_x, size_t local_x) {
    if (!k || global_x == 0) return true;
    if (local_x == 0) local_x = 256;
    if (k->dev->backend == VX_COMPUTE_BACKEND_OPENCL) {
        size_t padded_x = ((global_x + local_x - 1) / local_x) * local_x;
        vx_cl_int err = vx_cl.EnqueueNDRangeKernel(k->dev->cl_queue, k->cl_kernel, 1, NULL, &padded_x, &local_x, 0, NULL, NULL);
        if (err != VX_CL_SUCCESS) { vx_compute_set_err("clEnqueueNDRangeKernel failed"); return false; }
        err = vx_cl.Finish(k->dev->cl_queue);
        if (err != VX_CL_SUCCESS) { vx_compute_set_err("clFinish failed"); return false; }
        return true;
    } else {
        vx_cu.CtxSetCurrent(k->dev->cu_ctx);
        unsigned int grid_x = (unsigned int)((global_x + local_x - 1) / local_x);
        vx_cu_result cr = vx_cu.LaunchKernel(k->cu_func, grid_x, 1, 1, (unsigned int)local_x, 1, 1, 0, NULL, k->cu_params, NULL);
        if (cr != VX_CUDA_SUCCESS) { vx_cu_set_err("cuLaunchKernel", cr); return false; }
        cr = vx_cu.CtxSynchronize();
        if (cr != VX_CUDA_SUCCESS) { vx_cu_set_err("cuCtxSynchronize", cr); return false; }
        return true;
    }
}

static inline bool vx_compute_finish(vx_compute_device* d) {
    if (!d) return false;
    if (d->backend == VX_COMPUTE_BACKEND_OPENCL) {
        return vx_cl.Finish(d->cl_queue) == VX_CL_SUCCESS;
    } else {
        vx_cu.CtxSetCurrent(d->cu_ctx);
        return vx_cu.CtxSynchronize() == VX_CUDA_SUCCESS;
    }
}

#endif

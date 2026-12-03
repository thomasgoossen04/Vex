/* vx_opengl.h: zero-dependency OpenGL 4.5 / 3.3 backend shim for `gpu.backends.opengl`.
 *
 * Dynamically loads libEGL + libGL on Linux and opengl32.dll + gdi32.dll (WGL) on Windows
 * (no mesa-dev / gl headers or link libs required at compile time), supports headless contexts
 * for offscreen rendering & compute, and emulates the Vex bindless + push-constant resource
 * model via UBOs, texture units, and SSBO bindings.
 */
#ifndef VX_OPENGL_H
#define VX_OPENGL_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif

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
#include <windows.h>
#else
#include <dlfcn.h>
#include <fcntl.h>
#include <unistd.h>
#endif

typedef unsigned int   vx_GLenum;
typedef unsigned char  vx_GLboolean;
typedef unsigned int   vx_GLbitfield;
typedef int            vx_GLint;
typedef unsigned int   vx_GLuint;
typedef int            vx_GLsizei;
typedef float          vx_GLfloat;
typedef double         vx_GLdouble;
typedef char           vx_GLchar;
typedef ptrdiff_t      vx_GLintptr;
typedef ptrdiff_t      vx_GLsizeiptr;
typedef unsigned char  vx_GLubyte;

/* GL constants */
#define VX_GL_FALSE                   0
#define VX_GL_TRUE                    1
#define VX_GL_TRIANGLES               0x0004
#define VX_GL_TRIANGLE_STRIP          0x0005
#define VX_GL_LINES                   0x0001
#define VX_GL_LINE_STRIP              0x0003
#define VX_GL_POINTS                  0x0000
#define VX_GL_UNSIGNED_BYTE           0x1401
#define VX_GL_UNSIGNED_SHORT          0x1403
#define VX_GL_INT                     0x1404
#define VX_GL_UNSIGNED_INT            0x1405
#define VX_GL_FLOAT                   0x1406
#define VX_GL_DEPTH_BUFFER_BIT        0x00000100
#define VX_GL_COLOR_BUFFER_BIT        0x00004000
#define VX_GL_TEXTURE_2D              0x0DE1
#define VX_GL_TEXTURE0                0x84C0
#define VX_GL_RGBA                    0x1908
#define VX_GL_RGBA8                   0x8058
#define VX_GL_RGBA16F                 0x881A
#define VX_GL_RGBA32F                 0x8814
#define VX_GL_DEPTH_COMPONENT         0x1902
#define VX_GL_DEPTH_COMPONENT32F      0x8CAC
#define VX_GL_NEAREST                 0x2600
#define VX_GL_LINEAR                  0x2601
#define VX_GL_REPEAT                  0x2901
#define VX_GL_CLAMP_TO_EDGE           0x812F
#define VX_GL_MIRRORED_REPEAT         0x8370
#define VX_GL_TEXTURE_MAG_FILTER      0x2800
#define VX_GL_TEXTURE_MIN_FILTER      0x2801
#define VX_GL_TEXTURE_WRAP_S          0x2802
#define VX_GL_TEXTURE_WRAP_T          0x2803
#define VX_GL_ARRAY_BUFFER            0x8892
#define VX_GL_ELEMENT_ARRAY_BUFFER    0x8893
#define VX_GL_UNIFORM_BUFFER          0x8A11
#define VX_GL_SHADER_STORAGE_BUFFER   0x90D2
#define VX_GL_COPY_READ_BUFFER        0x8F36
#define VX_GL_COPY_WRITE_BUFFER       0x8F37
#define VX_GL_DYNAMIC_DRAW            0x88E8
#define VX_GL_FRAGMENT_SHADER         0x8B30
#define VX_GL_VERTEX_SHADER           0x8B31
#define VX_GL_COMPUTE_SHADER          0x91B9
#define VX_GL_COMPILE_STATUS          0x8B81
#define VX_GL_LINK_STATUS             0x8B82
#define VX_GL_FRAMEBUFFER             0x8D40
#define VX_GL_COLOR_ATTACHMENT0       0x8CE0
#define VX_GL_DEPTH_ATTACHMENT        0x8D00
#define VX_GL_RENDERER                0x1F01
#define VX_GL_LOWER_LEFT              0x8CA1
#define VX_GL_ZERO_TO_ONE             0x935F
#define VX_GL_MAJOR_VERSION           0x821B
#define VX_GL_MINOR_VERSION           0x821C
#define VX_GL_MAX_TEXTURE_SIZE        0x0D33
#define VX_GL_DEPTH_TEST              0x0B71
#define VX_GL_BLEND                   0x0BE2
#define VX_GL_CULL_FACE               0x0B44
#define VX_GL_SCISSOR_TEST            0x0C11
#define VX_GL_CW                      0x0900
#define VX_GL_CCW                     0x0901
#define VX_GL_FRONT_AND_BACK          0x0408
#define VX_GL_LINE                    0x1B01
#define VX_GL_FILL                    0x1B02
#define VX_GL_UPPER_LEFT              0x8CA2
#define VX_GL_SRC_ALPHA               0x0302
#define VX_GL_ONE_MINUS_SRC_ALPHA     0x0303
#define VX_GL_ONE                     1
#define VX_GL_ALL_BARRIER_BITS        0xFFFFFFFFu
#define VX_GL_TEXTURE_3D              0x806F
#define VX_GL_TEXTURE_CUBE_MAP        0x8513
#define VX_GL_TEXTURE_CUBE_MAP_POSITIVE_X 0x8515
#define VX_GL_TEXTURE_2D_ARRAY        0x8C1A
#define VX_GL_TEXTURE_2D_MULTISAMPLE  0x9100
#define VX_GL_TEXTURE_BASE_LEVEL      0x813C
#define VX_GL_TEXTURE_MAX_LEVEL       0x813D
#define VX_GL_TEXTURE_CUBE_MAP_SEAMLESS 0x884F
#define VX_GL_RED                     0x1903
#define VX_GL_RG                      0x8227
#define VX_GL_RGB                     0x1907
#define VX_GL_BGRA                    0x80E1
#define VX_GL_RED_INTEGER             0x8D94
#define VX_GL_DEPTH_STENCIL           0x84F9
#define VX_GL_HALF_FLOAT              0x140B
#define VX_GL_UNSIGNED_INT_24_8       0x84FA
#define VX_GL_FLOAT_32_UNSIGNED_INT_24_8_REV 0x8DAD
#define VX_GL_UNSIGNED_INT_10F_11F_11F_REV 0x8C3B
#define VX_GL_UNSIGNED_INT_2_10_10_10_REV 0x8368
#define VX_GL_SRGB8_ALPHA8            0x8C43
#define VX_GL_PIXEL_PACK_BUFFER       0x88EB
#define VX_GL_PIXEL_UNPACK_BUFFER     0x88EC
#define VX_GL_UNPACK_ROW_LENGTH       0x0CF2
#define VX_GL_UNPACK_IMAGE_HEIGHT     0x806E
#define VX_GL_UNPACK_ALIGNMENT        0x0CF5
#define VX_GL_PACK_ROW_LENGTH         0x0D02
#define VX_GL_PACK_ALIGNMENT          0x0D05
#define VX_GL_READ_FRAMEBUFFER        0x8CA8
#define VX_GL_DRAW_FRAMEBUFFER        0x8CA9
#define VX_GL_DEPTH_STENCIL_ATTACHMENT 0x821A
#define VX_GL_STENCIL_BUFFER_BIT      0x00000400
#define VX_GL_STENCIL_TEST            0x0B90
#define VX_GL_FRONT                   0x0404
#define VX_GL_BACK                    0x0405
#define VX_GL_SYNC_GPU_COMMANDS_COMPLETE 0x9117
#define VX_GL_SYNC_FLUSH_COMMANDS_BIT 0x00000001
#define VX_GL_ALREADY_SIGNALED        0x911A
#define VX_GL_TIMEOUT_EXPIRED         0x911B
#define VX_GL_CONDITION_SATISFIED     0x911C
#define VX_GL_TIMESTAMP               0x8E28
#define VX_GL_QUERY_RESULT            0x8866
#define VX_GL_QUERY_RESULT_AVAILABLE  0x8867
#define VX_GL_DEBUG_SOURCE_APPLICATION 0x824A
#define VX_GL_DEBUG_TYPE_MARKER       0x8268
#define VX_GL_DEBUG_SEVERITY_NOTIFICATION 0x826B
#define VX_GL_DRAW_INDIRECT_BUFFER    0x8F3F
#define VX_GL_DISPATCH_INDIRECT_BUFFER 0x90EE
#define VX_GL_PARAMETER_BUFFER        0x80EE
#define VX_GL_NUM_EXTENSIONS          0x821D
#define VX_GL_EXTENSIONS              0x1F03
#define VX_GL_MAX_SAMPLES             0x8D57

/* EGL constants */
#define VX_EGL_DEFAULT_DISPLAY        ((void*)0)
#define VX_EGL_NO_CONTEXT             ((void*)0)
#define VX_EGL_NO_DISPLAY             ((void*)0)
#define VX_EGL_NO_SURFACE             ((void*)0)
#define VX_EGL_NONE                   0x3038
#define VX_EGL_SURFACE_TYPE           0x3033
#define VX_EGL_PBUFFER_BIT            0x0001
#define VX_EGL_RENDERABLE_TYPE        0x3040
#define VX_EGL_OPENGL_BIT             0x0008
#define VX_EGL_OPENGL_API             0x30A2
#define VX_EGL_CONTEXT_MAJOR_VERSION  0x3098
#define VX_EGL_CONTEXT_MINOR_VERSION  0x30FB
#define VX_EGL_CONTEXT_OPENGL_PROFILE_MASK 0x30FD
#define VX_EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT 0x00000001
#define VX_EGL_WIDTH                  0x3057
#define VX_EGL_HEIGHT                 0x3056

#define VX_GL_MAX_RESOURCES 1024
#define VX_GL_SWAPCHAIN_TEX 0x7F000001u

typedef struct vx_gl_buffer_slot {
    bool alive;
    uint32_t gen;
    vx_GLuint gl_id;
    size_t size;
} vx_gl_buffer_slot;

typedef struct vx_gl_tex_slot {
    bool alive;
    uint32_t gen;
    vx_GLuint gl_id;
    uint32_t width;
    uint32_t height;
    uint32_t format;      /* gpu.backend.format_code */
    vx_GLenum target;     /* GL_TEXTURE_2D / 3D / CUBE_MAP / 2D_ARRAY / 2D_MULTISAMPLE */
    uint32_t depth;       /* 3D depth (1 otherwise) */
    uint32_t layers;      /* array layers (6 for cubes) */
    uint32_t mips;
    uint32_t samples;
} vx_gl_tex_slot;

typedef struct vx_gl_sampler_slot {
    bool alive;
    uint32_t gen;
    vx_GLuint gl_id;
} vx_gl_sampler_slot;

typedef struct vx_gl_pipe_slot {
    bool alive;
    uint32_t gen;
    vx_GLuint program;
    bool is_compute;
    uint32_t topology;
    uint32_t blend_mode;
    bool depth_test;
    bool depth_write;
    uint32_t depth_cmp;  /* Vex `CompareOp` order */
    uint32_t cull;       /* 0 = none, 1 = back, 2 = front */
    bool front_cw;
    bool wireframe;
    bool stencil;
    uint32_t stencil_front[4]; /* fail, depth_fail, pass (GL ops), compare (GL func) */
    uint32_t stencil_back[4];
    uint32_t stencil_read_mask;
    uint32_t stencil_write_mask;
    uint32_t vertex_stride;
    vx_gpu_vertex_attr vattrs[16];
    size_t vattr_count;
    vx_gpu_handle_binding bindings[32];
    size_t binding_count;
} vx_gl_pipe_slot;

typedef struct vx_gl_ctx {
    void* egl_lib;
    void* gl_lib;
    void* egl_dpy;
    void* egl_ctx;
    void* egl_surf;
    /* Window surface (EGL window surface on Linux X11 / Wayland) */
    void* win_egl_dpy;
    void* win_egl_ctx;
    void* win_egl_surf;
    void* wl_egl_lib;
    void* wl_egl_win;
    void (*wl_egl_window_resize)(void*, int, int, int, int);
    void (*wl_egl_window_destroy)(void*);
    bool surf_transparent;
    uint32_t surf_w;
    uint32_t surf_h;
    uint32_t surf_frame;
    unsigned int (*eglSwapBuffers)(void*, void*);
#if defined(_WIN32)
    /* Windows WGL state (dynamically loaded from opengl32.dll + gdi32.dll) */
    HMODULE wgl_gl_lib;
    HMODULE wgl_gdi_lib;
    HWND dummy_hwnd;
    HDC dummy_hdc;
    HGLRC dummy_hglrc;
    HWND win_hwnd;
    HDC win_hdc;
    HGLRC win_hglrc;
    int (WINAPI *gdi_ChoosePixelFormat)(HDC, const PIXELFORMATDESCRIPTOR*);
    BOOL (WINAPI *gdi_SetPixelFormat)(HDC, int, const PIXELFORMATDESCRIPTOR*);
    int (WINAPI *gdi_GetPixelFormat)(HDC);
    BOOL (WINAPI *gdi_SwapBuffers)(HDC);
    HGLRC (WINAPI *wgl_CreateContext)(HDC);
    BOOL (WINAPI *wgl_DeleteContext)(HGLRC);
    BOOL (WINAPI *wgl_MakeCurrent)(HDC, HGLRC);
    PROC (WINAPI *wgl_GetProcAddress)(LPCSTR);
    HGLRC (WINAPI *wgl_CreateContextAttribsARB)(HDC, HGLRC, const int*);
    BOOL (WINAPI *wgl_SwapIntervalEXT)(int);
#endif
    int major;
    int minor;
    /* glClipControl(GL_UPPER_LEFT, GL_ZERO_TO_ONE) is active; shaders need no remap. */
    bool clip_control;
    int max_tex_2d;
    char renderer[256];
    char last_error[512];
    char init_log[1024];

    vx_GLuint push_ubo;
    vx_GLuint default_vao;
    vx_GLuint render_fbo;
    vx_GLuint blit_fbos[2];         /* read / draw FBOs for blits, resolves and readbacks */
    /* Window frames are drawn into this texture, top row first like every render target, and
     * flipped onto the default framebuffer at present. */
    vx_GLuint swap_tex;
    uint32_t swap_tex_w, swap_tex_h;
    uint32_t pass_resolve_tex;      /* MSAA resolve target of the open render pass */
    uint32_t pass_color_tex;
    uint32_t stencil_ref;

    /* Submission timeline: one fence sync per submit, ring indexed by value. */
    void* syncs[64];
    uint64_t sync_vals[64];
    uint64_t submitted_value;
    uint64_t completed_value;
    uint32_t next_cmd;
    /* Timestamp query sets: GL query objects allocated per set. */
    struct { bool alive; vx_GLuint* ids; uint32_t count; } query_sets[64];
    bool has_bc;
    bool has_astc;
    bool has_debug;
    int max_samples;
    void* egl_make_current;         /* cached eglMakeCurrent */
    uint32_t bound_pipe;
    uint32_t bound_index_type;
    size_t bound_index_offset;

    vx_gl_buffer_slot buffers[VX_GL_MAX_RESOURCES];
    uint32_t buf_count;
    vx_gl_tex_slot textures[VX_GL_MAX_RESOURCES];
    uint32_t tex_count;
    vx_gl_sampler_slot samplers[VX_GL_MAX_RESOURCES];
    uint32_t smp_count;
    vx_gl_pipe_slot pipes[VX_GL_MAX_RESOURCES];
    uint32_t pipe_count;

    /* GL function pointers */
    const vx_GLubyte* (*glGetString)(vx_GLenum);
    void (*glGetIntegerv)(vx_GLenum, vx_GLint*);
    void (*glGenBuffers)(vx_GLsizei, vx_GLuint*);
    void (*glDeleteBuffers)(vx_GLsizei, const vx_GLuint*);
    void (*glBindBuffer)(vx_GLenum, vx_GLuint);
    void (*glBufferData)(vx_GLenum, vx_GLsizeiptr, const void*, vx_GLenum);
    void (*glBufferSubData)(vx_GLenum, vx_GLintptr, vx_GLsizeiptr, const void*);
    void (*glGetBufferSubData)(vx_GLenum, vx_GLintptr, vx_GLsizeiptr, void*);
    void (*glBindBufferBase)(vx_GLenum, vx_GLuint, vx_GLuint);
    void (*glCopyBufferSubData)(vx_GLenum, vx_GLenum, vx_GLintptr, vx_GLintptr, vx_GLsizeiptr);
    void (*glGenTextures)(vx_GLsizei, vx_GLuint*);
    void (*glDeleteTextures)(vx_GLsizei, const vx_GLuint*);
    void (*glBindTexture)(vx_GLenum, vx_GLuint);
    void (*glActiveTexture)(vx_GLenum);
    void (*glTexImage2D)(vx_GLenum, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLint, vx_GLenum, vx_GLenum, const void*);
    void (*glTexSubImage2D)(vx_GLenum, vx_GLint, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLenum, vx_GLenum, const void*);
    void (*glTexParameteri)(vx_GLenum, vx_GLenum, vx_GLint);
    void (*glGenSamplers)(vx_GLsizei, vx_GLuint*);
    void (*glDeleteSamplers)(vx_GLsizei, const vx_GLuint*);
    void (*glBindSampler)(vx_GLuint, vx_GLuint);
    void (*glSamplerParameteri)(vx_GLuint, vx_GLenum, vx_GLint);
    void (*glGenFramebuffers)(vx_GLsizei, vx_GLuint*);
    void (*glDeleteFramebuffers)(vx_GLsizei, const vx_GLuint*);
    void (*glBindFramebuffer)(vx_GLenum, vx_GLuint);
    void (*glFramebufferTexture2D)(vx_GLenum, vx_GLenum, vx_GLenum, vx_GLuint, vx_GLint);
    void (*glReadPixels)(vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLenum, vx_GLenum, void*);
    void (*glGenVertexArrays)(vx_GLsizei, vx_GLuint*);
    void (*glDeleteVertexArrays)(vx_GLsizei, const vx_GLuint*);
    void (*glBindVertexArray)(vx_GLuint);
    void (*glEnableVertexAttribArray)(vx_GLuint);
    void (*glVertexAttribPointer)(vx_GLuint, vx_GLint, vx_GLenum, vx_GLboolean, vx_GLsizei, const void*);
    void (*glVertexAttribIPointer)(vx_GLuint, vx_GLint, vx_GLenum, vx_GLsizei, const void*);
    vx_GLuint (*glCreateShader)(vx_GLenum);
    void (*glShaderSource)(vx_GLuint, vx_GLsizei, const vx_GLchar* const*, const vx_GLint*);
    void (*glCompileShader)(vx_GLuint);
    void (*glGetShaderiv)(vx_GLuint, vx_GLenum, vx_GLint*);
    void (*glGetShaderInfoLog)(vx_GLuint, vx_GLsizei, vx_GLsizei*, vx_GLchar*);
    void (*glDeleteShader)(vx_GLuint);
    vx_GLuint (*glCreateProgram)(void);
    void (*glAttachShader)(vx_GLuint, vx_GLuint);
    void (*glLinkProgram)(vx_GLuint);
    void (*glGetProgramiv)(vx_GLuint, vx_GLenum, vx_GLint*);
    void (*glGetProgramInfoLog)(vx_GLuint, vx_GLsizei, vx_GLsizei*, vx_GLchar*);
    void (*glUseProgram)(vx_GLuint);
    void (*glDeleteProgram)(vx_GLuint);
    void (*glViewport)(vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei);
    void (*glScissor)(vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei);
    void (*glClearColor)(vx_GLfloat, vx_GLfloat, vx_GLfloat, vx_GLfloat);
    void (*glClearDepth)(vx_GLdouble);
    void (*glClear)(vx_GLbitfield);
    void (*glDrawArrays)(vx_GLenum, vx_GLint, vx_GLsizei);
    void (*glDrawElements)(vx_GLenum, vx_GLsizei, vx_GLenum, const void*);
    void (*glDispatchCompute)(vx_GLuint, vx_GLuint, vx_GLuint);
    void (*glMemoryBarrier)(vx_GLbitfield);
    void (*glFinish)(void);
    void (*glEnable)(vx_GLenum);
    void (*glDisable)(vx_GLenum);
    void (*glBlendFunc)(vx_GLenum, vx_GLenum);
    void (*glDepthMask)(vx_GLboolean);
    void (*glClipControl)(vx_GLenum, vx_GLenum);
    /* Optional (loaded when present; features check them before use) */
    void (*glTexStorage2D)(vx_GLenum, vx_GLsizei, vx_GLenum, vx_GLsizei, vx_GLsizei);
    void (*glTexStorage3D)(vx_GLenum, vx_GLsizei, vx_GLenum, vx_GLsizei, vx_GLsizei, vx_GLsizei);
    void (*glTexStorage2DMultisample)(vx_GLenum, vx_GLsizei, vx_GLenum, vx_GLsizei, vx_GLsizei, vx_GLboolean);
    void (*glTexImage2DMultisample)(vx_GLenum, vx_GLsizei, vx_GLenum, vx_GLsizei, vx_GLsizei, vx_GLboolean);
    void (*glTexImage3D)(vx_GLenum, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLsizei, vx_GLint, vx_GLenum, vx_GLenum, const void*);
    void (*glTexSubImage3D)(vx_GLenum, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLsizei, vx_GLenum, vx_GLenum, const void*);
    void (*glCompressedTexImage2D)(vx_GLenum, vx_GLint, vx_GLenum, vx_GLsizei, vx_GLsizei, vx_GLint, vx_GLsizei, const void*);
    void (*glCompressedTexImage3D)(vx_GLenum, vx_GLint, vx_GLenum, vx_GLsizei, vx_GLsizei, vx_GLsizei, vx_GLint, vx_GLsizei, const void*);
    void (*glCompressedTexSubImage2D)(vx_GLenum, vx_GLint, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLenum, vx_GLsizei, const void*);
    void (*glCompressedTexSubImage3D)(vx_GLenum, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLsizei, vx_GLenum, vx_GLsizei, const void*);
    void (*glPixelStorei)(vx_GLenum, vx_GLint);
    void (*glFramebufferTextureLayer)(vx_GLenum, vx_GLenum, vx_GLuint, vx_GLint, vx_GLint);
    void (*glBlitFramebuffer)(vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLbitfield, vx_GLenum);
    void (*glCopyImageSubData)(vx_GLuint, vx_GLenum, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLuint, vx_GLenum, vx_GLint, vx_GLint, vx_GLint, vx_GLint, vx_GLsizei, vx_GLsizei, vx_GLsizei);
    void (*glGenerateMipmap)(vx_GLenum);
    void (*glReadBuffer)(vx_GLenum);
    void (*glDrawBuffers)(vx_GLsizei, const vx_GLenum*);
    void* (*glFenceSync)(vx_GLenum, vx_GLbitfield);
    vx_GLenum (*glClientWaitSync)(void*, vx_GLbitfield, uint64_t);
    void (*glDeleteSync)(void*);
    void (*glFlush)(void);
    void (*glGenQueries)(vx_GLsizei, vx_GLuint*);
    void (*glDeleteQueries)(vx_GLsizei, const vx_GLuint*);
    void (*glQueryCounter)(vx_GLuint, vx_GLenum);
    void (*glGetQueryObjectui64v)(vx_GLuint, vx_GLenum, uint64_t*);
    void (*glGetQueryObjectiv)(vx_GLuint, vx_GLenum, vx_GLint*);
    void (*glPushDebugGroup)(vx_GLenum, vx_GLuint, vx_GLsizei, const vx_GLchar*);
    void (*glPopDebugGroup)(void);
    void (*glDebugMessageInsert)(vx_GLenum, vx_GLenum, vx_GLuint, vx_GLenum, vx_GLsizei, const vx_GLchar*);
    void (*glDrawArraysIndirect)(vx_GLenum, const void*);
    void (*glDrawElementsIndirect)(vx_GLenum, vx_GLenum, const void*);
    void (*glMultiDrawArraysIndirect)(vx_GLenum, const void*, vx_GLsizei, vx_GLsizei);
    void (*glMultiDrawElementsIndirect)(vx_GLenum, vx_GLenum, const void*, vx_GLsizei, vx_GLsizei);
    void (*glMultiDrawArraysIndirectCount)(vx_GLenum, const void*, vx_GLintptr, vx_GLsizei, vx_GLsizei);
    void (*glMultiDrawElementsIndirectCount)(vx_GLenum, vx_GLenum, const void*, vx_GLintptr, vx_GLsizei, vx_GLsizei);
    void (*glDispatchComputeIndirect)(vx_GLintptr);
    void (*glStencilFuncSeparate)(vx_GLenum, vx_GLenum, vx_GLint, vx_GLuint);
    void (*glStencilOpSeparate)(vx_GLenum, vx_GLenum, vx_GLenum, vx_GLenum);
    void (*glStencilMaskSeparate)(vx_GLenum, vx_GLuint);
    void (*glClearStencil)(vx_GLint);
    const vx_GLubyte* (*glGetStringi)(vx_GLenum, vx_GLuint);
    void (*glCullFace)(vx_GLenum);
    void (*glFrontFace)(vx_GLenum);
    void (*glDepthFunc)(vx_GLenum);
    void (*glPolygonMode)(vx_GLenum, vx_GLenum);
    void (*glBlendFuncSeparate)(vx_GLenum, vx_GLenum, vx_GLenum, vx_GLenum);
    void (*glDepthRange)(vx_GLdouble, vx_GLdouble);
    void (*glBindImageTexture)(vx_GLuint, vx_GLuint, vx_GLint, uint8_t, vx_GLint, vx_GLenum, vx_GLenum);
} vx_gl_ctx;

/* Optional entry points, loaded by both the WGL and the EGL paths. */
#define VX_GL_OPTIONAL_PROCS(X) \
    X(glTexStorage2D) X(glTexStorage3D) X(glTexStorage2DMultisample) X(glTexImage2DMultisample) \
    X(glTexImage3D) X(glTexSubImage3D) X(glCompressedTexImage2D) X(glCompressedTexImage3D) \
    X(glCompressedTexSubImage2D) X(glCompressedTexSubImage3D) X(glPixelStorei) X(glFramebufferTextureLayer) \
    X(glBlitFramebuffer) X(glCopyImageSubData) X(glGenerateMipmap) X(glReadBuffer) X(glDrawBuffers) \
    X(glFenceSync) X(glClientWaitSync) X(glDeleteSync) X(glFlush) X(glGenQueries) X(glDeleteQueries) \
    X(glQueryCounter) X(glGetQueryObjectui64v) X(glGetQueryObjectiv) X(glPushDebugGroup) X(glPopDebugGroup) \
    X(glDebugMessageInsert) X(glDrawArraysIndirect) X(glDrawElementsIndirect) X(glMultiDrawArraysIndirect) \
    X(glMultiDrawElementsIndirect) X(glMultiDrawArraysIndirectCount) X(glMultiDrawElementsIndirectCount) \
    X(glDispatchComputeIndirect) X(glStencilFuncSeparate) X(glStencilOpSeparate) X(glStencilMaskSeparate) \
    X(glClearStencil) X(glGetStringi) X(glBindImageTexture) X(glCullFace) X(glFrontFace) X(glDepthFunc) \
    X(glPolygonMode) X(glBlendFuncSeparate) X(glDepthRange)

#if defined(_WIN32)
#define VX_WGL_CONTEXT_MAJOR_VERSION_ARB    0x2091
#define VX_WGL_CONTEXT_MINOR_VERSION_ARB    0x2092
#define VX_WGL_CONTEXT_PROFILE_MASK_ARB     0x9126
#define VX_WGL_CONTEXT_CORE_PROFILE_BIT_ARB 0x00000001

static LRESULT CALLBACK vx_wgl_child_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_NCHITTEST) return HTTRANSPARENT;
    if (msg == WM_ERASEBKGND) return 1;
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static inline bool vx_wgl_load_dll_sym(HMODULE lib, void* dst, const char* name) {
    if (!lib) return false;
    FARPROC fp = GetProcAddress(lib, name);
    if (!fp) return false;
    memcpy(dst, &fp, sizeof(void*));
    return true;
}

static inline bool vx_wgl_load_sym(PROC (WINAPI *wgl_gpa)(LPCSTR), HMODULE gl_lib, void* dst, const char* name) {
    void* p = NULL;
    if (wgl_gpa) {
        PROC proc = wgl_gpa(name);
        uintptr_t v = (uintptr_t)proc;
        if (v != 0 && v != 1 && v != 2 && v != 3 && v != (uintptr_t)-1) {
            memcpy(&p, &proc, sizeof(void*));
        }
    }
    if (!p && gl_lib) {
        FARPROC fp = GetProcAddress(gl_lib, name);
        if (fp) memcpy(&p, &fp, sizeof(void*));
    }
    if (!p) return false;
    memcpy(dst, &p, sizeof(void*));
    return true;
}

static inline bool vx_wgl_set_pfd(vx_gl_ctx* c, HDC hdc) {
    if (!c || !hdc) return false;
    if (c->gdi_GetPixelFormat && c->gdi_GetPixelFormat(hdc) != 0) {
        return true;
    }
    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof(pfd));
    pfd.nSize = sizeof(pfd);
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    pfd.cAlphaBits = 8;
    pfd.cDepthBits = 24;
    pfd.cStencilBits = 8;
    pfd.iLayerType = PFD_MAIN_PLANE;
    int pf = c->gdi_ChoosePixelFormat(hdc, &pfd);
    if (pf == 0) return false;
    return c->gdi_SetPixelFormat(hdc, pf, &pfd) != FALSE;
}

static inline HGLRC vx_wgl_create_core_ctx(vx_gl_ctx* c, HDC hdc) {
    if (c->wgl_CreateContextAttribsARB) {
        const int a45[] = {
            VX_WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
            VX_WGL_CONTEXT_MINOR_VERSION_ARB, 5,
            VX_WGL_CONTEXT_PROFILE_MASK_ARB, VX_WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
            0
        };
        const int a43[] = {
            VX_WGL_CONTEXT_MAJOR_VERSION_ARB, 4,
            VX_WGL_CONTEXT_MINOR_VERSION_ARB, 3,
            VX_WGL_CONTEXT_PROFILE_MASK_ARB, VX_WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
            0
        };
        const int a33[] = {
            VX_WGL_CONTEXT_MAJOR_VERSION_ARB, 3,
            VX_WGL_CONTEXT_MINOR_VERSION_ARB, 3,
            VX_WGL_CONTEXT_PROFILE_MASK_ARB, VX_WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
            0
        };
        HGLRC rc = c->wgl_CreateContextAttribsARB(hdc, NULL, a45);
        if (!rc) rc = c->wgl_CreateContextAttribsARB(hdc, NULL, a43);
        if (!rc) rc = c->wgl_CreateContextAttribsARB(hdc, NULL, a33);
        if (rc) return rc;
    }
    return c->wgl_CreateContext(hdc);
}

static inline bool vx_wgl_load_gl_procs(vx_gl_ctx* c) {
    bool ok = true;
    #define VX_GL_REQ(f, n) do { if (!vx_wgl_load_sym(c->wgl_GetProcAddress, c->wgl_gl_lib, &(c->f), (n))) ok = false; } while (0)
    VX_GL_REQ(glGetString, "glGetString");
    VX_GL_REQ(glGetIntegerv, "glGetIntegerv");
    VX_GL_REQ(glGenBuffers, "glGenBuffers");
    VX_GL_REQ(glDeleteBuffers, "glDeleteBuffers");
    VX_GL_REQ(glBindBuffer, "glBindBuffer");
    VX_GL_REQ(glBufferData, "glBufferData");
    VX_GL_REQ(glBufferSubData, "glBufferSubData");
    VX_GL_REQ(glGetBufferSubData, "glGetBufferSubData");
    VX_GL_REQ(glBindBufferBase, "glBindBufferBase");
    VX_GL_REQ(glCopyBufferSubData, "glCopyBufferSubData");
    VX_GL_REQ(glGenTextures, "glGenTextures");
    VX_GL_REQ(glDeleteTextures, "glDeleteTextures");
    VX_GL_REQ(glBindTexture, "glBindTexture");
    VX_GL_REQ(glActiveTexture, "glActiveTexture");
    VX_GL_REQ(glTexImage2D, "glTexImage2D");
    VX_GL_REQ(glTexSubImage2D, "glTexSubImage2D");
    VX_GL_REQ(glTexParameteri, "glTexParameteri");
    VX_GL_REQ(glGenSamplers, "glGenSamplers");
    VX_GL_REQ(glDeleteSamplers, "glDeleteSamplers");
    VX_GL_REQ(glBindSampler, "glBindSampler");
    VX_GL_REQ(glSamplerParameteri, "glSamplerParameteri");
    VX_GL_REQ(glGenFramebuffers, "glGenFramebuffers");
    VX_GL_REQ(glDeleteFramebuffers, "glDeleteFramebuffers");
    VX_GL_REQ(glBindFramebuffer, "glBindFramebuffer");
    VX_GL_REQ(glFramebufferTexture2D, "glFramebufferTexture2D");
    VX_GL_REQ(glReadPixels, "glReadPixels");
    VX_GL_REQ(glGenVertexArrays, "glGenVertexArrays");
    VX_GL_REQ(glDeleteVertexArrays, "glDeleteVertexArrays");
    VX_GL_REQ(glBindVertexArray, "glBindVertexArray");
    VX_GL_REQ(glEnableVertexAttribArray, "glEnableVertexAttribArray");
    VX_GL_REQ(glVertexAttribPointer, "glVertexAttribPointer");
    VX_GL_REQ(glVertexAttribIPointer, "glVertexAttribIPointer");
    VX_GL_REQ(glCreateShader, "glCreateShader");
    VX_GL_REQ(glShaderSource, "glShaderSource");
    VX_GL_REQ(glCompileShader, "glCompileShader");
    VX_GL_REQ(glGetShaderiv, "glGetShaderiv");
    VX_GL_REQ(glGetShaderInfoLog, "glGetShaderInfoLog");
    VX_GL_REQ(glDeleteShader, "glDeleteShader");
    VX_GL_REQ(glCreateProgram, "glCreateProgram");
    VX_GL_REQ(glAttachShader, "glAttachShader");
    VX_GL_REQ(glLinkProgram, "glLinkProgram");
    VX_GL_REQ(glGetProgramiv, "glGetProgramiv");
    VX_GL_REQ(glGetProgramInfoLog, "glGetProgramInfoLog");
    VX_GL_REQ(glUseProgram, "glUseProgram");
    VX_GL_REQ(glDeleteProgram, "glDeleteProgram");
    VX_GL_REQ(glViewport, "glViewport");
    VX_GL_REQ(glScissor, "glScissor");
    VX_GL_REQ(glClearColor, "glClearColor");
    VX_GL_REQ(glClearDepth, "glClearDepth");
    VX_GL_REQ(glClear, "glClear");
    VX_GL_REQ(glDrawArrays, "glDrawArrays");
    VX_GL_REQ(glDrawElements, "glDrawElements");
    VX_GL_REQ(glFinish, "glFinish");
    VX_GL_REQ(glEnable, "glEnable");
    VX_GL_REQ(glDisable, "glDisable");
    VX_GL_REQ(glBlendFunc, "glBlendFunc");
    VX_GL_REQ(glDepthMask, "glDepthMask");
    #undef VX_GL_REQ

    /* Optional GL 4.3+ compute functions */
    vx_wgl_load_sym(c->wgl_GetProcAddress, c->wgl_gl_lib, &c->glDispatchCompute, "glDispatchCompute");
    vx_wgl_load_sym(c->wgl_GetProcAddress, c->wgl_gl_lib, &c->glMemoryBarrier, "glMemoryBarrier");
    /* Optional GL 4.5 clip control ([0, 1] clip depth) */
    vx_wgl_load_sym(c->wgl_GetProcAddress, c->wgl_gl_lib, &c->glClipControl, "glClipControl");
    #define VX_GL_OPT(f) (void)vx_wgl_load_sym(c->wgl_GetProcAddress, c->wgl_gl_lib, &c->f, #f);
    VX_GL_OPTIONAL_PROCS(VX_GL_OPT)
    #undef VX_GL_OPT
    return ok;
}
#else
typedef void* (*vx_egl_get_proc_fn)(const char*);
typedef void* (*vx_egl_get_display_fn)(void*);
typedef unsigned int (*vx_egl_init_fn)(void*, int*, int*);
typedef unsigned int (*vx_egl_bind_api_fn)(unsigned int);
typedef unsigned int (*vx_egl_choose_cfg_fn)(void*, const int*, void**, int, int*);
typedef void* (*vx_egl_create_pbuf_fn)(void*, void*, const int*);
typedef void* (*vx_egl_create_ctx_fn)(void*, void*, void*, const int*);
typedef unsigned int (*vx_egl_make_cur_fn)(void*, void*, void*, void*);
typedef unsigned int (*vx_egl_destroy_ctx_fn)(void*, void*);
typedef unsigned int (*vx_egl_destroy_surf_fn)(void*, void*);
typedef unsigned int (*vx_egl_term_fn)(void*);

static inline bool vx_gl_load_sym(vx_egl_get_proc_fn gp, void* gl_lib, void* dst, const char* name) {
    void* p = gp ? gp(name) : NULL;
    if (!p && gl_lib) p = dlsym(gl_lib, name);
    if (!p) return false;
    memcpy(dst, &p, sizeof(void*));
    return true;
}
#endif

static inline void vx_gl_destroy_surface(vx_gl_ctx* c);
static inline void vx_gl_apply_stencil(vx_gl_ctx* c);
static inline vx_GLenum vx_gl_compare(uint32_t cmp);

/* The context made current on this thread by the backend (each GL context is current on at most
 * one thread; vx_gl_make_current rebinds it lazily after a device moved threads). */
static thread_local vx_gl_ctx* vx_gl_tls_current = NULL;

static inline bool vx_gl_has_ext(vx_gl_ctx* c, const char* name) {
    if (!c->glGetStringi) return false;
    vx_GLint n = 0;
    c->glGetIntegerv(VX_GL_NUM_EXTENSIONS, &n);
    for (vx_GLint i = 0; i < n; i++) {
        const vx_GLubyte* e = c->glGetStringi(VX_GL_EXTENSIONS, (vx_GLuint)i);
        if (e && strcmp((const char*)e, name) == 0) return true;
    }
    return false;
}

/* Feature probing and helper objects, run once a context is current. */
static inline void vx_gl_init_extras(vx_gl_ctx* c) {
    vx_gl_tls_current = c;
    c->glGenFramebuffers(2, c->blit_fbos);
    c->has_bc = vx_gl_has_ext(c, "GL_EXT_texture_compression_s3tc") &&
                (c->major > 4 || (c->major == 4 && c->minor >= 2) || vx_gl_has_ext(c, "GL_ARB_texture_compression_bptc"));
    c->has_astc = vx_gl_has_ext(c, "GL_KHR_texture_compression_astc_ldr");
    c->has_debug = c->glPushDebugGroup && c->glPopDebugGroup && c->glDebugMessageInsert;
    c->max_samples = 1;
    c->glGetIntegerv(VX_GL_MAX_SAMPLES, &c->max_samples);
    if (c->max_samples < 1) c->max_samples = 1;
    if (c->max_samples > 8) c->max_samples = 8;
    c->glEnable(VX_GL_TEXTURE_CUBE_MAP_SEAMLESS);
}

/* Makes the current context follow the `gpu` clip-space contract like Vulkan: [0, 1] clip depth,
 * and render targets stored with the top row (NDC +Y) first, so readback, sampling, `frag_coord`,
 * viewports and scissors match the other backends. Uses glClipControl(GL_UPPER_LEFT) on GL 4.5+
 * (which keeps front faces as defined in clip space); otherwise vertex shaders remap depth and flip
 * Y themselves (the GLSL emitter guards that with `#ifndef VX_GL_CLIP_CONTROL`) and the winding is
 * swapped at pipeline bind. Clip control is per-context state, so call this after every new context
 * is made current. */
static inline void vx_gl_apply_clip_control(vx_gl_ctx* c) {
    c->glGetIntegerv(VX_GL_MAJOR_VERSION, &c->major);
    c->glGetIntegerv(VX_GL_MINOR_VERSION, &c->minor);
    c->clip_control = false;
    if (c->glClipControl && (c->major > 4 || (c->major == 4 && c->minor >= 5))) {
        c->glClipControl(VX_GL_UPPER_LEFT, VX_GL_ZERO_TO_ONE);
        c->clip_control = true;
    }
}

static inline vx_gl_ctx* vx_gl_create(void) {
#if defined(__APPLE__)
    return NULL;
#elif defined(_WIN32)
    vx_gl_ctx* c = (vx_gl_ctx*)calloc(1, sizeof(vx_gl_ctx));
    if (!c) return NULL;
    c->wgl_gl_lib = LoadLibraryA("opengl32.dll");
    c->wgl_gdi_lib = LoadLibraryA("gdi32.dll");
    if (!c->wgl_gl_lib || !c->wgl_gdi_lib) {
        if (c->wgl_gl_lib) FreeLibrary(c->wgl_gl_lib);
        if (c->wgl_gdi_lib) FreeLibrary(c->wgl_gdi_lib);
        free(c);
        return NULL;
    }

    bool wgl_ok =
        vx_wgl_load_dll_sym(c->wgl_gdi_lib, &c->gdi_ChoosePixelFormat, "ChoosePixelFormat") &&
        vx_wgl_load_dll_sym(c->wgl_gdi_lib, &c->gdi_SetPixelFormat, "SetPixelFormat") &&
        vx_wgl_load_dll_sym(c->wgl_gdi_lib, &c->gdi_GetPixelFormat, "GetPixelFormat") &&
        vx_wgl_load_dll_sym(c->wgl_gdi_lib, &c->gdi_SwapBuffers, "SwapBuffers") &&
        vx_wgl_load_dll_sym(c->wgl_gl_lib, &c->wgl_CreateContext, "wglCreateContext") &&
        vx_wgl_load_dll_sym(c->wgl_gl_lib, &c->wgl_DeleteContext, "wglDeleteContext") &&
        vx_wgl_load_dll_sym(c->wgl_gl_lib, &c->wgl_MakeCurrent, "wglMakeCurrent") &&
        vx_wgl_load_dll_sym(c->wgl_gl_lib, &c->wgl_GetProcAddress, "wglGetProcAddress");
    if (!wgl_ok) {
        FreeLibrary(c->wgl_gl_lib);
        FreeLibrary(c->wgl_gdi_lib);
        free(c);
        return NULL;
    }

    HINSTANCE hinst = GetModuleHandleA(NULL);
    const char* cls_name = "VexGlDummyClass";
    WNDCLASSEXA wc;
    memset(&wc, 0, sizeof(wc));
    wc.cbSize = sizeof(wc);
    if (!GetClassInfoExA(hinst, cls_name, &wc)) {
        memset(&wc, 0, sizeof(wc));
        wc.cbSize = sizeof(wc);
        wc.style = CS_OWNDC;
        wc.lpfnWndProc = DefWindowProcA;
        wc.hInstance = hinst;
        wc.lpszClassName = cls_name;
        RegisterClassExA(&wc);
    }

    c->dummy_hwnd = CreateWindowExA(
        0, cls_name, "", WS_OVERLAPPEDWINDOW,
        0, 0, 16, 16, NULL, NULL, hinst, NULL
    );
    if (!c->dummy_hwnd) {
        FreeLibrary(c->wgl_gl_lib);
        FreeLibrary(c->wgl_gdi_lib);
        free(c);
        return NULL;
    }
    c->dummy_hdc = GetDC(c->dummy_hwnd);
    if (!c->dummy_hdc || !vx_wgl_set_pfd(c, c->dummy_hdc)) {
        if (c->dummy_hdc) ReleaseDC(c->dummy_hwnd, c->dummy_hdc);
        DestroyWindow(c->dummy_hwnd);
        FreeLibrary(c->wgl_gl_lib);
        FreeLibrary(c->wgl_gdi_lib);
        free(c);
        return NULL;
    }

    HGLRC boot_rc = c->wgl_CreateContext(c->dummy_hdc);
    if (!boot_rc || !c->wgl_MakeCurrent(c->dummy_hdc, boot_rc)) {
        if (boot_rc) c->wgl_DeleteContext(boot_rc);
        ReleaseDC(c->dummy_hwnd, c->dummy_hdc);
        DestroyWindow(c->dummy_hwnd);
        FreeLibrary(c->wgl_gl_lib);
        FreeLibrary(c->wgl_gdi_lib);
        free(c);
        return NULL;
    }

    vx_wgl_load_sym(c->wgl_GetProcAddress, NULL, &c->wgl_CreateContextAttribsARB, "wglCreateContextAttribsARB");
    vx_wgl_load_sym(c->wgl_GetProcAddress, NULL, &c->wgl_SwapIntervalEXT, "wglSwapIntervalEXT");

    HGLRC core_rc = NULL;
    if (c->wgl_CreateContextAttribsARB) {
        core_rc = vx_wgl_create_core_ctx(c, c->dummy_hdc);
    }
    if (core_rc && c->wgl_MakeCurrent(c->dummy_hdc, core_rc)) {
        c->wgl_DeleteContext(boot_rc);
        c->dummy_hglrc = core_rc;
    } else {
        if (core_rc) c->wgl_DeleteContext(core_rc);
        c->dummy_hglrc = boot_rc;
    }

    if (!vx_wgl_load_gl_procs(c)) {
        c->wgl_MakeCurrent(NULL, NULL);
        c->wgl_DeleteContext(c->dummy_hglrc);
        ReleaseDC(c->dummy_hwnd, c->dummy_hdc);
        DestroyWindow(c->dummy_hwnd);
        FreeLibrary(c->wgl_gl_lib);
        FreeLibrary(c->wgl_gdi_lib);
        free(c);
        return NULL;
    }

    c->glGetIntegerv(VX_GL_MAJOR_VERSION, &c->major);
    c->glGetIntegerv(VX_GL_MINOR_VERSION, &c->minor);
    vx_gl_apply_clip_control(c);
    c->glGetIntegerv(VX_GL_MAX_TEXTURE_SIZE, &c->max_tex_2d);
    const vx_GLubyte* ren = c->glGetString(VX_GL_RENDERER);
    if (ren) {
        snprintf(c->renderer, sizeof(c->renderer), "%s", (const char*)ren);
    } else {
        snprintf(c->renderer, sizeof(c->renderer), "OpenGL %d.%d", c->major, c->minor);
    }

    c->glGenBuffers(1, &c->push_ubo);
    c->glBindBuffer(VX_GL_UNIFORM_BUFFER, c->push_ubo);
    c->glBufferData(VX_GL_UNIFORM_BUFFER, 256, NULL, VX_GL_DYNAMIC_DRAW);
    c->glBindBufferBase(VX_GL_UNIFORM_BUFFER, 0, c->push_ubo);

    c->glGenVertexArrays(1, &c->default_vao);
    c->glBindVertexArray(c->default_vao);
    c->glGenFramebuffers(1, &c->render_fbo);
    vx_gl_init_extras(c);
    return c;
#else
    vx_gl_ctx* c = (vx_gl_ctx*)calloc(1, sizeof(vx_gl_ctx));
    if (!c) return NULL;
    c->egl_lib = dlopen("libEGL.so.1", RTLD_LAZY | RTLD_LOCAL);
    if (!c->egl_lib) c->egl_lib = dlopen("libEGL.so", RTLD_LAZY | RTLD_LOCAL);
    c->gl_lib = dlopen("libGL.so.1", RTLD_LAZY | RTLD_LOCAL);
    if (!c->gl_lib) c->gl_lib = dlopen("libGL.so", RTLD_LAZY | RTLD_LOCAL);
    if (!c->egl_lib || !c->gl_lib) {
        if (c->egl_lib) dlclose(c->egl_lib);
        if (c->gl_lib) dlclose(c->gl_lib);
        free(c);
        return NULL;
    }

    vx_egl_get_proc_fn eglGetProcAddress = NULL;
    vx_egl_get_display_fn eglGetDisplay = NULL;
    vx_egl_init_fn eglInitialize = NULL;
    vx_egl_bind_api_fn eglBindAPI = NULL;
    vx_egl_choose_cfg_fn eglChooseConfig = NULL;
    vx_egl_create_pbuf_fn eglCreatePbufferSurface = NULL;
    vx_egl_create_ctx_fn eglCreateContext = NULL;
    vx_egl_make_cur_fn eglMakeCurrent = NULL;

    void* p;
    p = dlsym(c->egl_lib, "eglGetProcAddress"); if (p) memcpy(&eglGetProcAddress, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglGetDisplay"); if (p) memcpy(&eglGetDisplay, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglInitialize"); if (p) memcpy(&eglInitialize, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglBindAPI"); if (p) memcpy(&eglBindAPI, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglChooseConfig"); if (p) memcpy(&eglChooseConfig, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglCreatePbufferSurface"); if (p) memcpy(&eglCreatePbufferSurface, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglCreateContext"); if (p) memcpy(&eglCreateContext, &p, sizeof(p));
    p = dlsym(c->egl_lib, "eglMakeCurrent"); if (p) memcpy(&eglMakeCurrent, &p, sizeof(p));

    if (!eglGetDisplay || !eglInitialize || !eglBindAPI || !eglChooseConfig || !eglCreateContext || !eglMakeCurrent) {
        dlclose(c->egl_lib);
        dlclose(c->gl_lib);
        free(c);
        return NULL;
    }

    c->egl_dpy = eglGetDisplay(VX_EGL_DEFAULT_DISPLAY);
    int emaj = 0, emin = 0;
    unsigned int init_ok = 0;
    if (c->egl_dpy != VX_EGL_NO_DISPLAY) {
        int pfd[2];
        int saved_err = -1;
        if (pipe(pfd) == 0) {
            fflush(stderr);
            saved_err = dup(STDERR_FILENO);
            if (saved_err >= 0) {
                dup2(pfd[1], STDERR_FILENO);
            }
            close(pfd[1]);
            init_ok = eglInitialize(c->egl_dpy, &emaj, &emin);
            fflush(stderr);
            if (saved_err >= 0) {
                dup2(saved_err, STDERR_FILENO);
                close(saved_err);
            }
            int fl = fcntl(pfd[0], F_GETFL, 0);
            if (fl >= 0) fcntl(pfd[0], F_SETFL, fl | O_NONBLOCK);
            ssize_t n = read(pfd[0], c->init_log, sizeof(c->init_log) - 1);
            if (n > 0) c->init_log[n] = '\0';
            close(pfd[0]);
        } else {
            init_ok = eglInitialize(c->egl_dpy, &emaj, &emin);
        }
    }
    if (c->egl_dpy == VX_EGL_NO_DISPLAY || !init_ok) {
        dlclose(c->egl_lib);
        dlclose(c->gl_lib);
        free(c);
        return NULL;
    }

    eglBindAPI(VX_EGL_OPENGL_API);
    const int cfg_attrs[] = {
        VX_EGL_SURFACE_TYPE, VX_EGL_PBUFFER_BIT,
        VX_EGL_RENDERABLE_TYPE, VX_EGL_OPENGL_BIT,
        VX_EGL_NONE
    };
    void* cfg = NULL;
    int num_cfg = 0;
    if (!eglChooseConfig(c->egl_dpy, cfg_attrs, &cfg, 1, &num_cfg) || num_cfg == 0) {
        dlclose(c->egl_lib);
        dlclose(c->gl_lib);
        free(c);
        return NULL;
    }

    const int pbuf_attrs[] = { VX_EGL_WIDTH, 16, VX_EGL_HEIGHT, 16, VX_EGL_NONE };
    c->egl_surf = eglCreatePbufferSurface ? eglCreatePbufferSurface(c->egl_dpy, cfg, pbuf_attrs) : VX_EGL_NO_SURFACE;

    const int ctx45[] = {
        VX_EGL_CONTEXT_MAJOR_VERSION, 4,
        VX_EGL_CONTEXT_MINOR_VERSION, 5,
        VX_EGL_CONTEXT_OPENGL_PROFILE_MASK, VX_EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
        VX_EGL_NONE
    };
    const int ctx33[] = {
        VX_EGL_CONTEXT_MAJOR_VERSION, 3,
        VX_EGL_CONTEXT_MINOR_VERSION, 3,
        VX_EGL_CONTEXT_OPENGL_PROFILE_MASK, VX_EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
        VX_EGL_NONE
    };
    c->egl_ctx = eglCreateContext(c->egl_dpy, cfg, VX_EGL_NO_CONTEXT, ctx45);
    if (!c->egl_ctx) {
        c->egl_ctx = eglCreateContext(c->egl_dpy, cfg, VX_EGL_NO_CONTEXT, ctx33);
    }
    if (!c->egl_ctx || !eglMakeCurrent(c->egl_dpy, c->egl_surf, c->egl_surf, c->egl_ctx)) {
        dlclose(c->egl_lib);
        dlclose(c->gl_lib);
        free(c);
        return NULL;
    }

    bool ok = true;
    #define VX_GL_REQ(f, n) do { if (!vx_gl_load_sym(eglGetProcAddress, c->gl_lib, &(c->f), (n))) ok = false; } while (0)
    VX_GL_REQ(glGetString, "glGetString");
    VX_GL_REQ(glGetIntegerv, "glGetIntegerv");
    VX_GL_REQ(glGenBuffers, "glGenBuffers");
    VX_GL_REQ(glDeleteBuffers, "glDeleteBuffers");
    VX_GL_REQ(glBindBuffer, "glBindBuffer");
    VX_GL_REQ(glBufferData, "glBufferData");
    VX_GL_REQ(glBufferSubData, "glBufferSubData");
    VX_GL_REQ(glGetBufferSubData, "glGetBufferSubData");
    VX_GL_REQ(glBindBufferBase, "glBindBufferBase");
    VX_GL_REQ(glCopyBufferSubData, "glCopyBufferSubData");
    VX_GL_REQ(glGenTextures, "glGenTextures");
    VX_GL_REQ(glDeleteTextures, "glDeleteTextures");
    VX_GL_REQ(glBindTexture, "glBindTexture");
    VX_GL_REQ(glActiveTexture, "glActiveTexture");
    VX_GL_REQ(glTexImage2D, "glTexImage2D");
    VX_GL_REQ(glTexSubImage2D, "glTexSubImage2D");
    VX_GL_REQ(glTexParameteri, "glTexParameteri");
    VX_GL_REQ(glGenSamplers, "glGenSamplers");
    VX_GL_REQ(glDeleteSamplers, "glDeleteSamplers");
    VX_GL_REQ(glBindSampler, "glBindSampler");
    VX_GL_REQ(glSamplerParameteri, "glSamplerParameteri");
    VX_GL_REQ(glGenFramebuffers, "glGenFramebuffers");
    VX_GL_REQ(glDeleteFramebuffers, "glDeleteFramebuffers");
    VX_GL_REQ(glBindFramebuffer, "glBindFramebuffer");
    VX_GL_REQ(glFramebufferTexture2D, "glFramebufferTexture2D");
    VX_GL_REQ(glReadPixels, "glReadPixels");
    VX_GL_REQ(glGenVertexArrays, "glGenVertexArrays");
    VX_GL_REQ(glDeleteVertexArrays, "glDeleteVertexArrays");
    VX_GL_REQ(glBindVertexArray, "glBindVertexArray");
    VX_GL_REQ(glEnableVertexAttribArray, "glEnableVertexAttribArray");
    VX_GL_REQ(glVertexAttribPointer, "glVertexAttribPointer");
    VX_GL_REQ(glVertexAttribIPointer, "glVertexAttribIPointer");
    VX_GL_REQ(glCreateShader, "glCreateShader");
    VX_GL_REQ(glShaderSource, "glShaderSource");
    VX_GL_REQ(glCompileShader, "glCompileShader");
    VX_GL_REQ(glGetShaderiv, "glGetShaderiv");
    VX_GL_REQ(glGetShaderInfoLog, "glGetShaderInfoLog");
    VX_GL_REQ(glDeleteShader, "glDeleteShader");
    VX_GL_REQ(glCreateProgram, "glCreateProgram");
    VX_GL_REQ(glAttachShader, "glAttachShader");
    VX_GL_REQ(glLinkProgram, "glLinkProgram");
    VX_GL_REQ(glGetProgramiv, "glGetProgramiv");
    VX_GL_REQ(glGetProgramInfoLog, "glGetProgramInfoLog");
    VX_GL_REQ(glUseProgram, "glUseProgram");
    VX_GL_REQ(glDeleteProgram, "glDeleteProgram");
    VX_GL_REQ(glViewport, "glViewport");
    VX_GL_REQ(glScissor, "glScissor");
    VX_GL_REQ(glClearColor, "glClearColor");
    VX_GL_REQ(glClearDepth, "glClearDepth");
    VX_GL_REQ(glClear, "glClear");
    VX_GL_REQ(glDrawArrays, "glDrawArrays");
    VX_GL_REQ(glDrawElements, "glDrawElements");
    VX_GL_REQ(glFinish, "glFinish");
    VX_GL_REQ(glEnable, "glEnable");
    VX_GL_REQ(glDisable, "glDisable");
    VX_GL_REQ(glBlendFunc, "glBlendFunc");
    VX_GL_REQ(glDepthMask, "glDepthMask");
    #undef VX_GL_REQ

    /* Optional GL 4.3+ compute functions */
    vx_gl_load_sym(eglGetProcAddress, c->gl_lib, &c->glDispatchCompute, "glDispatchCompute");
    vx_gl_load_sym(eglGetProcAddress, c->gl_lib, &c->glMemoryBarrier, "glMemoryBarrier");
    /* Optional GL 4.5 clip control ([0, 1] clip depth) */
    vx_gl_load_sym(eglGetProcAddress, c->gl_lib, &c->glClipControl, "glClipControl");
    #define VX_GL_OPT(f) (void)vx_gl_load_sym(eglGetProcAddress, c->gl_lib, &c->f, #f);
    VX_GL_OPTIONAL_PROCS(VX_GL_OPT)
    #undef VX_GL_OPT
    {
        void* mc = dlsym(c->egl_lib, "eglMakeCurrent");
        c->egl_make_current = mc;
    }

    if (!ok) {
        dlclose(c->egl_lib);
        dlclose(c->gl_lib);
        free(c);
        return NULL;
    }

    c->glGetIntegerv(VX_GL_MAJOR_VERSION, &c->major);
    c->glGetIntegerv(VX_GL_MINOR_VERSION, &c->minor);
    vx_gl_apply_clip_control(c);
    c->glGetIntegerv(VX_GL_MAX_TEXTURE_SIZE, &c->max_tex_2d);
    const vx_GLubyte* ren = c->glGetString(VX_GL_RENDERER);
    if (ren) {
        snprintf(c->renderer, sizeof(c->renderer), "%s", (const char*)ren);
    } else {
        snprintf(c->renderer, sizeof(c->renderer), "OpenGL %d.%d", c->major, c->minor);
    }

    c->glGenBuffers(1, &c->push_ubo);
    c->glBindBuffer(VX_GL_UNIFORM_BUFFER, c->push_ubo);
    c->glBufferData(VX_GL_UNIFORM_BUFFER, 256, NULL, VX_GL_DYNAMIC_DRAW);
    c->glBindBufferBase(VX_GL_UNIFORM_BUFFER, 0, c->push_ubo);

    c->glGenVertexArrays(1, &c->default_vao);
    c->glBindVertexArray(c->default_vao);
    c->glGenFramebuffers(1, &c->render_fbo);
    vx_gl_init_extras(c);
    return c;
#endif
}

static inline void vx_gl_destroy(vx_gl_ctx* c) {
    if (!c) return;
    for (uint32_t i = 0; i < 64; i++) {
        if (c->syncs[i] && c->glDeleteSync) c->glDeleteSync(c->syncs[i]);
        c->syncs[i] = NULL;
        if (c->query_sets[i].alive) {
            c->glDeleteQueries((vx_GLsizei)c->query_sets[i].count, c->query_sets[i].ids);
            free(c->query_sets[i].ids);
            c->query_sets[i].alive = false;
        }
    }
    if (c->blit_fbos[0]) { c->glDeleteFramebuffers(2, c->blit_fbos); c->blit_fbos[0] = c->blit_fbos[1] = 0; }
    if (vx_gl_tls_current == c) vx_gl_tls_current = NULL;
    if (c->push_ubo) { c->glDeleteBuffers(1, &c->push_ubo); c->push_ubo = 0; }
    if (c->default_vao) { c->glDeleteVertexArrays(1, &c->default_vao); c->default_vao = 0; }
    if (c->render_fbo) { c->glDeleteFramebuffers(1, &c->render_fbo); c->render_fbo = 0; }
    for (uint32_t i = 0; i < c->buf_count; i++) {
        if (c->buffers[i].alive) c->glDeleteBuffers(1, &c->buffers[i].gl_id);
    }
    for (uint32_t i = 0; i < c->tex_count; i++) {
        if (c->textures[i].alive) c->glDeleteTextures(1, &c->textures[i].gl_id);
    }
    for (uint32_t i = 0; i < c->smp_count; i++) {
        if (c->samplers[i].alive) c->glDeleteSamplers(1, &c->samplers[i].gl_id);
    }
    for (uint32_t i = 0; i < c->pipe_count; i++) {
        if (c->pipes[i].alive) c->glDeleteProgram(c->pipes[i].program);
    }
#if defined(_WIN32)
    vx_gl_destroy_surface(c);
    if (c->wgl_MakeCurrent) c->wgl_MakeCurrent(NULL, NULL);
    if (c->dummy_hglrc && c->wgl_DeleteContext) {
        c->wgl_DeleteContext(c->dummy_hglrc);
        c->dummy_hglrc = NULL;
    }
    if (c->dummy_hwnd && c->dummy_hdc) {
        ReleaseDC(c->dummy_hwnd, c->dummy_hdc);
        c->dummy_hdc = NULL;
    }
    if (c->dummy_hwnd) {
        DestroyWindow(c->dummy_hwnd);
        c->dummy_hwnd = NULL;
    }
    if (c->wgl_gl_lib) { FreeLibrary(c->wgl_gl_lib); c->wgl_gl_lib = NULL; }
    if (c->wgl_gdi_lib) { FreeLibrary(c->wgl_gdi_lib); c->wgl_gdi_lib = NULL; }
#else
    if (c->egl_lib && c->egl_dpy) {
        vx_egl_make_cur_fn eglMakeCurrent = NULL;
        vx_egl_destroy_ctx_fn eglDestroyContext = NULL;
        vx_egl_destroy_surf_fn eglDestroySurface = NULL;
        vx_egl_term_fn eglTerminate = NULL;
        void* p;
        p = dlsym(c->egl_lib, "eglMakeCurrent"); if (p) memcpy(&eglMakeCurrent, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglDestroyContext"); if (p) memcpy(&eglDestroyContext, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglDestroySurface"); if (p) memcpy(&eglDestroySurface, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglTerminate"); if (p) memcpy(&eglTerminate, &p, sizeof(p));
        if (eglMakeCurrent) eglMakeCurrent(c->egl_dpy, VX_EGL_NO_SURFACE, VX_EGL_NO_SURFACE, VX_EGL_NO_CONTEXT);
        if (eglDestroyContext && c->egl_ctx) eglDestroyContext(c->egl_dpy, c->egl_ctx);
        if (eglDestroySurface && c->egl_surf) eglDestroySurface(c->egl_dpy, c->egl_surf);
        if (eglTerminate) eglTerminate(c->egl_dpy);
    }
    if (c->egl_lib) dlclose(c->egl_lib);
    if (c->gl_lib) dlclose(c->gl_lib);
#endif
    free(c);
}

static inline uint32_t vx_gl_pack(uint32_t idx1, uint32_t gen) {
    return ((gen & 0xFFu) << 24) | (idx1 & 0x00FFFFFFu);
}

static inline uint32_t vx_gl_create_buffer(vx_gl_ctx* c, size_t size_bytes) {
    if (!c || c->buf_count >= VX_GL_MAX_RESOURCES) return 0;
    vx_GLuint id = 0;
    c->glGenBuffers(1, &id);
    c->glBindBuffer(VX_GL_ARRAY_BUFFER, id);
    c->glBufferData(VX_GL_ARRAY_BUFFER, (vx_GLsizeiptr)(size_bytes > 0 ? size_bytes : 4), NULL, VX_GL_DYNAMIC_DRAW);
    uint32_t slot = c->buf_count++;
    c->buffers[slot].alive = true;
    c->buffers[slot].gen = 1;
    c->buffers[slot].gl_id = id;
    c->buffers[slot].size = size_bytes;
    return vx_gl_pack(slot + 1, 1);
}

static inline void vx_gl_destroy_buffer(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->buf_count && c->buffers[slot].alive) {
        c->glDeleteBuffers(1, &c->buffers[slot].gl_id);
        c->buffers[slot].alive = false;
    }
}

static inline bool vx_gl_write_buffer(vx_gl_ctx* c, uint32_t handle, size_t offset, const void* data, size_t len) {
    if (!c || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    c->glBindBuffer(VX_GL_ARRAY_BUFFER, c->buffers[slot].gl_id);
    c->glBufferSubData(VX_GL_ARRAY_BUFFER, (vx_GLintptr)offset, (vx_GLsizeiptr)len, data);
    return true;
}

static inline bool vx_gl_read_buffer(vx_gl_ctx* c, uint32_t handle, size_t offset, void* dst, size_t len) {
    if (!c || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    c->glFinish();
    c->glBindBuffer(VX_GL_ARRAY_BUFFER, c->buffers[slot].gl_id);
    c->glGetBufferSubData(VX_GL_ARRAY_BUFFER, (vx_GLintptr)offset, (vx_GLsizeiptr)len, dst);
    return true;
}

/* Format table indexed by `gpu.backend.format_code`: internal format, upload format/type, bytes
 * per block, block size (4 = compressed). */
typedef struct vx_gl_fmt_desc { vx_GLenum internal, format, type; uint32_t bytes, block; } vx_gl_fmt_desc;
#define VX_GL_FMT_COUNT 30u
static const vx_gl_fmt_desc vx_gl_fmt_table[VX_GL_FMT_COUNT] = {
    { VX_GL_RGBA8, VX_GL_RGBA, VX_GL_UNSIGNED_BYTE, 4, 1 },                     /*  0 RGBA8_UNorm */
    { VX_GL_SRGB8_ALPHA8, VX_GL_RGBA, VX_GL_UNSIGNED_BYTE, 4, 1 },              /*  1 RGBA8_sRGB */
    { VX_GL_RGBA8, VX_GL_BGRA, VX_GL_UNSIGNED_BYTE, 4, 1 },                     /*  2 BGRA8_UNorm */
    { VX_GL_RGBA16F, VX_GL_RGBA, VX_GL_HALF_FLOAT, 8, 1 },                      /*  3 RGBA16_Float */
    { VX_GL_RGBA32F, VX_GL_RGBA, VX_GL_FLOAT, 16, 1 },                          /*  4 RGBA32_Float */
    { 0x822E /* R32F */, VX_GL_RED, VX_GL_FLOAT, 4, 1 },                        /*  5 R32_Float */
    { 0x822F /* RG16F */, VX_GL_RG, VX_GL_HALF_FLOAT, 4, 1 },                   /*  6 RG16_Float */
    { VX_GL_DEPTH_COMPONENT32F, VX_GL_DEPTH_COMPONENT, VX_GL_FLOAT, 4, 1 },     /*  7 Depth32_Float */
    { 0x88F0 /* DEPTH24_STENCIL8 */, VX_GL_DEPTH_STENCIL, VX_GL_UNSIGNED_INT_24_8, 4, 1 }, /* 8 */
    { 0x8229 /* R8 */, VX_GL_RED, VX_GL_UNSIGNED_BYTE, 1, 1 },                  /*  9 R8_UNorm */
    { 0x822B /* RG8 */, VX_GL_RG, VX_GL_UNSIGNED_BYTE, 2, 1 },                  /* 10 RG8_UNorm */
    { 0x822D /* R16F */, VX_GL_RED, VX_GL_HALF_FLOAT, 2, 1 },                   /* 11 R16_Float */
    { 0x8236 /* R32UI */, VX_GL_RED_INTEGER, VX_GL_UNSIGNED_INT, 4, 1 },        /* 12 R32_Uint */
    { 0x8230 /* RG32F */, VX_GL_RG, VX_GL_FLOAT, 8, 1 },                        /* 13 RG32_Float */
    { 0x8C3A /* R11F_G11F_B10F */, VX_GL_RGB, VX_GL_UNSIGNED_INT_10F_11F_11F_REV, 4, 1 }, /* 14 */
    { 0x8059 /* RGB10_A2 */, VX_GL_RGBA, VX_GL_UNSIGNED_INT_2_10_10_10_REV, 4, 1 }, /* 15 */
    { VX_GL_SRGB8_ALPHA8, VX_GL_BGRA, VX_GL_UNSIGNED_BYTE, 4, 1 },              /* 16 BGRA8_sRGB */
    { 0x81A5 /* DEPTH_COMPONENT16 */, VX_GL_DEPTH_COMPONENT, VX_GL_UNSIGNED_SHORT, 2, 1 }, /* 17 */
    { 0x8CAD /* DEPTH32F_STENCIL8 */, VX_GL_DEPTH_STENCIL, VX_GL_FLOAT_32_UNSIGNED_INT_24_8_REV, 8, 1 }, /* 18 */
    { 0x83F1, 0, 0, 8, 4 },  /* 19 BC1_UNorm (COMPRESSED_RGBA_S3TC_DXT1) */
    { 0x8C4D, 0, 0, 8, 4 },  /* 20 BC1_sRGB */
    { 0x83F3, 0, 0, 16, 4 }, /* 21 BC3_UNorm (DXT5) */
    { 0x8C4F, 0, 0, 16, 4 }, /* 22 BC3_sRGB */
    { 0x8DBB, 0, 0, 8, 4 },  /* 23 BC4_UNorm (RED_RGTC1) */
    { 0x8DBD, 0, 0, 16, 4 }, /* 24 BC5_UNorm (RG_RGTC2) */
    { 0x8E8F, 0, 0, 16, 4 }, /* 25 BC6H_UFloat (BPTC_UNSIGNED_FLOAT) */
    { 0x8E8C, 0, 0, 16, 4 }, /* 26 BC7_UNorm (BPTC_UNORM) */
    { 0x8E8D, 0, 0, 16, 4 }, /* 27 BC7_sRGB */
    { 0x93B0, 0, 0, 16, 4 }, /* 28 ASTC4x4_UNorm */
    { 0x93D0, 0, 0, 16, 4 }, /* 29 ASTC4x4_sRGB */
};

static inline bool vx_gl_fmt_is_depth(uint32_t f) { return f == 7 || f == 8 || f == 17 || f == 18; }
static inline bool vx_gl_fmt_has_stencil(uint32_t f) { return f == 8 || f == 18; }

static inline uint32_t vx_gl_mip_dim(uint32_t base, uint32_t mip) {
    uint32_t e = mip < 32 ? (base >> mip) : 0u;
    return e > 0 ? e : 1u;
}

static inline vx_gl_tex_slot* vx_gl_tex(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0 || handle == VX_GL_SWAPCHAIN_TEX) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->tex_count || !c->textures[slot].alive) return NULL;
    return &c->textures[slot];
}

static inline vx_gl_buffer_slot* vx_gl_buf(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return NULL;
    return &c->buffers[slot];
}

static inline size_t vx_gl_region_bytes(const vx_gl_tex_slot* t, uint32_t w, uint32_t h, uint32_t d) {
    const vx_gl_fmt_desc* f = &vx_gl_fmt_table[t->format];
    return (size_t)((w + f->block - 1) / f->block) * (size_t)((h + f->block - 1) / f->block) * d * f->bytes;
}

/* dim: 0 = 2D, 1 = 3D, 2 = Cube, 3 = 2D array. */
static inline uint32_t vx_gl_create_texture(vx_gl_ctx* c, uint32_t w, uint32_t h, uint32_t depth_or_layers,
                                            uint32_t mips, uint32_t dim, uint32_t fmt, uint32_t samples) {
    if (!c || c->tex_count >= VX_GL_MAX_RESOURCES || w == 0 || h == 0 || fmt >= VX_GL_FMT_COUNT) return 0;
    const vx_gl_fmt_desc* f = &vx_gl_fmt_table[fmt];
    bool compressed = f->block > 1;
    if (compressed && ((fmt <= 27 && !c->has_bc) || (fmt >= 28 && !c->has_astc))) return 0;
    uint32_t n = depth_or_layers > 0 ? depth_or_layers : 1;
    uint32_t td = dim == 1 ? n : 1;
    uint32_t tl = dim == 1 ? 1 : n;
    if (dim == 2 && tl < 6) tl = 6;
    uint32_t tm = mips > 0 ? mips : 1;
    uint32_t ts = samples > 0 ? samples : 1;
    if (ts > (uint32_t)c->max_samples || (ts > 1 && (tm > 1 || dim != 0 || compressed))) return 0;
    if (dim == 2 && tl != 6) return 0; /* cube arrays are not supported on OpenGL */
    vx_GLenum target = VX_GL_TEXTURE_2D;
    if (ts > 1) target = VX_GL_TEXTURE_2D_MULTISAMPLE;
    else if (dim == 1) target = VX_GL_TEXTURE_3D;
    else if (dim == 2) target = VX_GL_TEXTURE_CUBE_MAP;
    else if (dim == 3) target = VX_GL_TEXTURE_2D_ARRAY;
    bool needs_3d = target == VX_GL_TEXTURE_3D || target == VX_GL_TEXTURE_2D_ARRAY;
    if (needs_3d && !c->glTexImage3D && !c->glTexStorage3D) return 0;
    if (ts > 1 && !c->glTexStorage2DMultisample && !c->glTexImage2DMultisample) return 0;

    vx_GLuint id = 0;
    c->glGenTextures(1, &id);
    c->glBindTexture(target, id);
    if (ts > 1) {
        if (c->glTexStorage2DMultisample) c->glTexStorage2DMultisample(target, (vx_GLsizei)ts, f->internal, (vx_GLsizei)w, (vx_GLsizei)h, VX_GL_TRUE);
        else c->glTexImage2DMultisample(target, (vx_GLsizei)ts, f->internal, (vx_GLsizei)w, (vx_GLsizei)h, VX_GL_TRUE);
    } else if (needs_3d && c->glTexStorage3D) {
        c->glTexStorage3D(target, (vx_GLsizei)tm, f->internal, (vx_GLsizei)w, (vx_GLsizei)h, (vx_GLsizei)(dim == 1 ? td : tl));
    } else if (!needs_3d && c->glTexStorage2D) {
        c->glTexStorage2D(target, (vx_GLsizei)tm, f->internal, (vx_GLsizei)w, (vx_GLsizei)h);
    } else {
        /* GL 3.3: allocate every level (and cube face) individually. */
        for (uint32_t m = 0; m < tm; m++) {
            uint32_t mw = vx_gl_mip_dim(w, m), mh = vx_gl_mip_dim(h, m);
            uint32_t md = dim == 1 ? vx_gl_mip_dim(td, m) : tl;
            if (needs_3d) {
                if (compressed) {
                    size_t bytes = (size_t)((mw + 3) / 4) * ((mh + 3) / 4) * md * f->bytes;
                    if (c->glCompressedTexImage3D) c->glCompressedTexImage3D(target, (vx_GLint)m, f->internal, (vx_GLsizei)mw, (vx_GLsizei)mh, (vx_GLsizei)md, 0, (vx_GLsizei)bytes, NULL);
                } else {
                    c->glTexImage3D(target, (vx_GLint)m, (vx_GLint)f->internal, (vx_GLsizei)mw, (vx_GLsizei)mh, (vx_GLsizei)md, 0, f->format, f->type, NULL);
                }
            } else {
                uint32_t faces = dim == 2 ? 6u : 1u;
                for (uint32_t face = 0; face < faces; face++) {
                    vx_GLenum t2 = dim == 2 ? VX_GL_TEXTURE_CUBE_MAP_POSITIVE_X + face : target;
                    if (compressed) {
                        size_t bytes = (size_t)((mw + 3) / 4) * ((mh + 3) / 4) * f->bytes;
                        if (c->glCompressedTexImage2D) c->glCompressedTexImage2D(t2, (vx_GLint)m, f->internal, (vx_GLsizei)mw, (vx_GLsizei)mh, 0, (vx_GLsizei)bytes, NULL);
                    } else {
                        c->glTexImage2D(t2, (vx_GLint)m, (vx_GLint)f->internal, (vx_GLsizei)mw, (vx_GLsizei)mh, 0, f->format, f->type, NULL);
                    }
                }
            }
        }
    }
    if (ts == 1) {
        c->glTexParameteri(target, VX_GL_TEXTURE_BASE_LEVEL, 0);
        c->glTexParameteri(target, VX_GL_TEXTURE_MAX_LEVEL, (vx_GLint)(tm - 1));
        c->glTexParameteri(target, VX_GL_TEXTURE_MIN_FILTER, tm > 1 ? 0x2703 /* LINEAR_MIPMAP_LINEAR */ : VX_GL_LINEAR);
        c->glTexParameteri(target, VX_GL_TEXTURE_MAG_FILTER, VX_GL_LINEAR);
        c->glTexParameteri(target, VX_GL_TEXTURE_WRAP_S, VX_GL_REPEAT);
        c->glTexParameteri(target, VX_GL_TEXTURE_WRAP_T, VX_GL_REPEAT);
    }
    uint32_t slot = c->tex_count++;
    vx_gl_tex_slot* t = &c->textures[slot];
    memset(t, 0, sizeof(*t));
    t->alive = true;
    t->gen = 1;
    t->gl_id = id;
    t->width = w;
    t->height = h;
    t->format = fmt;
    t->target = target;
    t->depth = td;
    t->layers = tl;
    t->mips = tm;
    t->samples = ts;
    return vx_gl_pack(slot + 1, 1);
}

static inline void vx_gl_destroy_texture(vx_gl_ctx* c, uint32_t handle) {
    vx_gl_tex_slot* t = vx_gl_tex(c, handle);
    if (!t) return;
    c->glDeleteTextures(1, &t->gl_id);
    t->alive = false;
}

/* Uploads a box of texels from client memory (data) or from the bound PIXEL_UNPACK_BUFFER
 * (data = byte offset). Compressed formats need tightly packed blocks. */
static inline void vx_gl_upload_box(vx_gl_ctx* c, vx_gl_tex_slot* t, uint32_t mip, uint32_t layer, uint32_t layer_n,
                                    uint32_t x, uint32_t y, uint32_t z, uint32_t w, uint32_t h, uint32_t d, const void* data) {
    const vx_gl_fmt_desc* f = &vx_gl_fmt_table[t->format];
    bool compressed = f->block > 1;
    c->glBindTexture(t->target, t->gl_id);
    if (t->target == VX_GL_TEXTURE_2D) {
        if (compressed) c->glCompressedTexSubImage2D(t->target, (vx_GLint)mip, (vx_GLint)x, (vx_GLint)y, (vx_GLsizei)w, (vx_GLsizei)h, f->internal, (vx_GLsizei)vx_gl_region_bytes(t, w, h, 1), data);
        else c->glTexSubImage2D(t->target, (vx_GLint)mip, (vx_GLint)x, (vx_GLint)y, (vx_GLsizei)w, (vx_GLsizei)h, f->format, f->type, data);
    } else if (t->target == VX_GL_TEXTURE_CUBE_MAP) {
        size_t face_bytes = vx_gl_region_bytes(t, w, h, 1);
        for (uint32_t i = 0; i < layer_n; i++) {
            vx_GLenum face = VX_GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer + i;
            const void* p = (const void*)((const uint8_t*)data + face_bytes * i);
            if (compressed) c->glCompressedTexSubImage2D(face, (vx_GLint)mip, (vx_GLint)x, (vx_GLint)y, (vx_GLsizei)w, (vx_GLsizei)h, f->internal, (vx_GLsizei)face_bytes, p);
            else c->glTexSubImage2D(face, (vx_GLint)mip, (vx_GLint)x, (vx_GLint)y, (vx_GLsizei)w, (vx_GLsizei)h, f->format, f->type, p);
        }
    } else {
        uint32_t zz = t->target == VX_GL_TEXTURE_3D ? z : layer;
        uint32_t dd = t->target == VX_GL_TEXTURE_3D ? d : layer_n;
        if (compressed) c->glCompressedTexSubImage3D(t->target, (vx_GLint)mip, (vx_GLint)x, (vx_GLint)y, (vx_GLint)zz, (vx_GLsizei)w, (vx_GLsizei)h, (vx_GLsizei)dd, f->internal, (vx_GLsizei)vx_gl_region_bytes(t, w, h, dd), data);
        else c->glTexSubImage3D(t->target, (vx_GLint)mip, (vx_GLint)x, (vx_GLint)y, (vx_GLint)zz, (vx_GLsizei)w, (vx_GLsizei)h, (vx_GLsizei)dd, f->format, f->type, data);
    }
}

static inline bool vx_gl_write_texture(vx_gl_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, const void* data, size_t len) {
    vx_gl_tex_slot* t = vx_gl_tex(c, handle);
    if (!t || !data || mip >= t->mips || layer >= t->layers || t->samples > 1) return false;
    uint32_t mw = vx_gl_mip_dim(t->width, mip), mh = vx_gl_mip_dim(t->height, mip), md = vx_gl_mip_dim(t->depth, mip);
    if (len < vx_gl_region_bytes(t, mw, mh, md)) return false;
    if (c->glPixelStorei) c->glPixelStorei(VX_GL_UNPACK_ALIGNMENT, 1);
    vx_gl_upload_box(c, t, mip, layer, 1, 0, 0, 0, mw, mh, md, data);
    if (c->glPixelStorei) c->glPixelStorei(VX_GL_UNPACK_ALIGNMENT, 4);
    return true;
}

/* Attaches one 2D slice (mip, layer or 3D slice) of `t` to the bound framebuffer target `fb`. */
static inline void vx_gl_attach(vx_gl_ctx* c, vx_GLenum fb, vx_GLenum point, const vx_gl_tex_slot* t, uint32_t mip, uint32_t layer) {
    if (!t) {
        c->glFramebufferTexture2D(fb, point, VX_GL_TEXTURE_2D, 0, 0);
        return;
    }
    if (t->target == VX_GL_TEXTURE_2D || t->target == VX_GL_TEXTURE_2D_MULTISAMPLE) {
        c->glFramebufferTexture2D(fb, point, t->target, t->gl_id, (vx_GLint)mip);
    } else if (t->target == VX_GL_TEXTURE_CUBE_MAP) {
        c->glFramebufferTexture2D(fb, point, VX_GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer, t->gl_id, (vx_GLint)mip);
    } else if (c->glFramebufferTextureLayer) {
        c->glFramebufferTextureLayer(fb, point, t->gl_id, (vx_GLint)mip, (vx_GLint)layer);
    }
}

static inline vx_GLenum vx_gl_attach_point(const vx_gl_tex_slot* t) {
    if (vx_gl_fmt_has_stencil(t->format)) return VX_GL_DEPTH_STENCIL_ATTACHMENT;
    if (vx_gl_fmt_is_depth(t->format)) return VX_GL_DEPTH_ATTACHMENT;
    return VX_GL_COLOR_ATTACHMENT0;
}

/* Reads a box of an uncompressed texture into client memory (dst) or the bound PIXEL_PACK_BUFFER
 * (dst = byte offset), one slice at a time through a read framebuffer. */
static inline bool vx_gl_read_box(vx_gl_ctx* c, vx_gl_tex_slot* t, uint32_t mip, uint32_t layer, uint32_t layer_n,
                                  uint32_t x, uint32_t y, uint32_t z, uint32_t w, uint32_t h, uint32_t d,
                                  void* dst, size_t row_pitch_texels, size_t slice_bytes) {
    const vx_gl_fmt_desc* f = &vx_gl_fmt_table[t->format];
    if (f->block > 1 || t->samples > 1) return false;
    uint32_t slices = t->target == VX_GL_TEXTURE_3D ? d : layer_n;
    c->glBindFramebuffer(VX_GL_READ_FRAMEBUFFER, c->blit_fbos[0]);
    vx_GLenum point = vx_gl_attach_point(t);
    if (point == VX_GL_COLOR_ATTACHMENT0 && c->glReadBuffer) c->glReadBuffer(VX_GL_COLOR_ATTACHMENT0);
    if (c->glPixelStorei) {
        c->glPixelStorei(VX_GL_PACK_ALIGNMENT, 1);
        c->glPixelStorei(VX_GL_PACK_ROW_LENGTH, (vx_GLint)row_pitch_texels);
    }
    vx_GLenum fmt = f->format, ty = f->type;
    if (t->format == 8) { fmt = VX_GL_DEPTH_STENCIL; ty = VX_GL_UNSIGNED_INT_24_8; }
    for (uint32_t s = 0; s < slices; s++) {
        uint32_t sl = t->target == VX_GL_TEXTURE_3D ? z + s : layer + s;
        vx_gl_attach(c, VX_GL_READ_FRAMEBUFFER, point, t, mip, sl);
        c->glReadPixels((vx_GLint)x, (vx_GLint)y, (vx_GLsizei)w, (vx_GLsizei)h, fmt, ty, (void*)((uint8_t*)dst + slice_bytes * s));
    }
    vx_gl_attach(c, VX_GL_READ_FRAMEBUFFER, point, NULL, 0, 0);
    if (c->glPixelStorei) {
        c->glPixelStorei(VX_GL_PACK_ROW_LENGTH, 0);
        c->glPixelStorei(VX_GL_PACK_ALIGNMENT, 4);
    }
    c->glBindFramebuffer(VX_GL_READ_FRAMEBUFFER, 0);
    return true;
}

static inline bool vx_gl_read_texture(vx_gl_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, void* dst, size_t len) {
    vx_gl_tex_slot* t = vx_gl_tex(c, handle);
    if (!t || !dst || mip >= t->mips || layer >= t->layers) return false;
    uint32_t mw = vx_gl_mip_dim(t->width, mip), mh = vx_gl_mip_dim(t->height, mip), md = vx_gl_mip_dim(t->depth, mip);
    size_t slice = vx_gl_region_bytes(t, mw, mh, 1);
    if (len < slice * md) return false;
    c->glFinish();
    return vx_gl_read_box(c, t, mip, layer, 1, 0, 0, 0, mw, mh, md, dst, 0, slice);
}

static inline uint32_t vx_gl_create_sampler(vx_gl_ctx* c, uint32_t mag, uint32_t min, uint32_t wrap_u, uint32_t wrap_v) {
    if (!c || c->smp_count >= VX_GL_MAX_RESOURCES) return 0;
    vx_GLuint id = 0;
    c->glGenSamplers(1, &id);
    c->glSamplerParameteri(id, VX_GL_TEXTURE_MAG_FILTER, mag == 0 ? VX_GL_LINEAR : VX_GL_NEAREST);
    c->glSamplerParameteri(id, VX_GL_TEXTURE_MIN_FILTER, min == 0 ? VX_GL_LINEAR : VX_GL_NEAREST);
    vx_GLint wu = wrap_u == 1 ? VX_GL_CLAMP_TO_EDGE : (wrap_u == 2 ? VX_GL_MIRRORED_REPEAT : VX_GL_REPEAT);
    vx_GLint wv = wrap_v == 1 ? VX_GL_CLAMP_TO_EDGE : (wrap_v == 2 ? VX_GL_MIRRORED_REPEAT : VX_GL_REPEAT);
    c->glSamplerParameteri(id, VX_GL_TEXTURE_WRAP_S, wu);
    c->glSamplerParameteri(id, VX_GL_TEXTURE_WRAP_T, wv);
    uint32_t slot = c->smp_count++;
    c->samplers[slot].alive = true;
    c->samplers[slot].gen = 1;
    c->samplers[slot].gl_id = id;
    return vx_gl_pack(slot + 1, 1);
}

static inline void vx_gl_destroy_sampler(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->smp_count && c->samplers[slot].alive) {
        c->glDeleteSamplers(1, &c->samplers[slot].gl_id);
        c->samplers[slot].alive = false;
    }
}

static inline vx_GLuint vx_gl_compile_stage(vx_gl_ctx* c, vx_GLenum stage, const char* src, size_t len) {
    vx_GLuint sh = c->glCreateShader(stage);
    if (!sh) {
        snprintf(c->last_error, sizeof(c->last_error), "glCreateShader returned 0 (no active GL context)");
        return 0;
    }
    vx_GLint ilen = (vx_GLint)len;
    /* With native [0, 1] clip depth, define VX_GL_CLIP_CONTROL right after the `#version` line so
     * emitted vertex shaders skip their depth remap. */
    const char* nl = (c->clip_control && stage == VX_GL_VERTEX_SHADER) ? memchr(src, '\n', len) : NULL;
    if (nl) {
        static const char def[] = "#define VX_GL_CLIP_CONTROL 1\n";
        const char* parts[3] = { src, def, nl + 1 };
        vx_GLint lens[3] = { (vx_GLint)(nl + 1 - src), (vx_GLint)(sizeof(def) - 1), (vx_GLint)(len - (size_t)(nl + 1 - src)) };
        c->glShaderSource(sh, 3, parts, lens);
    } else {
        c->glShaderSource(sh, 1, &src, &ilen);
    }
    c->glCompileShader(sh);
    vx_GLint status = 0;
    c->glGetShaderiv(sh, VX_GL_COMPILE_STATUS, &status);
    if (!status) {
        c->glGetShaderInfoLog(sh, (vx_GLsizei)sizeof(c->last_error), NULL, c->last_error);
        c->glDeleteShader(sh);
        return 0;
    }
    return sh;
}

static inline uint32_t vx_gl_create_raster_pipeline(
    vx_gl_ctx* c,
    const char* vs_src, size_t vs_len,
    const char* fs_src, size_t fs_len,
    const vx_gpu_shader_desc* vs_desc,
    const vx_gpu_shader_desc* fs_desc,
    uint32_t topology,
    uint32_t blend_mode,
    bool depth_test,
    bool depth_write
) {
    if (!c || c->pipe_count >= VX_GL_MAX_RESOURCES) return 0;
    vx_GLuint vs = vx_gl_compile_stage(c, VX_GL_VERTEX_SHADER, vs_src, vs_len);
    if (!vs) return 0;
    vx_GLuint fs = vx_gl_compile_stage(c, VX_GL_FRAGMENT_SHADER, fs_src, fs_len);
    if (!fs) { c->glDeleteShader(vs); return 0; }
    vx_GLuint prog = c->glCreateProgram();
    c->glAttachShader(prog, vs);
    c->glAttachShader(prog, fs);
    c->glLinkProgram(prog);
    c->glDeleteShader(vs);
    c->glDeleteShader(fs);
    vx_GLint linked = 0;
    c->glGetProgramiv(prog, VX_GL_LINK_STATUS, &linked);
    if (!linked) {
        c->glGetProgramInfoLog(prog, (vx_GLsizei)sizeof(c->last_error), NULL, c->last_error);
        c->glDeleteProgram(prog);
        return 0;
    }
    uint32_t slot = c->pipe_count++;
    vx_gl_pipe_slot* ps = &c->pipes[slot];
    memset(ps, 0, sizeof(*ps));
    ps->alive = true;
    ps->gen = 1;
    ps->program = prog;
    ps->is_compute = false;
    ps->topology = topology;
    ps->blend_mode = blend_mode;
    ps->depth_test = depth_test;
    ps->depth_write = depth_write;
    if (vs_desc) {
        ps->vertex_stride = vs_desc->vertex_stride;
        size_t n = vs_desc->vertex_attr_count < 16 ? vs_desc->vertex_attr_count : 16;
        ps->vattr_count = n;
        if (n > 0 && vs_desc->vertex_attrs) memcpy(ps->vattrs, vs_desc->vertex_attrs, n * sizeof(vx_gpu_vertex_attr));
        size_t bn = vs_desc->binding_count < 32 ? vs_desc->binding_count : 32;
        ps->binding_count = bn;
        if (bn > 0 && vs_desc->bindings) memcpy(ps->bindings, vs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    if (fs_desc && ps->binding_count == 0) {
        size_t bn = fs_desc->binding_count < 32 ? fs_desc->binding_count : 32;
        ps->binding_count = bn;
        if (bn > 0 && fs_desc->bindings) memcpy(ps->bindings, fs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    return vx_gl_pack(slot + 1, 1);
}

static inline uint32_t vx_gl_create_compute_pipeline(
    vx_gl_ctx* c,
    const char* cs_src, size_t cs_len,
    const vx_gpu_shader_desc* cs_desc
) {
    if (!c || c->pipe_count >= VX_GL_MAX_RESOURCES || !c->glDispatchCompute) return 0;
    vx_GLuint cs = vx_gl_compile_stage(c, VX_GL_COMPUTE_SHADER, cs_src, cs_len);
    if (!cs) return 0;
    vx_GLuint prog = c->glCreateProgram();
    c->glAttachShader(prog, cs);
    c->glLinkProgram(prog);
    c->glDeleteShader(cs);
    vx_GLint linked = 0;
    c->glGetProgramiv(prog, VX_GL_LINK_STATUS, &linked);
    if (!linked) {
        c->glGetProgramInfoLog(prog, (vx_GLsizei)sizeof(c->last_error), NULL, c->last_error);
        c->glDeleteProgram(prog);
        return 0;
    }
    uint32_t slot = c->pipe_count++;
    vx_gl_pipe_slot* ps = &c->pipes[slot];
    memset(ps, 0, sizeof(*ps));
    ps->alive = true;
    ps->gen = 1;
    ps->program = prog;
    ps->is_compute = true;
    if (cs_desc) {
        size_t bn = cs_desc->binding_count < 32 ? cs_desc->binding_count : 32;
        ps->binding_count = bn;
        if (bn > 0 && cs_desc->bindings) memcpy(ps->bindings, cs_desc->bindings, bn * sizeof(vx_gpu_handle_binding));
    }
    return vx_gl_pack(slot + 1, 1);
}

static inline void vx_gl_destroy_pipeline(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive) {
        c->glDeleteProgram(c->pipes[slot].program);
        c->pipes[slot].alive = false;
    }
}

static inline void vx_gl_bind_pipeline(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->pipe_count || !c->pipes[slot].alive) return;
    c->bound_pipe = handle;
    vx_gl_pipe_slot* ps = &c->pipes[slot];
    c->glUseProgram(ps->program);
    if (!ps->is_compute) {
        if (ps->depth_test) c->glEnable(VX_GL_DEPTH_TEST); else c->glDisable(VX_GL_DEPTH_TEST);
        c->glDepthMask(ps->depth_write ? VX_GL_TRUE : VX_GL_FALSE);
        if (c->glDepthFunc) c->glDepthFunc(vx_gl_compare(ps->depth_cmp));
        if (ps->cull == 0) {
            c->glDisable(VX_GL_CULL_FACE);
        } else if (c->glCullFace && c->glFrontFace) {
            c->glEnable(VX_GL_CULL_FACE);
            c->glCullFace(ps->cull == 1 ? VX_GL_BACK : VX_GL_FRONT);
            /* Without clip control the shader mirrors Y, which reverses the winding. */
            bool clockwise = ps->front_cw != !c->clip_control;
            c->glFrontFace(clockwise ? VX_GL_CW : VX_GL_CCW);
        }
        if (c->glPolygonMode) c->glPolygonMode(VX_GL_FRONT_AND_BACK, ps->wireframe ? VX_GL_LINE : VX_GL_FILL);
        if (ps->blend_mode == 1 && c->glBlendFuncSeparate) {
            c->glEnable(VX_GL_BLEND);
            c->glBlendFuncSeparate(VX_GL_SRC_ALPHA, VX_GL_ONE_MINUS_SRC_ALPHA, VX_GL_ONE, VX_GL_ONE_MINUS_SRC_ALPHA);
        } else if (ps->blend_mode == 3) {
            c->glEnable(VX_GL_BLEND);
            c->glBlendFunc(VX_GL_ONE, VX_GL_ONE_MINUS_SRC_ALPHA);
        } else if (ps->blend_mode == 1) {
            c->glEnable(VX_GL_BLEND);
            c->glBlendFunc(VX_GL_SRC_ALPHA, VX_GL_ONE_MINUS_SRC_ALPHA);
        } else if (ps->blend_mode == 2) {
            c->glEnable(VX_GL_BLEND);
            c->glBlendFunc(VX_GL_ONE, VX_GL_ONE);
        } else {
            c->glDisable(VX_GL_BLEND);
        }
        vx_gl_apply_stencil(c);
    }
}

/* Internal formats that may be bound to an image unit (OpenGL 4.5, table 8.26). */
static inline bool vx_gl_image_format(vx_GLenum internal) {
    switch (internal) {
        case 0x8814: case 0x881A: case 0x8230: case 0x822F: case 0x8C3A: case 0x822E: case 0x822D: /* float */
        case 0x8236: case 0x8235: case 0x8D70: case 0x8D76: case 0x8D7C:                         /* integer */
        case 0x805B: case 0x8059: case 0x8058: case 0x822C: case 0x822B: case 0x822A: case 0x8229: /* unorm */
            return true;
        default:
            return false;
    }
}

static inline void vx_gl_push_constants(vx_gl_ctx* c, const uint8_t* data, size_t len) {
    if (!c || !data || len == 0) return;
    size_t copy_len = len <= 256 ? len : 256;
    c->glBindBuffer(VX_GL_UNIFORM_BUFFER, c->push_ubo);
    c->glBufferSubData(VX_GL_UNIFORM_BUFFER, 0, (vx_GLsizeiptr)copy_len, data);
    c->glBindBufferBase(VX_GL_UNIFORM_BUFFER, 0, c->push_ubo);

    /* Transparent bindless emulation: walk the bound pipeline's handle reflection table */
    if (c->bound_pipe != 0) {
        uint32_t pslot = (c->bound_pipe & 0x00FFFFFFu) - 1;
        if (pslot < c->pipe_count && c->pipes[pslot].alive) {
            const vx_gl_pipe_slot* ps = &c->pipes[pslot];
            for (size_t i = 0; i < ps->binding_count; i++) {
                const vx_gpu_handle_binding* b = &ps->bindings[i];
                if ((size_t)b->offset + 4 > len) continue;
                uint32_t handle = 0;
                memcpy(&handle, data + b->offset, 4);
                if (handle == 0) continue;
                uint32_t rslot = (handle & 0x00FFFFFFu) - 1;
                if (b->kind == VX_GPU_BINDING_BUFFER) {
                    if (rslot < c->buf_count && c->buffers[rslot].alive) {
                        c->glBindBufferBase(VX_GL_SHADER_STORAGE_BUFFER, b->slot, c->buffers[rslot].gl_id);
                    }
                } else if (b->kind == VX_GPU_BINDING_TEXTURE) {
                    if (rslot < c->tex_count && c->textures[rslot].alive) {
                        const vx_gl_tex_slot* tex = &c->textures[rslot];
                        c->glActiveTexture(VX_GL_TEXTURE0 + b->slot);
                        c->glBindTexture(tex->target, tex->gl_id);
                        /* `image_load` / `image_store` use the image unit of the same slot. */
                        vx_GLenum internal = vx_gl_fmt_table[tex->format].internal;
                        if (c->glBindImageTexture && b->slot < 8 && tex->target == VX_GL_TEXTURE_2D &&
                            vx_gl_image_format(internal)) {
                            c->glBindImageTexture(b->slot, tex->gl_id, 0, 0, 0, 0x88BA /* READ_WRITE */, internal);
                        }
                    }
                } else if (b->kind == VX_GPU_BINDING_SAMPLER) {
                    if (rslot < c->smp_count && c->samplers[rslot].alive) {
                        c->glBindSampler(b->slot, c->samplers[rslot].gl_id);
                    }
                }
            }
        }
    }
}

static inline void vx_gl_bind_vertex_buffer(vx_gl_ctx* c, uint32_t handle, size_t offset) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return;
    c->glBindVertexArray(c->default_vao);
    c->glBindBuffer(VX_GL_ARRAY_BUFFER, c->buffers[slot].gl_id);
    if (c->bound_pipe != 0) {
        uint32_t pslot = (c->bound_pipe & 0x00FFFFFFu) - 1;
        if (pslot < c->pipe_count && c->pipes[pslot].alive) {
            const vx_gl_pipe_slot* ps = &c->pipes[pslot];
            for (size_t i = 0; i < ps->vattr_count; i++) {
                const vx_gpu_vertex_attr* va = &ps->vattrs[i];
                c->glEnableVertexAttribArray(va->location);
                const void* ptr = (const void*)(uintptr_t)(offset + va->offset);
                if (va->format == 0) {
                    c->glVertexAttribPointer(va->location, (vx_GLint)va->components, VX_GL_FLOAT, VX_GL_FALSE, (vx_GLsizei)ps->vertex_stride, ptr);
                } else {
                    vx_GLenum ty = va->format == 1 ? VX_GL_INT : VX_GL_UNSIGNED_INT;
                    c->glVertexAttribIPointer(va->location, (vx_GLint)va->components, ty, (vx_GLsizei)ps->vertex_stride, ptr);
                }
            }
        }
    }
}

static inline void vx_gl_bind_index_buffer(vx_gl_ctx* c, uint32_t handle, size_t offset, uint32_t is_u16) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return;
    c->glBindVertexArray(c->default_vao);
    c->glBindBuffer(VX_GL_ELEMENT_ARRAY_BUFFER, c->buffers[slot].gl_id);
    c->bound_index_type = is_u16 ? VX_GL_UNSIGNED_SHORT : VX_GL_UNSIGNED_INT;
    c->bound_index_offset = offset;
}

static inline vx_GLenum vx_gl_topology(vx_gl_ctx* c) {
    if (c->bound_pipe != 0) {
        uint32_t pslot = (c->bound_pipe & 0x00FFFFFFu) - 1;
        if (pslot < c->pipe_count && c->pipes[pslot].alive) {
            uint32_t t = c->pipes[pslot].topology;
            if (t == 1) return VX_GL_TRIANGLE_STRIP;
            if (t == 2) return VX_GL_LINES;
            if (t == 3) return VX_GL_LINE_STRIP;
            if (t == 4) return VX_GL_POINTS;
        }
    }
    return VX_GL_TRIANGLES;
}

static inline void vx_gl_draw(vx_gl_ctx* c, uint32_t vertex_count, uint32_t first_vertex) {
    if (!c) return;
    c->glBindVertexArray(c->default_vao);
    c->glDrawArrays(vx_gl_topology(c), (vx_GLint)first_vertex, (vx_GLsizei)vertex_count);
}

static inline void vx_gl_draw_indexed(vx_gl_ctx* c, uint32_t index_count, uint32_t first_index) {
    if (!c) return;
    c->glBindVertexArray(c->default_vao);
    size_t elem_sz = (c->bound_index_type == VX_GL_UNSIGNED_SHORT) ? 2 : 4;
    const void* ptr = (const void*)(uintptr_t)(c->bound_index_offset + (size_t)first_index * elem_sz);
    c->glDrawElements(vx_gl_topology(c), (vx_GLsizei)index_count, c->bound_index_type, ptr);
}

static inline void vx_gl_dispatch(vx_gl_ctx* c, uint32_t gx, uint32_t gy, uint32_t gz) {
    if (!c || !c->glDispatchCompute) return;
    c->glDispatchCompute(gx, gy, gz);
}

static inline void vx_gl_barrier(vx_gl_ctx* c) {
    if (!c || !c->glMemoryBarrier) return;
    c->glMemoryBarrier(VX_GL_ALL_BARRIER_BITS);
}

static inline void vx_gl_copy_buffer(vx_gl_ctx* c, uint32_t src, size_t src_off, uint32_t dst, size_t dst_off, size_t size) {
    if (!c || src == 0 || dst == 0 || size == 0) return;
    uint32_t ss = (src & 0x00FFFFFFu) - 1;
    uint32_t ds = (dst & 0x00FFFFFFu) - 1;
    if (ss >= c->buf_count || ds >= c->buf_count) return;
    if (!c->buffers[ss].alive || !c->buffers[ds].alive) return;
    c->glBindBuffer(VX_GL_COPY_READ_BUFFER, c->buffers[ss].gl_id);
    c->glBindBuffer(VX_GL_COPY_WRITE_BUFFER, c->buffers[ds].gl_id);
    c->glCopyBufferSubData(VX_GL_COPY_READ_BUFFER, VX_GL_COPY_WRITE_BUFFER, (vx_GLintptr)src_off, (vx_GLintptr)dst_off, (vx_GLsizeiptr)size);
}

static inline const char* vx_gl_renderer(const vx_gl_ctx* c) {
    return c ? c->renderer : "";
}

static inline const char* vx_gl_init_log(const vx_gl_ctx* c) {
    return c ? c->init_log : "";
}

static inline const char* vx_gl_last_error(const vx_gl_ctx* c) {
    return c ? c->last_error : "";
}

static inline void vx_gl_viewport(vx_gl_ctx* c, int32_t x, int32_t y, int32_t w, int32_t h, float min_depth, float max_depth) {
    if (!c) return;
    c->glViewport(x, y, w, h);
    if (c->glDepthRange) c->glDepthRange((vx_GLdouble)min_depth, (vx_GLdouble)max_depth);
}

static inline void vx_gl_scissor(vx_gl_ctx* c, int32_t x, int32_t y, int32_t w, int32_t h) {
    if (!c) return;
    c->glEnable(VX_GL_SCISSOR_TEST);
    c->glScissor(x, y, w, h);
}

static inline uint32_t vx_gl_create_surface(vx_gl_ctx* c, uint32_t kind, size_t dpy, size_t win, uint32_t w, uint32_t h,
                                            bool transparent) {
    if (!c) return 0;
    c->surf_w = w > 0 ? w : 800;
    c->surf_h = h > 0 ? h : 600;
    c->surf_frame = 0;
#if !defined(_WIN32) && !defined(__APPLE__)
    if ((kind == 1u || kind == 2u) && dpy != 0 && win != 0 && c->egl_lib) {
        typedef void* (*egl_create_win_fn)(void*, void*, uintptr_t, const int*);
        typedef unsigned int (*egl_swap_fn)(void*, void*);
        typedef void* (*egl_get_plat_dpy_fn)(unsigned int, void*, const intptr_t*);
        vx_egl_get_display_fn eglGetDisplay = NULL;
        egl_get_plat_dpy_fn eglGetPlatformDisplay = NULL;
        vx_egl_init_fn eglInitialize = NULL;
        vx_egl_bind_api_fn eglBindAPI = NULL;
        vx_egl_choose_cfg_fn eglChooseConfig = NULL;
        vx_egl_create_ctx_fn eglCreateContext = NULL;
        vx_egl_make_cur_fn eglMakeCurrent = NULL;
        egl_create_win_fn eglCreateWindowSurface = NULL;
        egl_swap_fn eglSwapBuffers = NULL;
        void* p;
        p = dlsym(c->egl_lib, "eglGetDisplay"); if (p) memcpy(&eglGetDisplay, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglGetPlatformDisplay"); if (p) memcpy(&eglGetPlatformDisplay, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglInitialize"); if (p) memcpy(&eglInitialize, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglBindAPI"); if (p) memcpy(&eglBindAPI, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglChooseConfig"); if (p) memcpy(&eglChooseConfig, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglCreateContext"); if (p) memcpy(&eglCreateContext, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglMakeCurrent"); if (p) memcpy(&eglMakeCurrent, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglCreateWindowSurface"); if (p) memcpy(&eglCreateWindowSurface, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglSwapBuffers"); if (p) memcpy(&eglSwapBuffers, &p, sizeof(p));

        uintptr_t native_win = (uintptr_t)win;
        if (kind == 2u) {
            c->wl_egl_lib = dlopen("libwayland-egl.so.1", RTLD_LAZY | RTLD_LOCAL);
            if (!c->wl_egl_lib) c->wl_egl_lib = dlopen("libwayland-egl.so", RTLD_LAZY | RTLD_LOCAL);
            if (c->wl_egl_lib) {
                void* (*wl_egl_create)(void*, int, int) = NULL;
                p = dlsym(c->wl_egl_lib, "wl_egl_window_create"); if (p) memcpy(&wl_egl_create, &p, sizeof(p));
                p = dlsym(c->wl_egl_lib, "wl_egl_window_resize"); if (p) memcpy(&c->wl_egl_window_resize, &p, sizeof(p));
                p = dlsym(c->wl_egl_lib, "wl_egl_window_destroy"); if (p) memcpy(&c->wl_egl_window_destroy, &p, sizeof(p));
                if (wl_egl_create) {
                    c->wl_egl_win = wl_egl_create((void*)(uintptr_t)win, (int)c->surf_w, (int)c->surf_h);
                    if (c->wl_egl_win) native_win = (uintptr_t)c->wl_egl_win;
                }
            }
        }

        if (eglGetDisplay && eglInitialize && eglBindAPI && eglChooseConfig &&
            eglCreateContext && eglMakeCurrent && eglCreateWindowSurface && eglSwapBuffers) {
            /* Release the headless pbuffer context first so the thread is clean */
            if (c->egl_dpy) {
                eglMakeCurrent(c->egl_dpy, VX_EGL_NO_SURFACE, VX_EGL_NO_SURFACE, VX_EGL_NO_CONTEXT);
            }
            void* wdpy = VX_EGL_NO_DISPLAY;
            if (kind == 2u && eglGetPlatformDisplay) {
                wdpy = eglGetPlatformDisplay(0x31D8u /* EGL_PLATFORM_WAYLAND_KHR */, (void*)(uintptr_t)dpy, NULL);
            }
            if (wdpy == VX_EGL_NO_DISPLAY) {
                wdpy = eglGetDisplay((void*)(uintptr_t)dpy);
            }
            int maj = 0, min = 0;
            if (wdpy != VX_EGL_NO_DISPLAY && eglInitialize(wdpy, &maj, &min)) {
                eglBindAPI(VX_EGL_OPENGL_API);
                const int cfg_attrs[] = {
                    VX_EGL_SURFACE_TYPE, 0x0004 /* EGL_WINDOW_BIT */,
                    VX_EGL_RENDERABLE_TYPE, VX_EGL_OPENGL_BIT,
                    0x3024 /* RED */, 8, 0x3023 /* GREEN */, 8, 0x3022 /* BLUE */, 8,
                    0x3021 /* ALPHA */, transparent ? 8 : 0,
                    VX_EGL_NONE
                };
                /* A config only fits windows of its own visual (an X11 window with alpha needs a
                 * different one than an opaque window): take the first that accepts this window. */
                void* cfgs[64];
                void* cfg = NULL;
                void* wsurf = VX_EGL_NO_SURFACE;
                int num_cfg = 0;
                if (!eglChooseConfig(wdpy, cfg_attrs, cfgs, 64, &num_cfg)) num_cfg = 0;
                /* EGL lists deeper formats (10 bit, float) first: try exactly 8 bits per channel
                 * before settling for those. */
                unsigned int (*eglGetConfigAttrib)(void*, void*, int, int*) = NULL;
                p = dlsym(c->egl_lib, "eglGetConfigAttrib"); if (p) memcpy(&eglGetConfigAttrib, &p, sizeof(p));
                for (int pass = 0; pass < 2 && wsurf == VX_EGL_NO_SURFACE; pass++) {
                    for (int i = 0; i < num_cfg && wsurf == VX_EGL_NO_SURFACE; i++) {
                        int red = 8;
                        if (eglGetConfigAttrib) eglGetConfigAttrib(wdpy, cfgs[i], 0x3024 /* RED */, &red);
                        if ((pass == 0) != (red == 8)) continue;
                        cfg = cfgs[i];
                        wsurf = eglCreateWindowSurface(wdpy, cfg, native_win, NULL);
                    }
                }
                if (wsurf != VX_EGL_NO_SURFACE) {
                    c->surf_transparent = transparent;
                    const int ctx45[] = {
                        VX_EGL_CONTEXT_MAJOR_VERSION, 4,
                        VX_EGL_CONTEXT_MINOR_VERSION, 5,
                        VX_EGL_CONTEXT_OPENGL_PROFILE_MASK, VX_EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
                        VX_EGL_NONE
                    };
                    const int ctx33[] = {
                        VX_EGL_CONTEXT_MAJOR_VERSION, 3,
                        VX_EGL_CONTEXT_MINOR_VERSION, 3,
                        VX_EGL_CONTEXT_OPENGL_PROFILE_MASK, VX_EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
                        VX_EGL_NONE
                    };
                    void* wctx = eglCreateContext(wdpy, cfg, VX_EGL_NO_CONTEXT, ctx45);
                    if (!wctx) wctx = eglCreateContext(wdpy, cfg, VX_EGL_NO_CONTEXT, ctx33);
                    if (wsurf != VX_EGL_NO_SURFACE && wctx != VX_EGL_NO_CONTEXT &&
                        eglMakeCurrent(wdpy, wsurf, wsurf, wctx)) {
                        c->win_egl_dpy = wdpy;
                        c->win_egl_surf = wsurf;
                        c->win_egl_ctx = wctx;
                        c->eglSwapBuffers = eglSwapBuffers;
                        vx_gl_apply_clip_control(c);
                        const vx_GLubyte* ren = c->glGetString(VX_GL_RENDERER);
                        if (ren) snprintf(c->renderer, sizeof(c->renderer), "%s", (const char*)ren);
                        /* Re-create push UBO, VAO, FBO in the window context */
                        c->glGenBuffers(1, &c->push_ubo);
                        c->glBindBuffer(VX_GL_UNIFORM_BUFFER, c->push_ubo);
                        c->glBufferData(VX_GL_UNIFORM_BUFFER, 256, NULL, VX_GL_DYNAMIC_DRAW);
                        c->glBindBufferBase(VX_GL_UNIFORM_BUFFER, 0, c->push_ubo);
                        c->glGenVertexArrays(1, &c->default_vao);
                        c->glBindVertexArray(c->default_vao);
                        c->glGenFramebuffers(1, &c->render_fbo);
                        c->glGenFramebuffers(2, c->blit_fbos);
                        vx_gl_tls_current = c;
                        return vx_gl_pack(1, 1);
                    }
                }
            }
            /* Restore headless context if window surface failed */
            if (c->egl_dpy && c->egl_ctx) {
                eglMakeCurrent(c->egl_dpy, c->egl_surf, c->egl_surf, c->egl_ctx);
            }
        }
        /* Report it: rendering would go nowhere. */
        return 0;
    }
#elif defined(_WIN32)
    (void)dpy;
    if (kind == 3u && win != 0 && c->wgl_CreateContext && c->wgl_MakeCurrent) {
        HWND parent = (HWND)(uintptr_t)win;
        HINSTANCE hinst = GetModuleHandleA(NULL);
        const char* cls_name = "VexGlSurfaceChildClass";
        WNDCLASSEXA wc;
        memset(&wc, 0, sizeof(wc));
        wc.cbSize = sizeof(wc);
        if (!GetClassInfoExA(hinst, cls_name, &wc)) {
            memset(&wc, 0, sizeof(wc));
            wc.cbSize = sizeof(wc);
            wc.style = CS_OWNDC;
            wc.lpfnWndProc = vx_wgl_child_wndproc;
            wc.hInstance = hinst;
            wc.lpszClassName = cls_name;
            RegisterClassExA(&wc);
        }
        /* Create a dedicated child HWND for WGL so SetPixelFormat never permanently taints
         * the parent HWND (allowing clean runtime Vulkan <-> OpenGL hot-switching). */
        HWND child = CreateWindowExA(
            0, cls_name, "", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0, 0, (int)c->surf_w, (int)c->surf_h,
            parent, NULL, hinst, NULL
        );
        if (!child) return 0;
        HDC hdc = GetDC(child);
        if (!hdc) {
            DestroyWindow(child);
            return 0;
        }
        if (!vx_wgl_set_pfd(c, hdc)) {
            ReleaseDC(child, hdc);
            DestroyWindow(child);
            return 0;
        }
        /* Release dummy context objects before switching contexts */
        if (c->push_ubo) { c->glDeleteBuffers(1, &c->push_ubo); c->push_ubo = 0; }
        if (c->default_vao) { c->glDeleteVertexArrays(1, &c->default_vao); c->default_vao = 0; }
        if (c->render_fbo) { c->glDeleteFramebuffers(1, &c->render_fbo); c->render_fbo = 0; }

        HGLRC wctx = vx_wgl_create_core_ctx(c, hdc);
        if (!wctx || !c->wgl_MakeCurrent(hdc, wctx)) {
            if (wctx) c->wgl_DeleteContext(wctx);
            ReleaseDC(child, hdc);
            DestroyWindow(child);
            if (c->dummy_hdc && c->dummy_hglrc) {
                c->wgl_MakeCurrent(c->dummy_hdc, c->dummy_hglrc);
            }
            return 0;
        }
        c->win_hwnd = child;
        c->win_hdc = hdc;
        c->win_hglrc = wctx;
        if (c->wgl_SwapIntervalEXT) c->wgl_SwapIntervalEXT(1);
        vx_gl_apply_clip_control(c);

        const vx_GLubyte* ren = c->glGetString(VX_GL_RENDERER);
        if (ren) snprintf(c->renderer, sizeof(c->renderer), "%s", (const char*)ren);

        c->glGenBuffers(1, &c->push_ubo);
        c->glBindBuffer(VX_GL_UNIFORM_BUFFER, c->push_ubo);
        c->glBufferData(VX_GL_UNIFORM_BUFFER, 256, NULL, VX_GL_DYNAMIC_DRAW);
        c->glBindBufferBase(VX_GL_UNIFORM_BUFFER, 0, c->push_ubo);
        c->glGenVertexArrays(1, &c->default_vao);
        c->glBindVertexArray(c->default_vao);
        c->glGenFramebuffers(1, &c->render_fbo);
        c->glGenFramebuffers(2, c->blit_fbos);
        vx_gl_tls_current = c;
        return vx_gl_pack(1, 1);
    }
#else
    (void)kind; (void)dpy; (void)win;
#endif
    return vx_gl_pack(1, 1);
}

static inline void vx_gl_resize_surface(vx_gl_ctx* c, uint32_t w, uint32_t h) {
    if (!c) return;
    if (w > 0) c->surf_w = w;
    if (h > 0) c->surf_h = h;
#if defined(_WIN32)
    if (c->win_hwnd) {
        MoveWindow(c->win_hwnd, 0, 0, (int)c->surf_w, (int)c->surf_h, FALSE);
    }
#endif
    if (c->wl_egl_win && c->wl_egl_window_resize) {
        c->wl_egl_window_resize(c->wl_egl_win, (int)c->surf_w, (int)c->surf_h, 0, 0);
    }
}

/* The color texture window frames are drawn into, (re)created for the surface size. */
static inline vx_GLuint vx_gl_swap_texture(vx_gl_ctx* c, uint32_t w, uint32_t h) {
    if (c->swap_tex && c->swap_tex_w == w && c->swap_tex_h == h) return c->swap_tex;
    if (c->swap_tex) c->glDeleteTextures(1, &c->swap_tex);
    c->glGenTextures(1, &c->swap_tex);
    c->glBindTexture(VX_GL_TEXTURE_2D, c->swap_tex);
    c->glTexImage2D(VX_GL_TEXTURE_2D, 0, VX_GL_RGBA8, (vx_GLsizei)w, (vx_GLsizei)h, 0, VX_GL_RGBA, VX_GL_UNSIGNED_BYTE, NULL);
    c->glTexParameteri(VX_GL_TEXTURE_2D, VX_GL_TEXTURE_MAX_LEVEL, 0);
    c->swap_tex_w = w;
    c->swap_tex_h = h;
    return c->swap_tex;
}

static inline void vx_gl_present_surface(vx_gl_ctx* c) {
    if (!c) return;
    if (c->swap_tex && c->glBlitFramebuffer) {
        /* The default framebuffer is bottom-up: flip while copying. */
        vx_GLint w = (vx_GLint)c->swap_tex_w, h = (vx_GLint)c->swap_tex_h;
        c->glDisable(VX_GL_SCISSOR_TEST);
        c->glBindFramebuffer(VX_GL_READ_FRAMEBUFFER, c->blit_fbos[0]);
        c->glFramebufferTexture2D(VX_GL_READ_FRAMEBUFFER, VX_GL_COLOR_ATTACHMENT0, VX_GL_TEXTURE_2D, c->swap_tex, 0);
        c->glBindFramebuffer(VX_GL_DRAW_FRAMEBUFFER, 0);
        c->glBlitFramebuffer(0, 0, w, h, 0, h, w, 0, VX_GL_COLOR_BUFFER_BIT, VX_GL_NEAREST);
        c->glBindFramebuffer(VX_GL_FRAMEBUFFER, 0);
    }
#if defined(_WIN32)
    if (c->win_hdc && c->gdi_SwapBuffers) {
        c->gdi_SwapBuffers(c->win_hdc);
    }
#else
    if (c->win_egl_dpy && c->win_egl_surf && c->eglSwapBuffers) {
        c->eglSwapBuffers(c->win_egl_dpy, c->win_egl_surf);
    }
#endif
}

static inline void vx_gl_destroy_surface(vx_gl_ctx* c) {
    if (!c) return;
    if (c->swap_tex) c->glDeleteTextures(1, &c->swap_tex);
    c->swap_tex = 0;
    c->swap_tex_w = c->swap_tex_h = 0;
#if defined(_WIN32)
    if (c->win_hglrc) {
        if (c->push_ubo) { c->glDeleteBuffers(1, &c->push_ubo); c->push_ubo = 0; }
        if (c->default_vao) { c->glDeleteVertexArrays(1, &c->default_vao); c->default_vao = 0; }
        if (c->render_fbo) { c->glDeleteFramebuffers(1, &c->render_fbo); c->render_fbo = 0; }
        if (c->wgl_MakeCurrent) c->wgl_MakeCurrent(NULL, NULL);
        if (c->wgl_DeleteContext) c->wgl_DeleteContext(c->win_hglrc);
        c->win_hglrc = NULL;
    }
    if (c->win_hwnd && c->win_hdc) {
        ReleaseDC(c->win_hwnd, c->win_hdc);
        c->win_hdc = NULL;
    }
    if (c->win_hwnd) {
        DestroyWindow(c->win_hwnd);
        c->win_hwnd = NULL;
    }
    if (c->dummy_hdc && c->dummy_hglrc && c->wgl_MakeCurrent) {
        c->wgl_MakeCurrent(c->dummy_hdc, c->dummy_hglrc);
    }
#elif !defined(__APPLE__)
    if (c->egl_lib && c->win_egl_dpy) {
        vx_egl_make_cur_fn eglMakeCurrent = NULL;
        vx_egl_destroy_ctx_fn eglDestroyContext = NULL;
        vx_egl_destroy_surf_fn eglDestroySurface = NULL;
        void* p;
        p = dlsym(c->egl_lib, "eglMakeCurrent"); if (p) memcpy(&eglMakeCurrent, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglDestroyContext"); if (p) memcpy(&eglDestroyContext, &p, sizeof(p));
        p = dlsym(c->egl_lib, "eglDestroySurface"); if (p) memcpy(&eglDestroySurface, &p, sizeof(p));
        if (eglMakeCurrent) eglMakeCurrent(c->win_egl_dpy, VX_EGL_NO_SURFACE, VX_EGL_NO_SURFACE, VX_EGL_NO_CONTEXT);
        if (eglDestroyContext && c->win_egl_ctx) eglDestroyContext(c->win_egl_dpy, c->win_egl_ctx);
        if (eglDestroySurface && c->win_egl_surf) eglDestroySurface(c->win_egl_dpy, c->win_egl_surf);
        c->win_egl_dpy = NULL;
        c->win_egl_ctx = NULL;
        c->win_egl_surf = NULL;
    }
    if (c->wl_egl_win && c->wl_egl_window_destroy) {
        c->wl_egl_window_destroy(c->wl_egl_win);
        c->wl_egl_win = NULL;
    }
    if (c->wl_egl_lib) {
        dlclose(c->wl_egl_lib);
        c->wl_egl_lib = NULL;
    }
#endif
    /* The window context is gone: the next call rebinds the headless one. */
    vx_gl_tls_current = NULL;
}

static inline void vx_gl_finish(vx_gl_ctx* c) {
    if (c) c->glFinish();
}

/* ----- Thread binding ----- */

/* Binds the backend's context to the calling thread if it is not already (devices may move
 * between threads; call vx_gl_release_thread on the old thread first). */
static inline bool vx_gl_make_current(vx_gl_ctx* c) {
    if (!c) return false;
    if (vx_gl_tls_current == c) return true;
#if defined(_WIN32)
    if (!c->wgl_MakeCurrent) return false;
    bool ok = c->win_hglrc ? c->wgl_MakeCurrent(c->win_hdc, c->win_hglrc) : c->wgl_MakeCurrent(c->dummy_hdc, c->dummy_hglrc);
#elif defined(__APPLE__)
    bool ok = false;
#else
    vx_egl_make_cur_fn mc = NULL;
    if (c->egl_make_current) memcpy(&mc, &c->egl_make_current, sizeof(mc));
    if (!mc) return false;
    bool ok = c->win_egl_ctx ? mc(c->win_egl_dpy, c->win_egl_surf, c->win_egl_surf, c->win_egl_ctx) != 0
                             : mc(c->egl_dpy, c->egl_surf, c->egl_surf, c->egl_ctx) != 0;
#endif
    if (ok) vx_gl_tls_current = c;
    return ok;
}

static inline void vx_gl_release_thread(vx_gl_ctx* c) {
    if (!c || vx_gl_tls_current != c) return;
    if (c->glFlush) c->glFlush();
#if defined(_WIN32)
    if (c->wgl_MakeCurrent) c->wgl_MakeCurrent(NULL, NULL);
#elif !defined(__APPLE__)
    vx_egl_make_cur_fn mc = NULL;
    if (c->egl_make_current) memcpy(&mc, &c->egl_make_current, sizeof(mc));
    void* dpy = c->win_egl_ctx ? c->win_egl_dpy : c->egl_dpy;
    if (mc && dpy) mc(dpy, VX_EGL_NO_SURFACE, VX_EGL_NO_SURFACE, VX_EGL_NO_CONTEXT);
#endif
    vx_gl_tls_current = NULL;
}

/* ----- Submission timeline (fence syncs) ----- */

static inline uint64_t vx_gl_poll(vx_gl_ctx* c) {
    while (c->completed_value < c->submitted_value) {
        uint64_t next = c->completed_value + 1;
        uint32_t i = (uint32_t)(next % 64u);
        if (c->sync_vals[i] == next && c->syncs[i]) {
            vx_GLenum r = c->glClientWaitSync(c->syncs[i], 0, 0);
            if (r != VX_GL_ALREADY_SIGNALED && r != VX_GL_CONDITION_SATISFIED) break;
            c->glDeleteSync(c->syncs[i]);
            c->syncs[i] = NULL;
        }
        c->completed_value = next;
    }
    return c->completed_value;
}

/* 0 = done, 1 = timeout, 2 = error */
static inline uint32_t vx_gl_wait_value(vx_gl_ctx* c, uint64_t v, uint64_t timeout_ns) {
    if (!c || v > c->submitted_value) return 2;
    while (c->completed_value < v) {
        uint64_t next = c->completed_value + 1;
        uint32_t i = (uint32_t)(next % 64u);
        if (c->sync_vals[i] == next && c->syncs[i]) {
            vx_GLenum r = c->glClientWaitSync(c->syncs[i], VX_GL_SYNC_FLUSH_COMMANDS_BIT, timeout_ns);
            if (r == VX_GL_TIMEOUT_EXPIRED) return 1;
            if (r != VX_GL_ALREADY_SIGNALED && r != VX_GL_CONDITION_SATISFIED) return 2;
            c->glDeleteSync(c->syncs[i]);
            c->syncs[i] = NULL;
        }
        c->completed_value = next;
    }
    return 0;
}

/* Commands already went to the driver while recording: a submit flushes them and fences them. */
static inline uint64_t vx_gl_submit(vx_gl_ctx* c, bool wait) {
    if (!c) return 0;
    uint64_t v = c->submitted_value + 1;
    uint32_t i = (uint32_t)(v % 64u);
    if (c->syncs[i] && vx_gl_wait_value(c, c->sync_vals[i], 0xFFFFFFFFFFFFFFFFULL) != 0) return 0;
    if (c->glFenceSync) {
        c->syncs[i] = c->glFenceSync(VX_GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
        c->sync_vals[i] = v;
    }
    if (c->glFlush) c->glFlush();
    c->submitted_value = v;
    if (!c->syncs[i]) {
        /* No sync objects: fall back to a full finish. */
        c->glFinish();
        c->completed_value = v;
    } else if (wait) {
        (void)vx_gl_wait_value(c, v, 0xFFFFFFFFFFFFFFFFULL);
    }
    return v;
}

static inline uint32_t vx_gl_cmd_begin(vx_gl_ctx* c) {
    if (!c) return 0;
    c->next_cmd = c->next_cmd % 0xFFFFFFu + 1u;
    return c->next_cmd;
}

/* ----- Render passes (FBO), MSAA resolve, stencil ----- */

typedef struct vx_gl_raster_ext {
    uint32_t samples;
    bool stencil;
    uint32_t front_fail, front_depth_fail, front_pass, front_cmp;
    uint32_t back_fail, back_depth_fail, back_pass, back_cmp;
    uint32_t read_mask, write_mask;
    uint32_t cull;       /* 0 = none, 1 = back, 2 = front */
    bool front_cw;
    bool wireframe;
    uint32_t depth_cmp;  /* Vex `CompareOp` order */
} vx_gl_raster_ext;

static inline vx_GLenum vx_gl_stencil_op(uint32_t op) {
    static const vx_GLenum ops[8] = { 0x1E00 /* KEEP */, 0 /* ZERO */, 0x1E01 /* REPLACE */, 0x1E02 /* INCR */,
                                      0x1E03 /* DECR */, 0x150A /* INVERT */, 0x8507 /* INCR_WRAP */, 0x8508 /* DECR_WRAP */ };
    return op < 8 ? ops[op] : 0x1E00;
}

static inline vx_GLenum vx_gl_compare(uint32_t cmp) {
    static const vx_GLenum fns[8] = { 0x0201 /* LESS */, 0x0203 /* LEQUAL */, 0x0202 /* EQUAL */, 0x0204 /* GREATER */,
                                      0x0206 /* GEQUAL */, 0x0205 /* NOTEQUAL */, 0x0207 /* ALWAYS */, 0x0200 /* NEVER */ };
    return cmp < 8 ? fns[cmp] : 0x0201;
}

static inline void vx_gl_set_raster_ext(vx_gl_ctx* c, uint32_t pipe, const vx_gl_raster_ext* ext) {
    if (!c || pipe == 0 || !ext) return;
    uint32_t slot = (pipe & 0x00FFFFFFu) - 1;
    if (slot >= c->pipe_count || !c->pipes[slot].alive) return;
    vx_gl_pipe_slot* ps = &c->pipes[slot];
    ps->cull = ext->cull;
    ps->front_cw = ext->front_cw;
    ps->wireframe = ext->wireframe;
    ps->depth_cmp = ext->depth_cmp;
    ps->stencil = ext->stencil;
    ps->stencil_front[0] = vx_gl_stencil_op(ext->front_fail);
    ps->stencil_front[1] = vx_gl_stencil_op(ext->front_depth_fail);
    ps->stencil_front[2] = vx_gl_stencil_op(ext->front_pass);
    ps->stencil_front[3] = vx_gl_compare(ext->front_cmp);
    ps->stencil_back[0] = vx_gl_stencil_op(ext->back_fail);
    ps->stencil_back[1] = vx_gl_stencil_op(ext->back_depth_fail);
    ps->stencil_back[2] = vx_gl_stencil_op(ext->back_pass);
    ps->stencil_back[3] = vx_gl_compare(ext->back_cmp);
    ps->stencil_read_mask = ext->read_mask ? ext->read_mask : 0xFFu;
    ps->stencil_write_mask = ext->write_mask ? ext->write_mask : 0xFFu;
}

static inline void vx_gl_apply_stencil(vx_gl_ctx* c) {
    if (!c->bound_pipe || !c->glStencilFuncSeparate) return;
    uint32_t slot = (c->bound_pipe & 0x00FFFFFFu) - 1;
    if (slot >= c->pipe_count || !c->pipes[slot].alive || c->pipes[slot].is_compute) return;
    vx_gl_pipe_slot* ps = &c->pipes[slot];
    if (!ps->stencil) {
        c->glDisable(VX_GL_STENCIL_TEST);
        return;
    }
    c->glEnable(VX_GL_STENCIL_TEST);
    c->glStencilFuncSeparate(VX_GL_FRONT, ps->stencil_front[3], (vx_GLint)c->stencil_ref, ps->stencil_read_mask);
    c->glStencilFuncSeparate(VX_GL_BACK, ps->stencil_back[3], (vx_GLint)c->stencil_ref, ps->stencil_read_mask);
    c->glStencilOpSeparate(VX_GL_FRONT, ps->stencil_front[0], ps->stencil_front[1], ps->stencil_front[2]);
    c->glStencilOpSeparate(VX_GL_BACK, ps->stencil_back[0], ps->stencil_back[1], ps->stencil_back[2]);
    c->glStencilMaskSeparate(VX_GL_FRONT, ps->stencil_write_mask);
    c->glStencilMaskSeparate(VX_GL_BACK, ps->stencil_write_mask);
}

static inline void vx_gl_set_stencil_reference(vx_gl_ctx* c, uint32_t ref) {
    if (!c) return;
    c->stencil_ref = ref;
    vx_gl_apply_stencil(c);
}

/* Loads use the Vex LoadOp codes: 0 = Clear, 1 = Load, 2 = DontCare. */
static inline void vx_gl_begin_render_pass(
    vx_gl_ctx* c,
    uint32_t color_tex, uint32_t color_load, float r, float g, float b, float a,
    uint32_t resolve_tex,
    uint32_t depth_tex, uint32_t depth_load, float depth_val,
    uint32_t stencil_load, uint32_t stencil_val
) {
    if (!c) return;
    uint32_t w = 16, h = 16;
    vx_gl_tex_slot* ct = vx_gl_tex(c, color_tex);
    vx_gl_tex_slot* dt = vx_gl_tex(c, depth_tex);
    if (dt && !vx_gl_fmt_is_depth(dt->format)) dt = NULL;
    c->pass_color_tex = color_tex;
    c->pass_resolve_tex = 0;
    /* Every pass starts with the whole target and the full depth range. */
    c->glDisable(VX_GL_SCISSOR_TEST);
    if (c->glDepthRange) c->glDepthRange(0.0, 1.0);
    if (color_tex == VX_GL_SWAPCHAIN_TEX) {
        w = c->surf_w > 0 ? c->surf_w : 800;
        h = c->surf_h > 0 ? c->surf_h : 600;
        c->glBindFramebuffer(VX_GL_FRAMEBUFFER, c->render_fbo);
        c->glFramebufferTexture2D(VX_GL_FRAMEBUFFER, VX_GL_COLOR_ATTACHMENT0, VX_GL_TEXTURE_2D, vx_gl_swap_texture(c, w, h), 0);
        vx_gl_attach(c, VX_GL_FRAMEBUFFER, VX_GL_DEPTH_STENCIL_ATTACHMENT, NULL, 0, 0);
        if (dt) vx_gl_attach(c, VX_GL_FRAMEBUFFER, vx_gl_attach_point(dt), dt, 0, 0);
    } else {
        c->glBindFramebuffer(VX_GL_FRAMEBUFFER, c->render_fbo);
        vx_gl_attach(c, VX_GL_FRAMEBUFFER, VX_GL_COLOR_ATTACHMENT0, ct, 0, 0);
        /* Always rebind depth and stencil so a previous pass's attachment does not linger. */
        vx_gl_attach(c, VX_GL_FRAMEBUFFER, VX_GL_DEPTH_STENCIL_ATTACHMENT, NULL, 0, 0);
        if (dt) vx_gl_attach(c, VX_GL_FRAMEBUFFER, vx_gl_attach_point(dt), dt, 0, 0);
        if (ct) { w = ct->width; h = ct->height; }
        else if (dt) { w = dt->width; h = dt->height; }
        if (ct && ct->samples > 1 && vx_gl_tex(c, resolve_tex)) c->pass_resolve_tex = resolve_tex;
    }
    c->glViewport(0, 0, (vx_GLsizei)w, (vx_GLsizei)h);
    vx_GLbitfield mask = 0;
    if (color_load == 0) { c->glClearColor(r, g, b, a); mask |= VX_GL_COLOR_BUFFER_BIT; }
    if (dt && depth_load == 0) {
        c->glClearDepth((vx_GLdouble)depth_val);
        c->glDepthMask(VX_GL_TRUE); /* clears obey the depth write mask */
        mask |= VX_GL_DEPTH_BUFFER_BIT;
    }
    if (dt && vx_gl_fmt_has_stencil(dt->format) && stencil_load == 0 && c->glClearStencil) {
        c->glClearStencil((vx_GLint)stencil_val);
        if (c->glStencilMaskSeparate) {
            c->glStencilMaskSeparate(VX_GL_FRONT, 0xFFu);
            c->glStencilMaskSeparate(VX_GL_BACK, 0xFFu);
        }
        mask |= VX_GL_STENCIL_BUFFER_BIT;
    }
    if (mask) c->glClear(mask);
    vx_gl_apply_stencil(c);
}

static inline void vx_gl_end_render_pass(vx_gl_ctx* c) {
    if (!c) return;
    vx_gl_tex_slot* ct = vx_gl_tex(c, c->pass_color_tex);
    vx_gl_tex_slot* rt = vx_gl_tex(c, c->pass_resolve_tex);
    c->glDisable(VX_GL_SCISSOR_TEST);
    if (ct && rt && c->glBlitFramebuffer) {
        /* MSAA resolve: blit the multisampled color attachment into the single-sample target. */
        c->glBindFramebuffer(VX_GL_READ_FRAMEBUFFER, c->render_fbo);
        c->glBindFramebuffer(VX_GL_DRAW_FRAMEBUFFER, c->blit_fbos[1]);
        vx_gl_attach(c, VX_GL_DRAW_FRAMEBUFFER, VX_GL_COLOR_ATTACHMENT0, rt, 0, 0);
        c->glBlitFramebuffer(0, 0, (vx_GLint)ct->width, (vx_GLint)ct->height, 0, 0, (vx_GLint)rt->width, (vx_GLint)rt->height,
                             VX_GL_COLOR_BUFFER_BIT, VX_GL_NEAREST);
        vx_gl_attach(c, VX_GL_DRAW_FRAMEBUFFER, VX_GL_COLOR_ATTACHMENT0, NULL, 0, 0);
    }
    c->pass_color_tex = 0;
    c->pass_resolve_tex = 0;
    c->glBindFramebuffer(VX_GL_FRAMEBUFFER, 0);
    /* The scissor would clip later blits and the present. */
    c->glDisable(VX_GL_SCISSOR_TEST);
}

/* ----- Indirect draws & dispatch ----- */

static inline void vx_gl_draw_indirect(vx_gl_ctx* c, bool indexed, uint32_t args, size_t offset, uint32_t draw_count,
                                       uint32_t stride, uint32_t count_buf, size_t count_offset) {
    vx_gl_buffer_slot* ab = vx_gl_buf(c, args);
    if (!ab || draw_count == 0 || !c->glDrawArraysIndirect || !c->glDrawElementsIndirect) return;
    c->glBindVertexArray(c->default_vao);
    c->glBindBuffer(VX_GL_DRAW_INDIRECT_BUFFER, ab->gl_id);
    vx_GLenum mode = vx_gl_topology(c);
    vx_gl_buffer_slot* cb = vx_gl_buf(c, count_buf);
    if (count_buf != 0) {
        if (!cb || !c->glMultiDrawArraysIndirectCount || !c->glMultiDrawElementsIndirectCount) return;
        c->glBindBuffer(VX_GL_PARAMETER_BUFFER, cb->gl_id);
        if (indexed) c->glMultiDrawElementsIndirectCount(mode, c->bound_index_type, (const void*)(uintptr_t)offset, (vx_GLintptr)count_offset, (vx_GLsizei)draw_count, (vx_GLsizei)stride);
        else c->glMultiDrawArraysIndirectCount(mode, (const void*)(uintptr_t)offset, (vx_GLintptr)count_offset, (vx_GLsizei)draw_count, (vx_GLsizei)stride);
    } else if (draw_count > 1 && c->glMultiDrawArraysIndirect && c->glMultiDrawElementsIndirect) {
        if (indexed) c->glMultiDrawElementsIndirect(mode, c->bound_index_type, (const void*)(uintptr_t)offset, (vx_GLsizei)draw_count, (vx_GLsizei)stride);
        else c->glMultiDrawArraysIndirect(mode, (const void*)(uintptr_t)offset, (vx_GLsizei)draw_count, (vx_GLsizei)stride);
    } else {
        for (uint32_t i = 0; i < draw_count; i++) {
            const void* p = (const void*)(uintptr_t)(offset + (size_t)i * stride);
            if (indexed) c->glDrawElementsIndirect(mode, c->bound_index_type, p);
            else c->glDrawArraysIndirect(mode, p);
        }
    }
    c->glBindBuffer(VX_GL_DRAW_INDIRECT_BUFFER, 0);
}

static inline void vx_gl_dispatch_indirect(vx_gl_ctx* c, uint32_t args, size_t offset) {
    vx_gl_buffer_slot* ab = vx_gl_buf(c, args);
    if (!ab || !c->glDispatchComputeIndirect) return;
    c->glBindBuffer(VX_GL_DISPATCH_INDIRECT_BUFFER, ab->gl_id);
    c->glDispatchComputeIndirect((vx_GLintptr)offset);
    c->glBindBuffer(VX_GL_DISPATCH_INDIRECT_BUFFER, 0);
}

/* ----- Copies, blits & mips ----- */

typedef struct vx_gl_region_in {
    uint32_t mip, base_layer, layer_count, x, y, z, width, height, depth;
} vx_gl_region_in;

static inline bool vx_gl_resolve_region(const vx_gl_tex_slot* t, const vx_gl_region_in* r, uint32_t* w, uint32_t* h, uint32_t* d, uint32_t* layers) {
    if (r->mip >= t->mips) return false;
    uint32_t mw = vx_gl_mip_dim(t->width, r->mip), mh = vx_gl_mip_dim(t->height, r->mip), md = vx_gl_mip_dim(t->depth, r->mip);
    if (r->x >= mw || r->y >= mh || r->z >= md) return false;
    *w = r->width ? r->width : mw - r->x;
    *h = r->height ? r->height : mh - r->y;
    *d = r->depth ? r->depth : md - r->z;
    *layers = r->layer_count ? r->layer_count : 1u;
    return r->x + *w <= mw && r->y + *h <= mh && r->z + *d <= md && r->base_layer + *layers <= t->layers;
}

static inline void vx_gl_copy_buffer_to_texture(vx_gl_ctx* c, uint32_t buf, size_t offset, uint32_t bytes_per_row, uint32_t rows_per_image,
                                                uint32_t tex, const vx_gl_region_in* r) {
    vx_gl_buffer_slot* bs = vx_gl_buf(c, buf);
    vx_gl_tex_slot* t = vx_gl_tex(c, tex);
    uint32_t w, h, d, layers;
    if (!bs || !t || !r || t->samples > 1 || !c->glPixelStorei || !vx_gl_resolve_region(t, r, &w, &h, &d, &layers)) return;
    const vx_gl_fmt_desc* f = &vx_gl_fmt_table[t->format];
    if (f->block > 1) {
        /* Compressed uploads from a buffer must be tightly packed. */
        size_t packed_row = (size_t)((w + 3) / 4) * f->bytes;
        if ((bytes_per_row && bytes_per_row != packed_row) || (rows_per_image && rows_per_image != (h + 3) / 4)) return;
    }
    c->glBindBuffer(VX_GL_PIXEL_UNPACK_BUFFER, bs->gl_id);
    c->glPixelStorei(VX_GL_UNPACK_ALIGNMENT, 1);
    if (f->block == 1) {
        c->glPixelStorei(VX_GL_UNPACK_ROW_LENGTH, bytes_per_row ? (vx_GLint)(bytes_per_row / f->bytes) : 0);
        c->glPixelStorei(VX_GL_UNPACK_IMAGE_HEIGHT, (vx_GLint)rows_per_image);
    }
    vx_gl_upload_box(c, t, r->mip, r->base_layer, layers, r->x, r->y, r->z, w, h, d, (const void*)(uintptr_t)offset);
    c->glPixelStorei(VX_GL_UNPACK_ROW_LENGTH, 0);
    c->glPixelStorei(VX_GL_UNPACK_IMAGE_HEIGHT, 0);
    c->glPixelStorei(VX_GL_UNPACK_ALIGNMENT, 4);
    c->glBindBuffer(VX_GL_PIXEL_UNPACK_BUFFER, 0);
}

static inline void vx_gl_copy_texture_to_buffer(vx_gl_ctx* c, uint32_t tex, const vx_gl_region_in* r, uint32_t buf, size_t offset,
                                                uint32_t bytes_per_row, uint32_t rows_per_image) {
    vx_gl_buffer_slot* bs = vx_gl_buf(c, buf);
    vx_gl_tex_slot* t = vx_gl_tex(c, tex);
    uint32_t w, h, d, layers;
    if (!bs || !t || !r || !vx_gl_resolve_region(t, r, &w, &h, &d, &layers)) return;
    const vx_gl_fmt_desc* f = &vx_gl_fmt_table[t->format];
    size_t pitch = bytes_per_row ? bytes_per_row : (size_t)w * f->bytes;
    size_t rows = rows_per_image ? rows_per_image : h;
    c->glBindBuffer(VX_GL_PIXEL_PACK_BUFFER, bs->gl_id);
    (void)vx_gl_read_box(c, t, r->mip, r->base_layer, layers, r->x, r->y, r->z, w, h, d,
                         (void*)(uintptr_t)offset, pitch / f->bytes, pitch * rows);
    c->glBindBuffer(VX_GL_PIXEL_PACK_BUFFER, 0);
}

static inline void vx_gl_copy_texture(vx_gl_ctx* c, uint32_t src, const vx_gl_region_in* sr, uint32_t dst, const vx_gl_region_in* dr) {
    vx_gl_tex_slot* s = vx_gl_tex(c, src);
    vx_gl_tex_slot* d = vx_gl_tex(c, dst);
    uint32_t w, h, dd, layers, w2, h2, d2, l2;
    if (!s || !d || !sr || !dr || !c->glCopyImageSubData || !vx_gl_resolve_region(s, sr, &w, &h, &dd, &layers)) return;
    vx_gl_region_in dr2 = *dr;
    dr2.width = w; dr2.height = h; dr2.depth = dd; dr2.layer_count = layers;
    if (!vx_gl_resolve_region(d, &dr2, &w2, &h2, &d2, &l2)) return;
    /* glCopyImageSubData addresses array layers and cube faces through z. */
    uint32_t sz = s->target == VX_GL_TEXTURE_3D ? sr->z : sr->base_layer;
    uint32_t dz = d->target == VX_GL_TEXTURE_3D ? dr->z : dr->base_layer;
    uint32_t depth = s->target == VX_GL_TEXTURE_3D ? dd : layers;
    c->glCopyImageSubData(s->gl_id, s->target, (vx_GLint)sr->mip, (vx_GLint)sr->x, (vx_GLint)sr->y, (vx_GLint)sz,
                          d->gl_id, d->target, (vx_GLint)dr->mip, (vx_GLint)dr->x, (vx_GLint)dr->y, (vx_GLint)dz,
                          (vx_GLsizei)w, (vx_GLsizei)h, (vx_GLsizei)depth);
}

static inline void vx_gl_blit_texture(vx_gl_ctx* c, uint32_t src, const vx_gl_region_in* sr, uint32_t dst, const vx_gl_region_in* dr, uint32_t filter) {
    vx_gl_tex_slot* s = vx_gl_tex(c, src);
    vx_gl_tex_slot* d = vx_gl_tex(c, dst);
    uint32_t sw, sh, sd, sl, dw, dh, dd, dl;
    if (!s || !d || !sr || !dr || !c->glBlitFramebuffer) return;
    if (vx_gl_fmt_table[s->format].block > 1 || vx_gl_fmt_table[d->format].block > 1) return;
    if (!vx_gl_resolve_region(s, sr, &sw, &sh, &sd, &sl) || !vx_gl_resolve_region(d, dr, &dw, &dh, &dd, &dl)) return;
    vx_GLenum sp = vx_gl_attach_point(s), dp = vx_gl_attach_point(d);
    vx_GLbitfield mask = sp == VX_GL_COLOR_ATTACHMENT0 ? VX_GL_COLOR_BUFFER_BIT
                       : (VX_GL_DEPTH_BUFFER_BIT | (sp == VX_GL_DEPTH_STENCIL_ATTACHMENT ? VX_GL_STENCIL_BUFFER_BIT : 0u));
    uint32_t n = sl < dl ? sl : dl;
    c->glBindFramebuffer(VX_GL_READ_FRAMEBUFFER, c->blit_fbos[0]);
    c->glBindFramebuffer(VX_GL_DRAW_FRAMEBUFFER, c->blit_fbos[1]);
    for (uint32_t i = 0; i < n; i++) {
        vx_gl_attach(c, VX_GL_READ_FRAMEBUFFER, sp, s, sr->mip, s->target == VX_GL_TEXTURE_3D ? sr->z : sr->base_layer + i);
        vx_gl_attach(c, VX_GL_DRAW_FRAMEBUFFER, dp, d, dr->mip, d->target == VX_GL_TEXTURE_3D ? dr->z : dr->base_layer + i);
        c->glBlitFramebuffer((vx_GLint)sr->x, (vx_GLint)sr->y, (vx_GLint)(sr->x + sw), (vx_GLint)(sr->y + sh),
                             (vx_GLint)dr->x, (vx_GLint)dr->y, (vx_GLint)(dr->x + dw), (vx_GLint)(dr->y + dh),
                             mask, (filter == 0 && mask == VX_GL_COLOR_BUFFER_BIT) ? VX_GL_LINEAR : VX_GL_NEAREST);
    }
    vx_gl_attach(c, VX_GL_READ_FRAMEBUFFER, sp, NULL, 0, 0);
    vx_gl_attach(c, VX_GL_DRAW_FRAMEBUFFER, dp, NULL, 0, 0);
    c->glBindFramebuffer(VX_GL_FRAMEBUFFER, 0);
}

static inline void vx_gl_generate_mipmaps(vx_gl_ctx* c, uint32_t tex) {
    vx_gl_tex_slot* t = vx_gl_tex(c, tex);
    if (!t || t->mips < 2 || !c->glGenerateMipmap || vx_gl_fmt_table[t->format].block > 1 || vx_gl_fmt_is_depth(t->format)) return;
    c->glBindTexture(t->target, t->gl_id);
    c->glGenerateMipmap(t->target);
}

/* ----- Timestamp queries ----- */

static inline uint32_t vx_gl_create_query_set(vx_gl_ctx* c, uint32_t count) {
    if (!c || count == 0 || !c->glGenQueries || !c->glQueryCounter || !c->glGetQueryObjectui64v) return 0;
    for (uint32_t i = 0; i < 64; i++) {
        if (c->query_sets[i].alive) continue;
        vx_GLuint* ids = (vx_GLuint*)calloc(count, sizeof(vx_GLuint));
        if (!ids) return 0;
        c->glGenQueries((vx_GLsizei)count, ids);
        c->query_sets[i].alive = true;
        c->query_sets[i].ids = ids;
        c->query_sets[i].count = count;
        return vx_gl_pack(i + 1, 1);
    }
    return 0;
}

static inline void vx_gl_destroy_query_set(vx_gl_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t i = (handle & 0x00FFFFFFu) - 1;
    if (i >= 64 || !c->query_sets[i].alive) return;
    c->glDeleteQueries((vx_GLsizei)c->query_sets[i].count, c->query_sets[i].ids);
    free(c->query_sets[i].ids);
    c->query_sets[i].ids = NULL;
    c->query_sets[i].alive = false;
}

static inline void vx_gl_write_timestamp(vx_gl_ctx* c, uint32_t handle, uint32_t index) {
    if (!c || handle == 0) return;
    uint32_t i = (handle & 0x00FFFFFFu) - 1;
    if (i >= 64 || !c->query_sets[i].alive || index >= c->query_sets[i].count) return;
    c->glQueryCounter(c->query_sets[i].ids[index], VX_GL_TIMESTAMP);
}

/* 0 = ok, 1 = not available yet, 2 = invalid. GL timestamps are already in nanoseconds. */
static inline uint32_t vx_gl_read_query_results(vx_gl_ctx* c, uint32_t handle, uint32_t first, uint32_t count, uint64_t* out) {
    if (!c || handle == 0 || !out) return 2;
    uint32_t i = (handle & 0x00FFFFFFu) - 1;
    if (i >= 64 || !c->query_sets[i].alive || first + count > c->query_sets[i].count) return 2;
    for (uint32_t q = 0; q < count; q++) {
        vx_GLuint id = c->query_sets[i].ids[first + q];
        vx_GLint avail = 0;
        if (c->glGetQueryObjectiv) c->glGetQueryObjectiv(id, VX_GL_QUERY_RESULT_AVAILABLE, &avail);
        if (!avail) return 1;
        c->glGetQueryObjectui64v(id, VX_GL_QUERY_RESULT, &out[q]);
    }
    return 0;
}

/* ----- Debug groups (GL 4.3 / KHR_debug) ----- */

static inline void vx_gl_push_debug_group(vx_gl_ctx* c, const char* label, size_t len) {
    if (c && c->has_debug) c->glPushDebugGroup(VX_GL_DEBUG_SOURCE_APPLICATION, 0, (vx_GLsizei)len, label ? label : "");
}

static inline void vx_gl_pop_debug_group(vx_gl_ctx* c) {
    if (c && c->has_debug) c->glPopDebugGroup();
}

static inline void vx_gl_insert_debug_marker(vx_gl_ctx* c, const char* label, size_t len) {
    if (c && c->has_debug) {
        c->glDebugMessageInsert(VX_GL_DEBUG_SOURCE_APPLICATION, VX_GL_DEBUG_TYPE_MARKER, 0,
                                VX_GL_DEBUG_SEVERITY_NOTIFICATION, (vx_GLsizei)len, label ? label : "");
    }
}

#endif /* VX_OPENGL_H */

/* vx_py_embed.h: zero-dependency dynamic CPython 3 runtime loader for `py.embed`.
 *
 * Loads `libpython3` at runtime via dlopen/LoadLibrary using only Stable ABI functions.
 * Compiles cleanly under C23 `-Wall -Wextra -pedantic -Werror`.
 */
#ifndef VX_PY_EMBED_H
#define VX_PY_EMBED_H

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
#define VX_PY_EMBED_SHARED __attribute__((selectany))
typedef HMODULE vx_py_lib_t;
static inline vx_py_lib_t vx_py_dlopen(const char* name) { return LoadLibraryA(name); }
static inline void* vx_py_dlsym(vx_py_lib_t lib, const char* sym) {
    FARPROC p = GetProcAddress(lib, sym);
    void* out = NULL;
    memcpy(&out, &p, sizeof(out));
    return out;
}
#else
#include <dlfcn.h>
#define VX_PY_EMBED_SHARED __attribute__((weak))
typedef void* vx_py_lib_t;
/* RTLD_GLOBAL is required so Python C extensions (math, json, numpy, etc.) resolve CPython symbols. */
static inline vx_py_lib_t vx_py_dlopen(const char* name) { return dlopen(name, RTLD_LAZY | RTLD_GLOBAL); }
static inline void* vx_py_dlsym(vx_py_lib_t lib, const char* sym) { return dlsym(lib, sym); }
#endif

typedef struct vx_py_obj vx_py_obj;

#define VX_PY_FILE_INPUT 257
#define VX_PY_EVAL_INPUT 258

typedef struct vx_py_api {
    bool loaded;
    vx_py_lib_t lib;
    void (*Py_InitializeEx)(int);
    int (*Py_IsInitialized)(void);
    int (*Py_FinalizeEx)(void);
    const char* (*Py_GetVersion)(void);
    vx_py_obj* (*PyRun_String)(const char*, int, vx_py_obj*, vx_py_obj*);
    vx_py_obj* (*PyImport_AddModule)(const char*);
    vx_py_obj* (*PyImport_ImportModule)(const char*);
    vx_py_obj* (*PyModule_GetDict)(vx_py_obj*);
    vx_py_obj* (*PyDict_GetItemString)(vx_py_obj*, const char*);
    int (*PyDict_SetItemString)(vx_py_obj*, const char*, vx_py_obj*);
    vx_py_obj* (*PyUnicode_FromStringAndSize)(const char*, ptrdiff_t);
    const char* (*PyUnicode_AsUTF8AndSize)(vx_py_obj*, ptrdiff_t*);
    vx_py_obj* (*PyLong_FromLongLong)(long long);
    long long (*PyLong_AsLongLong)(vx_py_obj*);
    vx_py_obj* (*PyFloat_FromDouble)(double);
    double (*PyFloat_AsDouble)(vx_py_obj*);
    vx_py_obj* (*PyBool_FromLong)(long);
    int (*PyObject_IsTrue)(vx_py_obj*);
    vx_py_obj* (*PyObject_Str)(vx_py_obj*);
    vx_py_obj* (*PyObject_GetAttrString)(vx_py_obj*, const char*);
    int (*PyList_Insert)(vx_py_obj*, ptrdiff_t, vx_py_obj*);
    void (*Py_DecRef)(vx_py_obj*);
    vx_py_obj* (*PyErr_Occurred)(void);
    void (*PyErr_Fetch)(vx_py_obj**, vx_py_obj**, vx_py_obj**);
    void (*PyErr_NormalizeException)(vx_py_obj**, vx_py_obj**, vx_py_obj**);
    void (*PyErr_Clear)(void);
    char last_error[4096];
} vx_py_api;

VX_PY_EMBED_SHARED vx_py_api vx_py_rt;

static inline void vx_py_set_err(const char* msg) {
    if (!msg) msg = "unknown Python error";
    size_t n = strlen(msg);
    if (n >= sizeof(vx_py_rt.last_error)) n = sizeof(vx_py_rt.last_error) - 1;
    memcpy(vx_py_rt.last_error, msg, n);
    vx_py_rt.last_error[n] = '\0';
}

static inline const char* vx_py_embed_last_error(void) {
    return vx_py_rt.last_error;
}

#define VX_PY_LOAD(lib, field, name) do { \
    void* _p = vx_py_dlsym((lib), (name)); \
    if (!_p) return false; \
    memcpy(&(vx_py_rt.field), &_p, sizeof(vx_py_rt.field)); \
} while (0)

static inline bool vx_py_bind_symbols(vx_py_lib_t lib) {
    VX_PY_LOAD(lib, Py_InitializeEx, "Py_InitializeEx");
    VX_PY_LOAD(lib, Py_IsInitialized, "Py_IsInitialized");
    VX_PY_LOAD(lib, Py_FinalizeEx, "Py_FinalizeEx");
    VX_PY_LOAD(lib, Py_GetVersion, "Py_GetVersion");
    VX_PY_LOAD(lib, PyRun_String, "PyRun_String");
    VX_PY_LOAD(lib, PyImport_AddModule, "PyImport_AddModule");
    VX_PY_LOAD(lib, PyImport_ImportModule, "PyImport_ImportModule");
    VX_PY_LOAD(lib, PyModule_GetDict, "PyModule_GetDict");
    VX_PY_LOAD(lib, PyDict_GetItemString, "PyDict_GetItemString");
    VX_PY_LOAD(lib, PyDict_SetItemString, "PyDict_SetItemString");
    VX_PY_LOAD(lib, PyUnicode_FromStringAndSize, "PyUnicode_FromStringAndSize");
    VX_PY_LOAD(lib, PyUnicode_AsUTF8AndSize, "PyUnicode_AsUTF8AndSize");
    VX_PY_LOAD(lib, PyLong_FromLongLong, "PyLong_FromLongLong");
    VX_PY_LOAD(lib, PyLong_AsLongLong, "PyLong_AsLongLong");
    VX_PY_LOAD(lib, PyFloat_FromDouble, "PyFloat_FromDouble");
    VX_PY_LOAD(lib, PyFloat_AsDouble, "PyFloat_AsDouble");
    VX_PY_LOAD(lib, PyBool_FromLong, "PyBool_FromLong");
    VX_PY_LOAD(lib, PyObject_IsTrue, "PyObject_IsTrue");
    VX_PY_LOAD(lib, PyObject_Str, "PyObject_Str");
    VX_PY_LOAD(lib, PyObject_GetAttrString, "PyObject_GetAttrString");
    VX_PY_LOAD(lib, PyList_Insert, "PyList_Insert");
    VX_PY_LOAD(lib, Py_DecRef, "Py_DecRef");
    VX_PY_LOAD(lib, PyErr_Occurred, "PyErr_Occurred");
    VX_PY_LOAD(lib, PyErr_Fetch, "PyErr_Fetch");
    VX_PY_LOAD(lib, PyErr_NormalizeException, "PyErr_NormalizeException");
    VX_PY_LOAD(lib, PyErr_Clear, "PyErr_Clear");
    return true;
}

#undef VX_PY_LOAD

static inline void vx_py_capture_exception(void) {
    if (!vx_py_rt.PyErr_Occurred || !vx_py_rt.PyErr_Occurred()) {
        vx_py_set_err("Python operation failed");
        return;
    }
    vx_py_obj* ptype = NULL;
    vx_py_obj* pvalue = NULL;
    vx_py_obj* ptb = NULL;
    vx_py_rt.PyErr_Fetch(&ptype, &pvalue, &ptb);
    vx_py_rt.PyErr_NormalizeException(&ptype, &pvalue, &ptb);

    char buf[4096];
    size_t pos = 0;
    if (ptype) {
        vx_py_obj* name_obj = vx_py_rt.PyObject_GetAttrString(ptype, "__name__");
        if (name_obj) {
            ptrdiff_t nlen = 0;
            const char* nstr = vx_py_rt.PyUnicode_AsUTF8AndSize(name_obj, &nlen);
            if (nstr && nlen > 0) {
                size_t copy = (size_t)nlen < sizeof(buf) - 4 ? (size_t)nlen : sizeof(buf) - 4;
                memcpy(buf + pos, nstr, copy);
                pos += copy;
            }
            vx_py_rt.Py_DecRef(name_obj);
        }
    }
    if (pvalue) {
        vx_py_obj* str_obj = vx_py_rt.PyObject_Str(pvalue);
        if (str_obj) {
            ptrdiff_t slen = 0;
            const char* sstr = vx_py_rt.PyUnicode_AsUTF8AndSize(str_obj, &slen);
            if (sstr && slen > 0) {
                if (pos > 0 && pos + 2 < sizeof(buf)) {
                    buf[pos++] = ':';
                    buf[pos++] = ' ';
                }
                size_t avail = sizeof(buf) - 1 - pos;
                size_t copy = (size_t)slen < avail ? (size_t)slen : avail;
                memcpy(buf + pos, sstr, copy);
                pos += copy;
            }
            vx_py_rt.Py_DecRef(str_obj);
        }
    }
    buf[pos] = '\0';
    if (pos == 0) {
        vx_py_set_err("Python exception");
    } else {
        vx_py_set_err(buf);
    }
    if (ptype) vx_py_rt.Py_DecRef(ptype);
    if (pvalue) vx_py_rt.Py_DecRef(pvalue);
    if (ptb) vx_py_rt.Py_DecRef(ptb);
    vx_py_rt.PyErr_Clear();
}

static inline vx_py_lib_t vx_py_try_open_lib(const char* custom_path) {
    if (custom_path && custom_path[0] != '\0') {
        return vx_py_dlopen(custom_path);
    }
    const char* env_lib = getenv("VEX_PYTHON_LIB");
    if (env_lib && env_lib[0] != '\0') {
        vx_py_lib_t lib = vx_py_dlopen(env_lib);
        if (lib) return lib;
    }
#if defined(_WIN32)
    static const char* const candidates[] = {
        "python314.dll", "python313.dll", "python312.dll", "python311.dll",
        "python310.dll", "python39.dll", "python38.dll", "python3.dll"
    };
#elif defined(__APPLE__)
    static const char* const candidates[] = {
        "libpython3.14.dylib", "libpython3.13.dylib", "libpython3.12.dylib",
        "libpython3.11.dylib", "libpython3.10.dylib", "libpython3.9.dylib",
        "libpython3.dylib",
        "/opt/homebrew/Frameworks/Python.framework/Versions/Current/Python",
        "/usr/local/Frameworks/Python.framework/Versions/Current/Python",
        "/Library/Frameworks/Python.framework/Versions/Current/Python"
    };
#else
    static const char* const candidates[] = {
        "libpython3.14.so.1.0", "libpython3.14.so",
        "libpython3.13.so.1.0", "libpython3.13.so",
        "libpython3.12.so.1.0", "libpython3.12.so",
        "libpython3.11.so.1.0", "libpython3.11.so",
        "libpython3.10.so.1.0", "libpython3.10.so",
        "libpython3.9.so.1.0", "libpython3.9.so",
        "libpython3.8.so.1.0", "libpython3.8.so",
        "libpython3.so"
    };
#endif
    size_t n = sizeof(candidates) / sizeof(candidates[0]);
    for (size_t i = 0; i < n; i++) {
        vx_py_lib_t lib = vx_py_dlopen(candidates[i]);
        if (lib) return lib;
    }
    return NULL;
}

/* Returns: 0 = ok, 1 = library not found, 2 = missing symbols / init failed. */
static inline int32_t vx_py_embed_init(const char* custom_path) {
    if (vx_py_rt.loaded) {
        if (!vx_py_rt.Py_IsInitialized()) vx_py_rt.Py_InitializeEx(0);
        return 0;
    }
    vx_py_lib_t lib = vx_py_try_open_lib(custom_path);
    if (!lib) {
        vx_py_set_err("could not locate libpython3 shared library (set VEX_PYTHON_LIB or Options.library_path)");
        return 1;
    }
    if (!vx_py_bind_symbols(lib)) {
        vx_py_set_err("loaded libpython3 is missing required CPython 3 Stable ABI symbols");
        return 2;
    }
    vx_py_rt.lib = lib;
    vx_py_rt.loaded = true;
    if (!vx_py_rt.Py_IsInitialized()) {
        vx_py_rt.Py_InitializeEx(0);
    }
    if (!vx_py_rt.Py_IsInitialized()) {
        vx_py_set_err("Py_InitializeEx failed");
        return 2;
    }
    return 0;
}

static inline const char* vx_py_embed_version(void) {
    if (!vx_py_rt.loaded || !vx_py_rt.Py_GetVersion) return "";
    const char* v = vx_py_rt.Py_GetVersion();
    return v ? v : "";
}

static inline vx_py_obj* vx_py_main_dict(void) {
    vx_py_obj* main_mod = vx_py_rt.PyImport_AddModule("__main__");
    if (!main_mod) return NULL;
    return vx_py_rt.PyModule_GetDict(main_mod);
}

static inline bool vx_py_embed_add_sys_path(const char* dir, size_t len) {
    if (!vx_py_rt.loaded) {
        vx_py_set_err("Python runtime not initialized");
        return false;
    }
    vx_py_obj* sys_mod = vx_py_rt.PyImport_ImportModule("sys");
    if (!sys_mod) {
        vx_py_capture_exception();
        return false;
    }
    vx_py_obj* path_list = vx_py_rt.PyObject_GetAttrString(sys_mod, "path");
    vx_py_rt.Py_DecRef(sys_mod);
    if (!path_list) {
        vx_py_capture_exception();
        return false;
    }
    vx_py_obj* pystr = vx_py_rt.PyUnicode_FromStringAndSize(dir, (ptrdiff_t)len);
    if (!pystr) {
        vx_py_rt.Py_DecRef(path_list);
        vx_py_capture_exception();
        return false;
    }
    int rc = vx_py_rt.PyList_Insert(path_list, 0, pystr);
    vx_py_rt.Py_DecRef(pystr);
    vx_py_rt.Py_DecRef(path_list);
    if (rc != 0) {
        vx_py_capture_exception();
        return false;
    }
    return true;
}

static inline bool vx_py_embed_exec(const char* code_cstr) {
    if (!vx_py_rt.loaded) {
        vx_py_set_err("Python runtime not initialized");
        return false;
    }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) {
        vx_py_capture_exception();
        return false;
    }
    vx_py_obj* res = vx_py_rt.PyRun_String(code_cstr, VX_PY_FILE_INPUT, d, d);
    if (!res) {
        vx_py_capture_exception();
        return false;
    }
    vx_py_rt.Py_DecRef(res);
    return true;
}

static inline bool vx_py_embed_eval_i64(const char* expr_cstr, int64_t* out) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* res = vx_py_rt.PyRun_String(expr_cstr, VX_PY_EVAL_INPUT, d, d);
    if (!res) { vx_py_capture_exception(); return false; }
    long long v = vx_py_rt.PyLong_AsLongLong(res);
    vx_py_rt.Py_DecRef(res);
    if (v == -1 && vx_py_rt.PyErr_Occurred()) {
        vx_py_capture_exception();
        return false;
    }
    *out = (int64_t)v;
    return true;
}

static inline bool vx_py_embed_eval_f64(const char* expr_cstr, double* out) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* res = vx_py_rt.PyRun_String(expr_cstr, VX_PY_EVAL_INPUT, d, d);
    if (!res) { vx_py_capture_exception(); return false; }
    double v = vx_py_rt.PyFloat_AsDouble(res);
    vx_py_rt.Py_DecRef(res);
    if (v == -1.0 && vx_py_rt.PyErr_Occurred()) {
        vx_py_capture_exception();
        return false;
    }
    *out = v;
    return true;
}

static inline bool vx_py_embed_eval_bool(const char* expr_cstr, bool* out) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* res = vx_py_rt.PyRun_String(expr_cstr, VX_PY_EVAL_INPUT, d, d);
    if (!res) { vx_py_capture_exception(); return false; }
    int t = vx_py_rt.PyObject_IsTrue(res);
    vx_py_rt.Py_DecRef(res);
    if (t < 0) {
        vx_py_capture_exception();
        return false;
    }
    *out = t != 0;
    return true;
}

/* Evaluates expr, converts result via str() if needed, returns heap-allocated UTF-8 copy (free with free()). */
static inline char* vx_py_embed_eval_str(const char* expr_cstr, size_t* out_len) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return NULL; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return NULL; }
    vx_py_obj* res = vx_py_rt.PyRun_String(expr_cstr, VX_PY_EVAL_INPUT, d, d);
    if (!res) { vx_py_capture_exception(); return NULL; }
    vx_py_obj* str_obj = vx_py_rt.PyObject_Str(res);
    vx_py_rt.Py_DecRef(res);
    if (!str_obj) { vx_py_capture_exception(); return NULL; }
    ptrdiff_t slen = 0;
    const char* s = vx_py_rt.PyUnicode_AsUTF8AndSize(str_obj, &slen);
    if (!s || slen < 0) {
        vx_py_rt.Py_DecRef(str_obj);
        vx_py_capture_exception();
        return NULL;
    }
    size_t n = (size_t)slen;
    char* copy = (char*)malloc(n + 1);
    if (!copy) {
        vx_py_rt.Py_DecRef(str_obj);
        vx_py_set_err("out of memory");
        return NULL;
    }
    if (n > 0) memcpy(copy, s, n);
    copy[n] = '\0';
    vx_py_rt.Py_DecRef(str_obj);
    *out_len = n;
    return copy;
}

static inline bool vx_py_embed_set_i64(const char* name_cstr, int64_t val) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* obj = vx_py_rt.PyLong_FromLongLong((long long)val);
    if (!obj) { vx_py_capture_exception(); return false; }
    int rc = vx_py_rt.PyDict_SetItemString(d, name_cstr, obj);
    vx_py_rt.Py_DecRef(obj);
    if (rc != 0) { vx_py_capture_exception(); return false; }
    return true;
}

static inline bool vx_py_embed_set_f64(const char* name_cstr, double val) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* obj = vx_py_rt.PyFloat_FromDouble(val);
    if (!obj) { vx_py_capture_exception(); return false; }
    int rc = vx_py_rt.PyDict_SetItemString(d, name_cstr, obj);
    vx_py_rt.Py_DecRef(obj);
    if (rc != 0) { vx_py_capture_exception(); return false; }
    return true;
}

static inline bool vx_py_embed_set_bool(const char* name_cstr, bool val) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* obj = vx_py_rt.PyBool_FromLong(val ? 1 : 0);
    if (!obj) { vx_py_capture_exception(); return false; }
    int rc = vx_py_rt.PyDict_SetItemString(d, name_cstr, obj);
    vx_py_rt.Py_DecRef(obj);
    if (rc != 0) { vx_py_capture_exception(); return false; }
    return true;
}

static inline bool vx_py_embed_set_str(const char* name_cstr, const char* ptr, size_t len) {
    if (!vx_py_rt.loaded) { vx_py_set_err("Python runtime not initialized"); return false; }
    vx_py_obj* d = vx_py_main_dict();
    if (!d) { vx_py_capture_exception(); return false; }
    vx_py_obj* obj = vx_py_rt.PyUnicode_FromStringAndSize(ptr, (ptrdiff_t)len);
    if (!obj) { vx_py_capture_exception(); return false; }
    int rc = vx_py_rt.PyDict_SetItemString(d, name_cstr, obj);
    vx_py_rt.Py_DecRef(obj);
    if (rc != 0) { vx_py_capture_exception(); return false; }
    return true;
}

static inline void vx_py_embed_free_cstr(char* p) {
    free(p);
}

#endif

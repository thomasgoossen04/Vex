#ifndef VX_UI_HOT_RELOAD_H
#define VX_UI_HOT_RELOAD_H

#if !defined(_WIN32)
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <process.h>
#else
#include <dirent.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#endif

static inline uint64_t vx_hr_mix(uint64_t h, uint64_t v) {
    h ^= v + 0x9e3779b97f4a7c15ULL + (h << 6) + (h >> 2);
    return h;
}

static inline int vx_hr_ends_with_vx(const char* name) {
    size_t n = strlen(name);
    return n > 3 && name[n - 3] == '.' && name[n - 2] == 'v' && name[n - 1] == 'x';
}

#if defined(_WIN32)
static inline void vx_hr_scan_dir(const char* dir, uint64_t* h) {
    char pat[1024];
    snprintf(pat, sizeof(pat), "%s\\*", dir);
    WIN32_FIND_DATAA fd;
    HANDLE it = FindFirstFileA(pat, &fd);
    if (it == INVALID_HANDLE_VALUE) return;
    do {
        if (strcmp(fd.cFileName, ".") == 0 || strcmp(fd.cFileName, "..") == 0) continue;
        char sub[1024];
        snprintf(sub, sizeof(sub), "%s\\%s", dir, fd.cFileName);
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
            vx_hr_scan_dir(sub, h);
        } else if (vx_hr_ends_with_vx(fd.cFileName)) {
            uint64_t mtime = ((uint64_t)fd.ftLastWriteTime.dwHighDateTime << 32) |
                             (uint64_t)fd.ftLastWriteTime.dwLowDateTime;
            uint64_t fsz = ((uint64_t)fd.nFileSizeHigh << 32) | (uint64_t)fd.nFileSizeLow;
            *h = vx_hr_mix(*h, mtime);
            *h = vx_hr_mix(*h, fsz);
        }
    } while (FindNextFileA(it, &fd));
    FindClose(it);
}

static inline uint64_t vx_hr_scan_fingerprint(const char* project_dir) {
    uint64_t h = 0xcbf29ce484222325ULL;
    if (!project_dir) return h;
    char src_dir[1024];
    snprintf(src_dir, sizeof(src_dir), "%s\\src", project_dir);
    vx_hr_scan_dir(src_dir, &h);
    return h;
}
#else
static inline void vx_hr_hash_stat(const char* path, uint64_t* h) {
    struct stat st;
    if (stat(path, &st) == 0) {
        *h = vx_hr_mix(*h, (uint64_t)st.st_mtime);
#if defined(__APPLE__)
        *h = vx_hr_mix(*h, (uint64_t)st.st_mtimespec.tv_nsec);
#else
        *h = vx_hr_mix(*h, (uint64_t)st.st_mtim.tv_nsec);
#endif
        *h = vx_hr_mix(*h, (uint64_t)st.st_size);
    }
}

static inline void vx_hr_scan_dir(const char* dir, uint64_t* h) {
    DIR* d = opendir(dir);
    if (!d) return;
    struct dirent* ent;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        char sub[1024];
        snprintf(sub, sizeof(sub), "%s/%s", dir, ent->d_name);
        struct stat st;
        if (stat(sub, &st) != 0) continue;
        if (S_ISDIR(st.st_mode)) {
            vx_hr_scan_dir(sub, h);
        } else if (vx_hr_ends_with_vx(ent->d_name)) {
            vx_hr_hash_stat(sub, h);
        }
    }
    closedir(d);
}

static inline uint64_t vx_hr_scan_fingerprint(const char* project_dir) {
    uint64_t h = 0xcbf29ce484222325ULL;
    if (!project_dir) return h;
    char toml_path[1024];
    snprintf(toml_path, sizeof(toml_path), "%s/vmm.toml", project_dir);
    vx_hr_hash_stat(toml_path, &h);
    char src_dir[1024];
    snprintf(src_dir, sizeof(src_dir), "%s/src", project_dir);
    vx_hr_scan_dir(src_dir, &h);
    return h;
}
#endif

/* Strip ANSI CSI escape codes (`\x1b[...m`) while copying into `out`. */
static inline size_t vx_hr_strip_ansi(const uint8_t* src, size_t src_len, uint8_t* out, size_t cap) {
    size_t w = 0;
    size_t i = 0;
    while (i < src_len && w < cap) {
        if (src[i] == 0x1b && i + 1 < src_len && src[i + 1] == '[') {
            i += 2;
            while (i < src_len && !(src[i] >= 0x40 && src[i] <= 0x7e)) {
                i++;
            }
            if (i < src_len) i++;
            continue;
        }
        if (src[i] == '\r') {
            i++;
            continue;
        }
        out[w++] = src[i++];
    }
    return w;
}

/* Run `<vmm_bin> build -q` inside `project_dir`. Returns 1 on success, 0 on compile failure. */
static inline int32_t vx_hr_run_build(
    const char* vmm_bin,
    const char* project_dir,
    uint8_t* err_out,
    size_t err_cap,
    size_t* out_len
) {
    if (out_len) *out_len = 0;
    if (!vmm_bin || !project_dir) return 0;

    char cmd[2048];
#if defined(_WIN32)
    snprintf(cmd, sizeof(cmd), "cd /d \"%s\" && \"%s\" build -q 2>&1", project_dir, vmm_bin);
    FILE* f = _popen(cmd, "r");
#else
    snprintf(cmd, sizeof(cmd), "cd \"%s\" && \"%s\" build -q 2>&1", project_dir, vmm_bin);
    FILE* f = popen(cmd, "r");
#endif
    if (!f) return 0;

    uint8_t raw[16384];
    size_t total = 0;
    while (total < sizeof(raw)) {
        size_t n = fread(raw + total, 1, sizeof(raw) - total, f);
        if (n == 0) break;
        total += n;
    }

#if defined(_WIN32)
    int rc = _pclose(f);
    int ok = (rc == 0);
#else
    int status = pclose(f);
    int ok = (WIFEXITED(status) && WEXITSTATUS(status) == 0);
#endif
    if (!ok && err_out && err_cap > 0) {
        size_t cleaned = vx_hr_strip_ansi(raw, total, err_out, err_cap);
        if (out_len) *out_len = cleaned;
    }
    return ok ? 1 : 0;
}

/* Replace the current process with `exe_path`, passing `extra_args` (space-delimited or NULL). */
static inline void vx_hr_reexec(const char* exe_path, const char* arg1, const char* arg2) {
    if (!exe_path || exe_path[0] == '\0') return;
    char* argv[4];
    int idx = 0;
    argv[idx++] = (char*)(uintptr_t)exe_path;
    if (arg1 && arg1[0] != '\0') argv[idx++] = (char*)(uintptr_t)arg1;
    if (arg2 && arg2[0] != '\0') argv[idx++] = (char*)(uintptr_t)arg2;
    argv[idx] = NULL;
#if defined(_WIN32)
    _spawnv(_P_NOWAIT, exe_path, (const char* const*)argv);
    _exit(0);
#else
    execv(exe_path, argv);
#endif
}

#endif

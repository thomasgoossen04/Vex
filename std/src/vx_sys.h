#ifndef VX_SYS_H
#define VX_SYS_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#if !defined(_WIN32) && !defined(_DEFAULT_SOURCE)
#define _DEFAULT_SOURCE
#endif
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif
#if defined(_WIN32) && !defined(_CRT_RAND_S)
#define _CRT_RAND_S
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <time.h>
#include <math.h>
#include <sys/types.h>
#include <sys/stat.h>
#include <dirent.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <shellapi.h>
#include <io.h>
#include <fcntl.h>
#include <direct.h>
#else
#include <unistd.h>
#include <fcntl.h>
#include <sys/file.h>
#if !defined(__wasm__)
#include <pwd.h>
#endif
#endif
#if defined(__linux__)
#include <sys/random.h>
#endif

extern int vx_argc;
extern char** vx_argv;

static inline int vx_sys_errno(void) {
    return errno;
}

static inline void vx_sys_set_errno(int e) {
    errno = e;
}

static inline int vx_sys_argc(void) {
    return vx_argc;
}

static inline const char* vx_sys_argv(int i) {
    if (i < 0 || i >= vx_argc || vx_argv == nullptr) return nullptr;
    return vx_argv[i];
}

// ----- errno constants -----

static inline int vx_err_enoent(void) { return ENOENT; }
static inline int vx_err_eacces(void) { return EACCES; }
static inline int vx_err_eperm(void) { return EPERM; }
static inline int vx_err_eexist(void) { return EEXIST; }
static inline int vx_err_eisdir(void) { return EISDIR; }
static inline int vx_err_enotdir(void) { return ENOTDIR; }
static inline int vx_err_enotempty(void) { return ENOTEMPTY; }
static inline int vx_err_einval(void) { return EINVAL; }
static inline int vx_err_enospc(void) { return ENOSPC; }
static inline int vx_err_enametoolong(void) { return ENAMETOOLONG; }
static inline int vx_err_eintr(void) { return EINTR; }
static inline int vx_err_erange(void) { return ERANGE; }
static inline int vx_err_enosys(void) { return ENOSYS; }
static inline int vx_err_econnrefused(void) { return ECONNREFUSED; }
static inline int vx_err_econnreset(void) { return ECONNRESET; }
static inline int vx_err_econnaborted(void) { return ECONNABORTED; }
static inline int vx_err_enotconn(void) { return ENOTCONN; }
static inline int vx_err_eaddrinuse(void) { return EADDRINUSE; }
static inline int vx_err_eaddrnotavail(void) { return EADDRNOTAVAIL; }
static inline int vx_err_epipe(void) { return EPIPE; }
static inline int vx_err_etimedout(void) { return ETIMEDOUT; }
static inline int vx_err_ehostunreach(void) { return EHOSTUNREACH; }
static inline int vx_err_enetunreach(void) { return ENETUNREACH; }
static inline bool vx_err_is_wouldblock(int e) {
#if EAGAIN != EWOULDBLOCK
    if (e == EWOULDBLOCK) return true;
#endif
    return e == EAGAIN || e == EINPROGRESS;
}
static inline int vx_err_enotsup(void) {
#ifdef ENOTSUP
    return ENOTSUP;
#else
    return ENOSYS;
#endif
}

// ----- float helpers -----

static inline uint32_t vx_f32_to_bits(float f) {
    uint32_t u = 0;
    memcpy(&u, &f, sizeof(u));
    return u;
}

static inline float vx_f32_from_bits(uint32_t u) {
    float f = 0.0f;
    memcpy(&f, &u, sizeof(f));
    return f;
}

static inline uint64_t vx_f64_to_bits(double d) {
    uint64_t u = 0;
    memcpy(&u, &d, sizeof(u));
    return u;
}

static inline double vx_f64_from_bits(uint64_t u) {
    double d = 0.0;
    memcpy(&d, &u, sizeof(d));
    return d;
}

static inline bool vx_isnan_f32(float x) { return isnan(x) != 0; }
static inline bool vx_isnan_f64(double x) { return isnan(x) != 0; }
static inline bool vx_isfinite_f32(float x) { return isfinite(x) != 0; }
static inline bool vx_isfinite_f64(double x) { return isfinite(x) != 0; }
static inline bool vx_isinf_f32(float x) { return isinf(x) != 0; }
static inline bool vx_isinf_f64(double x) { return isinf(x) != 0; }

// Format a double using style ('g', 'f', 'e') and precision (< 0 for default %g).
static inline int vx_fmt_f64(char* buf, size_t cap, double val, int style, int prec, bool plus) {
    if (style == 'f') {
        int p = prec >= 0 ? prec : 6;
        return plus ? snprintf(buf, cap, "%+.*f", p, val) : snprintf(buf, cap, "%.*f", p, val);
    } else if (style == 'e') {
        int p = prec >= 0 ? prec : 6;
        return plus ? snprintf(buf, cap, "%+.*e", p, val) : snprintf(buf, cap, "%.*e", p, val);
    } else if (prec >= 0) {
        int p = prec > 0 ? prec : 1;
        return plus ? snprintf(buf, cap, "%+.*g", p, val) : snprintf(buf, cap, "%.*g", p, val);
    } else {
        return plus ? snprintf(buf, cap, "%+.17g", val) : snprintf(buf, cap, "%.17g", val);
    }
}

static inline bool vx_parse_f64(const char* str, double* out) {
    if (str == nullptr || *str == '\0') return false;
    errno = 0;
    char* end = nullptr;
    double val = strtod(str, &end);
    if (end == str || end == nullptr || *end != '\0') return false;
    if (errno == ERANGE) return false;
    *out = val;
    return true;
}

// ----- stdio streams & file helpers -----

static inline FILE* vx_stdin(void) { return stdin; }
static inline FILE* vx_stdout(void) { return stdout; }
static inline FILE* vx_stderr(void) { return stderr; }

static inline void vx_set_binary_stdio(void) {
#if defined(_WIN32)
    (void)_setmode(_fileno(stdin), _O_BINARY);
    (void)_setmode(_fileno(stdout), _O_BINARY);
#endif
}

static inline int vx_seek_set(void) { return SEEK_SET; }
static inline int vx_seek_cur(void) { return SEEK_CUR; }
static inline int vx_seek_end(void) { return SEEK_END; }

static inline int vx_fseek64(FILE* f, int64_t off, int whence) {
#if defined(_WIN32)
    return _fseeki64(f, off, whence);
#else
    return fseeko(f, (off_t)off, whence);
#endif
}

static inline int64_t vx_ftell64(FILE* f) {
#if defined(_WIN32)
    return (int64_t)_ftelli64(f);
#else
    return (int64_t)ftello(f);
#endif
}

static inline bool vx_isatty(int fd) {
#if defined(_WIN32)
    return _isatty(fd) != 0;
#else
    return isatty(fd) != 0;
#endif
}

// ----- time -----

static inline int64_t vx_monotonic_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) return 0;
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}

static inline int64_t vx_unix_ns(void) {
    struct timespec ts;
#if defined(TIME_UTC) && !defined(__APPLE__)
    if (timespec_get(&ts, TIME_UTC) == TIME_UTC) {
        return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
    }
#endif
    if (clock_gettime(CLOCK_REALTIME, &ts) == 0) {
        return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
    }
    return (int64_t)time(nullptr) * 1000000000LL;
}

static inline void vx_sleep_ns(int64_t ns) {
    if (ns <= 0) return;
    struct timespec req;
    req.tv_sec = (time_t)(ns / 1000000000LL);
    req.tv_nsec = (long)(ns % 1000000000LL);
    struct timespec rem;
    for (int tries = 0; tries < 1024; tries++) {
        if (nanosleep(&req, &rem) == 0) break;
        if (errno != EINTR) break;
        req = rem;
    }
}

static inline bool vx_gmtime_utc(int64_t unix_secs, int32_t* year, int32_t* month, int32_t* day, int32_t* hour, int32_t* minute, int32_t* second) {
    time_t t = (time_t)unix_secs;
    struct tm tm_val;
#if defined(_WIN32)
    if (gmtime_s(&tm_val, &t) != 0) return false;
#else
    if (gmtime_r(&t, &tm_val) == nullptr) return false;
#endif
    *year = (int32_t)tm_val.tm_year + 1900;
    *month = (int32_t)tm_val.tm_mon + 1;
    *day = (int32_t)tm_val.tm_mday;
    *hour = (int32_t)tm_val.tm_hour;
    *minute = (int32_t)tm_val.tm_min;
    *second = (int32_t)tm_val.tm_sec;
    return true;
}

// ----- random seed -----

static inline uint64_t vx_os_seed(void) {
    uint64_t seed = 0;
#if defined(_WIN32)
    unsigned int hi = 0, lo = 0;
    if (rand_s(&hi) == 0 && rand_s(&lo) == 0) {
        return ((uint64_t)hi << 32) | (uint64_t)lo;
    }
#elif defined(__APPLE__)
    arc4random_buf(&seed, sizeof(seed));
    if (seed != 0) return seed;
#else
    FILE* urand = fopen("/dev/urandom", "rb");
    if (urand != nullptr) {
        size_t n = fread(&seed, 1, sizeof(seed), urand);
        fclose(urand);
        if (n == sizeof(seed) && seed != 0) return seed;
    }
#endif
    static uint64_t counter = 0x9e3779b97f4a7c15ULL;
    counter += 0x9e3779b97f4a7c15ULL;
    uint64_t t = (uint64_t)vx_monotonic_ns() ^ (uint64_t)vx_unix_ns();
    uint64_t addr = (uint64_t)(uintptr_t)&seed;
    uint64_t z = t ^ (addr << 13) ^ counter;
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

// Fills `buf` with `n` cryptographically secure random bytes from the OS. Returns false on failure.
static inline bool vx_os_random(void* buf, size_t n) {
    unsigned char* p = (unsigned char*)buf;
#if defined(_WIN32)
    while (n > 0) {
        unsigned int r = 0;
        if (rand_s(&r) != 0) return false;
        size_t k = n < sizeof(r) ? n : sizeof(r);
        memcpy(p, &r, k);
        p += k;
        n -= k;
    }
    return true;
#elif defined(__APPLE__)
    arc4random_buf(p, n);
    return true;
#else
#if defined(__linux__)
    while (n > 0) {
        ssize_t r = getrandom(p, n, 0);
        if (r < 0) {
            if (errno == EINTR) continue;
            break;
        }
        p += (size_t)r;
        n -= (size_t)r;
    }
    if (n == 0) return true;
#endif
    FILE* urand = fopen("/dev/urandom", "rb");
    if (urand == nullptr) return false;
    size_t got = fread(p, 1, n, urand);
    fclose(urand);
    return got == n;
#endif
}

// Zeroes `n` bytes at `p` through a volatile pointer so the stores cannot be elided.
static inline void vx_secure_zero(void* p, size_t n) {
    volatile unsigned char* v = (volatile unsigned char*)p;
    for (size_t i = 0; i < n; i++) v[i] = 0;
}

// ----- filesystem -----

// File kind: 1 = file, 2 = directory, 3 = symlink, 0 = other
static inline int vx_stat_path(const char* path, uint64_t* out_size, int32_t* out_kind, int64_t* out_mtime_ns) {
#if defined(_WIN32)
    struct _stat64 st;
    if (_stat64(path, &st) != 0) return -1;
    *out_size = (uint64_t)st.st_size;
    if ((st.st_mode & _S_IFDIR) != 0) *out_kind = 2;
    else if ((st.st_mode & _S_IFREG) != 0) *out_kind = 1;
    else *out_kind = 0;
    *out_mtime_ns = (int64_t)st.st_mtime * 1000000000LL;
    return 0;
#else
    struct stat st;
    if (stat(path, &st) != 0) return -1;
    *out_size = (uint64_t)st.st_size;
    if (S_ISDIR(st.st_mode)) *out_kind = 2;
    else if (S_ISREG(st.st_mode)) *out_kind = 1;
#ifdef S_ISLNK
    else if (S_ISLNK(st.st_mode)) *out_kind = 3;
#endif
    else *out_kind = 0;
#if defined(__APPLE__)
    *out_mtime_ns = (int64_t)st.st_mtimespec.tv_sec * 1000000000LL + (int64_t)st.st_mtimespec.tv_nsec;
#else
    *out_mtime_ns = (int64_t)st.st_mtim.tv_sec * 1000000000LL + (int64_t)st.st_mtim.tv_nsec;
#endif
    return 0;
#endif
}

static inline int vx_mkdir_single(const char* path) {
#if defined(_WIN32)
    return _mkdir(path);
#else
    return mkdir(path, 0777);
#endif
}

static inline int vx_rmdir_path(const char* path) {
#if defined(_WIN32)
    return _rmdir(path);
#else
    return rmdir(path);
#endif
}

static inline int vx_unlink_path(const char* path) {
#if defined(_WIN32)
    return _unlink(path);
#else
    return unlink(path);
#endif
}

static inline char* vx_getcwd_buf(char* buf, size_t size) {
#if defined(_WIN32)
    return _getcwd(buf, (int)size);
#else
    return getcwd(buf, size);
#endif
}

static inline int vx_chdir_path(const char* path) {
#if defined(_WIN32)
    return _chdir(path);
#else
    return chdir(path);
#endif
}

// Directory iteration
static inline void* vx_opendir(const char* path) {
    return (void*)opendir(path);
}

static inline const char* vx_readdir_name(void* dirp, bool* out_err) {
    if (dirp == nullptr) {
        *out_err = true;
        return nullptr;
    }
    errno = 0;
    struct dirent* ent = readdir((DIR*)dirp);
    if (ent == nullptr) {
        *out_err = (errno != 0);
        return nullptr;
    }
    *out_err = false;
    return ent->d_name;
}

static inline int vx_closedir(void* dirp) {
    if (dirp == nullptr) return 0;
    return closedir((DIR*)dirp);
}

// Renames `from` to `to`, replacing `to` when it exists (POSIX `rename`; on Windows `MoveFileExA` with
// MOVEFILE_REPLACE_EXISTING, since the CRT `rename` refuses an existing target). Atomic on one volume.
static inline int vx_rename_replace(const char* from, const char* to) {
#if defined(_WIN32)
    if (MoveFileExA(from, to, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) return 0;
    DWORD e = GetLastError();
    if (e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND) errno = ENOENT;
    else if (e == ERROR_ACCESS_DENIED || e == ERROR_SHARING_VIOLATION) errno = EACCES;
    else if (e == ERROR_NOT_SAME_DEVICE) errno = EXDEV;
    else errno = EIO;
    return -1;
#else
    return rename(from, to);
#endif
}

// Asks the OS to make a directory's entries (a completed rename) durable. No-op on Windows, where
// MOVEFILE_WRITE_THROUGH already covers it.
static inline int vx_sync_dir(const char* path) {
#if defined(_WIN32)
    (void)path;
    return 0;
#else
    int fd = open(path, O_RDONLY);
    if (fd < 0) return -1;
    int rc = fsync(fd);
    // Some filesystems refuse fsync on directories; the rename is then as durable as it gets.
    if (rc != 0 && (errno == EINVAL || errno == EBADF || errno == ENOTSUP)) rc = 0;
    close(fd);
    return rc;
#endif
}

// Reads the permission bits of `path` into `*out_mode` (0 and success on Windows, which has none).
static inline int vx_get_mode(const char* path, uint32_t* out_mode) {
#if defined(_WIN32)
    (void)path;
    *out_mode = 0;
    return 0;
#else
    struct stat st;
    if (stat(path, &st) != 0) return -1;
    *out_mode = (uint32_t)(st.st_mode & 07777);
    return 0;
#endif
}

// Sets the permission bits of `path` (`chmod`). No-op on Windows.
static inline int vx_set_mode(const char* path, uint32_t mode) {
#if defined(_WIN32)
    (void)path;
    (void)mode;
    return 0;
#else
    return chmod(path, (mode_t)(mode & 07777));
#endif
}

// Writes the absolute path of the running executable into `buf` (NUL-terminated) and returns its
// length, or -1 (errno set; ENOSYS where the platform has no way to ask, ERANGE when `cap` is too small).
static inline int64_t vx_current_exe(char* buf, size_t cap) {
    if (cap < 2) { errno = ERANGE; return -1; }
#if defined(_WIN32)
    DWORD n = GetModuleFileNameA(nullptr, buf, (DWORD)cap);
    if (n == 0) { errno = EIO; return -1; }
    if (n >= (DWORD)cap) { errno = ERANGE; return -1; }
    return (int64_t)n;
#elif defined(__linux__)
    ssize_t n = readlink("/proc/self/exe", buf, cap - 1);
    if (n < 0) return -1;
    if ((size_t)n >= cap - 1) { errno = ERANGE; return -1; }
    buf[n] = 0;
    return (int64_t)n;
#elif defined(__APPLE__)
    extern int _NSGetExecutablePath(char* buf, uint32_t* bufsize);
    char raw[4096];
    uint32_t sz = (uint32_t)sizeof(raw);
    if (_NSGetExecutablePath(raw, &sz) != 0) { errno = ERANGE; return -1; }
    char resolved[4096];
    if (realpath(raw, resolved) == nullptr) return -1;
    size_t n = strlen(resolved);
    if (n >= cap) { errno = ERANGE; return -1; }
    memcpy(buf, resolved, n + 1);
    return (int64_t)n;
#else
    (void)buf;
    errno = ENOSYS;
    return -1;
#endif
}

// ----- durable file operations -----

// Flushes stdio buffers and asks the OS to write the file's data and metadata to stable storage.
static inline int vx_file_sync(FILE* f) {
    if (fflush(f) != 0) return -1;
#if defined(_WIN32)
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    if (h == INVALID_HANDLE_VALUE) { errno = EBADF; return -1; }
    if (!FlushFileBuffers(h)) { errno = EIO; return -1; }
    return 0;
#else
    return fsync(fileno(f));
#endif
}

// Sets the file's length to `len` bytes (extending with zeros or discarding the tail).
static inline int vx_file_truncate(FILE* f, int64_t len) {
    if (len < 0) { errno = EINVAL; return -1; }
    if (fflush(f) != 0) return -1;
#if defined(_WIN32)
    errno_t e = _chsize_s(_fileno(f), (long long)len);
    if (e != 0) { errno = e; return -1; }
    return 0;
#else
    return ftruncate(fileno(f), (off_t)len);
#endif
}

// Advisory whole-file lock. kind: 0 = unlock, 1 = shared, 2 = exclusive. Returns 0 on success,
// 1 when `nonblocking` and the lock is held elsewhere, -1 on error (errno set).
static inline int vx_file_lock(FILE* f, int kind, bool nonblocking) {
#if defined(_WIN32)
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    if (h == INVALID_HANDLE_VALUE) { errno = EBADF; return -1; }
    OVERLAPPED ov;
    memset(&ov, 0, sizeof(ov));
    if (kind == 0) {
        if (UnlockFileEx(h, 0, MAXDWORD, MAXDWORD, &ov)) return 0;
        errno = EINVAL;
        return -1;
    }
    DWORD flags = (kind == 2 ? LOCKFILE_EXCLUSIVE_LOCK : 0) | (nonblocking ? LOCKFILE_FAIL_IMMEDIATELY : 0);
    if (LockFileEx(h, flags, 0, MAXDWORD, MAXDWORD, &ov)) return 0;
    if (GetLastError() == ERROR_LOCK_VIOLATION) return 1;
    errno = EIO;
    return -1;
#else
    int op = kind == 0 ? LOCK_UN : (kind == 1 ? LOCK_SH : LOCK_EX);
    if (nonblocking) op |= LOCK_NB;
    for (int tries = 0; tries < 1024; tries++) {
        if (flock(fileno(f), op) == 0) return 0;
        if (errno == EWOULDBLOCK) return 1;
        if (errno != EINTR) return -1;
    }
    return -1;
#endif
}

// ----- positional file I/O (std.kv) -----

// Reads up to `n` bytes at byte offset `off` without moving the stdio cursor. Returns the number of
// bytes read (short only at end of file) or -1 with errno set. Never mixed with fread/fwrite on `f`.
static inline int64_t vx_file_pread(FILE* f, void* buf, size_t n, int64_t off) {
    uint8_t* p = (uint8_t*)buf;
    size_t done = 0;
#if defined(_WIN32)
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    if (h == INVALID_HANDLE_VALUE) { errno = EBADF; return -1; }
    while (done < n) {
        OVERLAPPED ov;
        memset(&ov, 0, sizeof(ov));
        uint64_t at = (uint64_t)off + done;
        ov.Offset = (DWORD)(at & 0xffffffffu);
        ov.OffsetHigh = (DWORD)(at >> 32);
        DWORD want = (n - done) > 0x40000000u ? 0x40000000u : (DWORD)(n - done);
        DWORD got = 0;
        if (!ReadFile(h, p + done, want, &got, &ov)) {
            if (GetLastError() == ERROR_HANDLE_EOF) break;
            errno = EIO;
            return -1;
        }
        if (got == 0) break;
        done += got;
    }
#else
    int fd = fileno(f);
    for (int tries = 0; done < n && tries < 1 << 20; tries++) {
        ssize_t r = pread(fd, p + done, n - done, (off_t)(off + (int64_t)done));
        if (r < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        if (r == 0) break;
        done += (size_t)r;
    }
#endif
    return (int64_t)done;
}

// Writes all `n` bytes at byte offset `off` (extending the file as needed). Returns 0 or -1 with errno set.
static inline int vx_file_pwrite(FILE* f, const void* buf, size_t n, int64_t off) {
    const uint8_t* p = (const uint8_t*)buf;
    size_t done = 0;
#if defined(_WIN32)
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    if (h == INVALID_HANDLE_VALUE) { errno = EBADF; return -1; }
    while (done < n) {
        OVERLAPPED ov;
        memset(&ov, 0, sizeof(ov));
        uint64_t at = (uint64_t)off + done;
        ov.Offset = (DWORD)(at & 0xffffffffu);
        ov.OffsetHigh = (DWORD)(at >> 32);
        DWORD want = (n - done) > 0x40000000u ? 0x40000000u : (DWORD)(n - done);
        DWORD put = 0;
        if (!WriteFile(h, p + done, want, &put, &ov) || put == 0) { errno = EIO; return -1; }
        done += put;
    }
#else
    int fd = fileno(f);
    for (int tries = 0; done < n && tries < 1 << 20; tries++) {
        ssize_t r = pwrite(fd, p + done, n - done, (off_t)(off + (int64_t)done));
        if (r < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        done += (size_t)r;
    }
    if (done < n) { errno = EIO; return -1; }
#endif
    return 0;
}

// Fsyncs without flushing stdio buffers (nothing is buffered: std.kv only uses pread/pwrite).
static inline int vx_file_fsync_only(FILE* f) {
#if defined(_WIN32)
    HANDLE h = (HANDLE)_get_osfhandle(_fileno(f));
    if (h == INVALID_HANDLE_VALUE) { errno = EBADF; return -1; }
    if (!FlushFileBuffers(h)) { errno = EIO; return -1; }
    return 0;
#elif defined(__APPLE__)
    // fsync on macOS does not flush the drive cache; F_FULLFSYNC does.
    if (fcntl(fileno(f), F_FULLFSYNC) == 0) return 0;
    return fsync(fileno(f));
#else
    return fsync(fileno(f));
#endif
}

// ----- os / env -----

static inline int vx_setenv_var(const char* name, const char* value) {
#if defined(_WIN32)
    return _putenv_s(name, value);
#else
    return setenv(name, value, 1);
#endif
}

static inline int vx_unsetenv_var(const char* name) {
#if defined(_WIN32)
    return _putenv_s(name, "");
#else
    return unsetenv(name);
#endif
}

static inline size_t vx_cpu_count(void) {
#if defined(_WIN32)
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    return si.dwNumberOfProcessors > 0 ? (size_t)si.dwNumberOfProcessors : 1;
#elif defined(_SC_NPROCESSORS_ONLN)
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (size_t)n : 1;
#else
    return 1;
#endif
}

// Reads a trimmed text file into `buf` (NUL-terminated) and returns its length, or -1 on error.
#if defined(__linux__)
static inline int64_t vx_read_trimmed_file(const char* path, char* buf, size_t cap) {
    FILE* f = fopen(path, "rb");
    if (f == nullptr) return -1;
    size_t n = fread(buf, 1, cap - 1, f);
    fclose(f);
    size_t lo = 0;
    while (lo < n && (buf[lo] == ' ' || buf[lo] == '\t' || buf[lo] == '\r' || buf[lo] == '\n')) lo++;
    while (n > lo && (buf[n - 1] == ' ' || buf[n - 1] == '\t' || buf[n - 1] == '\r' || buf[n - 1] == '\n')) n--;
    size_t len = n - lo;
    if (len == 0) { errno = ENOENT; return -1; }
    if (lo > 0) memmove(buf, buf + lo, len);
    buf[len] = 0;
    return (int64_t)len;
}
#endif

// Writes a stable per-machine identifier into `buf` (NUL-terminated) and returns its length,
// or -1 with errno set (ENOSYS on unsupported platforms, ERANGE if `cap` is too small).
static inline int64_t vx_machine_id(char* buf, size_t cap) {
    if (cap < 2) { errno = ERANGE; return -1; }
#if defined(__linux__)
    int64_t n = vx_read_trimmed_file("/etc/machine-id", buf, cap);
    if (n > 0) return n;
    n = vx_read_trimmed_file("/var/lib/dbus/machine-id", buf, cap);
    if (n > 0) return n;
    errno = ENOENT;
    return -1;
#elif defined(__APPLE__)
    if (cap < 37) { errno = ERANGE; return -1; }
    unsigned char uuid[16];
    struct timespec wait = {0, 0};
    if (gethostuuid(uuid, &wait) != 0) return -1;
    int n = snprintf(
        buf, cap,
        "%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x",
        uuid[0], uuid[1], uuid[2], uuid[3], uuid[4], uuid[5], uuid[6], uuid[7],
        uuid[8], uuid[9], uuid[10], uuid[11], uuid[12], uuid[13], uuid[14], uuid[15]
    );
    if (n < 0 || (size_t)n >= cap) { errno = ERANGE; return -1; }
    return (int64_t)n;
#elif defined(_WIN32)
    typedef LONG (WINAPI *vx_reg_open_fn)(HKEY, LPCSTR, DWORD, REGSAM, PHKEY);
    typedef LONG (WINAPI *vx_reg_query_fn)(HKEY, LPCSTR, LPDWORD, LPDWORD, LPBYTE, LPDWORD);
    typedef LONG (WINAPI *vx_reg_close_fn)(HKEY);
    HMODULE adv = LoadLibraryA("advapi32.dll");
    if (adv == nullptr) { errno = ENOSYS; return -1; }
    vx_reg_open_fn p_open = (vx_reg_open_fn)(void*)GetProcAddress(adv, "RegOpenKeyExA");
    vx_reg_query_fn p_query = (vx_reg_query_fn)(void*)GetProcAddress(adv, "RegQueryValueExA");
    vx_reg_close_fn p_close = (vx_reg_close_fn)(void*)GetProcAddress(adv, "RegCloseKey");
    if (p_open == nullptr || p_query == nullptr || p_close == nullptr) {
        FreeLibrary(adv);
        errno = ENOSYS;
        return -1;
    }
    HKEY hkey = nullptr;
    LONG rc = p_open(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Cryptography", 0, KEY_READ | 0x0100, &hkey);
    if (rc != ERROR_SUCCESS) {
        rc = p_open(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Cryptography", 0, KEY_READ, &hkey);
    }
    if (rc != ERROR_SUCCESS) {
        FreeLibrary(adv);
        errno = ENOENT;
        return -1;
    }
    DWORD type = 0;
    DWORD sz = (DWORD)cap;
    rc = p_query(hkey, "MachineGuid", nullptr, &type, (LPBYTE)buf, &sz);
    p_close(hkey);
    FreeLibrary(adv);
    if (rc == ERROR_MORE_DATA) { errno = ERANGE; return -1; }
    if (rc != ERROR_SUCCESS || sz == 0) { errno = ENOENT; return -1; }
    size_t len = (size_t)sz;
    if (len > cap - 1) len = cap - 1;
    while (len > 0 && (buf[len - 1] == '\0' || buf[len - 1] == ' ' || buf[len - 1] == '\r' || buf[len - 1] == '\n')) {
        len--;
    }
    if (len == 0) { errno = ENOENT; return -1; }
    buf[len] = 0;
    return (int64_t)len;
#else
    (void)buf;
    errno = ENOSYS;
    return -1;
#endif
}

// Writes the host name into `buf` (NUL-terminated) and returns its length, or -1 on error.
static inline int64_t vx_hostname(char* buf, size_t cap) {
    if (cap < 2) { errno = ERANGE; return -1; }
#if defined(_WIN32)
    DWORD sz = (DWORD)cap;
    if (GetComputerNameExA(ComputerNameDnsHostname, buf, &sz)) {
        return (int64_t)sz;
    }
    sz = (DWORD)cap;
    if (GetComputerNameA(buf, &sz)) {
        return (int64_t)sz;
    }
    errno = GetLastError() == ERROR_MORE_DATA ? ERANGE : EIO;
    return -1;
#elif defined(__wasm__)
    (void)buf;
    errno = ENOSYS;
    return -1;
#else
    if (gethostname(buf, cap - 1) != 0) return -1;
    buf[cap - 1] = 0;
    return (int64_t)strlen(buf);
#endif
}

// Writes the current OS user name into `buf` (NUL-terminated) and returns its length, or -1 on error.
static inline int64_t vx_user_name(char* buf, size_t cap) {
    if (cap < 2) { errno = ERANGE; return -1; }
#if defined(_WIN32)
    DWORD n = GetEnvironmentVariableA("USERNAME", buf, (DWORD)cap);
    if (n > 0 && n < (DWORD)cap) return (int64_t)n;
    typedef BOOL (WINAPI *vx_get_user_fn)(LPSTR, LPDWORD);
    HMODULE adv = LoadLibraryA("advapi32.dll");
    if (adv != nullptr) {
        vx_get_user_fn p_user = (vx_get_user_fn)(void*)GetProcAddress(adv, "GetUserNameA");
        if (p_user != nullptr) {
            DWORD sz = (DWORD)cap;
            BOOL ok = p_user(buf, &sz);
            FreeLibrary(adv);
            if (ok && sz > 1) return (int64_t)(sz - 1);
            errno = EIO;
            return -1;
        }
        FreeLibrary(adv);
    }
    errno = ENOENT;
    return -1;
#elif defined(__wasm__)
    (void)buf;
    errno = ENOSYS;
    return -1;
#else
    struct passwd pw;
    struct passwd* res = nullptr;
    char tmp[1024];
    if (getpwuid_r(geteuid(), &pw, tmp, sizeof(tmp), &res) == 0 && res != nullptr && res->pw_name != nullptr) {
        size_t len = strlen(res->pw_name);
        if (len >= cap) { errno = ERANGE; return -1; }
        memcpy(buf, res->pw_name, len + 1);
        return (int64_t)len;
    }
    const char* env = getenv("USER");
    if (env == nullptr || env[0] == '\0') env = getenv("LOGNAME");
    if (env == nullptr || env[0] == '\0') { errno = ENOENT; return -1; }
    size_t len = strlen(env);
    if (len >= cap) { errno = ERANGE; return -1; }
    memcpy(buf, env, len + 1);
    return (int64_t)len;
#endif
}

// Compiler optimization barrier for micro-benchmarks (`std.bench.black_box`).
static inline void vx_black_box_ptr(const void* p) {
#if defined(__GNUC__) || defined(__clang__)
    __asm__ __volatile__("" : : "r"(p) : "memory");
#else
    volatile uintptr_t v = (uintptr_t)p;
    (void)v;
#endif
}

#endif

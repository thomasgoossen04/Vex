#ifndef VX_APP_SYS_H
#define VX_APP_SYS_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#if !defined(_WIN32) && !defined(_DEFAULT_SOURCE)
#define _DEFAULT_SOURCE
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <signal.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <shellapi.h>
#else
#include <unistd.h>
#include <fcntl.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/types.h>
#include <sys/wait.h>
#if defined(__linux__) && defined(__GLIBC__)
#include <execinfo.h>
#define VX_APP_HAS_BACKTRACE 1
#elif defined(__APPLE__)
#include <execinfo.h>
#define VX_APP_HAS_BACKTRACE 1
#else
#define VX_APP_HAS_BACKTRACE 0
#endif
#endif

// ----- Single-instance local IPC (Unix domain socket / Windows named pipe) -----

static inline int64_t vx_ipc_listen(const char* path) {
    if (path == nullptr || path[0] == '\0') return -1;
#if defined(_WIN32)
    HANDLE h = CreateNamedPipeA(
        path,
        PIPE_ACCESS_INBOUND,
        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT,
        PIPE_UNLIMITED_INSTANCES,
        4096,
        4096,
        0,
        nullptr
    );
    if (h == INVALID_HANDLE_VALUE) return -1;
    return (int64_t)(intptr_t)h;
#else
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    size_t plen = strlen(path);
    if (plen >= sizeof(addr.sun_path)) {
        close(fd);
        errno = ENAMETOOLONG;
        return -1;
    }
    memcpy(addr.sun_path, path, plen + 1);
    unlink(path);
    if (bind(fd, (struct sockaddr*)&addr, (socklen_t)sizeof(addr)) != 0) {
        close(fd);
        return -1;
    }
    if (listen(fd, 8) != 0) {
        close(fd);
        unlink(path);
        return -1;
    }
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags >= 0) (void)fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    return (int64_t)fd;
#endif
}

// Non-blocking poll for one message from a secondary instance.
// Returns bytes read (> 0), 0 if no client connected yet, or -1 on error.
static inline int64_t vx_ipc_poll(int64_t handle, const char* path, char* buf, size_t cap) {
    if (handle < 0 || buf == nullptr || cap == 0) return -1;
#if defined(_WIN32)
    (void)path;
    HANDLE h = (HANDLE)(intptr_t)handle;
    BOOL connected = ConnectNamedPipe(h, nullptr);
    if (!connected) {
        DWORD err = GetLastError();
        if (err == ERROR_PIPE_LISTENING) return 0;
        if (err != ERROR_PIPE_CONNECTED) return 0;
    }
    DWORD got = 0;
    BOOL ok = ReadFile(h, buf, (DWORD)cap, &got, nullptr);
    DisconnectNamedPipe(h);
    if (!ok && GetLastError() != ERROR_MORE_DATA) return 0;
    return (int64_t)got;
#else
    (void)path;
    int fd = (int)handle;
    int cfd = accept(fd, nullptr, nullptr);
    if (cfd < 0) {
        if (errno == EAGAIN || errno == EWOULDBLOCK) return 0;
        return -1;
    }
    size_t total = 0;
    while (total < cap) {
        ssize_t r = read(cfd, buf + total, cap - total);
        if (r < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (r == 0) break;
        total += (size_t)r;
    }
    close(cfd);
    return (int64_t)total;
#endif
}

static inline void vx_ipc_close(int64_t handle, const char* path) {
    if (handle < 0) return;
#if defined(_WIN32)
    (void)path;
    CloseHandle((HANDLE)(intptr_t)handle);
#else
    close((int)handle);
    if (path != nullptr && path[0] != '\0') unlink(path);
#endif
}

// Sends a message to an existing primary instance. Returns 0 on success, -1 on failure.
static inline int vx_ipc_send(const char* path, const char* data, size_t len) {
    if (path == nullptr || path[0] == '\0') return -1;
#if defined(_WIN32)
    HANDLE h = CreateFileA(path, GENERIC_WRITE, 0, nullptr, OPEN_EXISTING, 0, nullptr);
    if (h == INVALID_HANDLE_VALUE) return -1;
    DWORD written = 0;
    BOOL ok = WriteFile(h, data, (DWORD)len, &written, nullptr);
    CloseHandle(h);
    return (ok && written == (DWORD)len) ? 0 : -1;
#else
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    size_t plen = strlen(path);
    if (plen >= sizeof(addr.sun_path)) {
        close(fd);
        return -1;
    }
    memcpy(addr.sun_path, path, plen + 1);
    if (connect(fd, (struct sockaddr*)&addr, (socklen_t)sizeof(addr)) != 0) {
        close(fd);
        return -1;
    }
    size_t sent = 0;
    while (sent < len) {
        ssize_t w = write(fd, data + sent, len - sent);
        if (w < 0) {
            if (errno == EINTR) continue;
            close(fd);
            return -1;
        }
        sent += (size_t)w;
    }
    close(fd);
    return 0;
#endif
}

// ----- Crash handler -----

static char vx_crash_report_path[1024];
static char vx_crash_meta[512];
static bool vx_crash_installed = false;

static void vx_crash_write_str(int fd, const char* s) {
    if (s == nullptr) return;
    size_t len = strlen(s);
#if defined(_WIN32)
    (void)fd;
    (void)len;
#else
    size_t off = 0;
    while (off < len) {
        ssize_t w = write(fd, s + off, len - off);
        if (w <= 0) break;
        off += (size_t)w;
    }
#endif
}

#if defined(_WIN32)
static LONG WINAPI vx_win_exception_filter(EXCEPTION_POINTERS* info) {
    if (vx_crash_report_path[0] != '\0') {
        HANDLE h = CreateFileA(
            vx_crash_report_path, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr
        );
        if (h != INVALID_HANDLE_VALUE) {
            char hdr[1024];
            unsigned long code = info && info->ExceptionRecord ? (unsigned long)info->ExceptionRecord->ExceptionCode : 0UL;
            int n = snprintf(hdr, sizeof(hdr), "kind=exception\ncode=0x%08lx\n%s\n", code, vx_crash_meta);
            if (n > 0) {
                DWORD written = 0;
                WriteFile(h, hdr, (DWORD)n, &written, nullptr);
            }
            CloseHandle(h);
        }
    }
    return EXCEPTION_CONTINUE_SEARCH;
}
#else
static void vx_unix_crash_handler(int sig) {
    if (vx_crash_report_path[0] != '\0') {
        int fd = open(vx_crash_report_path, O_WRONLY | O_CREAT | O_TRUNC, 0600);
        if (fd >= 0) {
            vx_crash_write_str(fd, "kind=signal\nsignal=");
            char num[32];
            int n = snprintf(num, sizeof(num), "%d\n", sig);
            if (n > 0) (void)write(fd, num, (size_t)n);
            vx_crash_write_str(fd, vx_crash_meta);
            vx_crash_write_str(fd, "\n");
#if VX_APP_HAS_BACKTRACE
            void* frames[32];
            int count = backtrace(frames, 32);
            if (count > 0) {
                vx_crash_write_str(fd, "backtrace:\n");
                backtrace_symbols_fd(frames, count, fd);
            }
#endif
            close(fd);
        }
    }
    signal(sig, SIG_DFL);
    raise(sig);
}
#endif

static inline void vx_crash_install(const char* report_path, const char* meta) {
    if (report_path == nullptr) return;
    size_t rlen = strlen(report_path);
    if (rlen >= sizeof(vx_crash_report_path)) rlen = sizeof(vx_crash_report_path) - 1;
    memcpy(vx_crash_report_path, report_path, rlen);
    vx_crash_report_path[rlen] = '\0';

    if (meta != nullptr) {
        size_t mlen = strlen(meta);
        if (mlen >= sizeof(vx_crash_meta)) mlen = sizeof(vx_crash_meta) - 1;
        memcpy(vx_crash_meta, meta, mlen);
        vx_crash_meta[mlen] = '\0';
    } else {
        vx_crash_meta[0] = '\0';
    }

    if (vx_crash_installed) return;
    vx_crash_installed = true;
#if defined(_WIN32)
    SetUnhandledExceptionFilter(vx_win_exception_filter);
#else
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = vx_unix_crash_handler;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = SA_RESETHAND;
    sigaction(SIGSEGV, &sa, nullptr);
    sigaction(SIGABRT, &sa, nullptr);
    sigaction(SIGFPE, &sa, nullptr);
    sigaction(SIGILL, &sa, nullptr);
    sigaction(SIGBUS, &sa, nullptr);
#endif
}

// ----- Shell open / reveal -----

static inline int vx_shell_open(const char* target) {
    if (target == nullptr || target[0] == '\0') return -1;
#if defined(_WIN32)
    HINSTANCE r = ShellExecuteA(nullptr, "open", target, nullptr, nullptr, SW_SHOWNORMAL);
    return ((intptr_t)r > 32) ? 0 : -1;
#elif defined(__APPLE__)
    pid_t pid = fork();
    if (pid < 0) return -1;
    if (pid == 0) {
        execlp("open", "open", target, (char*)nullptr);
        _exit(127);
    }
    return 0;
#else
    pid_t pid = fork();
    if (pid < 0) return -1;
    if (pid == 0) {
        execlp("xdg-open", "xdg-open", target, (char*)nullptr);
        _exit(127);
    }
    return 0;
#endif
}

#endif

#ifndef VX_PROCESS_H
#define VX_PROCESS_H

// Portable child-process and pipe shim for `std.process`.
// Stdio modes: 0 = Inherit, 1 = Pipe, 2 = Null.
// All pipe descriptors and process handles are passed as int64_t (-1 = none/closed).
// `argv_buf` holds `argc` consecutive NUL-terminated C strings.
// `env_buf` holds `env_count` pairs of NUL-terminated C strings (`key\0val\0...`).

#include "vx_sys.h"

#if defined(_WIN32)
#include <process.h>
#else
#include <sys/wait.h>
#include <signal.h>
#if defined(__APPLE__)
#include <crt_externs.h>
#else
extern char** environ;
#endif
#endif

static inline int64_t vx_proc_current_pid(void) {
#if defined(_WIN32)
    return (int64_t)GetCurrentProcessId();
#else
    return (int64_t)getpid();
#endif
}

static inline int64_t vx_pipe_read(int64_t h, void* buf, size_t len) {
    if (h < 0) { errno = EBADF; return -1; }
    if (len == 0) return 0;
#if defined(_WIN32)
    DWORD want = len > 0x40000000u ? 0x40000000u : (DWORD)len;
    DWORD got = 0;
    if (!ReadFile((HANDLE)(intptr_t)h, buf, want, &got, nullptr)) {
        DWORD e = GetLastError();
        if (e == ERROR_BROKEN_PIPE || e == ERROR_HANDLE_EOF) return 0;
        errno = EIO;
        return -1;
    }
    return (int64_t)got;
#else
    for (int tries = 0; tries < 1024; tries++) {
        ssize_t r = read((int)h, buf, len);
        if (r < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        return (int64_t)r;
    }
    errno = EINTR;
    return -1;
#endif
}

static inline int64_t vx_pipe_write(int64_t h, const void* buf, size_t len) {
    if (h < 0) { errno = EBADF; return -1; }
    if (len == 0) return 0;
#if defined(_WIN32)
    DWORD want = len > 0x40000000u ? 0x40000000u : (DWORD)len;
    DWORD put = 0;
    if (!WriteFile((HANDLE)(intptr_t)h, buf, want, &put, nullptr)) {
        DWORD e = GetLastError();
        errno = (e == ERROR_BROKEN_PIPE || e == ERROR_NO_DATA) ? EPIPE : EIO;
        return -1;
    }
    return (int64_t)put;
#else
    for (int tries = 0; tries < 1024; tries++) {
        ssize_t r = write((int)h, buf, len);
        if (r < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        return (int64_t)r;
    }
    errno = EINTR;
    return -1;
#endif
}

static inline void vx_pipe_close(int64_t h) {
    if (h < 0) return;
#if defined(_WIN32)
    CloseHandle((HANDLE)(intptr_t)h);
#else
    close((int)h);
#endif
}

static inline void vx_proc_close_handle(int64_t handle) {
#if defined(_WIN32)
    if (handle >= 0) CloseHandle((HANDLE)(intptr_t)handle);
#else
    (void)handle;
#endif
}

#if defined(_WIN32)
static inline char* vx_win_build_cmdline(const char* argv_buf, size_t argc) {
    size_t cap = 64;
    const char* scan = argv_buf;
    for (size_t i = 0; i < argc; i++) {
        size_t l = strlen(scan);
        cap += l * 2 + 4;
        scan += l + 1;
    }
    char* out = (char*)malloc(cap);
    if (out == nullptr) { errno = ENOMEM; return nullptr; }
    size_t pos = 0;
    const char* s = argv_buf;
    for (size_t i = 0; i < argc; i++) {
        size_t sl = strlen(s);
        if (i > 0) out[pos++] = ' ';
        bool need_quote = (sl == 0);
        for (size_t j = 0; j < sl; j++) {
            if (s[j] == ' ' || s[j] == '\t' || s[j] == '"') { need_quote = true; break; }
        }
        if (!need_quote) {
            memcpy(out + pos, s, sl);
            pos += sl;
        } else {
            out[pos++] = '"';
            size_t bs = 0;
            for (size_t j = 0; j < sl; j++) {
                if (s[j] == '\\') {
                    bs++;
                } else if (s[j] == '"') {
                    for (size_t k = 0; k < bs * 2 + 1; k++) out[pos++] = '\\';
                    out[pos++] = '"';
                    bs = 0;
                } else {
                    for (size_t k = 0; k < bs; k++) out[pos++] = '\\';
                    bs = 0;
                    out[pos++] = s[j];
                }
            }
            for (size_t k = 0; k < bs * 2; k++) out[pos++] = '\\';
            out[pos++] = '"';
        }
        s += sl + 1;
    }
    out[pos] = '\0';
    return out;
}
#endif

static inline int vx_proc_spawn(
    const char* argv_buf,
    size_t argc,
    const char* cwd,
    bool clear_env,
    const char* env_buf,
    size_t env_count,
    int stdin_mode,
    int stdout_mode,
    int stderr_mode,
    int64_t* out_handle,
    int64_t* out_pid,
    int64_t* out_stdin,
    int64_t* out_stdout,
    int64_t* out_stderr
) {
    *out_handle = -1;
    *out_pid = -1;
    *out_stdin = -1;
    *out_stdout = -1;
    *out_stderr = -1;
    if (argc == 0 || argv_buf == nullptr || argv_buf[0] == '\0') {
        errno = EINVAL;
        return -1;
    }

#if defined(_WIN32)
    SECURITY_ATTRIBUTES sa;
    memset(&sa, 0, sizeof(sa));
    sa.nLength = sizeof(sa);
    sa.bInheritHandle = TRUE;

    HANDLE in_r = INVALID_HANDLE_VALUE, in_w = INVALID_HANDLE_VALUE;
    HANDLE out_r = INVALID_HANDLE_VALUE, out_w = INVALID_HANDLE_VALUE;
    HANDLE err_r = INVALID_HANDLE_VALUE, err_w = INVALID_HANDLE_VALUE;
    HANDLE nul_r = INVALID_HANDLE_VALUE, nul_w = INVALID_HANDLE_VALUE;

    STARTUPINFOA si;
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);

    bool ok = true;
    if (stdin_mode == 1) {
        if (!CreatePipe(&in_r, &in_w, &sa, 0) || !SetHandleInformation(in_w, HANDLE_FLAG_INHERIT, 0)) ok = false;
        else si.hStdInput = in_r;
    } else if (stdin_mode == 2) {
        nul_r = CreateFileA("NUL", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (nul_r == INVALID_HANDLE_VALUE) ok = false;
        else si.hStdInput = nul_r;
    }
    if (ok && stdout_mode == 1) {
        if (!CreatePipe(&out_r, &out_w, &sa, 0) || !SetHandleInformation(out_r, HANDLE_FLAG_INHERIT, 0)) ok = false;
        else si.hStdOutput = out_w;
    } else if (ok && stdout_mode == 2) {
        nul_w = CreateFileA("NUL", GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (nul_w == INVALID_HANDLE_VALUE) ok = false;
        else si.hStdOutput = nul_w;
    }
    if (ok && stderr_mode == 1) {
        if (!CreatePipe(&err_r, &err_w, &sa, 0) || !SetHandleInformation(err_r, HANDLE_FLAG_INHERIT, 0)) ok = false;
        else si.hStdError = err_w;
    } else if (ok && stderr_mode == 2) {
        if (nul_w == INVALID_HANDLE_VALUE) {
            nul_w = CreateFileA("NUL", GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        }
        if (nul_w == INVALID_HANDLE_VALUE) ok = false;
        else si.hStdError = nul_w;
    }

    char* cmdline = ok ? vx_win_build_cmdline(argv_buf, argc) : nullptr;
    if (cmdline == nullptr) ok = false;

    char* env_block = nullptr;
    if (ok && (clear_env || env_count > 0)) {
        size_t ecap = 4;
        if (!clear_env) {
            LPCH cur = GetEnvironmentStringsA();
            if (cur != nullptr) {
                const char* p = cur;
                while (*p != '\0') {
                    size_t l = strlen(p) + 1;
                    ecap += l;
                    p += l;
                }
                FreeEnvironmentStringsA(cur);
            }
        }
        const char* es = env_buf;
        for (size_t i = 0; i < env_count; i++) {
            size_t kl = strlen(es);
            es += kl + 1;
            size_t vl = strlen(es);
            es += vl + 1;
            ecap += kl + 1 + vl + 1;
        }
        env_block = (char*)malloc(ecap);
        if (env_block == nullptr) {
            ok = false;
            errno = ENOMEM;
        } else {
            size_t ep = 0;
            if (!clear_env) {
                LPCH cur = GetEnvironmentStringsA();
                if (cur != nullptr) {
                    const char* p = cur;
                    while (*p != '\0') {
                        size_t l = strlen(p) + 1;
                        memcpy(env_block + ep, p, l);
                        ep += l;
                        p += l;
                    }
                    FreeEnvironmentStringsA(cur);
                }
            }
            es = env_buf;
            for (size_t i = 0; i < env_count; i++) {
                size_t kl = strlen(es);
                const char* k = es;
                es += kl + 1;
                size_t vl = strlen(es);
                const char* v = es;
                es += vl + 1;
                memcpy(env_block + ep, k, kl);
                ep += kl;
                env_block[ep++] = '=';
                memcpy(env_block + ep, v, vl);
                ep += vl;
                env_block[ep++] = '\0';
            }
            env_block[ep++] = '\0';
            if (ep == 1) env_block[ep++] = '\0';
        }
    }

    PROCESS_INFORMATION pi;
    memset(&pi, 0, sizeof(pi));
    if (ok) {
        const char* use_cwd = (cwd != nullptr && cwd[0] != '\0') ? cwd : nullptr;
        if (!CreateProcessA(nullptr, cmdline, nullptr, nullptr, TRUE, 0, env_block, use_cwd, &si, &pi)) {
            DWORD e = GetLastError();
            errno = (e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND) ? ENOENT : EACCES;
            ok = false;
        }
    }

    if (cmdline != nullptr) free(cmdline);
    if (env_block != nullptr) free(env_block);
    if (in_r != INVALID_HANDLE_VALUE) CloseHandle(in_r);
    if (out_w != INVALID_HANDLE_VALUE) CloseHandle(out_w);
    if (err_w != INVALID_HANDLE_VALUE) CloseHandle(err_w);
    if (nul_r != INVALID_HANDLE_VALUE) CloseHandle(nul_r);
    if (nul_w != INVALID_HANDLE_VALUE) CloseHandle(nul_w);

    if (!ok) {
        if (in_w != INVALID_HANDLE_VALUE) CloseHandle(in_w);
        if (out_r != INVALID_HANDLE_VALUE) CloseHandle(out_r);
        if (err_r != INVALID_HANDLE_VALUE) CloseHandle(err_r);
        return -1;
    }

    CloseHandle(pi.hThread);
    *out_handle = (int64_t)(intptr_t)pi.hProcess;
    *out_pid = (int64_t)pi.dwProcessId;
    if (in_w != INVALID_HANDLE_VALUE) *out_stdin = (int64_t)(intptr_t)in_w;
    if (out_r != INVALID_HANDLE_VALUE) *out_stdout = (int64_t)(intptr_t)out_r;
    if (err_r != INVALID_HANDLE_VALUE) *out_stderr = (int64_t)(intptr_t)err_r;
    return 0;
#else
    char** argv = (char**)malloc((argc + 1) * sizeof(char*));
    if (argv == nullptr) { errno = ENOMEM; return -1; }
    const char* cur = argv_buf;
    for (size_t i = 0; i < argc; i++) {
        argv[i] = (char*)cur;
        cur += strlen(cur) + 1;
    }
    argv[argc] = nullptr;

    int in_p[2] = { -1, -1 };
    int out_p[2] = { -1, -1 };
    int err_p[2] = { -1, -1 };
    int exec_p[2] = { -1, -1 };

    if (pipe(exec_p) != 0) { free(argv); return -1; }
    fcntl(exec_p[0], F_SETFD, FD_CLOEXEC);
    fcntl(exec_p[1], F_SETFD, FD_CLOEXEC);

    bool ok = true;
    if (stdin_mode == 1 && pipe(in_p) != 0) ok = false;
    if (ok && stdout_mode == 1 && pipe(out_p) != 0) ok = false;
    if (ok && stderr_mode == 1 && pipe(err_p) != 0) ok = false;

    if (!ok) {
        int saved = errno;
        if (in_p[0] >= 0) { close(in_p[0]); close(in_p[1]); }
        if (out_p[0] >= 0) { close(out_p[0]); close(out_p[1]); }
        if (err_p[0] >= 0) { close(err_p[0]); close(err_p[1]); }
        close(exec_p[0]); close(exec_p[1]);
        free(argv);
        errno = saved;
        return -1;
    }

    pid_t pid = fork();
    if (pid < 0) {
        int saved = errno;
        if (in_p[0] >= 0) { close(in_p[0]); close(in_p[1]); }
        if (out_p[0] >= 0) { close(out_p[0]); close(out_p[1]); }
        if (err_p[0] >= 0) { close(err_p[0]); close(err_p[1]); }
        close(exec_p[0]); close(exec_p[1]);
        free(argv);
        errno = saved;
        return -1;
    }

    if (pid == 0) {
        close(exec_p[0]);
        if (stdin_mode == 1) {
            dup2(in_p[0], STDIN_FILENO);
            close(in_p[0]); close(in_p[1]);
        } else if (stdin_mode == 2) {
            int dn = open("/dev/null", O_RDONLY);
            if (dn >= 0) { dup2(dn, STDIN_FILENO); close(dn); }
        }
        if (stdout_mode == 1) {
            dup2(out_p[1], STDOUT_FILENO);
            close(out_p[0]); close(out_p[1]);
        } else if (stdout_mode == 2) {
            int dn = open("/dev/null", O_WRONLY);
            if (dn >= 0) { dup2(dn, STDOUT_FILENO); close(dn); }
        }
        if (stderr_mode == 1) {
            dup2(err_p[1], STDERR_FILENO);
            close(err_p[0]); close(err_p[1]);
        } else if (stderr_mode == 2) {
            int dn = open("/dev/null", O_WRONLY);
            if (dn >= 0) { dup2(dn, STDERR_FILENO); close(dn); }
        }

        if (cwd != nullptr && cwd[0] != '\0') {
            if (chdir(cwd) != 0) {
                int e = errno;
                ssize_t _w = write(exec_p[1], &e, sizeof(e));
                (void)_w;
                _exit(127);
            }
        }

        if (clear_env) {
            static char* empty_env[1] = { nullptr };
#if defined(__APPLE__)
            *(_NSGetEnviron()) = empty_env;
#else
            environ = empty_env;
#endif
        }
        const char* es = env_buf;
        for (size_t i = 0; i < env_count; i++) {
            const char* k = es;
            es += strlen(k) + 1;
            const char* v = es;
            es += strlen(v) + 1;
            setenv(k, v, 1);
        }

        execvp(argv[0], argv);
        int e = errno;
        ssize_t _w = write(exec_p[1], &e, sizeof(e));
        (void)_w;
        _exit(127);
    }

    free(argv);
    close(exec_p[1]);
    if (in_p[0] >= 0) close(in_p[0]);
    if (out_p[1] >= 0) close(out_p[1]);
    if (err_p[1] >= 0) close(err_p[1]);

    int child_err = 0;
    ssize_t n = read(exec_p[0], &child_err, sizeof(child_err));
    close(exec_p[0]);
    if (n > 0) {
        if (in_p[1] >= 0) close(in_p[1]);
        if (out_p[0] >= 0) close(out_p[0]);
        if (err_p[0] >= 0) close(err_p[0]);
        int st = 0;
        waitpid(pid, &st, 0);
        errno = child_err;
        return -1;
    }

    *out_handle = (int64_t)pid;
    *out_pid = (int64_t)pid;
    if (in_p[1] >= 0) *out_stdin = (int64_t)in_p[1];
    if (out_p[0] >= 0) *out_stdout = (int64_t)out_p[0];
    if (err_p[0] >= 0) *out_stderr = (int64_t)err_p[0];
    return 0;
#endif
}

static inline int vx_proc_wait(
    int64_t handle,
    int64_t pid,
    bool nohang,
    bool* out_done,
    int32_t* out_code,
    int32_t* out_sig,
    bool* out_exited
) {
    *out_done = false;
    *out_code = -1;
    *out_sig = 0;
    *out_exited = false;
#if defined(_WIN32)
    (void)pid;
    if (handle < 0) { errno = ECHILD; return -1; }
    DWORD r = WaitForSingleObject((HANDLE)(intptr_t)handle, nohang ? 0 : INFINITE);
    if (r == WAIT_TIMEOUT) return 0;
    if (r != WAIT_OBJECT_0) { errno = EIO; return -1; }
    DWORD code = 0;
    if (!GetExitCodeProcess((HANDLE)(intptr_t)handle, &code)) { errno = EIO; return -1; }
    *out_done = true;
    *out_code = (int32_t)code;
    *out_sig = 0;
    *out_exited = true;
    return 0;
#else
    (void)handle;
    if (pid <= 0) { errno = ECHILD; return -1; }
    int st = 0;
    int opts = nohang ? WNOHANG : 0;
    for (int tries = 0; tries < 1024; tries++) {
        pid_t r = waitpid((pid_t)pid, &st, opts);
        if (r < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        if (r == 0) return 0;
        *out_done = true;
        if (WIFEXITED(st)) {
            *out_exited = true;
            *out_code = (int32_t)WEXITSTATUS(st);
        } else if (WIFSIGNALED(st)) {
            *out_exited = false;
            *out_sig = (int32_t)WTERMSIG(st);
        }
        return 0;
    }
    errno = EINTR;
    return -1;
#endif
}

static inline int vx_proc_kill(int64_t handle, int64_t pid) {
#if defined(_WIN32)
    (void)pid;
    if (handle < 0) { errno = ESRCH; return -1; }
    if (!TerminateProcess((HANDLE)(intptr_t)handle, 1)) { errno = EPERM; return -1; }
    return 0;
#else
    (void)handle;
    if (pid <= 0) { errno = ESRCH; return -1; }
    return kill((pid_t)pid, SIGKILL);
#endif
}

#endif

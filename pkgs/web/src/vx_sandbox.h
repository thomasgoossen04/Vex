#ifndef VX_SANDBOX_H
#define VX_SANDBOX_H

/*
 * (Vex binds the *_blob variants: consecutive NUL-terminated strings in one buffer.)
 *
 * Linux worker sandbox for vexd: Landlock filesystem confinement plus a seccomp-bpf deny list,
 * applied to the current process and inherited across execve. On other systems every function is
 * a no-op that reports "not supported".
 *
 *   vx_sandbox_apply(ro, n_ro, rw, n_rw)  returns a bit mask: 1 = Landlock active, 2 = seccomp active,
 *                                          negative on a hard failure (nothing was half-applied that
 *                                          could not be undone by exiting).
 *   vx_sandbox_exec(path, argv)           replaces the process image (returns only on failure).
 */

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#if !defined(_WIN32) && !defined(_DEFAULT_SOURCE)
#define _DEFAULT_SOURCE
#endif

#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#if defined(__linux__)

#include <errno.h>
#include <fcntl.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#ifndef SYS_landlock_create_ruleset
#define SYS_landlock_create_ruleset 444
#define SYS_landlock_add_rule 445
#define SYS_landlock_restrict_self 446
#endif

#ifndef O_PATH
#define O_PATH 010000000
#endif
#ifndef O_CLOEXEC
#define O_CLOEXEC 02000000
#endif

#define VX_LL_RULE_PATH_BENEATH 1
#define VX_LL_CREATE_RULESET_VERSION (1U << 0)

typedef struct { uint64_t handled_access_fs; uint64_t handled_access_net; } vx_ll_ruleset_attr;
typedef struct { uint64_t allowed_access; int32_t parent_fd; } __attribute__((packed)) vx_ll_path_beneath;

/* Access bits (ABI 1: 0..12, ABI 2 adds REFER, ABI 3 adds TRUNCATE). */
#define VX_LL_EXECUTE   (1ULL << 0)
#define VX_LL_WRITE     (1ULL << 1)
#define VX_LL_READ      (1ULL << 2)
#define VX_LL_READDIR   (1ULL << 3)
#define VX_LL_RMDIR     (1ULL << 4)
#define VX_LL_UNLINK    (1ULL << 5)
#define VX_LL_MK_ALL    (0x1fc0ULL)           /* bits 6..12: make char/dir/reg/sock/fifo/block/sym */
#define VX_LL_REFER     (1ULL << 13)
#define VX_LL_TRUNCATE  (1ULL << 14)

static inline int vx_landlock_apply(const char* const* ro, size_t n_ro, const char* const* rw, size_t n_rw) {
    long abi = syscall(SYS_landlock_create_ruleset, NULL, 0, VX_LL_CREATE_RULESET_VERSION);
    if (abi < 1) return 0;                    /* not supported by this kernel */
    uint64_t handled = 0x1fffULL;             /* ABI 1 */
    if (abi >= 2) handled |= VX_LL_REFER;
    if (abi >= 3) handled |= VX_LL_TRUNCATE;
    vx_ll_ruleset_attr attr = { handled, 0 };
    int fd = (int)syscall(SYS_landlock_create_ruleset, &attr, sizeof attr, 0);
    if (fd < 0) return 0;
    uint64_t ro_access = VX_LL_EXECUTE | VX_LL_READ | VX_LL_READDIR;
    uint64_t rw_access = handled;
    for (size_t pass = 0; pass < 2; pass++) {
        const char* const* paths = pass == 0 ? ro : rw;
        size_t n = pass == 0 ? n_ro : n_rw;
        for (size_t i = 0; i < n; i++) {
            int pfd = open(paths[i], O_PATH | O_CLOEXEC);
            if (pfd < 0) continue;            /* a missing optional path is simply not granted */
            uint64_t want = pass == 0 ? ro_access : rw_access;
            struct stat st;
            if (fstat(pfd, &st) == 0 && !S_ISDIR(st.st_mode)) {
                /* Directory-only rights (readdir, create, remove, refer) are invalid on a file. */
                want &= (VX_LL_EXECUTE | VX_LL_WRITE | VX_LL_READ | VX_LL_TRUNCATE);
            }
            vx_ll_path_beneath rule = { want, pfd };
            if (syscall(SYS_landlock_add_rule, fd, VX_LL_RULE_PATH_BENEATH, &rule, 0) != 0) {
                close(pfd); close(fd); return -1;
            }
            close(pfd);
        }
    }
    if (syscall(SYS_landlock_restrict_self, fd, 0) != 0) { close(fd); return -1; }
    close(fd);
    return 1;
}

#if defined(__x86_64__)
#define VX_AUDIT_ARCH 0xc000003eU
#elif defined(__aarch64__)
#define VX_AUDIT_ARCH 0xc00000b7U
#endif

static inline int vx_seccomp_apply(void) {
#ifdef VX_AUDIT_ARCH
    static const long deny[] = {
#ifdef SYS_ptrace
        SYS_ptrace,
#endif
#ifdef SYS_mount
        SYS_mount,
#endif
#ifdef SYS_umount2
        SYS_umount2,
#endif
#ifdef SYS_pivot_root
        SYS_pivot_root,
#endif
#ifdef SYS_chroot
        SYS_chroot,
#endif
#ifdef SYS_reboot
        SYS_reboot,
#endif
#ifdef SYS_kexec_load
        SYS_kexec_load,
#endif
#ifdef SYS_init_module
        SYS_init_module,
#endif
#ifdef SYS_finit_module
        SYS_finit_module,
#endif
#ifdef SYS_delete_module
        SYS_delete_module,
#endif
#ifdef SYS_swapon
        SYS_swapon,
#endif
#ifdef SYS_swapoff
        SYS_swapoff,
#endif
#ifdef SYS_bpf
        SYS_bpf,
#endif
#ifdef SYS_perf_event_open
        SYS_perf_event_open,
#endif
#ifdef SYS_keyctl
        SYS_keyctl,
#endif
#ifdef SYS_add_key
        SYS_add_key,
#endif
#ifdef SYS_request_key
        SYS_request_key,
#endif
#ifdef SYS_setns
        SYS_setns,
#endif
#ifdef SYS_open_by_handle_at
        SYS_open_by_handle_at,
#endif
#ifdef SYS_process_vm_readv
        SYS_process_vm_readv,
#endif
#ifdef SYS_process_vm_writev
        SYS_process_vm_writev,
#endif
#ifdef SYS_userfaultfd
        SYS_userfaultfd,
#endif
#ifdef SYS_acct
        SYS_acct,
#endif
#ifdef SYS_settimeofday
        SYS_settimeofday,
#endif
#ifdef SYS_iopl
        SYS_iopl,
#endif
#ifdef SYS_ioperm
        SYS_ioperm,
#endif
        -1
    };
    size_t n = sizeof deny / sizeof deny[0] - 1;
    struct sock_filter prog[3 + 2 * 40 + 2];
    size_t k = 0;
    /* Reject a foreign architecture, then load the syscall number. */
    prog[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 4);
    prog[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, VX_AUDIT_ARCH, 1, 0);
    prog[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS);
    prog[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, 0);
    for (size_t i = 0; i < n && k + 3 < sizeof prog / sizeof prog[0]; i++) {
        prog[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, (uint32_t)deny[i], 0, 1);
        prog[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | (EPERM & 0xffff));
    }
    prog[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    struct sock_fprog fprog = { (unsigned short)k, prog };
    if (syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &fprog) != 0) return -1;
    return 1;
#else
    return 0;
#endif
}

static inline int vx_sandbox_apply(const char* const* ro, size_t n_ro, const char* const* rw, size_t n_rw) {
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) return -1;
    int mask = 0;
    int ll = vx_landlock_apply(ro, n_ro, rw, n_rw);
    if (ll < 0) return -1;
    if (ll > 0) mask |= 1;
    int sc = vx_seccomp_apply();
    if (sc < 0) return -1;
    if (sc > 0) mask |= 2;
    return mask;
}

#else /* !__linux__ */

static inline int vx_sandbox_apply(const char* const* ro, size_t n_ro, const char* const* rw, size_t n_rw) {
    (void)ro; (void)n_ro; (void)rw; (void)n_rw;
    return 0;
}

#endif

/* Splits `n` consecutive NUL-terminated strings of `blob` into a malloc'ed pointer array. */
static inline const char** vx_blob_split(const char* blob, size_t n) {
    const char** v = (const char**)malloc((n + 1) * sizeof(char*));
    if (v == NULL) return NULL;
    for (size_t i = 0; i < n; i++) {
        v[i] = blob;
        while (*blob != '\0') blob++;
        blob++;
    }
    v[n] = NULL;
    return v;
}

static inline int vx_sandbox_apply_blob(const char* ro_blob, size_t n_ro, const char* rw_blob, size_t n_rw) {
    const char** ro = vx_blob_split(ro_blob, n_ro);
    const char** rw = vx_blob_split(rw_blob, n_rw);
    if (ro == NULL || rw == NULL) { free((void*)ro); free((void*)rw); return -1; }
    int r = vx_sandbox_apply((const char* const*)ro, n_ro, (const char* const*)rw, n_rw);
    free((void*)ro);
    free((void*)rw);
    return r;
}

#if defined(_WIN32)
static inline int vx_sandbox_exec_blob(const char* blob, size_t argc) {
    (void)blob; (void)argc;
    return -1;
}
#else
#include <unistd.h>

/* argv[0] (the program path) is the first string of the blob. */
static inline int vx_sandbox_exec_blob(const char* blob, size_t argc) {
    const char** argv = vx_blob_split(blob, argc);
    if (argv == NULL || argc == 0) return -1;
    execv(argv[0], (char* const*)argv);
    free((void*)argv);
    return -1;
}
#endif

#endif

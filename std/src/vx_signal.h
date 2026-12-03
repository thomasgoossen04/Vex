#ifndef VX_SIGNAL_H
#define VX_SIGNAL_H

// Portable OS signal handling shim for `std.signal`.
// Signal slots:
//   0 = SIGINT  (Interrupt)
//   1 = SIGTERM (Terminate)
//   2 = SIGHUP  (Hangup, POSIX only)
//   3 = SIGUSR1 (User1, POSIX only)
//   4 = SIGUSR2 (User2, POSIX only)

#include "vx_sys.h"
#include <signal.h>
#include <stdatomic.h>

#define VX_SIG_COUNT 5

static atomic_int vx_sig_flags[VX_SIG_COUNT];

#if defined(_WIN32)
static atomic_int vx_sig_ctrl_installed = 0;

static BOOL WINAPI vx_win_ctrl_handler(DWORD ctrl_type) {
    if (ctrl_type == CTRL_C_EVENT || ctrl_type == CTRL_BREAK_EVENT) {
        atomic_store_explicit(&vx_sig_flags[0], 1, memory_order_release);
        return TRUE;
    }
    if (ctrl_type == CTRL_CLOSE_EVENT || ctrl_type == CTRL_SHUTDOWN_EVENT || ctrl_type == CTRL_LOGOFF_EVENT) {
        atomic_store_explicit(&vx_sig_flags[1], 1, memory_order_release);
        return TRUE;
    }
    return FALSE;
}

static void vx_sig_c_handler(int sig) {
    if (sig == SIGINT) {
        atomic_store_explicit(&vx_sig_flags[0], 1, memory_order_release);
        signal(SIGINT, vx_sig_c_handler);
    } else if (sig == SIGTERM) {
        atomic_store_explicit(&vx_sig_flags[1], 1, memory_order_release);
        signal(SIGTERM, vx_sig_c_handler);
    }
}

static inline int vx_sig_to_os(int slot) {
    if (slot == 0) return SIGINT;
    if (slot == 1) return SIGTERM;
    return -1;
}
#else
static void vx_sig_posix_handler(int sig) {
    int slot = -1;
    if (sig == SIGINT) slot = 0;
    else if (sig == SIGTERM) slot = 1;
    else if (sig == SIGHUP) slot = 2;
    else if (sig == SIGUSR1) slot = 3;
    else if (sig == SIGUSR2) slot = 4;
    if (slot >= 0) {
        atomic_store_explicit(&vx_sig_flags[slot], 1, memory_order_release);
    }
}

static inline int vx_sig_to_os(int slot) {
    if (slot == 0) return SIGINT;
    if (slot == 1) return SIGTERM;
    if (slot == 2) return SIGHUP;
    if (slot == 3) return SIGUSR1;
    if (slot == 4) return SIGUSR2;
    return -1;
}
#endif

static inline int vx_signal_install(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) { errno = EINVAL; return -1; }
    int os_sig = vx_sig_to_os(slot);
    if (os_sig < 0) { errno = ENOSYS; return -1; }
#if defined(_WIN32)
    int expected = 0;
    if (atomic_compare_exchange_strong(&vx_sig_ctrl_installed, &expected, 1)) {
        SetConsoleCtrlHandler(vx_win_ctrl_handler, TRUE);
    }
    if (signal(os_sig, vx_sig_c_handler) == SIG_ERR) {
        errno = EINVAL;
        return -1;
    }
    return 0;
#else
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = vx_sig_posix_handler;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = 0;
    return sigaction(os_sig, &sa, nullptr);
#endif
}

static inline int vx_signal_restore(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) { errno = EINVAL; return -1; }
    int os_sig = vx_sig_to_os(slot);
    if (os_sig < 0) { errno = ENOSYS; return -1; }
#if defined(_WIN32)
    if (signal(os_sig, SIG_DFL) == SIG_ERR) { errno = EINVAL; return -1; }
    return 0;
#else
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = SIG_DFL;
    sigemptyset(&sa.sa_mask);
    return sigaction(os_sig, &sa, nullptr);
#endif
}

static inline int vx_signal_ignore(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) { errno = EINVAL; return -1; }
    int os_sig = vx_sig_to_os(slot);
    if (os_sig < 0) { errno = ENOSYS; return -1; }
#if defined(_WIN32)
    if (signal(os_sig, SIG_IGN) == SIG_ERR) { errno = EINVAL; return -1; }
    return 0;
#else
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = SIG_IGN;
    sigemptyset(&sa.sa_mask);
    return sigaction(os_sig, &sa, nullptr);
#endif
}

static inline bool vx_signal_is_set(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) return false;
    return atomic_load_explicit(&vx_sig_flags[slot], memory_order_acquire) != 0;
}

static inline bool vx_signal_take(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) return false;
    return atomic_exchange_explicit(&vx_sig_flags[slot], 0, memory_order_acq_rel) != 0;
}

static inline void vx_signal_clear(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) return;
    atomic_store_explicit(&vx_sig_flags[slot], 0, memory_order_release);
}

static inline int vx_signal_raise(int slot) {
    if (slot < 0 || slot >= VX_SIG_COUNT) { errno = EINVAL; return -1; }
    int os_sig = vx_sig_to_os(slot);
    if (os_sig < 0) { errno = ENOSYS; return -1; }
    return raise(os_sig);
}

#endif

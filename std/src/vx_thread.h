#ifndef VX_THREAD_H
#define VX_THREAD_H

// Portable OS threads and blocking synchronization primitives for `std.thread` and `std.sync`.
// POSIX: pthreads. Windows: Win32 threads, SRW locks and condition variables.
//
// Every primitive is an opaque object whose storage the caller allocates (`vx_*_size()` bytes,
// 8-byte aligned) and initializes in place with `vx_*_init`; objects must not move after init.

#include "vx_sys.h"
#include <stdatomic.h>

#if defined(_WIN32)
#include <process.h>
#else
#include <pthread.h>
#include <sched.h>
#endif

// ----- mutex -----

#if defined(_WIN32)
typedef SRWLOCK vx_mutex_t;
typedef CONDITION_VARIABLE vx_cond_t;
typedef SRWLOCK vx_rwlock_t;
#else
typedef pthread_mutex_t vx_mutex_t;
typedef pthread_cond_t vx_cond_t;
typedef pthread_rwlock_t vx_rwlock_t;
#endif

static inline size_t vx_mutex_size(void) { return sizeof(vx_mutex_t); }

static inline bool vx_mutex_init(void* m) {
#if defined(_WIN32)
    InitializeSRWLock((vx_mutex_t*)m);
    return true;
#else
    return pthread_mutex_init((vx_mutex_t*)m, nullptr) == 0;
#endif
}

static inline void vx_mutex_destroy(void* m) {
#if defined(_WIN32)
    (void)m;
#else
    pthread_mutex_destroy((vx_mutex_t*)m);
#endif
}

static inline void vx_mutex_lock(void* m) {
#if defined(_WIN32)
    AcquireSRWLockExclusive((vx_mutex_t*)m);
#else
    pthread_mutex_lock((vx_mutex_t*)m);
#endif
}

static inline bool vx_mutex_trylock(void* m) {
#if defined(_WIN32)
    return TryAcquireSRWLockExclusive((vx_mutex_t*)m) != 0;
#else
    return pthread_mutex_trylock((vx_mutex_t*)m) == 0;
#endif
}

static inline void vx_mutex_unlock(void* m) {
#if defined(_WIN32)
    ReleaseSRWLockExclusive((vx_mutex_t*)m);
#else
    pthread_mutex_unlock((vx_mutex_t*)m);
#endif
}

// ----- condition variable -----

static inline size_t vx_cond_size(void) { return sizeof(vx_cond_t); }

static inline bool vx_cond_init(void* c) {
#if defined(_WIN32)
    InitializeConditionVariable((vx_cond_t*)c);
    return true;
#else
    return pthread_cond_init((vx_cond_t*)c, nullptr) == 0;
#endif
}

static inline void vx_cond_destroy(void* c) {
#if defined(_WIN32)
    (void)c;
#else
    pthread_cond_destroy((vx_cond_t*)c);
#endif
}

static inline void vx_cond_wait(void* c, void* m) {
#if defined(_WIN32)
    SleepConditionVariableSRW((vx_cond_t*)c, (vx_mutex_t*)m, INFINITE, 0);
#else
    pthread_cond_wait((vx_cond_t*)c, (vx_mutex_t*)m);
#endif
}

// Waits at most `ns` nanoseconds. Returns false on timeout, true when woken (possibly spuriously).
static inline bool vx_cond_timedwait(void* c, void* m, int64_t ns) {
    if (ns < 0) ns = 0;
#if defined(_WIN32)
    int64_t ms = (ns + 999999) / 1000000;
    if (ms >= (int64_t)INFINITE) ms = (int64_t)INFINITE - 1;
    if (SleepConditionVariableSRW((vx_cond_t*)c, (vx_mutex_t*)m, (DWORD)ms, 0)) return true;
    return GetLastError() != ERROR_TIMEOUT;
#else
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    int64_t total = (int64_t)ts.tv_nsec + ns % 1000000000LL;
    ts.tv_sec += (time_t)(ns / 1000000000LL + total / 1000000000LL);
    ts.tv_nsec = (long)(total % 1000000000LL);
    return pthread_cond_timedwait((vx_cond_t*)c, (vx_mutex_t*)m, &ts) == 0;
#endif
}

static inline void vx_cond_signal(void* c) {
#if defined(_WIN32)
    WakeConditionVariable((vx_cond_t*)c);
#else
    pthread_cond_signal((vx_cond_t*)c);
#endif
}

static inline void vx_cond_broadcast(void* c) {
#if defined(_WIN32)
    WakeAllConditionVariable((vx_cond_t*)c);
#else
    pthread_cond_broadcast((vx_cond_t*)c);
#endif
}

// ----- reader-writer lock -----

static inline size_t vx_rwlock_size(void) { return sizeof(vx_rwlock_t); }

static inline bool vx_rwlock_init(void* l) {
#if defined(_WIN32)
    InitializeSRWLock((vx_rwlock_t*)l);
    return true;
#else
    return pthread_rwlock_init((vx_rwlock_t*)l, nullptr) == 0;
#endif
}

static inline void vx_rwlock_destroy(void* l) {
#if defined(_WIN32)
    (void)l;
#else
    pthread_rwlock_destroy((vx_rwlock_t*)l);
#endif
}

static inline void vx_rwlock_read(void* l) {
#if defined(_WIN32)
    AcquireSRWLockShared((vx_rwlock_t*)l);
#else
    pthread_rwlock_rdlock((vx_rwlock_t*)l);
#endif
}

static inline bool vx_rwlock_try_read(void* l) {
#if defined(_WIN32)
    return TryAcquireSRWLockShared((vx_rwlock_t*)l) != 0;
#else
    return pthread_rwlock_tryrdlock((vx_rwlock_t*)l) == 0;
#endif
}

static inline void vx_rwlock_read_unlock(void* l) {
#if defined(_WIN32)
    ReleaseSRWLockShared((vx_rwlock_t*)l);
#else
    pthread_rwlock_unlock((vx_rwlock_t*)l);
#endif
}

static inline void vx_rwlock_write(void* l) {
#if defined(_WIN32)
    AcquireSRWLockExclusive((vx_rwlock_t*)l);
#else
    pthread_rwlock_wrlock((vx_rwlock_t*)l);
#endif
}

static inline bool vx_rwlock_try_write(void* l) {
#if defined(_WIN32)
    return TryAcquireSRWLockExclusive((vx_rwlock_t*)l) != 0;
#else
    return pthread_rwlock_trywrlock((vx_rwlock_t*)l) == 0;
#endif
}

static inline void vx_rwlock_write_unlock(void* l) {
#if defined(_WIN32)
    ReleaseSRWLockExclusive((vx_rwlock_t*)l);
#else
    pthread_rwlock_unlock((vx_rwlock_t*)l);
#endif
}

// ----- threads -----

typedef struct vx_thread {
    void (*entry)(void*);
    void* arg;
    atomic_int started;
#if defined(_WIN32)
    HANDLE handle;
#else
    pthread_t handle;
#endif
} vx_thread;

static inline size_t vx_thread_size(void) { return sizeof(vx_thread); }

#if defined(_WIN32)
static unsigned __stdcall vx_thread_trampoline(void* p) {
#else
static void* vx_thread_trampoline(void* p) {
#endif
    vx_thread* t = (vx_thread*)p;
    void (*entry)(void*) = t->entry;
    void* arg = t->arg;
    atomic_store_explicit(&t->started, 1, memory_order_release);
    entry(arg);
#if defined(_WIN32)
    return 0;
#else
    return nullptr;
#endif
}

// Starts `entry(arg)` on a new OS thread described by the caller-owned block `t`.
static inline bool vx_thread_start(void* t, void (*entry)(void*), void* arg) {
    vx_thread* th = (vx_thread*)t;
    th->entry = entry;
    th->arg = arg;
    atomic_init(&th->started, 0);
#if defined(_WIN32)
    uintptr_t h = _beginthreadex(nullptr, 0, vx_thread_trampoline, th, 0, nullptr);
    if (h == 0) return false;
    th->handle = (HANDLE)h;
    return true;
#else
    return pthread_create(&th->handle, nullptr, vx_thread_trampoline, th) == 0;
#endif
}

static inline bool vx_thread_join(void* t) {
    vx_thread* th = (vx_thread*)t;
#if defined(_WIN32)
    if (WaitForSingleObject(th->handle, INFINITE) != WAIT_OBJECT_0) return false;
    CloseHandle(th->handle);
    return true;
#else
    return pthread_join(th->handle, nullptr) == 0;
#endif
}

static inline void vx_thread_yield(void) {
#if defined(_WIN32)
    SwitchToThread();
#else
    sched_yield();
#endif
}

// Detaches the thread once it has copied its entry point and argument out of `t`, so the
// caller may free `t` afterwards.
static inline bool vx_thread_detach(void* t) {
    vx_thread* th = (vx_thread*)t;
    for (;;) {
        if (atomic_load_explicit(&th->started, memory_order_acquire) != 0) break;
        vx_thread_yield();
    }
#if defined(_WIN32)
    return CloseHandle(th->handle) != 0;
#else
    return pthread_detach(th->handle) == 0;
#endif
}

static inline uint64_t vx_thread_current_id(void) {
#if defined(_WIN32)
    return (uint64_t)GetCurrentThreadId();
#else
    static _Thread_local char marker;
    return (uint64_t)(uintptr_t)&marker;
#endif
}

#endif

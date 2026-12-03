//! C lowering of the implicit context (`ctx`), `atomic<T>`, `Mutex<T>`, `Job<T>`, `parallel for`,
//! `scope { spawn .. }` and the small job runtime they run on (a global queue served by worker threads;
//! pthreads on POSIX, Win32 threads on Windows, everything inline on wasm or with `VEX_WORKERS=0`).

use super::*;
use crate::binder::{AtomicOp, LocalId};

/// Platform includes for the job runtime (emitted in the prologue).
pub(super) const OS_INCLUDES: &str = r#"#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#elif defined(__wasm__)
#define VX_NO_THREADS 1
#else
#include <pthread.h>
#include <sched.h>
#include <unistd.h>
#endif
"#;

/// The job runtime. Needs `vx_context`, `vx_ctx`, `vx_temp_tls` and `vx_rt` to be declared first.
const RUNTIME: &str = r#"
#define VX_PAR_MAX_CHUNKS 256
enum { VX_JOB_DETACHED = 1, VX_JOB_AUTOFREE = 2 };

#if defined(VX_NO_THREADS)
[[maybe_unused]] static inline void vx_os_lock(vx_os_mutex* m) { (void)m; }
[[maybe_unused]] static inline void vx_os_unlock(vx_os_mutex* m) { (void)m; }
[[maybe_unused]] static inline void vx_os_wait(vx_os_cond* c, vx_os_mutex* m) { (void)c; (void)m; }
[[maybe_unused]] static inline void vx_os_broadcast(vx_os_cond* c) { (void)c; }
[[maybe_unused]] static inline void vx_os_yield(void) {}
[[maybe_unused]] static inline size_t vx_os_cpu_count(void) { return 1; }
#elif defined(_WIN32)
[[maybe_unused]] static inline void vx_os_lock(vx_os_mutex* m) { AcquireSRWLockExclusive(m); }
[[maybe_unused]] static inline void vx_os_unlock(vx_os_mutex* m) { ReleaseSRWLockExclusive(m); }
[[maybe_unused]] static inline void vx_os_wait(vx_os_cond* c, vx_os_mutex* m) { SleepConditionVariableSRW(c, m, INFINITE, 0); }
[[maybe_unused]] static inline void vx_os_broadcast(vx_os_cond* c) { WakeAllConditionVariable(c); }
[[maybe_unused]] static inline void vx_os_yield(void) { SwitchToThread(); }
[[maybe_unused]] static inline size_t vx_os_cpu_count(void) {
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    return si.dwNumberOfProcessors > 0 ? (size_t)si.dwNumberOfProcessors : 1;
}
#else
[[maybe_unused]] static inline void vx_os_lock(vx_os_mutex* m) { pthread_mutex_lock(m); }
[[maybe_unused]] static inline void vx_os_unlock(vx_os_mutex* m) { pthread_mutex_unlock(m); }
[[maybe_unused]] static inline void vx_os_wait(vx_os_cond* c, vx_os_mutex* m) { pthread_cond_wait(c, m); }
[[maybe_unused]] static inline void vx_os_broadcast(vx_os_cond* c) { pthread_cond_broadcast(c); }
[[maybe_unused]] static inline void vx_os_yield(void) { sched_yield(); }
[[maybe_unused]] static inline size_t vx_os_cpu_count(void) {
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (size_t)n : 1;
}
#endif

[[maybe_unused]] static void vx_run_chunk(vx_job* j, size_t c) {
    uint32_t flags = j->flags;
    vx_context saved = vx_ctx;
    size_t mark = vx_temp_tls.len;
    vx_ctx = j->ctx;
    vx_ctx.temp = nullptr;
    j->run(j, c);
    if (vx_temp_tls.buf != nullptr) vx_temp_tls.len = mark;
    vx_ctx = saved;
    if (atomic_fetch_sub(&j->pending, 1) == 1) {
        if (flags & VX_JOB_AUTOFREE) {
            free(j);
            return;
        }
        vx_os_lock(&vx_rt.lock);
        vx_os_broadcast(&vx_rt.cond);
        vx_os_unlock(&vx_rt.lock);
    }
}

[[maybe_unused]] static void vx_queue_remove_locked(vx_job* j) {
    vx_job* prev = nullptr;
    for (vx_job* it = vx_rt.head; it != nullptr; prev = it, it = it->next) {
        if (it == j) {
            if (prev != nullptr) prev->next = it->next; else vx_rt.head = it->next;
            if (vx_rt.tail == it) vx_rt.tail = prev;
            return;
        }
    }
}

[[maybe_unused]] static size_t vx_claim_locked(vx_job* j) {
    size_t c = j->claimed++;
    if (j->claimed >= j->nchunks) vx_queue_remove_locked(j);
    return c;
}

#if !defined(VX_NO_THREADS)
[[maybe_unused]] static void vx_worker_loop(void) {
    vx_os_lock(&vx_rt.lock);
    for (;;) {
        vx_job* j = vx_rt.head;
        if (j == nullptr) {
            vx_os_wait(&vx_rt.cond, &vx_rt.lock);
            continue;
        }
        size_t c = vx_claim_locked(j);
        vx_os_unlock(&vx_rt.lock);
        vx_run_chunk(j, c);
        vx_os_lock(&vx_rt.lock);
    }
}
#if defined(_WIN32)
[[maybe_unused]] static DWORD WINAPI vx_os_thread_main(LPVOID arg) {
    (void)arg;
    vx_worker_loop();
    return 0;
}
[[maybe_unused]] static bool vx_os_spawn_thread(void) {
    HANDLE h = CreateThread(nullptr, 0, vx_os_thread_main, nullptr, 0, nullptr);
    if (h == nullptr) return false;
    CloseHandle(h);
    return true;
}
#else
[[maybe_unused]] static void* vx_os_thread_main(void* arg) {
    (void)arg;
    vx_worker_loop();
    return nullptr;
}
[[maybe_unused]] static bool vx_os_spawn_thread(void) {
    pthread_t t;
    if (pthread_create(&t, nullptr, vx_os_thread_main, nullptr) != 0) return false;
    pthread_detach(t);
    return true;
}
#endif
#endif

[[maybe_unused]] static void vx_rt_start(void) {
    int expected = 0;
    if (atomic_compare_exchange_strong(&vx_rt.state, &expected, 1)) {
        size_t n = vx_rt.requested;
        if (n == SIZE_MAX) {
            const char* env = getenv("VEX_WORKERS");
            if (env != nullptr && *env != '\0') {
                n = (size_t)strtoull(env, nullptr, 10);
            } else {
                size_t cpus = vx_os_cpu_count();
                n = cpus > 1 ? cpus - 1 : 0;
            }
        }
#if defined(VX_NO_THREADS)
        n = 0;
#else
        size_t started = 0;
        while (started < n && vx_os_spawn_thread()) started++;
        n = started;
#endif
        vx_rt.nworkers = n;
        atomic_store(&vx_rt.state, 2);
    } else {
        while (atomic_load(&vx_rt.state) != 2) vx_os_yield();
    }
}

[[maybe_unused]] static inline void vx_rt_ensure(void) {
    if (atomic_load_explicit(&vx_rt.state, memory_order_acquire) != 2) vx_rt_start();
}

[[maybe_unused]] static inline size_t vx_par_worker_count(void) {
    vx_rt_ensure();
    return vx_rt.nworkers;
}

[[maybe_unused]] static inline void vx_par_set_worker_count(size_t n) {
    if (atomic_load(&vx_rt.state) != 0) vx_panic("Parallel.set_worker_count: the job pool is already running");
    vx_rt.requested = n;
}

[[maybe_unused]] static void vx_job_submit(vx_job* j) {
    vx_rt_ensure();
    if (vx_rt.nworkers == 0) {
        size_t n = j->nchunks;
        for (size_t c = 0; c < n; c++) vx_run_chunk(j, c);
        return;
    }
    vx_os_lock(&vx_rt.lock);
    j->next = nullptr;
    if (vx_rt.tail != nullptr) vx_rt.tail->next = j; else vx_rt.head = j;
    vx_rt.tail = j;
    vx_os_broadcast(&vx_rt.cond);
    vx_os_unlock(&vx_rt.lock);
}

/* Waits for `j`; while its chunks are unclaimed, the waiting thread runs them itself. */
[[maybe_unused]] static void vx_job_wait(vx_job* j) {
    if (atomic_load(&j->pending) == 0) return;
    vx_os_lock(&vx_rt.lock);
    while (atomic_load(&j->pending) != 0) {
        if (j->claimed < j->nchunks) {
            size_t c = vx_claim_locked(j);
            vx_os_unlock(&vx_rt.lock);
            vx_run_chunk(j, c);
            vx_os_lock(&vx_rt.lock);
        } else {
            vx_os_wait(&vx_rt.cond, &vx_rt.lock);
        }
    }
    vx_os_unlock(&vx_rt.lock);
}

[[maybe_unused]] static vx_job* vx_job_new(size_t size, size_t result_off, void (*run)(vx_job*, size_t), vx_group* g, uint32_t flags) {
    vx_job* j = (vx_job*)calloc(1, size);
    if (j == nullptr) vx_panic("spawn: out of memory");
    j->run = run;
    j->nchunks = 1;
    atomic_init(&j->pending, 1);
    j->result = result_off != 0 ? (void*)((uint8_t*)j + result_off) : nullptr;
    j->flags = flags;
    j->ctx = vx_ctx;
    if (g != nullptr) {
        j->group_next = g->head;
        g->head = j;
    }
    return j;
}

[[maybe_unused]] static inline bool vx_job_done(vx_job* j) { return atomic_load(&j->pending) == 0; }

[[maybe_unused]] static inline void vx_job_release(vx_job* j) {
    if (j->flags & VX_JOB_DETACHED) free(j);
}

[[maybe_unused]] static inline void vx_job_wait_void(vx_job* j) {
    vx_job_wait(j);
    vx_job_release(j);
}

[[maybe_unused]] static void vx_group_wait(vx_group* g) {
    for (vx_job* j = g->head; j != nullptr; j = j->group_next) vx_job_wait(j);
    for (vx_job* j = g->head; j != nullptr;) {
        vx_job* next = j->group_next;
        free(j);
        j = next;
    }
    g->head = nullptr;
}

typedef struct vx_par_job {
    vx_job job;
    void* data;
    void (*fn)(void* data, size_t chunk, size_t begin, size_t end);
    size_t n;
} vx_par_job;

[[maybe_unused]] static void vx_par_run(vx_job* j, size_t c) {
    vx_par_job* p = (vx_par_job*)j;
    size_t k = p->job.nchunks;
    p->fn(p->data, c, c * p->n / k, (c + 1) * p->n / k);
}

[[maybe_unused]] static size_t vx_par_chunks(size_t n) {
    if (n == 0) return 0;
    vx_rt_ensure();
    size_t c = (vx_rt.nworkers + 1) * 4;
    if (c > VX_PAR_MAX_CHUNKS) c = VX_PAR_MAX_CHUNKS;
    return c < n ? c : n;
}

[[maybe_unused]] static void vx_parallel_for(size_t n, size_t nchunks, void* data, void (*fn)(void*, size_t, size_t, size_t)) {
    if (nchunks == 0) return;
    vx_par_job pj = {};
    pj.job.run = vx_par_run;
    pj.job.nchunks = nchunks;
    atomic_init(&pj.job.pending, nchunks);
    pj.job.ctx = vx_ctx;
    pj.data = data;
    pj.fn = fn;
    pj.n = n;
    vx_job_submit(&pj.job);
    vx_job_wait(&pj.job);
}

[[maybe_unused]] static inline void vx_spin_lock(_Atomic(uint32_t)* l) {
    for (uint32_t spins = 0;; spins++) {
        uint32_t expected = 0;
        if (atomic_compare_exchange_weak_explicit(l, &expected, 1, memory_order_acquire, memory_order_relaxed)) return;
        if (spins >= 64) vx_os_yield();
    }
}

[[maybe_unused]] static inline bool vx_spin_trylock(_Atomic(uint32_t)* l) {
    uint32_t expected = 0;
    return atomic_compare_exchange_strong_explicit(l, &expected, 1, memory_order_acquire, memory_order_relaxed);
}

[[maybe_unused]] static inline void vx_spin_unlock(_Atomic(uint32_t)* l) {
    if (atomic_exchange_explicit(l, 0, memory_order_release) == 0) vx_panic("Mutex.unlock: the mutex is not locked");
}
"#;

/// Job and group types plus the OS lock types (before `vx_rt` can be declared).
const RUNTIME_TYPES: &str = r#"
typedef struct vx_job vx_job;
struct vx_job {
    void (*run)(vx_job* job, size_t chunk);
    vx_job* next;
    vx_job* group_next;
    size_t nchunks;
    size_t claimed;
    _Atomic(size_t) pending;
    void* result;
    uint32_t flags;
    vx_context ctx;
};

typedef struct vx_group {
    vx_job* head;
} vx_group;

#if defined(VX_NO_THREADS)
typedef int vx_os_mutex;
typedef int vx_os_cond;
#define VX_OS_MUTEX_INIT 0
#define VX_OS_COND_INIT 0
#elif defined(_WIN32)
typedef SRWLOCK vx_os_mutex;
typedef CONDITION_VARIABLE vx_os_cond;
#define VX_OS_MUTEX_INIT SRWLOCK_INIT
#define VX_OS_COND_INIT CONDITION_VARIABLE_INIT
#else
typedef pthread_mutex_t vx_os_mutex;
typedef pthread_cond_t vx_os_cond;
#define VX_OS_MUTEX_INIT PTHREAD_MUTEX_INITIALIZER
#define VX_OS_COND_INIT PTHREAD_COND_INITIALIZER
#endif

typedef struct vx_runtime {
    vx_os_mutex lock;
    vx_os_cond cond;
    vx_job* head;
    vx_job* tail;
    _Atomic(int) state;
    size_t nworkers;
    size_t requested;
} vx_runtime;
"#;

/// Lazily created per-thread scratch arena behind `ctx.temp`.
const TEMP_FNS: &str = r#"
#define VX_TEMP_ARENA_SIZE ((size_t)4 << 20)

[[maybe_unused]] static inline vx_arena** vx_ctx_temp_slot(void) {
    if (vx_ctx.temp == nullptr) {
        if (vx_temp_tls.buf == nullptr) vx_temp_tls = vx_arena_create(VX_TEMP_ARENA_SIZE);
        vx_ctx.temp = &vx_temp_tls;
    }
    return &vx_ctx.temp;
}
"#;

fn mem_order_c(name: &str) -> String {
    format!("memory_order_{name}")
}

impl Emitter<'_> {
    /// The program reads or declares `ctx` fields, or runs jobs (which carry a context copy).
    pub(super) fn needs_context(&self) -> bool {
        self.sema.uses_threads || self.sema.ctx_fields.len() > 1 || self.sema.expr_res.iter().any(|r| matches!(r, Res::Ctx(_)))
    }

    /// `<stdatomic.h>` is needed for atomics and the runtime.
    pub(super) fn needs_atomics(&self) -> bool {
        self.sema.uses_threads || self.sema.types.types.iter().any(|t| matches!(t, Type::Atomic(_)))
    }

    fn user_ctx_fields(&self) -> Vec<usize> {
        (1..self.sema.ctx_fields.len()).filter(|&i| !self.sema.types.is_lenient(self.sema.ctx_fields[i].ty) && !self.sema.has_param(self.sema.ctx_fields[i].ty)).collect()
    }

    /// `typedef struct vx_context { .. }` (after all types), plus the job/runtime types when threads are used.
    pub(super) fn emit_context_types(&mut self) {
        if !self.needs_context() {
            return;
        }
        self.out.push_str("\ntypedef struct vx_context {\n    vx_arena* temp;\n");
        for i in self.user_ctx_fields() {
            let f = &self.sema.ctx_fields[i];
            let _ = writeln!(self.out, "    {} {};", self.c_type(f.ty), f.c_name);
        }
        self.out.push_str("} vx_context;\n");
        if self.sema.uses_threads {
            self.out.push_str(RUNTIME_TYPES);
        }
    }

    fn ctx_initializer(&mut self) -> String {
        let mut parts = vec![".temp = nullptr".to_string()];
        for i in self.user_ctx_fields() {
            let f = self.sema.ctx_fields[i].clone();
            let Some((d, fi)) = f.decl else { continue };
            let DeclKind::Context { fields, .. } = &self.ast.decl(d).kind else { continue };
            if let Some(init) = fields[fi].init {
                self.const_ctx = true;
                let v = self.init_expr(init);
                self.const_ctx = false;
                parts.push(format!(".{} = {v}", f.c_name));
            }
        }
        format!("{{ {} }}", parts.join(", "))
    }

    /// Definitions of the context and runtime state (`storage` is `static ` or empty for split builds).
    pub(super) fn runtime_state_defs(&mut self, storage: &str) -> String {
        if !self.needs_context() {
            return String::new();
        }
        let init = self.ctx_initializer();
        let mut s = format!("\n{storage}thread_local vx_context vx_ctx = {init};\n{storage}thread_local vx_arena vx_temp_tls = {{}};\n");
        if self.sema.uses_threads {
            let _ = writeln!(s, "{storage}vx_runtime vx_rt = {{ .lock = VX_OS_MUTEX_INIT, .cond = VX_OS_COND_INIT, .requested = SIZE_MAX }};");
        }
        s
    }

    /// `extern` declarations of the state above (split builds, in the shared header).
    pub(super) fn runtime_state_externs(&self) -> String {
        if !self.needs_context() {
            return String::new();
        }
        let mut s = String::from("\nextern thread_local vx_context vx_ctx;\nextern thread_local vx_arena vx_temp_tls;\n");
        if self.sema.uses_threads {
            s.push_str("extern vx_runtime vx_rt;\n");
        }
        s
    }

    /// Runtime functions and per-type helpers (`Mutex<T>` lock functions, `Job<T>` waits).
    pub(super) fn runtime_functions(&mut self) -> String {
        if !self.needs_context() {
            return String::new();
        }
        let mut s = String::from(TEMP_FNS);
        if !self.sema.uses_threads {
            return s;
        }
        s.push_str(RUNTIME);
        let mut seen = HashSet::new();
        for i in 0..self.sema.types.types.len() {
            let t = TypeId(i as u32);
            if self.sema.has_param(t) {
                continue;
            }
            match self.sema.types.get(t).clone() {
                Type::Mutex(elem) => {
                    let mc = self.c_type(t);
                    if !seen.insert(mc.clone()) {
                        continue;
                    }
                    let ec = self.c_type(elem);
                    let _ = write!(
                        s,
                        "\n[[maybe_unused]] static inline {ec}* {mc}_lock({mc}* m) {{ vx_spin_lock(&m->state); return &m->value; }}\n\
                         [[maybe_unused]] static inline {ec}* {mc}_try_lock({mc}* m) {{ return vx_spin_trylock(&m->state) ? &m->value : nullptr; }}\n\
                         [[maybe_unused]] static inline void {mc}_unlock({mc}* m) {{ vx_spin_unlock(&m->state); }}\n"
                    );
                }
                Type::Job(elem) if elem != TypePool::VOID => {
                    let name = format!("vx_job_wait__{}", self.c_type_ident(elem));
                    if !seen.insert(name.clone()) {
                        continue;
                    }
                    let ec = self.c_type(elem);
                    let _ = write!(
                        s,
                        "\n[[maybe_unused]] static inline {ec} {name}(vx_job* j) {{\n    vx_job_wait(j);\n    {ec} r = *({ec}*)j->result;\n    vx_job_release(j);\n    return r;\n}}\n"
                    );
                }
                _ => {}
            }
        }
        s
    }

    /// The C expression for a local, honouring captures inside a lifted `parallel for` body.
    pub(super) fn local_expr(&self, l: LocalId) -> String {
        self.local_override.get(&l).cloned().unwrap_or_else(|| local_name(&self.sema.local(l).name))
    }

    /// `ctx.name` → `vx_ctx.mod_name` (`ctx.temp` → the lazily created per-thread arena slot).
    pub(super) fn ctx_field_expr(&self, i: u32) -> String {
        if i == 0 { "(*vx_ctx_temp_slot())".into() } else { format!("vx_ctx.{}", self.sema.ctx_fields[i as usize].c_name) }
    }

    /// Struct member that points at a captured local (`const T* x` / `T* x`).
    fn capture_member(&self, l: LocalId) -> String {
        let info = self.sema.local(l);
        let name = local_name(&info.name);
        if self.sema.types.is_lenient(info.ty) {
            return format!("void* {name}");
        }
        let base = self.c_type(info.ty);
        if info.mutable {
            format!("{base}* {name}")
        } else if self.is_ptr_like(info.ty) {
            format!("{base} const* {name}")
        } else {
            format!("const {base}* {name}")
        }
    }

    /// `parallel for`: the body is lifted into `vx_par_<id>(ctx, chunk, begin, end)`; captured outer locals are
    /// reached through pointers in a context struct, `reduce` variables get one partial per chunk.
    pub(super) fn par_for(&mut self, s: StmtId, kind: &ForKind, body: StmtId) {
        let Some(info) = self.sema.par_fors.get(&s).cloned() else { return };
        let id = s.0;
        let reduce_locals: Vec<LocalId> = info.reduce.iter().map(|r| r.1).collect();
        let mut caps: Vec<LocalId> = Vec::new();
        let sema = self.sema;
        self.ast.walk_stmt(body, &mut |e| {
            if let Res::Local(l) = sema.expr_res[e.idx()]
                && l.0 < info.first_local
                && !reduce_locals.contains(&l)
                && !caps.contains(&l)
            {
                caps.push(l);
            }
        });
        let pc = format!("_vx_pc_{id}");
        let ctx_ty = format!("vx_par_ctx_{id}");
        let fn_name = format!("vx_par_{id}");

        // Caller-side setup, evaluated in the caller's context.
        let mut setup: Vec<String> = Vec::new();
        let mut members: Vec<String> = caps.iter().map(|l| self.capture_member(*l)).collect();
        for &l in &caps {
            setup.push(format!("{pc}.{} = &{};", local_name(&self.sema.local(l).name), self.wrap_local(l)));
        }
        let fl = self.sema.for_locals.get(&s).cloned();
        let count: String;
        // Per-iteration bindings inside the lifted loop.
        let mut bindings: Vec<String> = Vec::new();
        match kind {
            ForKind::Range { var, start, end } => {
                let vty = fl.map(|f| self.sema.local(f.var).ty).unwrap_or(TypePool::INT);
                let ct = self.c_type(vty);
                members.push(format!("{ct} vx_start"));
                members.push(format!("{ct} vx_end"));
                let st = self.expr(*start);
                let en = self.expr(*end);
                setup.push(format!("{pc}.vx_start = {st};"));
                setup.push(format!("{pc}.vx_end = {en};"));
                count = format!("{pc}.vx_end > {pc}.vx_start ? (size_t)({pc}.vx_end - {pc}.vx_start) : 0");
                bindings.push(format!("const {ct} {} = ({ct})(vx_cap->vx_start + ({ct})_vx_k);", local_name(&var.name)));
            }
            ForKind::Iter { index, var, by_ptr, mutable, iter } => {
                let it_ty = self.sema.ty(*iter);
                let base_ty = self.sema.types.pointee(it_ty).map(|p| p.0).unwrap_or(it_ty);
                let elem = match self.sema.types.get(base_ty) {
                    Type::Array { elem, .. } | Type::Slice { elem, .. } => *elem,
                    Type::String => TypePool::U8,
                    _ => TypePool::ERROR,
                };
                let ec = self.c_type(elem);
                let data_c = if *by_ptr && *mutable { format!("{ec}*") } else { format!("const {ec}*") };
                members.push(format!("{data_c} vx_data"));
                members.push("size_t vx_len".into());
                let it_s = self.expr(*iter);
                match self.sema.types.get(base_ty).clone() {
                    Type::Array { len, .. } => {
                        let arrow = if self.sema.types.is_ptr(it_ty) { "->" } else { "." };
                        setup.push(format!("{pc}.vx_data = ({it_s}){arrow}data;"));
                        setup.push(format!("{pc}.vx_len = {len};"));
                    }
                    _ => {
                        let deref = if self.sema.types.is_ptr(it_ty) { format!("(*({it_s}))") } else { format!("({it_s})") };
                        let tmp = self.fresh_tmp("ps");
                        setup.push(format!("const {} {tmp} = {deref};", self.c_type(base_ty)));
                        setup.push(format!("{pc}.vx_data = {tmp}.ptr;"));
                        setup.push(format!("{pc}.vx_len = {tmp}.len;"));
                    }
                }
                count = format!("{pc}.vx_len");
                if let Some(ix) = index {
                    bindings.push(format!("const size_t {} = _vx_k;", local_name(&ix.name)));
                }
                if let Some(fl) = fl {
                    let vty = self.sema.local(fl.var).ty;
                    let vdecl = self.decl(vty, false, &local_name(&var.name));
                    let amp = if *by_ptr { "&" } else { "" };
                    bindings.push(format!("{vdecl} = {amp}vx_cap->vx_data[_vx_k];"));
                }
            }
            ForKind::CStyle { .. } => return,
        }
        let mut red_init: Vec<String> = Vec::new();
        let mut red_store: Vec<String> = Vec::new();
        let mut red_combine: Vec<String> = Vec::new();
        for &(op, l) in &info.reduce {
            let linfo = self.sema.local(l).clone();
            let ct = self.c_type(linfo.ty);
            let name = local_name(&linfo.name);
            members.push(format!("{ct} vx_init_{}", l.0));
            members.push(format!("{ct} vx_red_{}[VX_PAR_MAX_CHUNKS]", l.0));
            let outer = self.local_expr(l);
            setup.push(format!("{pc}.vx_init_{} = {outer};", l.0));
            let identity = match op {
                ReduceOp::Add | ReduceOp::BitXor => "0".to_string(),
                ReduceOp::Mul => "1".to_string(),
                _ => format!("vx_cap->vx_init_{}", l.0),
            };
            red_init.push(format!("{ct} {name} = {identity};"));
            red_store.push(format!("vx_cap->vx_red_{}[vx_chunk] = {name};", l.0));
            let p = format!("{pc}.vx_red_{}[_vx_c]", l.0);
            red_combine.push(match op {
                ReduceOp::Add => format!("{outer} += {p};"),
                ReduceOp::Mul => format!("{outer} *= {p};"),
                ReduceOp::BitAnd => format!("{outer} &= {p};"),
                ReduceOp::BitOr => format!("{outer} |= {p};"),
                ReduceOp::BitXor => format!("{outer} ^= {p};"),
                ReduceOp::And => format!("{outer} = {outer} && {p};"),
                ReduceOp::Or => format!("{outer} = {outer} || {p};"),
                ReduceOp::Min => format!("if ({p} < {outer}) {outer} = {p};"),
                ReduceOp::Max => format!("if ({p} > {outer}) {outer} = {p};"),
            });
        }

        // The lifted function, emitted into `self.lifted` (placed before the enclosing function).
        let saved_out = std::mem::take(&mut self.out);
        let saved_indent = std::mem::replace(&mut self.indent, 0);
        let saved_defers = std::mem::take(&mut self.defers);
        let saved_groups = std::mem::take(&mut self.scope_groups);
        let mut over: HashMap<LocalId, String> = HashMap::new();
        for &l in &caps {
            over.insert(l, format!("(*vx_cap->{})", local_name(&self.sema.local(l).name)));
        }
        let saved_over = std::mem::replace(&mut self.local_override, over);
        let _ = writeln!(self.out, "\ntypedef struct {ctx_ty} {{");
        for m in &members {
            let _ = writeln!(self.out, "    {m};");
        }
        if members.is_empty() {
            self.out.push_str("    char vx_empty;\n");
        }
        let _ = writeln!(self.out, "}} {ctx_ty};\n");
        let _ = writeln!(self.out, "static void {fn_name}(void* vx_vctx, size_t vx_chunk, size_t vx_begin, size_t vx_end) {{");
        self.indent = 1;
        self.line(&format!("{ctx_ty}* const vx_cap = ({ctx_ty}*)vx_vctx;"));
        self.line("(void)vx_cap;");
        self.line("(void)vx_chunk;");
        for r in &red_init {
            self.line(r);
        }
        let cont_lbl = if self.stmt_contains_continue(body) && self.stmt_contains_defer(body) { Some(self.fresh_tmp("cont")) } else { None };
        self.line("for (size_t _vx_k = vx_begin; _vx_k < vx_end; _vx_k++) {");
        self.indent += 1;
        for b in &bindings {
            self.line(b);
        }
        self.indent -= 1;
        self.defers.push(DeferScope { items: Vec::new(), is_loop: false, continue_label: None, raw_exit: None });
        self.body_with_label(body, true, cont_lbl);
        self.defers.pop();
        self.line("}");
        for r in &red_store {
            self.line(r);
        }
        self.out.push_str("}\n");
        let text = std::mem::replace(&mut self.out, saved_out);
        self.lifted.push_str(&text);
        self.indent = saved_indent;
        self.defers = saved_defers;
        self.scope_groups = saved_groups;
        self.local_override = saved_over;

        // Caller side.
        self.line("{");
        self.indent += 1;
        self.line(&format!("{ctx_ty} {pc} = {{}};"));
        for st in &setup {
            self.line(st);
        }
        self.line(&format!("const size_t _vx_n_{id} = {count};"));
        self.line(&format!("const size_t _vx_nch_{id} = vx_par_chunks(_vx_n_{id});"));
        self.line(&format!("vx_parallel_for(_vx_n_{id}, _vx_nch_{id}, &{pc}, {fn_name});"));
        if !red_combine.is_empty() {
            self.line(&format!("for (size_t _vx_c = 0; _vx_c < _vx_nch_{id}; _vx_c++) {{"));
            self.indent += 1;
            for c in &red_combine {
                self.line(c);
            }
            self.indent -= 1;
            self.line("}");
        }
        self.indent -= 1;
        self.line("}");
    }

    /// A local as an lvalue operand for `&` (parenthesized when it is a capture).
    fn wrap_local(&self, l: LocalId) -> String {
        self.local_expr(l)
    }

    /// `scope { .. }`: a `vx_group` that every spawn inside joins; waited for on every exit (before defers).
    pub(super) fn scope_stmt(&mut self, s: StmtId, body: StmtId) {
        let g = format!("_vx_grp_{}", s.0);
        let stmts = match &self.ast.stmt(body).kind {
            StmtKind::Block(stmts) => stmts.clone(),
            _ => vec![body],
        };
        self.line("{");
        self.indent += 1;
        self.line(&format!("vx_group {g} = {{}};"));
        self.scope_groups.push(g.clone());
        self.defers.push(DeferScope { items: Vec::new(), is_loop: false, continue_label: None, raw_exit: Some(format!("vx_group_wait(&{g});")) });
        let terminated = self.stmts(&stmts);
        if !terminated {
            self.emit_scope_defers(self.defers.len() - 1);
        }
        self.defers.pop();
        self.scope_groups.pop();
        self.indent -= 1;
        self.line("}");
    }

    /// `spawn f(args)`: a per-site job struct (`vx_spawn_<id>`) holding the evaluated arguments and the result,
    /// a trampoline and a start function; the expression is the `vx_job*` handle.
    pub(super) fn spawn_expr(&mut self, e: ExprId, call: ExprId, discarded: bool) -> String {
        let Some(info) = self.sema.spawns.get(&e).copied() else { return "nullptr".into() };
        let finfo = self.sema.func(info.func).clone();
        let ExprKind::Call { callee, args, .. } = self.ast.expr(call).kind.clone() else { return "nullptr".into() };
        let mut vals: Vec<String> = Vec::new();
        if let Some(mc) = self.sema.method_calls.get(&call).copied() {
            let ExprKind::Field { base: recv, .. } = self.ast.expr(callee).kind else { return "nullptr".into() };
            vals.push(match mc.adjust {
                RecvAdjust::None => self.expr(recv),
                RecvAdjust::AddrOf | RecvAdjust::AddrOfMut => self.recv_addr(recv),
                RecvAdjust::Deref => format!("*{}", self.wrap(recv, 15)),
            });
        }
        for a in &args {
            vals.push(self.expr(*a));
        }
        let sname = format!("vx_spawn_{}", e.0);
        let void_ret = finfo.ret == TypePool::VOID;
        let mut text = format!("\ntypedef struct {sname} {{\n    vx_job job;\n");
        let mut params = Vec::new();
        let mut assigns = Vec::new();
        let mut call_args = Vec::new();
        for (i, p) in finfo.params.iter().enumerate() {
            let d = self.decl(p.ty, true, &format!("a{i}"));
            let _ = writeln!(text, "    {d};");
            params.push(d);
            assigns.push(format!("    vx_s->a{i} = a{i};\n"));
            call_args.push(format!("vx_s->a{i}"));
        }
        if !void_ret {
            let _ = writeln!(text, "    {} result;", self.c_type(finfo.ret));
        }
        let _ = writeln!(text, "}} {sname};");
        let assign = if void_ret { String::new() } else { "vx_s->result = ".into() };
        let _ = writeln!(
            text,
            "\nstatic void {sname}_run(vx_job* vx_j, size_t vx_chunk) {{\n    (void)vx_chunk;\n    {sname}* vx_s = ({sname}*)vx_j;\n    {assign}{}({});\n}}",
            finfo.c_name,
            call_args.join(", ")
        );
        let off = if void_ret { "0".to_string() } else { format!("offsetof({sname}, result)") };
        let extra = if params.is_empty() { String::new() } else { format!(", {}", params.join(", ")) };
        let _ = write!(
            text,
            "\nstatic vx_job* {sname}_start(vx_group* vx_g, uint32_t vx_flags{extra}) {{\n    {sname}* vx_s = ({sname}*)vx_job_new(sizeof({sname}), {off}, {sname}_run, vx_g, vx_flags);\n{}    vx_job_submit(&vx_s->job);\n    return &vx_s->job;\n}}\n",
            assigns.concat()
        );
        self.lifted.push_str(&text);
        let (group, flags) = match (info.scoped, self.scope_groups.last()) {
            (true, Some(g)) => (format!("&{g}"), "0"),
            _ if discarded => ("nullptr".to_string(), "VX_JOB_DETACHED | VX_JOB_AUTOFREE"),
            _ => ("nullptr".to_string(), "VX_JOB_DETACHED"),
        };
        let vals = if vals.is_empty() { String::new() } else { format!(", {}", vals.join(", ")) };
        format!("{sname}_start({group}, {flags}{vals})")
    }

    fn mem_order_of(&self, a: ExprId) -> Option<String> {
        match &self.ast.expr(a).kind {
            ExprKind::Field { name, .. } => Some(mem_order_c(&name.name)),
            _ => None,
        }
    }

    /// Lowering of atomic / mutex / job methods and `Parallel.*`.
    pub(super) fn concurrency_builtin(&mut self, e: ExprId, bc: BuiltinCall, recv: ExprId, args: &[ExprId]) -> Option<String> {
        let _ = e;
        let s = match bc {
            BuiltinCall::Atomic(op, t) => {
                // Mutating methods also work through read-only pointers (shared state); cast the `const` away.
                let p = self.recv_ptr(recv);
                let p = if op.mutates() { format!("(_Atomic({})*)({p})", self.c_type(t)) } else { p };
                let seq = mem_order_c("seq_cst");
                match op {
                    AtomicOp::Load => {
                        let o = args.first().and_then(|a| self.mem_order_of(*a)).unwrap_or(seq);
                        format!("atomic_load_explicit({p}, {o})")
                    }
                    AtomicOp::Store | AtomicOp::Exchange | AtomicOp::Fetch(_) => {
                        let v = self.expr(args[0]);
                        let o = args.get(1).and_then(|a| self.mem_order_of(*a)).unwrap_or(seq);
                        let f = match op {
                            AtomicOp::Store => "atomic_store_explicit".to_string(),
                            AtomicOp::Exchange => "atomic_exchange_explicit".to_string(),
                            AtomicOp::Fetch(name) => format!("atomic_fetch_{name}_explicit"),
                            _ => unreachable!(),
                        };
                        format!("{f}({p}, {v}, {o})")
                    }
                    AtomicOp::CompareExchange { weak } => {
                        let exp = self.expr(args[0]);
                        let des = self.expr(args[1]);
                        let succ = args.get(2).and_then(|a| self.mem_order_of(*a)).unwrap_or_else(|| seq.clone());
                        let fail = args.get(3).and_then(|a| self.mem_order_of(*a)).unwrap_or_else(|| match succ.as_str() {
                            "memory_order_acq_rel" => mem_order_c("acquire"),
                            "memory_order_release" => mem_order_c("relaxed"),
                            other => other.to_string(),
                        });
                        let kind = if weak { "weak" } else { "strong" };
                        format!("atomic_compare_exchange_{kind}_explicit({p}, {exp}, {des}, {succ}, {fail})")
                    }
                }
            }
            BuiltinCall::MutexLock(_) | BuiltinCall::MutexTryLock(_) | BuiltinCall::MutexUnlock(_) => {
                let mt = self.sema.types.pointee(self.sema.ty(recv)).map(|p| p.0).unwrap_or_else(|| self.sema.ty(recv));
                let mc = self.c_type(mt);
                let p = self.recv_ptr(recv);
                let f = match bc {
                    BuiltinCall::MutexLock(_) => "lock",
                    BuiltinCall::MutexTryLock(_) => "try_lock",
                    _ => "unlock",
                };
                format!("{mc}_{f}(({mc}*)({p}))")
            }
            BuiltinCall::JobWait(t) => {
                let j = self.expr(recv);
                if t == TypePool::VOID { format!("vx_job_wait_void({j})") } else { format!("vx_job_wait__{}({j})", self.c_type_ident(t)) }
            }
            BuiltinCall::JobDone(_) => format!("vx_job_done({})", self.expr(recv)),
            BuiltinCall::ParWorkerCount => "vx_par_worker_count()".into(),
            BuiltinCall::ParSetWorkerCount => format!("vx_par_set_worker_count({})", self.expr(args[0])),
            _ => return None,
        };
        Some(s)
    }
}

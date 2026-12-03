/* vx_gc.h: the tiny conservative mark-and-sweep collector behind `std.gc` and `gc module` programs.
 *
 * - Allocation: zeroed blocks from the C heap, recorded in a block table. A collection runs when the
 *   bytes allocated since the last one exceed the live heap (at least 1 MiB).
 * - Roots: the calling thread's registers (via setjmp) and stack, plus the writable data segments of the
 *   executable (Linux: writable PT_LOAD segments from the auxiliary vector, macOS: __DATA sections,
 *   Windows: writable PE sections).
 * - Marking is conservative: every aligned word that points into a block keeps it alive, so interior
 *   pointers such as slices work. Blocks are scanned the same way.
 * - Single-threaded: only the collecting thread's stack is scanned, so `gc module` programs may not
 *   start threads (the compiler enforces it, E0955).
 *
 * The state is one shared definition across translation units (weak / selectany), because split debug
 * builds include this header in every unit.
 */
#ifndef VX_GC_RUNTIME_H
#define VX_GC_RUNTIME_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif
#if !defined(_WIN32) && !defined(_DEFAULT_SOURCE)
#define _DEFAULT_SOURCE
#endif
#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)
#define _DARWIN_C_SOURCE
#endif

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <malloc.h>
#elif defined(__APPLE__)
#include <pthread.h>
#include <mach-o/dyld.h>
#include <mach-o/getsect.h>
#else
#include <elf.h>
#include <sys/auxv.h>
#endif

#if defined(_WIN32)
#define VX_GC_SHARED __attribute__((selectany))
#else
#define VX_GC_SHARED __attribute__((weak))
#endif

typedef struct vx_gc_block {
    uintptr_t start;
    size_t size;
    bool mark;
    bool aligned;
} vx_gc_block;

typedef struct vx_gc_range {
    uintptr_t lo;
    uintptr_t hi;
} vx_gc_range;

typedef struct vx_gc_heap {
    vx_gc_block* blocks;
    size_t len;
    size_t cap;
    size_t sorted_len;
    uintptr_t lo;
    uintptr_t hi;
    uintptr_t* stack;
    size_t sp;
    size_t scap;
    vx_gc_range roots[64];
    size_t nroots;
    bool roots_ready;
    uintptr_t stack_bottom;
    size_t live_bytes;
    size_t since_collect;
    size_t collections;
    size_t total_allocated;
    bool disabled;
    bool collecting;
} vx_gc_heap;

VX_GC_SHARED vx_gc_heap vx_gc_state = {};

[[noreturn, maybe_unused]] static void vx_gc_fail(const char* msg) {
    fprintf(stderr, "gc: %s\n", msg);
    fflush(stderr);
    abort();
}

[[maybe_unused]] static void vx_gc_add_root(uintptr_t lo, uintptr_t hi) {
    vx_gc_heap* h = &vx_gc_state;
    if (hi <= lo || h->nroots >= sizeof h->roots / sizeof h->roots[0]) return;
    h->roots[h->nroots].lo = lo;
    h->roots[h->nroots].hi = hi;
    h->nroots += 1;
}

#if defined(_WIN32)
[[maybe_unused]] static void vx_gc_find_roots(void) {
    vx_gc_state.stack_bottom = (uintptr_t)((NT_TIB*)NtCurrentTeb())->StackBase;
    const uint8_t* base = (const uint8_t*)GetModuleHandleW(nullptr);
    const IMAGE_DOS_HEADER* dos = (const IMAGE_DOS_HEADER*)base;
    const IMAGE_NT_HEADERS* nt = (const IMAGE_NT_HEADERS*)(base + dos->e_lfanew);
    const IMAGE_SECTION_HEADER* sec = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++) {
        if (sec[i].Characteristics & IMAGE_SCN_MEM_WRITE) {
            uintptr_t lo = (uintptr_t)(base + sec[i].VirtualAddress);
            vx_gc_add_root(lo, lo + sec[i].Misc.VirtualSize);
        }
    }
}
#elif defined(__APPLE__)
[[maybe_unused]] static void vx_gc_find_roots(void) {
    vx_gc_state.stack_bottom = (uintptr_t)pthread_get_stackaddr_np(pthread_self());
    const struct mach_header_64* mh = (const struct mach_header_64*)_dyld_get_image_header(0);
    const char* sects[] = { "__data", "__bss", "__common" };
    for (size_t i = 0; i < sizeof sects / sizeof sects[0]; i++) {
        unsigned long size = 0;
        uint8_t* p = getsectiondata(mh, "__DATA", sects[i], &size);
        if (p) vx_gc_add_root((uintptr_t)p, (uintptr_t)p + size);
    }
}
#else
/* Data roots: the writable PT_LOAD segments of the executable (exactly .data + .bss), from the program
 * headers the kernel passes in the auxiliary vector. Stack bottom: the end of the [stack] mapping. */
#if UINTPTR_MAX > 0xffffffffu
typedef Elf64_Phdr vx_gc_phdr;
#else
typedef Elf32_Phdr vx_gc_phdr;
#endif
[[maybe_unused]] static void vx_gc_find_roots(void) {
    const vx_gc_phdr* ph = (const vx_gc_phdr*)getauxval(AT_PHDR);
    size_t n = (size_t)getauxval(AT_PHNUM);
    uintptr_t bias = 0;
    for (size_t i = 0; ph && i < n; i++) {
        if (ph[i].p_type == PT_PHDR) bias = (uintptr_t)ph - (uintptr_t)ph[i].p_vaddr;
    }
    for (size_t i = 0; ph && i < n; i++) {
        if (ph[i].p_type == PT_LOAD && (ph[i].p_flags & PF_W)) {
            uintptr_t lo = bias + (uintptr_t)ph[i].p_vaddr;
            vx_gc_add_root(lo, lo + (uintptr_t)ph[i].p_memsz);
        }
    }
    FILE* maps = fopen("/proc/self/maps", "r");
    if (!maps) vx_gc_fail("cannot read /proc/self/maps");
    char line[4608];
    while (fgets(line, sizeof line, maps)) {
        unsigned long long lo = 0, hi = 0;
        if (sscanf(line, "%llx-%llx", &lo, &hi) == 2 && strstr(line, "[stack]")) {
            vx_gc_state.stack_bottom = (uintptr_t)hi;
            break;
        }
    }
    fclose(maps);
}
#endif

[[maybe_unused]] static int vx_gc_cmp(const void* a, const void* b) {
    uintptr_t x = ((const vx_gc_block*)a)->start, y = ((const vx_gc_block*)b)->start;
    return x < y ? -1 : x > y;
}

/* Index of the block containing `p`, or SIZE_MAX. One-past-the-end pointers do not count: allocator
 * metadata (e.g. musl's group headers) often points right behind a block, and no Vex value needs them. */
[[maybe_unused]] static size_t vx_gc_find(uintptr_t p) {
    vx_gc_heap* h = &vx_gc_state;
    if (p < h->lo || p >= h->hi) return SIZE_MAX;
    size_t lo = 0, hi = h->len;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (h->blocks[mid].start <= p) lo = mid + 1; else hi = mid;
    }
    if (lo == 0) return SIZE_MAX;
    vx_gc_block* b = &h->blocks[lo - 1];
    return p < b->start + b->size ? lo - 1 : SIZE_MAX;
}

[[maybe_unused]] static void vx_gc_push(size_t i) {
    vx_gc_heap* h = &vx_gc_state;
    if (h->sp == h->scap) {
        size_t cap = h->scap ? h->scap * 2 : 256;
        uintptr_t* s = (uintptr_t*)realloc(h->stack, cap * sizeof *s);
        if (!s) vx_gc_fail("out of memory while marking");
        h->stack = s;
        h->scap = cap;
    }
    h->stack[h->sp++] = i;
}

[[maybe_unused]] static void vx_gc_scan(uintptr_t lo, uintptr_t hi) {
    vx_gc_heap* h = &vx_gc_state;
    uintptr_t self_lo = (uintptr_t)&vx_gc_state, self_hi = self_lo + sizeof vx_gc_state;
    lo = (lo + sizeof(uintptr_t) - 1) & ~(uintptr_t)(sizeof(uintptr_t) - 1);
    for (uintptr_t p = lo; p + sizeof(uintptr_t) <= hi; p += sizeof(uintptr_t)) {
        if (p >= self_lo && p < self_hi) continue;
        uintptr_t v;
        memcpy(&v, (const void*)p, sizeof v);
        size_t i = vx_gc_find(v);
        if (i != SIZE_MAX && !h->blocks[i].mark) {
            h->blocks[i].mark = true;
            vx_gc_push(i);
        }
    }
}

[[gnu::noinline, maybe_unused]] static void vx_gc_mark_stack(void) {
    jmp_buf regs;
    setjmp(regs);
    volatile uintptr_t here = (uintptr_t)&regs;
    vx_gc_scan((uintptr_t)&regs, (uintptr_t)&regs + sizeof regs);
    uintptr_t top = here;
    if (vx_gc_state.stack_bottom > top) vx_gc_scan(top, vx_gc_state.stack_bottom);
}

/* Runs a full collection now. */
[[maybe_unused]] static void vx_gc_collect(void) {
    vx_gc_heap* h = &vx_gc_state;
    if (h->collecting) return;
    h->collecting = true;
    if (!h->roots_ready) {
        vx_gc_find_roots();
        h->roots_ready = true;
    }
    if (h->sorted_len != h->len) {
        qsort(h->blocks, h->len, sizeof *h->blocks, vx_gc_cmp);
        h->sorted_len = h->len;
    }
    vx_gc_mark_stack();
    for (size_t r = 0; r < h->nroots; r++) vx_gc_scan(h->roots[r].lo, h->roots[r].hi);
    while (h->sp > 0) {
        vx_gc_block* b = &h->blocks[h->stack[--h->sp]];
        vx_gc_scan(b->start, b->start + b->size);
    }
    size_t kept = 0;
    h->live_bytes = 0;
    h->lo = UINTPTR_MAX;
    h->hi = 0;
    for (size_t i = 0; i < h->len; i++) {
        vx_gc_block b = h->blocks[i];
        if (!b.mark) {
#if defined(_WIN32)
            if (b.aligned) _aligned_free((void*)b.start); else free((void*)b.start);
#else
            free((void*)b.start);
#endif
            continue;
        }
        b.mark = false;
        h->live_bytes += b.size;
        if (b.start < h->lo) h->lo = b.start;
        if (b.start + b.size > h->hi) h->hi = b.start + b.size;
        h->blocks[kept++] = b;
    }
    h->len = kept;
    h->sorted_len = kept;
    h->since_collect = 0;
    h->collections += 1;
    h->collecting = false;
}

/* `size` zeroed bytes aligned to `align` (a power of two), or null when out of memory. */
[[maybe_unused]] static void* vx_gc_alloc(size_t size, size_t align) {
    vx_gc_heap* h = &vx_gc_state;
    if (size == 0) size = 1;
    size_t threshold = h->live_bytes > ((size_t)1 << 20) ? h->live_bytes : ((size_t)1 << 20);
    if (!h->disabled && h->since_collect + size > threshold) vx_gc_collect();
    if (h->len == h->cap) {
        size_t cap = h->cap ? h->cap * 2 : 1024;
        vx_gc_block* nb = (vx_gc_block*)realloc(h->blocks, cap * sizeof *nb);
        if (!nb) return nullptr;
        h->blocks = nb;
        h->cap = cap;
    }
    void* p;
    bool aligned = align > 2 * sizeof(size_t);
    if (!aligned) {
        p = calloc(1, size);
    } else {
#if defined(_WIN32)
        p = _aligned_malloc(size, align);
#else
        size_t rounded = (size + align - 1) & ~(align - 1);
        p = aligned_alloc(align, rounded);
#endif
        if (p) memset(p, 0, size);
    }
    if (!p) return nullptr;
    uintptr_t a = (uintptr_t)p;
    if (h->len == 0 || a < h->lo) h->lo = a;
    if (a + size > h->hi) h->hi = a + size;
    /* Appending in address order keeps the table sorted without a qsort. */
    if (h->sorted_len == h->len && (h->len == 0 || h->blocks[h->len - 1].start < a)) h->sorted_len += 1;
    h->blocks[h->len++] = (vx_gc_block){ .start = a, .size = size, .mark = false, .aligned = aligned };
    h->since_collect += size;
    h->total_allocated += size;
    return p;
}

[[maybe_unused]] static size_t vx_gc_live_bytes(void) { return vx_gc_state.live_bytes; }
[[maybe_unused]] static size_t vx_gc_heap_bytes(void) {
    size_t n = 0;
    for (size_t i = 0; i < vx_gc_state.len; i++) n += vx_gc_state.blocks[i].size;
    return n;
}
[[maybe_unused]] static size_t vx_gc_block_count(void) { return vx_gc_state.len; }
[[maybe_unused]] static size_t vx_gc_collections(void) { return vx_gc_state.collections; }
[[maybe_unused]] static size_t vx_gc_total_allocated(void) { return vx_gc_state.total_allocated; }
[[maybe_unused]] static void vx_gc_set_enabled(bool on) { vx_gc_state.disabled = !on; }

#endif

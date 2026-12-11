/* vx_checked_heap.h: the debugging heap behind `HeapAllocator` when the build define `VEX_CHECKED_HEAP`
 * is set (`-D VEX_CHECKED_HEAP`).
 *
 * - Every block gets a 16-byte header right before the returned memory: a magic word (live or freed) and
 *   the block's size. New blocks are filled with 0xCD so reads of uninitialized memory stand out.
 * - `free` checks the header (double free, foreign pointer, wrong size), fills the block with 0xDE and
 *   never returns it to the C heap, so a stale pointer keeps pointing at poison instead of at reused
 *   memory: a pointer loaded from freed memory is 0xDEDEDEDE..., which faults when followed.
 * - Memory is never reused: meant for debug and test runs, not for long-running or RAM-constrained programs.
 *
 * Stateless, so it is safe from any thread and in every translation unit.
 */
#ifndef VX_CHECKED_HEAP_H
#define VX_CHECKED_HEAP_H

#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

#define VX_CHECKED_HEAP_LIVE UINT64_C(0x5658484541504c56)
#define VX_CHECKED_HEAP_FREED UINT64_C(0x5658484541504644)

/* `size` bytes aligned to `align` (a power of two), or null when out of memory. */
static inline void* vx_checked_heap_alloc(size_t size, size_t align) {
    size_t a = align < 16 ? 16 : align;
    if (size > SIZE_MAX - a - 16) return nullptr;
    unsigned char* raw = (unsigned char*)malloc(size + a + 16);
    if (raw == nullptr) return nullptr;
    uintptr_t user = ((uintptr_t)raw + 16 + (a - 1)) & ~(uintptr_t)(a - 1);
    unsigned char* p = raw + (user - (uintptr_t)raw);
    uint64_t hdr[2] = { VX_CHECKED_HEAP_LIVE, (uint64_t)size };
    memcpy(p - 16, hdr, sizeof hdr);
    memset(p, 0xCD, size);
    return p;
}

/* Poisons the block at `p` of `size` bytes. Returns 0, or 1 for a block freed before, 2 for memory this
 * heap did not hand out, 3 for a size that differs from the allocation. */
static inline int vx_checked_heap_free(void* p, size_t size) {
    unsigned char* b = (unsigned char*)p;
    uint64_t hdr[2];
    memcpy(hdr, b - 16, sizeof hdr);
    if (hdr[0] == VX_CHECKED_HEAP_FREED) return 1;
    if (hdr[0] != VX_CHECKED_HEAP_LIVE) return 2;
    if (hdr[1] != (uint64_t)size) return 3;
    hdr[0] = VX_CHECKED_HEAP_FREED;
    memcpy(b - 16, hdr, sizeof hdr);
    memset(b, 0xDE, size);
    return 0;
}

#endif

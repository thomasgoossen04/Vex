#ifndef VX_WEB_FETCH_H
#define VX_WEB_FETCH_H

#include <stddef.h>
#include <stdint.h>

/*
 * Browser transport for `web.rpc.call` on wasm32 targets. The embedding page provides the import
 * `env.vex_fetch(url, url_len, body, body_len, out, out_cap, status_out) -> bytes_written`
 * (a thin wrapper over `fetch`, returning -1 on network failure or when `out` is too small).
 * On every other target the call is never made (in-process dispatch is used), and this stub
 * reports failure.
 */
#if defined(__wasm__)
__attribute__((import_module("env"), import_name("vex_fetch")))
extern int32_t vx_host_fetch(
    const uint8_t* url, size_t url_len,
    const uint8_t* body, size_t body_len,
    uint8_t* out, size_t out_cap,
    int32_t* status_out);
#else
static inline int32_t vx_host_fetch(
    const uint8_t* url, size_t url_len,
    const uint8_t* body, size_t body_len,
    uint8_t* out, size_t out_cap,
    int32_t* status_out)
{
    (void)url; (void)url_len; (void)body; (void)body_len; (void)out; (void)out_cap;
    if (status_out != nullptr) *status_out = 0;
    return -1;
}
#endif

#endif

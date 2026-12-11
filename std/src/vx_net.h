#ifndef VX_NET_H
#define VX_NET_H

// Portable BSD-socket shim for `std.net`. Sockets are passed as int64_t handles (-1 = invalid).
// Addresses are flat: family (4 or 6), 16 address bytes (IPv4 uses the first 4), port in host byte
// order, IPv6 scope id. Every failing call returns -1 (or false) with `errno` set; on Windows the
// Winsock error is translated to the matching errno value.

// vx_sys.h comes first: it sets feature macros (`_CRT_RAND_S`) before any system header and
// includes <windows.h> with WIN32_LEAN_AND_MEAN, which keeps the old <winsock.h> out.
#include "vx_sys.h"

#if defined(_WIN32)
#include <winsock2.h>
#include <ws2tcpip.h>
#include <stdatomic.h>
#endif

#if !defined(_WIN32)
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <poll.h>
#endif

#if defined(_WIN32)
typedef SOCKET vx_sock_t;
#define VX_BAD_SOCK INVALID_SOCKET
#else
typedef int vx_sock_t;
#define VX_BAD_SOCK (-1)
#endif

static inline vx_sock_t vx_net_sock(int64_t h) { return (vx_sock_t)h; }

// Translates the last socket error into errno (Windows) so `io.last_os_error()` can map it.
static inline void vx_net_set_errno(void) {
#if defined(_WIN32)
    int e = WSAGetLastError();
    switch (e) {
    case WSAECONNREFUSED: errno = ECONNREFUSED; break;
    case WSAECONNRESET: errno = ECONNRESET; break;
    case WSAECONNABORTED: errno = ECONNABORTED; break;
    case WSAENOTCONN: errno = ENOTCONN; break;
    case WSAEADDRINUSE: errno = EADDRINUSE; break;
    case WSAEADDRNOTAVAIL: errno = EADDRNOTAVAIL; break;
    case WSAEWOULDBLOCK: errno = EWOULDBLOCK; break;
    case WSAEINPROGRESS: errno = EINPROGRESS; break;
    case WSAETIMEDOUT: errno = ETIMEDOUT; break;
    case WSAEHOSTUNREACH: errno = EHOSTUNREACH; break;
    case WSAENETUNREACH: errno = ENETUNREACH; break;
    case WSAEACCES: errno = EACCES; break;
    case WSAEINVAL: errno = EINVAL; break;
    case WSAEINTR: errno = EINTR; break;
    case WSAESHUTDOWN: errno = EPIPE; break;
    default: errno = EIO; break;
    }
#endif
}

// One-time network initialization (WSAStartup on Windows). Safe to call repeatedly.
static inline bool vx_net_init(void) {
#if defined(_WIN32)
    static atomic_int state = 0; // 0 = not started, 1 = ok, 2 = failed
    int s = atomic_load(&state);
    if (s == 0) {
        WSADATA data;
        int r = WSAStartup(MAKEWORD(2, 2), &data);
        int want = 0;
        atomic_compare_exchange_strong(&state, &want, r == 0 ? 1 : 2);
        s = atomic_load(&state);
    }
    if (s != 1) { errno = EIO; return false; }
    return true;
#else
    return true;
#endif
}

static inline socklen_t vx_net_fill(struct sockaddr_storage* ss, int family, const uint8_t* addr, uint16_t port, uint32_t scope) {
    memset(ss, 0, sizeof(*ss));
    if (family == 4) {
        struct sockaddr_in* a = (struct sockaddr_in*)ss;
        a->sin_family = AF_INET;
        a->sin_port = htons(port);
        memcpy(&a->sin_addr, addr, 4);
        return (socklen_t)sizeof(*a);
    }
    struct sockaddr_in6* a = (struct sockaddr_in6*)ss;
    a->sin6_family = AF_INET6;
    a->sin6_port = htons(port);
    memcpy(&a->sin6_addr, addr, 16);
    a->sin6_scope_id = scope;
    return (socklen_t)sizeof(*a);
}

static inline bool vx_net_read_addr(const struct sockaddr_storage* ss, int32_t* family, uint8_t* addr, uint16_t* port, uint32_t* scope) {
    memset(addr, 0, 16);
    *scope = 0;
    if (ss->ss_family == AF_INET) {
        const struct sockaddr_in* a = (const struct sockaddr_in*)ss;
        *family = 4;
        memcpy(addr, &a->sin_addr, 4);
        *port = ntohs(a->sin_port);
        return true;
    }
    if (ss->ss_family == AF_INET6) {
        const struct sockaddr_in6* a = (const struct sockaddr_in6*)ss;
        *family = 6;
        memcpy(addr, &a->sin6_addr, 16);
        *port = ntohs(a->sin6_port);
        *scope = a->sin6_scope_id;
        return true;
    }
    errno = EINVAL;
    return false;
}

// kind: 1 = TCP stream, 2 = UDP datagram.
#if defined(_WIN32)
// Winsock sockets are inheritable by default, so every child process would hold a copy of each open
// connection and keep it open after we close it.
static inline void vx_net_no_inherit(vx_sock_t s) {
    SetHandleInformation((HANDLE)s, HANDLE_FLAG_INHERIT, 0);
}
#endif

static inline int vx_net_socket(int family, int kind, int64_t* out) {
    if (!vx_net_init()) return -1;
    int af = family == 4 ? AF_INET : AF_INET6;
    vx_sock_t s = socket(af, kind == 1 ? SOCK_STREAM : SOCK_DGRAM, kind == 1 ? IPPROTO_TCP : IPPROTO_UDP);
    if (s == VX_BAD_SOCK) { vx_net_set_errno(); return -1; }
#if defined(_WIN32)
    vx_net_no_inherit(s);
#endif
#if defined(SO_NOSIGPIPE)
    int one = 1;
    setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof(one));
#endif
    *out = (int64_t)s;
    return 0;
}

static inline void vx_net_close(int64_t h) {
#if defined(_WIN32)
    closesocket(vx_net_sock(h));
#else
    close(vx_net_sock(h));
#endif
}

static inline int vx_net_setopt_int(int64_t h, int level, int opt, int value) {
    if (setsockopt(vx_net_sock(h), level, opt, (const char*)&value, sizeof(value)) != 0) {
        vx_net_set_errno();
        return -1;
    }
    return 0;
}

// Lets a restarted server rebind its port at once while still refusing a second live listener.
// Windows' SO_REUSEADDR would allow port stealing, so it uses SO_EXCLUSIVEADDRUSE instead.
static inline int vx_net_set_reuseaddr(int64_t h, bool on) {
#if defined(_WIN32)
    return vx_net_setopt_int(h, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, on ? 1 : 0);
#else
    return vx_net_setopt_int(h, SOL_SOCKET, SO_REUSEADDR, on ? 1 : 0);
#endif
}
static inline int vx_net_set_nodelay(int64_t h, bool on) { return vx_net_setopt_int(h, IPPROTO_TCP, TCP_NODELAY, on ? 1 : 0); }
static inline int vx_net_set_broadcast(int64_t h, bool on) { return vx_net_setopt_int(h, SOL_SOCKET, SO_BROADCAST, on ? 1 : 0); }
static inline int vx_net_set_v6only(int64_t h, bool on) { return vx_net_setopt_int(h, IPPROTO_IPV6, IPV6_V6ONLY, on ? 1 : 0); }

// Sets SO_RCVTIMEO (`recv`) or SO_SNDTIMEO to `ns` nanoseconds; 0 disables the timeout.
static inline int vx_net_set_timeout(int64_t h, bool recv, int64_t ns) {
    int opt = recv ? SO_RCVTIMEO : SO_SNDTIMEO;
#if defined(_WIN32)
    DWORD ms = ns <= 0 ? 0 : (DWORD)((ns + 999999) / 1000000);
    if (setsockopt(vx_net_sock(h), SOL_SOCKET, opt, (const char*)&ms, sizeof(ms)) != 0) { vx_net_set_errno(); return -1; }
#else
    struct timeval tv;
    if (ns <= 0) { tv.tv_sec = 0; tv.tv_usec = 0; }
    else {
        tv.tv_sec = (time_t)(ns / 1000000000LL);
        tv.tv_usec = (suseconds_t)((ns % 1000000000LL + 999) / 1000);
        if (tv.tv_sec == 0 && tv.tv_usec == 0) tv.tv_usec = 1;
    }
    if (setsockopt(vx_net_sock(h), SOL_SOCKET, opt, &tv, sizeof(tv)) != 0) return -1;
#endif
    return 0;
}

static inline int vx_net_set_nonblocking(int64_t h, bool on) {
#if defined(_WIN32)
    u_long mode = on ? 1 : 0;
    if (ioctlsocket(vx_net_sock(h), FIONBIO, &mode) != 0) { vx_net_set_errno(); return -1; }
    return 0;
#else
    int flags = fcntl(vx_net_sock(h), F_GETFL, 0);
    if (flags < 0) return -1;
    flags = on ? (flags | O_NONBLOCK) : (flags & ~O_NONBLOCK);
    return fcntl(vx_net_sock(h), F_SETFL, flags) == 0 ? 0 : -1;
#endif
}

static inline int vx_net_bind(int64_t h, int family, const uint8_t* addr, uint16_t port, uint32_t scope) {
    struct sockaddr_storage ss;
    socklen_t len = vx_net_fill(&ss, family, addr, port, scope);
    if (bind(vx_net_sock(h), (struct sockaddr*)&ss, len) != 0) {
#if defined(_WIN32)
        // A port held with SO_EXCLUSIVEADDRUSE makes a second bind fail with WSAEACCES.
        if (WSAGetLastError() == WSAEACCES) { errno = EADDRINUSE; return -1; }
#endif
        vx_net_set_errno();
        return -1;
    }
    return 0;
}

static inline int vx_net_listen(int64_t h, int backlog) {
    if (listen(vx_net_sock(h), backlog) != 0) { vx_net_set_errno(); return -1; }
    return 0;
}

static inline int vx_net_accept(int64_t h, int64_t* out) {
    for (int tries = 0; tries < 1024; tries++) {
        vx_sock_t s = accept(vx_net_sock(h), nullptr, nullptr);
        if (s != VX_BAD_SOCK) {
#if defined(_WIN32)
            vx_net_no_inherit(s);
#endif
#if defined(SO_NOSIGPIPE)
            int one = 1;
            setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof(one));
#endif
            *out = (int64_t)s;
            return 0;
        }
        vx_net_set_errno();
        if (errno != EINTR) return -1;
    }
    return -1;
}

// Connects, waiting at most `timeout_ns` (< 0 = no limit, the OS default).
static inline int vx_net_connect(int64_t h, int family, const uint8_t* addr, uint16_t port, uint32_t scope, int64_t timeout_ns) {
    struct sockaddr_storage ss;
    socklen_t len = vx_net_fill(&ss, family, addr, port, scope);
    vx_sock_t s = vx_net_sock(h);
    if (timeout_ns < 0) {
        if (connect(s, (struct sockaddr*)&ss, len) != 0) { vx_net_set_errno(); return -1; }
        return 0;
    }
    if (vx_net_set_nonblocking(h, true) != 0) return -1;
    int rc = connect(s, (struct sockaddr*)&ss, len);
    if (rc != 0) {
        vx_net_set_errno();
        if (errno != EINPROGRESS && errno != EWOULDBLOCK && errno != EAGAIN) { vx_net_set_nonblocking(h, false); return -1; }
        int ms = timeout_ns / 1000000 > 2000000000 ? 2000000000 : (int)((timeout_ns + 999999) / 1000000);
#if defined(_WIN32)
        WSAPOLLFD pfd = { s, POLLOUT, 0 };
        int pr = WSAPoll(&pfd, 1, ms);
#else
        struct pollfd pfd = { s, POLLOUT, 0 };
        int pr = poll(&pfd, 1, ms);
#endif
        if (pr == 0) { vx_net_set_nonblocking(h, false); errno = ETIMEDOUT; return -1; }
        if (pr < 0) { vx_net_set_errno(); vx_net_set_nonblocking(h, false); return -1; }
        int so_err = 0;
        socklen_t sl = (socklen_t)sizeof(so_err);
        getsockopt(s, SOL_SOCKET, SO_ERROR, (char*)&so_err, &sl);
        if (so_err != 0) {
#if defined(_WIN32)
            WSASetLastError(so_err);
            vx_net_set_errno();
#else
            errno = so_err;
#endif
            vx_net_set_nonblocking(h, false);
            return -1;
        }
    }
    return vx_net_set_nonblocking(h, false);
}

// Waits until `h` is readable (data, EOF or an error to report), at most `timeout_ns` (< 0 = no
// limit). Returns 1 when readable, 0 on timeout, -1 on error.
static inline int vx_net_wait_readable(int64_t h, int64_t timeout_ns) {
    vx_sock_t s = vx_net_sock(h);
    int ms = -1;
    if (timeout_ns >= 0) ms = timeout_ns / 1000000 > 2000000000 ? 2000000000 : (int)((timeout_ns + 999999) / 1000000);
#if defined(_WIN32)
    WSAPOLLFD pfd = { s, POLLRDNORM, 0 };
    int pr = WSAPoll(&pfd, 1, ms);
#else
    struct pollfd pfd = { s, POLLIN, 0 };
    int pr;
    do { pr = poll(&pfd, 1, ms); } while (pr < 0 && errno == EINTR);
#endif
    if (pr < 0) { vx_net_set_errno(); return -1; }
    return pr > 0 ? 1 : 0;
}

static inline int vx_net_send(int64_t h, const uint8_t* buf, size_t len, int64_t* out_n) {
    int cap = len > 0x7fffffff ? 0x7fffffff : (int)len;
#if defined(MSG_NOSIGNAL)
    int flags = MSG_NOSIGNAL;
#else
    int flags = 0;
#endif
    for (int tries = 0; tries < 1024; tries++) {
        long n = (long)send(vx_net_sock(h), (const char*)buf, cap, flags);
        if (n >= 0) { *out_n = (int64_t)n; return 0; }
        vx_net_set_errno();
        if (errno != EINTR) return -1;
    }
    return -1;
}

static inline int vx_net_recv(int64_t h, uint8_t* buf, size_t len, int64_t* out_n) {
    int cap = len > 0x7fffffff ? 0x7fffffff : (int)len;
    for (int tries = 0; tries < 1024; tries++) {
        long n = (long)recv(vx_net_sock(h), (char*)buf, cap, 0);
        if (n >= 0) { *out_n = (int64_t)n; return 0; }
        vx_net_set_errno();
        if (errno != EINTR) return -1;
    }
    return -1;
}

static inline int vx_net_sendto(int64_t h, const uint8_t* buf, size_t len, int family, const uint8_t* addr, uint16_t port, uint32_t scope, int64_t* out_n) {
    struct sockaddr_storage ss;
    socklen_t sl = vx_net_fill(&ss, family, addr, port, scope);
    int cap = len > 0x7fffffff ? 0x7fffffff : (int)len;
    for (int tries = 0; tries < 1024; tries++) {
        long n = (long)sendto(vx_net_sock(h), (const char*)buf, cap, 0, (struct sockaddr*)&ss, sl);
        if (n >= 0) { *out_n = (int64_t)n; return 0; }
        vx_net_set_errno();
        if (errno != EINTR) return -1;
    }
    return -1;
}

static inline int vx_net_recvfrom(int64_t h, uint8_t* buf, size_t len, int64_t* out_n, int32_t* family, uint8_t* addr, uint16_t* port, uint32_t* scope) {
    int cap = len > 0x7fffffff ? 0x7fffffff : (int)len;
    for (int tries = 0; tries < 1024; tries++) {
        struct sockaddr_storage ss;
        socklen_t sl = (socklen_t)sizeof(ss);
        memset(&ss, 0, sizeof(ss));
        long n = (long)recvfrom(vx_net_sock(h), (char*)buf, cap, 0, (struct sockaddr*)&ss, &sl);
        if (n >= 0) {
            *out_n = (int64_t)n;
            return vx_net_read_addr(&ss, family, addr, port, scope) ? 0 : -1;
        }
        vx_net_set_errno();
        if (errno != EINTR) return -1;
    }
    return -1;
}

// how: 0 = read, 1 = write, 2 = both.
static inline int vx_net_shutdown(int64_t h, int how) {
#if defined(_WIN32)
    int w = how == 0 ? SD_RECEIVE : (how == 1 ? SD_SEND : SD_BOTH);
#else
    int w = how == 0 ? SHUT_RD : (how == 1 ? SHUT_WR : SHUT_RDWR);
#endif
    if (shutdown(vx_net_sock(h), w) != 0) { vx_net_set_errno(); return -1; }
    return 0;
}

// which: 0 = local address, 1 = peer address.
static inline int vx_net_addr_of(int64_t h, int which, int32_t* family, uint8_t* addr, uint16_t* port, uint32_t* scope) {
    struct sockaddr_storage ss;
    socklen_t sl = (socklen_t)sizeof(ss);
    memset(&ss, 0, sizeof(ss));
    int rc = which == 0 ? getsockname(vx_net_sock(h), (struct sockaddr*)&ss, &sl)
                        : getpeername(vx_net_sock(h), (struct sockaddr*)&ss, &sl);
    if (rc != 0) { vx_net_set_errno(); return -1; }
    return vx_net_read_addr(&ss, family, addr, port, scope) ? 0 : -1;
}

// Resolves `host` (NUL-terminated) to at most `max` addresses written as 16-byte records into
// `addrs` with their families and scope ids. Returns the number found, or -1 (errno = ENOENT when
// the name does not exist, EAGAIN on a temporary failure, EIO otherwise).
static inline int vx_net_resolve(const char* host, uint8_t* addrs, int32_t* families, uint32_t* scopes, int max) {
    if (!vx_net_init()) return -1;
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo* res = nullptr;
    int rc = getaddrinfo(host, nullptr, &hints, &res);
    if (rc != 0) {
        if (rc == EAI_NONAME) errno = ENOENT;
#if defined(EAI_NODATA) && EAI_NODATA != EAI_NONAME
        else if (rc == EAI_NODATA) errno = ENOENT;
#endif
        else if (rc == EAI_AGAIN) errno = EAGAIN;
        else errno = EIO;
        return -1;
    }
    int n = 0;
    for (struct addrinfo* p = res; p != nullptr && n < max; p = p->ai_next) {
        if (p->ai_family != AF_INET && p->ai_family != AF_INET6) continue;
        struct sockaddr_storage ss;
        memset(&ss, 0, sizeof(ss));
        memcpy(&ss, p->ai_addr, (size_t)p->ai_addrlen);
        uint16_t port = 0;
        if (vx_net_read_addr(&ss, &families[n], &addrs[n * 16], &port, &scopes[n])) n++;
    }
    freeaddrinfo(res);
    return n;
}

// Parses a textual IPv4 (family 4) or IPv6 (family 6) address. Returns true on success.
static inline bool vx_net_pton(int family, const char* text, uint8_t* out) {
    vx_net_init();
    memset(out, 0, 16);
    return inet_pton(family == 4 ? AF_INET : AF_INET6, text, out) == 1;
}

// Formats an IPv4 / IPv6 address into `buf` (NUL-terminated). Returns the text length or -1.
static inline int vx_net_ntop(int family, const uint8_t* addr, char* buf, size_t cap) {
    vx_net_init();
    if (inet_ntop(family == 4 ? AF_INET : AF_INET6, addr, buf, (socklen_t)cap) == nullptr) return -1;
    return (int)strlen(buf);
}

#endif

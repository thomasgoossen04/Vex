#ifndef VX_HANDOFF_H
#define VX_HANDOFF_H

// Passing a listening socket to a new process, for `update.apply.handoff`.
//
// Unix: the descriptor is simply inherited across exec, so the child only needs its number.
// Windows: the parent describes the socket for the child's process id (WSADuplicateSocket) and sends
// that description over the child's stdin.

#include "vx_net.h"

#if !defined(_WIN32)
#include <unistd.h>
#endif

static inline size_t vx_handoff_info_size(void) {
#if defined(_WIN32)
    return sizeof(WSAPROTOCOL_INFOA);
#else
    return 0;
#endif
}

// Writes the description of `sock` for process `pid` into `out` (vx_handoff_info_size bytes).
static inline bool vx_handoff_export(int64_t sock, int64_t pid, uint8_t* out) {
#if defined(_WIN32)
    return WSADuplicateSocketA(vx_net_sock(sock), (DWORD)pid, (LPWSAPROTOCOL_INFOA)(void*)out) == 0;
#else
    (void)sock; (void)pid; (void)out;
    return false;
#endif
}

// Windows: reads the description from stdin and opens the socket. -1 on failure.
static inline int64_t vx_handoff_import(void) {
#if defined(_WIN32)
    WSAPROTOCOL_INFOA info;
    uint8_t* p = (uint8_t*)&info;
    size_t got = 0;
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE);
    while (got < sizeof(info)) {
        DWORD n = 0;
        if (!ReadFile(in, p + got, (DWORD)(sizeof(info) - got), &n, nullptr) || n == 0) return -1;
        got += n;
    }
    if (!vx_net_init()) return -1;
    SOCKET s = WSASocketA(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &info, 0, WSA_FLAG_OVERLAPPED);
    if (s == INVALID_SOCKET) return -1;
    vx_net_no_inherit(s);
    return (int64_t)s;
#else
    return -1;
#endif
}

// Whether `fd` is a stream socket that is listening.
static inline bool vx_handoff_is_listener(int64_t fd) {
#if defined(_WIN32)
    (void)fd;
    return true;
#else
    int value = 0;
    socklen_t len = sizeof(value);
    if (getsockopt((int)fd, SOL_SOCKET, SO_TYPE, &value, &len) != 0 || value != SOCK_STREAM) return false;
#if defined(SO_ACCEPTCONN) && !defined(__APPLE__)
    len = sizeof(value);
    if (getsockopt((int)fd, SOL_SOCKET, SO_ACCEPTCONN, &value, &len) != 0 || value == 0) return false;
#endif
    return true;
#endif
}

// Closes every descriptor above stderr except `keep`: the child inherited the parent's open files and
// connections, and a connection stays open until every process holding it closed it.
static inline void vx_handoff_close_others(int64_t keep) {
#if defined(_WIN32)
    (void)keep;
#else
    long max = sysconf(_SC_OPEN_MAX);
    if (max < 0 || max > 65536) max = 65536;
    for (int fd = 3; fd < (int)max; fd++) {
        if (fd != (int)keep) close(fd);
    }
#endif
}

#endif

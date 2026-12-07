#ifndef VX_STATS_H
#define VX_STATS_H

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
#include <errno.h>

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef PSAPI_VERSION
#define PSAPI_VERSION 2
#endif
#include <windows.h>
#include <psapi.h>
#elif defined(__APPLE__)
#include <unistd.h>
#include <dirent.h>
#include <sys/statvfs.h>
#include <sys/resource.h>
#include <sys/sysctl.h>
#include <mach/mach.h>
#include <mach/mach_host.h>
#include <mach/task_info.h>
#elif defined(__linux__)
#include <unistd.h>
#include <dirent.h>
#include <sys/statvfs.h>
#include <sys/resource.h>
#endif

typedef struct {
    uint64_t user_ticks;
    uint64_t system_ticks;
    uint64_t idle_ticks;
    uint64_t iowait_ticks;
    uint32_t logical_cpus;
    double load1;
    double load5;
    double load15;
} vx_cpu_stats_t;

typedef struct {
    uint64_t total_bytes;
    uint64_t available_bytes;
    uint64_t free_bytes;
    uint64_t used_bytes;
    uint64_t swap_total_bytes;
    uint64_t swap_free_bytes;
} vx_mem_stats_t;

typedef struct {
    uint64_t total_bytes;
    uint64_t free_bytes;
    uint64_t available_bytes;
    uint64_t used_bytes;
} vx_disk_stats_t;

typedef struct {
    uint64_t pid;
    uint64_t rss_bytes;
    uint64_t virtual_bytes;
    uint64_t user_time_us;
    uint64_t system_time_us;
    uint32_t open_fds;
} vx_process_stats_t;

#if defined(_WIN32)
static inline uint64_t vx_stats_filetime_u64(FILETIME ft) {
    return ((uint64_t)ft.dwHighDateTime << 32) | (uint64_t)ft.dwLowDateTime;
}
#endif

#if defined(__linux__) || defined(__APPLE__)
static inline uint32_t vx_stats_count_dir_entries(const char* path) {
    DIR* d = opendir(path);
    if (d == nullptr) return 0;
    uint32_t count = 0;
    struct dirent* ent = nullptr;
    while ((ent = readdir(d)) != nullptr) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        count += 1;
    }
    closedir(d);
    return count;
}
#endif

static inline bool vx_stats_cpu(vx_cpu_stats_t* out) {
    if (out == nullptr) {
        errno = EINVAL;
        return false;
    }
    memset(out, 0, sizeof(*out));
#if defined(__linux__)
    long ncpu = sysconf(_SC_NPROCESSORS_ONLN);
    out->logical_cpus = (ncpu > 0) ? (uint32_t)ncpu : 1;

    FILE* f = fopen("/proc/stat", "r");
    if (f == nullptr) return false;
    char line[512];
    bool ok = false;
    if (fgets(line, (int)sizeof(line), f) != nullptr) {
        unsigned long long user = 0, nice = 0, sys = 0, idle = 0, iowait = 0, irq = 0, softirq = 0, steal = 0;
        int n = sscanf(line, "cpu %llu %llu %llu %llu %llu %llu %llu %llu",
                       &user, &nice, &sys, &idle, &iowait, &irq, &softirq, &steal);
        if (n >= 4) {
            out->user_ticks = (uint64_t)(user + nice);
            out->system_ticks = (uint64_t)(sys + irq + softirq + steal);
            out->idle_ticks = (uint64_t)idle;
            out->iowait_ticks = (uint64_t)iowait;
            ok = true;
        }
    }
    fclose(f);
    if (!ok) {
        errno = EIO;
        return false;
    }
    FILE* lf = fopen("/proc/loadavg", "r");
    if (lf != nullptr) {
        double l1 = 0.0, l5 = 0.0, l15 = 0.0;
        if (fscanf(lf, "%lf %lf %lf", &l1, &l5, &l15) == 3) {
            out->load1 = l1;
            out->load5 = l5;
            out->load15 = l15;
        }
        fclose(lf);
    }
    return true;
#elif defined(__APPLE__)
    long ncpu = sysconf(_SC_NPROCESSORS_ONLN);
    out->logical_cpus = (ncpu > 0) ? (uint32_t)ncpu : 1;

    host_cpu_load_info_data_t info;
    mach_msg_type_number_t count = HOST_CPU_LOAD_INFO_COUNT;
    if (host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, (host_info_t)&info, &count) != KERN_SUCCESS) {
        errno = EIO;
        return false;
    }
    out->user_ticks = (uint64_t)info.cpu_ticks[CPU_STATE_USER] + (uint64_t)info.cpu_ticks[CPU_STATE_NICE];
    out->system_ticks = (uint64_t)info.cpu_ticks[CPU_STATE_SYSTEM];
    out->idle_ticks = (uint64_t)info.cpu_ticks[CPU_STATE_IDLE];
    out->iowait_ticks = 0;

    double loads[3] = {0.0, 0.0, 0.0};
    if (getloadavg(loads, 3) == 3) {
        out->load1 = loads[0];
        out->load5 = loads[1];
        out->load15 = loads[2];
    }
    return true;
#elif defined(_WIN32)
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    out->logical_cpus = si.dwNumberOfProcessors > 0 ? (uint32_t)si.dwNumberOfProcessors : 1;

    FILETIME idle_ft, kernel_ft, user_ft;
    if (!GetSystemTimes(&idle_ft, &kernel_ft, &user_ft)) {
        errno = EIO;
        return false;
    }
    uint64_t idle = vx_stats_filetime_u64(idle_ft);
    uint64_t kernel = vx_stats_filetime_u64(kernel_ft);
    uint64_t user = vx_stats_filetime_u64(user_ft);
    out->user_ticks = user;
    out->system_ticks = (kernel > idle) ? (kernel - idle) : 0;
    out->idle_ticks = idle;
    out->iowait_ticks = 0;
    return true;
#else
    errno = ENOSYS;
    return false;
#endif
}

static inline bool vx_stats_mem(vx_mem_stats_t* out) {
    if (out == nullptr) {
        errno = EINVAL;
        return false;
    }
    memset(out, 0, sizeof(*out));
#if defined(__linux__)
    FILE* f = fopen("/proc/meminfo", "r");
    if (f == nullptr) return false;
    uint64_t total = 0, free_kb = 0, avail = 0, buffers = 0, cached = 0, swap_total = 0, swap_free = 0;
    bool has_total = false, has_avail = false;
    char line[256];
    while (fgets(line, (int)sizeof(line), f) != nullptr) {
        unsigned long long val = 0;
        if (sscanf(line, "MemTotal: %llu kB", &val) == 1) { total = (uint64_t)val * 1024ULL; has_total = true; }
        else if (sscanf(line, "MemFree: %llu kB", &val) == 1) { free_kb = (uint64_t)val * 1024ULL; }
        else if (sscanf(line, "MemAvailable: %llu kB", &val) == 1) { avail = (uint64_t)val * 1024ULL; has_avail = true; }
        else if (sscanf(line, "Buffers: %llu kB", &val) == 1) { buffers = (uint64_t)val * 1024ULL; }
        else if (sscanf(line, "Cached: %llu kB", &val) == 1) { cached = (uint64_t)val * 1024ULL; }
        else if (sscanf(line, "SwapTotal: %llu kB", &val) == 1) { swap_total = (uint64_t)val * 1024ULL; }
        else if (sscanf(line, "SwapFree: %llu kB", &val) == 1) { swap_free = (uint64_t)val * 1024ULL; }
    }
    fclose(f);
    if (!has_total) {
        errno = EIO;
        return false;
    }
    if (!has_avail) {
        avail = free_kb + buffers + cached;
        if (avail > total) avail = total;
    }
    out->total_bytes = total;
    out->free_bytes = free_kb;
    out->available_bytes = avail;
    out->used_bytes = (total > avail) ? (total - avail) : 0;
    out->swap_total_bytes = swap_total;
    out->swap_free_bytes = swap_free;
    return true;
#elif defined(__APPLE__)
    int mib[2] = { CTL_HW, HW_MEMSIZE };
    uint64_t total = 0;
    size_t len = sizeof(total);
    if (sysctl(mib, 2, &total, &len, nullptr, 0) != 0) return false;

    vm_size_t page_size = 4096;
    host_page_size(mach_host_self(), &page_size);
    vm_statistics64_data_t vm;
    mach_msg_type_number_t count = HOST_VM_INFO64_COUNT;
    if (host_statistics64(mach_host_self(), HOST_VM_INFO64, (host_info64_t)&vm, &count) != KERN_SUCCESS) {
        errno = EIO;
        return false;
    }
    uint64_t free_b = (uint64_t)vm.free_count * (uint64_t)page_size;
    uint64_t inactive_b = (uint64_t)vm.inactive_count * (uint64_t)page_size;
    uint64_t avail = free_b + inactive_b;
    if (avail > total) avail = total;
    out->total_bytes = total;
    out->free_bytes = free_b;
    out->available_bytes = avail;
    out->used_bytes = (total > avail) ? (total - avail) : 0;

    int swap_mib[2] = { CTL_VM, VM_SWAPUSAGE };
    struct xsw_usage xsw;
    size_t xsw_len = sizeof(xsw);
    if (sysctl(swap_mib, 2, &xsw, &xsw_len, nullptr, 0) == 0) {
        out->swap_total_bytes = (uint64_t)xsw.xsu_total;
        out->swap_free_bytes = (uint64_t)xsw.xsu_avail;
    }
    return true;
#elif defined(_WIN32)
    MEMORYSTATUSEX st;
    memset(&st, 0, sizeof(st));
    st.dwLength = sizeof(st);
    if (!GlobalMemoryStatusEx(&st)) {
        errno = EIO;
        return false;
    }
    out->total_bytes = (uint64_t)st.ullTotalPhys;
    out->available_bytes = (uint64_t)st.ullAvailPhys;
    out->free_bytes = (uint64_t)st.ullAvailPhys;
    out->used_bytes = (st.ullTotalPhys > st.ullAvailPhys) ? (uint64_t)(st.ullTotalPhys - st.ullAvailPhys) : 0;
    out->swap_total_bytes = (st.ullTotalPageFile > st.ullTotalPhys) ? (uint64_t)(st.ullTotalPageFile - st.ullTotalPhys) : 0;
    out->swap_free_bytes = (st.ullAvailPageFile > st.ullAvailPhys) ? (uint64_t)(st.ullAvailPageFile - st.ullAvailPhys) : 0;
    return true;
#else
    errno = ENOSYS;
    return false;
#endif
}

static inline bool vx_stats_disk(const char* path, vx_disk_stats_t* out) {
    if (path == nullptr || out == nullptr) {
        errno = EINVAL;
        return false;
    }
    memset(out, 0, sizeof(*out));
#if defined(__linux__) || defined(__APPLE__)
    struct statvfs st;
    if (statvfs(path, &st) != 0) return false;
    uint64_t unit = (st.f_frsize != 0) ? (uint64_t)st.f_frsize : (uint64_t)st.f_bsize;
    uint64_t total = (uint64_t)st.f_blocks * unit;
    uint64_t free_b = (uint64_t)st.f_bfree * unit;
    uint64_t avail = (uint64_t)st.f_bavail * unit;
    out->total_bytes = total;
    out->free_bytes = free_b;
    out->available_bytes = avail;
    out->used_bytes = (total > free_b) ? (total - free_b) : 0;
    return true;
#elif defined(_WIN32)
    ULARGE_INTEGER avail, total, free_b;
    if (!GetDiskFreeSpaceExA(path, &avail, &total, &free_b)) {
        errno = ENOENT;
        return false;
    }
    out->total_bytes = (uint64_t)total.QuadPart;
    out->free_bytes = (uint64_t)free_b.QuadPart;
    out->available_bytes = (uint64_t)avail.QuadPart;
    out->used_bytes = (total.QuadPart > free_b.QuadPart) ? (uint64_t)(total.QuadPart - free_b.QuadPart) : 0;
    return true;
#else
    (void)path;
    errno = ENOSYS;
    return false;
#endif
}

static inline bool vx_stats_process(vx_process_stats_t* out) {
    if (out == nullptr) {
        errno = EINVAL;
        return false;
    }
    memset(out, 0, sizeof(*out));
#if defined(__linux__)
    out->pid = (uint64_t)getpid();
    long page_size = sysconf(_SC_PAGESIZE);
    if (page_size <= 0) page_size = 4096;
    FILE* f = fopen("/proc/self/statm", "r");
    if (f != nullptr) {
        unsigned long long vsize_pages = 0, rss_pages = 0;
        if (fscanf(f, "%llu %llu", &vsize_pages, &rss_pages) == 2) {
            out->virtual_bytes = (uint64_t)vsize_pages * (uint64_t)page_size;
            out->rss_bytes = (uint64_t)rss_pages * (uint64_t)page_size;
        }
        fclose(f);
    }
    struct rusage ru;
    if (getrusage(RUSAGE_SELF, &ru) == 0) {
        out->user_time_us = (uint64_t)ru.ru_utime.tv_sec * 1000000ULL + (uint64_t)ru.ru_utime.tv_usec;
        out->system_time_us = (uint64_t)ru.ru_stime.tv_sec * 1000000ULL + (uint64_t)ru.ru_stime.tv_usec;
    }
    out->open_fds = vx_stats_count_dir_entries("/proc/self/fd");
    return true;
#elif defined(__APPLE__)
    out->pid = (uint64_t)getpid();
    struct mach_task_basic_info info;
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO, (task_info_t)&info, &count) == KERN_SUCCESS) {
        out->rss_bytes = (uint64_t)info.resident_size;
        out->virtual_bytes = (uint64_t)info.virtual_size;
    }
    struct rusage ru;
    if (getrusage(RUSAGE_SELF, &ru) == 0) {
        out->user_time_us = (uint64_t)ru.ru_utime.tv_sec * 1000000ULL + (uint64_t)ru.ru_utime.tv_usec;
        out->system_time_us = (uint64_t)ru.ru_stime.tv_sec * 1000000ULL + (uint64_t)ru.ru_stime.tv_usec;
    }
    out->open_fds = vx_stats_count_dir_entries("/dev/fd");
    return true;
#elif defined(_WIN32)
    out->pid = (uint64_t)GetCurrentProcessId();
    HANDLE proc = GetCurrentProcess();
    PROCESS_MEMORY_COUNTERS pmc;
    memset(&pmc, 0, sizeof(pmc));
    if (GetProcessMemoryInfo(proc, &pmc, sizeof(pmc))) {
        out->rss_bytes = (uint64_t)pmc.WorkingSetSize;
        out->virtual_bytes = (uint64_t)pmc.PagefileUsage;
    }
    FILETIME create_ft, exit_ft, kernel_ft, user_ft;
    if (GetProcessTimes(proc, &create_ft, &exit_ft, &kernel_ft, &user_ft)) {
        out->user_time_us = vx_stats_filetime_u64(user_ft) / 10ULL;
        out->system_time_us = vx_stats_filetime_u64(kernel_ft) / 10ULL;
    }
    DWORD handles = 0;
    if (GetProcessHandleCount(proc, &handles)) {
        out->open_fds = (uint32_t)handles;
    }
    return true;
#else
    errno = ENOSYS;
    return false;
#endif
}

#endif

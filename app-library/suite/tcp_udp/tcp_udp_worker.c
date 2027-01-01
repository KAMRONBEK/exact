/* Author C helper for Laser S and Blood `tcp_udp` suite apps (LLP 1279 step 6d).
 * Runs blocking POSIX/WinSock TCP and UDP I/O on a worker OS thread so the Exact turn thread
 * never blocks, then wakes the runtime via `exact_refresher_wake`. */
#include "exact_app.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#if !defined(__wasm__)
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
typedef SOCKET worker_sock_t;
typedef CRITICAL_SECTION worker_mutex_t;
#define WORKER_BAD_SOCK INVALID_SOCKET
#define WORKER_CLOSE_SOCK(fd) closesocket(fd)
#define WORKER_MUTEX_INIT(m) InitializeCriticalSection(m)
#define WORKER_MUTEX_LOCK(m) EnterCriticalSection(m)
#define WORKER_MUTEX_UNLOCK(m) LeaveCriticalSection(m)
#define WORKER_MUTEX_DESTROY(m) DeleteCriticalSection(m)
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <pthread.h>
#include <sys/socket.h>
#include <unistd.h>
typedef int worker_sock_t;
typedef pthread_mutex_t worker_mutex_t;
#define WORKER_BAD_SOCK (-1)
#define WORKER_CLOSE_SOCK(fd) close(fd)
#define WORKER_MUTEX_INIT(m) pthread_mutex_init((m), NULL)
#define WORKER_MUTEX_LOCK(m) pthread_mutex_lock(m)
#define WORKER_MUTEX_UNLOCK(m) pthread_mutex_unlock(m)
#define WORKER_MUTEX_DESTROY(m) pthread_mutex_destroy(m)
#endif
#else
typedef int worker_mutex_t;
#define WORKER_MUTEX_INIT(m) ((void)(m))
#define WORKER_MUTEX_LOCK(m) ((void)(m))
#define WORKER_MUTEX_UNLOCK(m) ((void)(m))
#define WORKER_MUTEX_DESTROY(m) ((void)(m))
#endif

typedef struct tcp_udp_job {
    worker_mutex_t mu;
    int refs;
    bool is_udp;
    bool done;
    bool ok;
    exact_refresher *waker;
    uint8_t payload[64];
    size_t payload_len;
    uint8_t result[128];
    size_t result_len;
} tcp_udp_job;

static void job_release(tcp_udp_job *j) {
    if (!j) return;
    WORKER_MUTEX_LOCK(&j->mu);
    int left = --j->refs;
    WORKER_MUTEX_UNLOCK(&j->mu);
    if (left == 0) {
        WORKER_MUTEX_DESTROY(&j->mu);
        free(j);
    }
}

#if !defined(__wasm__)
static bool run_tcp_echo(const uint8_t *msg, size_t n, uint8_t *out, size_t cap, size_t *out_n) {
#ifdef _WIN32
    WSADATA wsa;
    if (WSAStartup(MAKEWORD(2, 2), &wsa) != 0) return false;
#endif
    worker_sock_t srv = socket(AF_INET, SOCK_STREAM, 0);
    if (srv == WORKER_BAD_SOCK) return false;
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    socklen_t alen = sizeof(addr);
    if (bind(srv, (struct sockaddr *)&addr, sizeof(addr)) != 0
        || listen(srv, 4) != 0
        || getsockname(srv, (struct sockaddr *)&addr, &alen) != 0) {
        WORKER_CLOSE_SOCK(srv);
        return false;
    }
    worker_sock_t cli = socket(AF_INET, SOCK_STREAM, 0);
    if (cli == WORKER_BAD_SOCK || connect(cli, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        if (cli != WORKER_BAD_SOCK) WORKER_CLOSE_SOCK(cli);
        WORKER_CLOSE_SOCK(srv);
        return false;
    }
    worker_sock_t peer = accept(srv, NULL, NULL);
    WORKER_CLOSE_SOCK(srv);
    if (peer == WORKER_BAD_SOCK) {
        WORKER_CLOSE_SOCK(cli);
        return false;
    }
    int sent = (int)send(cli, (const char *)msg, (int)n, 0);
    uint8_t buf[64];
    int got = (int)recv(peer, (char *)buf, (int)sizeof(buf), 0);
    bool ok = false;
    if (sent == (int)n && got > 0 && (size_t)got + 5u <= sizeof(buf) + 5u) {
        uint8_t rep[72];
        memcpy(rep, "echo:", 5u);
        memcpy(rep + 5u, buf, (size_t)got);
        (void)send(peer, (const char *)rep, (int)(5u + (size_t)got), 0);
        int rn = (int)recv(cli, (char *)out, (int)cap, 0);
        if (rn > 0) {
            *out_n = (size_t)rn;
            ok = true;
        }
    }
    WORKER_CLOSE_SOCK(peer);
    WORKER_CLOSE_SOCK(cli);
    return ok;
}

static bool run_udp_echo(const uint8_t *msg, size_t n, uint8_t *out, size_t cap, size_t *out_n) {
#ifdef _WIN32
    WSADATA wsa;
    if (WSAStartup(MAKEWORD(2, 2), &wsa) != 0) return false;
#endif
    worker_sock_t srv = socket(AF_INET, SOCK_DGRAM, 0);
    worker_sock_t cli = socket(AF_INET, SOCK_DGRAM, 0);
    if (srv == WORKER_BAD_SOCK || cli == WORKER_BAD_SOCK) {
        if (srv != WORKER_BAD_SOCK) WORKER_CLOSE_SOCK(srv);
        if (cli != WORKER_BAD_SOCK) WORKER_CLOSE_SOCK(cli);
        return false;
    }
    struct sockaddr_in saddr, caddr, from;
    memset(&saddr, 0, sizeof(saddr));
    saddr.sin_family = AF_INET;
    saddr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    saddr.sin_port = 0;
    caddr = saddr;
    socklen_t slen = sizeof(saddr), flen = sizeof(from);
    bool ok = false;
    if (bind(srv, (struct sockaddr *)&saddr, sizeof(saddr)) == 0
        && bind(cli, (struct sockaddr *)&caddr, sizeof(caddr)) == 0
        && getsockname(srv, (struct sockaddr *)&saddr, &slen) == 0) {
        int sent = (int)sendto(
            cli, (const char *)msg, (int)n, 0, (struct sockaddr *)&saddr, sizeof(saddr));
        uint8_t buf[64];
        int got = (int)recvfrom(
            srv, (char *)buf, (int)sizeof(buf), 0, (struct sockaddr *)&from, &flen);
        if (sent == (int)n && got > 0) {
            uint8_t rep[72];
            memcpy(rep, "udp:", 4u);
            memcpy(rep + 4u, buf, (size_t)got);
            (void)sendto(
                srv, (const char *)rep, (int)(4u + (size_t)got), 0,
                (struct sockaddr *)&from, flen);
            int rn = (int)recvfrom(cli, (char *)out, (int)cap, 0, NULL, NULL);
            if (rn > 0) {
                *out_n = (size_t)rn;
                ok = true;
            }
        }
    }
    WORKER_CLOSE_SOCK(srv);
    WORKER_CLOSE_SOCK(cli);
    return ok;
}

static void run_job(tcp_udp_job *j) {
    uint8_t out[128];
    size_t out_n = 0u;
    bool ok = j->is_udp
        ? run_udp_echo(j->payload, j->payload_len, out, sizeof(out), &out_n)
        : run_tcp_echo(j->payload, j->payload_len, out, sizeof(out), &out_n);
    WORKER_MUTEX_LOCK(&j->mu);
    j->ok = ok;
    j->result_len = ok ? out_n : 0u;
    if (ok && out_n > 0u) memcpy(j->result, out, out_n);
    j->done = true;
    WORKER_MUTEX_UNLOCK(&j->mu);
    exact_refresher_wake(j->waker);
    exact_refresher_free(j->waker);
    job_release(j);
}

#ifdef _WIN32
static DWORD WINAPI worker_entry(LPVOID raw) { run_job((tcp_udp_job *)raw); return 0; }
#else
static void *worker_entry(void *raw) { run_job((tcp_udp_job *)raw); return NULL; }
#endif
#endif

static uint64_t start_job(uint64_t waker_h, bool is_udp, const uint8_t *msg, size_t n) {
#if defined(__wasm__)
    (void)is_udp; (void)msg; (void)n;
    exact_refresher_free((exact_refresher *)(uintptr_t)waker_h);
    return 0u;
#else
    exact_refresher *waker = (exact_refresher *)(uintptr_t)waker_h;
    if (!waker || n > 64u) {
        exact_refresher_free(waker);
        return 0u;
    }
    tcp_udp_job *j = (tcp_udp_job *)calloc(1, sizeof(*j));
    if (!j) abort();
    WORKER_MUTEX_INIT(&j->mu);
    j->refs = 2;
    j->is_udp = is_udp;
    j->waker = waker;
    j->payload_len = n;
    if (n > 0u && msg) memcpy(j->payload, msg, n);
#ifdef _WIN32
    HANDLE th = CreateThread(NULL, 0, worker_entry, j, 0, NULL);
    if (!th) { exact_refresher_free(waker); WORKER_MUTEX_DESTROY(&j->mu); free(j); return 0u; }
    CloseHandle(th);
#else
    pthread_t th;
    if (pthread_create(&th, NULL, worker_entry, j) != 0) {
        exact_refresher_free(waker);
        WORKER_MUTEX_DESTROY(&j->mu);
        free(j);
        return 0u;
    }
    pthread_detach(th);
#endif
    return (uint64_t)(uintptr_t)j;
#endif
}

bool tcp_udp_supported(void) {
#if defined(__wasm__)
    return false;
#else
    return true;
#endif
}

uint64_t tcp_udp_start_lsr(uint64_t waker_h, bool is_udp, const uint8_t *msg, uint32_t n) {
    return start_job(waker_h, is_udp, msg, (size_t)n);
}

uint64_t tcp_udp_start_bld(uint64_t waker_h, bool is_udp, const uint8_t *msg, size_t n) {
    return start_job(waker_h, is_udp, msg, n);
}

bool tcp_udp_ready(uint64_t job_h) {
    tcp_udp_job *j = (tcp_udp_job *)(uintptr_t)job_h;
    if (!j) return false;
    WORKER_MUTEX_LOCK(&j->mu);
    bool d = j->done;
    WORKER_MUTEX_UNLOCK(&j->mu);
    return d;
}

bool tcp_udp_ok(uint64_t job_h) {
    tcp_udp_job *j = (tcp_udp_job *)(uintptr_t)job_h;
    if (!j) return false;
    WORKER_MUTEX_LOCK(&j->mu);
    bool ok = j->ok;
    WORKER_MUTEX_UNLOCK(&j->mu);
    return ok;
}

uint32_t tcp_udp_result_len(uint64_t job_h) {
    tcp_udp_job *j = (tcp_udp_job *)(uintptr_t)job_h;
    if (!j) return 0u;
    WORKER_MUTEX_LOCK(&j->mu);
    uint32_t n = (uint32_t)j->result_len;
    WORKER_MUTEX_UNLOCK(&j->mu);
    return n;
}

void tcp_udp_result_copy_lsr(uint64_t job_h, uint8_t *dst, uint32_t n) {
    tcp_udp_job *j = (tcp_udp_job *)(uintptr_t)job_h;
    if (!j || !dst || n == 0u) return;
    WORKER_MUTEX_LOCK(&j->mu);
    if (n <= j->result_len) memcpy(dst, j->result, n);
    WORKER_MUTEX_UNLOCK(&j->mu);
}

void tcp_udp_result_copy_bld(uint64_t job_h, uint8_t *dst, size_t n) {
    tcp_udp_job *j = (tcp_udp_job *)(uintptr_t)job_h;
    if (!j || !dst || n == 0u) return;
    WORKER_MUTEX_LOCK(&j->mu);
    if (n <= j->result_len) memcpy(dst, j->result, n);
    WORKER_MUTEX_UNLOCK(&j->mu);
}

void tcp_udp_free(uint64_t job_h) {
    job_release((tcp_udp_job *)(uintptr_t)job_h);
}

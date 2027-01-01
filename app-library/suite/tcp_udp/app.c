#include "exact_types.h"

#if !defined(__wasm__) && !defined(_WIN32)
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
#elif defined(_WIN32)
#include <winsock2.h>
#include <ws2tcpip.h>
#endif

#if !defined(__wasm__) && !defined(_WIN32)
static bool run_tcp_echo(char *out, size_t *out_len) {
    int srv = socket(AF_INET, SOCK_STREAM, 0);
    if (srv < 0) return false;
    struct sockaddr_in addr; memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    if (bind(srv, (struct sockaddr *)&addr, sizeof(addr)) != 0 || listen(srv, 1) != 0) { close(srv); return false; }
    socklen_t alen = sizeof(addr);
    if (getsockname(srv, (struct sockaddr *)&addr, &alen) != 0) { close(srv); return false; }
    int cli = socket(AF_INET, SOCK_STREAM, 0);
    if (cli < 0 || connect(cli, (struct sockaddr *)&addr, sizeof(addr)) != 0) { if (cli >= 0) close(cli); close(srv); return false; }
    int peer = accept(srv, NULL, NULL);
    close(srv);
    if (peer < 0) { close(cli); return false; }
    const char *msg = "hello-tcp";
    if (send(cli, msg, 9, 0) != 9) { close(peer); close(cli); return false; }
    char buf[64];
    ssize_t n = recv(peer, buf, sizeof(buf), 0);
    if (n <= 0) { close(peer); close(cli); return false; }
    char reply[80];
    memcpy(reply, "echo:", 5);
    memcpy(reply + 5, buf, (size_t)n);
    if (send(peer, reply, (size_t)n + 5, 0) != n + 5) { close(peer); close(cli); return false; }
    ssize_t rn = recv(cli, out, 64, 0);
    close(peer); close(cli);
    if (rn <= 0) return false;
    *out_len = (size_t)rn;
    return true;
}

static bool run_udp_echo(char *out, size_t *out_len) {
    int srv = socket(AF_INET, SOCK_DGRAM, 0);
    int cli = socket(AF_INET, SOCK_DGRAM, 0);
    if (srv < 0 || cli < 0) { if (srv >= 0) close(srv); if (cli >= 0) close(cli); return false; }
    struct sockaddr_in addr; memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    if (bind(srv, (struct sockaddr *)&addr, sizeof(addr)) != 0) { close(srv); close(cli); return false; }
    socklen_t alen = sizeof(addr);
    if (getsockname(srv, (struct sockaddr *)&addr, &alen) != 0) { close(srv); close(cli); return false; }
    struct sockaddr_in caddr; memset(&caddr, 0, sizeof(caddr));
    caddr.sin_family = AF_INET; caddr.sin_addr.s_addr = htonl(INADDR_LOOPBACK); caddr.sin_port = 0;
    if (bind(cli, (struct sockaddr *)&caddr, sizeof(caddr)) != 0) { close(srv); close(cli); return false; }
    if (sendto(cli, "hello-udp", 9, 0, (struct sockaddr *)&addr, sizeof(addr)) != 9) { close(srv); close(cli); return false; }
    char buf[64];
    struct sockaddr_in from; socklen_t flen = sizeof(from);
    ssize_t n = recvfrom(srv, buf, sizeof(buf), 0, (struct sockaddr *)&from, &flen);
    if (n <= 0) { close(srv); close(cli); return false; }
    char reply[80]; memcpy(reply, "udp:", 4); memcpy(reply + 4, buf, (size_t)n);
    if (sendto(srv, reply, (size_t)n + 4, 0, (struct sockaddr *)&from, flen) != n + 4) { close(srv); close(cli); return false; }
    ssize_t rn = recvfrom(cli, out, 64, 0, NULL, NULL);
    close(srv); close(cli);
    if (rn <= 0) return false;
    *out_len = (size_t)rn;
    return true;
}
#endif

typedef struct { int unused; } App;

static void netOp(App *app, exact_call *call, exact_str op) {
    (void)app;
    if (exact_str_eq_cstr(op, "life")) {
        const char *state = exact_life_state(exact_call_runtime(call)) == EXACT_LIFE_BACKGROUND
            ? "background"
            : "foreground";
        exact_answer_netOp(call, exact_str_from_cstr(state));
        return;
    }
#if defined(__wasm__) || defined(_WIN32)
    exact_fail(call, "E_UNSUPPORTED", "raw TCP/UDP unsupported on this target");
#else
    char out[64]; size_t out_len = 0u;
    bool ok = exact_str_eq_cstr(op, "tcp") ? run_tcp_echo(out, &out_len) : run_udp_echo(out, &out_len);
    if (ok) {
        exact_answer_netOp(call, (exact_str){ out, out_len });
    } else {
        exact_fail(call, "E_NET", "socket failed");
    }
#endif
}

EXACT_EXPORT(App, netOp);

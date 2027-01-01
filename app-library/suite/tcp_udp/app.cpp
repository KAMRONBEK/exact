/* Typed C++20 suite program for `tcp_udp` (LLP 1279 step 6d). */
#include "exact_types.hpp"

#ifndef __wasm__
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#pragma comment(lib, "ws2_32.lib")
using sock_fd_t = SOCKET;
static constexpr sock_fd_t kBadSock = INVALID_SOCKET;
static inline void close_sock(sock_fd_t fd) { closesocket(fd); }
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
using sock_fd_t = int;
static constexpr sock_fd_t kBadSock = -1;
static inline void close_sock(sock_fd_t fd) { close(fd); }
#endif
#include <thread>
#endif

struct NetApp {
    exact::Task<std::string> netOp(std::string op) {
        if (op == "life") {
            co_return exact::life::state() == exact::life::State::Background
                ? "background"
                : "foreground";
        }
#ifdef __wasm__
        if (op == "tcp" || op == "udp") {
            co_return exact::Error::code(
                "E_UNSUPPORTED", "A web page cannot open raw TCP or UDP sockets");
        }
#else
        if (op == "tcp") {
#ifdef _WIN32
            WSADATA wsa{};
            WSAStartup(MAKEWORD(2, 2), &wsa);
#endif
            sock_fd_t srv = socket(AF_INET, SOCK_STREAM, 0);
            if (srv == kBadSock) co_return exact::Error::code("E_TCP", "socket failed");
            sockaddr_in addr{};
            addr.sin_family = AF_INET;
            addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
            addr.sin_port = 0;
            if (bind(srv, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) != 0
                || listen(srv, 1) != 0) {
                close_sock(srv);
                co_return exact::Error::code("E_TCP", "bind/listen failed");
            }
            socklen_t alen = sizeof(addr);
            if (getsockname(srv, reinterpret_cast<sockaddr *>(&addr), &alen) != 0) {
                close_sock(srv);
                co_return exact::Error::code("E_TCP", "getsockname failed");
            }
            std::thread server([srv]() {
                sock_fd_t peer = accept(srv, nullptr, nullptr);
                if (peer != kBadSock) {
                    char buf[64];
                    auto n = recv(peer, buf, sizeof(buf), 0);
                    if (n > 0) {
                        std::string rep = "echo:";
                        rep.append(buf, static_cast<size_t>(n));
                        (void)send(peer, rep.data(), static_cast<int>(rep.size()), 0);
                    }
                    close_sock(peer);
                }
                close_sock(srv);
            });
            sock_fd_t cli = socket(AF_INET, SOCK_STREAM, 0);
            std::string reply;
            if (cli != kBadSock
                && connect(cli, reinterpret_cast<sockaddr *>(&addr), sizeof(addr)) == 0) {
                const char *msg = "hello-tcp";
                (void)send(cli, msg, 9, 0);
                char buf[64];
                auto n = recv(cli, buf, sizeof(buf), 0);
                if (n > 0) reply.assign(buf, static_cast<size_t>(n));
            }
            if (cli != kBadSock) close_sock(cli);
            server.join();
            if (reply.empty()) co_return exact::Error::code("E_TCP", "tcp echo failed");
            co_return reply;
        }
        if (op == "udp") {
#ifdef _WIN32
            WSADATA wsa{};
            WSAStartup(MAKEWORD(2, 2), &wsa);
#endif
            sock_fd_t srv = socket(AF_INET, SOCK_DGRAM, 0);
            sock_fd_t cli = socket(AF_INET, SOCK_DGRAM, 0);
            if (srv == kBadSock || cli == kBadSock) {
                if (srv != kBadSock) close_sock(srv);
                if (cli != kBadSock) close_sock(cli);
                co_return exact::Error::code("E_UDP", "socket failed");
            }
            sockaddr_in sa{};
            sa.sin_family = AF_INET;
            sa.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
            sa.sin_port = 0;
            socklen_t slen = sizeof(sa);
            if (bind(srv, reinterpret_cast<sockaddr *>(&sa), sizeof(sa)) != 0
                || getsockname(srv, reinterpret_cast<sockaddr *>(&sa), &slen) != 0) {
                close_sock(srv);
                close_sock(cli);
                co_return exact::Error::code("E_UDP", "bind failed");
            }
            (void)sendto(cli, "hello-udp", 9, 0, reinterpret_cast<sockaddr *>(&sa), sizeof(sa));
            sockaddr_in peer{};
            socklen_t plen = sizeof(peer);
            char buf[64];
            auto n = recvfrom(
                srv, buf, sizeof(buf), 0, reinterpret_cast<sockaddr *>(&peer), &plen);
            std::string reply;
            if (n > 0) {
                std::string out = "udp:";
                out.append(buf, static_cast<size_t>(n));
                (void)sendto(
                    srv, out.data(), static_cast<int>(out.size()), 0,
                    reinterpret_cast<sockaddr *>(&peer), plen);
                auto rn = recvfrom(cli, buf, sizeof(buf), 0, nullptr, nullptr);
                if (rn > 0) reply.assign(buf, static_cast<size_t>(rn));
            }
            close_sock(srv);
            close_sock(cli);
            if (reply.empty()) co_return exact::Error::code("E_UDP", "udp echo failed");
            co_return reply;
        }
#endif
        co_return exact::Error::code("E_BAD_OP", op);
    }
};

EXACT_EXPORT(NetApp, netOp);

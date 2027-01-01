@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

import exact.app.blocking
import kotlinx.cinterop.*
import platform.posix.WSAData
import platform.posix.sockaddr
import platform.posix.sockaddr_in
import platform.windows.*

internal suspend fun runTcp(): String = blocking { echo(true) }
internal suspend fun runUdp(): String = blocking { echo(false) }

private fun echo(tcp: Boolean): String = memScoped {
    val sockets = mutableListOf<ULong>()
    fun keep(fd: ULong): ULong {
        check(fd != ULong.MAX_VALUE)
        sockets.add(fd)
        return fd
    }
    fun read(fd: ULong, length: Int): String {
        val bytes = ByteArray(length)
        bytes.usePinned { buf ->
            var n = 0
            while (n < length) {
                val received = recv(fd, buf.addressOf(n), length - n, 0)
                check(received > 0)
                n += received
            }
        }
        return bytes.decodeToString()
    }

    check(WSAStartup(0x202u, alloc<WSAData>().ptr) == 0)
    try {
        val kind = if (tcp) SOCK_STREAM else SOCK_DGRAM
        val server = keep(socket(AF_INET, kind, 0))
        val client = keep(socket(AF_INET, kind, 0))
        val local = alloc<sockaddr_in>()
        local.sin_family = AF_INET.convert()
        local.sin_port = 0u
        local.sin_addr.S_un.S_addr = inet_addr("127.0.0.1")
        val address = local.ptr.reinterpret<sockaddr>()
        val size = alloc<IntVar>()
        size.value = sizeOf<sockaddr_in>().toInt()
        check(bind(server, address, size.value) == 0)
        check(getsockname(server, address, size.ptr) == 0)
        if (tcp) check(listen(server, 1) == 0)
        check(connect(client, address, size.value) == 0)
        val peer = if (tcp) keep(accept(server, null, null)) else server
        val request = if (tcp) "hello-tcp" else "hello-udp"
        check(send(client, request, request.length, 0) == request.length)
        if (!tcp) {
            check(getsockname(client, address, size.ptr) == 0)
            check(connect(server, address, size.value) == 0)
        }
        val reply = (if (tcp) "echo:" else "udp:") + read(peer, request.length)
        check(send(peer, reply, reply.length, 0) == reply.length)
        read(client, reply.length)
    } finally {
        sockets.forEach { closesocket(it) }
        WSACleanup()
    }
}

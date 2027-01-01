@file:OptIn(kotlinx.cinterop.ExperimentalForeignApi::class)

import exact.app.blocking
import kotlinx.cinterop.*
import platform.posix.*

internal suspend fun runTcp(): String = blocking { echo(true) }
internal suspend fun runUdp(): String = blocking { echo(false) }

private fun echo(tcp: Boolean): String = memScoped {
    fun socketForTest(fd: Int): Int {
        check(fd >= 0)
        defer { close(fd) }
        return fd
    }
    fun sendAndRead(from: Int, to: Int, message: String): String {
        val size = message.length
        check(send(from, message.cstr, size.convert(), 0) == size.toLong())
        val bytes = ByteArray(size)
        bytes.usePinned {
            check(recv(to, it.addressOf(0), size.convert(), MSG_WAITALL) == size.toLong())
        }
        return bytes.decodeToString()
    }
    val kind = if (tcp) SOCK_STREAM else SOCK_DGRAM
    val server = socketForTest(socket(AF_INET, kind, 0))
    val client = socketForTest(socket(AF_INET, kind, 0))
    val local = alloc<sockaddr_in>()
    local.sin_len = sizeOf<sockaddr_in>().convert()
    local.sin_family = AF_INET.convert()
    local.sin_port = 0u
    local.sin_addr.s_addr = 0x0100007fu // 127.0.0.1 in network order on arm64
    val address = local.ptr.reinterpret<sockaddr>()
    val size = alloc<socklen_tVar>()
    size.value = sizeOf<sockaddr_in>().convert()
    check(bind(server, address, size.value) == 0)
    check(getsockname(server, address, size.ptr) == 0)
    if (tcp) check(listen(server, 1) == 0)
    check(connect(client, address, size.value) == 0)
    val peer = if (tcp) socketForTest(accept(server, null, null)) else server
    if (!tcp) {
        check(getsockname(client, address, size.ptr) == 0)
        check(connect(server, address, size.value) == 0)
    }
    val request = sendAndRead(client, peer, if (tcp) "hello-tcp" else "hello-udp")
    sendAndRead(peer, client, (if (tcp) "echo:" else "udp:") + request)
}

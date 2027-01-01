import exact.app.*
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket as JvmSocket
import java.util.concurrent.atomic.AtomicReference

internal suspend fun runTcp(): String = blocking {
    val loopback = InetAddress.getLoopbackAddress()
    val server = ServerSocket(0, 4, loopback)
    val port = server.localPort
    val served = AtomicReference<String>("")
    val worker = Thread {
        server.use { srv ->
            srv.accept().use { sock ->
                val buf = ByteArray(64)
                val n = sock.getInputStream().read(buf)
                if (n > 0) {
                    val reply = "echo:" + String(buf, 0, n, Charsets.UTF_8)
                    val outBytes = reply.toByteArray(Charsets.UTF_8)
                    sock.getOutputStream().write(outBytes)
                    sock.getOutputStream().flush()
                    served.set(reply)
                }
            }
        }
    }
    worker.start()

    val clientReply = JvmSocket(loopback, port).use { sock ->
        sock.getOutputStream().write("hello-tcp".toByteArray(Charsets.UTF_8))
        sock.getOutputStream().flush()
        val buf = ByteArray(64)
        val rn = sock.getInputStream().read(buf)
        if (rn <= 0) throw ExactError.code("E_TCP", "client read failed")
        String(buf, 0, rn, Charsets.UTF_8)
    }
    worker.join()
    if (served.get() != clientReply) {
        throw ExactError.code("E_TCP", "server/client mismatch")
    }
    clientReply
}

internal suspend fun runUdp(): String = blocking {
    val loopback = InetAddress.getLoopbackAddress()
    DatagramSocket(0, loopback).use { srv ->
        DatagramSocket(0, loopback).use { cli ->
            val msg = "hello-udp".toByteArray(Charsets.UTF_8)
            cli.send(DatagramPacket(msg, msg.size, loopback, srv.localPort))

            val rx = ByteArray(64)
            val pkt = DatagramPacket(rx, rx.size)
            srv.receive(pkt)
            val out = ("udp:" + String(pkt.data, 0, pkt.length, Charsets.UTF_8))
                .toByteArray(Charsets.UTF_8)
            srv.send(DatagramPacket(out, out.size, pkt.address, pkt.port))

            val replyPkt = DatagramPacket(rx, rx.size)
            cli.receive(replyPkt)
            String(replyPkt.data, 0, replyPkt.length, Charsets.UTF_8)
        }
    }
}

// Standalone iOS release verification app in Kotlin/Native exercising all 20 capabilities
// (tables, concurrent HTTP, direct functions, cinterop C library, Apple UIKit/Foundation frameworks,
// timers, life, Keychain secrets, hardware keys, files + blocking + watch, background tasks,
// streaming HTTP, streaming upload + file upload/download, background transfers, WebSockets,
// POSIX TCP/UDP, typed Device package, Platform.mainThread UIWindow/UIViewController handles,
// streams, and refresh) (LLP 1279 step 6e).
@file:OptIn(
    kotlinx.cinterop.ExperimentalForeignApi::class,
    kotlin.concurrent.atomics.ExperimentalAtomicApi::class,
    kotlin.native.concurrent.ObsoleteWorkersApi::class,
)

import demo.phonecalc.phone_calc_weighted
import exact.app.*
import exact.packages.Device
import exact.types.*
import kotlinx.cinterop.*
import platform.Foundation.NSBundle
import platform.Foundation.NSLog
import platform.Foundation.NSString
import platform.Foundation.stringWithString
import platform.UIKit.UIDevice
import platform.posix.*
import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.native.concurrent.TransferMode
import kotlin.native.concurrent.Worker
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

// ---------------------------------------------------------------------------
// Direct functions called synchronously from `app.ts`
// ---------------------------------------------------------------------------

fun summarizeDirect(orders: Rows<Order>, least: Double): DirectSummary {
    var amount = 0.0
    var count = 0.0
    for (row in orders) {
        if (row.active && row.price >= least) {
            amount += row.price * row.quantity
            count += 1.0
        }
    }
    return DirectSummary(amount = amount, count = count)
}

fun pingDirect(n: Double) {
    @Suppress("UNUSED_EXPRESSION")
    n
}

fun greetDirect(name: String): String = if (name.isEmpty()) "" else "hi:$name"

fun checkDirectErr(x: Double) {
    if (x < 0.0) throw DirectError(7)
}

// ---------------------------------------------------------------------------
// Minimal RFC 6455 SHA-1 + Base64 helpers (for the in-app loopback WS server)
// ---------------------------------------------------------------------------

private fun sha1Bytes(input: ByteArray): ByteArray {
    var h0 = 0x67452301
    var h1 = 0xEFCDAB89.toInt()
    var h2 = 0x98BADCFE.toInt()
    var h3 = 0x10325476
    var h4 = 0xC3D2E1F0.toInt()
    val bitLen = input.size.toLong() * 8L
    val padLen = ((56 - ((input.size + 1) % 64)) + 64) % 64
    val msg = ByteArray(input.size + 1 + padLen + 8)
    input.copyInto(msg)
    msg[input.size] = 0x80.toByte()
    for (i in 0 until 8) {
        msg[msg.size - 8 + i] = ((bitLen ushr ((7 - i) * 8)) and 0xffL).toByte()
    }
    val w = IntArray(80)
    var off = 0
    while (off < msg.size) {
        for (i in 0 until 16) {
            val j = off + i * 4
            w[i] = ((msg[j].toInt() and 0xff) shl 24) or
                ((msg[j + 1].toInt() and 0xff) shl 16) or
                ((msg[j + 2].toInt() and 0xff) shl 8) or
                (msg[j + 3].toInt() and 0xff)
        }
        for (i in 16 until 80) {
            val v = w[i - 3] xor w[i - 8] xor w[i - 14] xor w[i - 16]
            w[i] = (v shl 1) or (v ushr 31)
        }
        var a = h0; var b = h1; var c = h2; var d = h3; var e = h4
        for (i in 0 until 80) {
            val f: Int
            val k: Int
            when (i) {
                in 0..19 -> { f = (b and c) or (b.inv() and d); k = 0x5A827999 }
                in 20..39 -> { f = b xor c xor d; k = 0x6ED9EBA1 }
                in 40..59 -> { f = (b and c) or (b and d) or (c and d); k = 0x8F1BBCDC.toInt() }
                else -> { f = b xor c xor d; k = 0xCA62C1D6.toInt() }
            }
            val tmp = ((a shl 5) or (a ushr 27)) + f + e + k + w[i]
            e = d; d = c; c = (b shl 30) or (b ushr 2); b = a; a = tmp
        }
        h0 += a; h1 += b; h2 += c; h3 += d; h4 += e
        off += 64
    }
    val out = ByteArray(20)
    val hs = intArrayOf(h0, h1, h2, h3, h4)
    for (i in 0 until 5) {
        out[i * 4] = (hs[i] ushr 24).toByte()
        out[i * 4 + 1] = (hs[i] ushr 16).toByte()
        out[i * 4 + 2] = (hs[i] ushr 8).toByte()
        out[i * 4 + 3] = hs[i].toByte()
    }
    return out
}

private fun base64Encode(data: ByteArray): String {
    val alpha = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    val sb = StringBuilder(((data.size + 2) / 3) * 4)
    var i = 0
    while (i < data.size) {
        val b0 = data[i].toInt() and 0xff
        val b1 = if (i + 1 < data.size) data[i + 1].toInt() and 0xff else 0
        val b2 = if (i + 2 < data.size) data[i + 2].toInt() and 0xff else 0
        sb.append(alpha[b0 ushr 2])
        sb.append(alpha[((b0 and 3) shl 4) or (b1 ushr 4)])
        sb.append(if (i + 1 < data.size) alpha[((b1 and 15) shl 2) or (b2 ushr 6)] else '=')
        sb.append(if (i + 2 < data.size) alpha[b2 and 63] else '=')
        i += 3
    }
    return sb.toString()
}

// ---------------------------------------------------------------------------
// POSIX loopback helpers (HTTP/1.1 + RFC 6455 WebSocket + TCP/UDP)
// ---------------------------------------------------------------------------

private fun toNetPort(port: Int): UShort =
    (((port and 0xff) shl 8) or ((port ushr 8) and 0xff)).toUShort()

private fun fromNetPort(n: UShort): Int {
    val v = n.toInt()
    return ((v and 0xff) shl 8) or ((v ushr 8) and 0xff)
}

private fun writeAllFd(fd: Int, bytes: ByteArray): Boolean {
    if (bytes.isEmpty()) return true
    return bytes.usePinned { pinned ->
        var sent = 0
        while (sent < bytes.size) {
            val n = send(fd, pinned.addressOf(sent), (bytes.size - sent).convert(), 0).toInt()
            if (n <= 0) return@usePinned false
            sent += n
        }
        true
    }
}

private fun readExactFd(fd: Int, count: Int): ByteArray? {
    val out = ByteArray(count)
    if (count == 0) return out
    return out.usePinned { pinned ->
        var got = 0
        while (got < count) {
            val n = recv(fd, pinned.addressOf(got), (count - got).convert(), 0).toInt()
            if (n <= 0) return@usePinned null
            got += n
        }
        out
    }
}

private fun bindLoopbackTcp(port: Int): Int = memScoped {
    val fd = socket(AF_INET, SOCK_STREAM, 0)
    if (fd < 0) return -1
    val one = alloc<IntVar>()
    one.value = 1
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, one.ptr, sizeOf<IntVar>().convert())
    val addr = alloc<sockaddr_in>()
    memset(addr.ptr, 0, sizeOf<sockaddr_in>().convert())
    addr.sin_len = sizeOf<sockaddr_in>().toUByte()
    addr.sin_family = AF_INET.toUByte()
    addr.sin_port = toNetPort(port)
    addr.sin_addr.s_addr = 0x0100007fu // 127.0.0.1
    if (bind(fd, addr.ptr.reinterpret(), sizeOf<sockaddr_in>().convert()) != 0) {
        close(fd)
        return -1
    }
    if (listen(fd, 64) != 0) {
        close(fd)
        return -1
    }
    fd
}

private fun handleHttpClient(cfd: Int) {
    try {
        val raw = ByteArray(8192)
        var filled = 0
        var headerEnd = -1
        raw.usePinned { pinned ->
            while (filled < raw.size) {
                val n = recv(cfd, pinned.addressOf(filled), (raw.size - filled).convert(), 0).toInt()
                if (n <= 0) break
                filled += n
                for (i in 0 until (filled - 3)) {
                    if (raw[i] == 13.toByte() && raw[i + 1] == 10.toByte() &&
                        raw[i + 2] == 13.toByte() && raw[i + 3] == 10.toByte()
                    ) {
                        headerEnd = i + 4
                        break
                    }
                }
                if (headerEnd >= 0) break
            }
        }
        if (headerEnd < 0) return
        val headText = raw.decodeToString(0, headerEnd)
        val firstLine = headText.substringBefore("\r\n")
        val parts = firstLine.split(' ')
        val path = if (parts.size >= 2) parts[1] else "/"

        var contentLength = 0
        var isChunked = false
        for (line in headText.split("\r\n").drop(1)) {
            val lower = line.lowercase()
            if (lower.startsWith("content-length:")) {
                contentLength = lower.substringAfter(':').trim().toIntOrNull() ?: 0
            } else if (lower.startsWith("transfer-encoding:") && lower.contains("chunked")) {
                isChunked = true
            }
        }

        val bodyBytes = ArrayList<Byte>()
        for (i in headerEnd until filled) bodyBytes.add(raw[i])
        if (isChunked) {
            val decoded = ArrayList<Byte>()
            var buf = bodyBytes.toByteArray()
            while (true) {
                val text = buf.decodeToString()
                val crlf = text.indexOf("\r\n")
                if (crlf < 0) {
                    val more = ByteArray(4096)
                    val n = more.usePinned { p -> recv(cfd, p.addressOf(0), more.size.convert(), 0).toInt() }
                    if (n <= 0) break
                    buf = buf + more.copyOf(n)
                    continue
                }
                val chunkLen = text.substring(0, crlf).trim().toIntOrNull(16) ?: 0
                val need = crlf + 2 + chunkLen + 2
                while (buf.size < need) {
                    val more = ByteArray(4096)
                    val n = more.usePinned { p -> recv(cfd, p.addressOf(0), more.size.convert(), 0).toInt() }
                    if (n <= 0) break
                    buf = buf + more.copyOf(n)
                }
                if (chunkLen == 0) break
                for (i in (crlf + 2) until (crlf + 2 + chunkLen)) {
                    if (i < buf.size) decoded.add(buf[i])
                }
                buf = if (need <= buf.size) buf.copyOfRange(need, buf.size) else ByteArray(0)
            }
            bodyBytes.clear()
            bodyBytes.addAll(decoded)
        } else if (contentLength > bodyBytes.size) {
            val rem = readExactFd(cfd, contentLength - bodyBytes.size)
            if (rem != null) {
                for (b in rem) bodyBytes.add(b)
            }
        }

        when {
            path.startsWith("/stream") -> {
                val resp = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nX-Stream: yes\r\nConnection: close\r\n\r\n" +
                    "6\r\nalpha-\r\n5\r\nbeta-\r\n5\r\ngamma\r\n0\r\n\r\n"
                writeAllFd(cfd, resp.encodeToByteArray())
            }
            path.startsWith("/echo") -> {
                val body = bodyBytes.toByteArray()
                val hdr = "HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n"
                writeAllFd(cfd, hdr.encodeToByteArray())
                writeAllFd(cfd, body)
            }
            path.startsWith("/blob") -> {
                val body = "bg-transfer-payload-ok".encodeToByteArray()
                val hdr = "HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n"
                writeAllFd(cfd, hdr.encodeToByteArray())
                writeAllFd(cfd, body)
            }
            else -> {
                val body = "ok:$path".encodeToByteArray()
                val hdr = "HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n"
                writeAllFd(cfd, hdr.encodeToByteArray())
                writeAllFd(cfd, body)
            }
        }
    } finally {
        close(cfd)
    }
}

private fun handleWsClient(cfd: Int) {
    try {
        val raw = ByteArray(4096)
        var filled = 0
        raw.usePinned { pinned ->
            while (filled < raw.size) {
                val n = recv(cfd, pinned.addressOf(filled), (raw.size - filled).convert(), 0).toInt()
                if (n <= 0) break
                filled += n
                val s = raw.decodeToString(0, filled)
                if (s.contains("\r\n\r\n")) break
            }
        }
        val req = raw.decodeToString(0, filled)
        var key = ""
        var proto = ""
        for (line in req.split("\r\n")) {
            if (line.lowercase().startsWith("sec-websocket-key:")) {
                key = line.substringAfter(':').trim()
            } else if (line.lowercase().startsWith("sec-websocket-protocol:")) {
                proto = line.substringAfter(':').trim().substringBefore(',').trim()
            }
        }
        val accept = base64Encode(sha1Bytes((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encodeToByteArray()))
        val protoHdr = if (proto.isNotEmpty()) "Sec-WebSocket-Protocol: $proto\r\n" else ""
        val hs = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
            "Sec-WebSocket-Accept: $accept\r\n$protoHdr\r\n"
        if (!writeAllFd(cfd, hs.encodeToByteArray())) return

        while (true) {
            val h = readExactFd(cfd, 2) ?: break
            val opcode = h[0].toInt() and 0x0f
            val masked = (h[1].toInt() and 0x80) != 0
            var len = h[1].toInt() and 0x7f
            if (len == 126) {
                val ext = readExactFd(cfd, 2) ?: break
                len = ((ext[0].toInt() and 0xff) shl 8) or (ext[1].toInt() and 0xff)
            } else if (len == 127) {
                val ext = readExactFd(cfd, 8) ?: break
                len = ((ext[6].toInt() and 0xff) shl 8) or (ext[7].toInt() and 0xff)
            }
            val mask = if (masked) (readExactFd(cfd, 4) ?: break) else ByteArray(4)
            val payload = readExactFd(cfd, len) ?: break
            if (masked) {
                for (i in 0 until len) {
                    payload[i] = (payload[i].toInt() xor mask[i % 4].toInt()).toByte()
                }
            }
            if (opcode == 8) {
                val closeFrame = ByteArray(2 + payload.size)
                closeFrame[0] = 0x88.toByte()
                closeFrame[1] = payload.size.toByte()
                payload.copyInto(closeFrame, 2)
                writeAllFd(cfd, closeFrame)
                break
            } else if (opcode == 1 || opcode == 2) {
                val outPayload = if (opcode == 1) {
                    ("echo:" + payload.decodeToString()).encodeToByteArray()
                } else {
                    payload
                }
                val frame = ByteArray(2 + outPayload.size)
                frame[0] = (0x80 or opcode).toByte()
                frame[1] = outPayload.size.toByte()
                outPayload.copyInto(frame, 2)
                if (!writeAllFd(cfd, frame)) break
            }
        }
    } finally {
        close(cfd)
    }
}

private class LoopbackServers {
    private val stopped = AtomicBoolean(false)
    private var httpFd = -1
    private var wsFd = -1
    private var httpWorker: Worker? = null
    private var wsWorker: Worker? = null

    fun start(): Boolean {
        httpFd = bindLoopbackTcp(18422)
        wsFd = bindLoopbackTcp(18423)
        if (httpFd < 0 || wsFd < 0) return false

        val stopFlag = stopped
        val hFd = httpFd
        val hw = Worker.start(errorReporting = false, name = "phone-http-srv")
        hw.execute(TransferMode.UNSAFE, { Pair(hFd, stopFlag) }) { (fd, stop) ->
            while (!stop.load()) {
                val cfd = accept(fd, null, null)
                if (cfd < 0) {
                    if (stop.load()) break
                    continue
                }
                val cw = Worker.start(errorReporting = false, name = "phone-http-conn")
                cw.execute(TransferMode.UNSAFE, { cfd }) { clientFd ->
                    handleHttpClient(clientFd)
                }
                cw.requestTermination(processScheduledJobs = true)
            }
        }
        httpWorker = hw

        val wFd = wsFd
        val ww = Worker.start(errorReporting = false, name = "phone-ws-srv")
        ww.execute(TransferMode.UNSAFE, { Pair(wFd, stopFlag) }) { (fd, stop) ->
            while (!stop.load()) {
                val cfd = accept(fd, null, null)
                if (cfd < 0) {
                    if (stop.load()) break
                    continue
                }
                handleWsClient(cfd)
            }
        }
        wsWorker = ww
        return true
    }

    fun stop() {
        stopped.store(true)
        if (httpFd >= 0) { shutdown(httpFd, SHUT_RDWR); close(httpFd); httpFd = -1 }
        if (wsFd >= 0) { shutdown(wsFd, SHUT_RDWR); close(wsFd); wsFd = -1 }
        httpWorker?.requestTermination(processScheduledJobs = false)
        wsWorker?.requestTermination(processScheduledJobs = false)
    }
}

private fun emitLog(line: String) {
    NSLog("%s", line)
    println(line)
    fflush(stdout)
}

// ---------------------------------------------------------------------------
// Main App class answering all Contract sources
// ---------------------------------------------------------------------------

class PhoneCheckApp : ClosableApp {
    private val servers = LoopbackServers()
    private var serversStarted = false
    private var refreshStep = 1
    private var reportedDone = false

    override fun close() {
        servers.stop()
    }

    private fun ensureServers(): Boolean {
        if (!serversStarted) {
            serversStarted = servers.start()
        }
        return serversStarted
    }

    private fun probeTables(): String {
        val n = 4096
        val b = TableBuilder<Order>(Order, initialCapacity = n)
        for (i in 0 until n) {
            b.push(
                Order(
                    price = ((i % 100) + 1).toDouble(),
                    quantity = ((i % 5) + 1).toDouble(),
                    active = (i % 2) == 0,
                    name = "item-$i",
                )
            )
        }
        val tbl = b.finish()
        var sum = 0.0
        for (row in tbl) {
            if (row.active) sum += row.price * row.quantity
        }
        val ed = tbl.edit()
        ed.set(0, Order(price = 999.0, quantity = 1.0, active = true, name = "edited"))
        val edited = ed.finish()
        val json = encodeJson(Order, Order(price = 12.5, quantity = 2.0, active = true, name = "json"))
        val dec = decodeJson(Order, json)
        return if (tbl.size == n && edited[0].name == "edited" && dec.price == 12.5) {
            "PHONE tables OK: rows=$n sum=${sum.toLong()} edited=${edited[0].name}"
        } else {
            "PHONE tables FAIL: size=${tbl.size}"
        }
    }

    private suspend fun probeConcurrent(): String {
        if (!ensureServers()) return "PHONE concurrent FAIL: loopback server bind failed"
        val replies = taskScope {
            (0 until 32).map { i ->
                async { Http.get("http://127.0.0.1:18422/ping/$i").send() }
            }.awaitAll()
        }
        val ok = replies.count { it.status == 200 }
        return if (ok == 32) {
            "PHONE concurrent OK: count=$ok/32"
        } else {
            "PHONE concurrent FAIL: ok=$ok/32"
        }
    }

    private fun probeDirect(directCheck: String): String =
        if (directCheck.startsWith("amount=290") && directCheck.contains("greet=hi:héllo")) {
            "PHONE direct OK: $directCheck"
        } else {
            "PHONE direct FAIL: $directCheck"
        }

    private fun probePackage(): String {
        val v = phone_calc_weighted(4, 2)
        return if (v == 42) {
            "PHONE package OK: cinterop=$v"
        } else {
            "PHONE package FAIL: cinterop=$v"
        }
    }

    private fun probeFramework(): String {
        val sys = UIDevice.currentDevice.systemName
        val bid = NSBundle.mainBundle.bundleIdentifier ?: "none"
        val ns = NSString.stringWithString("kt-ios") as String
        return if (sys.isNotEmpty() && bid == "dev.exact.appcode" && ns == "kt-ios") {
            "PHONE framework OK: os=$sys bundle=$bid ns=$ns"
        } else {
            "PHONE framework FAIL: os=$sys bundle=$bid ns=$ns"
        }
    }

    private suspend fun probeTimers(): String {
        val t0 = ExactInstant.now()
        sleep(20.milliseconds)
        val elapsedMs = t0.elapsed().inWholeMilliseconds
        var timedOut = false
        try {
            withTimeout(15.milliseconds) { sleep(2.seconds) }
        } catch (_: ExactTimeoutException) {
            timedOut = true
        } catch (e: ExactError) {
            if (e.code == "E_TIMEOUT") timedOut = true
        }
        val iv = interval(10.milliseconds)
        iv.next()
        val wall = nowMs()
        val rnd = randomBytes(16)
        return if (elapsedMs >= 10 && timedOut && wall > 0L && rnd.size == 16) {
            "PHONE timers OK: elapsed=${elapsedMs}ms timeout=true wall=$wall rnd=${rnd.size}"
        } else {
            "PHONE timers FAIL: elapsed=$elapsedMs timeout=$timedOut"
        }
    }

    private suspend fun probeLife(): String {
        val st = Life.state()
        val bgTask = Life.beginBackgroundTask("phone-check-flush")
        val id = bgTask.id
        bgTask.end()
        return if (id != 0L) {
            "PHONE life OK: state=${st.name.lowercase()} bgTask=$id"
        } else {
            "PHONE life FAIL: bgTask=$id"
        }
    }

    private suspend fun probeSecret(): String {
        val payload = "kotlin-native-ios-secret-value".encodeToByteArray()
        Secrets.write("phone_secret", payload)
        val readBack = Secrets.read("phone_secret")
        Secrets.delete("phone_secret")
        val afterDel = Secrets.read("phone_secret")
        return if (readBack?.decodeToString() == "kotlin-native-ios-secret-value" && afterDel == null) {
            "PHONE secret OK: roundtrip=${readBack.size}B deleted=true"
        } else {
            "PHONE secret FAIL: read=${readBack?.size} afterDel=${afterDel != null}"
        }
    }

    private suspend fun probeEnclave(): String {
        try { Secrets.Keys.delete("enclave_key") } catch (_: ExactError) {}
        try { Secrets.Keys.delete("peer_key") } catch (_: ExactError) {}
        val k1 = Secrets.Keys.make("enclave_key")
        val k2 = Secrets.Keys.make("peer_key")
        val sig = Secrets.Keys.sign("enclave_key", "exact-kt-msg".encodeToByteArray())
        val shared = Secrets.Keys.agree("enclave_key", k2.publicKey)
        Secrets.Keys.delete("enclave_key")
        Secrets.Keys.delete("peer_key")
        return if (k1.publicKey.isNotEmpty() && sig.isNotEmpty() && shared.isNotEmpty()) {
            "PHONE enclave OK: pub=${k1.publicKey.size}B sig=${sig.size}B ecdh=${shared.size}B hw=${k1.hardwareBacked}"
        } else {
            "PHONE enclave FAIL: pub=${k1.publicKey.size} sig=${sig.size} ecdh=${shared.size}"
        }
    }

    private suspend fun probeFiles(): String {
        val dirs = Files.dirs()
        val asset = Files.assetString("welcome.txt")?.trim() ?: ""
        Files.Private.write("kn/note.txt", "hello-private")
        val priv = Files.Private.readString("kn/note.txt") ?: ""
        val targetPath = "${dirs.data}/kn-blocking.txt"
        val wrote = blocking {
            val f = fopen(targetPath, "wb") ?: return@blocking false
            try {
                val bytes = "posix-write-ok".encodeToByteArray()
                bytes.usePinned { p ->
                    fwrite(p.addressOf(0), 1u, bytes.size.convert(), f).toInt() == bytes.size
                }
            } finally {
                fclose(f)
            }
        }
        Files.Private.remove("kn/note.txt")
        return if (dirs.data.isNotEmpty() && asset == "hello-from-asset" && priv == "hello-private" && wrote) {
            "PHONE files OK: asset=$asset priv=$priv blocking=true"
        } else {
            "PHONE files FAIL: data=${dirs.data.isNotEmpty()} asset=$asset priv=$priv wrote=$wrote"
        }
    }

    private suspend fun probeBackground(): String {
        val avail = Background.availability()
        Background.register(
            "refresh",
            Background.TaskSpec.refresh(source = "bgRefresh", earliestMs = 15L * 60L * 1000L),
        )
        Background.request("refresh", Background.RequestSpec(earliestMs = 60_000L))
        return "PHONE background OK: lifetime=${avail.lifetime} registered=true"
    }

    private suspend fun probeHttpStream(): String {
        if (!ensureServers()) return "PHONE http_stream FAIL: server"
        return Http.get("http://127.0.0.1:18422/stream").open().use { reply ->
            val sb = StringBuilder()
            while (true) {
                val chunk = reply.chunk() ?: break
                sb.append(chunk.decodeToString())
            }
            val got = sb.toString()
            if (reply.status == 200 && got == "alpha-beta-gamma") {
                "PHONE http_stream OK: status=${reply.status} body=$got"
            } else {
                "PHONE http_stream FAIL: status=${reply.status} body=$got"
            }
        }
    }

    private suspend fun probeHttpUpload(): String {
        if (!ensureServers()) return "PHONE http_upload FAIL: server"
        val (sender, body) = Http.bodyChannel()
        val feeder = fork {
            sender.send("part1-")
            sender.send("part2")
            sender.close()
        }
        val streamEcho = Http.post("http://127.0.0.1:18422/echo").bodyStream(body).send()
        feeder.await()
        val dirs = Files.dirs()
        val dlPath = "${dirs.caches}/kn-dl.bin"
        val saved = Http.get("http://127.0.0.1:18422/blob").saveToFile(dlPath)
        val ok = streamEcho.status == 200 &&
            streamEcho.text() == "part1-part2" &&
            saved.status == 200 &&
            saved.bytesWritten == 22L
        return if (ok) {
            "PHONE http_upload OK: stream=${streamEcho.text()} saved=${saved.bytesWritten}B"
        } else {
            "PHONE http_upload FAIL: echo=${streamEcho.text()} saved=${saved.bytesWritten}"
        }
    }

    private suspend fun probeHttpTransfer(): String {
        if (!ensureServers()) return "PHONE http_transfer FAIL: server"
        val dirs = Files.dirs()
        val dst = "${dirs.caches}/kn-bg-transfer.bin"
        val started = Http.backgroundDownload("http://127.0.0.1:18422/blob", dst)
            .id("kn-bg-1")
            .start()
        val all = Http.backgroundTransfers()
        Http.cancelBackgroundTransfer(started.id)
        Http.forgetBackgroundTransfer(started.id)
        return if (started.id == "kn-bg-1" && all.any { it.id == "kn-bg-1" }) {
            "PHONE http_transfer OK: id=${started.id} listed=${all.size}"
        } else {
            "PHONE http_transfer FAIL: id=${started.id} listed=${all.size}"
        }
    }

    private suspend fun probeWebSocket(): String {
        if (!ensureServers()) return "PHONE websocket FAIL: server"
        val sock = Socket.connect("ws://127.0.0.1:18423/ws").protocol("chat.v1").open()
        val (tx, rx) = sock.split()
        tx.sendText("ping-kn")
        val m1 = (rx.recv() as? Socket.Message.Text)?.text ?: ""
        tx.sendBinary(byteArrayOf(1, 2, 3, 4))
        val m2 = (rx.recv() as? Socket.Message.Binary)?.bytes?.size ?: -1
        tx.close(1000, "done")
        return if (sock.protocol == "chat.v1" && m1 == "echo:ping-kn" && m2 == 4) {
            "PHONE websocket OK: proto=${sock.protocol} text=$m1 bin=${m2}B"
        } else {
            "PHONE websocket FAIL: proto=${sock.protocol} text=$m1 bin=$m2"
        }
    }

    private suspend fun probeTcpUdp(): String = blocking {
        memScoped {
            // TCP loopback roundtrip
            val sfd = bindLoopbackTcp(0)
            if (sfd < 0) return@blocking "PHONE tcp_udp FAIL: bind tcp"
            val saddr = alloc<sockaddr_in>()
            val slen = alloc<socklen_tVar>()
            slen.value = sizeOf<sockaddr_in>().convert()
            getsockname(sfd, saddr.ptr.reinterpret(), slen.ptr)
            val port = fromNetPort(saddr.sin_port)

            val srv = Worker.start(errorReporting = false, name = "tcp-echo")
            val fut = srv.execute(TransferMode.UNSAFE, { sfd }) { lfd ->
                val cfd = accept(lfd, null, null)
                if (cfd >= 0) {
                    val buf = readExactFd(cfd, 3)
                    if (buf != null) writeAllFd(cfd, buf)
                    close(cfd)
                }
                close(lfd)
            }

            val cfd = socket(AF_INET, SOCK_STREAM, 0)
            val dst = alloc<sockaddr_in>()
            memset(dst.ptr, 0, sizeOf<sockaddr_in>().convert())
            dst.sin_len = sizeOf<sockaddr_in>().toUByte()
            dst.sin_family = AF_INET.toUByte()
            dst.sin_port = toNetPort(port)
            dst.sin_addr.s_addr = 0x0100007fu
            val connOk = connect(cfd, dst.ptr.reinterpret(), sizeOf<sockaddr_in>().convert()) == 0
            val tcpGot = if (connOk && writeAllFd(cfd, "tcp".encodeToByteArray())) {
                readExactFd(cfd, 3)?.decodeToString() ?: ""
            } else ""
            close(cfd)
            fut.result
            srv.requestTermination(processScheduledJobs = true).result

            // UDP loopback roundtrip
            val ufd = socket(AF_INET, SOCK_DGRAM, 0)
            val uaddr = alloc<sockaddr_in>()
            memset(uaddr.ptr, 0, sizeOf<sockaddr_in>().convert())
            uaddr.sin_len = sizeOf<sockaddr_in>().toUByte()
            uaddr.sin_family = AF_INET.toUByte()
            uaddr.sin_port = 0u
            uaddr.sin_addr.s_addr = 0x0100007fu
            bind(ufd, uaddr.ptr.reinterpret(), sizeOf<sockaddr_in>().convert())
            val ulen = alloc<socklen_tVar>()
            ulen.value = sizeOf<sockaddr_in>().convert()
            getsockname(ufd, uaddr.ptr.reinterpret(), ulen.ptr)
            val payload = "udp".encodeToByteArray()
            payload.usePinned { p ->
                sendto(ufd, p.addressOf(0), payload.size.convert(), 0, uaddr.ptr.reinterpret(), sizeOf<sockaddr_in>().convert())
            }
            val rbuf = ByteArray(8)
            val rn = rbuf.usePinned { p -> recvfrom(ufd, p.addressOf(0), rbuf.size.convert(), 0, null, null).toInt() }
            close(ufd)
            val udpGot = if (rn > 0) rbuf.decodeToString(0, rn) else ""

            if (tcpGot == "tcp" && udpGot == "udp") {
                "PHONE tcp_udp OK: tcp=$tcpGot udp=$udpGot"
            } else {
                "PHONE tcp_udp FAIL: tcp=$tcpGot udp=$udpGot"
            }
        }
    }

    private suspend fun probePackages(): String {
        val info = Device.getInfo()
        return if (info.os.isNotEmpty() && info.arch.isNotEmpty()) {
            "PHONE packages OK: os=${info.os} arch=${info.arch} cpus=${info.logicalCpus.toInt()}"
        } else {
            "PHONE packages FAIL: empty os"
        }
    }

    private suspend fun probePlatform(): String {
        val got = Platform.mainThread { h ->
            val hasWin = h.window != null
            val hasVc = h.viewController != null
            "${h.kind.name.lowercase()}:win=$hasWin:vc=$hasVc"
        }
        return if (got == "ios:win=true:vc=true") {
            "PHONE platform OK: $got"
        } else {
            "PHONE platform FAIL: $got"
        }
    }

    suspend fun runAuto(directCheck: String): Table<ProbeLine> {
        if (directCheck.isEmpty()) {
            return TableBuilder<ProbeLine>(ProbeLine).finish()
        }
        val checks = listOf(
            "tables" to runCatching { probeTables() }.getOrElse { "PHONE tables FAIL: $it" },
            "concurrent" to runCatching { probeConcurrent() }.getOrElse { "PHONE concurrent FAIL: $it" },
            "direct" to runCatching { probeDirect(directCheck) }.getOrElse { "PHONE direct FAIL: $it" },
            "package" to runCatching { probePackage() }.getOrElse { "PHONE package FAIL: $it" },
            "framework" to runCatching { probeFramework() }.getOrElse { "PHONE framework FAIL: $it" },
            "timers" to runCatching { probeTimers() }.getOrElse { "PHONE timers FAIL: $it" },
            "life" to runCatching { probeLife() }.getOrElse { "PHONE life FAIL: $it" },
            "secret" to runCatching { probeSecret() }.getOrElse { "PHONE secret FAIL: $it" },
            "enclave" to runCatching { probeEnclave() }.getOrElse { "PHONE enclave FAIL: $it" },
            "files" to runCatching { probeFiles() }.getOrElse { "PHONE files FAIL: $it" },
            "background" to runCatching { probeBackground() }.getOrElse { "PHONE background FAIL: $it" },
            "http_stream" to runCatching { probeHttpStream() }.getOrElse { "PHONE http_stream FAIL: $it" },
            "http_upload" to runCatching { probeHttpUpload() }.getOrElse { "PHONE http_upload FAIL: $it" },
            "http_transfer" to runCatching { probeHttpTransfer() }.getOrElse { "PHONE http_transfer FAIL: $it" },
            "websocket" to runCatching { probeWebSocket() }.getOrElse { "PHONE websocket FAIL: $it" },
            "tcp_udp" to runCatching { probeTcpUdp() }.getOrElse { "PHONE tcp_udp FAIL: $it" },
            "packages" to runCatching { probePackages() }.getOrElse { "PHONE packages FAIL: $it" },
            "platform" to runCatching { probePlatform() }.getOrElse { "PHONE platform FAIL: $it" },
        )
        val out = TableBuilder<ProbeLine>(ProbeLine, initialCapacity = checks.size)
        for ((id, line) in checks) {
            emitLog(line)
            out.push(ProbeLine(id = id, line = line))
        }
        // Trigger a refresh of `readRefresh` so the refresh probe observes v1 -> v2.
        if (refreshStep == 1) {
            refreshStep = 2
            refresh("readRefresh")
        }
        return out.finish()
    }

    suspend fun streamPrice(out: Stream<Price>) {
        out.send(Price(amount = 42.0, currency = "USD"))
        out.close()
    }

    suspend fun streamTicks(out: EveryStream<Double>) {
        out.send(1.0)
        out.send(2.0)
        out.send(3.0)
        out.close()
    }

    suspend fun streamRows(out: Stream<Table<Order>>) {
        val b = TableBuilder<Order>(Order, initialCapacity = 2)
        b.push(Order(price = 10.0, quantity = 1.0, active = true, name = "s1"))
        b.push(Order(price = 20.0, quantity = 2.0, active = true, name = "s2"))
        out.send(b.finish())
        out.close()
    }

    suspend fun streamBytes(out: Stream<Bytes>) {
        out.send(Bytes("ok"))
        out.close()
    }

    suspend fun streamCount(id: String, out: Stream<Double>) {
        out.send(id.length.toDouble())
        out.close()
    }

    suspend fun streamSilent(out: Stream<Double>) {
        out.close()
    }

    fun checkStreams(summary: String): String {
        val ok = summary == "42:USD|3|2|b2s=|1,2|true"
        val line = if (ok) {
            "PHONE streams OK: $summary"
        } else {
            "PHONE streams WAIT: $summary"
        }
        if (ok) emitLog(line)
        return line
    }

    fun readRefresh(): String = "v$refreshStep"

    fun reportAllDone(autoCount: Double, streamsCheck: String, refreshVal: String): String {
        if (!reportedDone && autoCount >= 18.0 && streamsCheck.startsWith("PHONE streams OK:") && refreshVal == "v2") {
            reportedDone = true
            emitLog("PHONE refresh OK: val=$refreshVal")
            emitLog("PHONE ALL_DONE OK: 20/20")
            return "ALL_DONE 20/20"
        }
        return "running auto=${autoCount.toInt()} refresh=$refreshVal"
    }

    fun bgRefresh(): String = "bg-refresh-ok"
    fun bgProcess(): String = "bg-process-ok"
}

val exactApp = exactExport(
    ::PhoneCheckApp,
    "runAuto",
    "streamPrice",
    "streamTicks",
    "streamRows",
    "streamBytes",
    "streamCount",
    "streamSilent",
    "checkStreams",
    "readRefresh",
    "reportAllDone",
    "bgRefresh",
    "bgProcess",
    direct = listOf("summarizeDirect", "pingDirect", "greetDirect", "checkDirectErr"),
)

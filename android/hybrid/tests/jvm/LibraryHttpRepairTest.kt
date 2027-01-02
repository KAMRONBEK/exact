package exact.android

import exact.android.LibraryHttpTest.Req
import exact.android.LibraryHttpTest.SocketPeer
import exact.android.LibraryHttpTest.WsEv
import exact.android.LibraryHttpTest.decodeHeaders
import exact.android.LibraryHttpTest.encodeHead
import exact.android.LibraryHttpTest.encodeWsSpec
import exact.android.LibraryHttpTest.readClientWsFrame
import exact.android.LibraryHttpTest.readRequest as readReq
import exact.android.LibraryHttpTest.upgrade
import exact.android.LibraryHttpTest.writeServerWsFrame as writeWsFrame
import java.io.BufferedInputStream
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.net.InetAddress
import java.net.Proxy
import java.net.ProxySelector
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketAddress
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.util.Base64
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.FutureTask
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

/** Failing-first JVM tests for Android HTTP, transfer, and WebSocket repairs (LLP 1279 step 5b). */
object LibraryHttpRepairTest {
    private val loopback = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))
    private val emptyBuf = ByteBuffer.allocate(0)
    private const val EV_PROGRESS = 6
    private const val FLAG_REPORT_PROGRESS = 0x80

    private data class RawEv(val kind: Int, val status: Int, val data: ByteArray, val extra: Long)

    private fun encodeTransferSpec(
        id: String,
        direction: String,
        method: String,
        url: String,
        filePath: String,
        headers: List<Pair<String, String>> = emptyList(),
    ): ByteBuffer {
        val strs = ArrayList<ByteArray>()
        for (s in listOf(id, direction, method, url, filePath)) {
            strs.add(s.toByteArray(StandardCharsets.UTF_8))
        }
        for ((k, v) in headers) {
            strs.add(k.toByteArray(StandardCharsets.UTF_8))
            strs.add(v.toByteArray(StandardCharsets.UTF_8))
        }
        val total = 4 + strs.sumOf { 4 + it.size }
        val buf = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
        for (i in 0 until 5) buf.putInt(strs[i].size).put(strs[i])
        buf.putInt(headers.size)
        for (i in 5 until strs.size) buf.putInt(strs[i].size).put(strs[i])
        buf.flip()
        return buf
    }

    @JvmStatic
    fun main(args: Array<String>) {
        check(validWsText("typing".toByteArray()))
        check(validWsText("café".toByteArray()))
        check(!validWsText("typing".toByteArray() + 0xc3.toByte()))
        val checks = listOf(
            "item6_zero_los_slice_and_slow_reader" to ::testItem6ZeroLosAndSlowReader,
            "item9_duplicate_running_transfer" to ::testItem9DuplicateRunningTransfer,
            "item10_transfer_forget_and_pruning" to ::testItem10ForgetAndPruning,
            "item11_upload_reply_and_404_download" to ::testItem11UploadReplyAnd404Download,
            "item13_transfer_stop_and_range_resume" to ::testItem13StopAndRangeResume,
            "job_waits_for_the_run_of_the_app" to ::testJobWaitsForTheRunOfTheApp,
            "managers_of_one_store_keep_each_others_records" to ::testManagersOfOneStoreKeepEachOthersRecords,
            "item14_monotonic_job_ids" to ::testItem14MonotonicJobIds,
            "item16_transfer_manual_redirect_strips_auth_and_enforces_grants" to ::testItem16TransferManualRedirect,
            "item18_ws_close_handshake_drains_5_msgs" to ::testItem18WsCloseHandshake,
            "item19_ws_50_messages_and_close_20ms_reader" to ::testItem19Ws50MessagesAndClose,
            "ws_reset_during_send" to ::testResetDuringSend,
            "ws_message_limit" to ::testWsMessageLimit,
            "ws_host_and_port" to ::testWsHostAndPort,
            "http_keeps_port_zero" to ::testHttpKeepsPortZero,
            "item20_http_and_ws_error_kinds_401_503_utf8" to ::testItem20ErrorKindsAndWs401503,
            "item21_ws_zero_idle_wakeups_timeout_and_proxy" to ::testItem21ZeroWakeupsTimeoutProxy,
            "item22_300_open_http_streams_plus_one" to ::testItem22ThreeHundredOpenHttpStreams,
            "item22_300_open_ws_sockets_plus_one" to ::testItem22ThreeHundredWsSockets,
            "item23_foreground_upload_and_download_progress" to ::testItem23ForegroundProgress,
            "audit_foreground_404_save_to_file_preserves_dest" to ::testAuditForeground404File,
            "audit_http_worker_interrupt_not_poisoned" to ::testAuditWorkerInterruptNotPoisoned,
            "audit_sibling_close_preserves_active_transfer_manager" to ::testAuditSiblingClosePreservesActiveManager,
        )
        val failures = ArrayList<String>()
        val selected = if (args.isEmpty()) checks else args.map { arg -> checks.single { it.first == arg } }
        for ((name, fn) in selected) {
            try {
                fn()
                println("PASS $name")
            } catch (t: Throwable) {
                println("FAIL $name: ${t.message}")
                failures.add("$name: ${t.message}")
            }
        }
        if (failures.isNotEmpty()) {
            System.err.println("${failures.size} check(s) failed:\n" + failures.joinToString("\n"))
            kotlin.system.exitProcess(1)
        }
        println("LibraryHttpRepairTest passed")
    }

    private fun testHttpKeepsPortZero() {
        check(URL("http://1.1.1.1:0/").portOrDefault == 0 && URL("http://1.1.1.1/").portOrDefault == 80)
        check(originKeyOf("https://1.1.1.1:0/") == "https://1.1.1.1:0")
        check(originKeyOf("https://1.1.1.1/") == originKeyOf("https://1.1.1.1:443/"))
        val policy = TransferGrantPolicy.parse("net.fetch https://1.1.1.1", "1.1.1.1")
        check(policy.checkRedirectUrl("https://1.1.1.1/") == null)
        check(policy.checkRedirectUrl("https://1.1.1.1:0/")!!.contains("outside net.fetch grants"))
    }

    private fun testItem9DuplicateRunningTransfer() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i9-${System.nanoTime()}").apply { mkdirs() }
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val release = CountDownLatch(1)
        val t = thread(isDaemon = true) {
            runCatching {
                server.soTimeout = 4000
                server.accept().use { s ->
                    readReq(BufferedInputStream(s.getInputStream()))
                    val out = s.getOutputStream()
                    out.write("HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n12345".toByteArray())
                    out.flush()
                    release.await(4, TimeUnit.SECONDS)
                    runCatching { out.write("67890".toByteArray()); out.flush() }
                }
            }
        }
        val mgr = LibraryTransferManager(dir, null, 1L, { _, _ -> }, {})
        try {
            val dest = File(dir, "slow.bin").absolutePath
            val r1 = mgr.start(encodeTransferSpec("dup-1", "download", "GET", "http://127.0.0.1:$port/slow", dest))
            check(r1[0] == 1.toByte())
            val r2 = mgr.start(encodeTransferSpec("dup-1", "download", "GET", "http://127.0.0.1:$port/slow", dest))
            val msg = String(r2, 1, r2.size - 1, StandardCharsets.UTF_8)
            check(r2[0] == 0.toByte() && msg.startsWith("E_ALREADY_RUNNING:")) {
                "duplicate running id must fail with E_ALREADY_RUNNING, got ok=${r2[0]} msg=$msg"
            }
        } finally {
            mgr.cancel("dup-1")
            release.countDown()
            mgr.close()
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testItem11UploadReplyAnd404Download() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i11-${System.nanoTime()}").apply { mkdirs() }
        val upFile = File(dir, "up.txt").apply { writeText("hello-upload") }
        val keepFile = File(dir, "keep.bin").apply { writeText("keep-me") }
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val t = thread(isDaemon = true) {
            repeat(2) {
                server.accept().use { s ->
                    val req = readReq(BufferedInputStream(s.getInputStream()))!!
                    val out = s.getOutputStream()
                    if (req.path == "/up") {
                        val body = """{"saved":true}"""
                        out.write("HTTP/1.1 201 Created\r\nX-Upload-Id: u-99\r\nContent-Length: ${body.length}\r\nConnection: close\r\n\r\n$body".toByteArray())
                    } else {
                        out.write("HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmissing".toByteArray())
                    }
                    out.flush()
                }
            }
        }
        val updates = LinkedBlockingQueue<String>()
        val mgr = LibraryTransferManager(dir, null, 2L, { _, b -> updates.offer(String(b, StandardCharsets.UTF_8)) }, {})
        try {
            val r1 = mgr.start(encodeTransferSpec("up-1", "upload", "PUT", "http://127.0.0.1:$port/up", upFile.absolutePath))
            check(r1[0] == 1.toByte())
            var upEvent = ""
            val d1 = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < d1) {
                val u = updates.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (u.contains("\"id\":\"up-1\"") && !u.contains("\"kind\":\"progress\"")) {
                    upEvent = u
                    break
                }
            }
            val expectedB64 = Base64.getEncoder().encodeToString("""{"saved":true}""".toByteArray())
            check(upEvent.contains("\"status\":201") && upEvent.contains("u-99") && upEvent.contains(expectedB64)) {
                "upload completion event missing status/headers/body: $upEvent"
            }

            val r2 = mgr.start(encodeTransferSpec("dl-404", "download", "GET", "http://127.0.0.1:$port/404", keepFile.absolutePath))
            check(r2[0] == 1.toByte())
            var dlEvent = ""
            val d2 = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < d2) {
                val u = updates.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (u.contains("\"id\":\"dl-404\"") && !u.contains("\"kind\":\"progress\"")) {
                    dlEvent = u
                    break
                }
            }
            check(dlEvent.contains("\"kind\":\"failed\"") && dlEvent.contains("\"status\":404")) {
                "404 download must fail with status 404, got: $dlEvent"
            }
            check(keepFile.readText() == "keep-me") { "404 download modified existing file!" }
            mgr.close()

            val mgr2 = LibraryTransferManager(dir, null, 3L, { _, _ -> }, {})
            val st = String(mgr2.status("up-1"), StandardCharsets.UTF_8)
            check(st.contains("u-99") && st.contains(expectedB64)) {
                "upload reply not persisted across relaunch: $st"
            }
            mgr2.close()
        } finally {
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testItem16TransferManualRedirect() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i16-${System.nanoTime()}").apply { mkdirs() }
        val serverB = ServerSocket(0, 8, loopback)
        val portB = serverB.localPort
        val gotAuthOnB = AtomicReference("")
        val tB = thread(isDaemon = true) {
            runCatching {
                serverB.soTimeout = 4000
                serverB.accept().use { s ->
                    val req = readReq(BufferedInputStream(s.getInputStream()))!!
                    gotAuthOnB.set(req.headers.firstOrNull { it.first.equals("authorization", true) }?.second ?: "")
                    s.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray())
                }
            }
        }
        val serverA = ServerSocket(0, 8, loopback)
        val portA = serverA.localPort
        val tA = thread(isDaemon = true) {
            runCatching {
                serverA.soTimeout = 4000
                serverA.accept().use { s ->
                    readReq(BufferedInputStream(s.getInputStream()))
                    s.getOutputStream().write("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:$portB/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                }
            }
        }
        val updates = LinkedBlockingQueue<String>()
        val mgr = LibraryTransferManager(dir, null, 4L, { _, b -> updates.offer(String(b, StandardCharsets.UTF_8)) }, {})
        try {
            val dest = File(dir, "r.bin").absolutePath
            mgr.start(
                encodeTransferSpec(
                    "redir-1", "download", "GET", "http://127.0.0.1:$portA/start", dest,
                    listOf("Authorization" to "Bearer top-secret"),
                ),
            )
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < deadline) {
                val u = updates.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (u.contains("\"id\":\"redir-1\"") && !u.contains("\"kind\":\"progress\"")) break
            }
            check(gotAuthOnB.get().isEmpty()) {
                "cross-origin redirect leaked Authorization header: ${gotAuthOnB.get()}"
            }

            // Now enforce explicit grants: redirect to ungranted portB must be refused.
            val updates2 = LinkedBlockingQueue<String>()
            val mgrGrant = LibraryTransferManager(
                dir, null, 41L,
                { _, b -> updates2.offer(String(b, StandardCharsets.UTF_8)) },
                {},
                grants = "net.fetch http://127.0.0.1:$portA",
            )
            val tA2 = thread(isDaemon = true) {
                runCatching {
                    serverA.accept().use { s ->
                        readReq(BufferedInputStream(s.getInputStream()))
                        s.getOutputStream().write("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:$portB/denied\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                    }
                }
            }
            val dest2 = File(dir, "r2.bin")
            mgrGrant.start(
                encodeTransferSpec("redir-denied", "download", "GET", "http://127.0.0.1:$portA/start", dest2.absolutePath),
            )
            var deniedEv = ""
            val dl2 = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < dl2) {
                val u = updates2.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (u.contains("\"id\":\"redir-denied\"") && !u.contains("\"kind\":\"progress\"")) {
                    deniedEv = u
                    break
                }
            }
            check(deniedEv.contains("\"kind\":\"failed\"") && deniedEv.contains("outside net.fetch grants")) {
                "ungranted redirect should fail, got: $deniedEv"
            }
            check(!dest2.exists()) { "denied redirect created destination file!" }
            mgrGrant.close()
            tA2.join(2000)
        } finally {
            mgr.close()
            serverA.close()
            serverB.close()
            tA.join(2000)
            tB.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testItem18WsCloseHandshake() {
        val server = ServerSocket(0, 16, loopback)
        val port = server.localPort
        val stop = AtomicBoolean(false)
        val srvThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val sock = try { server.accept() } catch (_: Throwable) { break }
                thread(isDaemon = true) {
                    sock.use { s ->
                        val input = BufferedInputStream(s.getInputStream())
                        val req = readReq(input) ?: return@thread
                        val out = s.getOutputStream()
                        upgrade(req, out)
                        if (req.path == "/delayed") {
                            var seen = 0
                            while (true) {
                                val (op, _) = readClientWsFrame(input) ?: break
                                if (op == 0x1) seen++
                                else if (op == 0x8) {
                                    Thread.sleep(120)
                                    val reason = "got:$seen".toByteArray()
                                    val pay = ByteArray(2 + reason.size)
                                    pay[0] = (4002 ushr 8).toByte()
                                    pay[1] = (4002 and 0xFF).toByte()
                                    System.arraycopy(reason, 0, pay, 2, reason.size)
                                    writeWsFrame(out, 0x8, pay)
                                    break
                                }
                            }
                        } else if (req.path == "/rst") {
                            while (true) {
                                val (op, _) = readClientWsFrame(input) ?: break
                                if (op == 0x8) {
                                    s.setSoLinger(true, 0)
                                    s.close()
                                    break
                                }
                            }
                        }
                    }
                }
            }
        }
        val queues = ConcurrentHashMap<Long, LinkedBlockingQueue<WsEv>>()
        val pool = NioLibrarySocketsPool(
            10L,
            { _, id, k, al, ai, d1, d2 ->
                queues.computeIfAbsent(id) { LinkedBlockingQueue() }
                    .offer(WsEv(k, al, ai, d1 ?: ByteArray(0), d2 ?: ByteArray(0)))
            },
            {},
        )
        try {
            val q1 = queues.computeIfAbsent(1L) { LinkedBlockingQueue() }
            pool.connect(1L, encodeWsSpec("ws://127.0.0.1:$port/delayed"))
            check(q1.poll(5, TimeUnit.SECONDS)!!.kind == 1)
            val t0 = System.nanoTime()
            for (i in 0 until 5) {
                pool.send(1L, (i + 1).toLong(), 1, ByteBuffer.wrap("m-$i".toByteArray()))
            }
            pool.closeSocket(1L, 4001, "cli")
            var sentOk = 0
            var closed: WsEv? = null
            val dl = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < dl) {
                val ev = q1.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (ev.kind == 3 && ev.argInt == 1) sentOk++
                else if (ev.kind == 4) { closed = ev; break }
            }
            val elapsedMs = (System.nanoTime() - t0) / 1_000_000L
            check(closed != null) { "never received Closed" }
            check(sentOk == 5) { "only $sentOk/5 queued messages sent before close" }
            check(closed.argInt == 4002 && String(closed.d1) == "got:5" && closed.argLong == 1L) {
                "expected peer close 4002/got:5/clean=1, got code=${closed.argInt} reason=${String(closed.d1)} clean=${closed.argLong}"
            }
            check(elapsedMs >= 100L) { "closed immediately in ${elapsedMs}ms without awaiting peer Close" }

            val q2 = queues.computeIfAbsent(2L) { LinkedBlockingQueue() }
            pool.connect(2L, encodeWsSpec("ws://127.0.0.1:$port/rst"))
            check(q2.poll(5, TimeUnit.SECONDS)!!.kind == 1)
            pool.closeSocket(2L, 4001, "cli")
            val c2 = q2.poll(5, TimeUnit.SECONDS)!!
            check(c2.kind == 4 && c2.argLong == 0L) { "RST on close must report clean=false, got $c2" }
        } finally {
            pool.close()
            stop.set(true)
            server.close()
            srvThread.join(2000)
        }
    }

    private fun testItem19Ws50MessagesAndClose() {
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val t = thread(isDaemon = true) {
            server.accept().use { s ->
                val input = BufferedInputStream(s.getInputStream())
                val req = readReq(input)!!
                val out = s.getOutputStream()
                upgrade(req, out)
                for (i in 0 until 50) writeWsFrame(out, 0x1, "m-$i".toByteArray())
                val reason = "all-50".toByteArray()
                val closePay = ByteArray(2 + reason.size)
                closePay[0] = (1000 ushr 8).toByte()
                closePay[1] = (1000 and 0xFF).toByte()
                System.arraycopy(reason, 0, closePay, 2, reason.size)
                writeWsFrame(out, 0x8, closePay)
                s.shutdownOutput()
                readClientWsFrame(input)
            }
        }
        val q = LinkedBlockingQueue<WsEv>()
        val pool = NioLibrarySocketsPool(11L, { _, _, k, al, ai, d1, d2 -> q.offer(WsEv(k, al, ai, d1 ?: ByteArray(0), d2 ?: ByteArray(0))) }, {})
        try {
            pool.connect(1L, encodeWsSpec("ws://127.0.0.1:$port/fifty"))
            check(q.poll(5, TimeUnit.SECONDS)!!.kind == 1)
            Thread.sleep(100)
            val got = ArrayList<String>()
            var closedEv: WsEv? = null
            for (i in 0 until 55) {
                pool.read(1L, 1)
                Thread.sleep(20)
                val ev = q.poll(2, TimeUnit.SECONDS) ?: break
                if (ev.kind == 2) got.add(String(ev.d1))
                else if (ev.kind == 4) { closedEv = ev; break }
            }
            check(got.size == 50 && got == (0 until 50).map { "m-$it" }) {
                "expected 50 messages, got ${got.size}"
            }
            check(closedEv != null && closedEv.argInt == 1000 && String(closedEv.d1) == "all-50" && closedEv.argLong == 1L) {
                "expected clean close 1000/all-50 after 50 msgs, got $closedEv"
            }
        } finally {
            pool.close()
            server.close()
            t.join(2000)
        }
    }

    /** The start of a server frame. Its payload may never follow. */
    private fun frameHead(opcode: Int, fin: Boolean, length: Int): ByteArray {
        val head = ByteBuffer.allocate(10)
        return head.put(((if (fin) 0x80 else 0) or opcode).toByte()).put(127).putLong(length.toLong()).array()
    }

    private fun testResetDuringSend() {
        val server = ServerSocket(0, 2, loopback).apply { soTimeout = 5000 }
        val resume = CountDownLatch(1)
        val events = LinkedBlockingQueue<Pair<Long, Int>>()
        val pool = NioLibrarySocketsPool(
            14L,
            { _, id, kind, _, code, _, _ ->
                events.offer(id to if (kind == 4) code else kind)
                // Hold the selector in the second handshake until the first peer resets.
                if (id == 2L && kind == 1) check(resume.await(10, TimeUnit.SECONDS))
            },
            {},
        )
        fun connect(id: Long): Socket {
            pool.connect(id, encodeWsSpec("ws://127.0.0.1:${server.localPort}/"))
            val peer = server.accept().apply { soTimeout = 5000 }
            upgrade(readReq(BufferedInputStream(peer.getInputStream()))!!, peer.getOutputStream())
            check(events.poll(5, TimeUnit.SECONDS) == (id to 1))
            return peer
        }
        try {
            connect(1).use { first ->
                connect(2).use { second ->
                    pool.send(1, 1, 1, ByteBuffer.wrap("lost".toByteArray()))
                    first.setSoLinger(true, 0)
                    first.close()
                    resume.countDown()
                    val end = events.poll(5, TimeUnit.SECONDS)
                    check(end == (1L to 1006)) { "expected only socket 1 to close with 1006, got $end" }
                    pool.send(2, 2, 1, ByteBuffer.wrap("alive".toByteArray()))
                    val (_, bytes) = readClientWsFrame(BufferedInputStream(second.getInputStream()))!!
                    check(String(bytes) == "alive")
                    check(events.poll(5, TimeUnit.SECONDS) == (2L to 3))
                    connect(3).close()
                }
            }
        } finally {
            resume.countDown()
            pool.close()
            server.close()
        }
    }

    internal object ActorPeer : SocketPeer() {
        fun install(handle: Long, factory: LibrarySocketsFactory) = factory

        // Only the actor asks for a route. Its URL has a different port from the admitted address.
        fun addresses(port: Long, url: String): ByteArray {
            check(url == "ws://127.0.0.1:1/")
            return byteArrayOf(4, 127, 0, 0, 1, (port shr 8).toByte(), port.toByte())
        }
    }

    private fun testWsMessageLimit() {
        val limit = 1 shl 20
        val half = ByteArray(600 * 1024)
        val binary = 0x2
        // What the server sends, the limit of the socket, and the length of the message that arrives.
        val cases = listOf(
            Triple(listOf(frameHead(binary, true, 2 * limit), ByteArray(2 * limit)), limit, null),
            Triple(listOf(frameHead(binary, true, 2 * limit), ByteArray(2 * limit)), 64 shl 20, 2 * limit),
            Triple(listOf(frameHead(binary, true, limit), ByteArray(limit)), limit, limit),
            Triple(listOf(frameHead(binary, true, limit + 1)), limit, null),
            Triple(listOf(frameHead(binary, true, 64 shl 20), ByteArray(4 * limit)), limit, null),
            Triple(listOf(frameHead(binary, false, half.size), half, frameHead(0, true, half.size)), limit, null),
            Triple(listOf(frameHead(binary, true, Int.MAX_VALUE)), 64 shl 20, null),
        )
        for ((at, case) in cases.withIndex()) {
            val (parts, messageLimit, arrives) = case
            val closes = LinkedBlockingQueue<Int>()
            val server = ServerSocket(0, 1, loopback)
            val t = thread(isDaemon = true) {
                server.accept().use { s ->
                    val input = BufferedInputStream(s.getInputStream())
                    upgrade(readReq(input)!!, s.getOutputStream())
                    // The client may close before it has read everything.
                    val sender = thread(isDaemon = true) {
                        runCatching { for (part in parts) s.getOutputStream().write(part) }
                    }
                    val (op, bytes) = readClientWsFrame(input) ?: (0 to ByteArray(2))
                    closes.offer(if (op == 0x8) ByteBuffer.wrap(bytes).short.toInt() else -1)
                    sender.join(2000)
                }
            }
            val actor = messageLimit == limit
            val peer = if (actor) ActorPeer else SocketPeer()
            val factory = if (actor) installActorSockets(1) else LibrarySocketsFactory(peer::onEvent, peer::release)
            val events = peer.events
            val pool = factory.open(server.localPort.toLong())
            try {
                val port = if (actor) 1 else server.localPort
                pool.connect(1L, encodeWsSpec("ws://127.0.0.1:$port/"))
                pool.read(1L, 1)
                check(events.poll(5, TimeUnit.SECONDS)?.kind == 1)
                val ev = events.poll(5, TimeUnit.SECONDS)
                if (arrives == null) {
                    val why = "A WebSocket message takes at most ${messageLimit shr 20} MiB"
                    check(ev?.kind == 5 && String(ev.d1) == why) { "case $at: expected $why, got event ${ev?.kind}" }
                    val code = closes.poll(5, TimeUnit.SECONDS)
                    check(code == 1009) { "case $at: the server saw $code" }
                } else {
                    check(ev?.kind == 2 && ev.d1.size == arrives) { "case $at: expected $arrives bytes, got event ${ev?.kind}" }
                }
            } finally {
                pool.close()
                server.close()
                t.join(2000)
                check(peer.released.tryAcquire(5, TimeUnit.SECONDS))
                events.clear()
            }
        }
    }

    private fun testWsHostAndPort() {
        val server = ServerSocket(0, 1, InetAddress.getByName("::1"))
        val hosts = LinkedBlockingQueue<String>()
        val t = thread(isDaemon = true) {
            repeat(2) {
                server.accept().use { s ->
                    val req = readReq(BufferedInputStream(s.getInputStream()))!!
                    hosts.offer("${req.method} ${req.headers.single { it.first.equals("host", true) }.second}")
                }
            }
        }
        val events = LinkedBlockingQueue<WsEv>()
        fun pool(proxy: ProxySelector?) = NioLibrarySocketsPool(
            14L,
            { _, _, k, al, ai, d1, d2 -> events.offer(WsEv(k, al, ai, d1 ?: ByteArray(0), d2 ?: ByteArray(0))) },
            {},
            proxySelectorProvider = { proxy },
        )
        val direct = pool(null)
        val proxied = pool(object : ProxySelector() {
            override fun select(uri: URI) = listOf(Proxy(Proxy.Type.HTTP, server.localSocketAddress))
            override fun connectFailed(uri: URI, address: SocketAddress, error: IOException) {}
        })
        try {
            val address = "[::1]:${server.localPort}"
            direct.connect(1L, encodeWsSpec("ws://$address/"))
            check(hosts.poll(5, TimeUnit.SECONDS) == "GET $address")
            proxied.connect(1L, encodeWsSpec("wss://$address/"))
            check(hosts.poll(5, TimeUnit.SECONDS) == "CONNECT $address")

            events.clear()
            direct.connect(2L, encodeWsSpec("ws://127.0.0.1:0/"))
            val ev = generateSequence { events.poll(5, TimeUnit.SECONDS) }.first { String(it.d1).contains("port") }
            check(ev.kind == 5 && ev.argLong == NioLibrarySocketsPool.WS_ERR_INVALID_INPUT.toLong()) { "port 0: $ev" }
        } finally {
            direct.close()
            proxied.close()
            server.close()
            t.join(2000)
        }
    }

    private fun testItem20ErrorKindsAndWs401503() {
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val closedCodeFromClient = AtomicInteger(0)
        val t = thread(isDaemon = true) {
            repeat(3) {
                server.accept().use { s ->
                    val input = BufferedInputStream(s.getInputStream())
                    val req = readReq(input)!!
                    val out = s.getOutputStream()
                    when (req.path) {
                        "/401" -> {
                            out.write("HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"app\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                            out.flush()
                        }
                        "/503" -> {
                            out.write("HTTP/1.1 503 Service Unavailable\r\nRetry-After: 42\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                            out.flush()
                        }
                        "/badutf8" -> {
                            upgrade(req, out)
                            // Invalid UTF-8 bytes in a TEXT frame.
                            writeWsFrame(out, 0x1, byteArrayOf(0xFF.toByte(), 0xFE.toByte(), 0x80.toByte()))
                            val reply = readClientWsFrame(input)
                            if (reply != null && reply.first == 0x8 && reply.second.size >= 2) {
                                closedCodeFromClient.set(((reply.second[0].toInt() and 0xFF) shl 8) or (reply.second[1].toInt() and 0xFF))
                            }
                        }
                    }
                }
            }
        }
        val queues = ConcurrentHashMap<Long, LinkedBlockingQueue<WsEv>>()
        val pool = NioLibrarySocketsPool(
            12L,
            { _, id, k, al, ai, d1, d2 ->
                queues.computeIfAbsent(id) { LinkedBlockingQueue() }
                    .offer(WsEv(k, al, ai, d1 ?: ByteArray(0), d2 ?: ByteArray(0)))
            },
            {},
        )
        try {
            val q1 = queues.computeIfAbsent(1L) { LinkedBlockingQueue() }
            pool.connect(1L, encodeWsSpec("ws://127.0.0.1:$port/401"))
            val f1 = q1.poll(5, TimeUnit.SECONDS)!!
            val h1 = decodeHeaders(f1.d2)
            check(f1.kind == 5 && f1.argLong == NioLibrarySocketsPool.WS_ERR_HTTP_STATUS.toLong() && f1.argInt == 401 && h1.any { it.first.equals("www-authenticate", true) }) {
                "expected 401 HTTP_STATUS error with headers, got kind=${f1.kind} errKind=${f1.argLong} status=${f1.argInt} hdrs=$h1"
            }

            val q2 = queues.computeIfAbsent(2L) { LinkedBlockingQueue() }
            pool.connect(2L, encodeWsSpec("ws://127.0.0.1:$port/503"))
            val f2 = q2.poll(5, TimeUnit.SECONDS)!!
            val h2 = decodeHeaders(f2.d2)
            check(f2.kind == 5 && f2.argLong == NioLibrarySocketsPool.WS_ERR_HTTP_STATUS.toLong() && f2.argInt == 503 && h2.any { it.first.equals("retry-after", true) && it.second == "42" }) {
                "expected 503 HTTP_STATUS error with Retry-After, got kind=${f2.kind} errKind=${f2.argLong} status=${f2.argInt} hdrs=$h2"
            }

            val q3 = queues.computeIfAbsent(3L) { LinkedBlockingQueue() }
            pool.connect(3L, encodeWsSpec("ws://127.0.0.1:$port/badutf8"))
            check(q3.poll(5, TimeUnit.SECONDS)!!.kind == 1)
            pool.read(3L, 1)
            val f3 = q3.poll(5, TimeUnit.SECONDS)!!
            check(f3.kind == 5 && f3.argLong == NioLibrarySocketsPool.WS_ERR_PROTOCOL.toLong()) {
                "invalid UTF-8 text frame must fail socket with PROTOCOL error, got $f3"
            }
            t.join(2000)
            check(closedCodeFromClient.get() == 1007) {
                "expected Close 1007 sent to peer on invalid UTF-8, got ${closedCodeFromClient.get()}"
            }

            // HTTP connect refused -> NET_ERR_NO_CONNECTION (2)
            val deadPort = ServerSocket(0, 1, loopback).use { it.localPort }
            val errKind = CompletableFuture<Int>()
            val httpPool = UrlConnectionLibraryHttpPool(
                121L,
                { _, _, kind, status, _, _ ->
                    if (kind == LIB_HTTP_EV_FAILED) errKind.complete(status)
                },
                {},
            )
            httpPool.start(1L, encodeHead("http://127.0.0.1:$deadPort/", "GET"), LIB_HTTP_BODY_NONE, emptyBuf, 0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 2, 2000, false)
            val gotKind = errKind.get(5, TimeUnit.SECONDS)
            check(gotKind == NET_ERR_NO_CONNECTION) { "expected NET_ERR_NO_CONNECTION ($NET_ERR_NO_CONNECTION), got $gotKind" }
            httpPool.close()
        } finally {
            pool.close()
            server.close()
            t.join(2000)
        }
    }

    private fun testItem22ThreeHundredOpenHttpStreams() {
        val server = ServerSocket(0, 512, loopback)
        val port = server.localPort
        val stop = AtomicBoolean(false)
        val release = CountDownLatch(1)
        val acceptThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val sock = try { server.accept() } catch (_: Throwable) { break }
                thread(isDaemon = true) {
                    sock.use { s ->
                        val req = readReq(BufferedInputStream(s.getInputStream())) ?: return@thread
                        val out = s.getOutputStream()
                        if (req.path == "/fast") {
                            out.write("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfast".toByteArray())
                            out.flush()
                        } else {
                            out.write("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n2\r\nhi\r\n".toByteArray())
                            out.flush()
                            release.await(10, TimeUnit.SECONDS)
                            runCatching { out.write("0\r\n\r\n".toByteArray()); out.flush() }
                        }
                    }
                }
            }
        }
        val heads = CountDownLatch(300)
        val fastDone = CompletableFuture<String>()
        val pool = UrlConnectionLibraryHttpPool(
            13L,
            { _, id, kind, status, data, extra ->
                if (id in 1L..300L && kind == LIB_HTTP_EV_HEAD && status == 200) heads.countDown()
                if (id == 999L && kind == LIB_HTTP_EV_CHUNK && extra != 0L) {
                    fastDone.complete(String(data ?: ByteArray(0), StandardCharsets.UTF_8))
                }
            },
            {},
        )
        try {
            for (i in 1L..300L) {
                pool.start(i, encodeHead("http://127.0.0.1:$port/hold/$i", "GET"), LIB_HTTP_BODY_NONE, emptyBuf, 0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 1, 0, false)
            }
            check(heads.await(6, TimeUnit.SECONDS)) {
                "300 open streams did not all receive Head (${heads.count} still blocked by 100-conn cap!)"
            }
            pool.start(999L, encodeHead("http://127.0.0.1:$port/fast", "GET"), LIB_HTTP_BODY_NONE, emptyBuf, 0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 2, 3000, false)
            check(fastDone.get(4, TimeUnit.SECONDS) == "fast")
        } finally {
            release.countDown()
            pool.close()
            stop.set(true)
            server.close()
            acceptThread.join(2000)
        }
    }

    private fun testItem23ForegroundProgress() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i23-${System.nanoTime()}").apply { mkdirs() }
        val upFile = File(dir, "up.bin").apply { writeBytes(ByteArray(256 * 1024) { 'U'.code.toByte() }) }
        val downFile = File(dir, "down.bin")
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val t = thread(isDaemon = true) {
            repeat(2) {
                server.accept().use { s ->
                    val req = readReq(BufferedInputStream(s.getInputStream()))!!
                    val out = s.getOutputStream()
                    if (req.path == "/up") {
                        out.write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray())
                    } else {
                        val pay = ByteArray(256 * 1024) { 'D'.code.toByte() }
                        out.write("HTTP/1.1 200 OK\r\nContent-Length: ${pay.size}\r\nConnection: close\r\n\r\n".toByteArray())
                        out.write(pay)
                    }
                    out.flush()
                }
            }
        }
        val upProgress = AtomicInteger(0)
        val downProgress = AtomicInteger(0)
        val upDone = CountDownLatch(1)
        val downDone = CountDownLatch(1)
        lateinit var pool: UrlConnectionLibraryHttpPool
        pool = UrlConnectionLibraryHttpPool(
            14L,
            { _, id, kind, status, _, extra ->
                when (kind) {
                    EV_PROGRESS -> if (status == 0) upProgress.incrementAndGet() else downProgress.incrementAndGet()
                    LIB_HTTP_EV_CHUNK -> if (extra != 0L) upDone.countDown() else pool.readNext(id)
                    LIB_HTTP_EV_FILE_DONE -> downDone.countDown()
                }
            },
            {},
        )
        try {
            pool.start(
                1L, encodeHead("http://127.0.0.1:$port/up", "PUT"),
                LIB_HTTP_BODY_FILE, ByteBuffer.wrap(upFile.absolutePath.toByteArray()), 0L, -1L,
                LIB_HTTP_DEST_STREAM, emptyBuf, FLAG_REPORT_PROGRESS, 0L, true,
            )
            check(upDone.await(5, TimeUnit.SECONDS))
            check(upProgress.get() > 0) { "missing foreground upload progress events" }

            pool.start(
                2L, encodeHead("http://127.0.0.1:$port/down", "GET"),
                LIB_HTTP_BODY_NONE, emptyBuf, 0L, 0L,
                LIB_HTTP_DEST_FILE, ByteBuffer.wrap(downFile.absolutePath.toByteArray()), FLAG_REPORT_PROGRESS, 0L, false,
            )
            check(downDone.await(5, TimeUnit.SECONDS))
            check(downProgress.get() > 0) { "missing foreground download progress events" }
        } finally {
            pool.close()
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testAuditForeground404File() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-f404-${System.nanoTime()}").apply { mkdirs() }
        val keep = File(dir, "existing.bin").apply { writeText("must-not-clobber") }
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val t = thread(isDaemon = true) {
            server.accept().use { s ->
                readReq(BufferedInputStream(s.getInputStream()))
                s.getOutputStream().write("HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found".toByteArray())
            }
        }
        val written = AtomicLong(-1L)
        val done = CountDownLatch(1)
        val pool = UrlConnectionLibraryHttpPool(
            15L,
            { _, _, kind, _, _, extra ->
                if (kind == LIB_HTTP_EV_FILE_DONE) {
                    written.set(extra)
                    done.countDown()
                }
            },
            {},
        )
        try {
            pool.start(
                1L, encodeHead("http://127.0.0.1:$port/404", "GET"),
                LIB_HTTP_BODY_NONE, emptyBuf, 0L, 0L,
                LIB_HTTP_DEST_FILE, ByteBuffer.wrap(keep.absolutePath.toByteArray()), 0, 0L, false,
            )
            check(done.await(5, TimeUnit.SECONDS))
            check(written.get() == 0L) { "404 save_to_file must report bytes_written=0, got ${written.get()}" }
            check(keep.readText() == "must-not-clobber") { "404 save_to_file overwrote existing file with '${keep.readText()}'!" }
        } finally {
            pool.close()
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testItem6ZeroLosAndSlowReader() {
        val totalBytes = 4 * 1024 * 1024
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val serverSent = AtomicLong(0L)
        val t = thread(isDaemon = true) {
            runCatching {
                server.accept().use { s ->
                    s.sendBufferSize = 64 * 1024
                    readReq(BufferedInputStream(s.getInputStream()))
                    val out = s.getOutputStream()
                    out.write("HTTP/1.1 200 OK\r\nContent-Length: $totalBytes\r\nConnection: close\r\n\r\n".toByteArray())
                    val block = ByteArray(64 * 1024) { 'Z'.code.toByte() }
                    var left = totalBytes
                    while (left > 0) {
                        val n = minOf(block.size, left)
                        out.write(block, 0, n)
                        serverSent.addAndGet(n.toLong())
                        left -= n
                    }
                    out.flush()
                }
            }
        }
        val distinctArrays = java.util.Collections.newSetFromMap(java.util.IdentityHashMap<ByteArray, Boolean>())
        val firstChunk = CountDownLatch(1)
        val allDone = CountDownLatch(1)
        val received = AtomicLong(0L)
        val autoRead = AtomicBoolean(false)
        lateinit var pool: UrlConnectionLibraryHttpPool
        pool = UrlConnectionLibraryHttpPool(
            60L,
            { _, _, _, _, _, _ -> },
            {},
            onEventSlice = { _, id, kind, _, data, _, len, extra ->
                if (kind == LIB_HTTP_EV_CHUNK) {
                    if (data != null) synchronized(distinctArrays) { distinctArrays.add(data) }
                    received.addAndGet(len.toLong())
                    firstChunk.countDown()
                    if (extra != 0L) allDone.countDown()
                    else if (autoRead.get()) pool.readNext(id)
                }
            },
        )
        try {
            pool.start(
                1L, encodeHead("http://127.0.0.1:$port/big", "GET"),
                LIB_HTTP_BODY_NONE, emptyBuf, 0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 1, 0, false,
            )
            check(firstChunk.await(5, TimeUnit.SECONDS))
            Thread.sleep(500)
            val at500 = serverSent.get()
            Thread.sleep(700)
            val at1200 = serverSent.get()
            check(at1200 - at500 == 0L) {
                "slow reader backpressure leaked bytes while paused: at500=$at500 at1200=$at1200"
            }
            autoRead.set(true)
            pool.readNext(1L)
            check(allDone.await(10, TimeUnit.SECONDS))
            check(received.get() == totalBytes.toLong()) { "expected $totalBytes, got ${received.get()}" }
            check(distinctArrays.size == 1) {
                "zero-LOS slice callback must reuse 1 pooled ByteArray, saw ${distinctArrays.size}"
            }
        } finally {
            pool.close()
            server.close()
            t.join(2000)
        }
    }

    private fun testItem10ForgetAndPruning() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i10-${System.nanoTime()}").apply { mkdirs() }
        try {
            val store = File(dir, "exact-bg-transfers.json")
            val b64 = Base64.getEncoder()
            fun e(s: String) = b64.encodeToString(s.toByteArray(StandardCharsets.UTF_8))
            val now = System.currentTimeMillis()
            val oldTs = now - 8L * 24L * 60L * 60L * 1000L
            val sb = StringBuilder("#NEXT_JOB_ID=1414660097\n")
            // 1 expired (8 days old), 1 orphan running, and 260 recent completed records.
            sb.append(listOf(e("expired-1"), e("download"), e("GET"), e("http://127.0.0.1/e"), e("/tmp/e"), e("completed"), "10", "10", "200", "", "", "1", oldTs.toString()).joinToString("\t")).append('\n')
            sb.append(listOf(e("orphan-1"), e("download"), e("GET"), e("http://127.0.0.1/o"), e("/tmp/o"), e("running"), "5", "10", "", "", "", "2", now.toString()).joinToString("\t")).append('\n')
            for (i in 0 until 260) {
                sb.append(listOf(e("done-$i"), e("download"), e("GET"), e("http://127.0.0.1/$i"), e("/tmp/$i"), e("completed"), "1", "1", "200", "", "", "${10 + i}", (now - (260 - i) * 1000L).toString()).joinToString("\t")).append('\n')
            }
            store.writeText(sb.toString(), StandardCharsets.UTF_8)

            val mgr = LibraryTransferManager(dir, null, 100L, { _, _ -> }, {})
            check(mgr.status("expired-1").isEmpty()) { "8-day-old record was not pruned!" }
            val orphanSt = String(mgr.status("orphan-1"), StandardCharsets.UTF_8)
            check(orphanSt.contains("\"state\":\"failed\"")) { "orphan running record was not reconciled to failed: $orphanSt" }
            check(mgr.status("done-0").isEmpty() && mgr.status("done-259").isNotEmpty()) {
                "256-record terminal cap did not prune oldest records"
            }
            check(mgr.forget("done-259")) { "forget should return true on terminal record" }
            check(!mgr.forget("done-259")) { "second forget should return false" }
            check(mgr.status("done-259").isEmpty()) { "forgotten record still present" }
            mgr.close()
        } finally {
            dir.deleteRecursively()
        }
    }

    private fun testItem13StopAndRangeResume() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i13-${System.nanoTime()}").apply { mkdirs() }
        val payload = ByteArray(128 * 1024) { ((it * 31) and 0xFF).toByte() }
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val firstPartSent = CountDownLatch(1)
        val sawRangeHeader = AtomicReference("")
        val sawIfRangeHeader = AtomicReference("")
        val t = thread(isDaemon = true) {
            // Attempt 1: send first 32 KiB with ETag, then hold until stopped.
            runCatching {
                server.accept().use { s ->
                    readReq(BufferedInputStream(s.getInputStream()))
                    val out = s.getOutputStream()
                    out.write("HTTP/1.1 200 OK\r\nETag: \"v1\"\r\nContent-Length: ${payload.size}\r\nConnection: close\r\n\r\n".toByteArray())
                    out.write(payload, 0, 32 * 1024)
                    out.flush()
                    firstPartSent.countDown()
                    Thread.sleep(3000)
                }
            }
            // Attempt 2: serve 206 Partial Content for the remaining range.
            runCatching {
                server.accept().use { s ->
                    val req = readReq(BufferedInputStream(s.getInputStream()))!!
                    val range = req.headers.firstOrNull { it.first.equals("range", true) }?.second ?: ""
                    val ifRange = req.headers.firstOrNull { it.first.equals("if-range", true) }?.second ?: ""
                    sawRangeHeader.set(range)
                    sawIfRangeHeader.set(ifRange)
                    val start = range.removePrefix("bytes=").substringBefore('-').toInt()
                    val rem = payload.size - start
                    val out = s.getOutputStream()
                    out.write("HTTP/1.1 206 Partial Content\r\nETag: \"v1\"\r\nContent-Range: bytes $start-${payload.size - 1}/${payload.size}\r\nContent-Length: $rem\r\nConnection: close\r\n\r\n".toByteArray())
                    out.write(payload, start, rem)
                    out.flush()
                }
            }
        }
        val dest = File(dir, "resumed.bin")
        val mgr = LibraryTransferManager(dir, null, 130L, { _, _ -> }, {})
        try {
            // Start via JobService-like sync execution: stop mid-stream, then resume!
            val res = mgr.start(encodeTransferSpec("resume-1", "download", "GET", "http://127.0.0.1:$port/file", dest.absolutePath))
            check(res[0] == 1.toByte())
            check(firstPartSent.await(5, TimeUnit.SECONDS))
            Thread.sleep(100)
            mgr.stopForReschedule("resume-1")
            Thread.sleep(150)
            val midStatus = String(mgr.status("resume-1"), StandardCharsets.UTF_8)
            check(midStatus.contains("\"state\":\"running\"")) {
                "stopForReschedule must keep transfer running, not failed: $midStatus"
            }
            val needsReschedule = mgr.executeTransferSync("resume-1")
            check(!needsReschedule) { "resumed transfer should finish without reschedule" }
            check(sawRangeHeader.get() == "bytes=32768-") { "expected Range: bytes=32768-, got '${sawRangeHeader.get()}'" }
            check(sawIfRangeHeader.get() == "\"v1\"") { "expected If-Range: \"v1\", got '${sawIfRangeHeader.get()}'" }
            check(dest.readBytes().contentEquals(payload)) { "resumed file content mismatch!" }
        } finally {
            mgr.close()
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testJobWaitsForTheRunOfTheApp() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-job-${System.nanoTime()}").apply { mkdirs() }
        val server = ServerSocket(0)
        val asked = CountDownLatch(1)
        val answer = CountDownLatch(1)
        val requests = AtomicInteger()
        val t = thread(isDaemon = true) {
            runCatching {
                while (true) server.accept().use { s ->
                    readReq(BufferedInputStream(s.getInputStream()))
                    requests.incrementAndGet()
                    asked.countDown()
                    answer.await()
                    s.getOutputStream().write(
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray(),
                    )
                }
            }
        }
        val dest = File(dir, "once.bin")
        val mgr = LibraryTransferManager(dir, null, 131L, { _, _ -> }, {})
        try {
            val url = "http://127.0.0.1:${server.localPort}/file"
            val started = mgr.start(encodeTransferSpec("once", "download", "GET", url, dest.absolutePath))
            check(started[0] == 1.toByte())
            check(asked.await(5, TimeUnit.SECONDS))
            val run = LibraryTransferManager.RunningTask("once", byJob = true)
            val again = FutureTask { mgr.executeTransferSync("once", run) }
            val job = thread(isDaemon = true) { again.run() }
            while (job.state == Thread.State.NEW || job.state == Thread.State.RUNNABLE) {
                check(requests.get() == 1) { "the job asked a second time" }
                Thread.sleep(1)
            }
            // The system stops the job. The app goes on with its own run, also when its window closes.
            mgr.stopForReschedule("once", run)
            mgr.close()
            answer.countDown()
            check(!again.get(5, TimeUnit.SECONDS)) { "a finished transfer needs no other job" }
            check(requests.get() == 1) { "the job asked a second time" }
            check(dest.readText() == "ok")
        } finally {
            answer.countDown()
            mgr.close()
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testManagersOfOneStoreKeepEachOthersRecords() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-store-${System.nanoTime()}").apply { mkdirs() }
        val server = ServerSocket(0)
        val t = thread(isDaemon = true) {
            runCatching {
                while (true) {
                    val s = server.accept()
                    thread(isDaemon = true) {
                        s.use {
                            readReq(BufferedInputStream(it.getInputStream()))
                            it.getOutputStream().write(
                                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray(),
                            )
                        }
                    }
                }
            }
        }
        val url = "http://127.0.0.1:${server.localPort}/file"
        try {
            val libraries = (0 until 4).map { n ->
                val done = LinkedBlockingQueue<String>()
                val mgr = LibraryTransferManager(dir, null, 140L + n, { _, ev -> done.add(String(ev)) }, {})
                FutureTask {
                    repeat(20) { turn ->
                        val id = "lib$n-$turn"
                        val dest = File(dir, id)
                        check(mgr.start(encodeTransferSpec(id, "download", "GET", url, dest.absolutePath))[0] == 1.toByte())
                        while (true) {
                            val ev = checkNotNull(done.poll(5, TimeUnit.SECONDS)) { "$id never ends" }
                            if (ev.contains("\"id\":\"$id\"") && ev.contains("\"kind\":\"completed\"")) break
                        }
                        check(mgr.forget(id)) { "$id is not known to have ended: ${String(mgr.status(id))}" }
                    }
                    mgr
                }.also { work -> thread(isDaemon = true) { work.run() } }
            }
            val managers = libraries.map { it.get(60, TimeUnit.SECONDS) }
            val left = String(managers[0].list())
            check(left == "[]") { "forgotten transfers came back: $left" }
            managers.forEach { it.close() }
        } finally {
            server.close()
            t.join(2000)
            dir.deleteRecursively()
        }
    }

    private fun testItem14MonotonicJobIds() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-i14-${System.nanoTime()}").apply { mkdirs() }
        val mgr = LibraryTransferManager(dir, null, 140L, { _, _ -> }, {})
        try {
            val seen = HashSet<Int>(1000)
            repeat(1000) {
                val id = mgr.allocateNextJobIdForTest()
                check(seen.add(id)) { "duplicate jobId $id!" }
            }
            check(seen.size == 1000)
        } finally {
            mgr.close()
            dir.deleteRecursively()
        }
    }

    private fun testItem21ZeroWakeupsTimeoutProxy() {
        // 1. Idle pool must have 0 busy wakeups over 250ms.
        val idlePool = NioLibrarySocketsPool(210L, { _, _, _, _, _, _, _ -> }, {})
        try {
            Thread.sleep(80)
            val before = idlePool.selectWakeups.get()
            Thread.sleep(250)
            val after = idlePool.selectWakeups.get()
            check(after - before == 0L) {
                "idle selector woke ${after - before} times in 250ms (must be 0!)"
            }
        } finally {
            idlePool.close()
        }

        // 2. Connect/handshake timeout fires with WS_ERR_TIMEOUT (1).
        val silentServer = ServerSocket(0, 4, loopback)
        val silentPort = silentServer.localPort
        val silentT = thread(isDaemon = true) {
            runCatching {
                silentServer.soTimeout = 3000
                silentServer.accept().use { Thread.sleep(2000) }
            }
        }
        val tq = LinkedBlockingQueue<WsEv>()
        val timeoutPool = NioLibrarySocketsPool(
            211L,
            { _, _, k, al, ai, d1, d2 -> tq.offer(WsEv(k, al, ai, d1 ?: ByteArray(0), d2 ?: ByteArray(0))) },
            {},
            connectTimeoutMs = 250L,
        )
        try {
            timeoutPool.connect(1L, encodeWsSpec("ws://127.0.0.1:$silentPort/hang"))
            val ev = tq.poll(3, TimeUnit.SECONDS)!!
            check(ev.kind == 5 && ev.argLong == NioLibrarySocketsPool.WS_ERR_TIMEOUT.toLong()) {
                "expected WS_ERR_TIMEOUT, got $ev"
            }
        } finally {
            timeoutPool.close()
            silentServer.close()
            silentT.join(2000)
        }

        // 3. HTTP CONNECT proxy tunneling.
        val proxyServer = ServerSocket(0, 4, loopback)
        val proxyPort = proxyServer.localPort
        val sawConnectTarget = AtomicReference("")
        val proxyT = thread(isDaemon = true) {
            runCatching {
                proxyServer.accept().use { s ->
                    val input = BufferedInputStream(s.getInputStream())
                    val cReq = readReq(input)!!
                    if (cReq.method == "CONNECT") {
                        sawConnectTarget.set(cReq.path)
                        val out = s.getOutputStream()
                        out.write("HTTP/1.1 200 Connection Established\r\n\r\n".toByteArray())
                        out.flush()
                        val wsReq = readReq(input)!!
                        upgrade(wsReq, out)
                        val (op, pay) = readClientWsFrame(input) ?: return@thread
                        if (op == 0x1) writeWsFrame(out, 0x1, pay)
                    }
                }
            }
        }
        val pq = LinkedBlockingQueue<WsEv>()
        val proxySel = object : java.net.ProxySelector() {
            override fun select(uri: java.net.URI) = listOf(java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress(loopback, proxyPort)))
            override fun connectFailed(uri: java.net.URI, sa: java.net.SocketAddress, ioe: java.io.IOException) {}
        }
        val proxyPool = NioLibrarySocketsPool(
            212L,
            { _, _, k, al, ai, d1, d2 -> pq.offer(WsEv(k, al, ai, d1 ?: ByteArray(0), d2 ?: ByteArray(0))) },
            {},
            proxySelectorProvider = { proxySel },
        )
        try {
            proxyPool.connect(1L, encodeWsSpec("ws://proxied.example:8088/chat"))
            check(pq.poll(5, TimeUnit.SECONDS)!!.kind == 1)
            check(sawConnectTarget.get() == "proxied.example:8088") {
                "proxy did not receive CONNECT target, got '${sawConnectTarget.get()}'"
            }
            proxyPool.read(1L, 1)
            proxyPool.send(1L, 1L, 1, ByteBuffer.wrap("via-proxy".toByteArray()))
            var echoed = ""
            val dl = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < dl) {
                val ev = pq.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (ev.kind == 2) { echoed = String(ev.d1); break }
            }
            check(echoed == "via-proxy") { "expected via-proxy echo, got '$echoed'" }
        } finally {
            proxyPool.close()
            proxyServer.close()
            proxyT.join(2000)
        }
    }

    private fun testItem22ThreeHundredWsSockets() {
        val ids = (1L..301L).toList()
        val events = LinkedBlockingQueue<Pair<Long, WsEv>>()
        val released = CountDownLatch(1)
        val pool = NioLibrarySocketsPool(
            222L,
            { _, id, kind, arg, status, data, headers ->
                events.add(id to WsEv(kind, arg, status, data ?: ByteArray(0), headers ?: ByteArray(0)))
            },
            { released.countDown() },
        )

        fun expect(batch: List<Long>, kind: Int, valid: (Long, WsEv) -> Boolean = { _, _ -> true }) {
            val pending = batch.toMutableSet()
            repeat(batch.size) {
                val (id, event) = events.poll(15, TimeUnit.SECONDS)
                    ?: error("missing WebSocket event $kind for $pending")
                check(pending.remove(id)) { "duplicate or unexpected event ${event.kind} on socket $id" }
                check(event.kind == kind && valid(id, event)) {
                    "socket $id failed while waiting for event $kind, received ${event.kind} " +
                        "(value ${event.argLong}, status ${event.argInt}, data ${String(event.d1)})"
                }
            }
        }

        data class Peer(val input: BufferedInputStream, val output: OutputStream)
        val sockets = ArrayList<Socket>()
        val peers = mutableMapOf<Long, Peer>()
        val server = ServerSocket(0, 16, loopback)
        try {
            server.soTimeout = 15_000
            // Bound the listen queue, keeping all 300 sockets open while the last one connects.
            for (wave in ids.chunked(10)) {
                for (id in wave) pool.connect(id, encodeWsSpec("ws://127.0.0.1:${server.localPort}/s/$id"))
                repeat(wave.size) {
                    val socket = server.accept()
                    sockets.add(socket)
                    socket.soTimeout = 15_000
                    val input = socket.getInputStream().buffered()
                    val req = checkNotNull(readReq(input))
                    val id = req.path.removePrefix("/s/").toLong()
                    val output = socket.getOutputStream().buffered()
                    check(id in wave && peers.put(id, Peer(input, output)) == null) { "unexpected handshake for $id" }
                    upgrade(req, output)
                }
                expect(wave, 1)
            }

            for (id in ids) {
                pool.read(id, 1)
                pool.send(id, id, 1, ByteBuffer.wrap("ok-$id".toByteArray()))
            }
            expect(ids, 3) { id, ev -> ev.argLong == id && ev.argInt == 1 }
            for ((id, peer) in peers) {
                val (op, body) = checkNotNull(readClientWsFrame(peer.input)) { "missing text on $id" }
                check(op == 1 && String(body) == "ok-$id") { "wrong text on $id" }
                writeWsFrame(peer.output, op, body)
            }
            expect(ids, 2) { id, ev -> ev.argLong == 1L && String(ev.d1) == "ok-$id" }

            for (id in ids) pool.closeSocket(id, 1000, "end-$id")
            for ((id, peer) in peers) {
                val (op, body) = checkNotNull(readClientWsFrame(peer.input)) { "missing close on $id" }
                check(op == 8 && ByteBuffer.wrap(body).short.toInt() == 1000 && String(body, 2, body.size - 2) == "end-$id") {
                    "wrong close code or reason on $id"
                }
                writeWsFrame(peer.output, op, body)
            }
            expect(ids, 4) { id, ev -> ev.argLong == 1L && ev.argInt == 1000 && String(ev.d1) == "end-$id" }
        } catch (timeout: SocketTimeoutException) {
            val (id, failure) = events.firstOrNull { it.second.kind == 5 } ?: throw timeout
            error("upgraded ${peers.size}, socket $id failed: ${String(failure.d1)}")
        } finally {
            server.close()
            sockets.forEach { it.close() }
            pool.close()
            check(released.await(15, TimeUnit.SECONDS)) { "socket pool did not stop" }
        }
        check(events.isEmpty()) { "unexpected socket event ${events.peek()}" }
        println("WebSockets opened, echoed and closed on both ends: ${peers.size}")
    }

    private fun testAuditWorkerInterruptNotPoisoned() {
        val ids = 1L..20L
        // Leave room in the listen queue for every request and its redirect.
        val server = ServerSocket(0, 2 * ids.count(), loopback)
        val origin = "http://127.0.0.1:${server.localPort}"
        val results = LinkedBlockingQueue<Pair<Long, String?>>()
        val released = CountDownLatch(1)
        lateinit var pool: UrlConnectionLibraryHttpPool

        fun start(id: Long, path: String) {
            pool.start(
                id, encodeHead("$origin/$path", "GET"), LIB_HTTP_BODY_NONE, emptyBuf,
                0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 0, 0, false,
            )
        }

        pool = UrlConnectionLibraryHttpPool(
            230L,
            { _, id, kind, status, data, extra ->
                when {
                    kind == LIB_HTTP_EV_HEAD && status == 302 -> {
                        // Cancel from the redirect callback on the worker that delivered it.
                        pool.cancel(id)
                        start(id + 100, "ok")
                    }
                    kind == LIB_HTTP_EV_CHUNK && extra == 0L -> pool.readNext(id)
                    kind == LIB_HTTP_EV_CHUNK -> results.add(id to null)
                    kind == LIB_HTTP_EV_FAILED -> results.add(id to "error $status: ${data?.decodeToString()}")
                }
            },
            { released.countDown() },
        )
        val acceptor = thread(isDaemon = true) {
            try {
                repeat(2 * ids.count()) {
                    server.accept().use { socket ->
                        socket.soTimeout = 10_000
                        val req = checkNotNull(readReq(socket.getInputStream().buffered()))
                        val reply = when (req.path) {
                            "/302" -> "302 Found\r\nLocation: /ok\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            "/ok" -> "200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                            else -> error("unexpected path ${req.path}")
                        }
                        socket.getOutputStream().write("HTTP/1.1 $reply".toByteArray())
                    }
                }
            } catch (failure: Exception) {
                results.add(0L to "server failed: $failure")
            }
        }
        try {
            for (id in ids) start(id, "302")
            val pending = ids.map { it + 100 }.toMutableSet()
            repeat(ids.count()) {
                val (id, failure) = results.poll(10, TimeUnit.SECONDS)
                    ?: error("missing redirected replies for $pending")
                check(failure == null) { "request $id: $failure" }
                check(pending.remove(id)) { "unexpected reply for $id" }
            }
        } finally {
            pool.close()
            server.close()
            acceptor.join(15_000)
            check(!acceptor.isAlive && released.await(15, TimeUnit.SECONDS)) { "HTTP workers did not stop" }
        }
        check(results.isEmpty()) { "unexpected reply ${results.peek()}" }
    }

    private fun testAuditSiblingClosePreservesActiveManager() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-and-sib-${System.nanoTime()}").apply { mkdirs() }
        val server = ServerSocket(0, 4, loopback)
        val port = server.localPort
        val srvThread = thread(isDaemon = true) {
            runCatching {
                server.soTimeout = 5000
                server.accept().use { s ->
                    readReq(BufferedInputStream(s.getInputStream()))
                    val body = "sibling-safe-body"
                    s.getOutputStream().write(
                        "HTTP/1.1 200 OK\r\nContent-Length: ${body.length}\r\nConnection: close\r\n\r\n$body".toByteArray(),
                    )
                    s.getOutputStream().flush()
                }
            }
        }
        val fgEvents = LinkedBlockingQueue<String>()
        val fg = LibraryTransferManager(dir, null, 701L, { _, b -> fgEvents.offer(String(b, StandardCharsets.UTF_8)) }, {})
        val bg = LibraryTransferManager(dir, null, 702L, { _, _ -> }, {})
        try {
            // Closing a short-lived sibling session (e.g. LibraryBackgroundService wake) must not
            // evict the live foreground LibraryTransferManager from activeManagers.
            bg.close()
            val storePath = File(dir, "exact-bg-transfers.json").absolutePath
            val dest = File(dir, "out.bin")
            val started = fg.start(encodeTransferSpec("sib-1", "download", "GET", "http://127.0.0.1:$port/f", dest.absolutePath))
            check(started.isNotEmpty() && started[0] == 1.toByte()) { "fg.start failed" }
            // Drain the direct run started by fg.start, then also simulate a JobService executing
            // on the same storeDir via a headless manager (mgrCtx = 0) when fg is still live.
            var gotDirect = false
            val dl = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (System.nanoTime() < dl) {
                val ev = fgEvents.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (ev.contains("\"kind\":\"completed\"") && ev.contains("\"id\":\"sib-1\"")) {
                    gotDirect = true
                    break
                }
            }
            check(gotDirect) { "fg missed direct completion event" }
            val active = LibraryTransferManager.managerFor(storePath, "any")
            check(active === fg) { "closing sibling manager evicted active foreground manager for $storePath" }
            // Verify headless JobService execution also fans out completion to live managers.
            val headless = LibraryTransferManager(dir, null, 0L)
            try {
                val dest2 = File(dir, "out2.bin")
                val server2 = ServerSocket(0, 4, loopback)
                val p2 = server2.localPort
                val t2 = thread(isDaemon = true) {
                    runCatching {
                        server2.soTimeout = 5000
                        server2.accept().use { s ->
                            readReq(BufferedInputStream(s.getInputStream()))
                            val body = "headless-fanout"
                            s.getOutputStream().write(
                                "HTTP/1.1 200 OK\r\nContent-Length: ${body.length}\r\nConnection: close\r\n\r\n$body".toByteArray(),
                            )
                            s.getOutputStream().flush()
                        }
                    }
                }
                try {
                    val s2 = headless.start(encodeTransferSpec("sib-2", "download", "GET", "http://127.0.0.1:$p2/f", dest2.absolutePath))
                    check(s2.isNotEmpty() && s2[0] == 1.toByte()) { "headless.start failed" }
                    var gotFanout = false
                    val dl2 = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
                    while (System.nanoTime() < dl2) {
                        val ev = fgEvents.poll(200, TimeUnit.MILLISECONDS) ?: continue
                        if (ev.contains("\"kind\":\"completed\"") && ev.contains("\"id\":\"sib-2\"")) {
                            gotFanout = true
                            break
                        }
                    }
                    check(gotFanout) { "fg missed completion fanned out from headless manager" }
                } finally {
                    server2.close()
                    t2.join(2000)
                }
            } finally {
                headless.close()
            }
        } finally {
            fg.close()
            server.close()
            srvThread.join(2000)
            dir.deleteRecursively()
        }
    }
}

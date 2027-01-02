package exact.android

import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.util.Base64
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

/** Stands in for `SettingsStub.kt`, whose class the build of an app without settings removes. */
internal const val ROOT_SETTINGS = false

internal inline fun android.content.Context.flushSettings() {}

object LibraryHttpTest {
    private val loopback = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))
    private val emptyBuf = ByteBuffer.allocate(0)

    private data class Reply(
        val ok: Boolean,
        val status: Int,
        val headers: List<Pair<String, String>>,
        val body: ByteArray,
    )

    private data class RawEvent(
        val kind: Int,
        val status: Int,
        val data: ByteArray,
        val extra: Long,
    )

    internal fun encodeHead(
        url: String,
        method: String,
        headers: List<Pair<String, String>> = emptyList(),
    ): ByteBuffer {
        val pairs = ArrayList<ByteArray>()
        fun addStr(s: String) {
            pairs.add(s.toByteArray(StandardCharsets.UTF_8))
        }
        addStr(url)
        addStr(method)
        for ((k, v) in headers) {
            addStr(k)
            addStr(v)
        }
        val total = 4 + pairs.sumOf { 4 + it.size }
        val buf = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
        buf.putInt(pairs[0].size).put(pairs[0])
        buf.putInt(pairs[1].size).put(pairs[1])
        buf.putInt(headers.size)
        for (i in 2 until pairs.size) {
            buf.putInt(pairs[i].size).put(pairs[i])
        }
        buf.flip()
        return buf
    }

    internal fun decodeHeaders(bytes: ByteArray?): List<Pair<String, String>> {
        if (bytes == null || bytes.isEmpty()) return emptyList()
        val buf = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        val count = buf.int
        val out = ArrayList<Pair<String, String>>(count)
        repeat(count) {
            val kLen = buf.int
            val k = ByteArray(kLen).also(buf::get).toString(StandardCharsets.UTF_8)
            val vLen = buf.int
            val v = ByteArray(vLen).also(buf::get).toString(StandardCharsets.UTF_8)
            out.add(k to v)
        }
        return out
    }

    internal data class Req(
        val method: String,
        val path: String,
        val headers: List<Pair<String, String>>,
        val body: ByteArray,
    )

    internal fun readRequest(input: BufferedInputStream): Req? {
        val head = ByteArrayOutputStream()
        var matched = 0
        while (true) {
            val b = input.read()
            if (b < 0) return null
            head.write(b)
            matched = when {
                (matched == 0 || matched == 2) && b == '\r'.code -> matched + 1
                (matched == 1 || matched == 3) && b == '\n'.code -> matched + 1
                b == '\r'.code -> 1
                else -> 0
            }
            if (matched == 4) break
        }
        val lines = head.toString("ISO-8859-1").split("\r\n")
        val first = lines[0].split(" ")
        if (first.size < 2) return null
        val hdrs = ArrayList<Pair<String, String>>()
        var contentLength = 0
        var chunked = false
        for (i in 1 until lines.size) {
            val idx = lines[i].indexOf(':')
            if (idx > 0) {
                val k = lines[i].substring(0, idx).trim()
                val v = lines[i].substring(idx + 1).trim()
                hdrs.add(k to v)
                if (k.equals("content-length", ignoreCase = true)) {
                    contentLength = v.toIntOrNull() ?: 0
                } else if (k.equals("transfer-encoding", ignoreCase = true) &&
                    v.contains("chunked", ignoreCase = true)
                ) {
                    chunked = true
                }
            }
        }
        val body = if (chunked) {
            val out = ByteArrayOutputStream()
            fun readLine(): String {
                val l = ByteArrayOutputStream()
                while (true) {
                    val b = input.read()
                    if (b < 0) break
                    if (b == '\n'.code) break
                    if (b != '\r'.code) l.write(b)
                }
                return l.toString("ISO-8859-1")
            }
            while (true) {
                val size = readLine().substringBefore(';').trim().toIntOrNull(16) ?: break
                if (size == 0) {
                    readLine()
                    break
                }
                val chunk = ByteArray(size)
                var got = 0
                while (got < size) {
                    val n = input.read(chunk, got, size - got)
                    if (n < 0) break
                    got += n
                }
                out.write(chunk, 0, got)
                readLine()
            }
            out.toByteArray()
        } else {
            val buf = ByteArray(contentLength)
            var got = 0
            while (got < contentLength) {
                val n = input.read(buf, got, contentLength - got)
                if (n < 0) return null
                got += n
            }
            buf
        }
        return Req(first[0], first[1], hdrs, body)
    }

    private class Collector(val future: CompletableFuture<Reply>) {
        var status = 0
        var headers: List<Pair<String, String>> = emptyList()
        val body = ByteArrayOutputStream()
    }

    private fun makePool(idleMs: Long = 60_000L): Triple<UrlConnectionLibraryHttpPool, ConcurrentHashMap<Long, Collector>, AtomicInteger> {
        val collectors = ConcurrentHashMap<Long, Collector>()
        val releases = AtomicInteger(0)
        lateinit var pool: UrlConnectionLibraryHttpPool
        pool = UrlConnectionLibraryHttpPool(
            poolCtx = 42L,
            onEvent = { ctx, id, kind, status, data, extra ->
                check(ctx == 42L)
                val col = collectors[id] ?: return@UrlConnectionLibraryHttpPool
                when (kind) {
                    LIB_HTTP_EV_HEAD -> {
                        col.status = status
                        col.headers = decodeHeaders(data)
                    }
                    LIB_HTTP_EV_CHUNK -> {
                        if (data != null && data.isNotEmpty()) col.body.write(data)
                        if (extra != 0L) {
                            collectors.remove(id)?.future?.complete(
                                Reply(true, col.status, col.headers, col.body.toByteArray()),
                            )
                        } else {
                            pool.readNext(id)
                        }
                    }
                    LIB_HTTP_EV_FAILED -> {
                        collectors.remove(id)?.future?.complete(
                            Reply(false, 0, emptyList(), data ?: ByteArray(0)),
                        )
                    }
                }
            },
            onRelease = { ctx ->
                check(ctx == 42L)
                releases.incrementAndGet()
            },
            idleTimeoutMs = idleMs,
        )
        return Triple(pool, collectors, releases)
    }

    private fun send(
        pool: UrlConnectionLibraryHttpPool,
        collectors: ConcurrentHashMap<Long, Collector>,
        id: Long,
        url: String,
        method: String = "GET",
        body: ByteArray = ByteArray(0),
        timeoutKind: Int = 0,
        timeoutMs: Long = 0L,
        writes: Boolean = method !in setOf("GET", "HEAD", "OPTIONS"),
    ): CompletableFuture<Reply> {
        val f = CompletableFuture<Reply>()
        collectors[id] = Collector(f)
        val bodyKind = if (body.isEmpty()) LIB_HTTP_BODY_NONE else LIB_HTTP_BODY_BYTES
        pool.start(
            id,
            encodeHead(url, method),
            bodyKind,
            ByteBuffer.wrap(body),
            0L,
            body.size.toLong(),
            LIB_HTTP_DEST_STREAM,
            emptyBuf,
            timeoutKind,
            timeoutMs,
            writes,
        )
        return f
    }

    @JvmStatic
    fun main(args: Array<String>) {
        verifyConcurrentLargeAndRelease()
        verifyNoRedirectAndWriteAtMostOnce()
        verifyTimeouts()
        verifySettled()
        verifyManyResponseHeaders()
        verifyStreamingAndBackpressure()
        verifyStreamingUploadAndDirectFiles()
        verifyBackgroundTransfers()
        verifySocketReadBatch()
        verifyWebSockets()
        println("LibraryHttpTest passed")
    }

    private fun verifySettled() {
        val seen = mutableListOf<String>()
        val pool = SettledPool(
            object : LibraryHttpPool {
                override fun start(
                    id: Long, head: ByteBuffer, bodyKind: Int, body: ByteBuffer,
                    bodyOffset: Long, bodyLength: Long, destKind: Int, destPath: ByteBuffer,
                    timeoutKind: Int, timeoutMs: Long, writes: Boolean,
                ) {
                    seen += "start $id"
                }
                override fun readNext(id: Long) = Unit
                override fun pushBody(id: Long, data: ByteBuffer, eof: Boolean) = Unit
                override fun cancel(id: Long) = Unit
                override fun close() = Unit
            },
        ) { seen += "settings" }
        pool.start(1, emptyBuf, LIB_HTTP_BODY_NONE, emptyBuf, 0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 0, 0, writes = false)
        pool.start(2, emptyBuf, LIB_HTTP_BODY_NONE, emptyBuf, 0, 0, LIB_HTTP_DEST_STREAM, emptyBuf, 0, 0, writes = true)
        check(seen == listOf("start 1", "settings", "start 2")) { "$seen" }
    }

    private fun verifyConcurrentLargeAndRelease() {
        val stop = AtomicBoolean(false)
        val accepted = AtomicInteger(0)
        val server = ServerSocket(0, 256, loopback)
        val port = server.localPort
        val acceptThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val sock = try { server.accept() } catch (_: Throwable) { break }
                accepted.incrementAndGet()
                thread(isDaemon = true) {
                    sock.use { s ->
                        val input = BufferedInputStream(s.getInputStream())
                        val out = s.getOutputStream()
                        while (true) {
                            val req = readRequest(input) ?: break
                            if (req.path == "/big") {
                                val big = ByteArray((16 shl 20) + 4096) { 'B'.code.toByte() }
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${big.size}\r\n\r\n".toByteArray())
                                out.write(big)
                                out.flush()
                            } else {
                                val resp = req.path.toByteArray()
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${resp.size}\r\n\r\n".toByteArray())
                                out.write(resp)
                                out.flush()
                            }
                        }
                    }
                }
            }
        }

        val (pool, collectors, releases) = makePool()
        val pending = (1L..200L).map { i ->
            i to send(pool, collectors, i, "http://127.0.0.1:$port/r/$i")
        }
        for ((i, f) in pending) {
            val r = f.get(15, TimeUnit.SECONDS)
            check(r.ok && r.status == 200) { "req $i failed: $r" }
            check(r.body.toString(StandardCharsets.UTF_8) == "/r/$i")
        }
        check(accepted.get() < 200) { "expected keep-alive reuse, opened ${accepted.get()} sockets" }

        val big = send(pool, collectors, 300L, "http://127.0.0.1:$port/big", timeoutKind = 1)
            .get(15, TimeUnit.SECONDS)
        check(big.ok && big.status == 200 && big.body.size == (16 shl 20) + 4096)

        pool.close()
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (releases.get() == 0 && System.nanoTime() < deadline) Thread.sleep(10)
        check(releases.get() == 1) { "expected 1 release, got ${releases.get()}" }

        stop.set(true)
        server.close()
        acceptThread.join(2000)
    }

    private fun verifyNoRedirectAndWriteAtMostOnce() {
        val stop = AtomicBoolean(false)
        val bHits = AtomicInteger(0)
        val serverB = ServerSocket(0, 16, loopback)
        val portB = serverB.localPort
        val bThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val s = try { serverB.accept() } catch (_: Throwable) { break }
                bHits.incrementAndGet()
                s.use {
                    readRequest(BufferedInputStream(it.getInputStream()))
                    it.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray())
                }
            }
        }

        val writeHits = ConcurrentHashMap<String, AtomicInteger>()
        val serverA = ServerSocket(0, 32, loopback)
        val portA = serverA.localPort
        val aThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val sock = try { serverA.accept() } catch (_: Throwable) { break }
                thread(isDaemon = true) {
                    sock.use { s ->
                        val input = BufferedInputStream(s.getInputStream())
                        val out = s.getOutputStream()
                        while (true) {
                            val req = readRequest(input) ?: break
                            when {
                                req.path == "/redirect" -> {
                                    out.write("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:$portB/final\r\nContent-Length: 0\r\n\r\n".toByteArray())
                                    out.flush()
                                }
                                req.path == "/warm" -> {
                                    out.write("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nwarm".toByteArray())
                                    out.flush()
                                }
                                req.path.startsWith("/drop/") -> {
                                    writeHits.computeIfAbsent(req.path) { AtomicInteger(0) }.incrementAndGet()
                                    break
                                }
                            }
                        }
                    }
                }
            }
        }

        val (pool, collectors, _) = makePool()

        val redir = send(pool, collectors, 1L, "http://127.0.0.1:$portA/redirect").get(5, TimeUnit.SECONDS)
        check(redir.ok && redir.status == 302) { "expected 302, got $redir" }
        check(bHits.get() == 0) { "platform client followed redirect to server B!" }

        val cases = listOf(
            "POST" to "payload".toByteArray(),
            "POST" to ByteArray(0),
            "PUT" to "payload".toByteArray(),
            "PUT" to ByteArray(0),
            "DELETE" to ByteArray(0),
        )
        cases.forEachIndexed { idx, (method, body) ->
            val warm = send(pool, collectors, 100L + idx * 2, "http://127.0.0.1:$portA/warm").get(5, TimeUnit.SECONDS)
            check(warm.ok && warm.status == 200)
            val path = "/drop/$idx-$method"
            val r = send(
                pool, collectors, 101L + idx * 2, "http://127.0.0.1:$portA$path",
                method = method, body = body, writes = true,
            ).get(5, TimeUnit.SECONDS)
            check(!r.ok) { "expected failure on closed connection for $path, got $r" }
            val count = writeHits[path]?.get() ?: 0
            check(count == 1) { "write $path hit server $count times (expected 1)" }
        }

        pool.close()
        stop.set(true)
        serverA.close()
        serverB.close()
        aThread.join(2000)
        bThread.join(2000)
    }

    private fun verifyTimeouts() {
        val stop = AtomicBoolean(false)
        val server = ServerSocket(0, 16, loopback)
        val port = server.localPort
        val acceptThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val sock = try { server.accept() } catch (_: Throwable) { break }
                thread(isDaemon = true) {
                    sock.use { s ->
                        val req = readRequest(BufferedInputStream(s.getInputStream())) ?: return@thread
                        val out = s.getOutputStream()
                        when (req.path) {
                            "/silent" -> {
                                Thread.sleep(700)
                                runCatching {
                                    out.write("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nlate".toByteArray())
                                    out.flush()
                                }
                            }
                            "/trickle" -> {
                                runCatching {
                                    out.write("HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n".toByteArray())
                                    out.flush()
                                    repeat(5) {
                                        Thread.sleep(150)
                                        out.write("abcd".toByteArray())
                                        out.flush()
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        val (pool, collectors, _) = makePool(idleMs = 400L)
        check(!send(pool, collectors, 1L, "http://127.0.0.1:$port/silent", timeoutKind = 0).get(5, TimeUnit.SECONDS).ok)
        val trickleIdle = send(pool, collectors, 2L, "http://127.0.0.1:$port/trickle", timeoutKind = 0).get(5, TimeUnit.SECONDS)
        check(trickleIdle.ok && trickleIdle.body.size == 20)
        check(!send(pool, collectors, 3L, "http://127.0.0.1:$port/trickle", timeoutKind = 2, timeoutMs = 350L).get(5, TimeUnit.SECONDS).ok)
        val silentNone = send(pool, collectors, 4L, "http://127.0.0.1:$port/silent", timeoutKind = 1).get(5, TimeUnit.SECONDS)
        check(silentNone.ok && silentNone.body.toString(StandardCharsets.UTF_8) == "late")

        pool.close()
        stop.set(true)
        server.close()
        acceptThread.join(2000)
    }

    private fun verifyManyResponseHeaders() {
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val t = thread(isDaemon = true) {
            server.accept().use { s ->
                readRequest(BufferedInputStream(s.getInputStream()))
                val sb = StringBuilder("HTTP/1.1 200 OK\r\n")
                for (i in 0 until 320) sb.append("X-H-").append(i).append(": v").append(i).append("\r\n")
                sb.append("Content-Length: 2\r\nConnection: close\r\n\r\nok")
                s.getOutputStream().write(sb.toString().toByteArray())
                s.getOutputStream().flush()
            }
        }
        val (pool, collectors, _) = makePool()
        val r = send(pool, collectors, 1L, "http://127.0.0.1:$port/many").get(5, TimeUnit.SECONDS)
        check(r.ok && r.status == 200)
        val xHeaders = r.headers.filter { it.first.startsWith("X-H-", ignoreCase = true) }
        check(xHeaders.size == 320) { "expected 320 X-H headers, got ${xHeaders.size}" }
        pool.close()
        server.close()
        t.join(2000)
    }

    private fun verifyStreamingAndBackpressure() {
        val server = ServerSocket(0, 8, loopback)
        val port = server.localPort
        val sentBytes = AtomicLong(0)
        val t = thread(isDaemon = true) {
            server.accept().use { s ->
                s.sendBufferSize = 16 * 1024
                readRequest(BufferedInputStream(s.getInputStream()))
                val out = s.getOutputStream()
                val total = 4 * 1024 * 1024
                out.write("HTTP/1.1 200 OK\r\nContent-Length: $total\r\nConnection: close\r\n\r\n".toByteArray())
                out.flush()
                val block = ByteArray(32 * 1024) { 'S'.code.toByte() }
                var left = total
                while (left > 0) {
                    val n = minOf(block.size, left)
                    out.write(block, 0, n)
                    sentBytes.addAndGet(n.toLong())
                    left -= n
                }
                out.flush()
            }
        }
        val events = LinkedBlockingQueue<RawEvent>()
        val pool = UrlConnectionLibraryHttpPool(
            poolCtx = 7L,
            onEvent = { _, _, kind, status, data, extra ->
                events.offer(RawEvent(kind, status, data ?: ByteArray(0), extra))
            },
            onRelease = {},
        )
        pool.start(
            1L,
            encodeHead("http://127.0.0.1:$port/stream", "GET"),
            LIB_HTTP_BODY_NONE,
            emptyBuf,
            0L,
            0L,
            LIB_HTTP_DEST_STREAM,
            emptyBuf,
            1,
            0L,
            false,
        )
        val head = events.poll(5, TimeUnit.SECONDS)!!
        check(head.kind == LIB_HTTP_EV_HEAD && head.status == 200)
        // Consume only the initial credited chunk, then pause without calling readNext:
        val first = events.poll(5, TimeUnit.SECONDS)!!
        check(first.kind == LIB_HTTP_EV_CHUNK && first.data.isNotEmpty() && first.extra == 0L)
        Thread.sleep(250)
        // Zero additional chunks may arrive while paused!
        check(events.peek() == null) { "received uncredited chunk while reader paused!" }
        check(sentBytes.get() < 4 * 1024 * 1024) { "server was not backpressured (sent ${sentBytes.get()})" }
        // Now drain the rest by issuing readNext per chunk.
        var totalRead = first.data.size
        while (true) {
            pool.readNext(1L)
            val ev = events.poll(5, TimeUnit.SECONDS)!!
            check(ev.kind == LIB_HTTP_EV_CHUNK)
            totalRead += ev.data.size
            if (ev.extra != 0L) break
        }
        check(totalRead == 4 * 1024 * 1024) { "expected 4 MiB, got $totalRead" }
        pool.close()
        server.close()
        t.join(5000)
    }

    private fun verifyStreamingUploadAndDirectFiles() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-jvm-http-files-${System.nanoTime()}")
        dir.mkdirs()
        try {
            val upFile = File(dir, "up.bin")
            val downFile = File(dir, "down.bin")
            val content = ByteArray(200_000) { (it % 251).toByte() }
            upFile.writeBytes(content)

            val server = ServerSocket(0, 16, loopback)
            val port = server.localPort
            val t = thread(isDaemon = true) {
                repeat(4) {
                    server.accept().use { s ->
                        val req = readRequest(BufferedInputStream(s.getInputStream()))!!
                        val out = s.getOutputStream()
                        when (req.path) {
                            "/stream-up" -> {
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${req.body.size}\r\nConnection: close\r\n\r\n".toByteArray())
                                out.write(req.body)
                            }
                            "/file-up" -> {
                                check(req.body.contentEquals(content))
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray())
                            }
                            "/file-range" -> {
                                check(req.body.contentEquals(content.copyOfRange(1000, 5000)))
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrange".toByteArray())
                            }
                            "/file-down" -> {
                                out.write("HTTP/1.1 200 OK\r\nContent-Length: ${content.size}\r\nConnection: close\r\n\r\n".toByteArray())
                                out.write(content)
                            }
                        }
                        out.flush()
                    }
                }
            }

            val events = ConcurrentHashMap<Long, LinkedBlockingQueue<RawEvent>>()
            lateinit var pool: UrlConnectionLibraryHttpPool
            pool = UrlConnectionLibraryHttpPool(
                poolCtx = 9L,
                onEvent = { _, id, kind, status, data, extra ->
                    events.computeIfAbsent(id) { LinkedBlockingQueue() }
                        .offer(RawEvent(kind, status, data ?: ByteArray(0), extra))
                },
                onRelease = {},
            )

            // 1. Chunked streaming upload (unknown length).
            val q1 = events.computeIfAbsent(1L) { LinkedBlockingQueue() }
            pool.start(
                1L, encodeHead("http://127.0.0.1:$port/stream-up", "POST"),
                LIB_HTTP_BODY_STREAM, emptyBuf, 0L, -1L, LIB_HTTP_DEST_STREAM, emptyBuf, 0, 0L, true,
            )
            val echoed = ByteArrayOutputStream()
            var stage = 0
            while (true) {
                val ev = q1.poll(5, TimeUnit.SECONDS)!!
                when (ev.kind) {
                    LIB_HTTP_EV_BODY_WANT -> {
                        if (stage == 0) {
                            stage = 1
                            pool.pushBody(1L, ByteBuffer.wrap("hello ".toByteArray()), false)
                        } else if (stage == 1) {
                            stage = 2
                            pool.pushBody(1L, ByteBuffer.wrap("stream!".toByteArray()), true)
                        }
                    }
                    LIB_HTTP_EV_HEAD -> check(ev.status == 200)
                    LIB_HTTP_EV_CHUNK -> {
                        echoed.write(ev.data)
                        if (ev.extra != 0L) break
                        pool.readNext(1L)
                    }
                    else -> error("unexpected event $ev")
                }
            }
            check(echoed.toString("UTF-8") == "hello stream!")

            // 2. Whole file upload.
            val q2 = events.computeIfAbsent(2L) { LinkedBlockingQueue() }
            pool.start(
                2L, encodeHead("http://127.0.0.1:$port/file-up", "PUT"),
                LIB_HTTP_BODY_FILE, ByteBuffer.wrap(upFile.absolutePath.toByteArray()), 0L, -1L,
                LIB_HTTP_DEST_STREAM, emptyBuf, 0, 0L, true,
            )
            val b2 = ByteArrayOutputStream()
            while (true) {
                val ev = q2.poll(5, TimeUnit.SECONDS)!!
                if (ev.kind == LIB_HTTP_EV_CHUNK) {
                    b2.write(ev.data)
                    if (ev.extra != 0L) break
                    pool.readNext(2L)
                }
            }
            check(b2.toString("UTF-8") == "ok")

            // 3. Byte-range file upload.
            val q3 = events.computeIfAbsent(3L) { LinkedBlockingQueue() }
            pool.start(
                3L, encodeHead("http://127.0.0.1:$port/file-range", "PUT"),
                LIB_HTTP_BODY_FILE, ByteBuffer.wrap(upFile.absolutePath.toByteArray()), 1000L, 4000L,
                LIB_HTTP_DEST_STREAM, emptyBuf, 0, 0L, true,
            )
            val b3 = ByteArrayOutputStream()
            while (true) {
                val ev = q3.poll(5, TimeUnit.SECONDS)!!
                if (ev.kind == LIB_HTTP_EV_CHUNK) {
                    b3.write(ev.data)
                    if (ev.extra != 0L) break
                    pool.readNext(3L)
                }
            }
            check(b3.toString("UTF-8") == "range")

            // 4. Direct staged file download (zero EV_CHUNK events!).
            val q4 = events.computeIfAbsent(4L) { LinkedBlockingQueue() }
            pool.start(
                4L, encodeHead("http://127.0.0.1:$port/file-down", "GET"),
                LIB_HTTP_BODY_NONE, emptyBuf, 0L, 0L,
                LIB_HTTP_DEST_FILE, ByteBuffer.wrap(downFile.absolutePath.toByteArray()), 0, 0L, false,
            )
            var gotHead = false
            var written = -1L
            while (true) {
                val ev = q4.poll(5, TimeUnit.SECONDS)!!
                when (ev.kind) {
                    LIB_HTTP_EV_HEAD -> { check(ev.status == 200); gotHead = true }
                    LIB_HTTP_EV_FILE_DONE -> { written = ev.extra; break }
                    LIB_HTTP_EV_CHUNK -> error("direct file download emitted EV_CHUNK!")
                    else -> error("unexpected event $ev")
                }
            }
            check(gotHead && written == content.size.toLong())
            check(downFile.readBytes().contentEquals(content))

            pool.close()
            server.close()
            t.join(5000)
        } finally {
            dir.deleteRecursively()
        }
    }

    private fun encodeTransferSpec(
        id: String,
        direction: String,
        method: String,
        url: String,
        filePath: String,
    ): ByteBuffer {
        val strs = listOf(id, direction, method, url, filePath).map { it.toByteArray(StandardCharsets.UTF_8) }
        val total = 4 + strs.sumOf { 4 + it.size }
        val buf = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
        for (s in strs) buf.putInt(s.size).put(s)
        buf.putInt(0)
        buf.flip()
        return buf
    }

    private fun verifyBackgroundTransfers() {
        val dir = File(System.getProperty("java.io.tmpdir"), "exact-jvm-bg-tx-${System.nanoTime()}")
        dir.mkdirs()
        try {
            val payload = ByteArray(128 * 1024) { (it % 199).toByte() }
            val downDest = File(dir, "bg-down.bin")
            val server = ServerSocket(0, 8, loopback)
            val port = server.localPort
            val t = thread(isDaemon = true) {
                server.accept().use { s ->
                    readRequest(BufferedInputStream(s.getInputStream()))
                    val out = s.getOutputStream()
                    out.write("HTTP/1.1 200 OK\r\nContent-Length: ${payload.size}\r\nConnection: close\r\n\r\n".toByteArray())
                    out.write(payload)
                    out.flush()
                }
            }

            val updates = LinkedBlockingQueue<String>()
            val released = AtomicInteger(0)
            val mgr1 = LibraryTransferManager(
                storeDir = dir,
                appContext = null,
                mgrCtx = 11L,
                onUpdate = { _, bytes -> updates.offer(String(bytes, StandardCharsets.UTF_8)) },
                onRelease = { released.incrementAndGet() },
            )
            val res = mgr1.start(encodeTransferSpec("tx-1", "download", "GET", "http://127.0.0.1:$port/file", downDest.absolutePath))
            check(res[0] == 1.toByte())
            // Wait for completion update.
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            var done = false
            while (System.nanoTime() < deadline) {
                val u = updates.poll(200, TimeUnit.MILLISECONDS) ?: continue
                if (u.contains("\"kind\":\"completed\"")) {
                    done = true
                    break
                }
            }
            check(done) { "background transfer did not emit completed" }
            check(downDest.readBytes().contentEquals(payload))
            mgr1.close()
            check(released.get() == 1)

            // Fresh manager (simulating app relaunch) discovers the persisted transfer!
            val mgr2 = LibraryTransferManager(
                storeDir = dir,
                appContext = null,
                mgrCtx = 12L,
                onUpdate = { _, _ -> },
                onRelease = {},
            )
            val listJson = String(mgr2.list(), StandardCharsets.UTF_8)
            check(listJson.contains("\"id\":\"tx-1\"") && listJson.contains("\"state\":\"completed\"")) {
                "relaunch list missing tx-1: $listJson"
            }
            val statusJson = String(mgr2.status("tx-1"), StandardCharsets.UTF_8)
            check(statusJson.contains("\"status\":200")) { "bad status json: $statusJson" }
            mgr2.close()

            server.close()
            t.join(2000)
        } finally {
            dir.deleteRecursively()
        }
    }

    internal data class WsEv(val kind: Int, val argLong: Long, val argInt: Int, val d1: ByteArray, val d2: ByteArray)

    internal open class SocketPeer {
        val events = LinkedBlockingQueue<WsEv>()
        val released = java.util.concurrent.Semaphore(0)

        fun onEvent(ctx: Long, id: Long, kind: Int, arg: Long, status: Int, body: ByteArray?, extra: ByteArray?) {
            events.offer(WsEv(kind, arg, status, body ?: ByteArray(0), extra ?: ByteArray(0)))
        }

        fun release(ctx: Long) = released.release()
    }

    internal fun upgrade(req: Req, out: java.io.OutputStream) {
        val key = req.headers.single { it.first.equals("sec-websocket-key", true) }.second
        val digest = MessageDigest.getInstance("SHA-1")
            .digest("${key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11".toByteArray())
        val proof = Base64.getEncoder().encodeToString(digest)
        val response = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n" +
            "Connection: Upgrade\r\nSec-WebSocket-Accept: $proof\r\n\r\n"
        out.write(response.toByteArray())
        out.flush()
    }

    internal fun encodeWsSpec(
        url: String,
        headers: List<Pair<String, String>> = emptyList(),
        protocols: List<String> = emptyList(),
    ): ByteBuffer {
        val parts = ArrayList<ByteArray>()
        val urlB = url.toByteArray(StandardCharsets.UTF_8)
        for ((k, v) in headers) {
            parts.add(k.toByteArray(StandardCharsets.UTF_8))
            parts.add(v.toByteArray(StandardCharsets.UTF_8))
        }
        val protoB = protocols.map { it.toByteArray(StandardCharsets.UTF_8) }
        val total = 4 + urlB.size + 4 + parts.sumOf { 4 + it.size } + 4 + protoB.sumOf { 4 + it.size }
        val buf = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
        buf.putInt(urlB.size).put(urlB)
        buf.putInt(headers.size)
        for (p in parts) buf.putInt(p.size).put(p)
        buf.putInt(protoB.size)
        for (p in protoB) buf.putInt(p.size).put(p)
        buf.flip()
        return buf
    }

    internal fun writeServerWsFrame(out: java.io.OutputStream, opcode: Int, payload: ByteArray) {
        out.write(0x80 or (opcode and 0x0F))
        when {
            payload.size <= 125 -> out.write(payload.size)
            payload.size <= 65535 -> {
                out.write(126)
                out.write((payload.size shr 8) and 0xFF)
                out.write(payload.size and 0xFF)
            }
            else -> {
                out.write(127)
                val len = payload.size.toLong()
                for (shift in 56 downTo 0 step 8) out.write(((len ushr shift) and 0xFF).toInt())
            }
        }
        out.write(payload)
        out.flush()
    }

    internal fun readClientWsFrame(input: BufferedInputStream): Pair<Int, ByteArray>? {
        val b0 = input.read()
        if (b0 < 0) return null
        val b1 = input.read()
        if (b1 < 0) return null
        val opcode = b0 and 0x0F
        val masked = (b1 and 0x80) != 0
        var len = (b1 and 0x7F).toLong()
        if (len == 126L) {
            len = ((input.read() shl 8) or input.read()).toLong()
        } else if (len == 127L) {
            len = 0L
            repeat(8) { len = (len shl 8) or (input.read().toLong() and 0xFF) }
        }
        val mask = if (masked) ByteArray(4) { input.read().toByte() } else null
        val data = ByteArray(len.toInt())
        var got = 0
        while (got < data.size) {
            val n = input.read(data, got, data.size - got)
            if (n < 0) return null
            got += n
        }
        if (mask != null) {
            for (i in data.indices) data[i] = (data[i].toInt() xor mask[i and 3].toInt()).toByte()
        }
        return opcode to data
    }

    private fun verifySocketReadBatch() {
        val inbox = WsInbox()
        var calls = 0
        val onEvent: LibrarySocketsEvent = { _, _, event, kind, _, payload, _ ->
            calls++
            when (calls) {
                1 -> {
                    check(event == 6 && kind == 1L)
                    val data = ByteBuffer.wrap(payload!!).order(ByteOrder.LITTLE_ENDIAN)
                    repeat(10_000) {
                        check(data.get().toInt() == 2 && data.int == 2)
                        check(data.short.toInt() == it)
                    }
                    check(!data.hasRemaining())
                }
                2 -> check(event == 2 && kind == 1L && payload!!.isEmpty())
                3 -> check(event == 6 && kind == 0L && payload!!.size == 10)
                else -> error("unexpected JNI call")
            }
        }
        inbox.grant(0)
        inbox.flush(1, 2, onEvent)
        check(calls == 0 && inbox.canRead)
        val bytes = ByteBuffer.allocate(2).order(ByteOrder.LITTLE_ENDIAN)
        repeat(10_000) {
            bytes.putShort(0, it.toShort())
            inbox.add(2, bytes.array().clone())
        }
        inbox.flush(1, 2, onEvent)
        check(calls == 1 && !inbox.canRead)
        inbox.grant(0)
        inbox.add(1, ByteArray(0))
        inbox.flush(1, 2, onEvent)
        check(calls == 2 && !inbox.canRead)
        inbox.grant(2)
        inbox.add(1, ByteArray(0))
        check(inbox.canRead)
        inbox.add(2, ByteArray(0))
        inbox.flush(1, 2, onEvent)
        check(calls == 3 && !inbox.canRead)

        val wire = ByteBuffer.allocate(4 * 10_000 + 3)
        repeat(10_000) {
            wire.put(0x82.toByte()).put(2).putShort(it.toShort())
        }
        val complete = wire.position()
        wire.put(0x81.toByte()).put(2).put(65)
        var delivered = 0
        val receive: LibrarySocketsEvent = { _, _, event, format, _, payload, _ ->
            check(event == 6 && format == 2L)
            check(payload!!.contentEquals(wire.array().copyOf(complete)))
            delivered++
        }
        inbox.grant(0)
        check(inbox.shortRead(wire.array(), 0, wire.capacity(), 1, 2, receive) == complete)
        check(delivered == 1 && !inbox.canRead)
        inbox.grant(0)
        check(inbox.shortRead(wire.array(), complete, wire.capacity(), 1, 2, receive) == complete)
        val invalid = byteArrayOf(0x81.toByte(), 1, 0xff.toByte())
        check(inbox.shortRead(invalid, 0, invalid.size, 1, 2, receive) == 0)
        check(delivered == 1 && inbox.canRead)
    }

    private fun verifyWebSockets() {
        val stop = AtomicBoolean(false)
        val server = ServerSocket(0, 256, loopback)
        val port = server.localPort
        val acceptThread = thread(isDaemon = true) {
            while (!stop.get()) {
                val sock = try { server.accept() } catch (_: Throwable) { break }
                thread(isDaemon = true) {
                    sock.use { s ->
                        val input = BufferedInputStream(s.getInputStream())
                        val req = readRequest(input) ?: return@thread
                        val key = req.headers.firstOrNull { it.first.equals("sec-websocket-key", true) }?.second ?: return@thread
                        val digest = MessageDigest.getInstance("SHA-1")
                            .digest((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").toByteArray(StandardCharsets.US_ASCII))
                        val accept = Base64.getEncoder().encodeToString(digest)
                        val proto = req.headers.firstOrNull { it.first.equals("sec-websocket-protocol", true) }?.second
                            ?.split(',')?.firstOrNull()?.trim()
                        val out = s.getOutputStream()
                        val resp = StringBuilder("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: $accept\r\n")
                        if (proto != null) resp.append("Sec-WebSocket-Protocol: $proto\r\n")
                        resp.append("X-Echo-Token: ")
                            .append(req.headers.firstOrNull { it.first.equals("x-token", true) }?.second ?: "")
                            .append("\r\n\r\n")
                        out.write(resp.toString().toByteArray(StandardCharsets.US_ASCII))
                        out.flush()

                        if (req.path == "/restart") {
                            writeServerWsFrame(out, 0x8, encodeWsClosePayload(1012, "Service restart"))
                            readClientWsFrame(input)
                            return@thread
                        }

                        if (req.path == "/flood") {
                            for (i in 0 until 20) {
                                writeServerWsFrame(out, 0x1, "msg-$i".toByteArray())
                            }
                            while (readClientWsFrame(input) != null) {}
                            return@thread
                        }

                        while (true) {
                            val (op, payload) = readClientWsFrame(input) ?: break
                            when (op) {
                                0x1, 0x2 -> writeServerWsFrame(out, op, payload)
                                0x9 -> writeServerWsFrame(out, 0xA, payload)
                                0x8 -> {
                                    writeServerWsFrame(out, 0x8, payload)
                                    break
                                }
                            }
                        }
                    }
                }
            }
        }

        val queues = ConcurrentHashMap<Long, LinkedBlockingQueue<WsEv>>()
        val releases = AtomicInteger(0)
        val pool = NioLibrarySocketsPool(
            poolCtx = 77L,
            onEvent = { ctx, id, kind, argLong, argInt, d1, d2 ->
                check(ctx == 77L)
                val queue = queues.computeIfAbsent(id) { LinkedBlockingQueue() }
                if (kind == 6) {
                    val packed = ByteBuffer.wrap(d1!!).order(ByteOrder.LITTLE_ENDIAN)
                    while (packed.hasRemaining()) {
                        val message = packed.get().toLong()
                        val bytes = ByteArray(packed.int)
                        packed.get(bytes)
                        queue.offer(WsEv(2, message, 0, bytes, ByteArray(0)))
                    }
                } else {
                    queue.offer(WsEv(kind, argLong, argInt, d1 ?: ByteArray(0), d2 ?: ByteArray(0)))
                }
            },
            onRelease = { releases.incrementAndGet() },
        )

        // 1. Custom header, subprotocol negotiation, text, binary, ping, clean close code + reason.
        val q1 = queues.computeIfAbsent(1L) { LinkedBlockingQueue() }
        pool.connect(
            1L,
            encodeWsSpec("ws://127.0.0.1:$port/echo", listOf("X-Token" to "secret-42"), listOf("chat.v2", "chat.v1")),
        )
        val opened = q1.poll(5, TimeUnit.SECONDS)!!
        check(opened.kind == 1) { "expected OPENED, got $opened" }
        check(String(opened.d1, StandardCharsets.UTF_8) == "chat.v2")
        val respHeaders = decodeHeaders(opened.d2)
        check(respHeaders.any { it.first.equals("x-echo-token", true) && it.second == "secret-42" })

        pool.read(1L, 4)
        pool.send(1L, 1L, 1, ByteBuffer.wrap("hello ws".toByteArray()))
        pool.send(1L, 2L, 2, ByteBuffer.wrap(byteArrayOf(1, 2, 3, 4)))
        pool.send(1L, 3L, 3, ByteBuffer.wrap("ping".toByteArray()))
        var gotText = false
        var gotBin = false
        var gotPong = false
        var sentCount = 0
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while ((!gotText || !gotBin || !gotPong || sentCount < 3) && System.nanoTime() < deadline) {
            val ev = q1.poll(500, TimeUnit.MILLISECONDS) ?: continue
            when (ev.kind) {
                3 -> { check(ev.argInt == 1); sentCount++ }
                2 -> when (ev.argLong.toInt()) {
                    1 -> { check(String(ev.d1) == "hello ws"); gotText = true }
                    2 -> { check(ev.d1.contentEquals(byteArrayOf(1, 2, 3, 4))); gotBin = true }
                    4 -> { check(String(ev.d1) == "ping"); gotPong = true }
                }
            }
        }
        check(gotText && gotBin && gotPong && sentCount == 3)

        pool.closeSocket(1L, 4001, "done-ok")
        val closedEv = q1.poll(5, TimeUnit.SECONDS)!!
        check(closedEv.kind == 4 && closedEv.argInt == 4001 && String(closedEv.d1) == "done-ok") {
            "expected close 4001/done-ok, got $closedEv"
        }

        val restart = queues.computeIfAbsent(3L) { LinkedBlockingQueue() }
        pool.connect(3L, encodeWsSpec("ws://127.0.0.1:$port/restart"))
        check(restart.poll(5, TimeUnit.SECONDS)!!.kind == 1)
        pool.read(3L, 1)
        val close = restart.poll(5, TimeUnit.SECONDS)!!
        check(close.kind == 4 && close.argInt == 1012 && String(close.d1) == "Service restart") {
            "expected close 1012/Service restart, got $close"
        }
        check(isValidWireCloseCode(1013) && isValidWireCloseCode(1014) && !isValidWireCloseCode(1015))

        // 2. Credit-gated backpressure: only 2 messages delivered when 2 credits granted.
        val q2 = queues.computeIfAbsent(2L) { LinkedBlockingQueue() }
        pool.connect(2L, encodeWsSpec("ws://127.0.0.1:$port/flood"))
        check(q2.poll(5, TimeUnit.SECONDS)!!.kind == 1)
        pool.read(2L, 2)
        val m0 = q2.poll(5, TimeUnit.SECONDS)!!
        val m1 = q2.poll(5, TimeUnit.SECONDS)!!
        check(m0.kind == 2 && String(m0.d1) == "msg-0")
        check(m1.kind == 2 && String(m1.d1) == "msg-1")
        Thread.sleep(150)
        check(q2.peek() == null) { "delivered uncredited WS message!" }
        pool.read(2L, 18)
        for (i in 2 until 20) {
            val m = q2.poll(5, TimeUnit.SECONDS)!!
            check(m.kind == 2 && String(m.d1) == "msg-$i")
        }
        pool.dropSocket(2L)

        // 3. 100 simultaneous open sockets on a single NIO selector thread!
        val ids = (100L until 200L).toList()
        for (id in ids) {
            queues.computeIfAbsent(id) { LinkedBlockingQueue() }
            pool.connect(id, encodeWsSpec("ws://127.0.0.1:$port/echo"))
        }
        for (id in ids) {
            val ev = queues[id]!!.poll(10, TimeUnit.SECONDS)!!
            check(ev.kind == 1) { "socket $id failed to open: $ev" }
            pool.read(id, 1)
            pool.send(id, 1L, 1, ByteBuffer.wrap("s-$id".toByteArray()))
        }
        for (id in ids) {
            val q = queues[id]!!
            var echoed = false
            val d = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
            while (!echoed && System.nanoTime() < d) {
                val ev = q.poll(500, TimeUnit.MILLISECONDS) ?: continue
                if (ev.kind == 2 && String(ev.d1) == "s-$id") echoed = true
            }
            check(echoed) { "socket $id did not echo" }
        }

        pool.close()
        val relDeadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
        while (releases.get() == 0 && System.nanoTime() < relDeadline) Thread.sleep(10)
        check(releases.get() == 1) { "expected 1 WS pool release, got ${releases.get()}" }

        stop.set(true)
        server.close()
        acceptThread.join(2000)
    }
}

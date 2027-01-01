package exact.android

import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.RandomAccessFile
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.ProtocolException
import java.net.Proxy
import java.net.ProxySelector
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URL
import java.nio.ByteBuffer
import java.nio.charset.StandardCharsets
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.Semaphore
import java.util.concurrent.SynchronousQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import java.util.zip.GZIPInputStream
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory

private const val URL_MAX_HEADER_BYTES = 64 * 1024
private const val URL_MAX_CHUNK_LINE_BYTES = 8 * 1024
private const val URL_UPLOAD_BUF_BYTES = 256 * 1024
private const val URL_UPLOAD_WINDOW_BYTES = 1024L * 1024L
private const val URL_UPLOAD_REFILL_THRESHOLD = 512L * 1024L
private const val URL_PROGRESS_MIN_BYTES = 256L * 1024L
private const val URL_PROGRESS_MIN_NS = 100_000_000L
private val URL_EMPTY_BYTES = ByteArray(0)

/**
 * Unbounded pooled streaming HTTP/1.1 client used for plain `http://`, HTTP/1.1-only HTTPS
 * servers, API 29-30 devices, and JVM unit tests (LLP 1279 step 5b, P12).
 * Redirects are never followed; writes stream with fixed/chunked length (or a fresh socket for
 * empty writes) so `HttpURLConnection` never retries a write on a closed keep-alive connection.
 */
internal class UrlConnectionLibraryHttpPool(
    private val poolCtx: Long,
    private val onEvent: LibraryHttpEvent,
    private val onRelease: LibraryHttpRelease,
    private val idleTimeoutMs: Long = LIBRARY_HTTP_DEFAULT_IDLE_MS,
    private val onEventSlice: LibraryHttpEventSlice? = null,
) : LibraryHttpPool {
    private class BodyChunk(val data: ByteArray, val len: Int, val pooled: Boolean, val eof: Boolean)

    private class ActiveCall(val id: Long) {
        val cancelled = AtomicBoolean(false)
        val timedOut = AtomicBoolean(false)
        val readCredits = Semaphore(1)
        val bodyQueue = LinkedBlockingQueue<BodyChunk>()
        val conn = AtomicReference<HttpURLConnection?>(null)
        val socket = AtomicReference<Socket?>(null)
        val thread = AtomicReference<Thread?>(null)
        val timer = AtomicReference<ScheduledFuture<*>?>(null)

        fun abort(asyncDisconnect: Boolean) {
            timer.getAndSet(null)?.cancel(false)
            readCredits.release(4)
            bodyQueue.offer(BodyChunk(URL_EMPTY_BYTES, 0, false, true))
            val c = conn.getAndSet(null)
            val s = socket.getAndSet(null)
            if (c != null || s != null) {
                if (asyncDisconnect) {
                    val t = Thread({
                        try { c?.disconnect() } catch (_: Throwable) {}
                        try { s?.close() } catch (_: Throwable) {}
                    }, "ExactLibHttpAbort")
                    t.isDaemon = true
                    t.start()
                } else {
                    try { c?.disconnect() } catch (_: Throwable) {}
                    try { s?.close() } catch (_: Throwable) {}
                }
            }
            val worker = thread.get()
            if (worker != null && worker != Thread.currentThread()) {
                worker.interrupt()
            }
        }
    }

    private val refs = AtomicInteger(1)
    private val closed = AtomicBoolean(false)
    private val active = ConcurrentHashMap<Long, ActiveCall>()
    private val readBufPool = ConcurrentLinkedQueue<ByteArray>()
    private val readBufPoolSize = AtomicInteger(0)
    private val uploadBufPool = ConcurrentLinkedQueue<ByteArray>()
    private val uploadBufPoolSize = AtomicInteger(0)

    private fun borrowReadBuf(): ByteArray {
        val reused = readBufPool.poll()
        if (reused != null) {
            readBufPoolSize.decrementAndGet()
            return reused
        }
        return ByteArray(64 * 1024)
    }

    private fun returnReadBuf(buf: ByteArray) {
        if (!closed.get() && readBufPoolSize.incrementAndGet() <= 32) {
            readBufPool.offer(buf)
        } else {
            readBufPoolSize.decrementAndGet()
        }
    }

    private fun borrowUploadBuf(): ByteArray {
        val reused = uploadBufPool.poll()
        if (reused != null) {
            uploadBufPoolSize.decrementAndGet()
            return reused
        }
        return ByteArray(URL_UPLOAD_BUF_BYTES)
    }

    private fun returnUploadBuf(buf: ByteArray) {
        if (!closed.get() && uploadBufPoolSize.incrementAndGet() <= 16) {
            uploadBufPool.offer(buf)
        } else {
            uploadBufPoolSize.decrementAndGet()
        }
    }

    private val executor = ThreadPoolExecutor(
        0,
        Int.MAX_VALUE,
        30L,
        TimeUnit.SECONDS,
        SynchronousQueue(),
    ) { r -> Thread(r, "ExactLibHttp").apply { isDaemon = true } }
    private val schedulerLock = Any()
    @Volatile private var scheduler: ScheduledExecutorService? = null

    private fun getScheduler(): ScheduledExecutorService? {
        scheduler?.let { return it }
        synchronized(schedulerLock) {
            if (closed.get()) return null
            scheduler?.let { return it }
            val created = Executors.newSingleThreadScheduledExecutor { r ->
                Thread(r, "ExactLibHttpTimeout").apply { isDaemon = true }
            }
            scheduler = created
            return created
        }
    }

    private fun acquireRef(): Boolean {
        while (true) {
            val cur = refs.get()
            if (cur <= 0 || closed.get()) return false
            if (refs.compareAndSet(cur, cur + 1)) return true
        }
    }

    private fun releaseRef() {
        if (refs.decrementAndGet() == 0) {
            onRelease(poolCtx)
        }
    }

    private fun emitChunkSlice(id: Long, buf: ByteArray, len: Int, done: Boolean) {
        val extra = if (done) 1L else 0L
        val sliceCb = onEventSlice
        if (sliceCb != null) {
            sliceCb(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, buf, 0, len, extra)
        } else {
            val copy = if (len == buf.size) buf.copyOf() else buf.copyOfRange(0, len)
            onEvent(poolCtx, id, LIB_HTTP_EV_CHUNK, 0, copy, extra)
        }
    }

    private fun emitProgress(id: Long, upload: Boolean, done: Long, total: Long) {
        onEvent(
            poolCtx,
            id,
            LIB_HTTP_EV_PROGRESS,
            if (upload) 0 else 1,
            encodeProgressTotal(total),
            done,
        )
    }

    override fun start(
        id: Long,
        head: ByteBuffer,
        bodyKind: Int,
        body: ByteBuffer,
        bodyOffset: Long,
        bodyLength: Long,
        destKind: Int,
        destPath: ByteBuffer,
        timeoutKind: Int,
        timeoutMs: Long,
        writes: Boolean,
    ) {
        val parsed = decodeLibraryHead(head)
        val bodyBytes = if (bodyKind == LIB_HTTP_BODY_BYTES || bodyKind == LIB_HTTP_BODY_FILE) {
            copyByteBuffer(body)
        } else {
            ByteArray(0)
        }
        val destPathStr = if (destKind == LIB_HTTP_DEST_FILE) {
            String(copyByteBuffer(destPath), StandardCharsets.UTF_8)
        } else {
            ""
        }
        val reportProgress = (timeoutKind and LIB_HTTP_FLAG_REPORT_PROGRESS) != 0
        val rawTimeoutKind = timeoutKind and 0x7F
        if (!acquireRef()) return
        if (parsed == null) {
            try {
                deliverFailure(id, NET_ERR_INVALID_INPUT, "malformed HTTP request")
            } finally {
                releaseRef()
            }
            return
        }
        val entry = ActiveCall(id)
        active[id] = entry
        val parsedUrl = runCatching { URL(parsed.url) }.getOrNull()
        if (rawTimeoutKind == 2) {
            val delay = timeoutMs.coerceAtLeast(1L)
            getScheduler()?.let { sched ->
                try {
                    val future = sched.schedule(
                        {
                            if (!entry.cancelled.get() && entry.timedOut.compareAndSet(false, true)) {
                                entry.abort(asyncDisconnect = true)
                            }
                        },
                        delay,
                        TimeUnit.MILLISECONDS,
                    )
                    entry.timer.set(future)
                } catch (_: Throwable) {
                }
            }
        }
        try {
            executor.execute {
                entry.thread.set(Thread.currentThread())
                try {
                    runHop(
                        entry, parsed, parsedUrl, bodyKind, bodyBytes, bodyOffset, bodyLength,
                        destKind, destPathStr, rawTimeoutKind, timeoutMs, writes, reportProgress,
                    )
                } catch (_: InterruptedException) {
                    if (!entry.cancelled.get() && !closed.get()) {
                        val timedOut = entry.timedOut.get()
                        val kind = if (timedOut) NET_ERR_TIMEOUT else NET_ERR_CANCELLED
                        val why = if (timedOut) "The request timed out." else "The request was interrupted."
                        deliverFailure(id, kind, why)
                    }
                } finally {
                    entry.thread.set(null)
                    // Clear any stale interrupt flag so this pooled thread never poisons the next request.
                    Thread.interrupted()
                    entry.timer.getAndSet(null)?.cancel(false)
                    active.remove(id, entry)
                    releaseRef()
                }
            }
        } catch (t: Throwable) {
            entry.timer.getAndSet(null)?.cancel(false)
            active.remove(id, entry)
            try {
                if (!entry.cancelled.get() && !closed.get()) {
                    deliverFailure(id, NET_ERR_OTHER, t.message ?: "HTTP worker unavailable")
                }
            } finally {
                releaseRef()
            }
        }
    }

    override fun readNext(id: Long) {
        active[id]?.readCredits?.release()
    }

    override fun pushBody(id: Long, data: ByteBuffer, eof: Boolean) {
        val entry = active[id] ?: return
        val dup = data.duplicate()
        val n = dup.remaining()
        val chunk = if (n == 0) {
            BodyChunk(URL_EMPTY_BYTES, 0, false, eof)
        } else if (n <= URL_UPLOAD_BUF_BYTES) {
            val buf = borrowUploadBuf()
            dup.get(buf, 0, n)
            BodyChunk(buf, n, true, eof)
        } else {
            val buf = ByteArray(n)
            dup.get(buf)
            BodyChunk(buf, n, false, eof)
        }
        entry.bodyQueue.offer(chunk)
    }

    private fun runHop(
        entry: ActiveCall,
        parsed: DecodedLibraryHead,
        parsedUrl: URL?,
        bodyKind: Int,
        bodyBytes: ByteArray,
        bodyOffset: Long,
        bodyLength: Long,
        destKind: Int,
        destPathStr: String,
        timeoutKind: Int,
        timeoutMs: Long,
        writes: Boolean,
        reportProgress: Boolean,
    ) {
        if (entry.cancelled.get() || closed.get()) return
        val hasBody = bodyKind == LIB_HTTP_BODY_STREAM ||
            bodyKind == LIB_HTTP_BODY_FILE ||
            bodyBytes.isNotEmpty()
        val sendsOutput = hasBody || (writes && parsed.method in setOf("POST", "PUT", "PATCH"))
        if (writes && bodyKind == LIB_HTTP_BODY_STREAM && bodyLength == 0L) {
            runOneShotEmptyWrite(
                entry, parsed.copy(headers = parsed.headers + ("Content-Length" to "0")),
                destKind, destPathStr, timeoutKind, timeoutMs, reportProgress,
            )
            return
        }
        if (writes && !sendsOutput) {
            runOneShotEmptyWrite(
                entry, parsed, destKind, destPathStr, timeoutKind, timeoutMs, reportProgress,
            )
            return
        }
        var conn: HttpURLConnection? = null
        try {
            conn = (parsedUrl ?: URL(parsed.url)).openConnection() as HttpURLConnection
            entry.conn.set(conn)
            if (entry.cancelled.get() || entry.timedOut.get() || closed.get()) {
                conn.disconnect()
                if (entry.timedOut.get() && !entry.cancelled.get() && !closed.get()) {
                    deliverFailure(entry.id, NET_ERR_TIMEOUT, "The request timed out.")
                }
                return
            }
            conn.requestMethod = parsed.method
            conn.instanceFollowRedirects = false
            conn.useCaches = false
            when (timeoutKind) {
                1 -> {
                    conn.connectTimeout = 0
                    conn.readTimeout = 0
                }
                2 -> {
                    val limit = timeoutMs.coerceIn(1L, Int.MAX_VALUE.toLong()).toInt()
                    conn.connectTimeout = limit
                    conn.readTimeout = limit
                }
                else -> {
                    val idle = idleTimeoutMs.coerceIn(1L, Int.MAX_VALUE.toLong()).toInt()
                    conn.connectTimeout = idle
                    conn.readTimeout = idle
                }
            }
            for ((name, value) in parsed.headers) {
                conn.addRequestProperty(name, value)
            }
            if (sendsOutput) {
                conn.doOutput = true
                when (bodyKind) {
                    LIB_HTTP_BODY_STREAM -> {
                        val isChunked = bodyLength < 0L
                        if (!isChunked) {
                            conn.setFixedLengthStreamingMode(bodyLength)
                        } else {
                            conn.setChunkedStreamingMode(64 * 1024)
                        }
                        var creditOutstanding = URL_UPLOAD_WINDOW_BYTES
                        var sawEof = false
                        var sent = 0L
                        var lastProgBytes = 0L
                        var lastProgNs = System.nanoTime()
                        onEvent(poolCtx, entry.id, LIB_HTTP_EV_BODY_WANT, 0, null, creditOutstanding)
                        try {
                            conn.outputStream.use { out ->
                                while (!entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                                    val chunk = entry.bodyQueue.take()
                                    try {
                                        if (entry.cancelled.get() || entry.timedOut.get() || closed.get()) break
                                        val n = chunk.len
                                        if (chunk.eof) sawEof = true
                                        creditOutstanding = (creditOutstanding - n.toLong()).coerceAtLeast(0L)
                                        // Refill when credit drops below threshold (pipelined bulk uploads) OR
                                        // when the queue drained after a small interactive chunk, while keeping
                                        // total credit strictly capped at URL_UPLOAD_WINDOW_BYTES.
                                        if (!sawEof &&
                                            (creditOutstanding <= URL_UPLOAD_REFILL_THRESHOLD ||
                                                (entry.bodyQueue.isEmpty() && creditOutstanding < URL_UPLOAD_WINDOW_BYTES))
                                        ) {
                                            val grant = URL_UPLOAD_WINDOW_BYTES - creditOutstanding
                                            creditOutstanding = URL_UPLOAD_WINDOW_BYTES
                                            onEvent(poolCtx, entry.id, LIB_HTTP_EV_BODY_WANT, 0, null, grant)
                                        }
                                        if (n > 0) {
                                            out.write(chunk.data, 0, n)
                                            if (isChunked) out.flush()
                                            sent += n.toLong()
                                            if (reportProgress) {
                                                val now = System.nanoTime()
                                                if (sent - lastProgBytes >= URL_PROGRESS_MIN_BYTES ||
                                                    now - lastProgNs >= URL_PROGRESS_MIN_NS
                                                ) {
                                                    lastProgBytes = sent
                                                    lastProgNs = now
                                                    emitProgress(entry.id, true, sent, bodyLength)
                                                }
                                            }
                                        }
                                        if (sawEof) break
                                    } finally {
                                        if (chunk.pooled) returnUploadBuf(chunk.data)
                                    }
                                }
                            }
                        } finally {
                            while (true) {
                                val leftover = entry.bodyQueue.poll() ?: break
                                if (leftover.pooled) returnUploadBuf(leftover.data)
                            }
                        }
                        if (reportProgress && !entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                            emitProgress(entry.id, true, sent, bodyLength)
                        }
                    }
                    LIB_HTTP_BODY_FILE -> {
                        val filePath = String(bodyBytes, StandardCharsets.UTF_8)
                        val file = File(filePath)
                        if (!file.isFile) {
                            deliverFailure(entry.id, NET_ERR_INVALID_INPUT, "upload file does not exist: $filePath")
                            return
                        }
                        RandomAccessFile(file, "r").use { raf ->
                            val fileLen = raf.length()
                            if (bodyOffset < 0L || bodyOffset > fileLen) {
                                deliverFailure(entry.id, NET_ERR_INVALID_INPUT, "upload file offset out of range")
                                return
                            }
                            val avail = fileLen - bodyOffset
                            if (bodyLength >= 0L && bodyLength > avail) {
                                deliverFailure(entry.id, NET_ERR_INVALID_INPUT, "upload file length out of range")
                                return
                            }
                            val toSend = if (bodyLength >= 0L) bodyLength else avail
                            if (writes && toSend == 0L) {
                                runOneShotEmptyWrite(
                                    entry, parsed.copy(headers = parsed.headers + ("Content-Length" to "0")),
                                    destKind, destPathStr, timeoutKind, timeoutMs, reportProgress,
                                )
                                return
                            }
                            conn.setFixedLengthStreamingMode(toSend)
                            raf.seek(bodyOffset)
                            val buf = ByteArray(256 * 1024)
                            var left = toSend
                            var sent = 0L
                            var lastProgBytes = 0L
                            var lastProgNs = System.nanoTime()
                            conn.outputStream.use { out ->
                                while (left > 0L && !entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                                    val want = minOf(buf.size.toLong(), left).toInt()
                                    val n = raf.read(buf, 0, want)
                                    if (n < 0) throw IOException("unexpected EOF reading upload file")
                                    if (n > 0) {
                                        out.write(buf, 0, n)
                                        left -= n
                                        sent += n
                                        if (reportProgress) {
                                            val now = System.nanoTime()
                                            if (sent - lastProgBytes >= URL_PROGRESS_MIN_BYTES ||
                                                now - lastProgNs >= URL_PROGRESS_MIN_NS
                                            ) {
                                                lastProgBytes = sent
                                                lastProgNs = now
                                                emitProgress(entry.id, true, sent, toSend)
                                            }
                                        }
                                    }
                                }
                            }
                            if (reportProgress && !entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                                emitProgress(entry.id, true, sent, toSend)
                            }
                        }
                    }
                    else -> {
                        conn.setFixedLengthStreamingMode(bodyBytes.size.toLong())
                        conn.outputStream.use { out ->
                            if (bodyBytes.isNotEmpty()) out.write(bodyBytes)
                        }
                        if (reportProgress && bodyBytes.isNotEmpty() &&
                            !entry.cancelled.get() && !entry.timedOut.get() && !closed.get()
                        ) {
                            val total = bodyBytes.size.toLong()
                            emitProgress(entry.id, true, total, total)
                        }
                    }
                }
            }
            if (entry.cancelled.get() || closed.get()) return
            if (entry.timedOut.get()) {
                deliverFailure(entry.id, NET_ERR_TIMEOUT, "The request timed out.")
                return
            }

            val status = conn.responseCode
            val respHeaders = ArrayList<Pair<String, String>>()
            val headerMap = conn.headerFields
            var isChunkedResp = false
            if (headerMap != null) {
                for ((k, values) in headerMap) {
                    if (k == null || k.startsWith("X-Android-") || values == null) continue
                    for (v in values) {
                        if (v != null) {
                            respHeaders.add(k to v)
                            if (k.equals("transfer-encoding", ignoreCase = true) &&
                                v.contains("chunked", ignoreCase = true)
                            ) {
                                isChunkedResp = true
                            }
                        }
                    }
                }
            }
            val expectedLen = if (!isChunkedResp && conn.contentEncoding == null) {
                conn.contentLengthLong
            } else {
                -1L
            }
            onEvent(poolCtx, entry.id, LIB_HTTP_EV_HEAD, status, encodeLibraryHeaders(respHeaders), 0L)
            if (entry.cancelled.get() || closed.get()) return

            val noBody = status == 204 || status == 304 || parsed.method.equals("HEAD", ignoreCase = true)
            val stream: InputStream? = if (noBody) {
                null
            } else if (status in 200..399) {
                conn.inputStream
            } else {
                conn.errorStream
            }

            if (destKind == LIB_HTTP_DEST_FILE) {
                if (status !in 200..299) {
                    try { stream?.close() } catch (_: Throwable) {}
                    if (!entry.cancelled.get() && !closed.get()) {
                        onEvent(poolCtx, entry.id, LIB_HTTP_EV_FILE_DONE, 0, null, 0L)
                    }
                } else {
                    streamToFile(entry, stream, destPathStr, expectedLen, reportProgress)
                }
            } else {
                streamToChunks(entry, stream, expectedLen)
            }
        } catch (t: Throwable) {
            if (entry.cancelled.get() || closed.get()) return
            val timedOut = entry.timedOut.get()
            val msg = if (timedOut) {
                "The request timed out."
            } else {
                t.message ?: t.javaClass.simpleName
            }
            deliverFailure(entry.id, classifyNetError(t, timedOut), msg)
        } finally {
            entry.conn.set(null)
        }
    }

    private fun streamToFile(
        entry: ActiveCall,
        stream: InputStream?,
        destPathStr: String,
        expectedLen: Long,
        reportProgress: Boolean,
    ) {
        if (destPathStr.isEmpty()) {
            deliverFailure(entry.id, NET_ERR_INVALID_INPUT, "missing download file path")
            return
        }
        val dest = File(destPathStr)
        dest.parentFile?.mkdirs()
        val part = File(dest.parentFile, ".${dest.name}.exact-part-${entry.id}-${System.nanoTime()}")
        var written = 0L
        var lastProgBytes = 0L
        var lastProgNs = System.nanoTime()
        try {
            FileOutputStream(part).use { out ->
                if (stream != null) {
                    val buf = borrowReadBuf()
                    try {
                        stream.use { input ->
                            while (!entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                                val n = input.read(buf)
                                if (n < 0) break
                                if (n > 0) {
                                    out.write(buf, 0, n)
                                    written += n
                                    if (reportProgress) {
                                        val now = System.nanoTime()
                                        if (written - lastProgBytes >= URL_PROGRESS_MIN_BYTES ||
                                            now - lastProgNs >= URL_PROGRESS_MIN_NS
                                        ) {
                                            lastProgBytes = written
                                            lastProgNs = now
                                            emitProgress(entry.id, false, written, expectedLen)
                                        }
                                    }
                                }
                            }
                        }
                    } finally {
                        returnReadBuf(buf)
                    }
                }
                out.flush()
                try { out.fd.sync() } catch (_: Throwable) {}
            }
            if (entry.cancelled.get() || closed.get()) {
                part.delete()
                return
            }
            if (entry.timedOut.get()) {
                part.delete()
                deliverFailure(entry.id, NET_ERR_TIMEOUT, "The request timed out.")
                return
            }
            atomicMoveFile(part, dest)
            if (reportProgress) {
                emitProgress(entry.id, false, written, if (expectedLen >= 0L) expectedLen else written)
            }
            onEvent(poolCtx, entry.id, LIB_HTTP_EV_FILE_DONE, 0, null, written)
        } catch (t: Throwable) {
            part.delete()
            throw t
        }
    }

    private fun streamToChunks(entry: ActiveCall, stream: InputStream?, expectedLen: Long) {
        if (stream == null) {
            if (!entry.cancelled.get() && !closed.get()) {
                onEvent(poolCtx, entry.id, LIB_HTTP_EV_CHUNK, 0, null, 1L)
            }
            return
        }
        val buf = borrowReadBuf()
        var remaining = expectedLen
        try {
            stream.use { input ->
                while (!entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                    entry.readCredits.acquire()
                    if (entry.cancelled.get() || entry.timedOut.get() || closed.get()) break
                    var n = 0
                    while (n == 0 && !entry.cancelled.get() && !entry.timedOut.get() && !closed.get()) {
                        n = input.read(buf)
                    }
                    if (entry.cancelled.get() || closed.get()) return
                    if (entry.timedOut.get()) {
                        deliverFailure(entry.id, NET_ERR_TIMEOUT, "The request timed out.")
                        return
                    }
                    if (n < 0) {
                        onEvent(poolCtx, entry.id, LIB_HTTP_EV_CHUNK, 0, null, 1L)
                        return
                    }
                    if (remaining >= 0L) remaining -= n
                    val done = expectedLen >= 0L && remaining <= 0L
                    emitChunkSlice(entry.id, buf, n, done)
                    if (done) return
                }
            }
        } finally {
            returnReadBuf(buf)
        }
        if (entry.timedOut.get() && !entry.cancelled.get() && !closed.get()) {
            deliverFailure(entry.id, NET_ERR_TIMEOUT, "The request timed out.")
        }
    }

    private fun readHttpHeadersCapped(input: BufferedInputStream): String {
        val headBytes = ByteArrayOutputStream()
        var matched = 0
        while (true) {
            val b = input.read()
            if (b < 0) throw IOException("connection closed before response headers")
            if (headBytes.size() >= URL_MAX_HEADER_BYTES) {
                throw ProtocolException("HTTP response headers exceed 64 KiB")
            }
            headBytes.write(b)
            matched = when {
                (matched == 0 || matched == 2) && b == '\r'.code -> matched + 1
                (matched == 1 || matched == 3) && b == '\n'.code -> matched + 1
                b == '\r'.code -> 1
                else -> 0
            }
            if (matched == 4) break
        }
        return headBytes.toString("ISO-8859-1")
    }

    /**
     * Sends an empty write (e.g. `DELETE` without a body) over a fresh single-use socket using the
     * system TLS stack and system proxy settings so `HttpURLConnection` cannot transparently retry
     * on a closed keep-alive socket.
     */
    private fun runOneShotEmptyWrite(
        entry: ActiveCall,
        parsed: DecodedLibraryHead,
        destKind: Int,
        destPathStr: String,
        timeoutKind: Int,
        timeoutMs: Long,
        reportProgress: Boolean,
    ) {
        var sock: Socket? = null
        try {
            val url = URL(parsed.url)
            val uri = url.toURI()
            val https = url.protocol.equals("https", ignoreCase = true)
            val port = url.portOrDefault
            val timeout = when (timeoutKind) {
                1 -> 0
                2 -> timeoutMs.coerceIn(1L, Int.MAX_VALUE.toLong()).toInt()
                else -> idleTimeoutMs.coerceIn(1L, Int.MAX_VALUE.toLong()).toInt()
            }
            val selectedProxy = runCatching {
                ProxySelector.getDefault()?.select(uri)?.firstOrNull { it.type() != Proxy.Type.DIRECT }
            }.getOrNull()
            val raw = if (selectedProxy != null && selectedProxy.type() == Proxy.Type.SOCKS) {
                Socket(selectedProxy)
            } else {
                Socket()
            }
            entry.socket.set(raw)
            sock = raw
            if (entry.cancelled.get() || closed.get()) return
            if (entry.timedOut.get()) throw SocketTimeoutException("The request timed out.")

            val useHttpProxy = selectedProxy != null && selectedProxy.type() == Proxy.Type.HTTP
            if (useHttpProxy) {
                val proxyAddr = selectedProxy.address() as? InetSocketAddress
                    ?: throw IOException("unsupported proxy address")
                raw.connect(proxyAddr, timeout)
                raw.soTimeout = timeout
                if (https) {
                    val connectReq = "CONNECT ${url.host}:$port HTTP/1.1\r\nHost: ${url.host}:$port\r\n\r\n"
                    raw.getOutputStream().write(connectReq.toByteArray(StandardCharsets.ISO_8859_1))
                    raw.getOutputStream().flush()
                    val proxyHead = readHttpHeadersCapped(BufferedInputStream(raw.getInputStream()))
                    val statusLine = proxyHead.substringBefore("\r\n").trim()
                    val pCode = statusLine.split(Regex("\\s+")).getOrNull(1)?.toIntOrNull() ?: 0
                    if (pCode !in 200..299) {
                        throw IOException("HTTP proxy CONNECT failed with status $pCode")
                    }
                }
            } else {
                raw.connect(InetSocketAddress(url.host, port), timeout)
                raw.soTimeout = timeout
            }

            sock = if (https) {
                val ssl = (SSLSocketFactory.getDefault() as SSLSocketFactory)
                    .createSocket(raw, url.host, port, true) as SSLSocket
                val params = ssl.sslParameters
                params.endpointIdentificationAlgorithm = "HTTPS"
                if (!url.host.contains(':') && !url.host.all { it.isDigit() || it == '.' }) {
                    params.serverNames = listOf(SNIHostName(url.host))
                }
                ssl.sslParameters = params
                entry.socket.set(ssl)
                ssl.startHandshake()
                ssl
            } else {
                raw
            }
            val target = if (useHttpProxy && !https) parsed.url else url.file.ifEmpty { "/" }
            val defaultPort = if (https) 443 else 80
            val hostHeader = if (port == defaultPort) url.host else "${url.host}:$port"
            val req = StringBuilder()
            req.append(parsed.method).append(' ').append(target).append(" HTTP/1.1\r\n")
            req.append("Host: ").append(hostHeader).append("\r\n")
            req.append("Connection: close\r\n")
            for ((k, v) in parsed.headers) {
                req.append(k).append(": ").append(v).append("\r\n")
            }
            req.append("\r\n")
            val out = sock.getOutputStream()
            out.write(req.toString().toByteArray(StandardCharsets.ISO_8859_1))
            out.flush()

            val input = BufferedInputStream(sock.getInputStream())
            val lines = readHttpHeadersCapped(input).split("\r\n")
            val statusParts = lines.firstOrNull()?.trim()?.split(Regex("\\s+"))
                ?: throw ProtocolException("malformed status line")
            val status = statusParts.getOrNull(1)?.toIntOrNull()
                ?: throw ProtocolException("malformed status code")
            val respHeaders = ArrayList<Pair<String, String>>()
            var contentLength = -1L
            var chunked = false
            var gzipEncoded = false
            for (i in 1 until lines.size) {
                val line = lines[i]
                val colon = line.indexOf(':')
                if (colon <= 0) continue
                val name = line.substring(0, colon).trim()
                val value = line.substring(colon + 1).trim()
                respHeaders.add(name to value)
                if (name.equals("content-length", ignoreCase = true)) {
                    contentLength = value.toLongOrNull() ?: -1L
                } else if (name.equals("transfer-encoding", ignoreCase = true) &&
                    value.contains("chunked", ignoreCase = true)
                ) {
                    chunked = true
                } else if (name.equals("content-encoding", ignoreCase = true) &&
                    value.equals("gzip", ignoreCase = true)
                ) {
                    gzipEncoded = true
                }
            }
            onEvent(poolCtx, entry.id, LIB_HTTP_EV_HEAD, status, encodeLibraryHeaders(respHeaders), 0L)
            if (entry.cancelled.get() || closed.get()) return
            val rawBody: InputStream? = if (status == 204 || status == 304) {
                null
            } else if (chunked) {
                ChunkedInputStream(input)
            } else if (contentLength >= 0L) {
                LimitedInputStream(input, contentLength)
            } else {
                input
            }
            val bodyStream: InputStream? = if (rawBody != null && gzipEncoded) {
                GZIPInputStream(rawBody)
            } else {
                rawBody
            }
            val expectedLen = if (chunked || gzipEncoded) -1L else contentLength
            if (destKind == LIB_HTTP_DEST_FILE) {
                if (status !in 200..299) {
                    try { bodyStream?.close() } catch (_: Throwable) {}
                    if (!entry.cancelled.get() && !closed.get()) {
                        onEvent(poolCtx, entry.id, LIB_HTTP_EV_FILE_DONE, 0, null, 0L)
                    }
                } else {
                    streamToFile(entry, bodyStream, destPathStr, expectedLen, reportProgress)
                }
            } else {
                streamToChunks(entry, bodyStream, expectedLen)
            }
        } catch (t: Throwable) {
            if (entry.cancelled.get() || closed.get()) return
            val timedOut = entry.timedOut.get()
            val msg = if (timedOut) {
                "The request timed out."
            } else {
                t.message ?: t.javaClass.simpleName
            }
            deliverFailure(entry.id, classifyNetError(t, timedOut), msg)
        } finally {
            entry.socket.set(null)
            try { sock?.close() } catch (_: Throwable) {}
        }
    }

    private fun deliverFailure(id: Long, errKind: Int, message: String) {
        onEvent(
            poolCtx,
            id,
            LIB_HTTP_EV_FAILED,
            errKind,
            message.toByteArray(StandardCharsets.UTF_8),
            0L,
        )
    }

    override fun cancel(id: Long) {
        val entry = active.remove(id) ?: return
        entry.cancelled.set(true)
        entry.abort(asyncDisconnect = true)
    }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        val entries = ArrayList<ActiveCall>()
        for (entry in active.values) entries.add(entry)
        active.clear()
        for (entry in entries) {
            entry.cancelled.set(true)
            entry.abort(asyncDisconnect = true)
        }
        synchronized(schedulerLock) {
            scheduler?.shutdownNow()
            scheduler = null
        }
        executor.shutdownNow()
        releaseRef()
    }
}

private class LimitedInputStream(
    private val inner: InputStream,
    private var remaining: Long,
) : InputStream() {
    override fun read(): Int {
        if (remaining <= 0L) return -1
        val b = inner.read()
        if (b < 0) throw IOException("truncated response body")
        remaining -= 1
        return b
    }

    override fun read(b: ByteArray, off: Int, len: Int): Int {
        if (remaining <= 0L) return -1
        val n = inner.read(b, off, minOf(len.toLong(), remaining).toInt())
        if (n < 0) throw IOException("truncated response body")
        remaining -= n
        return n
    }
}

private class ChunkedInputStream(private val inner: BufferedInputStream) : InputStream() {
    private var chunkLeft = 0L
    private var eof = false

    private fun readLine(): String {
        val line = ByteArrayOutputStream()
        while (true) {
            val b = inner.read()
            if (b < 0) throw IOException("truncated chunked body")
            if (b == '\n'.code) break
            if (b != '\r'.code) {
                if (line.size() >= URL_MAX_CHUNK_LINE_BYTES) {
                    throw ProtocolException("chunked line exceeds 8 KiB")
                }
                line.write(b)
            }
        }
        return line.toString("ISO-8859-1")
    }

    private fun expectCrlf() {
        val r = inner.read()
        val n = inner.read()
        if (r != '\r'.code || n != '\n'.code) {
            throw ProtocolException("missing CRLF after chunk payload")
        }
    }

    private fun nextChunk(): Boolean {
        val sizeText = readLine().substringBefore(';').trim()
        if (sizeText.isEmpty() || !sizeText.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) {
            throw ProtocolException("invalid chunk size")
        }
        val size = sizeText.toLongOrNull(16) ?: throw ProtocolException("chunk size overflow")
        if (size == 0L) {
            eof = true
            return false
        }
        chunkLeft = size
        return true
    }

    override fun read(): Int {
        val one = ByteArray(1)
        val n = read(one, 0, 1)
        return if (n < 0) -1 else one[0].toInt() and 0xFF
    }

    override fun read(b: ByteArray, off: Int, len: Int): Int {
        if (eof) return -1
        if (chunkLeft == 0L && !nextChunk()) return -1
        val toRead = minOf(len.toLong(), chunkLeft).toInt()
        val n = inner.read(b, off, toRead)
        if (n < 0) throw IOException("truncated chunk")
        chunkLeft -= n.toLong()
        if (chunkLeft == 0L) expectCrlf()
        return n
    }
}

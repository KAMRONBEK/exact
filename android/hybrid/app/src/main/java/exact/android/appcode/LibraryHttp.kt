package exact.android

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.ext.SdkExtensions
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.ConnectException
import java.net.InetSocketAddress
import java.net.MalformedURLException
import java.net.NoRouteToHostException
import java.net.PortUnreachableException
import java.net.ProtocolException
import java.net.Proxy
import java.net.ProxySelector
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URL
import java.net.UnknownHostException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.cert.CertificateException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLException
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory

internal const val LIBRARY_HTTP = true

internal const val LIBRARY_HTTP_DEFAULT_IDLE_MS = 60_000L

internal const val LIB_HTTP_EV_HEAD = 1
internal const val LIB_HTTP_EV_CHUNK = 2
internal const val LIB_HTTP_EV_BODY_WANT = 3
internal const val LIB_HTTP_EV_FILE_DONE = 4
internal const val LIB_HTTP_EV_FAILED = 5
internal const val LIB_HTTP_EV_PROGRESS = 6

internal const val LIB_HTTP_FLAG_REPORT_PROGRESS = 0x80

internal const val LIB_HTTP_BODY_NONE = 0
internal const val LIB_HTTP_BODY_BYTES = 1
internal const val LIB_HTTP_BODY_STREAM = 2
internal const val LIB_HTTP_BODY_FILE = 3

internal const val LIB_HTTP_DEST_STREAM = 0
internal const val LIB_HTTP_DEST_FILE = 1

internal const val NET_ERR_OTHER = 0
internal const val NET_ERR_TIMEOUT = 1
internal const val NET_ERR_NO_CONNECTION = 2
internal const val NET_ERR_NAME_NOT_FOUND = 3
internal const val NET_ERR_TLS = 4
internal const val NET_ERR_REFUSED_BY_GRANT = 5
internal const val NET_ERR_CANCELLED = 6
internal const val NET_ERR_HTTP_STATUS = 7
internal const val NET_ERR_INVALID_INPUT = 8
internal const val NET_ERR_PROTOCOL = 9

private const val MAX_ORIGIN_PROTO_CACHE = 1024

internal object LibraryHttpNative {
    @JvmStatic
    external fun install(handle: Long, factory: LibraryHttpFactory)

    @JvmStatic
    external fun onEvent(
        poolCtx: Long,
        id: Long,
        kind: Int,
        status: Int,
        data: ByteArray?,
        extra: Long,
    )

    @JvmStatic
    external fun onEventSlice(
        poolCtx: Long,
        id: Long,
        kind: Int,
        status: Int,
        data: ByteArray?,
        offset: Int,
        len: Int,
        extra: Long,
    )

    @JvmStatic
    external fun onEventBuffer(
        poolCtx: Long,
        id: Long,
        kind: Int,
        status: Int,
        buffer: ByteBuffer?,
        offset: Int,
        len: Int,
        extra: Long,
    )

    @JvmStatic
    external fun release(poolCtx: Long)

    @JvmStatic
    external fun transferUpdate(mgrCtx: Long, payload: ByteArray)

    @JvmStatic
    external fun releaseTransfers(mgrCtx: Long)
}

internal fun createLibraryHttpFactory(context: Context): Any? {
    val app = context.applicationContext
    return object : LibraryHttpFactory(app) {
        override fun open(poolCtx: Long) = if (ROOT_SETTINGS) {
            SettledPool(super.open(poolCtx)) { app.flushSettings() }
        } else {
            super.open(poolCtx)
        }
    }
}

internal fun installLibraryHttp(handle: Long, context: Context) {
    LibraryHttpNative.install(handle, createLibraryHttpFactory(context) as LibraryHttpFactory)
}

internal typealias LibraryHttpEvent =
    (poolCtx: Long, id: Long, kind: Int, status: Int, data: ByteArray?, extra: Long) -> Unit

internal typealias LibraryHttpEventSlice =
    (poolCtx: Long, id: Long, kind: Int, status: Int, data: ByteArray?, offset: Int, len: Int, extra: Long) -> Unit

internal typealias LibraryHttpEventBuffer =
    (poolCtx: Long, id: Long, kind: Int, status: Int, buffer: ByteBuffer?, offset: Int, len: Int, extra: Long) -> Unit

internal typealias LibraryHttpRelease = (poolCtx: Long) -> Unit

/** One pooled asynchronous streaming HTTP client belonging to one opened app library (LLP 1279, P12). */
internal interface LibraryHttpPool {
    fun start(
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
    )

    fun readNext(id: Long)

    fun pushBody(id: Long, data: ByteBuffer, eof: Boolean)

    fun cancel(id: Long)

    fun close()
}

/** Starts each write to a server after [first]. */
internal class SettledPool(
    private val pool: LibraryHttpPool,
    private val first: () -> Unit,
) : LibraryHttpPool by pool {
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
        if (writes) first()
        pool.start(
            id,
            head,
            bodyKind,
            body,
            bodyOffset,
            bodyLength,
            destKind,
            destPath,
            timeoutKind,
            timeoutMs,
            writes,
        )
    }
}

internal open class LibraryHttpFactory(
    appContext: Context,
    private val onEvent: LibraryHttpEvent = LibraryHttpNative::onEvent,
    private val onRelease: LibraryHttpRelease = LibraryHttpNative::release,
    private val onEventSlice: LibraryHttpEventSlice? = LibraryHttpNative::onEventSlice,
    private val onEventBuffer: LibraryHttpEventBuffer? = LibraryHttpNative::onEventBuffer,
) : LibraryTransferOpener(appContext) {
    open fun open(poolCtx: Long): LibraryHttpPool {
        val hasHttpEngine = Build.VERSION.SDK_INT >= 34 ||
            (Build.VERSION.SDK_INT >= 31 && SdkExtensions.getExtensionVersion(Build.VERSION_CODES.S) >= 7)
        val hasNetworkStatePerm = appContext.checkSelfPermission(
            Manifest.permission.ACCESS_NETWORK_STATE,
        ) == PackageManager.PERMISSION_GRANTED
        if (hasHttpEngine && hasNetworkStatePerm) {
            try {
                return AndroidLibraryHttpPool(
                    appContext,
                    poolCtx,
                    onEvent,
                    onRelease,
                    onEventSlice = onEventSlice,
                    onEventBuffer = onEventBuffer,
                )
            } catch (_: Throwable) {
            }
        }
        return UrlConnectionLibraryHttpPool(
            poolCtx,
            onEvent,
            onRelease,
            onEventSlice = onEventSlice,
        )
    }

    open fun dataDir(): String = appContext.filesDir.absolutePath

    open fun cachesDir(): String = appContext.cacheDir.absolutePath
}

/** The port that the address names, 0 included, or else the port of its scheme. */
internal val URL.portOrDefault get() = if (port >= 0) port else defaultPort

internal fun originKeyOf(urlText: String): String = runCatching {
    val u = URL(urlText)
    "${u.protocol.lowercase()}://${u.host.lowercase()}:${u.portOrDefault}"
}.getOrDefault(urlText)

internal fun classifyNetError(t: Throwable?, timedOut: Boolean): Int {
    if (timedOut) return NET_ERR_TIMEOUT
    var cur = t
    var depth = 0
    while (cur != null && depth < 6) {
        when (cur) {
            is SocketTimeoutException, is TimeoutException -> return NET_ERR_TIMEOUT
            is UnknownHostException -> return NET_ERR_NAME_NOT_FOUND
            is SSLException, is CertificateException -> return NET_ERR_TLS
            is ConnectException, is NoRouteToHostException, is PortUnreachableException ->
                return NET_ERR_NO_CONNECTION
            is ProtocolException, is MalformedURLException -> return NET_ERR_PROTOCOL
        }
        cur = cur.cause
        depth += 1
    }
    val msg = t?.message?.lowercase().orEmpty()
    return when {
        msg.contains("timed out") || msg.contains("timeout") -> NET_ERR_TIMEOUT
        msg.contains("unknown host") || msg.contains("nodename") || msg.contains("dns") -> NET_ERR_NAME_NOT_FOUND
        msg.contains("ssl") || msg.contains("tls") || msg.contains("cert") -> NET_ERR_TLS
        msg.contains("refused") || msg.contains("unreachable") -> NET_ERR_NO_CONNECTION
        else -> NET_ERR_OTHER
    }
}

internal fun encodeProgressTotal(total: Long): ByteArray? {
    if (total < 0L) return null
    val b = ByteArray(8)
    for (i in 0 until 8) {
        b[i] = ((total ushr (i * 8)) and 0xFFL).toByte()
    }
    return b
}

internal fun atomicMoveFile(part: File, dest: File) {
    // POSIX rename(2) atomically replaces an existing destination without a delete-first window.
    if (part.renameTo(dest)) return
    // Cross-filesystem fallback: copy into a sibling temp file next to `dest`, sync, then rename.
    val parent = dest.parentFile ?: File(".")
    parent.mkdirs()
    val sibling = File(parent, ".${dest.name}.exact-mv-${System.nanoTime()}")
    try {
        part.inputStream().use { input ->
            FileOutputStream(sibling).use { out ->
                input.copyTo(out, 64 * 1024)
                out.flush()
                runCatching { out.fd.sync() }
            }
        }
        if (!sibling.renameTo(dest)) {
            throw IOException("failed to rename ${sibling.name} to ${dest.name}")
        }
        part.delete()
    } catch (t: Throwable) {
        sibling.delete()
        throw t
    }
}

internal data class DecodedLibraryHead(
    val url: String,
    val method: String,
    val headers: List<Pair<String, String>>,
)

internal fun decodeLibraryHead(buf: ByteBuffer): DecodedLibraryHead? {
    val slice = buf.duplicate().order(ByteOrder.LITTLE_ENDIAN)
    fun readInt(): Int? = if (slice.remaining() >= 4) slice.int else null
    fun readStr(): String? {
        val len = readInt() ?: return null
        if (len < 0 || len > slice.remaining()) return null
        val bytes = ByteArray(len)
        slice.get(bytes)
        return String(bytes, StandardCharsets.UTF_8)
    }
    val url = readStr() ?: return null
    val method = readStr() ?: return null
    val count = readInt() ?: return null
    val maxCount = slice.remaining() / 8
    if (count < 0 || count > maxCount) return null
    val headers = ArrayList<Pair<String, String>>(count)
    for (i in 0 until count) {
        val name = readStr() ?: return null
        val value = readStr() ?: return null
        headers.add(name to value)
    }
    return if (slice.remaining() == 0) DecodedLibraryHead(url, method, headers) else null
}

internal fun copyByteBuffer(buf: ByteBuffer): ByteArray {
    val slice = buf.duplicate()
    val len = slice.remaining()
    if (len <= 0) return ByteArray(0)
    val bytes = ByteArray(len)
    slice.get(bytes)
    return bytes
}

internal fun encodeLibraryHeaders(headers: List<Pair<String, String>>): ByteArray {
    if (headers.isEmpty()) return ByteArray(0)
    val pairs = ArrayList<Pair<ByteArray, ByteArray>>(headers.size)
    var total = 4
    for ((k, v) in headers) {
        val kb = k.toByteArray(StandardCharsets.UTF_8)
        val vb = v.toByteArray(StandardCharsets.UTF_8)
        pairs.add(kb to vb)
        total += 8 + kb.size + vb.size
    }
    val buf = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
    buf.putInt(pairs.size)
    for ((kb, vb) in pairs) {
        buf.putInt(kb.size)
        buf.put(kb)
        buf.putInt(vb.size)
        buf.put(vb)
    }
    return buf.array()
}

internal fun encodeLibraryHeaderEntries(headers: List<Map.Entry<String, String>>): ByteArray {
    if (headers.isEmpty()) return ByteArray(0)
    val count = headers.size
    val keys = arrayOfNulls<ByteArray>(count)
    val vals = arrayOfNulls<ByteArray>(count)
    var total = 4
    for (i in 0 until count) {
        val entry = headers[i]
        val kb = entry.key.toByteArray(StandardCharsets.UTF_8)
        val vb = entry.value.toByteArray(StandardCharsets.UTF_8)
        keys[i] = kb
        vals[i] = vb
        total += 8 + kb.size + vb.size
    }
    val buf = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
    buf.putInt(count)
    for (i in 0 until count) {
        val kb = keys[i]!!
        val vb = vals[i]!!
        buf.putInt(kb.size)
        buf.put(kb)
        buf.putInt(vb.size)
        buf.put(vb)
    }
    return buf.array()
}

/**
 * Hybrid Android pool pairing `PlatformLibraryHttpEngine` (HTTP/2 & HTTP/3 multiplexing + full
 * duplex) with a lazy unbounded `UrlConnectionLibraryHttpPool` for HTTP/1.1 origins:
 * - Plain `http://` (except unknown-length full-duplex streams) routes to `UrlConnectionLibraryHttpPool`
 *   so HTTP/1.1 requests are never capped by Cronet's 6-connection limit and known-length streaming
 *   uploads run with pipelined 256 KiB chunks.
 * - `https://` starts on `HttpEngine`; if a burst arrives while an HTTPS origin's protocol is
 *   unknown, a single zero-HTTP-byte TLS ALPN probe classifies it so HTTP/1.1-only HTTPS servers
 *   fan out without artificial host caps while HTTP/2 & HTTP/3 stay multiplexed on `HttpEngine`.
 */
internal class AndroidLibraryHttpPool(
    appContext: Context,
    private val poolCtx: Long,
    private val onEvent: LibraryHttpEvent,
    private val onRelease: LibraryHttpRelease,
    private val idleTimeoutMs: Long = LIBRARY_HTTP_DEFAULT_IDLE_MS,
    private val onEventSlice: LibraryHttpEventSlice? = null,
    private val onEventBuffer: LibraryHttpEventBuffer? = null,
) : LibraryHttpPool {
    companion object {
        private const val PROTO_H1 = 1
        private const val PROTO_H2 = 2
    }

    private class QueuedStart(
        val id: Long,
        val head: ByteArray,
        val bodyKind: Int,
        val body: ByteArray,
        val bodyOffset: Long,
        val bodyLength: Long,
        val destKind: Int,
        val destPath: ByteArray,
        val timeoutKind: Int,
        val timeoutMs: Long,
        val writes: Boolean,
    )

    private val closed = AtomicBoolean(false)
    private val childRefs = AtomicInteger(1)
    private val routes = ConcurrentHashMap<Long, Boolean>()
    private val cancelledIds = ConcurrentHashMap.newKeySet<Long>()
    private val originProtocols = ConcurrentHashMap<String, Int>()
    private val pendingLock = Any()
    private val probingOrigins = HashSet<String>()
    private val activeProbeSockets = ConcurrentHashMap.newKeySet<Socket>()
    private val queuedByOrigin = HashMap<String, ArrayList<QueuedStart>>()
    private val queuedIdToOrigin = HashMap<Long, String>()

    private val enginePool = PlatformLibraryHttpEngine(
        appContext = appContext,
        poolCtx = poolCtx,
        onEvent = ::dispatchEvent,
        onRelease = { releaseChild() },
        onProtocol = ::observeProtocol,
        idleTimeoutMs = idleTimeoutMs,
        onEventBuffer = if (onEventBuffer != null) ::dispatchEventBuffer else null,
    )

    private val urlPoolLock = Any()
    @Volatile private var urlPool: UrlConnectionLibraryHttpPool? = null

    private fun getOrOpenUrlPool(): UrlConnectionLibraryHttpPool? {
        urlPool?.let { return it }
        synchronized(urlPoolLock) {
            if (closed.get()) return null
            urlPool?.let { return it }
            val created = UrlConnectionLibraryHttpPool(
                poolCtx = poolCtx,
                onEvent = ::dispatchEvent,
                onRelease = { releaseChild() },
                idleTimeoutMs = idleTimeoutMs,
                onEventSlice = if (onEventSlice != null) ::dispatchEventSlice else null,
            )
            childRefs.incrementAndGet()
            urlPool = created
            return created
        }
    }

    private fun releaseChild() {
        if (childRefs.decrementAndGet() == 0) {
            onRelease(poolCtx)
        }
    }

    private fun isTerminal(kind: Int, extra: Long): Boolean =
        kind == LIB_HTTP_EV_FAILED || kind == LIB_HTTP_EV_FILE_DONE ||
            (kind == LIB_HTTP_EV_CHUNK && extra != 0L)

    private fun dispatchEvent(
        ctx: Long,
        id: Long,
        kind: Int,
        status: Int,
        data: ByteArray?,
        extra: Long,
    ) {
        if (isTerminal(kind, extra)) {
            routes.remove(id)
            cancelledIds.remove(id)
        }
        onEvent(ctx, id, kind, status, data, extra)
    }

    private fun dispatchEventSlice(
        ctx: Long,
        id: Long,
        kind: Int,
        status: Int,
        data: ByteArray?,
        offset: Int,
        len: Int,
        extra: Long,
    ) {
        if (isTerminal(kind, extra)) {
            routes.remove(id)
            cancelledIds.remove(id)
        }
        onEventSlice!!.invoke(ctx, id, kind, status, data, offset, len, extra)
    }

    private fun dispatchEventBuffer(
        ctx: Long,
        id: Long,
        kind: Int,
        status: Int,
        buffer: ByteBuffer?,
        offset: Int,
        len: Int,
        extra: Long,
    ) {
        if (isTerminal(kind, extra)) {
            routes.remove(id)
            cancelledIds.remove(id)
        }
        onEventBuffer!!.invoke(ctx, id, kind, status, buffer, offset, len, extra)
    }

    private fun cacheOriginProtocol(origin: String, proto: Int) {
        if (originProtocols.size >= MAX_ORIGIN_PROTO_CACHE && !originProtocols.containsKey(origin)) {
            originProtocols.clear()
        }
        originProtocols[origin] = proto
    }

    private fun observeProtocol(origin: String, protocol: String) {
        val lower = protocol.lowercase()
        val classified = when {
            lower.startsWith("h2") || lower.startsWith("h3") || lower.contains("quic") -> PROTO_H2
            lower.startsWith("http/1") -> PROTO_H1
            else -> return
        }
        finishOriginProbe(origin, classified, cache = true)
    }

    private fun finishOriginProbe(origin: String, proto: Int, cache: Boolean) {
        if (cache) cacheOriginProtocol(origin, proto)
        val flushed = synchronized(pendingLock) {
            probingOrigins.remove(origin)
            val list = queuedByOrigin.remove(origin) ?: return
            for (q in list) queuedIdToOrigin.remove(q.id)
            list
        }
        if (closed.get()) return
        for (q in flushed) {
            if (cancelledIds.remove(q.id)) continue
            val useUrl = proto == PROTO_H1 && q.bodyKind != LIB_HTTP_BODY_STREAM
            dispatchNow(
                useUrl,
                q.id,
                ByteBuffer.wrap(q.head),
                q.bodyKind,
                ByteBuffer.wrap(q.body),
                q.bodyOffset,
                q.bodyLength,
                q.destKind,
                ByteBuffer.wrap(q.destPath),
                q.timeoutKind,
                q.timeoutMs,
                q.writes,
            )
        }
    }

    private fun startAlpnProbe(origin: String, urlText: String) {
        val t = Thread({
            var result = PROTO_H2
            var authoritative = false
            try {
                val u = URL(urlText)
                val uri = URI(urlText)
                val proxies = runCatching { ProxySelector.getDefault()?.select(uri) }.getOrNull()
                val directOnly = proxies.isNullOrEmpty() || proxies.all { it.type() == Proxy.Type.DIRECT }
                if (directOnly && !closed.get()) {
                    val port = u.portOrDefault
                    val raw = Socket()
                    activeProbeSockets.add(raw)
                    try {
                        raw.use { s ->
                            s.connect(InetSocketAddress(u.host, port), 1500)
                            s.soTimeout = 1500
                            val ssl = (SSLSocketFactory.getDefault() as SSLSocketFactory)
                                .createSocket(s, u.host, port, true) as SSLSocket
                            ssl.use { tls ->
                                val params = tls.sslParameters
                                params.endpointIdentificationAlgorithm = "HTTPS"
                                if (!u.host.contains(':') && !u.host.all { it.isDigit() || it == '.' }) {
                                    params.serverNames = listOf(SNIHostName(u.host))
                                }
                                if (Build.VERSION.SDK_INT >= 29) {
                                    params.applicationProtocols = arrayOf("h2", "http/1.1")
                                }
                                tls.sslParameters = params
                                tls.startHandshake()
                                val negotiated = if (Build.VERSION.SDK_INT >= 29) {
                                    runCatching { tls.applicationProtocol }.getOrNull().orEmpty()
                                } else {
                                    ""
                                }
                                result = if (negotiated.equals("h2", ignoreCase = true)) PROTO_H2 else PROTO_H1
                                authoritative = true
                            }
                        }
                    } finally {
                        activeProbeSockets.remove(raw)
                    }
                }
            } catch (_: Throwable) {
                result = PROTO_H2
                authoritative = false
            }
            finishOriginProbe(origin, result, cache = authoritative)
        }, "ExactAlpnProbe")
        t.isDaemon = true
        t.start()
    }

    private fun dispatchNow(
        useUrlPool: Boolean,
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
        if (closed.get() || cancelledIds.remove(id)) return
        if (useUrlPool) {
            val pool = getOrOpenUrlPool() ?: return
            routes[id] = true
            if (cancelledIds.remove(id)) {
                routes.remove(id)
                return
            }
            pool.start(
                id, head, bodyKind, body, bodyOffset, bodyLength,
                destKind, destPath, timeoutKind, timeoutMs, writes,
            )
        } else {
            routes[id] = false
            if (cancelledIds.remove(id)) {
                routes.remove(id)
                return
            }
            enginePool.start(
                id, head, bodyKind, body, bodyOffset, bodyLength,
                destKind, destPath, timeoutKind, timeoutMs, writes,
            )
        }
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
        if (closed.get()) return
        cancelledIds.remove(id)
        val parsed = decodeLibraryHead(head)
        if (parsed == null) {
            dispatchNow(
                false, id, head, bodyKind, body, bodyOffset, bodyLength,
                destKind, destPath, timeoutKind, timeoutMs, writes,
            )
            return
        }
        val isPlainHttp = parsed.url.startsWith("http://", ignoreCase = true)
        if (bodyKind == LIB_HTTP_BODY_STREAM) {
            // Known-length plain HTTP streams run faster and without Cronet's 16 KiB upload
            // buffer on UrlConnectionLibraryHttpPool; chunked/HTTPS stay full-duplex on HttpEngine.
            val useUrl = isPlainHttp && bodyLength >= 0L
            dispatchNow(
                useUrl, id, head, bodyKind, body, bodyOffset, bodyLength,
                destKind, destPath, timeoutKind, timeoutMs, writes,
            )
            return
        }
        if (isPlainHttp) {
            dispatchNow(
                true, id, head, bodyKind, body, bodyOffset, bodyLength,
                destKind, destPath, timeoutKind, timeoutMs, writes,
            )
            return
        }
        val origin = originKeyOf(parsed.url)
        when (originProtocols[origin]) {
            PROTO_H1 -> {
                dispatchNow(
                    true, id, head, bodyKind, body, bodyOffset, bodyLength,
                    destKind, destPath, timeoutKind, timeoutMs, writes,
                )
                return
            }
            PROTO_H2 -> {
                dispatchNow(
                    false, id, head, bodyKind, body, bodyOffset, bodyLength,
                    destKind, destPath, timeoutKind, timeoutMs, writes,
                )
                return
            }
        }
        var launchProbe = false
        var queued = false
        synchronized(pendingLock) {
            if (closed.get()) return
            val known = originProtocols[origin]
            if (known != null) {
                // Resolved concurrently before taking the lock.
            } else if (!probingOrigins.contains(origin)) {
                probingOrigins.add(origin)
                launchProbe = true
            } else {
                val list = queuedByOrigin.getOrPut(origin) { ArrayList() }
                list.add(
                    QueuedStart(
                        id,
                        copyByteBuffer(head),
                        bodyKind,
                        copyByteBuffer(body),
                        bodyOffset,
                        bodyLength,
                        destKind,
                        copyByteBuffer(destPath),
                        timeoutKind,
                        timeoutMs,
                        writes,
                    ),
                )
                queuedIdToOrigin[id] = origin
                queued = true
            }
        }
        if (launchProbe) {
            startAlpnProbe(origin, parsed.url)
        }
        if (!queued) {
            val useUrl = originProtocols[origin] == PROTO_H1
            dispatchNow(
                useUrl, id, head, bodyKind, body, bodyOffset, bodyLength,
                destKind, destPath, timeoutKind, timeoutMs, writes,
            )
        }
    }

    override fun readNext(id: Long) {
        when (routes[id]) {
            true -> urlPool?.readNext(id)
            false -> enginePool.readNext(id)
            null -> {}
        }
    }

    override fun pushBody(id: Long, data: ByteBuffer, eof: Boolean) {
        when (routes[id]) {
            true -> urlPool?.pushBody(id, data, eof)
            false -> enginePool.pushBody(id, data, eof)
            null -> {}
        }
    }

    override fun cancel(id: Long) {
        cancelledIds.add(id)
        val removedQueued = synchronized(pendingLock) {
            val origin = queuedIdToOrigin.remove(id)
            if (origin != null) {
                queuedByOrigin[origin]?.removeAll { it.id == id }
                true
            } else {
                false
            }
        }
        if (removedQueued) {
            cancelledIds.remove(id)
            return
        }
        when (routes.remove(id)) {
            true -> {
                cancelledIds.remove(id)
                urlPool?.cancel(id)
            }
            false -> {
                cancelledIds.remove(id)
                enginePool.cancel(id)
            }
            null -> {
                enginePool.cancel(id)
                urlPool?.cancel(id)
            }
        }
    }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        synchronized(pendingLock) {
            queuedByOrigin.clear()
            queuedIdToOrigin.clear()
            probingOrigins.clear()
        }
        for (sock in activeProbeSockets) {
            runCatching { sock.close() }
        }
        activeProbeSockets.clear()
        routes.clear()
        cancelledIds.clear()
        enginePool.close()
        val u = synchronized(urlPoolLock) { urlPool }
        u?.close()
    }
}

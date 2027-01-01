package exact.android

import android.content.Context
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.ProxySelector
import java.net.URI
import java.nio.ByteBuffer
import java.nio.channels.SelectionKey
import java.nio.channels.Selector
import java.nio.channels.SocketChannel
import java.nio.charset.StandardCharsets
import java.security.SecureRandom
import java.util.ArrayDeque
import java.util.Base64
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLEngineResult

internal const val LIBRARY_SOCKETS = true

internal object LibrarySocketsNative {
    @JvmStatic
    external fun install(handle: Long, factory: LibrarySocketsFactory)

    @JvmStatic
    external fun onEvent(
        poolCtx: Long,
        id: Long,
        kind: Int,
        argLong: Long,
        argInt: Int,
        data1: ByteArray?,
        data2: ByteArray?,
    )

    @JvmStatic
    external fun release(poolCtx: Long)
}

internal fun createLibrarySocketsFactory(): Any? = LibrarySocketsFactory()

internal fun installLibrarySockets(handle: Long, context: Context) {
    LibrarySocketsNative.install(handle, createLibrarySocketsFactory() as LibrarySocketsFactory)
}

internal typealias LibrarySocketsEvent =
    (poolCtx: Long, id: Long, kind: Int, argLong: Long, argInt: Int, data1: ByteArray?, data2: ByteArray?) -> Unit

internal typealias LibrarySocketsRelease = (poolCtx: Long) -> Unit

internal interface LibrarySocketsPool {
    fun connect(id: Long, spec: ByteBuffer)
    fun send(id: Long, seq: Long, kind: Int, payload: ByteBuffer)
    fun read(id: Long, credits: Int)
    fun closeSocket(id: Long, code: Int, reason: String)
    fun dropSocket(id: Long)
    fun close()
}

internal open class LibrarySocketsFactory(
    private val onEvent: LibrarySocketsEvent = LibrarySocketsNative::onEvent,
    private val onRelease: LibrarySocketsRelease = LibrarySocketsNative::release,
) {
    open fun open(poolCtx: Long): LibrarySocketsPool =
        NioLibrarySocketsPool(poolCtx, onEvent, onRelease)
}

/**
 * Single-thread Java NIO `Selector` + `SSLEngine` RFC 6455 WebSocket pool for one opened library
 * (LLP 1279 step 5b, P12):
 * - Off-selector DNS and TLS delegated tasks with RFC 8305 Happy Eyeballs (IPv6/IPv4 stagger).
 * - System HTTP `CONNECT` proxy tunneling via `ProxySelector`.
 * - Zero idle busy wakeups (`selector.select()` blocks indefinitely when no deadlines are active).
 * - Full RFC 6455 close handshake draining queued writes and waiting for peer Close (5s timeout).
 * - Strict UTF-8 validation (`1007` on invalid text/close frames), HTTP status & headers on
 *   refused handshakes, and credit-gated TCP backpressure.
 */
internal class NioLibrarySocketsPool(
    private val poolCtx: Long,
    private val onEvent: LibrarySocketsEvent,
    private val onRelease: LibrarySocketsRelease,
    // Android 10 fails a handshake that resumes a TLS session of a request to the same server, so the
    // sockets do not share the default context, which keeps the sessions of requests.
    sslContextProvider: () -> SSLContext = { SSLContext.getInstance("TLS").apply { init(null, null, null) } },
    private val connectTimeoutMs: Long = 30_000L,
    private val closeTimeoutMs: Long = 5_000L,
    private val messageLimit: Int = if (ACTOR_SOCKETS) 1 shl 20 else 64 shl 20,
    private val proxySelectorProvider: () -> ProxySelector? = { ProxySelector.getDefault() },
) : LibrarySocketsPool {
    private val sslContext by lazy(sslContextProvider)
    companion object {
        private const val EV_OPENED = 1
        private const val EV_SENT = 3
        private const val EV_CLOSED = 4
        private const val EV_FAILED = 5

        private const val WS_TEXT = 1
        private const val WS_BINARY = 2
        private const val WS_PING = 3
        private const val WS_PONG = 4

        private const val OP_CONT = 0x0
        private const val OP_TEXT = 0x1
        private const val OP_BINARY = 0x2
        private const val OP_CLOSE = 0x8
        private const val OP_PING = 0x9
        private const val OP_PONG = 0xA

        internal const val WS_ERR_OTHER = 0
        internal const val WS_ERR_TIMEOUT = 1
        internal const val WS_ERR_NO_CONNECTION = 2
        internal const val WS_ERR_NAME_NOT_FOUND = 3
        internal const val WS_ERR_TLS = 4
        internal const val WS_ERR_REFUSED_BY_GRANT = 5
        internal const val WS_ERR_CANCELLED = 6
        internal const val WS_ERR_HTTP_STATUS = 7
        internal const val WS_ERR_INVALID_INPUT = 8
        internal const val WS_ERR_PROTOCOL = 9

        private const val MAX_HANDSHAKE_BYTES = 64 * 1024
        private const val HAPPY_EYEBALLS_STAGGER_NS = 250_000_000L
        private const val RAW_WRAP_BUDGET_BYTES = 1024 * 1024
    }

    internal val selectWakeups = AtomicLong(0L)

    private sealed class Cmd {
        class Connect(
            val id: Long,
            val url: String,
            val headers: List<Pair<String, String>>,
            val protocols: List<String>,
        ) : Cmd()
        class Resolved(
            val id: Long,
            val addresses: List<InetSocketAddress>,
            val httpProxy: InetSocketAddress?,
            val errorKind: Int,
            val errorMsg: String?,
        ) : Cmd()
        class TlsTasksDone(val id: Long, val error: Throwable?) : Cmd()
        class Send(val id: Long, val seq: Long, val kind: Int, val payload: ByteArray) : Cmd()
        class Read(val id: Long, val credits: Int) : Cmd()
        class Close(val id: Long, val code: Int, val reason: String) : Cmd()
        class Drop(val id: Long) : Cmd()
        object Shutdown : Cmd()
    }

    private class PendingWrite(val bytes: ByteBuffer, val seq: Long)

    private class DialAttempt(
        val conn: Conn,
        val channel: SocketChannel,
        val key: SelectionKey,
    )

    private class Conn(
        val id: Long,
        val uri: URI,
        val host: String,
        val port: Int,
        val isTls: Boolean,
        val headers: List<Pair<String, String>>,
        val protocols: List<String>,
        val clientKey: String,
        var connectDeadlineNs: Long,
    ) {
        /** The host as an HTTP authority writes it (RFC 3986 section 3.2.2). */
        val authorityHost = if (host.contains(':')) "[$host]" else host

        var channel: SocketChannel? = null
        var key: SelectionKey? = null
        var tls: SSLEngine? = null

        // Happy Eyeballs dial state.
        var dialTargets: List<InetSocketAddress> = emptyList()
        var nextDialIdx = 0
        var happyEyeballsNextNs = 0L
        val activeAttempts = ArrayList<DialAttempt>()
        var lastDialError: String? = null
        var lastDialErrKind: Int = WS_ERR_NO_CONNECTION

        // HTTP CONNECT proxy state.
        var httpProxy: InetSocketAddress? = null
        var proxyTunnelReady = true

        // Lifecycle flags.
        var tcpConnected = false
        var tlsHandshaked = false
        var tlsTaskRunning = false
        var wsOpened = false
        var closeSent = false
        var closing = false
        var closeDeadlineNs = 0L
        var peerClosed = false
        var peerCloseCode = 1005
        var peerCloseReason = ""
        var peerEof = false
        var terminated = false
        val inbox = WsInbox()

        // TLS buffers (allocated lazily once TCP/proxy tunnel is ready for wss://).
        var netIn: ByteBuffer? = null
        var netOut: ByteBuffer? = null
        var appIn: ByteBuffer? = null

        // Decrypted/plaintext receive buffer + RFC 6455 parser state.
        var recvBuf = ByteArray(16 * 1024)
        var recvStart = 0
        var recvEnd = 0
        var fragOpcode = -1
        var fragOut = ByteArrayOutputStream()

        // Pre-open sends held until 101 completes.
        val preOpenSends = ArrayDeque<Cmd.Send>()

        // Outbound plaintext queue (handshake + masked frames) and raw socket write queue.
        val appWrites = ArrayDeque<PendingWrite>()
        val rawWrites = ArrayDeque<PendingWrite>()
        var rawQueuedBytes = 0L
    }

    private val selector: Selector = Selector.open()
    private val commands = ConcurrentLinkedQueue<Cmd>()
    private val refs = AtomicInteger(1)
    private val closed = AtomicBoolean(false)
    private val conns = HashMap<Long, Conn>()
    private val rng = SecureRandom()
    private val plainReadBuf = ByteBuffer.allocate(64 * 1024)
    private val bgLock = Any()
    @Volatile private var bgExecutor: ExecutorService? = null
    private val worker: Thread

    init {
        worker = Thread({ runLoop() }, "ExactLibSockets").apply {
            isDaemon = true
            start()
        }
    }

    private fun acquireRef(): Boolean {
        while (true) {
            val cur = refs.get()
            if (cur <= 0) return false
            if (refs.compareAndSet(cur, cur + 1)) return true
        }
    }

    private fun releaseRef() {
        if (refs.decrementAndGet() == 0) {
            onRelease(poolCtx)
        }
    }

    private fun getBgExecutor(): ExecutorService? {
        bgExecutor?.let { return it }
        synchronized(bgLock) {
            if (closed.get()) return null
            bgExecutor?.let { return it }
            val created = Executors.newCachedThreadPool { r ->
                Thread(r, "ExactLibWsDns").apply { isDaemon = true }
            }
            bgExecutor = created
            return created
        }
    }

    override fun connect(id: Long, spec: ByteBuffer) {
        if (closed.get()) return
        val parsed = decodeWsSpec(spec)
        if (parsed == null) {
            if (acquireRef()) {
                try {
                    emitFailed(id, WS_ERR_INVALID_INPUT, 0, "malformed WebSocket connect spec", null)
                } finally {
                    releaseRef()
                }
            }
            return
        }
        commands.offer(Cmd.Connect(id, parsed.first, parsed.second, parsed.third))
        selector.wakeup()
    }

    override fun send(id: Long, seq: Long, kind: Int, payload: ByteBuffer) {
        if (closed.get()) {
            if (acquireRef()) {
                try {
                    emitSent(id, seq, false, "WebSocket pool is closed")
                } finally {
                    releaseRef()
                }
            }
            return
        }
        val bytes = copyByteBuffer(payload)
        commands.offer(Cmd.Send(id, seq, kind, bytes))
        selector.wakeup()
    }

    override fun read(id: Long, credits: Int) {
        if (closed.get() || credits < 0) return
        commands.offer(Cmd.Read(id, credits))
        selector.wakeup()
    }

    override fun closeSocket(id: Long, code: Int, reason: String) {
        if (closed.get()) return
        commands.offer(Cmd.Close(id, code, reason))
        selector.wakeup()
    }

    override fun dropSocket(id: Long) {
        if (closed.get()) return
        commands.offer(Cmd.Drop(id))
        selector.wakeup()
    }

    override fun close() {
        if (!closed.compareAndSet(false, true)) return
        commands.offer(Cmd.Shutdown)
        selector.wakeup()
    }

    private fun nextDeadlineNs(): Long {
        var earliest = Long.MAX_VALUE
        for (c in conns.values) {
            if (c.terminated) continue
            if (!c.wsOpened && c.connectDeadlineNs > 0L && c.connectDeadlineNs < earliest) {
                earliest = c.connectDeadlineNs
            }
            if (!c.tcpConnected && c.happyEyeballsNextNs > 0L && c.happyEyeballsNextNs < earliest) {
                earliest = c.happyEyeballsNextNs
            }
            if (c.closing && c.closeDeadlineNs > 0L && c.closeDeadlineNs < earliest) {
                earliest = c.closeDeadlineNs
            }
        }
        return earliest
    }

    private fun processTimers() {
        val now = System.nanoTime()
        for (c in conns.values.toList()) {
            if (c.terminated) continue
            if (!c.wsOpened && c.connectDeadlineNs > 0L && now >= c.connectDeadlineNs) {
                failConn(c, WS_ERR_TIMEOUT, 0, "WebSocket connect timed out", null)
                continue
            }
            if (!c.tcpConnected && c.happyEyeballsNextNs > 0L && now >= c.happyEyeballsNextNs) {
                c.happyEyeballsNextNs = 0L
                startNextDialAttempt(c)
            }
            if (c.closing && c.closeDeadlineNs > 0L && now >= c.closeDeadlineNs) {
                terminateClosed(c, 1006, "close handshake timed out", clean = false)
            }
        }
    }

    private fun runLoop() {
        try {
            while (true) {
                if (drainCommands()) break
                processTimers()
                if (commands.isNotEmpty()) continue
                val earliest = nextDeadlineNs()
                if (earliest == Long.MAX_VALUE) {
                    // Block with ZERO busy wakeups when idle or no timers are armed.
                    selector.select()
                } else {
                    val waitMs = ((earliest - System.nanoTime() + 999_999L) / 1_000_000L).coerceAtLeast(1L)
                    selector.select(waitMs)
                }
                selectWakeups.incrementAndGet()
                val iter = selector.selectedKeys().iterator()
                while (iter.hasNext()) {
                    val key = iter.next()
                    iter.remove()
                    if (!key.isValid) continue
                    when (val att = key.attachment()) {
                        is DialAttempt -> handleDialAttemptReady(att)
                        is Conn -> try {
                            if (key.isValid && key.isWritable) handleWrite(att)
                            if (key.isValid && key.isReadable) handleRead(att)
                        } catch (t: Throwable) {
                            connectionError(att, t)
                        }
                    }
                }
            }
        } catch (t: Throwable) {
            for (c in conns.values.toList()) {
                if (!c.terminated) {
                    c.terminated = true
                    closeAllChannelsQuietly(c)
                    emitFailed(c.id, WS_ERR_OTHER, 0, t.message ?: "WebSocket selector failed", null)
                }
            }
            conns.clear()
        } finally {
            for (c in conns.values.toList()) {
                closeAllChannelsQuietly(c)
            }
            conns.clear()
            synchronized(bgLock) {
                bgExecutor?.shutdownNow()
                bgExecutor = null
            }
            runCatching { selector.close() }
            releaseRef()
        }
    }

    private fun connectionError(conn: Conn, t: Throwable) {
        val message = t.message ?: t.javaClass.simpleName
        if (conn.wsOpened) terminateClosed(conn, 1006, message, clean = false)
        else failConn(conn, classifyWsError(t), 0, message, null)
    }

    // A queued command can write before the selector reports a peer reset.
    private inline fun onSocket(id: Long, command: () -> Unit) {
        try {
            command()
        } catch (e: IOException) {
            conns[id]?.let { connectionError(it, e) }
        }
    }

    private fun drainCommands(): Boolean {
        while (true) {
            val cmd = commands.poll() ?: return false
            when (cmd) {
                is Cmd.Shutdown -> return true
                is Cmd.Connect -> startConnect(cmd)
                is Cmd.Resolved -> handleResolved(cmd)
                is Cmd.TlsTasksDone -> handleTlsTasksDone(cmd)
                is Cmd.Send -> onSocket(cmd.id) { handleSendCmd(cmd) }
                is Cmd.Read -> onSocket(cmd.id) { handleReadCmd(cmd) }
                is Cmd.Close -> onSocket(cmd.id) { handleCloseCmd(cmd) }
                is Cmd.Drop -> {
                    conns.remove(cmd.id)?.let { c ->
                        c.terminated = true
                        closeAllChannelsQuietly(c)
                    }
                }
            }
        }
    }

    private fun startConnect(cmd: Cmd.Connect) {
        try {
            val uri = URI(cmd.url)
            val scheme = uri.scheme?.lowercase() ?: throw IOException("missing scheme")
            val isTls = when (scheme) {
                "wss" -> true
                "ws" -> false
                else -> throw IOException("unsupported WebSocket scheme: $scheme")
            }
            val rawHost = uri.host ?: throw IOException("missing host")
            val host = if (rawHost.startsWith("[") && rawHost.endsWith("]")) {
                rawHost.substring(1, rawHost.length - 1)
            } else {
                rawHost
            }
            val port = if (uri.port >= 0) uri.port else if (isTls) 443 else 80
            if (port == 0) throw IOException("no server has port 0")
            val entropy = ByteArray(16)
            rng.nextBytes(entropy)
            val clientKey = Base64.getEncoder().encodeToString(entropy)
            val deadlineNs = System.nanoTime() + connectTimeoutMs.coerceAtLeast(1L) * 1_000_000L
            val conn = Conn(
                cmd.id, uri, host, port, isTls, cmd.headers, cmd.protocols, clientKey, deadlineNs,
            )
            conns[cmd.id] = conn

            val bg = getBgExecutor()
            if (bg == null) {
                failConn(conn, WS_ERR_CANCELLED, 0, "WebSocket pool is closed", null)
                return
            }
            val proxyUri = URI(if (isTls) "https" else "http", null, host, port, "/", null, null)
            bg.execute {
                try {
                    val proxy = runCatching {
                        proxySelectorProvider()?.select(proxyUri)?.firstOrNull { it.type() == Proxy.Type.HTTP }
                    }.getOrNull()
                    if (proxy != null) {
                        val pAddr = proxy.address() as? InetSocketAddress
                            ?: throw IOException("unsupported proxy address")
                        val resolvedProxy = if (pAddr.isUnresolved) {
                            InetSocketAddress(InetAddress.getByName(pAddr.hostString), pAddr.port)
                        } else {
                            pAddr
                        }
                        commands.offer(Cmd.Resolved(cmd.id, listOf(resolvedProxy), resolvedProxy, 0, null))
                    } else {
                        val ordered = if (ACTOR_SOCKETS) {
                            actorAddresses(poolCtx, cmd.url, ::acquireRef, ::releaseRef)
                        } else {
                            interleaveHappyEyeballs(InetAddress.getAllByName(host)).map { InetSocketAddress(it, port) }
                        }
                        if (ordered.isEmpty()) {
                            commands.offer(
                                Cmd.Resolved(cmd.id, emptyList(), null, WS_ERR_NAME_NOT_FOUND, "no addresses for $host"),
                            )
                        } else {
                            commands.offer(Cmd.Resolved(cmd.id, ordered, null, 0, null))
                        }
                    }
                } catch (t: Throwable) {
                    commands.offer(
                        Cmd.Resolved(
                            cmd.id,
                            emptyList(),
                            null,
                            classifyWsError(t),
                            t.message ?: t.javaClass.simpleName,
                        ),
                    )
                }
                selector.wakeup()
            }
        } catch (t: Throwable) {
            emitFailed(cmd.id, WS_ERR_INVALID_INPUT, 0, t.message ?: t.javaClass.simpleName, null)
        }
    }

    private fun handleResolved(cmd: Cmd.Resolved) {
        val conn = conns[cmd.id] ?: return
        if (conn.terminated) return
        if (cmd.errorMsg != null) {
            failConn(conn, cmd.errorKind, 0, cmd.errorMsg, null)
            return
        }
        conn.httpProxy = cmd.httpProxy
        conn.proxyTunnelReady = (cmd.httpProxy == null)
        conn.dialTargets = cmd.addresses
        conn.nextDialIdx = 0
        startNextDialAttempt(conn)
    }

    private fun startNextDialAttempt(conn: Conn) {
        while (!conn.terminated && !conn.tcpConnected && conn.nextDialIdx < conn.dialTargets.size) {
            val addr = conn.dialTargets[conn.nextDialIdx++]
            try {
                val ch = SocketChannel.open()
                ch.configureBlocking(false)
                runCatching { ch.socket().tcpNoDelay = true }
                val connectedNow = ch.connect(addr)
                if (connectedNow) {
                    val key = ch.register(selector, SelectionKey.OP_READ or SelectionKey.OP_WRITE, conn)
                    winDial(conn, ch, key, null)
                    return
                }
                val key = ch.register(selector, SelectionKey.OP_CONNECT)
                val attempt = DialAttempt(conn, ch, key)
                key.attach(attempt)
                conn.activeAttempts.add(attempt)
                if (conn.nextDialIdx < conn.dialTargets.size) {
                    conn.happyEyeballsNextNs = System.nanoTime() + HAPPY_EYEBALLS_STAGGER_NS
                }
                return
            } catch (t: Throwable) {
                conn.lastDialError = t.message ?: t.javaClass.simpleName
                conn.lastDialErrKind = classifyWsError(t)
            }
        }
        if (!conn.terminated && !conn.tcpConnected && conn.activeAttempts.isEmpty()) {
            failConn(
                conn,
                conn.lastDialErrKind,
                0,
                conn.lastDialError ?: "could not connect to ${conn.host}:${conn.port}",
                null,
            )
        }
    }

    private fun handleDialAttemptReady(att: DialAttempt) {
        val conn = att.conn
        if (conn.terminated || conn.tcpConnected) {
            runCatching { att.key.cancel() }
            runCatching { att.channel.close() }
            conn.activeAttempts.remove(att)
            return
        }
        try {
            if (att.channel.finishConnect()) {
                att.key.attach(conn)
                winDial(conn, att.channel, att.key, att)
            }
        } catch (t: Throwable) {
            conn.lastDialError = t.message ?: t.javaClass.simpleName
            conn.lastDialErrKind = classifyWsError(t)
            runCatching { att.key.cancel() }
            runCatching { att.channel.close() }
            conn.activeAttempts.remove(att)
            if (conn.nextDialIdx < conn.dialTargets.size) {
                conn.happyEyeballsNextNs = 0L
                startNextDialAttempt(conn)
            } else if (conn.activeAttempts.isEmpty()) {
                failConn(conn, conn.lastDialErrKind, 0, conn.lastDialError!!, null)
            }
        }
    }

    private fun winDial(conn: Conn, channel: SocketChannel, key: SelectionKey, winner: DialAttempt?) {
        for (other in conn.activeAttempts) {
            if (other !== winner) {
                runCatching { other.key.cancel() }
                runCatching { other.channel.close() }
            }
        }
        conn.activeAttempts.clear()
        conn.happyEyeballsNextNs = 0L
        conn.channel = channel
        conn.key = key
        conn.tcpConnected = true
        if (!conn.proxyTunnelReady) {
            val hostPort = "${conn.authorityHost}:${conn.port}"
            val req = "CONNECT $hostPort HTTP/1.1\r\nHost: $hostPort\r\n\r\n"
            queueRawBytes(conn, req.toByteArray(StandardCharsets.ISO_8859_1), 0L)
            flushRawWrites(conn)
            updateInterestOps(conn)
        } else {
            onTunnelReady(conn)
        }
    }

    private fun onTunnelReady(conn: Conn) {
        conn.proxyTunnelReady = true
        if (conn.isTls) {
            val engine = sslContext.createSSLEngine(conn.host, conn.port)
            engine.useClientMode = true
            val params = engine.sslParameters
            params.endpointIdentificationAlgorithm = "HTTPS"
            if (!conn.host.contains(':') && !conn.host.all { it.isDigit() || it == '.' }) {
                params.serverNames = listOf(SNIHostName(conn.host))
            }
            engine.sslParameters = params
            conn.tls = engine
            conn.netIn = ByteBuffer.allocate(maxOf(engine.session.packetBufferSize, 32 * 1024))
            conn.netOut = ByteBuffer.allocate(maxOf(engine.session.packetBufferSize, 32 * 1024))
            conn.appIn = ByteBuffer.allocate(maxOf(engine.session.applicationBufferSize, 32 * 1024))
            engine.beginHandshake()
            stepTlsHandshake(conn)
        } else {
            conn.tlsHandshaked = true
            queueHandshakeRequest(conn)
            flushRawWrites(conn)
        }
        if (!conn.terminated) updateInterestOps(conn)
    }

    private fun queueHandshakeRequest(conn: Conn) {
        val defaultPort = if (conn.isTls) 443 else 80
        val hostHeader = if (conn.port == defaultPort) conn.authorityHost else "${conn.authorityHost}:${conn.port}"
        val rawPath = conn.uri.rawPath?.takeIf { it.isNotEmpty() } ?: "/"
        val target = conn.uri.rawQuery?.let { "$rawPath?$it" } ?: rawPath

        val sb = StringBuilder()
        sb.append("GET ").append(target).append(" HTTP/1.1\r\n")
        sb.append("Host: ").append(hostHeader).append("\r\n")
        sb.append("Upgrade: websocket\r\n")
        sb.append("Connection: Upgrade\r\n")
        sb.append("Sec-WebSocket-Key: ").append(conn.clientKey).append("\r\n")
        sb.append("Sec-WebSocket-Version: 13\r\n")
        if (conn.protocols.isNotEmpty()) {
            sb.append("Sec-WebSocket-Protocol: ").append(conn.protocols.joinToString(", ")).append("\r\n")
        }
        for ((k, v) in conn.headers) {
            sb.append(k).append(": ").append(v).append("\r\n")
        }
        sb.append("\r\n")
        queuePlainWrite(conn, sb.toString().toByteArray(StandardCharsets.ISO_8859_1), 0L)
    }

    private fun handleSendCmd(cmd: Cmd.Send) {
        val conn = conns[cmd.id]
        if (conn == null || conn.terminated || conn.closeSent || conn.closing) {
            emitSent(cmd.id, cmd.seq, false, "WebSocket is closed")
            return
        }
        if (!conn.wsOpened) {
            conn.preOpenSends.addLast(cmd)
            return
        }
        enqueueDataSend(conn, cmd)
        handleWrite(conn)
        if (!conn.terminated) updateInterestOps(conn)
    }

    private fun enqueueDataSend(conn: Conn, cmd: Cmd.Send) {
        val opcode = when (cmd.kind) {
            WS_TEXT -> OP_TEXT
            WS_BINARY -> OP_BINARY
            WS_PING -> OP_PING
            WS_PONG -> OP_PONG
            else -> {
                emitSent(cmd.id, cmd.seq, false, "unsupported WebSocket frame kind ${cmd.kind}")
                return
            }
        }
        val frame = encodeWsClientFrame(rng, opcode, cmd.payload)
        queuePlainWrite(conn, frame, cmd.seq)
    }

    private fun handleReadCmd(cmd: Cmd.Read) {
        val conn = conns[cmd.id] ?: return
        if (conn.terminated) return
        conn.inbox.grant(cmd.credits)
        if (conn.wsOpened) {
            drainDecodedFrames(conn)
            maybeFinishAfterDrain(conn)
        }
        if (!conn.terminated) updateInterestOps(conn)
    }

    private fun handleCloseCmd(cmd: Cmd.Close) {
        val conn = conns[cmd.id] ?: return
        if (conn.terminated) return
        if (!conn.wsOpened) {
            terminateClosed(conn, 1006, cmd.reason, clean = false)
            return
        }
        if (conn.closing || conn.closeSent) return
        conn.closing = true
        conn.closeSent = true
        conn.closeDeadlineNs = System.nanoTime() + closeTimeoutMs.coerceAtLeast(100L) * 1_000_000L
        val payload = encodeWsClosePayload(cmd.code, cmd.reason)
        // Queue Close strictly AFTER all previously queued data frames so all writes drain first!
        queuePlainWrite(conn, encodeWsClientFrame(rng, OP_CLOSE, payload), 0L)
        handleWrite(conn)
        if (!conn.terminated) {
            maybeFinishAfterDrain(conn)
            if (!conn.terminated) updateInterestOps(conn)
        }
    }

    private fun queueRawBytes(conn: Conn, bytes: ByteArray, seq: Long) {
        conn.rawWrites.addLast(PendingWrite(ByteBuffer.wrap(bytes), seq))
        conn.rawQueuedBytes += bytes.size.toLong()
    }

    private fun queuePlainWrite(conn: Conn, bytes: ByteArray, seq: Long) {
        if (conn.tls == null) {
            queueRawBytes(conn, bytes, seq)
        } else {
            conn.appWrites.addLast(PendingWrite(ByteBuffer.wrap(bytes), seq))
        }
    }

    private fun handleWrite(conn: Conn) {
        if (conn.terminated || !conn.tcpConnected || conn.tlsTaskRunning) return
        if (!conn.proxyTunnelReady) {
            flushRawWrites(conn)
            if (!conn.terminated) updateInterestOps(conn)
            return
        }
        if (conn.tls != null && !conn.tlsHandshaked) {
            flushRawWrites(conn)
            if (!conn.terminated) stepTlsHandshake(conn)
            return
        }
        if (conn.tls != null) {
            wrapAppWrites(conn)
        }
        flushRawWrites(conn)
        if (!conn.terminated) {
            maybeFinishAfterDrain(conn)
            if (!conn.terminated) updateInterestOps(conn)
        }
    }

    private fun wrapAppWrites(conn: Conn) {
        val tls = conn.tls ?: return
        while (conn.appWrites.isNotEmpty() && conn.rawQueuedBytes < RAW_WRAP_BUDGET_BYTES) {
            val netOut = conn.netOut ?: return
            val head = conn.appWrites.first()
            netOut.clear()
            val res = tls.wrap(head.bytes, netOut)
            when (res.status) {
                SSLEngineResult.Status.OK -> {
                    netOut.flip()
                    val finished = !head.bytes.hasRemaining()
                    val seq = if (finished) head.seq else 0L
                    if (netOut.hasRemaining()) {
                        val copy = ByteArray(netOut.remaining())
                        netOut.get(copy)
                        queueRawBytes(conn, copy, seq)
                    } else if (finished && seq != 0L) {
                        emitSent(conn.id, seq, true, "")
                    }
                    if (finished) conn.appWrites.removeFirst()
                }
                SSLEngineResult.Status.BUFFER_OVERFLOW -> {
                    val newCap = maxOf(netOut.capacity() * 2, tls.session.packetBufferSize)
                    conn.netOut = ByteBuffer.allocate(newCap)
                }
                SSLEngineResult.Status.CLOSED -> {
                    failConn(conn, WS_ERR_TLS, 0, "TLS connection closed during send", null)
                    return
                }
                else -> break
            }
        }
    }

    private fun flushRawWrites(conn: Conn) {
        val ch = conn.channel ?: return
        while (conn.rawWrites.isNotEmpty()) {
            val head = conn.rawWrites.first()
            val before = head.bytes.remaining()
            val n = ch.write(head.bytes)
            if (n < 0) throw IOException("socket closed during write")
            conn.rawQueuedBytes = (conn.rawQueuedBytes - (before - head.bytes.remaining()).toLong()).coerceAtLeast(0L)
            if (head.bytes.hasRemaining()) return
            conn.rawWrites.removeFirst()
            if (head.seq != 0L) {
                emitSent(conn.id, head.seq, true, "")
            }
        }
    }

    private fun handleRead(conn: Conn) {
        if (conn.terminated || !conn.tcpConnected || conn.tlsTaskRunning) return
        val ch = conn.channel ?: return
        if (!conn.proxyTunnelReady) {
            plainReadBuf.clear()
            val n = ch.read(plainReadBuf)
            if (n < 0) {
                failConn(conn, WS_ERR_NO_CONNECTION, 0, "proxy closed connection during CONNECT", null)
                return
            }
            if (n > 0) {
                plainReadBuf.flip()
                appendRecv(conn, plainReadBuf.array(), 0, n)
                tryParseProxyConnect(conn)
            }
            return
        }
        if (conn.tls != null) {
            val netIn = conn.netIn!!
            val n = ch.read(netIn)
            if (n < 0) {
                conn.peerEof = true
            }
            if (!conn.tlsHandshaked) {
                if (conn.peerEof && netIn.position() == 0) {
                    failConn(conn, WS_ERR_TLS, 0, "connection closed during TLS handshake", null)
                    return
                }
                stepTlsHandshake(conn)
            }
            if (conn.tlsHandshaked && !conn.terminated) {
                unwrapTlsData(conn)
            }
        } else {
            plainReadBuf.clear()
            val n = ch.read(plainReadBuf)
            if (n < 0) {
                conn.peerEof = true
            } else if (n > 0) {
                plainReadBuf.flip()
                appendRecv(conn, plainReadBuf.array(), 0, n)
            }
        }
        if (!conn.terminated) {
            if (!conn.wsOpened) {
                tryParseHandshake(conn)
            }
            if (conn.wsOpened && !conn.terminated) {
                drainDecodedFrames(conn)
                maybeFinishAfterDrain(conn)
            } else if (conn.peerEof && !conn.terminated) {
                failConn(conn, WS_ERR_NO_CONNECTION, 0, "connection closed during handshake", null)
            }
            if (!conn.terminated) updateInterestOps(conn)
        }
    }

    private fun tryParseProxyConnect(conn: Conn) {
        val headerEnd = findHeaderEnd(conn)
        if (headerEnd < 0) {
            if (conn.recvEnd - conn.recvStart > MAX_HANDSHAKE_BYTES) {
                failConn(conn, WS_ERR_PROTOCOL, 0, "HTTP proxy CONNECT response exceeds 64 KiB", null)
            }
            return
        }
        val head = String(conn.recvBuf, conn.recvStart, headerEnd - conn.recvStart, StandardCharsets.ISO_8859_1)
        conn.recvStart = headerEnd + 4
        val statusLine = head.substringBefore("\r\n").trim()
        val code = statusLine.split(Regex("\\s+")).getOrNull(1)?.toIntOrNull() ?: 0
        if (code !in 200..299) {
            failConn(conn, WS_ERR_NO_CONNECTION, 0, "HTTP proxy CONNECT rejected with HTTP $code", null)
            return
        }
        onTunnelReady(conn)
        // Any bytes buffered after proxy 200 belong to the tunneled peer stream.
        if (!conn.terminated && conn.recvEnd > conn.recvStart) {
            if (conn.tls != null) {
                val extra = conn.recvEnd - conn.recvStart
                ensureNetInSpace(conn, extra)
                conn.netIn!!.put(conn.recvBuf, conn.recvStart, extra)
                conn.recvStart = 0
                conn.recvEnd = 0
                stepTlsHandshake(conn)
            } else {
                tryParseHandshake(conn)
            }
        }
    }

    private fun ensureNetInSpace(conn: Conn, need: Int) {
        val cur = conn.netIn!!
        if (cur.remaining() >= need) return
        val grown = ByteBuffer.allocate(maxOf(cur.capacity() * 2, cur.position() + need))
        cur.flip()
        grown.put(cur)
        conn.netIn = grown
    }

    private fun dispatchTlsTasks(conn: Conn) {
        val tls = conn.tls ?: return
        val tasks = ArrayList<Runnable>()
        while (true) {
            val t = tls.delegatedTask ?: break
            tasks.add(t)
        }
        if (tasks.isEmpty()) return
        val bg = getBgExecutor()
        if (bg == null) {
            failConn(conn, WS_ERR_CANCELLED, 0, "WebSocket pool is closed", null)
            return
        }
        conn.tlsTaskRunning = true
        updateInterestOps(conn)
        bg.execute {
            var err: Throwable? = null
            try {
                for (t in tasks) t.run()
            } catch (ex: Throwable) {
                err = ex
            }
            commands.offer(Cmd.TlsTasksDone(conn.id, err))
            selector.wakeup()
        }
    }

    private fun handleTlsTasksDone(cmd: Cmd.TlsTasksDone) {
        val conn = conns[cmd.id] ?: return
        if (conn.terminated) return
        conn.tlsTaskRunning = false
        if (cmd.error != null) {
            failConn(conn, WS_ERR_TLS, 0, cmd.error.message ?: "TLS task failed", null)
            return
        }
        try {
            if (!conn.tlsHandshaked) {
                stepTlsHandshake(conn)
            } else {
                unwrapTlsData(conn)
                handleWrite(conn)
            }
            if (!conn.terminated) {
                if (!conn.wsOpened) tryParseHandshake(conn)
                if (conn.wsOpened && !conn.terminated) {
                    drainDecodedFrames(conn)
                    maybeFinishAfterDrain(conn)
                }
                if (!conn.terminated) updateInterestOps(conn)
            }
        } catch (t: Throwable) {
            failConn(conn, classifyWsError(t), 0, t.message ?: t.javaClass.simpleName, null)
        }
    }

    private fun stepTlsHandshake(conn: Conn) {
        val tls = conn.tls ?: return
        while (!conn.terminated && !conn.tlsTaskRunning) {
            when (tls.handshakeStatus) {
                SSLEngineResult.HandshakeStatus.FINISHED,
                SSLEngineResult.HandshakeStatus.NOT_HANDSHAKING,
                -> {
                    conn.tlsHandshaked = true
                    queueHandshakeRequest(conn)
                    wrapAppWrites(conn)
                    flushRawWrites(conn)
                    if (conn.netIn!!.position() > 0) unwrapTlsData(conn)
                    return
                }
                SSLEngineResult.HandshakeStatus.NEED_TASK -> {
                    dispatchTlsTasks(conn)
                    return
                }
                SSLEngineResult.HandshakeStatus.NEED_WRAP -> {
                    val netOut = conn.netOut!!
                    netOut.clear()
                    val res = tls.wrap(ByteBuffer.allocate(0), netOut)
                    if (res.status == SSLEngineResult.Status.BUFFER_OVERFLOW) {
                        conn.netOut = ByteBuffer.allocate(maxOf(netOut.capacity() * 2, tls.session.packetBufferSize))
                        continue
                    }
                    netOut.flip()
                    if (netOut.hasRemaining()) {
                        val copy = ByteArray(netOut.remaining())
                        netOut.get(copy)
                        queueRawBytes(conn, copy, 0L)
                        flushRawWrites(conn)
                    }
                    if (res.status == SSLEngineResult.Status.CLOSED) {
                        failConn(conn, WS_ERR_TLS, 0, "TLS handshake closed", null)
                        return
                    }
                }
                SSLEngineResult.HandshakeStatus.NEED_UNWRAP -> {
                    val netIn = conn.netIn!!
                    val appIn = conn.appIn!!
                    netIn.flip()
                    appIn.clear()
                    val res = tls.unwrap(netIn, appIn)
                    netIn.compact()
                    when (res.status) {
                        SSLEngineResult.Status.OK -> {
                            appIn.flip()
                            if (appIn.hasRemaining()) {
                                val bytes = ByteArray(appIn.remaining())
                                appIn.get(bytes)
                                appendRecv(conn, bytes, 0, bytes.size)
                            }
                        }
                        SSLEngineResult.Status.BUFFER_UNDERFLOW -> {
                            if (netIn.capacity() < tls.session.packetBufferSize) {
                                val bigger = ByteBuffer.allocate(tls.session.packetBufferSize)
                                netIn.flip()
                                bigger.put(netIn)
                                conn.netIn = bigger
                            }
                            return
                        }
                        SSLEngineResult.Status.BUFFER_OVERFLOW -> {
                            conn.appIn = ByteBuffer.allocate(maxOf(appIn.capacity() * 2, tls.session.applicationBufferSize))
                        }
                        SSLEngineResult.Status.CLOSED -> {
                            failConn(conn, WS_ERR_TLS, 0, "TLS handshake closed by peer", null)
                            return
                        }
                    }
                }
            }
        }
    }

    private fun unwrapTlsData(conn: Conn) {
        val tls = conn.tls ?: return
        while (!conn.terminated && !conn.tlsTaskRunning) {
            val netIn = conn.netIn!!
            netIn.flip()
            if (!netIn.hasRemaining()) {
                netIn.compact()
                return
            }
            val appIn = conn.appIn!!
            appIn.clear()
            val res = tls.unwrap(netIn, appIn)
            netIn.compact()
            when (res.status) {
                SSLEngineResult.Status.OK -> {
                    appIn.flip()
                    if (appIn.hasRemaining()) {
                        val bytes = ByteArray(appIn.remaining())
                        appIn.get(bytes)
                        appendRecv(conn, bytes, 0, bytes.size)
                    }
                    when (res.handshakeStatus) {
                        SSLEngineResult.HandshakeStatus.NEED_TASK -> {
                            dispatchTlsTasks(conn)
                            return
                        }
                        SSLEngineResult.HandshakeStatus.NEED_WRAP -> {
                            wrapTlsPostHandshake(conn)
                        }
                        else -> {}
                    }
                }
                SSLEngineResult.Status.BUFFER_UNDERFLOW -> return
                SSLEngineResult.Status.BUFFER_OVERFLOW -> {
                    conn.appIn = ByteBuffer.allocate(maxOf(appIn.capacity() * 2, tls.session.applicationBufferSize))
                }
                SSLEngineResult.Status.CLOSED -> {
                    conn.peerEof = true
                    return
                }
            }
        }
    }

    private fun wrapTlsPostHandshake(conn: Conn) {
        val tls = conn.tls ?: return
        while (!conn.terminated && tls.handshakeStatus == SSLEngineResult.HandshakeStatus.NEED_WRAP) {
            val netOut = conn.netOut!!
            netOut.clear()
            val res = tls.wrap(ByteBuffer.allocate(0), netOut)
            if (res.status == SSLEngineResult.Status.BUFFER_OVERFLOW) {
                conn.netOut = ByteBuffer.allocate(maxOf(netOut.capacity() * 2, tls.session.packetBufferSize))
                continue
            }
            netOut.flip()
            if (netOut.hasRemaining()) {
                val copy = ByteArray(netOut.remaining())
                netOut.get(copy)
                queueRawBytes(conn, copy, 0L)
                flushRawWrites(conn)
            }
            if (res.status == SSLEngineResult.Status.CLOSED) break
        }
    }

    private fun appendRecv(conn: Conn, data: ByteArray, offset: Int, len: Int) {
        if (len <= 0) return
        if (conn.recvStart == conn.recvEnd) {
            conn.recvStart = 0
            conn.recvEnd = 0
        } else if (conn.recvStart > 32 * 1024) {
            val live = conn.recvEnd - conn.recvStart
            System.arraycopy(conn.recvBuf, conn.recvStart, conn.recvBuf, 0, live)
            conn.recvStart = 0
            conn.recvEnd = live
        }
        val live = conn.recvEnd - conn.recvStart
        val required = live.toLong() + len.toLong()
        val longest = messageLimit + 128L * 1024L
        if (required > longest) {
            throw IOException("WebSocket receive buffer exceeded limit")
        }
        if (conn.recvEnd + len > conn.recvBuf.size) {
            var newCap = conn.recvBuf.size.toLong().coerceAtLeast(16384L)
            while (newCap < required) {
                newCap = (newCap * 2L).coerceAtMost(longest)
            }
            val next = ByteArray(newCap.toInt())
            System.arraycopy(conn.recvBuf, conn.recvStart, next, 0, live)
            conn.recvBuf = next
            conn.recvStart = 0
            conn.recvEnd = live
        }
        System.arraycopy(data, offset, conn.recvBuf, conn.recvEnd, len)
        conn.recvEnd += len
    }

    private fun findHeaderEnd(conn: Conn): Int {
        for (i in conn.recvStart until conn.recvEnd - 3) {
            if (conn.recvBuf[i] == '\r'.code.toByte() &&
                conn.recvBuf[i + 1] == '\n'.code.toByte() &&
                conn.recvBuf[i + 2] == '\r'.code.toByte() &&
                conn.recvBuf[i + 3] == '\n'.code.toByte()
            ) {
                return i
            }
        }
        return -1
    }

    private fun tryParseHandshake(conn: Conn) {
        val len = conn.recvEnd - conn.recvStart
        val headerEnd = findHeaderEnd(conn)
        if (headerEnd < 0) {
            if (len > MAX_HANDSHAKE_BYTES) {
                failConn(conn, WS_ERR_PROTOCOL, 0, "WebSocket handshake response exceeds 64 KiB", null)
            }
            return
        }
        val head = String(conn.recvBuf, conn.recvStart, headerEnd - conn.recvStart, StandardCharsets.ISO_8859_1)
        conn.recvStart = headerEnd + 4
        when (val outcome = parseWsHandshakeResponse(head, conn.clientKey, conn.protocols)) {
            is WsHandshakeOutcome.Failed -> {
                failConn(conn, outcome.errKind, outcome.httpStatus, outcome.message, outcome.encodedHeaders)
                return
            }
            is WsHandshakeOutcome.Opened -> {
                conn.wsOpened = true
                conn.connectDeadlineNs = 0L
                onEvent(
                    poolCtx,
                    conn.id,
                    EV_OPENED,
                    0L,
                    0,
                    outcome.protocol.toByteArray(StandardCharsets.UTF_8),
                    outcome.encodedHeaders,
                )
            }
        }
        // Flush any sends queued while connecting now that 101 succeeded.
        while (conn.preOpenSends.isNotEmpty() && !conn.terminated) {
            enqueueDataSend(conn, conn.preOpenSends.removeFirst())
        }
        if (!conn.terminated) handleWrite(conn)
    }

    private fun protocolCloseAndFail(conn: Conn, closeCode: Int, message: String) {
        if (conn.terminated) return
        if (conn.wsOpened && !conn.closeSent) {
            conn.closeSent = true
            try {
                queuePlainWrite(
                    conn,
                    encodeWsClientFrame(rng, OP_CLOSE, encodeWsClosePayload(closeCode, message)),
                    0L,
                )
                if (conn.tls != null) wrapAppWrites(conn)
                flushRawWrites(conn)
            } catch (_: Throwable) {
            }
        }
        failConn(conn, WS_ERR_PROTOCOL, 0, message, null)
    }

    private fun drainDecodedFrames(conn: Conn) {
        if (!conn.terminated && !conn.peerClosed && !conn.closing && conn.fragOpcode == -1) {
            conn.recvStart = conn.inbox.shortRead(conn.recvBuf, conn.recvStart, conn.recvEnd, poolCtx, conn.id, onEvent)
        }
        while (!conn.terminated && !conn.peerClosed) {
            val avail = conn.recvEnd - conn.recvStart
            if (avail < 2) break
            val b0 = conn.recvBuf[conn.recvStart].toInt() and 0xFF
            val b1 = conn.recvBuf[conn.recvStart + 1].toInt() and 0xFF
            val fin = (b0 and 0x80) != 0
            val rsv = b0 and 0x70
            val opcode = b0 and 0x0F
            val masked = (b1 and 0x80) != 0
            if (rsv != 0 || masked) {
                protocolCloseAndFail(conn, 1002, "WebSocket protocol error (rsv/mask)")
                return
            }
            val isControl = (opcode and 0x08) != 0
            // Keep processing Close frames while closing, and gate data/pong messages strictly on credits.
            val requiresCredit = !isControl || opcode == OP_PONG
            if (requiresCredit && !conn.closing && !conn.inbox.canRead) break

            val len7 = b1 and 0x7F
            val headerLen: Int
            val payloadLen: Long
            when (len7) {
                in 0..125 -> {
                    headerLen = 2
                    payloadLen = len7.toLong()
                }
                126 -> {
                    if (avail < 4) break
                    headerLen = 4
                    payloadLen = (((conn.recvBuf[conn.recvStart + 2].toInt() and 0xFF) shl 8) or
                        (conn.recvBuf[conn.recvStart + 3].toInt() and 0xFF)).toLong()
                }
                else -> {
                    if (avail < 10) break
                    headerLen = 10
                    var v = 0L
                    for (i in 0 until 8) {
                        v = (v shl 8) or (conn.recvBuf[conn.recvStart + 2 + i].toLong() and 0xFFL)
                    }
                    payloadLen = v
                }
            }
            if (isControl && (!fin || payloadLen > 125L)) {
                protocolCloseAndFail(conn, 1002, "invalid WebSocket control frame")
                return
            }
            // The header names the length, so a message over the limit ends here, before its bytes are kept.
            val before = if (opcode == OP_CONT) conn.fragOut.size() else 0
            if (payloadLen < 0L || payloadLen > messageLimit - before) {
                protocolCloseAndFail(conn, 1009, "A WebSocket message takes at most ${messageLimit shr 20} MiB")
                return
            }
            val totalLong = headerLen.toLong() + payloadLen
            if (avail.toLong() < totalLong) break

            val payloadSize = payloadLen.toInt()
            val offset = conn.recvStart + headerLen
            conn.recvStart += totalLong.toInt()
            if (opcode == OP_TEXT || opcode == OP_BINARY) {
                if (conn.fragOpcode != -1) {
                    protocolCloseAndFail(conn, 1002, "unexpected data frame during fragment")
                    return
                }
                if (!fin) {
                    conn.fragOpcode = opcode
                    conn.fragOut.reset()
                    conn.fragOut.write(conn.recvBuf, offset, payloadSize)
                } else if (opcode == OP_TEXT && !validWsText(conn.recvBuf, offset, payloadSize)) {
                    protocolCloseAndFail(conn, 1007, "invalid UTF-8 in WebSocket text frame")
                    return
                } else if (!conn.closing) {
                    val kind = if (opcode == OP_TEXT) WS_TEXT else WS_BINARY
                    conn.inbox.add(kind, conn.recvBuf, offset, payloadSize)
                }
                continue
            }

            val payload = conn.recvBuf.copyOfRange(offset, offset + payloadSize)
            when (opcode) {
                OP_PING -> {
                    if (!conn.closeSent) {
                        queuePlainWrite(conn, encodeWsClientFrame(rng, OP_PONG, payload), 0L)
                        handleWrite(conn)
                    }
                }
                OP_PONG -> {
                    if (!conn.closing) {
                        conn.inbox.add(WS_PONG, payload)
                    }
                }
                OP_CLOSE -> {
                    conn.inbox.flush(poolCtx, conn.id, onEvent)
                    val decoded = decodeWsClosePayloadStrict(payload)
                    if (decoded == null) {
                        protocolCloseAndFail(conn, 1007, "invalid WebSocket close frame payload")
                        return
                    }
                    val (code, reason, validCode) = decoded
                    if (!validCode) {
                        protocolCloseAndFail(conn, 1002, "invalid WebSocket close code $code")
                        return
                    }
                    conn.peerClosed = true
                    conn.peerCloseCode = code
                    conn.peerCloseReason = reason
                    if (!conn.closeSent) {
                        conn.closeSent = true
                        conn.closing = true
                        conn.closeDeadlineNs = System.nanoTime() + closeTimeoutMs.coerceAtLeast(100L) * 1_000_000L
                        val echoCode = if (code == 1005) 1005 else code
                        queuePlainWrite(conn, encodeWsClientFrame(rng, OP_CLOSE, encodeWsClosePayload(echoCode, "")), 0L)
                        handleWrite(conn)
                    }
                    break
                }
                OP_CONT -> {
                    if (conn.fragOpcode == -1) {
                        protocolCloseAndFail(conn, 1002, "unexpected continuation frame")
                        return
                    }
                    conn.fragOut.write(payload)
                    if (fin) {
                        val startOp = conn.fragOpcode
                        conn.fragOpcode = -1
                        val full = conn.fragOut.toByteArray()
                        conn.fragOut = ByteArrayOutputStream()
                        if (startOp == OP_TEXT && !validWsText(full)) {
                            protocolCloseAndFail(conn, 1007, "invalid UTF-8 in fragmented WebSocket text frame")
                            return
                        }
                        if (!conn.closing) {
                            val kind = if (startOp == OP_TEXT) WS_TEXT else WS_BINARY
                            conn.inbox.add(kind, full)
                        }
                    }
                }
                else -> {
                    protocolCloseAndFail(conn, 1002, "unsupported WebSocket opcode $opcode")
                    return
                }
            }
        }
        conn.inbox.flush(poolCtx, conn.id, onEvent)
        // Shrink oversized receive buffer once completely drained.
        if (conn.recvStart == conn.recvEnd && conn.recvBuf.size > 256 * 1024) {
            conn.recvBuf = ByteArray(16 * 1024)
            conn.recvStart = 0
            conn.recvEnd = 0
        }
    }

    private fun maybeFinishAfterDrain(conn: Conn) {
        if (conn.terminated) return
        val writesDrained = conn.appWrites.isEmpty() && conn.rawWrites.isEmpty()
        if (conn.peerClosed) {
            // Peer sent Close: wait only for our echoed Close frame to finish writing.
            if (writesDrained) {
                terminateClosed(conn, conn.peerCloseCode, conn.peerCloseReason, clean = true)
            }
            return
        }
        if (conn.peerEof) {
            // Deliver all buffered frames in recvBuf BEFORE concluding unclean EOF!
            val bufferedLeft = conn.recvEnd - conn.recvStart
            if (bufferedLeft == 0 ||
                (conn.inbox.canRead && !canParseCompleteWsFrame(conn.recvBuf, conn.recvStart, conn.recvEnd))
            ) {
                terminateClosed(conn, 1006, "connection closed unexpectedly", clean = false)
            } else if (conn.closing) {
                terminateClosed(conn, 1006, "peer closed without Close frame", clean = false)
            }
        }
    }

    private fun updateInterestOps(conn: Conn) {
        val key = conn.key ?: return
        if (conn.terminated || !key.isValid) return
        if (conn.tlsTaskRunning) {
            key.interestOps(0)
            return
        }
        var ops = 0
        if (conn.tcpConnected) {
            val needWrite = conn.rawWrites.isNotEmpty() || conn.appWrites.isNotEmpty()
            if (needWrite) ops = ops or SelectionKey.OP_WRITE
            // Keep OP_READ enabled during handshake, when closing (for peer Close), or when credits > 0.
            val wantRead = !conn.peerEof &&
                (!conn.proxyTunnelReady || !conn.tlsHandshaked || !conn.wsOpened || conn.closing || conn.inbox.canRead)
            if (wantRead) ops = ops or SelectionKey.OP_READ
        }
        key.interestOps(ops)
    }

    private fun terminateClosed(conn: Conn, code: Int, reason: String, clean: Boolean) {
        if (conn.terminated) return
        conn.inbox.flush(poolCtx, conn.id, onEvent)
        conn.terminated = true
        conns.remove(conn.id)
        closeAllChannelsQuietly(conn)
        emitClosed(conn.id, code, reason, clean)
    }

    private fun failConn(conn: Conn, errKind: Int, httpStatus: Int, message: String, headers: ByteArray?) {
        if (conn.terminated) return
        conn.inbox.flush(poolCtx, conn.id, onEvent)
        conn.terminated = true
        conns.remove(conn.id)
        closeAllChannelsQuietly(conn)
        emitFailed(conn.id, errKind, httpStatus, message, headers)
    }

    private fun closeAllChannelsQuietly(conn: Conn) {
        for (att in conn.activeAttempts) {
            try { att.key.cancel() } catch (_: Throwable) {}
            try { att.channel.close() } catch (_: Throwable) {}
        }
        conn.activeAttempts.clear()
        try { conn.key?.cancel() } catch (_: Throwable) {}
        try { conn.channel?.close() } catch (_: Throwable) {}
        conn.key = null
        conn.channel = null
    }

    private fun emitSent(id: Long, seq: Long, ok: Boolean, reason: String) {
        onEvent(poolCtx, id, EV_SENT, seq, if (ok) 1 else 0, reason.toByteArray(StandardCharsets.UTF_8), null)
    }

    private fun emitClosed(id: Long, code: Int, reason: String, clean: Boolean) {
        onEvent(
            poolCtx,
            id,
            EV_CLOSED,
            if (clean) 1L else 0L,
            code,
            reason.toByteArray(StandardCharsets.UTF_8),
            null,
        )
    }

    private fun emitFailed(id: Long, errKind: Int, httpStatus: Int, message: String, headers: ByteArray?) {
        onEvent(
            poolCtx,
            id,
            EV_FAILED,
            errKind.toLong(),
            httpStatus,
            message.toByteArray(StandardCharsets.UTF_8),
            headers,
        )
    }
}

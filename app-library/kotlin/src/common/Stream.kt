// Contract streams (`Stream<T>` latest-value and `EveryStream<T>` every-value/backpressured)
// usable from any thread, with zero-copy `Table<R>` and `Bytes` wire handles (LLP 1279 step 5c).
// Shared unchanged between JVM/Android and WebAssembly.
package exact.app

/** Default bounded capacity for [EveryStream] (every-value / lossless) streams. */
const val DEFAULT_EVERY_STREAM_CAPACITY: Int = 64

/** Immutable byte buffer handed to Exact as a zero-copy native view (`EXACT_STREAM_EMIT_VIEW`). */
class Bytes private constructor(internal val internalBytes: ByteArray, @Suppress("UNUSED_PARAMETER") owned: Boolean) {
    constructor(bytes: ByteArray) : this(bytes.copyOf(), true)
    constructor(text: String) : this(text.encodeToByteArray(), true)

    val size: Int get() = internalBytes.size
    val isEmpty: Boolean get() = internalBytes.isEmpty()

    fun toByteArray(): ByteArray = internalBytes.copyOf()
    fun decodeToString(): String = internalBytes.decodeToString()
    fun intoStreamWire(): StreamSampleWire = StreamSampleWire.OwnedView(internalBytes, isBytes = true)

    override fun equals(other: Any?): Boolean =
        other is Bytes && internalBytes.contentEquals(other.internalBytes)

    override fun hashCode(): Int = internalBytes.contentHashCode()
}

/** Wire encoding of one sample pushed into a Contract stream. */
sealed class StreamSampleWire {
    class ValueSample(val value: Value) : StreamSampleWire()
    class OwnedView(val bytes: ByteArray, val isBytes: Boolean) : StreamSampleWire()
    class ExactHandle internal constructor(internal val hold: PlatformAutoHold, val isBytes: Boolean) : StreamSampleWire()
}

/** Result of a non-blocking [Stream.trySend] or [EveryStream.trySend]. */
enum class StreamTrySendResult {
    SENT,
    FULL,
    CLOSED,
}

internal interface AnyStreamSource {
    fun drain(emit: (StreamSampleWire) -> Unit): Boolean
    fun grantDemand(credits: Int)
    fun closeFromHost()
}

internal class LatestChannel<T>(
    private val callId: Long,
    private val shared: SharedState,
    private val encode: (T) -> StreamSampleWire,
) : AnyStreamSource {
    private val lock = PlatformLock()
    private var pending: T? = null
    private var hasPending = false
    private var notified = false
    private var closedByHost = false
    private var closedBySender = false

    val isClosed: Boolean
        get() = lock.withLock { closedByHost || closedBySender }

    fun trySend(value: T): StreamTrySendResult {
        var shouldWake = false
        val res = lock.withLock {
            if (closedByHost || closedBySender) {
                StreamTrySendResult.CLOSED
            } else {
                pending = value
                hasPending = true
                if (!notified) {
                    notified = true
                    shouldWake = true
                }
                StreamTrySendResult.SENT
            }
        }
        if (shouldWake) shared.wakeStream(callId)
        return res
    }

    fun closeFromSender() {
        var shouldWake = false
        lock.withLock {
            if (!closedBySender) {
                closedBySender = true
                if (!closedByHost && !notified) {
                    notified = true
                    shouldWake = true
                }
            }
        }
        if (shouldWake) shared.wakeStream(callId)
    }

    override fun closeFromHost() {
        lock.withLock {
            closedByHost = true
            pending = null
            hasPending = false
        }
    }

    override fun grantDemand(credits: Int) {}

    override fun drain(emit: (StreamSampleWire) -> Unit): Boolean {
        var item: T? = null
        var hasItem = false
        var ended = false
        lock.withLock {
            notified = false
            if (closedByHost) return false
            if (hasPending) {
                item = pending
                pending = null
                hasPending = false
                hasItem = true
            }
            if (closedBySender) ended = true
        }
        if (hasItem) {
            @Suppress("UNCHECKED_CAST")
            emit(encode(item as T))
        }
        return ended
    }
}

internal class EveryChannel<T>(
    private val callId: Long,
    private val shared: SharedState,
    private val capacity: Int,
    private val recent: Boolean,
    private val encode: (T) -> StreamSampleWire,
) : AnyStreamSource {
    private val sync = PlatformConditionLock()
    private val queue = ArrayDeque<T>()
    private var credits: Int = capacity
    private var notified = false
    private var closedByHost = false
    private var closedBySender = false
    private var nextWaiterId: Long = 0L
    private val asyncWaiters = LinkedHashMap<Long, Waiter<Unit>>()

    val isClosed: Boolean
        get() = sync.withLock { closedByHost || closedBySender }

    fun trySend(value: T): StreamTrySendResult {
        var shouldWake = false
        val res = sync.withLock {
            if (closedByHost || closedBySender) {
                StreamTrySendResult.CLOSED
            } else if (!recent && (queue.size >= capacity || credits <= 0)) {
                StreamTrySendResult.FULL
            } else {
                // A replaceable sample spends its credit only at delivery.
                if (queue.size == capacity) queue.removeFirst()
                queue.addLast(value)
                if (!recent) credits--
                if (!notified && (!recent || credits > 0)) {
                    notified = true
                    shouldWake = true
                }
                StreamTrySendResult.SENT
            }
        }
        if (shouldWake) shared.wakeStream(callId)
        return res
    }

    private fun sendRecent(value: T) {
        if (trySend(value) == StreamTrySendResult.CLOSED) {
            throw ExactError.code("E_CLOSED", "the stream closed")
        }
    }

    suspend fun sendAsync(rt: Runtime, callId: Long, value: T) {
        if (recent) return sendRecent(value)
        while (true) {
            var shouldWake = false
            var waiter: Waiter<Unit>? = null
            var waiterId = 0L
            var closed = false
            sync.withLock {
                if (closedByHost || closedBySender) {
                    closed = true
                } else if (queue.size < capacity && credits > 0) {
                    queue.addLast(value)
                    credits--
                    if (!notified) {
                        notified = true
                        shouldWake = true
                    }
                } else {
                    val w = Waiter<Unit>()
                    val id = ++nextWaiterId
                    asyncWaiters[id] = w
                    waiter = w
                    waiterId = id
                }
            }
            if (closed) throw ExactError.code("E_CLOSED", "the stream closed")
            if (shouldWake) {
                shared.wakeStream(this.callId)
                return
            }
            val w = waiter ?: return
            try {
                rt.awaitWaiter(callId, w) {
                    sync.withLock { asyncWaiters.remove(waiterId) }
                }
            } finally {
                sync.withLock { asyncWaiters.remove(waiterId) }
            }
        }
    }

    fun sendBlocking(value: T) {
        if (recent) return sendRecent(value)
        if (shared.isOnTurnThread()) {
            throw ExactError.code(
                "E_WOULD_DEADLOCK",
                "sendBlocking cannot be called on Exact's turn thread; use suspend send() or call sendBlocking() from a background thread",
            )
        }
        var shouldWake = false
        sync.withLock {
            while (!closedByHost && !closedBySender && (queue.size >= capacity || credits <= 0)) {
                sync.awaitUninterruptibly()
            }
            if (closedByHost || closedBySender) {
                throw ExactError.code("E_CLOSED", "the stream closed")
            }
            queue.addLast(value)
            credits--
            if (!notified) {
                notified = true
                shouldWake = true
            }
        }
        if (shouldWake) shared.wakeStream(callId)
    }

    fun closeFromSender() {
        var shouldWake = false
        var toWake: List<Waiter<Unit>> = emptyList()
        sync.withLock {
            if (!closedBySender) {
                closedBySender = true
                if (!closedByHost && !notified) {
                    notified = true
                    shouldWake = true
                }
                toWake = asyncWaiters.values.toList()
                asyncWaiters.clear()
                sync.signalAll()
            }
        }
        val err = Result.failure<Unit>(ExactError.code("E_CLOSED", "the stream closed"))
        for (w in toWake) w.resolve(err)
        if (shouldWake) shared.wakeStream(callId)
    }

    override fun closeFromHost() {
        var toWake: List<Waiter<Unit>> = emptyList()
        sync.withLock {
            closedByHost = true
            queue.clear()
            toWake = asyncWaiters.values.toList()
            asyncWaiters.clear()
            sync.signalAll()
        }
        val err = Result.failure<Unit>(ExactError.code("E_CLOSED", "the stream closed"))
        for (w in toWake) w.resolve(err)
    }

    override fun grantDemand(credits: Int) {
        if (credits <= 0) return
        var shouldWake = false
        var toWake: List<Waiter<Unit>> = emptyList()
        sync.withLock {
            if (closedByHost || (closedBySender && queue.isEmpty())) return
            this.credits = (this.credits + credits).coerceAtMost(capacity)
            if (recent && !notified && queue.isNotEmpty()) {
                notified = true
                shouldWake = true
            } else if (this.credits > 0 && queue.size < capacity) {
                toWake = asyncWaiters.values.toList()
                asyncWaiters.clear()
                sync.signalAll()
            }
        }
        if (shouldWake) shared.wakeStream(callId)
        for (w in toWake) w.resolve(Result.success(Unit))
    }

    override fun drain(emit: (StreamSampleWire) -> Unit): Boolean {
        val batch = ArrayList<T>()
        var ended = false
        var toWake: List<Waiter<Unit>> = emptyList()
        sync.withLock {
            notified = false
            if (closedByHost) return false
            while (queue.isNotEmpty() && (!recent || credits > 0)) {
                batch.add(queue.removeFirst())
                if (recent) credits--
            }
            if (closedBySender) {
                ended = queue.isEmpty()
            } else if (credits > 0 && queue.size < capacity && asyncWaiters.isNotEmpty()) {
                toWake = asyncWaiters.values.toList()
                asyncWaiters.clear()
                sync.signalAll()
            }
        }
        for (item in batch) {
            emit(encode(item))
        }
        for (w in toWake) w.resolve(Result.success(Unit))
        return ended
    }
}

/**
 * Latest-value Contract stream sender. Safe to call [push] / [trySend] / [close] from any OS
 * thread or coroutine.
 *
 * When a stream source stores this handle to keep pushing after returning, call [keepOpen] (for
 * example `this.feed = out.keepOpen()`); otherwise Exact closes the stream cleanly when the
 * source method returns.
 */
class Stream<T> internal constructor(
    private val channel: LatestChannel<T>,
) : AutoCloseable {
    var isKeptOpen: Boolean = false
        private set

    val isClosed: Boolean get() = channel.isClosed

    /** Marks this stream as retained past the source method returning, returning `this` for chaining. */
    fun keepOpen(): Stream<T> {
        isKeptOpen = true
        return this
    }

    fun trySend(value: T): StreamTrySendResult = channel.trySend(value)

    fun push(value: T) {
        if (channel.trySend(value) == StreamTrySendResult.CLOSED) {
            throw ExactError.code("E_CLOSED", "the stream closed")
        }
    }

    suspend fun send(value: T) = push(value)

    fun sendBlocking(value: T) = push(value)

    override fun close() = channel.closeFromSender()

    companion object {
        /** Opens a latest-value stream for the active source call (called by generated `ExactEntry`). */
        suspend fun <T> openForCurrentCall(encode: (T) -> StreamSampleWire): Stream<T> {
            val ctx = currentCallContext()
            val rootId = ctx.runtime.rootCallIdOf(ctx.callId)
            val ch = LatestChannel(rootId, ctx.runtime.shared, encode)
            ctx.runtime.openStream(rootId, Abi.STREAM_LATEST, 0, ch)
            return Stream(ch)
        }
    }
}

/**
 * Every-value (lossless, backpressured) Contract stream sender. Safe to use from coroutines via
 * [send] and from background OS threads via [sendBlocking] or [trySend].
 *
 * Call [keepOpen] if you store this handle past the source method returning.
 */
class EveryStream<T> internal constructor(
    private val runtime: Runtime,
    private val channel: EveryChannel<T>,
) : AutoCloseable {
    var isKeptOpen: Boolean = false
        private set

    val isClosed: Boolean get() = channel.isClosed

    /** Marks this stream as retained past the source method returning, returning `this` for chaining. */
    fun keepOpen(): EveryStream<T> {
        isKeptOpen = true
        return this
    }

    fun trySend(value: T): StreamTrySendResult = channel.trySend(value)

    suspend fun send(value: T) {
        val ctx = currentCallContext()
        if (ctx.runtime !== runtime) {
            throw ExactError.code("E_CONTEXT", "stream belongs to another library")
        }
        channel.sendAsync(runtime, ctx.callId, value)
    }

    fun sendBlocking(value: T) = channel.sendBlocking(value)

    override fun close() = channel.closeFromSender()

    companion object {
        /** Opens an every-value stream for the active source call (called by generated `ExactEntry`). */
        suspend fun <T> openForCurrentCall(
            capacity: Int = DEFAULT_EVERY_STREAM_CAPACITY,
            recent: Boolean = false,
            encode: (T) -> StreamSampleWire,
        ): EveryStream<T> {
            val ctx = currentCallContext()
            val rootId = ctx.runtime.rootCallIdOf(ctx.callId)
            val cap = capacity.coerceAtLeast(1)
            val ch = EveryChannel(rootId, ctx.runtime.shared, cap, recent, encode)
            ctx.runtime.openStream(rootId, Abi.STREAM_EVERY, cap, ch)
            return EveryStream(ctx.runtime, ch)
        }
    }
}

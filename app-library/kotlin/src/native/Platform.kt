// Native (Kotlin/Native) runtime backing for `exact.app` on macOS, iOS, watchOS, Linux, and
// Windows (LLP 1279 D1, D4, D6).
//
// Shares all 17 files in `app-library/kotlin/src/common/` unchanged. Reads Exact's IBSL slabs and
// event batches in place via `CPointer<ByteVar>` with zero copies, and delegates OS synchronization
// and C ABI buffering to `app-library/kotlin/shim/exact_kotlin_native.c` through an immutable C
// function table so this file stays portable across Apple, Linux, and Windows.
@file:OptIn(
    kotlin.experimental.ExperimentalNativeApi::class,
    kotlinx.cinterop.ExperimentalForeignApi::class,
    kotlin.native.concurrent.ObsoleteWorkersApi::class,
    kotlin.ExperimentalStdlibApi::class,
    kotlin.concurrent.atomics.ExperimentalAtomicApi::class,
)

package exact.app

import kotlinx.cinterop.*
import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.concurrent.atomics.AtomicReference
import kotlin.coroutines.coroutineContext
import kotlin.native.concurrent.ThreadLocal
import kotlin.native.concurrent.TransferMode
import kotlin.native.concurrent.Worker
import kotlin.native.ref.Cleaner
import kotlin.native.ref.WeakReference
import kotlin.native.ref.createCleaner

/** Immutable C callback table installed once from `exact_kotlin_native.c`. */
internal class NativeOsOps(table: CPointer<COpaquePointerVar>) {
    val wake: CPointer<CFunction<(COpaquePointer?, COpaquePointer?, Long) -> Unit>> =
        table[0]!!.reinterpret()
    val closeFd: CPointer<CFunction<(Int) -> Unit>> = table[1]!!.reinterpret()
    val wallTimeMs: CPointer<CFunction<() -> Long>> = table[2]!!.reinterpret()
    val mutexNew: CPointer<CFunction<() -> COpaquePointer?>> = table[3]!!.reinterpret()
    val mutexFree: CPointer<CFunction<(COpaquePointer?) -> Unit>> = table[4]!!.reinterpret()
    val mutexLock: CPointer<CFunction<(COpaquePointer?) -> Unit>> = table[5]!!.reinterpret()
    val mutexUnlock: CPointer<CFunction<(COpaquePointer?) -> Unit>> = table[6]!!.reinterpret()
    val condNew: CPointer<CFunction<() -> COpaquePointer?>> = table[7]!!.reinterpret()
    val condFree: CPointer<CFunction<(COpaquePointer?) -> Unit>> = table[8]!!.reinterpret()
    val condWait: CPointer<CFunction<(COpaquePointer?, COpaquePointer?) -> Unit>> =
        table[9]!!.reinterpret()
    val condSignalAll: CPointer<CFunction<(COpaquePointer?) -> Unit>> = table[10]!!.reinterpret()
    val currentThreadId: CPointer<CFunction<() -> Long>> = table[11]!!.reinterpret()
    val threadYield: CPointer<CFunction<() -> Unit>> = table[12]!!.reinterpret()
    val allocSlab: CPointer<CFunction<(CPointer<ByteVar>?, Long) -> Long>> = table[13]!!.reinterpret()
    val retainSlab: CPointer<CFunction<(Long) -> Unit>> = table[14]!!.reinterpret()
    val dropSlab: CPointer<CFunction<(Long) -> Unit>> = table[15]!!.reinterpret()
    val slabData: CPointer<CFunction<(Long) -> CPointer<ByteVar>?>> = table[16]!!.reinterpret()
    val turnBeginWork: CPointer<CFunction<(COpaquePointer?, CPointer<ByteVar>?, Long, Int) -> Int>> =
        table[17]!!.reinterpret()
    val turnSetView: CPointer<CFunction<(COpaquePointer?, Int, CPointer<ByteVar>?, Long, Int, Long) -> Int>> =
        table[18]!!.reinterpret()
    val setExports: CPointer<CFunction<(COpaquePointer?, CPointer<ByteVar>?, Long) -> Int>> =
        table[19]!!.reinterpret()
}

private val installedOps = AtomicReference<NativeOsOps?>(null)

internal fun nativeOps(): NativeOsOps =
    installedOps.load() ?: error("exact_kn_init_ops was not called before using exact.app")

fun exactKnInitOps(opsPtr: COpaquePointer?) {
    if (opsPtr == null || installedOps.load() != null) return
    val ops = NativeOsOps(opsPtr.reinterpret())
    val _ = installedOps.compareAndSet(null, ops)
}

internal class NativeRawHandles(
    val iosWindowScene: COpaquePointer?,
    val iosWindow: COpaquePointer?,
    val iosViewController: COpaquePointer?,
    val macosWindow: COpaquePointer?,
    val windowsHwnd: COpaquePointer?,
    val linuxGtkWindow: COpaquePointer?,
)

/**
 * Borrowed host handles lent strictly for the synchronous duration of [Platform.mainThread].
 * Do not retain or copy out any handle past the closure returning.
 */
class PlatformHandles internal constructor(
    val kind: PlatformKind,
    val rawIOSWindowScene: COpaquePointer?,
    val rawIOSWindow: COpaquePointer?,
    val rawIOSViewController: COpaquePointer?,
    val rawMacOSWindow: COpaquePointer?,
    val rawWindowsHWND: COpaquePointer?,
    val rawLinuxGtkWindow: COpaquePointer?,
)

/** Runs native platform closures on the host's main/UI thread (LLP 1279 step 5c). */
object Platform {
    suspend fun <R> mainThread(body: (PlatformHandles) -> R): R {
        val ctx = coroutineContext[CallContext]
            ?: throw ExactError("E_THREAD", "Platform.mainThread must run inside a source call")
        val resultRef = AtomicReference<Result<R>?>(null)
        val cancelled = AtomicBoolean(false)
        try {
            ctx.runtime.services.platformMain(
                callId = ctx.callId,
                onCancel = { cancelled.store(true) },
            ) { kindCode, rawObj, _, _ ->
                if (!cancelled.compareAndSet(false, true)) return@platformMain
                val raw = rawObj as? NativeRawHandles
                val handles = PlatformHandles(
                    kind = PlatformKind.fromWire(kindCode),
                    rawIOSWindowScene = raw?.iosWindowScene,
                    rawIOSWindow = raw?.iosWindow,
                    rawIOSViewController = raw?.iosViewController,
                    rawMacOSWindow = raw?.macosWindow,
                    rawWindowsHWND = raw?.windowsHwnd,
                    rawLinuxGtkWindow = raw?.linuxGtkWindow,
                )
                val outcome = try {
                    Result.success(body(handles))
                } catch (t: Throwable) {
                    Result.failure(
                        when (t) {
                            is ExactError -> t
                            else -> ExactError("E_PANIC", t.message ?: "mainThread closure threw")
                        }
                    )
                }
                resultRef.store(outcome)
            }
        } finally {
            cancelled.store(true)
        }
        val outcome = resultRef.load()
            ?: throw ExactError("E_CANCELLED", "mainThread closure did not complete")
        return outcome.getOrThrow()
    }
}

/** Zero-copy little-endian view directly over Exact's C memory buffer. */
class RawBytes internal constructor(
    private val base: CPointer<ByteVar>?,
    private val offset: Int,
    val byteLength: Int,
) {
    private fun bytesAt(at: Int, size: Int): CPointer<ByteVar> {
        if (base == null || at < 0 || at > byteLength - size) {
            throw IndexOutOfBoundsException("$size bytes at $at of $byteLength")
        }
        return base
    }

    fun getByte(at: Int): Byte {
        val p = bytesAt(at, 1)
        return p[offset + at]
    }

    fun getIntLE(at: Int): Int {
        val p = bytesAt(at, 4)
        val i = offset + at
        return (p[i].toInt() and 0xff) or
            ((p[i + 1].toInt() and 0xff) shl 8) or
            ((p[i + 2].toInt() and 0xff) shl 16) or
            ((p[i + 3].toInt() and 0xff) shl 24)
    }

    fun getDoubleLE(at: Int): Double {
        val p = bytesAt(at, 8)
        val i = offset + at
        val lo = (p[i].toLong() and 0xffL) or
            ((p[i + 1].toLong() and 0xffL) shl 8) or
            ((p[i + 2].toLong() and 0xffL) shl 16) or
            ((p[i + 3].toLong() and 0xffL) shl 24)
        val hi = (p[i + 4].toLong() and 0xffL) or
            ((p[i + 5].toLong() and 0xffL) shl 8) or
            ((p[i + 6].toLong() and 0xffL) shl 16) or
            ((p[i + 7].toLong() and 0xffL) shl 24)
        return Double.fromBits(lo or (hi shl 32))
    }

    fun toByteArray(): ByteArray {
        if (byteLength == 0 || base == null) return ByteArray(0)
        return readPtrBytes(base, offset, byteLength)
    }
}

private fun readPtrBytes(ptr: CPointer<ByteVar>, offset: Int, length: Int): ByteArray {
    if (length <= 0) return ByteArray(0)
    val out = ByteArray(length)
    for (i in 0 until length) {
        out[i] = ptr[offset + i]
    }
    return out
}

@ThreadLocal
private var currentAfterFailureTls: Boolean = false

internal fun currentAfterFailureFlag(): Boolean = currentAfterFailureTls

internal fun pushAfterFailureFlag(value: Boolean): Boolean {
    val prev = currentAfterFailureTls
    currentAfterFailureTls = value
    return prev
}

internal fun popAfterFailureFlag(previous: Boolean) {
    currentAfterFailureTls = previous
}

internal fun discoverCoroutinesBridge(): CoroutinesBridge? = null

internal fun platformCloseFd(fd: Int) {
    if (fd >= 0) nativeOps().closeFd.invoke(fd)
}

internal fun platformWallTimeMs(): Long = nativeOps().wallTimeMs.invoke()

internal fun platformReachabilityFence(ref: Any?) {
    @Suppress("UNUSED_EXPRESSION")
    ref
}

/**
 * Unified little-endian IBSL v1 byte reader over either a zero-copy native [CPointer] or an
 * owned [ByteArray].
 */
class SlabAccess private constructor(
    private val ptr: CPointer<ByteVar>?,
    private val array: ByteArray?,
    val byteLength: Int,
) {
    fun getByte(offset: Int): Byte = ptr?.get(offset) ?: array!![offset]

    fun getIntLE(offset: Int): Int {
        val p = ptr
        if (p != null) {
            return (p[offset].toInt() and 0xff) or
                ((p[offset + 1].toInt() and 0xff) shl 8) or
                ((p[offset + 2].toInt() and 0xff) shl 16) or
                ((p[offset + 3].toInt() and 0xff) shl 24)
        }
        val b = array!!
        return (b[offset].toInt() and 0xff) or
            ((b[offset + 1].toInt() and 0xff) shl 8) or
            ((b[offset + 2].toInt() and 0xff) shl 16) or
            ((b[offset + 3].toInt() and 0xff) shl 24)
    }

    fun getLongLE(offset: Int): Long {
        val p = ptr
        if (p != null) {
            val lo = (p[offset].toLong() and 0xffL) or
                ((p[offset + 1].toLong() and 0xffL) shl 8) or
                ((p[offset + 2].toLong() and 0xffL) shl 16) or
                ((p[offset + 3].toLong() and 0xffL) shl 24)
            val hi = (p[offset + 4].toLong() and 0xffL) or
                ((p[offset + 5].toLong() and 0xffL) shl 8) or
                ((p[offset + 6].toLong() and 0xffL) shl 16) or
                ((p[offset + 7].toLong() and 0xffL) shl 24)
            return lo or (hi shl 32)
        }
        val b = array!!
        val lo = (b[offset].toLong() and 0xffL) or
            ((b[offset + 1].toLong() and 0xffL) shl 8) or
            ((b[offset + 2].toLong() and 0xffL) shl 16) or
            ((b[offset + 3].toLong() and 0xffL) shl 24)
        val hi = (b[offset + 4].toLong() and 0xffL) or
            ((b[offset + 5].toLong() and 0xffL) shl 8) or
            ((b[offset + 6].toLong() and 0xffL) shl 16) or
            ((b[offset + 7].toLong() and 0xffL) shl 24)
        return lo or (hi shl 32)
    }

    fun getDoubleLE(offset: Int): Double = Double.fromBits(getLongLE(offset))

    fun readUtf8(offset: Int, length: Int): String {
        if (length <= 0) return ""
        val p = ptr
        if (p != null) {
            val tmp = readPtrBytes(p, offset, length)
            return tmp.decodeToString(0, length)
        }
        return array!!.decodeToString(offset, offset + length)
    }

    internal fun copyRangeCheckingAscii(
        srcOffset: Int,
        length: Int,
        dst: ByteArray,
        dstOffset: Int,
    ): Boolean {
        val p = ptr
        var orBits = 0
        if (p != null) {
            for (i in 0 until length) {
                val b = p[srcOffset + i]
                dst[dstOffset + i] = b
                orBits = orBits or b.toInt()
            }
            return (orBits and 0x80) == 0
        }
        val a = array!!
        a.copyInto(dst, destinationOffset = dstOffset, startIndex = srcOffset, endIndex = srcOffset + length)
        for (i in 0 until length) {
            orBits = orBits or dst[dstOffset + i].toInt()
        }
        return (orBits and 0x80) == 0
    }

    fun copyAllBytes(): ByteArray {
        val a = array
        if (a != null) return a.copyOf(byteLength)
        val p = ptr ?: return ByteArray(0)
        return readPtrBytes(p, 0, byteLength)
    }

    companion object {
        fun fromBytes(bytes: ByteArray): SlabAccess = SlabAccess(null, bytes, bytes.size)

        fun fromPointer(ptr: CPointer<ByteVar>?, length: Int): SlabAccess =
            if (ptr == null || length <= 0) SlabAccess(null, ByteArray(0), 0) else SlabAccess(ptr, null, length)
    }
}

internal class AutoHoldCleanup(
    val shared: SharedState?,
    val handle: Long,
    val isNativeSlab: Boolean,
    val released: AtomicBoolean = AtomicBoolean(false),
) {
    var weakRef: WeakReference<PlatformAutoHold>? = null

    fun run() {
        if (!released.compareAndSet(false, true)) return
        if (isNativeSlab) {
            nativeOps().dropSlab.invoke(handle)
        } else {
            shared?.releaseAutoHold(handle, weakRef)
        }
    }
}

internal class PlatformAutoHold private constructor(
    private val shared: SharedState?,
    val handle: Long,
    private val isDirectScope: Boolean,
    private val cleanup: AutoHoldCleanup?,
) {
    private val invalidated = AtomicBoolean(shared?.autoInvalidated?.load() ?: false)

    @Suppress("unused")
    private val cleaner: Cleaner? = cleanup?.let { st -> createCleaner(st) { it.run() } }

    internal constructor(shared: SharedState, handle: Long, cleanup: AutoHoldCleanup) :
        this(shared, handle, isDirectScope = false, cleanup = cleanup)

    fun markInvalidated() {
        invalidated.store(true)
    }

    fun checkValid() {
        if (invalidated.load()) {
            if (isDirectScope) {
                throw IllegalStateException(
                    "these rows were only valid during the direct call; copy with toList() or toOwned()"
                )
            }
            throw IllegalStateException("this table was released or its library closed")
        }
    }

    fun release() {
        if (!invalidated.compareAndSet(false, true)) return
        if (isDirectScope) return
        cleanup?.run()
    }

    fun passthroughValue(): Value? {
        checkValid()
        if (shared == null) return null
        return Value.AutoHeldTable(this)
    }

    companion object {
        internal fun forDirect(): PlatformAutoHold =
            PlatformAutoHold(null, 0L, isDirectScope = true, cleanup = null)

        internal fun forNativeSlab(handle: Long): PlatformAutoHold? {
            if (handle == 0L) return null
            nativeOps().retainSlab.invoke(handle)
            val cleanup = AutoHoldCleanup(shared = null, handle = handle, isNativeSlab = true)
            return PlatformAutoHold(null, handle, isDirectScope = false, cleanup = cleanup)
        }
    }
}

internal fun <R : Any> openTypedTableFromRaw(schema: RowSchema<R>, raw: RawTable): Table<R> {
    raw.validateTurn()
    val access = SlabAccess.fromPointer(raw.raw.ptr, raw.raw.length)
    val header = SlabHeader.open(access, schema.schemaId, schema.rowStride, schema.hasNullMask)
        ?: throw ExactError.code("E_TABLE", "table schema or framing does not match ${schema.contractName}")
    val hold = raw.runtime.shared.acquireAutoHold(raw.handle)
    return Table(schema, access, header, null, 0L, hold)
}

internal object PlatformLimits {
    const val enforceWasmByteLimit: Boolean = false
    const val maxBatchBytes: Int = Int.MAX_VALUE
    const val maxRecordsPerBatch: Int = 4_096
    const val maxKeepsPerTurn: Int = Int.MAX_VALUE
}

internal class PlatformLock {
    private val ops = nativeOps()
    internal val raw: COpaquePointer = ops.mutexNew.invoke()
        ?: error("failed to allocate native mutex")

    @Suppress("unused")
    private val cleaner: Cleaner = createCleaner(Pair(ops, raw)) { (o, m) ->
        o.mutexFree.invoke(m)
    }

    inline fun <T> withLock(block: () -> T): T {
        ops.mutexLock.invoke(raw)
        try {
            return block()
        } finally {
            ops.mutexUnlock.invoke(raw)
        }
    }
}

internal class PlatformConditionLock {
    private val ops = nativeOps()
    private val mutex: COpaquePointer = ops.mutexNew.invoke()
        ?: error("failed to allocate native mutex")
    private val cond: COpaquePointer = ops.condNew.invoke()
        ?: error("failed to allocate native condition variable")

    @Suppress("unused")
    private val cleaner: Cleaner = createCleaner(Triple(ops, cond, mutex)) { (o, c, m) ->
        o.condFree.invoke(c)
        o.mutexFree.invoke(m)
    }

    inline fun <T> withLock(block: () -> T): T {
        ops.mutexLock.invoke(mutex)
        try {
            return block()
        } finally {
            ops.mutexUnlock.invoke(mutex)
        }
    }

    fun awaitUninterruptibly() {
        ops.condWait.invoke(cond, mutex)
    }

    fun signalAll() {
        ops.condSignalAll.invoke(cond)
    }
}

internal class PlatformView(
    internal val ptr: CPointer<ByteVar>?,
    internal val length: Int,
) {
    fun <T> readRange(handle: Long, start: Int, end: Int, block: (RawBytes) -> T): T {
        val len = end - start
        val view = if (len == 0 || ptr == null) {
            RawBytes(null, 0, 0)
        } else {
            RawBytes(ptr, start, len)
        }
        return block(view)
    }

    fun copyAll(handle: Long, length: Int): ByteArray? {
        if (length == 0) return ByteArray(0)
        val p = ptr ?: return null
        if (this.length < length) return null
        return readPtrBytes(p, 0, length)
    }
}

/** Wakes Exact from any thread. Safe to call after the library closes; Exact ignores old openings. */
class Waker internal constructor(
    private val wakeFn: COpaquePointer?,
    private val hostCtx: COpaquePointer?,
    private val opening: Long,
) {
    fun wake() {
        nativeOps().wake.invoke(wakeFn, hostCtx, opening)
    }
}

/** Returns a [Waker] for the active open library, callable from any thread. */
suspend fun waker(): Waker {
    val shared = currentCallContext().runtime.shared
    return Waker(shared.wakeFn, shared.hostCtx, shared.opening)
}

/**
 * Runs [work] on a per-opening worker off Exact's turn thread and returns its result on the turn
 * thread. Every active worker is joined by [OpenSession.close] (P12).
 */
suspend fun <T> blocking(work: () -> T): T {
    val ctx = currentCallContext()
    ctx.runtime.checkNotCancelled(ctx.callId)
    val waiter = Waiter<T>()
    ctx.runtime.shared.submitWorker("exact-kotlin-blocking") {
        val outcome = try {
            Result.success(work())
        } catch (t: Throwable) {
            Result.failure(
                when (t) {
                    is ExactError -> t
                    else -> ExactError("E_PANIC", t.message ?: "blocking work threw")
                }
            )
        }
        waiter.resolve(outcome)
    }
    return ctx.runtime.awaitWaiter(ctx.callId, waiter)
}

/** Runs [work] on a background worker tracked by this open library and joined on close (P12). */
suspend fun <T> thread(work: () -> T): T {
    val ctx = currentCallContext()
    ctx.runtime.checkNotCancelled(ctx.callId)
    val waiter = Waiter<T>()
    ctx.runtime.shared.submitWorker("exact-kotlin-worker") {
        val outcome = try {
            Result.success(work())
        } catch (t: Throwable) {
            Result.failure(
                when (t) {
                    is ExactError -> t
                    else -> ExactError("E_PANIC", t.message ?: "worker thread threw")
                }
            )
        }
        waiter.resolve(outcome)
    }
    return ctx.runtime.awaitWaiter(ctx.callId, waiter)
}

/** Cross-thread state belonging to one open library (zero process-wide mutable state, P12). */
internal class SharedState(
    val wakeFn: COpaquePointer?,
    val hostCtx: COpaquePointer?,
    val opening: Long,
) {
    private val ops = nativeOps()
    private val sync = PlatformConditionLock()
    private val queue = ArrayList<() -> Unit>()
    private var turning = false
    private var closing = false
    private var closed = false
    private var turnThreadId = 0L
    private val held = HashMap<Long, Int>()
    private val free = ArrayList<Long>()
    private val activeWorkers = ArrayList<Worker>()
    private val finishedWorkers = ArrayList<Worker>()
    private val cancelledTimers = ArrayList<Long>()
    private val endedLifeTasks = ArrayList<Long>()
    private val closedPickedLeases = ArrayList<Long>()
    private val stoppedWatches = ArrayList<Long>()
    private val unsubscribedLifeSubs = ArrayList<Long>()
    private val cancelledHttp = ArrayList<Long>()
    private val httpBodyEofs = ArrayList<UploadChannelState>()
    private val closedSockets = ArrayList<Long>()
    private val unsubscribedTransfers = ArrayList<Long>()
    private val unsubscribedPackages = ArrayList<Long>()
    private val readyStreams = LinkedHashSet<Long>()
    private var refreshAllFlag = false
    private val refreshNames = ArrayList<String>()

    private class AutoHoldEntry(
        var count: Int,
        var keptSent: Boolean,
        var pendingKeep: Boolean,
    )

    private val autoHeld = HashMap<Long, AutoHoldEntry>()
    private val pendingAutoKeeps = ArrayList<Long>()
    private val autoKeepAcks = HashMap<Long, Int>()
    private val autoWeakHolds = HashSet<WeakReference<PlatformAutoHold>>()
    internal val autoInvalidated = AtomicBoolean(false)
    private val hasQueuedFlag = AtomicBoolean(false)
    private val hasDeferredCleanupsFlag = AtomicBoolean(false)
    private val hasFreeFlag = AtomicBoolean(false)
    private val hasPendingAutoKeepsFlag = AtomicBoolean(false)

    fun wakeHost() {
        ops.wake.invoke(wakeFn, hostCtx, opening)
    }

    fun hasQueued(): Boolean = hasQueuedFlag.load()

    fun hasDeferredCleanups(): Boolean = hasDeferredCleanupsFlag.load()

    fun enqueue(task: () -> Unit) {
        val shouldWake = sync.withLock {
            if (closed) return
            queue.add(task)
            hasQueuedFlag.store(true)
            if (closing) sync.signalAll()
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun prependQueued(tasks: List<() -> Unit>) {
        if (tasks.isEmpty()) return
        sync.withLock {
            if (!closed) {
                queue.addAll(0, tasks)
                hasQueuedFlag.store(true)
            }
        }
    }

    fun beginTurn() {
        sync.withLock {
            turning = true
            turnThreadId = ops.currentThreadId.invoke()
        }
    }

    fun isOnTurnThread(): Boolean {
        val cur = ops.currentThreadId.invoke()
        return sync.withLock { (turning || closing) && turnThreadId == cur }
    }

    fun takeQueued(): List<() -> Unit> {
        if (!hasQueuedFlag.load()) return emptyList()
        return sync.withLock {
            if (queue.isEmpty()) {
                hasQueuedFlag.store(false)
                return emptyList()
            }
            val batch = ArrayList(queue)
            queue.clear()
            hasQueuedFlag.store(false)
            batch
        }
    }

    fun drainFree(limit: Int): List<Long> {
        if (limit <= 0 || !hasFreeFlag.load()) return emptyList()
        return sync.withLock {
            if (free.isEmpty()) {
                hasFreeFlag.store(false)
                return emptyList()
            }
            val take = minOf(free.size, limit)
            val result = ArrayList<Long>(take)
            for (i in 0 until take) result.add(free[i])
            free.subList(0, take).clear()
            hasFreeFlag.store(free.isNotEmpty())
            result
        }
    }

    private fun hasDeferredServiceWorkLocked(): Boolean =
        cancelledTimers.isNotEmpty() ||
            endedLifeTasks.isNotEmpty() ||
            closedPickedLeases.isNotEmpty() ||
            stoppedWatches.isNotEmpty() ||
            unsubscribedLifeSubs.isNotEmpty() ||
            cancelledHttp.isNotEmpty() ||
            httpBodyEofs.isNotEmpty() ||
            closedSockets.isNotEmpty() ||
            unsubscribedTransfers.isNotEmpty() ||
            unsubscribedPackages.isNotEmpty()

    fun endTurn(): Boolean = sync.withLock {
        turning = false
        turnThreadId = 0L
        queue.isNotEmpty() ||
            free.isNotEmpty() ||
            hasDeferredServiceWorkLocked() ||
            readyStreams.isNotEmpty() ||
            refreshAllFlag ||
            refreshNames.isNotEmpty()
    }

    fun scheduleTimerClear(timerId: Long) {
        if (timerId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            cancelledTimers.add(timerId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainCancelledTimers(): List<Long> = sync.withLock {
        if (cancelledTimers.isEmpty()) return emptyList()
        val out = ArrayList(cancelledTimers)
        cancelledTimers.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleLifeEndTask(taskId: Long) {
        if (taskId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            endedLifeTasks.add(taskId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainEndedLifeTasks(): List<Long> = sync.withLock {
        if (endedLifeTasks.isEmpty()) return emptyList()
        val out = ArrayList(endedLifeTasks)
        endedLifeTasks.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleClosePicked(leaseId: Long) {
        if (leaseId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            closedPickedLeases.add(leaseId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainClosedPickedLeases(): List<Long> = sync.withLock {
        if (closedPickedLeases.isEmpty()) return emptyList()
        val out = ArrayList(closedPickedLeases)
        closedPickedLeases.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleStopWatch(watchId: Long) {
        if (watchId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            stoppedWatches.add(watchId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainStoppedWatches(): List<Long> = sync.withLock {
        if (stoppedWatches.isEmpty()) return emptyList()
        val out = ArrayList(stoppedWatches)
        stoppedWatches.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleUnsubscribeLife(subId: Long) {
        if (subId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            unsubscribedLifeSubs.add(subId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainUnsubscribedLifeSubs(): List<Long> = sync.withLock {
        if (unsubscribedLifeSubs.isEmpty()) return emptyList()
        val out = ArrayList(unsubscribedLifeSubs)
        unsubscribedLifeSubs.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleHttpCancel(reqId: Long) {
        if (reqId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            cancelledHttp.add(reqId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainCancelledHttp(): List<Long> = sync.withLock {
        if (cancelledHttp.isEmpty()) return emptyList()
        val out = ArrayList(cancelledHttp)
        cancelledHttp.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleHttpBodyEof(state: UploadChannelState) {
        val shouldWake = sync.withLock {
            if (closed) return
            httpBodyEofs.add(state)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainHttpBodyEofs(): List<UploadChannelState> = sync.withLock {
        if (httpBodyEofs.isEmpty()) return emptyList()
        val out = ArrayList(httpBodyEofs)
        httpBodyEofs.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleWsClose(socketId: Long) {
        if (socketId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            closedSockets.add(socketId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainClosedSockets(): List<Long> = sync.withLock {
        if (closedSockets.isEmpty()) return emptyList()
        val out = ArrayList(closedSockets)
        closedSockets.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleUnsubscribeTransfer(subId: Long) {
        if (subId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            unsubscribedTransfers.add(subId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainUnsubscribedTransfers(): List<Long> = sync.withLock {
        if (unsubscribedTransfers.isEmpty()) return emptyList()
        val out = ArrayList(unsubscribedTransfers)
        unsubscribedTransfers.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun scheduleUnsubscribePackage(subId: Long) {
        if (subId == 0L) return
        val shouldWake = sync.withLock {
            if (closed) return
            unsubscribedPackages.add(subId)
            hasDeferredCleanupsFlag.store(true)
            !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainUnsubscribedPackages(): List<Long> = sync.withLock {
        if (unsubscribedPackages.isEmpty()) return emptyList()
        val out = ArrayList(unsubscribedPackages)
        unsubscribedPackages.clear()
        hasDeferredCleanupsFlag.store(hasDeferredServiceWorkLocked())
        out
    }

    fun wakeStream(callId: Long) {
        val shouldWake = sync.withLock {
            if (closed) return
            readyStreams.add(callId) && !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainReadyStreams(): List<Long> = sync.withLock {
        if (readyStreams.isEmpty()) return emptyList()
        val out = ArrayList(readyStreams)
        readyStreams.clear()
        out
    }

    fun pushRefreshAll() {
        val shouldWake = sync.withLock {
            if (closed) return
            val needed = !refreshAllFlag && refreshNames.isEmpty()
            refreshAllFlag = true
            refreshNames.clear()
            needed && !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun pushRefreshNames(names: Iterable<String>) {
        val shouldWake = sync.withLock {
            if (closed || refreshAllFlag) return
            val wasEmpty = refreshNames.isEmpty()
            for (name in names) {
                if (name.isNotEmpty() && !refreshNames.contains(name)) {
                    refreshNames.add(name)
                }
            }
            wasEmpty && refreshNames.isNotEmpty() && !turning && !closing
        }
        if (shouldWake) wakeHost()
    }

    fun drainRefreshes(): Pair<Boolean, List<String>> = sync.withLock {
        if (!refreshAllFlag && refreshNames.isEmpty()) return Pair(false, emptyList())
        val all = refreshAllFlag
        refreshAllFlag = false
        val names = ArrayList(refreshNames)
        refreshNames.clear()
        Pair(all, names)
    }

    fun submitWorker(name: String, task: () -> Unit) {
        val w = sync.withLock {
            if (closed || closing) {
                throw ExactError("E_CANCELLED", "the library is closing")
            }
            val worker = try {
                Worker.start(errorReporting = false, name = name)
            } catch (t: Throwable) {
                throw ExactError("E_THREAD", t.message ?: "could not start worker thread")
            }
            activeWorkers.add(worker)
            worker
        }
        val self = this
        val _ = w.execute(TransferMode.UNSAFE, { Triple(self, w, task) }) { (state, worker, fn) ->
            try {
                fn()
            } finally {
                state.markWorkerFinished(worker)
            }
        }
    }

    private fun markWorkerFinished(worker: Worker) {
        sync.withLock {
            if (activeWorkers.remove(worker)) {
                finishedWorkers.add(worker)
            }
        }
    }

    fun reapFinishedThreads() {
        val done = sync.withLock {
            if (finishedWorkers.isEmpty()) return
            val copy = ArrayList(finishedWorkers)
            finishedWorkers.clear()
            copy
        }
        for (w in done) {
            try {
                w.requestTermination(processScheduledJobs = true).result
            } catch (_: Throwable) {
            }
        }
    }

    fun joinAllThreads() {
        val all = sync.withLock {
            val copy = ArrayList<Worker>(activeWorkers.size + finishedWorkers.size)
            copy.addAll(activeWorkers)
            copy.addAll(finishedWorkers)
            activeWorkers.clear()
            finishedWorkers.clear()
            copy
        }
        for (w in all) {
            try {
                w.requestTermination(processScheduledJobs = true).result
            } catch (_: Throwable) {
            }
        }
    }

    fun beginClosing() {
        sync.withLock {
            closing = true
            turning = false
            turnThreadId = ops.currentThreadId.invoke()
        }
    }

    fun markClosed() {
        sync.withLock {
            closing = false
            closed = true
            turnThreadId = 0L
            queue.clear()
        }
    }

    fun addHolds(handle: Long, count: Int) {
        if (count <= 0) return
        sync.withLock {
            held[handle] = (held[handle] ?: 0) + count
        }
    }

    fun releaseHold(handle: Long) {
        val shouldWake = sync.withLock {
            val current = held[handle] ?: return
            val next = current - 1
            if (next == 0) {
                held.remove(handle)
                if (!autoHeld.containsKey(handle)) {
                    free.add(handle)
                    hasFreeFlag.store(true)
                }
                sync.signalAll()
                !turning && !closing && !closed
            } else {
                held[handle] = next
                return
            }
        }
        if (shouldWake) wakeHost()
    }

    fun acquireAutoHold(handle: Long): PlatformAutoHold {
        val cleanup = AutoHoldCleanup(shared = this, handle = handle, isNativeSlab = false)
        val hold = PlatformAutoHold(this, handle, cleanup)
        val weak = WeakReference(hold)
        cleanup.weakRef = weak
        sync.withLock {
            autoWeakHolds.add(weak)
            val entry = autoHeld[handle]
            if (entry != null) {
                entry.count++
            } else {
                autoHeld[handle] = AutoHoldEntry(count = 1, keptSent = false, pendingKeep = true)
                pendingAutoKeeps.add(handle)
                hasPendingAutoKeepsFlag.store(true)
            }
        }
        return hold
    }

    fun releaseAutoHold(handle: Long, weak: WeakReference<PlatformAutoHold>?) {
        val shouldWake = sync.withLock {
            if (weak != null) autoWeakHolds.remove(weak)
            decrementAutoHoldLocked(handle)
        }
        if (shouldWake) wakeHost()
    }

    private fun decrementAutoHoldLocked(handle: Long): Boolean {
        val entry = autoHeld[handle] ?: return false
        entry.count--
        if (entry.count > 0) return false
        autoHeld.remove(handle)
        if (entry.keptSent && !held.containsKey(handle)) {
            free.add(handle)
            hasFreeFlag.store(true)
            return !turning && !closing && !closed
        }
        return false
    }

    fun pollAutoHolds() {}

    fun takePendingAutoKeeps(): List<Long> {
        if (!hasPendingAutoKeepsFlag.load()) return emptyList()
        return sync.withLock {
            if (pendingAutoKeeps.isEmpty()) {
                hasPendingAutoKeepsFlag.store(false)
                return emptyList()
            }
            val out = ArrayList<Long>(pendingAutoKeeps.size)
            for (handle in pendingAutoKeeps) {
                val entry = autoHeld[handle]
                if (entry != null && entry.pendingKeep && !entry.keptSent) {
                    entry.pendingKeep = false
                    entry.keptSent = true
                    autoKeepAcks[handle] = (autoKeepAcks[handle] ?: 0) + 1
                    out.add(handle)
                }
            }
            pendingAutoKeeps.clear()
            hasPendingAutoKeepsFlag.store(false)
            out
        }
    }

    fun consumeAutoKeepAck(handle: Long): Boolean = sync.withLock {
        val n = autoKeepAcks[handle] ?: return false
        if (n <= 1) autoKeepAcks.remove(handle) else autoKeepAcks[handle] = n - 1
        true
    }

    fun releaseAllAutoHoldsOnClose() {
        sync.withLock {
            autoInvalidated.store(true)
            for (w in autoWeakHolds) {
                w.get()?.markInvalidated()
            }
            autoWeakHolds.clear()
            autoHeld.clear()
            pendingAutoKeeps.clear()
            hasPendingAutoKeepsFlag.store(false)
            autoKeepAcks.clear()
            sync.signalAll()
        }
    }

    fun waitForAllHoldsReleased(drain: (List<() -> Unit>) -> Unit) {
        while (true) {
            val batch = sync.withLock {
                while (held.isNotEmpty() && queue.isEmpty()) {
                    sync.awaitUninterruptibly()
                }
                if (held.isEmpty()) return
                val copy = ArrayList(queue)
                queue.clear()
                copy
            }
            drain(batch)
            ops.threadYield.invoke()
        }
    }
}

/** Reads Exact's encoded event batch directly out of C memory without copying. */
private class NativeMemoryReader(
    private val ptr: CPointer<ByteVar>,
    private val length: Int,
) : ByteReader() {
    private var pos = 0

    override val remaining: Int get() = length - pos

    override fun readByte(): Byte = ptr[pos++]

    override fun readIntLE(): Int {
        val i = pos
        pos += 4
        return (ptr[i].toInt() and 0xff) or
            ((ptr[i + 1].toInt() and 0xff) shl 8) or
            ((ptr[i + 2].toInt() and 0xff) shl 16) or
            ((ptr[i + 3].toInt() and 0xff) shl 24)
    }

    override fun readDoubleLE(): Double {
        val i = pos
        pos += 8
        val lo = (ptr[i].toLong() and 0xffL) or
            ((ptr[i + 1].toLong() and 0xffL) shl 8) or
            ((ptr[i + 2].toLong() and 0xffL) shl 16) or
            ((ptr[i + 3].toLong() and 0xffL) shl 24)
        val hi = (ptr[i + 4].toLong() and 0xffL) or
            ((ptr[i + 5].toLong() and 0xffL) shl 8) or
            ((ptr[i + 6].toLong() and 0xffL) shl 16) or
            ((ptr[i + 7].toLong() and 0xffL) shl 24)
        return Double.fromBits(lo or (hi shl 32))
    }

    override fun readUtf8(length: Int): String? {
        if (length == 0) return ""
        val bytes = readPtrBytes(ptr, pos, length)
        pos += length
        return try {
            bytes.decodeToString(0, length, throwOnInvalidSequence = true)
        } catch (_: Exception) {
            null
        }
    }
}

/** Per-opening native session stored inside a `StableRef` owned by `exact_kn_session_t`. */
class NativeSession internal constructor(internal val session: OpenSession) {
    internal fun turn(
        recordsData: CPointer<ByteVar>?,
        recordsLen: Long,
        viewHandles: CPointer<ULongVar>?,
        viewPtrs: CPointer<CPointerVar<ByteVar>>?,
        viewLens: CPointer<LongVar>?,
        viewCount: Int,
        cSession: COpaquePointer?,
    ): Int {
        val reader: ByteReader = if (recordsData == null || recordsLen <= 0L) {
            ByteArrayReader(EMPTY_BYTES)
        } else {
            NativeMemoryReader(recordsData, recordsLen.toInt())
        }
        val views: List<IncomingView> = if (viewCount <= 0 || viewHandles == null) {
            emptyList()
        } else {
            val list = ArrayList<IncomingView>(viewCount)
            for (i in 0 until viewCount) {
                val h = viewHandles[i].toLong()
                val p = viewPtrs?.get(i)
                val len = (viewLens?.get(i) ?: 0L).toInt()
                list.add(IncomingView(h, len, PlatformView(p, len)))
            }
            list
        }

        val status = session.turn(reader, views)
        if (status != 0) return status

        val ops = nativeOps()
        val rec = session.recordsScratch
        val outViews = session.viewsScratch
        val beginRc = if (rec.size > 0) {
            rec.data.usePinned { pinned ->
                ops.turnBeginWork.invoke(cSession, pinned.addressOf(0), rec.size.toLong(), outViews.size)
            }
        } else {
            ops.turnBeginWork.invoke(cSession, null, 0L, outViews.size)
        }
        if (beginRc != 0) return 1

        for (i in outViews.indices) {
            val v = outViews[i]
            val flags = (if (v.ownedTable) 1 else 0) or (if (v.mainClosure) 2 else 0)
            val closureId = if (v.mainClosure && v.bytes.size >= 8) {
                var id = 0L
                for (b in 0 until 8) {
                    id = id or ((v.bytes[b].toLong() and 0xffL) shl (b * 8))
                }
                id
            } else {
                0L
            }
            val rc = if (v.bytes.isNotEmpty() && !v.mainClosure) {
                v.bytes.usePinned { pinned ->
                    ops.turnSetView.invoke(cSession, i, pinned.addressOf(0), v.bytes.size.toLong(), flags, closureId)
                }
            } else {
                ops.turnSetView.invoke(cSession, i, null, 0L, flags, closureId)
            }
            if (rc != 0) return 1
        }
        return 0
    }

    internal fun close() {
        session.close()
    }

    internal fun invokeMain(
        closureId: Long,
        platformKind: Int,
        iosScene: COpaquePointer?,
        iosWindow: COpaquePointer?,
        iosVc: COpaquePointer?,
        macosWindow: COpaquePointer?,
        windowsHwnd: COpaquePointer?,
        linuxGtk: COpaquePointer?,
    ) {
        val fn = session.runtime.services.takeMainClosure(closureId) ?: return
        val raw = NativeRawHandles(iosScene, iosWindow, iosVc, macosWindow, windowsHwnd, linuxGtk)
        fn(platformKind, raw, null, null)
    }

    internal fun dropMain(closureId: Long) {
        session.runtime.services.takeMainClosure(closureId)
    }

    companion object {
        private val EMPTY_BYTES = ByteArray(0)
    }
}

/** Creates an opaque `StableRef<NativeSession>` pointer for generated `ExactNativeEntry.kt`. */
fun openNativeSession(
    opening: Long,
    hostCtx: COpaquePointer?,
    wakeFn: COpaquePointer?,
    makeApp: (Boolean) -> App,
): COpaquePointer {
    val shared = SharedState(wakeFn, hostCtx, opening)
    val runtime = Runtime(shared)
    val session = OpenSession(makeApp, runtime)
    return StableRef.create(NativeSession(session)).asCPointer()
}

/** Copies encoded library exports into Exact's C `exact_bytes` struct during library init. */
fun writeNativeExports(outBytesPtr: COpaquePointer?, bytes: ByteArray): Int {
    val ops = nativeOps()
    if (bytes.isEmpty()) return ops.setExports.invoke(outBytesPtr, null, 0L)
    return bytes.usePinned { pinned ->
        ops.setExports.invoke(outBytesPtr, pinned.addressOf(0), bytes.size.toLong())
    }
}

fun exactKnTurn(
    ktSession: COpaquePointer?,
    recordsData: CPointer<ByteVar>?,
    recordsLen: Long,
    viewHandles: CPointer<ULongVar>?,
    viewPtrs: CPointer<CPointerVar<ByteVar>>?,
    viewLens: CPointer<LongVar>?,
    viewCount: Int,
    cSession: COpaquePointer?,
): Int {
    if (ktSession == null) return 2
    val session = ktSession.asStableRef<NativeSession>().get()
    return session.turn(recordsData, recordsLen, viewHandles, viewPtrs, viewLens, viewCount, cSession)
}

fun exactKnClose(ktSession: COpaquePointer?) {
    if (ktSession == null) return
    ktSession.asStableRef<NativeSession>().get().close()
}

fun exactKnFree(ktSession: COpaquePointer?) {
    ktSession?.asStableRef<NativeSession>()?.dispose()
}

fun exactKnInvokeMain(
    ktSession: COpaquePointer?,
    closureId: Long,
    platformKind: Int,
    iosScene: COpaquePointer?,
    iosWindow: COpaquePointer?,
    iosVc: COpaquePointer?,
    macosWindow: COpaquePointer?,
    windowsHwnd: COpaquePointer?,
    linuxGtk: COpaquePointer?,
) {
    if (ktSession == null) return
    val session = ktSession.asStableRef<NativeSession>().get()
    session.invokeMain(
        closureId,
        platformKind,
        iosScene,
        iosWindow,
        iosVc,
        macosWindow,
        windowsHwnd,
        linuxGtk,
    )
}

fun exactKnDropMain(ktSession: COpaquePointer?, closureId: Long) {
    if (ktSession == null) return
    ktSession.asStableRef<NativeSession>().get().dropMain(closureId)
}

/** Direct-function native ABI helpers used by generated `ExactNativeEntry.kt`. */
object NativeDirect {
    fun readString(data: CPointer<ByteVar>?, len: Long): String? {
        if (len == 0L) return ""
        if (data == null || len < 0L || len > Int.MAX_VALUE.toLong()) return null
        val bytes = readPtrBytes(data, 0, len.toInt())
        return try {
            bytes.decodeToString(0, bytes.size, throwOnInvalidSequence = true)
        } catch (_: Exception) {
            null
        }
    }

    fun <R : Any> readRows(schema: RowSchema<R>, data: CPointer<ByteVar>?, len: Long): Rows<R>? {
        if (data == null || len < SLAB_HEADER_BYTES.toLong() || len > Int.MAX_VALUE.toLong()) return null
        return Rows.openDirect(schema, SlabAccess.fromPointer(data, len.toInt()))
    }

    fun <R : Any> readTable(
        schema: RowSchema<R>,
        handle: Long,
        data: CPointer<ByteVar>?,
        len: Long,
    ): Table<R>? {
        if (data == null || len < SLAB_HEADER_BYTES.toLong() || len > Int.MAX_VALUE.toLong()) return null
        return Table.fromDirect(schema, handle, SlabAccess.fromPointer(data, len.toInt()))
    }

    fun zeroOut(outPtr: CPointer<ByteVar>?, size: Int) {
        if (outPtr == null) return
        for (i in 0 until size) outPtr[i] = 0
    }

    fun writeDouble(outPtr: CPointer<ByteVar>?, offset: Int, value: Double): Boolean {
        if (outPtr == null || !value.isFinite()) return false
        val bits = value.toRawBits()
        for (i in 0 until 8) {
            outPtr[offset + i] = ((bits ushr (i * 8)) and 0xffL).toByte()
        }
        return true
    }

    fun writeBool(outPtr: CPointer<ByteVar>?, offset: Int, value: Boolean) {
        if (outPtr == null) return
        outPtr[offset] = if (value) 1 else 0
    }

    /** Allocates a refcounted native slab for direct `String` returns (`outHandle`, `outLen`). */
    fun writeString(
        text: String,
        outHandle: CPointer<LongVar>?,
        outLen: CPointer<LongVar>?,
    ): Int {
        if (outHandle == null || outLen == null) return EXACT_ERR_INVALID
        if (text.isEmpty()) {
            outHandle[0] = 0L
            outLen[0] = 0L
            return 0
        }
        val bytes = text.encodeToByteArray()
        val handle = bytes.usePinned { pinned ->
            nativeOps().allocSlab.invoke(pinned.addressOf(0), bytes.size.toLong())
        }
        if (handle == 0L) return EXACT_ERR_INVALID
        outHandle[0] = handle
        outLen[0] = bytes.size.toLong()
        return 0
    }

    /** Hands back a refcounted native slab (O(1) passthrough when already native) for direct `Table<R>` returns. */
    fun writeTable(
        table: Table<*>,
        outHandle: CPointer<LongVar>?,
        outLen: CPointer<LongVar>?,
    ): Int {
        if (outHandle == null || outLen == null) return EXACT_ERR_INVALID
        val nh = table.directNativeHandle()
        if (nh != 0L) {
            nativeOps().retainSlab.invoke(nh)
            outHandle[0] = nh
            outLen[0] = table.access.byteLength.toLong()
            return 0
        }
        val bytes = table.directBytes()
        val handle = if (bytes.isNotEmpty()) {
            bytes.usePinned { pinned ->
                nativeOps().allocSlab.invoke(pinned.addressOf(0), bytes.size.toLong())
            }
        } else {
            nativeOps().allocSlab.invoke(null, 0L)
        }
        if (handle == 0L) return EXACT_ERR_INVALID
        outHandle[0] = handle
        outLen[0] = bytes.size.toLong()
        return 0
    }
}

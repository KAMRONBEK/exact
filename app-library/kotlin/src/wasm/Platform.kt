// Browser WebAssembly backing for `exact.app` (LLP 1279 D2, D4, D6).
//
// Uses Kotlin/Wasm linear memory (`Pointer`) for zero-extra-JS-glue ABI marshaling so a single
// thin adapter meets `app-library/web/carrier.mjs` unchanged.
@file:OptIn(
    kotlin.wasm.ExperimentalWasmInterop::class,
    kotlin.wasm.unsafe.UnsafeWasmMemoryApi::class,
)
package exact.app

import kotlin.wasm.WasmImport
import kotlin.wasm.unsafe.Pointer

class PlatformHandles internal constructor(val kind: PlatformKind)

object Platform {
    suspend fun <R> mainThread(body: (PlatformHandles) -> R): R {
        @Suppress("UNUSED_EXPRESSION")
        body
        throw ExactError(
            "E_UNSUPPORTED",
            "A web page has no native window, activity, or view controller handles; " +
                "use browser APIs or device packages instead.",
        )
    }
}

typealias RawBytes = ByteArray

val RawBytes.byteLength: Int get() = size
fun RawBytes.getByte(at: Int): Byte = this[at]
fun RawBytes.getIntLE(at: Int): Int =
    (this[at].toInt() and 0xff) or
        ((this[at + 1].toInt() and 0xff) shl 8) or
        ((this[at + 2].toInt() and 0xff) shl 16) or
        ((this[at + 3].toInt() and 0xff) shl 24)

fun RawBytes.getDoubleLE(at: Int): Double {
    val lo = (this[at].toLong() and 0xffL) or
        ((this[at + 1].toLong() and 0xffL) shl 8) or
        ((this[at + 2].toLong() and 0xffL) shl 16) or
        ((this[at + 3].toLong() and 0xffL) shl 24)
    val hi = (this[at + 4].toLong() and 0xffL) or
        ((this[at + 5].toLong() and 0xffL) shl 8) or
        ((this[at + 6].toLong() and 0xffL) shl 16) or
        ((this[at + 7].toLong() and 0xffL) shl 24)
    return Double.fromBits(lo or (hi shl 32))
}

private var currentAfterFailureFlagValue: Boolean = false

internal fun currentAfterFailureFlag(): Boolean = currentAfterFailureFlagValue

internal fun pushAfterFailureFlag(value: Boolean): Boolean {
    val prev = currentAfterFailureFlagValue
    currentAfterFailureFlagValue = value
    return prev
}

internal fun popAfterFailureFlag(previous: Boolean) {
    currentAfterFailureFlagValue = previous
}

internal fun discoverCoroutinesBridge(): CoroutinesBridge? = null

internal fun platformCloseFd(fd: Int) {}

internal fun platformWallTimeMs(): Long = 0L

/** Runs [work] inline on single-threaded WebAssembly (matching `exact_app::blocking` on wasm32). */
suspend fun <T> blocking(work: () -> T): T {
    val ctx = currentCallContext()
    ctx.runtime.checkNotCancelled(ctx.callId)
    return try {
        work()
    } catch (e: ExactError) {
        throw e
    } catch (t: Throwable) {
        throw ExactError("E_PANIC", t.message ?: "blocking work threw an exception")
    }
}

/**
 * Unified little-endian IBSL v1 byte reader over either a Kotlin [ByteArray] or zero-copy Wasm
 * linear memory (`linearBase != 0`).
 */
class SlabAccess private constructor(
    private val array: ByteArray?,
    private val linearBase: Int,
    val byteLength: Int,
) {
    fun getByte(offset: Int): Byte =
        if (array != null) array[offset] else Pointer((linearBase + offset).toUInt()).loadByte()

    fun getIntLE(offset: Int): Int {
        val b = array
        if (b != null) {
            return (b[offset].toInt() and 0xff) or
                ((b[offset + 1].toInt() and 0xff) shl 8) or
                ((b[offset + 2].toInt() and 0xff) shl 16) or
                ((b[offset + 3].toInt() and 0xff) shl 24)
        }
        return Pointer((linearBase + offset).toUInt()).loadInt()
    }

    fun getLongLE(offset: Int): Long {
        val b = array
        if (b != null) {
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
        return Pointer((linearBase + offset).toUInt()).loadLong()
    }

    fun getDoubleLE(offset: Int): Double = Double.fromBits(getLongLE(offset))

    fun readUtf8(offset: Int, length: Int): String {
        if (length <= 0) return ""
        val b = array
        if (b != null) return b.decodeToString(offset, offset + length)
        return readLinearBytes(linearBase + offset, length).decodeToString(0, length)
    }

    internal fun copyRangeCheckingAscii(srcOffset: Int, length: Int, dst: ByteArray, dstOffset: Int): Boolean {
        val b = array
        var orBits = 0
        if (b != null) {
            for (i in 0 until length) {
                val byte = b[srcOffset + i]
                dst[dstOffset + i] = byte
                orBits = orBits or byte.toInt()
            }
            return (orBits and 0x80) == 0
        }
        var p = Pointer((linearBase + srcOffset).toUInt())
        for (i in 0 until length) {
            val byte = p.loadByte()
            dst[dstOffset + i] = byte
            orBits = orBits or byte.toInt()
            p += 1
        }
        return (orBits and 0x80) == 0
    }

    fun copyAllBytes(): ByteArray {
        val b = array
        if (b != null) return b.copyOf(byteLength)
        return readLinearBytes(linearBase, byteLength)
    }

    companion object {
        fun fromBytes(bytes: ByteArray): SlabAccess = SlabAccess(bytes, 0, bytes.size)

        fun fromLinearMemory(addr: Int, length: Int): SlabAccess =
            SlabAccess(null, addr, length)
    }
}

internal fun platformReachabilityFence(ref: Any?) {}

internal class PlatformAutoHold private constructor(
    private val runtime: Runtime?,
    private val originTurn: Long,
    val handle: Long,
    private val isDirectScope: Boolean,
) {
    private var invalidated = false

    internal constructor(runtime: Runtime, originTurn: Long, handle: Long) :
        this(runtime, originTurn, handle, isDirectScope = false)

    fun checkValid() {
        if (invalidated) {
            if (isDirectScope) {
                throw IllegalStateException(
                    "these rows were only valid during the direct call; copy with toList() or toOwned()"
                )
            }
            throw IllegalStateException("this table was released or its library closed")
        }
    }

    fun release() {
        invalidated = true
    }

    fun passthroughValue(): Value? {
        checkValid()
        val rt = runtime ?: return null
        // Same-turn pass-through avoids copying the table back across linear memory.
        return if (rt.shared.isOnTurnThread() && rt.currentTurn == originTurn) {
            Value.TableHandle(handle)
        } else {
            null
        }
    }

    companion object {
        internal fun forDirect(): PlatformAutoHold =
            PlatformAutoHold(null, 0L, 0L, isDirectScope = true)

        internal fun forNativeSlab(handle: Long): PlatformAutoHold? = null
    }
}

internal fun <R : Any> openTypedTableFromRaw(schema: RowSchema<R>, raw: RawTable): Table<R> {
    raw.validateTurn()
    val bytes = raw.read { it }
    val access = SlabAccess.fromBytes(bytes)
    val header = SlabHeader.open(access, schema.schemaId, schema.rowStride, schema.hasNullMask)
        ?: throw ExactError.code("E_TABLE", "table schema or framing does not match ${schema.contractName}")
    val hold = PlatformAutoHold(raw.runtime, raw.turn, raw.handle)
    return Table(schema, access, header, bytes, 0L, hold)
}

@WasmImport("./exact-host.mjs", "wake")
internal external fun hostWake(opening: Long)

@WasmImport("./exact-host.mjs", "read")
internal external fun hostRead(handle: Long, from: Int, length: Int, into: Int): Int

@WasmImport("./exact-host.mjs", "grow")
internal external fun hostGrow(minBytes: Int): Int

internal object PlatformLimits {
    const val enforceWasmByteLimit: Boolean = true
    val maxBatchBytes: Int get() = Abi.WASM_LIMIT_BYTES
    val maxRecordsPerBatch: Int get() = Abi.WASM_LIMIT_RECORDS - 1
    val maxKeepsPerTurn: Int get() = Abi.WASM_LIMIT_RECORDS / 2
}

/** Single-threaded no-op lock on WebAssembly. */
internal class PlatformLock {
    inline fun <T> withLock(block: () -> T): T = block()
}

internal class PlatformConditionLock {
    inline fun <T> withLock(block: () -> T): T = block()
    fun awaitUninterruptibly(): Nothing {
        throw ExactError.code(
            "E_WOULD_DEADLOCK",
            "sendBlocking cannot block on single-threaded WebAssembly; use suspend send()",
        )
    }
    fun signalAll() {}
}

internal class PlatformView {
    fun <T> readRange(handle: Long, start: Int, end: Int, block: (RawBytes) -> T): T {
        val length = end - start
        if (length == 0) return block(EMPTY_BYTES)
        val bytes = readFromHost(handle, start, length)
            ?: throw IllegalStateException("Exact refused to read table handle $handle")
        return block(bytes)
    }

    fun copyAll(handle: Long, length: Int): ByteArray? {
        if (length == 0) return EMPTY_BYTES
        return readFromHost(handle, 0, length)
    }

    companion object {
        private val EMPTY_BYTES = ByteArray(0)
    }
}

/** Single-threaded state owned by one open library inside one WebAssembly instance. */
internal class SharedState(val opening: Long) {
    private val queue = ArrayList<() -> Unit>()
    private var turning = false
    private var closing = false
    private var closed = false
    private val held = HashMap<Long, Int>()
    private val free = ArrayList<Long>()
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

    fun wakeHost() {
        hostWake(opening)
    }

    fun hasQueued(): Boolean = queue.isNotEmpty()

    fun hasDeferredCleanups(): Boolean =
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

    fun enqueue(task: () -> Unit) {
        if (closed) return
        queue.add(task)
        if (!turning && !closing) wakeHost()
    }

    fun prependQueued(tasks: List<() -> Unit>) {
        if (tasks.isEmpty() || closed) return
        queue.addAll(0, tasks)
    }

    fun beginTurn() {
        turning = true
    }

    fun isOnTurnThread(): Boolean = turning || closing

    fun takeQueued(): List<() -> Unit> {
        if (queue.isEmpty()) return emptyList()
        val batch = ArrayList(queue)
        queue.clear()
        return batch
    }

    fun drainFree(limit: Int): List<Long> {
        if (limit <= 0 || free.isEmpty()) return emptyList()
        val take = minOf(free.size, limit)
        val result = ArrayList<Long>(take)
        for (i in 0 until take) result.add(free[i])
        free.subList(0, take).clear()
        return result
    }

    fun endTurn(): Boolean {
        turning = false
        return queue.isNotEmpty() ||
            free.isNotEmpty() ||
            hasDeferredCleanups() ||
            readyStreams.isNotEmpty() ||
            refreshAllFlag ||
            refreshNames.isNotEmpty()
    }

    fun scheduleTimerClear(timerId: Long) {
        if (timerId == 0L || closed) return
        cancelledTimers.add(timerId)
        if (!turning && !closing) wakeHost()
    }

    fun drainCancelledTimers(): List<Long> {
        if (cancelledTimers.isEmpty()) return emptyList()
        val out = ArrayList(cancelledTimers)
        cancelledTimers.clear()
        return out
    }

    fun scheduleLifeEndTask(taskId: Long) {
        if (taskId == 0L || closed) return
        endedLifeTasks.add(taskId)
        if (!turning && !closing) wakeHost()
    }

    fun drainEndedLifeTasks(): List<Long> {
        if (endedLifeTasks.isEmpty()) return emptyList()
        val out = ArrayList(endedLifeTasks)
        endedLifeTasks.clear()
        return out
    }

    fun scheduleClosePicked(leaseId: Long) {
        if (leaseId == 0L || closed) return
        closedPickedLeases.add(leaseId)
        if (!turning && !closing) wakeHost()
    }

    fun drainClosedPickedLeases(): List<Long> {
        if (closedPickedLeases.isEmpty()) return emptyList()
        val out = ArrayList(closedPickedLeases)
        closedPickedLeases.clear()
        return out
    }

    fun scheduleStopWatch(watchId: Long) {
        if (watchId == 0L || closed) return
        stoppedWatches.add(watchId)
        if (!turning && !closing) wakeHost()
    }

    fun drainStoppedWatches(): List<Long> {
        if (stoppedWatches.isEmpty()) return emptyList()
        val out = ArrayList(stoppedWatches)
        stoppedWatches.clear()
        return out
    }

    fun scheduleUnsubscribeLife(subId: Long) {
        if (subId == 0L || closed) return
        unsubscribedLifeSubs.add(subId)
        if (!turning && !closing) wakeHost()
    }

    fun drainUnsubscribedLifeSubs(): List<Long> {
        if (unsubscribedLifeSubs.isEmpty()) return emptyList()
        val out = ArrayList(unsubscribedLifeSubs)
        unsubscribedLifeSubs.clear()
        return out
    }

    fun scheduleHttpCancel(reqId: Long) {
        if (reqId == 0L || closed) return
        cancelledHttp.add(reqId)
        if (!turning && !closing) wakeHost()
    }

    fun drainCancelledHttp(): List<Long> {
        if (cancelledHttp.isEmpty()) return emptyList()
        val out = ArrayList(cancelledHttp)
        cancelledHttp.clear()
        return out
    }

    fun scheduleHttpBodyEof(state: UploadChannelState) {
        if (closed) return
        httpBodyEofs.add(state)
        if (!turning && !closing) wakeHost()
    }

    fun drainHttpBodyEofs(): List<UploadChannelState> {
        if (httpBodyEofs.isEmpty()) return emptyList()
        val out = ArrayList(httpBodyEofs)
        httpBodyEofs.clear()
        return out
    }

    fun scheduleWsClose(socketId: Long) {
        if (socketId == 0L || closed) return
        closedSockets.add(socketId)
        if (!turning && !closing) wakeHost()
    }

    fun drainClosedSockets(): List<Long> {
        if (closedSockets.isEmpty()) return emptyList()
        val out = ArrayList(closedSockets)
        closedSockets.clear()
        return out
    }

    fun scheduleUnsubscribeTransfer(subId: Long) {
        if (subId == 0L || closed) return
        unsubscribedTransfers.add(subId)
        if (!turning && !closing) wakeHost()
    }

    fun drainUnsubscribedTransfers(): List<Long> {
        if (unsubscribedTransfers.isEmpty()) return emptyList()
        val out = ArrayList(unsubscribedTransfers)
        unsubscribedTransfers.clear()
        return out
    }

    fun scheduleUnsubscribePackage(subId: Long) {
        if (subId == 0L || closed) return
        unsubscribedPackages.add(subId)
        if (!turning && !closing) wakeHost()
    }

    fun drainUnsubscribedPackages(): List<Long> {
        if (unsubscribedPackages.isEmpty()) return emptyList()
        val out = ArrayList(unsubscribedPackages)
        unsubscribedPackages.clear()
        return out
    }

    fun wakeStream(callId: Long) {
        if (closed) return
        if (readyStreams.add(callId) && !turning && !closing) wakeHost()
    }

    fun drainReadyStreams(): List<Long> {
        if (readyStreams.isEmpty()) return emptyList()
        val out = ArrayList(readyStreams)
        readyStreams.clear()
        return out
    }

    fun pushRefreshAll() {
        if (closed) return
        val needed = !refreshAllFlag && refreshNames.isEmpty()
        refreshAllFlag = true
        refreshNames.clear()
        if (needed && !turning && !closing) wakeHost()
    }

    fun pushRefreshNames(names: Iterable<String>) {
        if (closed || refreshAllFlag) return
        val wasEmpty = refreshNames.isEmpty()
        for (name in names) {
            if (name.isNotEmpty() && !refreshNames.contains(name)) {
                refreshNames.add(name)
            }
        }
        if (wasEmpty && refreshNames.isNotEmpty() && !turning && !closing) wakeHost()
    }

    fun drainRefreshes(): Pair<Boolean, List<String>> {
        if (!refreshAllFlag && refreshNames.isEmpty()) return Pair(false, emptyList())
        val all = refreshAllFlag
        refreshAllFlag = false
        val names = ArrayList(refreshNames)
        refreshNames.clear()
        return Pair(all, names)
    }

    fun beginClosing() {
        closing = true
        turning = false
    }

    fun markClosed() {
        closing = false
        closed = true
        queue.clear()
    }

    fun addHolds(handle: Long, count: Int) {
        if (count <= 0) return
        held[handle] = (held[handle] ?: 0) + count
    }

    fun releaseHold(handle: Long) {
        val current = held[handle] ?: return
        val next = current - 1
        if (next == 0) {
            held.remove(handle)
            free.add(handle)
            if (!turning && !closing && !closed) wakeHost()
        } else {
            held[handle] = next
        }
    }

    fun reapFinishedThreads() {}
    fun joinAllThreads() {}
    fun waitForAllHoldsReleased(drain: (List<() -> Unit>) -> Unit) {}
    fun pollAutoHolds() {}
    fun takePendingAutoKeeps(): List<Long> = emptyList()
    fun consumeAutoKeepAck(handle: Long): Boolean = false
    fun releaseAllAutoHoldsOnClose() {}
}

/**
 * Linear memory layout for one isolated Kotlin/Wasm instance:
 * - `[64..heapBase)`: static `exact_library` table + encoded exports bytes
 * - `[heapBase..)`: non-overlapping 8-byte-aligned free-list heap serving `exact_alloc`,
 *   `exact_free`, `exact_drop_view`, `exact_reserve`, and turn scratch without ever colliding.
 *
 * Each `WebAssembly.Instance` gets its own `WebAssembly.Memory`, so sessions share nothing (P12).
 */
internal object WasmArena {
    const val TABLE_ADDR = 64
    const val EXPORTS_ADDR = 128
    private const val MIN_HEAP_BASE = 4096

    private var heapEnd: Int = MIN_HEAP_BASE
    private var reservePtr: Int = 0
    private var reserveLen: Int = 0
    private var scratchPtr: Int = 0
    private var scratchLen: Int = 0
    // Packed (addr << 32) | size, in the order of their addresses. No two of them touch.
    private val freeBlocks = ArrayList<Long>()
    private val viewSizes = HashMap<Long, Int>()

    fun align8(n: Int): Int = (n + 7) and 7.inv()

    fun initExports(exportsSize: Int): Boolean {
        if (exportsSize < 0 || exportsSize > Abi.WASM_LIMIT_BYTES) return false
        val base = align8(EXPORTS_ADDR + exportsSize).coerceAtLeast(MIN_HEAP_BASE)
        if (base < EXPORTS_ADDR || hostGrow(base) == 0) return false
        if (heapEnd < base) heapEnd = base
        return true
    }

    fun alloc(length: Int): Int {
        if (length < 0) return 0
        val aligned = align8(length.coerceAtLeast(8))
        for (i in freeBlocks.indices) {
            val entry = freeBlocks[i]
            val addr = blockStart(entry)
            val sz = blockSize(entry)
            if (sz >= aligned) {
                val rem = sz - aligned
                if (rem > 0) {
                    freeBlocks[i] = packBlock(addr + aligned, rem)
                } else {
                    freeBlocks.removeAt(i)
                }
                return addr
            }
        }
        val addr = heapEnd
        val nextEnd = addr + aligned
        if (nextEnd < addr || hostGrow(nextEnd) == 0) return 0
        heapEnd = nextEnd
        return addr
    }

    fun free(ptr: Int, length: Int) {
        if (ptr == 0 || length < 0) return
        var start = ptr
        var end = ptr + align8(length.coerceAtLeast(8))
        var after = -freeBlocks.binarySearch(packBlock(start, 0)) - 1
        if (after < freeBlocks.size && blockStart(freeBlocks[after]) == end) {
            end += blockSize(freeBlocks.removeAt(after))
        }
        if (after > 0) {
            val before = freeBlocks[after - 1]
            if (blockStart(before) + blockSize(before) == start) {
                start = blockStart(before)
                freeBlocks.removeAt(--after)
            }
        }
        if (end == heapEnd) {
            heapEnd = start
        } else {
            freeBlocks.add(after, packBlock(start, end - start))
        }
    }

    private fun packBlock(start: Int, size: Int): Long =
        (start.toLong() shl 32) or (size.toLong() and 0xffff_ffffL)

    private fun blockStart(block: Long): Int = (block ushr 32).toInt()

    private fun blockSize(block: Long): Int = (block and 0xffff_ffffL).toInt()

    fun reserve(length: Int): Int {
        if (reservePtr != 0) {
            free(reservePtr, reserveLen)
            reservePtr = 0
            reserveLen = 0
        }
        val ptr = alloc(length)
        if (ptr != 0) {
            reservePtr = ptr
            reserveLen = length.coerceAtLeast(8)
        }
        return ptr
    }

    fun allocScratch(length: Int): Int {
        if (scratchPtr != 0) {
            free(scratchPtr, scratchLen)
            scratchPtr = 0
            scratchLen = 0
        }
        val ptr = alloc(length)
        if (ptr != 0) {
            scratchPtr = ptr
            scratchLen = length.coerceAtLeast(8)
        }
        return ptr
    }

    fun allocView(bytes: ByteArray): Pair<Long, Int> {
        val len = bytes.size
        val ptr = alloc(len)
        if (ptr == 0) return Pair(0L, 0)
        if (len > 0) writeLinearBytes(ptr, bytes, len)
        val handle = ptr.toLong() and 0xffff_ffffL
        viewSizes[handle] = len.coerceAtLeast(8)
        return Pair(handle, ptr)
    }

    fun dropView(handle: Long) {
        val sz = viewSizes.remove(handle) ?: return
        free(handle.toInt(), sz)
    }
}

internal fun readFromHost(handle: Long, start: Int, length: Int): ByteArray? {
    val ptr = WasmArena.allocScratch(length)
    if (ptr == 0) return null
    val status = hostRead(handle, start, length, ptr)
    if (status != 0) return null
    return readLinearBytes(ptr, length)
}

internal fun readLinearBytes(addr: Int, length: Int): ByteArray {
    val out = ByteArray(length)
    var p = Pointer(addr.toUInt())
    for (i in 0 until length) {
        out[i] = p.loadByte()
        p += 1
    }
    return out
}

internal fun writeLinearBytes(addr: Int, src: ByteArray, length: Int = src.size) {
    var p = Pointer(addr.toUInt())
    for (i in 0 until length) {
        p.storeByte(src[i])
        p += 1
    }
}

/** Reads an event batch directly out of linear memory without copying it into a ByteArray first. */
private class LinearMemoryReader(baseAddr: Int, private val length: Int) : ByteReader() {
    private var offset = 0
    private val base = baseAddr

    override val remaining: Int get() = length - offset

    override fun readByte(): Byte {
        val b = Pointer((base + offset).toUInt()).loadByte()
        offset += 1
        return b
    }

    override fun readIntLE(): Int {
        val v = Pointer((base + offset).toUInt()).loadInt()
        offset += 4
        return v
    }

    override fun readDoubleLE(): Double {
        val bits = Pointer((base + offset).toUInt()).loadLong()
        offset += 8
        return Double.fromBits(bits)
    }

    override fun readUtf8(length: Int): String? {
        if (length == 0) return ""
        val bytes = readLinearBytes(base + offset, length)
        offset += length
        return try {
            bytes.decodeToString(0, length, throwOnInvalidSequence = true)
        } catch (_: Exception) {
            null
        }
    }
}

/** Bridges `@WasmExport` ABI entry points to one [OpenSession] per WebAssembly instance. */
class WasmLibrary(
    private val exportsBytes: ByteArray,
    private val functionCount: Int,
    private val makeApp: (Boolean) -> App,
) {
    private var tableWritten = false
    private val sessions = HashMap<Int, OpenSession>()
    private var nextHandle = 1

    fun library(): Int {
        if (!tableWritten) {
            if (!WasmArena.initExports(exportsBytes.size)) return 0
            writeLinearBytes(WasmArena.EXPORTS_ADDR, exportsBytes)
            val t = Pointer(WasmArena.TABLE_ADDR.toUInt())
            t.storeInt(Abi.VERSION)
            (t + 4).storeInt(44) // sizeof(exact_library) on wasm32
            (t + 8).storeInt(WasmArena.EXPORTS_ADDR)
            (t + 12).storeInt(exportsBytes.size)
            (t + 16).storeInt(0) // functions pointer unused on wasm32 (resolved by export name)
            (t + 20).storeInt(functionCount)
            (t + 24).storeInt(0)
            (t + 28).storeInt(0)
            (t + 32).storeInt(0)
            (t + 36).storeInt(0)
            (t + 40).storeInt(0) // drop_view unused on wasm32
            tableWritten = true
        }
        return WasmArena.TABLE_ADDR
    }

    fun reserve(length: Int): Int = WasmArena.reserve(length)

    fun alloc(length: Int): Int = WasmArena.alloc(length)

    fun free(ptr: Int, length: Int) = WasmArena.free(ptr, length)

    fun dropView(handle: Long) = WasmArena.dropView(handle)

    fun open(hostPtr: Int): Int {
        if (hostPtr == 0) return 0
        val opening = Pointer(hostPtr.toUInt()).loadLong()
        val shared = SharedState(opening)
        val runtime = Runtime(shared)
        val session = OpenSession(makeApp, runtime)
        val handle = nextHandle++
        sessions[handle] = session
        return handle
    }

    fun turn(appHandle: Int, eventsPtr: Int, workPtr: Int): Int {
        val session = sessions[appHandle] ?: return 2
        val ep = Pointer(eventsPtr.toUInt())
        val recPtr = ep.loadInt()
        val recLen = (ep + 4).loadInt()
        val viewsPtr = (ep + 8).loadInt()
        val viewCount = (ep + 12).loadInt()

        val reader: ByteReader = if (recLen == 0) {
            ByteArrayReader(ByteArray(0))
        } else {
            LinearMemoryReader(recPtr, recLen)
        }
        val views = if (viewCount == 0) {
            emptyList()
        } else {
            val list = ArrayList<IncomingView>(viewCount)
            for (i in 0 until viewCount) {
                val vp = Pointer((viewsPtr + i * 16).toUInt())
                val handle = vp.loadLong()
                val length = (vp + 12).loadInt()
                list.add(IncomingView(handle, length, PlatformView()))
            }
            list
        }

        val status = session.turn(reader, views)
        if (status != 0) return status

        val rec = session.recordsScratch
        val outViews = session.viewsScratch
        val viewsBytes = outViews.size * 16
        val recAligned = WasmArena.align8(rec.size)
        var total = viewsBytes + recAligned
        for (v in outViews) total += WasmArena.align8(v.bytes.size)

        val base = WasmArena.allocScratch(total)
        if (base == 0) return 1

        val outViewsAddr = base
        val outRecAddr = base + viewsBytes
        writeLinearBytes(outRecAddr, rec.data, rec.size)

        var bodyAddr = outRecAddr + recAligned
        for (i in outViews.indices) {
            val body = outViews[i].bytes
            val vp = Pointer((outViewsAddr + i * 16).toUInt())
            vp.storeLong(0L)
            if (body.isNotEmpty()) {
                writeLinearBytes(bodyAddr, body)
                (vp + 8).storeInt(bodyAddr)
                (vp + 12).storeInt(body.size)
                bodyAddr += WasmArena.align8(body.size)
            } else {
                (vp + 8).storeInt(0)
                (vp + 12).storeInt(0)
            }
        }

        val wp = Pointer(workPtr.toUInt())
        wp.storeInt(if (rec.size > 0) outRecAddr else 0)
        (wp + 4).storeInt(rec.size)
        (wp + 8).storeInt(if (outViews.isNotEmpty()) outViewsAddr else 0)
        (wp + 12).storeInt(outViews.size)
        return 0
    }

    fun release(appHandle: Int) {
        // Work output sits in `WasmArena` and is overwritten on the next turn.
    }

    fun close(appHandle: Int) {
        val session = sessions.remove(appHandle) ?: return
        session.close()
    }
}

/** Direct-function Wasm ABI marshaling helpers used by generated `ExactWasmEntry.kt`. */
object WasmDirect {
    fun readDouble(argsPtr: Int, index: Int): Double =
        Double.fromBits(Pointer((argsPtr + index * 16).toUInt()).loadLong())

    fun readBool(argsPtr: Int, index: Int): Boolean =
        Pointer((argsPtr + index * 16).toUInt()).loadByte().toInt() != 0

    fun readBytes(argsPtr: Int, index: Int): ByteArray? {
        val slot = Pointer((argsPtr + index * 16).toUInt())
        val ptr = slot.loadInt()
        val len = (slot + 4).loadInt()
        if (len == 0) return ByteArray(0)
        if (ptr == 0 || len < 0) return null
        return readLinearBytes(ptr, len)
    }

    fun readString(argsPtr: Int, index: Int): String? {
        val bytes = readBytes(argsPtr, index) ?: return null
        return try {
            bytes.decodeToString(0, bytes.size, throwOnInvalidSequence = true)
        } catch (_: Exception) {
            null
        }
    }

    fun <R : Any> readRows(schema: RowSchema<R>, argsPtr: Int, index: Int): Rows<R>? {
        val slot = Pointer((argsPtr + index * 16).toUInt())
        val ptr = (slot + 8).loadInt()
        val len = (slot + 12).loadInt()
        if (ptr == 0 || len < SLAB_HEADER_BYTES) return null
        return Rows.openDirect(schema, SlabAccess.fromLinearMemory(ptr, len))
    }

    fun <R : Any> readTable(schema: RowSchema<R>, argsPtr: Int, index: Int): Table<R>? {
        val slot = Pointer((argsPtr + index * 16).toUInt())
        val ptr = (slot + 8).loadInt()
        val len = (slot + 12).loadInt()
        if (ptr == 0 || len < SLAB_HEADER_BYTES) return null
        return Table.fromDirect(schema, 0L, SlabAccess.fromLinearMemory(ptr, len))
    }

    fun zeroOut(outPtr: Int, size: Int) {
        var p = Pointer(outPtr.toUInt())
        for (i in 0 until size) {
            p.storeByte(0)
            p += 1
        }
    }

    fun writeDouble(outPtr: Int, offset: Int, value: Double): Boolean {
        if (!value.isFinite()) return false
        Pointer((outPtr + offset).toUInt()).storeLong(value.toRawBits())
        return true
    }

    fun writeBool(outPtr: Int, offset: Int, value: Boolean) {
        Pointer((outPtr + offset).toUInt()).storeByte(if (value) 1 else 0)
    }

    fun writeTable(outPtr: Int, table: Table<*>): Boolean {
        val bytes = table.ownedBytes ?: table.access.copyAllBytes()
        val (handle, ptr) = WasmArena.allocView(bytes)
        if (handle == 0L) return false
        val out = Pointer(outPtr.toUInt())
        out.storeLong(handle)
        (out + 8).storeInt(ptr)
        (out + 12).storeInt(bytes.size)
        return true
    }

    fun writeString(outPtr: Int, text: String): Boolean = writeBytes(outPtr, text.encodeToByteArray())

    fun writeBytes(outPtr: Int, bytes: ByteArray): Boolean {
        val out = Pointer(outPtr.toUInt())
        if (bytes.isEmpty()) {
            out.storeLong(0L)
            (out + 8).storeInt(0)
            (out + 12).storeInt(0)
            return true
        }
        val (handle, ptr) = WasmArena.allocView(bytes)
        if (handle == 0L) return false
        out.storeLong(handle)
        (out + 8).storeInt(ptr)
        (out + 12).storeInt(bytes.size)
        return true
    }
}

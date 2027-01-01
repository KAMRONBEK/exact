// Per-library ContinuationInterceptor, turn loop, batching with EXACT_AGAIN, and close
// (LLP 1279 D1, LLP 1279.000 D3, D5).
package exact.app

import kotlin.coroutines.AbstractCoroutineContextElement
import kotlin.coroutines.Continuation
import kotlin.coroutines.ContinuationInterceptor
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.createCoroutine
import kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED
import kotlin.coroutines.intrinsics.startCoroutineUninterceptedOrReturn
import kotlin.coroutines.intrinsics.suspendCoroutineUninterceptedOrReturn
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Maximum job waves per turn so a coroutine that always yields never prevents the turn ending. */
private const val MAX_WAVES_PER_TURN = 16

/** Maximum drain turns in `close` for coroutines that ignore cancellation. */
private const val MAX_CLOSE_TURNS = 64

internal class CallCancelledException : Exception("the call was cancelled")

internal class CallContext(
    val runtime: Runtime,
    val callId: Long,
) : AbstractCoroutineContextElement(Key) {
    companion object Key : CoroutineContext.Key<CallContext>
}

/**
 * Dispatcher owned by one open library. Every continuation resumed through this interceptor runs
 * on Exact's turn thread; a resume from another thread wakes Exact and runs in the next turn.
 */
internal class LibraryDispatcher(private val shared: SharedState) :
    AbstractCoroutineContextElement(ContinuationInterceptor),
    ContinuationInterceptor {

    override fun <T> interceptContinuation(continuation: Continuation<T>): Continuation<T> =
        DispatchedContinuation(this, continuation)

    internal fun enqueue(task: () -> Unit) {
        shared.enqueue(task)
    }

    internal fun drain(maxWaves: Int, shouldStop: () -> Boolean): Int {
        var ran = 0
        for (wave in 0 until maxWaves) {
            if (shouldStop()) return ran
            val batch = shared.takeQueued()
            if (batch.isEmpty()) return ran
            for (i in batch.indices) {
                if (shouldStop()) {
                    shared.prependQueued(batch.subList(i, batch.size))
                    return ran
                }
                ran++
                batch[i]()
            }
        }
        return ran
    }
}

private class DispatchedContinuation<T>(
    private val dispatcher: LibraryDispatcher,
    private val delegate: Continuation<T>,
) : Continuation<T> {
    override val context: CoroutineContext get() = delegate.context

    override fun resumeWith(result: Result<T>) {
        dispatcher.enqueue { delegate.resumeWith(result) }
    }
}

/**
 * Single-shot continuation bridge safe against completion racing with cancellation across threads.
 */
internal class Waiter<T> {
    private val lock = PlatformLock()
    private var continuation: Continuation<T>? = null
    private var resolved: Result<T>? = null
    private var onCancel: (() -> Unit)? = null
    private var cancelledFlag: Boolean = false

    fun isWaiting(): Boolean = lock.withLock { resolved == null && !cancelledFlag }

    fun resolve(result: Result<T>): Boolean {
        var cont: Continuation<T>? = null
        val won = lock.withLock {
            if (resolved != null) {
                false
            } else {
                resolved = result
                cont = continuation
                continuation = null
                onCancel = null
                true
            }
        }
        if (!won) return false
        cont?.resumeWith(result)
        return true
    }

    fun cancelWith(error: Throwable): Boolean {
        var cont: Continuation<T>? = null
        var hook: (() -> Unit)? = null
        val won = lock.withLock {
            cancelledFlag = true
            if (resolved != null) {
                false
            } else {
                resolved = Result.failure(error)
                cont = continuation
                continuation = null
                hook = onCancel
                onCancel = null
                true
            }
        }
        if (!won) return false
        hook?.invoke()
        cont?.resumeWith(Result.failure(error))
        return true
    }

    private fun cancelWithoutResume(error: Throwable) {
        var hook: (() -> Unit)? = null
        lock.withLock {
            cancelledFlag = true
            if (resolved == null) {
                resolved = Result.failure(error)
                continuation = null
                hook = onCancel
                onCancel = null
            }
        }
        hook?.invoke()
    }

    /** What the task was given, or null. */
    fun given(): T? = lock.withLock { resolved?.getOrNull() }

    suspend fun await(
        bridge: CoroutinesBridge? = null,
        onCancel: (() -> Unit)? = null,
    ): T {
        if (bridge != null) {
            return bridge.suspendCancellable { cont, setCancel ->
                val immediate = lock.withLock {
                    val r = resolved
                    if (r != null) {
                        r
                    } else {
                        continuation = cont
                        this.onCancel = onCancel
                        null
                    }
                }
                if (immediate != null) {
                    cont.resumeWith(immediate)
                } else {
                    setCancel { cancelWithoutResume(CallCancelledException()) }
                }
            }
        }
        return kotlin.coroutines.suspendCoroutine { cont ->
            val immediate = lock.withLock {
                val r = resolved
                if (r != null) {
                    r
                } else {
                    continuation = cont
                    this.onCancel = onCancel
                    null
                }
            }
            if (immediate != null) {
                cont.resumeWith(immediate)
            }
        }
    }
}

/** Tasks that wait for the same thing, in the order in which they asked. */
internal class WaiterQueue<T> {
    private val waiters = ArrayDeque<Waiter<T>>()

    fun isEmpty(): Boolean {
        waiters.removeAll { !it.isWaiting() }
        return waiters.isEmpty()
    }

    fun add(): Waiter<T> = Waiter<T>().also { waiters.addLast(it) }

    fun remove(waiter: Waiter<T>) {
        waiters.remove(waiter)
    }

    /** Gives [value] to the first task that still waits. Returns false when none does. */
    fun give(value: T): Boolean {
        while (true) {
            val waiter = waiters.removeFirstOrNull() ?: return false
            if (waiter.resolve(Result.success(value))) return true
        }
    }

    /** Ends every wait with [result]. */
    fun finish(result: Result<T>) {
        val ended = waiters.toList()
        waiters.clear()
        for (waiter in ended) waiter.resolve(result)
    }
}

/**
 * Optional bridge supplied by `exact-coroutines.jar` when an app uses `kotlinx.coroutines`.
 * Keeps apps without `kotlinx.coroutines` free of any coroutines dependency (P9).
 */
interface CoroutinesBridge {
    fun createCallContext(
        enqueue: (() -> Unit) -> Unit,
        isOnTurnThread: () -> Boolean,
        registerCancel: (() -> Unit) -> Unit,
    ): CoroutineContext

    suspend fun <T> suspendCancellable(
        register: (Continuation<T>, (() -> Unit) -> Unit) -> Unit,
    ): T
}

internal class CallState(val id: Long) {
    var cancelled: Boolean = false
    val waiters = LinkedHashSet<Waiter<*>>()
    val children = ArrayList<Task<*>>()
    val onCancelHooks = ArrayList<() -> Unit>()

    fun cancel() {
        if (cancelled) return
        val stack = ArrayDeque<CallState>()
        stack.addLast(this)
        while (stack.isNotEmpty()) {
            val current = stack.removeLast()
            if (current.cancelled) continue
            current.cancelled = true
            val hookSnapshot = current.onCancelHooks.toList()
            current.onCancelHooks.clear()
            for (hook in hookSnapshot) {
                try {
                    hook()
                } catch (_: Throwable) {
                }
            }
            val childSnapshot = current.children.toList()
            current.children.clear()
            for (child in childSnapshot) {
                stack.addLast(child.childState)
                child.completeCancelled()
            }
            val waiterSnapshot = current.waiters.toList()
            current.waiters.clear()
            val cancelErr = CallCancelledException()
            for (waiter in waiterSnapshot) {
                @Suppress("UNCHECKED_CAST")
                (waiter as Waiter<Any?>).cancelWith(cancelErr)
            }
        }
    }
}

internal class OutView(
    val bytes: ByteArray,
    val ownedTable: Boolean,
    val mainClosure: Boolean = false,
)

internal class WorkItem(
    val call: Long,
    val request: Long?,
    val fields: MutableList<Value>,
    val body: ByteArray? = null,
    val viewIndex: Int? = null,
    val tableBytes: ByteArray? = null,
    val answerHandle: Long? = null,
    val keptTable: Kept? = null,
    val mainClosureId: Long? = null,
    val autoHold: PlatformAutoHold? = null,
    val httpOpenBody: Boolean = false,
    val extraViews: List<ByteArray>? = null,
    val extraViewsFieldIndex: Int? = null,
    val streamEmitView: Boolean = false,
)

private class KeepEntry(
    val length: Int,
    val raw: PlatformView,
    val waiters: MutableList<Waiter<Kept>>,
)

/** Per-opening runtime state. Nothing is shared across openings (P12). */
internal class Runtime(val shared: SharedState) {
    val dispatcher = LibraryDispatcher(shared)
    private val coroutinesBridge: CoroutinesBridge? = discoverCoroutinesBridge()

    private fun callContextFor(callId: Long, state: CallState): CoroutineContext {
        val callCtx = CallContext(this, callId)
        val bridge = coroutinesBridge
        if (bridge != null) {
            return bridge.createCallContext(
                enqueue = { task -> shared.enqueue(task) },
                isOnTurnThread = { shared.isOnTurnThread() },
                registerCancel = { hook -> state.onCancelHooks.add(hook) },
            ) + callCtx
        }
        return dispatcher + callCtx
    }

    internal suspend fun ensureTurnThread() {
        if (!shared.isOnTurnThread()) {
            suspendCoroutineUninterceptedOrReturn<Unit> { cont ->
                shared.enqueue { cont.resume(Unit) }
                COROUTINE_SUSPENDED
            }
        }
    }

    var currentTurn: Long = 0L
    var afterFailure: Boolean = false
    var lastTurnJobCount: Int = 0
    var reopenRequested: Boolean = false
    var turnFailed: Boolean = false

    internal val calls = LinkedHashMap<Long, CallState>()
    internal val childCalls = LinkedHashMap<Long, CallState>()
    private var nextChildId: Long = -1L

    private val work = ArrayDeque<WorkItem>()
    internal val keeps = ArrayList<Long>()
    private var nextRequest: Long = 0L
    private val keeping = LinkedHashMap<Long, KeepEntry>()

    internal val services = ServiceRuntime(this)
    internal val net = NetRuntime(this)
    internal val streams = LinkedHashMap<Long, AnyStreamSource>()

    internal fun openStream(callId: Long, kind: Int, capacity: Int, source: AnyStreamSource) {
        streams[callId] = source
        enqueueWork(
            WorkItem(
                call = callId,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_STREAM_OPEN.toDouble()),
                    Value.Number(callId.toDouble()),
                    Value.Number(kind.toDouble()),
                    Value.Number(capacity.toDouble()),
                ),
            )
        )
    }

    internal fun drainStreamsAndRefreshes() {
        val ready = shared.drainReadyStreams()
        if (ready.isNotEmpty()) {
            val endedCalls = ArrayList<Long>()
            for (callId in ready) {
                val src = streams[callId] ?: continue
                val ended = src.drain { wire ->
                    when (wire) {
                        is StreamSampleWire.ValueSample -> {
                            work.addLast(
                                WorkItem(
                                    call = callId,
                                    request = null,
                                    fields = mutableListOf(
                                        Value.Number(Abi.WORK_STREAM_EMIT.toDouble()),
                                        Value.Number(callId.toDouble()),
                                        wire.value,
                                    ),
                                )
                            )
                        }
                        is StreamSampleWire.OwnedView -> {
                            work.addLast(
                                WorkItem(
                                    call = callId,
                                    request = null,
                                    fields = mutableListOf(
                                        Value.Number(Abi.WORK_STREAM_EMIT_VIEW.toDouble()),
                                        Value.Number(callId.toDouble()),
                                        Value.Number(0.0),
                                        Value.Bool(wire.isBytes),
                                    ),
                                    tableBytes = wire.bytes,
                                    streamEmitView = true,
                                )
                            )
                        }
                        is StreamSampleWire.ExactHandle -> {
                            work.addLast(
                                WorkItem(
                                    call = callId,
                                    request = null,
                                    fields = mutableListOf(
                                        Value.Number(Abi.WORK_STREAM_EMIT_HANDLE.toDouble()),
                                        Value.Number(callId.toDouble()),
                                        Value.Number(wire.hold.handle.toDouble()),
                                        Value.Bool(wire.isBytes),
                                    ),
                                    answerHandle = wire.hold.handle,
                                    autoHold = wire.hold,
                                )
                            )
                        }
                    }
                }
                if (ended) {
                    work.addLast(
                        WorkItem(
                            call = callId,
                            request = null,
                            fields = mutableListOf(
                                Value.Number(Abi.WORK_STREAM_END.toDouble()),
                                Value.Number(callId.toDouble()),
                            ),
                        )
                    )
                    endedCalls.add(callId)
                }
            }
            for (c in endedCalls) {
                streams.remove(c)
            }
        }

        val (refreshAll, refreshNames) = shared.drainRefreshes()
        if (refreshAll || refreshNames.isNotEmpty()) {
            val encodedNames = if (refreshAll) {
                emptyList()
            } else {
                refreshNames.map { Value.Text(it) }
            }
            work.addLast(
                WorkItem(
                    call = Abi.SESSION,
                    request = null,
                    fields = mutableListOf(
                        Value.Number(Abi.WORK_REFRESH.toDouble()),
                        Value.List(encodedNames),
                    ),
                )
            )
        }
    }

    internal fun allocRequestId(): Long = ++nextRequest

    internal fun enqueueWork(item: WorkItem) {
        work.addLast(item)
    }

    fun requestReopen() {
        reopenRequested = true
    }

    fun callState(callId: Long): CallState? =
        if (callId >= 0) calls[callId] else childCalls[callId]

    fun isCancelled(callId: Long): Boolean {
        val state = callState(callId) ?: return true
        return state.cancelled
    }

    fun checkNotCancelled(callId: Long) {
        if (isCancelled(callId)) throw CallCancelledException()
    }

    internal suspend fun <T> awaitWaiter(
        callId: Long,
        waiter: Waiter<T>,
        onCancel: (() -> Unit)? = null,
    ): T {
        val state = callState(callId) ?: throw CallCancelledException()
        if (state.cancelled) {
            onCancel?.invoke()
            throw CallCancelledException()
        }
        state.waiters.add(waiter)
        try {
            return waiter.await(coroutinesBridge, onCancel)
        } finally {
            state.waiters.remove(waiter)
        }
    }

    /** Waits in [queue], and leaves it again when the task stops waiting. */
    internal suspend fun <T> awaitIn(
        queue: WaiterQueue<T>,
        callId: Long,
        onCancel: (() -> Unit)? = null,
    ): T {
        val waiter = queue.add()
        try {
            return awaitWaiter(callId, waiter, onCancel)
        } finally {
            queue.remove(waiter)
        }
    }

    /**
     * Waits in [queue] for the next item, or null at the end. `kotlinx.coroutines` can still cancel
     * a task between the arrival of its item and its next step. The item then goes to the next
     * task, or first into [unread].
     */
    internal suspend fun <T : Any> awaitItem(
        queue: WaiterQueue<T?>,
        unread: ArrayDeque<T>,
        callId: Long,
    ): T? {
        val waiter = queue.add()
        try {
            return awaitWaiter(callId, waiter)
        } catch (e: Throwable) {
            val item = waiter.given()
            if (item != null && !queue.give(item)) unread.addFirst(item)
            throw e
        } finally {
            queue.remove(waiter)
        }
    }

    internal suspend fun yieldCall(callId: Long) {
        // Always suspend before checking cancellation so an uncooperative coroutine that catches
        // cancellation around `yield()` still yields the turn and respects `MAX_CLOSE_TURNS`.
        suspendCoroutineUninterceptedOrReturn<Unit> { cont ->
            shared.enqueue {
                if (isCancelled(callId)) {
                    cont.resumeWithException(CallCancelledException())
                } else {
                    cont.resume(Unit)
                }
            }
            COROUTINE_SUSPENDED
        }
    }

    internal fun <T> startChild(parentCallId: Long, block: suspend () -> T): Task<T> {
        val parentState = callState(parentCallId) ?: throw CallCancelledException()
        if (parentState.cancelled) throw CallCancelledException()
        val rootCallId = rootCallIdOf(parentCallId)
        val childId = nextChildId--
        val childState = CallState(rootCallId)
        childCalls[childId] = childState
        val deferred = Task<T>(this, childState, parentState)
        parentState.children.add(deferred)
        val completion = object : Continuation<T> {
            override val context: CoroutineContext = callContextFor(childId, childState)
            override fun resumeWith(result: Result<T>) {
                childCalls.remove(childId)
                childState.cancel()
                deferred.complete(result)
                // Keep an unawaited Kept child attached until awaited or cancelled so a failing
                // parent closes it instead of leaking the hold.
                if (deferred.awaited || result.getOrNull() !is Kept) {
                    parentState.children.remove(deferred)
                }
            }
        }
        // `createCoroutine` intercepts the initial continuation through `LibraryDispatcher`.
        val wrapped: suspend () -> T = {
            if (childState.cancelled) throw CallCancelledException()
            block()
        }
        wrapped.createCoroutine(completion).resume(Unit)
        return deferred
    }

    internal fun startSpawned(block: suspend () -> Unit) {
        val spawnedId = nextChildId--
        val state = CallState(Abi.SESSION)
        childCalls[spawnedId] = state
        val completion = object : Continuation<Unit> {
            override val context: CoroutineContext = callContextFor(spawnedId, state)
            override fun resumeWith(result: Result<Unit>) {
                val wasCancelled = state.cancelled
                childCalls.remove(spawnedId)
                state.cancel()
                result.onFailure { error ->
                    if (!wasCancelled && error !is CallCancelledException) {
                        turnFailed = true
                    }
                }
            }
        }
        val wrapped: suspend () -> Unit = {
            if (state.cancelled) throw CallCancelledException()
            block()
        }
        wrapped.createCoroutine(completion).resume(Unit)
    }

    internal fun rootCallIdOf(callId: Long): Long =
        if (callId >= 0) callId else (childCalls[callId]?.id ?: callId)

    internal suspend fun keep(
        callId: Long,
        handle: Long,
        length: Int,
        raw: PlatformView,
    ): Kept {
        ensureTurnThread()
        checkNotCancelled(callId)
        val waiter = Waiter<Kept>()
        val existing = keeping[handle]
        if (existing != null) {
            existing.waiters.add(waiter)
        } else if (keeps.size < PlatformLimits.maxKeepsPerTurn) {
            keeps.add(handle)
            keeping[handle] = KeepEntry(length, raw, mutableListOf(waiter))
        } else {
            throw ExactError("E_MEMORY", "WebAssembly memory limit: Exact cannot keep another table")
        }
        return awaitWaiter(callId, waiter)
    }

    internal fun startCall(
        id: Long,
        app: App,
        source: String,
        args: List<Value>,
        tables: List<RawTable>,
        allowSync: Boolean = false,
    ) {
        val state = CallState(id)
        calls[id] = state
        val completion = object : Continuation<Value> {
            override val context: CoroutineContext = callContextFor(id, state)
            override fun resumeWith(result: Result<Value>) {
                val removed = calls.remove(id)
                if (removed == null || removed.cancelled) return
                removed.cancel()
                result.fold(
                    onSuccess = { value -> recordCallSuccess(id, value) },
                    onFailure = { error -> recordCallFailure(id, error) },
                )
            }
        }
        if (allowSync) {
            val block: suspend () -> Value = { app.call(source, args, tables) }
            val outcome = try {
                block.startCoroutineUninterceptedOrReturn(completion)
            } catch (t: Throwable) {
                completion.resumeWith(Result.failure(t))
                return
            }
            if (outcome !== COROUTINE_SUSPENDED) {
                @Suppress("UNCHECKED_CAST")
                completion.resumeWith(Result.success(outcome as Value))
            }
            return
        }
        val block: suspend () -> Value = {
            if (state.cancelled || !calls.containsKey(id)) Value.Unit
            else app.call(source, args, tables)
        }
        // `createCoroutine` intercepts the initial continuation through `LibraryDispatcher`.
        block.createCoroutine(completion).resume(Unit)
    }

    private fun recordCallSuccess(id: Long, value: Value) {
        if (value === Value.StreamDone) return
        val item = when (value) {
            is Value.Table -> WorkItem(
                call = id,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_ANSWER_VIEW.toDouble()),
                    Value.Number(id.toDouble()),
                ),
                tableBytes = value.bytes,
            )
            is Value.TableHandle -> WorkItem(
                call = id,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_ANSWER_HANDLE.toDouble()),
                    Value.Number(id.toDouble()),
                    Value.Number(value.handle.toDouble()),
                ),
                answerHandle = value.handle,
            )
            is Value.KeptTable -> WorkItem(
                call = id,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_ANSWER_HANDLE.toDouble()),
                    Value.Number(id.toDouble()),
                    Value.Number(value.kept.handle.toDouble()),
                ),
                answerHandle = value.kept.handle,
                keptTable = value.kept,
            )
            is Value.AutoHeldTable -> WorkItem(
                call = id,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_ANSWER_HANDLE.toDouble()),
                    Value.Number(id.toDouble()),
                    Value.Number(value.hold.handle.toDouble()),
                ),
                answerHandle = value.hold.handle,
                autoHold = value.hold,
            )
            else -> WorkItem(
                call = id,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_ANSWER.toDouble()),
                    Value.Number(id.toDouble()),
                    value,
                ),
            )
        }
        work.addLast(item)
    }

    private fun recordCallFailure(id: Long, error: Throwable) {
        streams.remove(id)?.closeFromHost()
        when (error) {
            is ExactError -> {
                work.addLast(
                    WorkItem(
                        call = id,
                        request = null,
                        fields = mutableListOf(
                            Value.Number(Abi.WORK_FAIL.toDouble()),
                            Value.Number(id.toDouble()),
                            Value.Text(error.code),
                            Value.Text(error.message),
                        ),
                        body = null,
                    )
                )
            }
            is CallCancelledException -> {
                work.addLast(
                    WorkItem(
                        call = id,
                        request = null,
                        fields = mutableListOf(
                            Value.Number(Abi.WORK_FAIL.toDouble()),
                            Value.Number(id.toDouble()),
                            Value.Text("E_CANCELLED"),
                            Value.Text("the call was cancelled"),
                        ),
                        body = null,
                    )
                )
            }
            else -> {
                // Uncaught exceptions never cross JNI/Wasm; they fail this turn.
                turnFailed = true
            }
        }
    }

    internal fun dropCall(id: Long) {
        val state = calls.remove(id)
        val workIter = work.iterator()
        while (workIter.hasNext()) {
            val item = workIter.next()
            if (item.call == id) {
                item.mainClosureId?.let { cid -> services.removeMainClosure(cid) }
                workIter.remove()
            }
        }
        net.dropCall(id)
        streams.remove(id)?.closeFromHost()
        services.dropCall(id)
        state?.cancel()
    }

    internal fun deliverKept(handle: Long, ok: Boolean): Boolean {
        val entry = keeping.remove(handle)
        if (entry != null) {
            if (ok) {
                shared.addHolds(handle, entry.waiters.size)
                for (waiter in entry.waiters) {
                    val kept = Kept(shared, handle, entry.length, entry.raw)
                    // If the waiter was already cancelled, close `kept` at once so its hold releases.
                    if (!waiter.resolve(Result.success(kept))) {
                        kept.close()
                    }
                }
            } else {
                val err = Result.failure<Kept>(
                    ExactError("E_MEMORY", "Exact cannot keep another table")
                )
                for (waiter in entry.waiters) waiter.resolve(err)
            }
            return true
        }
        if (shared.consumeAutoKeepAck(handle)) {
            if (!ok) turnFailed = true
            return true
        }
        return false
    }

    private fun refuseItem(
        item: WorkItem,
        code: String = "E_TOO_LARGE",
        why: String = "WebAssembly memory limit: payload exceeds 16 MiB batch limit",
    ) {
        if (net.refuseWork(item, code, why)) return
        val call = item.call
        val request = item.request
        if (request != null) {
            services.refuseRequest(request, ExactError(code, why))
        } else {
            work.addFirst(
                WorkItem(
                    call = call,
                    request = null,
                    fields = mutableListOf(
                        Value.Number(Abi.WORK_FAIL.toDouble()),
                        Value.Number(call.toDouble()),
                        Value.Text(code),
                        Value.Text(why),
                    ),
                    body = null,
                )
            )
        }
    }

    internal fun clearOnClose() {
        val activeCalls = calls.values.toList()
        calls.clear()
        for (state in activeCalls) state.cancel()

        val activeChildren = childCalls.values.toList()
        childCalls.clear()
        for (state in activeChildren) state.cancel()

        val pendingKeeps = keeping.values.toList()
        keeping.clear()
        val cancelKeep = Result.failure<Kept>(CallCancelledException())
        for (entry in pendingKeeps) {
            for (waiter in entry.waiters) waiter.resolve(cancelKeep)
        }
        net.clearOnClose()
        for (src in streams.values.toList()) src.closeFromHost()
        streams.clear()
        services.clearOnClose()

        work.clear()
        keeps.clear()
    }

    /**
     * Encodes outgoing work, chunking large bursts with `EXACT_AGAIN`. Native runtimes impose no
     * batch byte limit; WebAssembly enforces its 16 MiB linear-memory batch cap.
     */
    internal fun buildWork(recordsOut: ByteBuilder, viewsOut: MutableList<OutView>) {
        recordsOut.clear()
        viewsOut.clear()
        recordsOut.putByte(Abi.TAG_LIST)
        recordsOut.putIntLE(0)

        var count = 0
        val room = PlatformLimits.maxRecordsPerBatch
        val enforceBytes = PlatformLimits.enforceWasmByteLimit
        val maxBytes = PlatformLimits.maxBatchBytes
        val spare = 64

        shared.pollAutoHolds()
        services.flushDeferredCleanups()
        net.flushDeferredCleanups()
        val autoKeeps = shared.takePendingAutoKeeps()
        for (handle in autoKeeps) {
            appendControlRecord(Abi.WORK_KEEP, handle, recordsOut)
            count++
        }

        if (keeps.isNotEmpty()) {
            for (handle in keeps) {
                appendControlRecord(Abi.WORK_KEEP, handle, recordsOut)
                count++
            }
            keeps.clear()
        }

        var more = false
        var viewBytesTotal = 0
        var emittedWork = 0
        while (true) {
            if (emittedWork >= room) {
                if (work.isNotEmpty()) more = true
                break
            }
            val item = work.removeFirstOrNull() ?: break
            val start = recordsOut.size
            if (item.viewIndex != null) {
                item.fields[item.viewIndex] = if (item.body != null) {
                    Value.some(Value.Number(viewsOut.size.toDouble()))
                } else {
                    Value.none
                }
            } else if (item.httpOpenBody) {
                item.fields[6] = Value.List(
                    listOf(
                        Value.Number(Abi.HTTP_BODY_BYTES.toDouble()),
                        Value.Number(viewsOut.size.toDouble()),
                    )
                )
            } else if (item.extraViews != null && item.extraViewsFieldIndex != null) {
                val base = viewsOut.size
                item.fields[item.extraViewsFieldIndex] = Value.List(
                    List(item.extraViews.size) { idx -> Value.Number((base + idx).toDouble()) }
                )
            } else if (item.streamEmitView) {
                item.fields[2] = Value.Number(viewsOut.size.toDouble())
            } else if (item.mainClosureId != null) {
                item.fields[3] = Value.Number(viewsOut.size.toDouble())
            } else if (item.tableBytes != null) {
                item.fields.add(Value.Number(viewsOut.size.toDouble()))
            }

            if (!Value.List(item.fields).tryEncode(recordsOut, 1)) {
                recordsOut.truncate(start)
                refuseItem(item, "E_TOO_DEEP", "value exceeds maximum nesting depth")
                continue
            }
            val viewLen = item.extraViews?.sumOf { it.size }
                ?: item.body?.size
                ?: item.tableBytes?.size
                ?: 0

            if (enforceBytes) {
                val itemBytes = (recordsOut.size - start) + viewLen
                if (5 + itemBytes + spare > maxBytes) {
                    recordsOut.truncate(start)
                    item.keptTable?.close()
                    refuseItem(item)
                    continue
                }
                if (count >= room || recordsOut.size + viewBytesTotal + viewLen + spare > maxBytes) {
                    recordsOut.truncate(start)
                    if (item.viewIndex != null) {
                        item.fields[item.viewIndex] = Value.none
                    } else if (item.httpOpenBody) {
                        item.fields[6] = Value.List(
                            listOf(
                                Value.Number(Abi.HTTP_BODY_BYTES.toDouble()),
                                Value.Number(0.0),
                            )
                        )
                    } else if (item.extraViews != null && item.extraViewsFieldIndex != null) {
                        item.fields[item.extraViewsFieldIndex] = Value.List(emptyList())
                    } else if (item.streamEmitView) {
                        item.fields[2] = Value.Number(0.0)
                    } else if (item.mainClosureId != null) {
                        item.fields[3] = Value.Number(0.0)
                    } else if (item.tableBytes != null) {
                        item.fields.removeAt(item.fields.lastIndex)
                    }
                    work.addFirst(item)
                    more = true
                    break
                }
            }

            count++
            emittedWork++
            viewBytesTotal += viewLen
            if (item.extraViews != null) {
                for (v in item.extraViews) {
                    viewsOut.add(OutView(v, ownedTable = false))
                }
            } else if (item.body != null) {
                viewsOut.add(OutView(item.body, ownedTable = false, mainClosure = item.mainClosureId != null))
            } else if (item.tableBytes != null) {
                viewsOut.add(OutView(item.tableBytes, ownedTable = true))
            }
            // Close any passed-through Kept after writing `WORK_ANSWER_HANDLE` so `WORK_RELEASE`
            // follows it in this same batch without an extra turn.
            item.keptTable?.close()
            platformReachabilityFence(item.autoHold)
        }

        val freeLimit = if (enforceBytes) (room - count).coerceAtLeast(0) else Int.MAX_VALUE
        val freed = shared.drainFree(freeLimit)
        for (handle in freed) {
            appendControlRecord(Abi.WORK_RELEASE, handle, recordsOut)
            count++
        }

        val ready = shared.endTurn()
        val reopen = !more && reopenRequested
        if (more || ready || reopen) {
            appendControlRecord(if (reopen) Abi.WORK_REOPEN else Abi.WORK_AGAIN, null, recordsOut)
            count++
        }

        recordsOut.patchIntLE(1, count)
    }
}

private fun appendControlRecord(kind: Int, handle: Long?, out: ByteBuilder) {
    out.putByte(Abi.TAG_LIST)
    if (handle != null) {
        out.putIntLE(2)
        out.putByte(Abi.TAG_NUMBER)
        out.putDoubleLE(kind.toDouble())
        out.putByte(Abi.TAG_NUMBER)
        out.putDoubleLE(handle.toDouble())
    } else {
        out.putIntLE(1)
        out.putByte(Abi.TAG_NUMBER)
        out.putDoubleLE(kind.toDouble())
    }
}

/** Encoded view metadata passed into [OpenSession.turn]. */
internal class IncomingView(
    val handle: Long,
    val length: Int,
    val raw: PlatformView,
)

/** One open library instance owned by Exact between `open` and `close`. */
internal class OpenSession(
    private val makeApp: (Boolean) -> App,
    internal val runtime: Runtime,
) {
    private var app: App? = null
    internal val recordsScratch = ByteBuilder(512)
    internal val viewsScratch = ArrayList<OutView>(4)

    /**
     * Executes one turn. Returns 0 on success (work encoded into [recordsScratch] and
     * [viewsScratch]), 1 on uncaught app exception, or 2 on malformed event batch.
     */
    fun turn(eventsReader: ByteReader, views: List<IncomingView>): Int {
        runtime.shared.beginTurn()
        runtime.shared.pollAutoHolds()
        val prevAfterFailure = pushAfterFailureFlag(runtime.afterFailure)
        try {
            val decoded = Value.decode(eventsReader) as? Value.List ?: run {
                runtime.shared.endTurn()
                return 2
            }
            val allowSync = decoded.items.size == 1
            for (record in decoded.items) {
                val fields = (record as? Value.List)?.items ?: run {
                    runtime.shared.endTurn()
                    return 2
                }
                if (!hear(fields, views, allowSync)) {
                    runtime.shared.endTurn()
                    return 2
                }
            }

            runtime.lastTurnJobCount = if (runtime.shared.hasQueued()) {
                runtime.dispatcher.drain(MAX_WAVES_PER_TURN) { runtime.turnFailed }
            } else {
                0
            }
            runtime.drainStreamsAndRefreshes()
            runtime.shared.reapFinishedThreads()

            if (runtime.turnFailed) {
                runtime.shared.endTurn()
                return 1
            }

            runtime.buildWork(recordsScratch, viewsScratch)
            return 0
        } catch (_: Throwable) {
            runtime.shared.endTurn()
            return 1
        } finally {
            popAfterFailureFlag(prevAfterFailure)
            // Invalidate this turn's RawTable handles before returning and before any later close.
            runtime.currentTurn++
        }
    }

    fun close() {
        runtime.shared.beginClosing()
        try {
            runtime.clearOnClose()
        } catch (_: Throwable) {
        }

        // Notify the app after `currentTurn` is invalidated so it can signal background threads
        // and cancel stored continuations before we drain coroutines and wait for holds.
        val currentApp = app
        app = null
        if (currentApp != null) {
            try {
                currentApp.close()
            } catch (_: Throwable) {
                // Exceptions during close never cross back to Exact.
            }
        }

        // Run cancelled coroutines so their `finally` / `use` blocks close Kept handles, bounded
        // so an uncooperative coroutine cannot keep `close` from ending.
        for (turn in 0 until MAX_CLOSE_TURNS) {
            val batch = runtime.shared.takeQueued()
            if (batch.isEmpty()) break
            for (task in batch) {
                try {
                    task()
                } catch (_: Throwable) {
                }
            }
        }

        // Wait for every thread started through `exact.app.thread`, then release GC-managed
        // auto-holds (so unclosed Table<T> values never deadlock close), and wait until no thread
        // holds any explicit `Kept` table.
        runtime.shared.joinAllThreads()
        runtime.shared.releaseAllAutoHoldsOnClose()
        runtime.shared.waitForAllHoldsReleased { batch ->
            for (task in batch) {
                try {
                    task()
                } catch (_: Throwable) {
                }
            }
        }

        runtime.shared.markClosed()
    }

    private fun hear(fields: List<Value>, views: List<IncomingView>, allowSync: Boolean): Boolean {
        val kind = fields.firstOrNull()?.wholeInt ?: return false
        return when (kind) {
            Abi.EVENT_OPENED -> {
                if (fields.size != 2) return false
                val afterFailure = fields[1].bool ?: return false
                runtime.afterFailure = afterFailure
                val prev = pushAfterFailureFlag(afterFailure)
                try {
                    app = makeApp(afterFailure)
                } finally {
                    popAfterFailureFlag(prev)
                }
                true
            }
            Abi.EVENT_CALL -> {
                val currentApp = app ?: return false
                if (fields.size != 5) return false
                val id = fields[1].whole ?: return false
                val source = fields[2].text ?: return false
                val args = (fields[3] as? Value.List)?.items ?: return false
                val places = (fields[4] as? Value.List)?.items ?: return false
                val tables = ArrayList<RawTable>(places.size)
                for (placeVal in places) {
                    val place = placeVal.wholeInt ?: return false
                    if (place < 0 || place >= views.size) return false
                    val view = views[place]
                    tables.add(
                        RawTable(
                            runtime = runtime,
                            turn = runtime.currentTurn,
                            handle = view.handle,
                            length = view.length,
                            raw = view.raw,
                        )
                    )
                }
                runtime.startCall(id, currentApp, source, args, tables, allowSync)
                true
            }
            Abi.EVENT_DROPPED -> {
                if (fields.size != 2) return false
                val id = fields[1].whole ?: return false
                runtime.dropCall(id)
                true
            }
            Abi.EVENT_KEPT -> {
                if (fields.size != 3) return false
                val handle = fields[1].whole ?: return false
                val ok = fields[2].bool ?: return false
                runtime.deliverKept(handle, ok)
            }
            Abi.EVENT_HTTP_HEAD,
            Abi.EVENT_HTTP_CHUNK,
            Abi.EVENT_HTTP_BODY_WANT,
            Abi.EVENT_HTTP_FAILED,
            Abi.EVENT_HTTP_FILE_DONE,
            Abi.EVENT_HTTP_PROGRESS,
            Abi.EVENT_TRANSFER_RESULT,
            Abi.EVENT_TRANSFER_EVENT,
            Abi.EVENT_WS_OPENED,
            Abi.EVENT_WS_MESSAGE,
            Abi.EVENT_WS_SENT,
            Abi.EVENT_WS_CLOSED,
            Abi.EVENT_WS_FAILED -> runtime.net.hearNet(kind, fields, views)
            Abi.EVENT_CLOCK,
            Abi.EVENT_TIMER_FIRED,
            Abi.EVENT_LIFE,
            Abi.EVENT_LIFE_TASK_RESULT,
            Abi.EVENT_SECRET_RESULT,
            Abi.EVENT_FILE_RESULT,
            Abi.EVENT_FILE_CHANGED,
            Abi.EVENT_BG_RESULT,
            Abi.EVENT_PLATFORM_MAIN_RESULT,
            Abi.EVENT_PACKAGE_RESULT,
            Abi.EVENT_PACKAGE_EVENT,
            Abi.EVENT_STREAM_DEMAND -> runtime.services.hear(kind, fields, views)
            else -> false
        }
    }
}

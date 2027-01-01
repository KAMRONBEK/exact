// Per-opening host-service runtime state for timers, clock, app life, secrets, files/watchers,
// and background work (LLP 1279 step 5). Shared between JVM/Android and WebAssembly.
package exact.app

internal data class LifeTaskInfo(val id: Long, val remainingMs: Long?)

internal data class ServiceDataReply(val data: ByteArray?, val meta: Value)

internal sealed class ServiceSlot(val callId: Long) {
    abstract fun fail(error: Throwable)

    class LifeTask(callId: Long, val waiter: Waiter<LifeTaskInfo>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class Secret(callId: Long, val waiter: Waiter<ServiceDataReply>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class File(callId: Long, val waiter: Waiter<ServiceDataReply>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class FileOpenPicked(callId: Long, val waiter: Waiter<ServiceDataReply>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class FileWatchStart(callId: Long, val waiter: Waiter<ServiceDataReply>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class Bg(callId: Long, val waiter: Waiter<Value>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class PlatformMain(
        callId: Long,
        val waiter: Waiter<Unit>,
        val onCancel: (() -> Unit)? = null,
    ) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            onCancel?.invoke()
            waiter.resolve(Result.failure(error))
        }
    }

    class Transfer(callId: Long, val waiter: Waiter<Value>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }

    class PackageCall(callId: Long, val waiter: Waiter<PackageReplyRaw>) : ServiceSlot(callId) {
        override fun fail(error: Throwable) {
            waiter.resolve(Result.failure(error))
        }
    }
}

private class LifeSubState {
    val queue = ArrayDeque<LifeEvent>()
    val waiters = WaiterQueue<LifeEvent?>()
}

private class WatchState {
    val queue = ArrayDeque<Files.Change>()
    val waiters = WaiterQueue<Files.Change?>()
}

internal class ServiceRuntime(private val rt: Runtime) {
    var hasClock: Boolean = false
    var wallSecs: Long = 0L
    var wallNanos: Long = 0L
    var monoSecs: Long = 0L
    var monoNanos: Long = 0L
    val random = ChaChaRandom()

    private var nextTimerId: Long = 0L
    private val timers = LinkedHashMap<Long, Pair<Long, Waiter<Unit>>>()

    var lifeState: LifeState = LifeState.FOREGROUND
    private var nextLifeSubId: Long = 0L
    private val lifeSubs = LinkedHashMap<Long, LifeSubState>()

    private val watchers = LinkedHashMap<Long, WatchState>()
    private var nextPkgSubId: Long = 0L
    private val pkgSubs = LinkedHashMap<Long, PkgSubState>()
    private val serviceReplies = LinkedHashMap<Long, ServiceSlot>()

    internal fun registerSlot(req: Long, slot: ServiceSlot) {
        serviceReplies[req] = slot
    }

    internal fun takeSlot(req: Long): ServiceSlot? = serviceReplies.remove(req)
    private val mainClosuresLock = PlatformLock()
    private var nextMainClosure: Long = 0L
    private val mainClosures = LinkedHashMap<Long, (Int, Any?, Any?, Any?) -> Unit>()

    fun updateClock(ws: Long, wn: Long, ms: Long, mn: Long, entropy: LongArray) {
        hasClock = true
        wallSecs = ws
        wallNanos = wn
        monoSecs = ms
        monoNanos = mn
        random.reseed(entropy)
    }

    fun armTimer(callId: Long, seconds: Long, nanos: Long): Pair<Long, Waiter<Unit>> {
        val rootId = rt.rootCallIdOf(callId)
        val tid = ++nextTimerId
        val waiter = Waiter<Unit>()
        timers[tid] = Pair(rootId, waiter)
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_TIMER_SET.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(tid.toDouble()),
                    Value.Number(seconds.toDouble()),
                    Value.Number(nanos.toDouble()),
                ),
            )
        )
        return Pair(tid, waiter)
    }

    fun clearTimerOnTurnThread(timerId: Long) {
        val entry = timers.remove(timerId)
        if (entry != null) {
            entry.second.cancelWith(CallCancelledException())
            emitTimerClear(timerId)
        }
    }

    fun emitTimerClear(timerId: Long) {
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_TIMER_CLEAR.toDouble()),
                    Value.Number(timerId.toDouble()),
                ),
            )
        )
    }

    suspend fun sleep(callId: Long, seconds: Long, nanos: Long) {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val (tid, waiter) = armTimer(callId, seconds, nanos)
        try {
            rt.awaitWaiter(callId, waiter) {
                rt.shared.scheduleTimerClear(tid)
            }
        } catch (t: Throwable) {
            if (timers.remove(tid) != null) {
                emitTimerClear(tid)
            }
            throw t
        }
    }

    fun subscribeLife(): Long {
        val subId = ++nextLifeSubId
        lifeSubs[subId] = LifeSubState()
        return subId
    }

    fun unsubscribeLifeOnTurnThread(subId: Long) {
        val sub = lifeSubs.remove(subId) ?: return
        sub.waiters.finish(Result.success(null))
    }

    suspend fun nextLifeEvent(callId: Long, subId: Long): LifeEvent? {
        rt.ensureTurnThread()
        val sub = lifeSubs[subId] ?: return null
        if (sub.queue.isNotEmpty()) return sub.queue.removeFirst()
        return rt.awaitItem(sub.waiters, sub.queue, callId)
    }

    suspend fun beginLifeTask(callId: Long, name: String): LifeTaskInfo {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<LifeTaskInfo>()
        serviceReplies[number] = ServiceSlot.LifeTask(rootId, waiter)
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_LIFE_BEGIN_TASK.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Text(name),
                ),
            )
        )
        return rt.awaitWaiter(callId, waiter)
    }

    fun emitEndLifeTask(taskId: Long) {
        if (taskId == 0L) return
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_LIFE_END_TASK.toDouble()),
                    Value.Number(taskId.toDouble()),
                ),
            )
        )
    }

    suspend fun secretOp(
        callId: Long,
        action: Int,
        key: String,
        data: ByteArray?,
        options: Value,
    ): ServiceDataReply {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<ServiceDataReply>()
        serviceReplies[number] = ServiceSlot.Secret(rootId, waiter)
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_SECRET.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(key),
                    Value.none,
                    options,
                ),
                body = data,
                viewIndex = 5,
            )
        )
        return rt.awaitWaiter(callId, waiter)
    }

    suspend fun fileOp(
        callId: Long,
        action: Int,
        arg: String,
        data: ByteArray?,
        extra: Value,
    ): ServiceDataReply {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<ServiceDataReply>()
        serviceReplies[number] = when (action) {
            Abi.FILE_OPEN_PICKED -> ServiceSlot.FileOpenPicked(rootId, waiter)
            Abi.FILE_WATCH_START -> ServiceSlot.FileWatchStart(rootId, waiter)
            else -> ServiceSlot.File(rootId, waiter)
        }
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_FILE.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(arg),
                    Value.none,
                    extra,
                ),
                body = data,
                viewIndex = 5,
            )
        )
        return rt.awaitWaiter(callId, waiter)
    }

    fun emitClosePickedLease(leaseId: Long) {
        if (leaseId == 0L) return
        val number = rt.allocRequestId()
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_FILE.toDouble()),
                    Value.Number(Abi.SESSION.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(Abi.FILE_CLOSE_PICKED.toDouble()),
                    Value.Text(""),
                    Value.none,
                    Value.Number(leaseId.toDouble()),
                ),
                viewIndex = 5,
            )
        )
    }

    fun registerWatch(watchId: Long) {
        if (watchId != 0L && !watchers.containsKey(watchId)) {
            watchers[watchId] = WatchState()
        }
    }

    fun emitStopWatch(watchId: Long) {
        if (watchId == 0L) return
        watchers.remove(watchId)?.waiters?.finish(Result.success(null))
        val number = rt.allocRequestId()
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_FILE.toDouble()),
                    Value.Number(Abi.SESSION.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(Abi.FILE_WATCH_STOP.toDouble()),
                    Value.Text(""),
                    Value.none,
                    Value.Number(watchId.toDouble()),
                ),
                viewIndex = 5,
            )
        )
    }

    suspend fun nextWatchChange(callId: Long, watchId: Long): Files.Change? {
        rt.ensureTurnThread()
        val state = watchers[watchId] ?: return null
        if (state.queue.isNotEmpty()) return state.queue.removeFirst()
        return rt.awaitItem(state.waiters, state.queue, callId)
    }

    suspend fun bgOp(callId: Long, action: Int, taskId: String, extra: Value): Value {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<Value>()
        serviceReplies[number] = ServiceSlot.Bg(rootId, waiter)
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_BG.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(taskId),
                    extra,
                ),
            )
        )
        return rt.awaitWaiter(callId, waiter)
    }

    suspend fun platformMain(
        callId: Long,
        onCancel: (() -> Unit)? = null,
        invoke: (Int, Any?, Any?, Any?) -> Unit,
    ) {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<Unit>()
        val closureId = mainClosuresLock.withLock {
            val id = ++nextMainClosure
            mainClosures[id] = invoke
            id
        }
        serviceReplies[number] = ServiceSlot.PlatformMain(rootId, waiter, onCancel)
        val idBytes = ByteArray(8)
        for (i in 0 until 8) idBytes[i] = ((closureId ushr (i * 8)) and 0xffL).toByte()
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_PLATFORM_MAIN.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(0.0),
                ),
                body = idBytes,
                mainClosureId = closureId,
            )
        )
        rt.awaitWaiter(callId, waiter) {
            onCancel?.invoke()
            removeMainClosure(closureId)
        }
    }

    suspend fun packageCall(
        callId: Long,
        packageName: String,
        operation: String,
        args: Value,
        views: List<ByteArray>,
    ): PackageReplyRaw {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<PackageReplyRaw>()
        serviceReplies[number] = ServiceSlot.PackageCall(rootId, waiter)
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_PACKAGE_CALL.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Text(packageName),
                    Value.Text(operation),
                    args,
                    Value.List(emptyList()),
                ),
                extraViews = if (views.isEmpty()) null else views,
                extraViewsFieldIndex = if (views.isEmpty()) null else 6,
            )
        )
        return rt.awaitWaiter(callId, waiter)
    }

    suspend fun packageSubscribe(
        callId: Long,
        packageName: String,
        event: String,
        args: Value,
        views: List<ByteArray>,
    ): Long {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val subId = ++nextPkgSubId
        pkgSubs[subId] = PkgSubState(rootId)
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_PACKAGE_SUBSCRIBE.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(subId.toDouble()),
                    Value.Text(packageName),
                    Value.Text(event),
                    args,
                    Value.List(emptyList()),
                ),
                extraViews = if (views.isEmpty()) null else views,
                extraViewsFieldIndex = if (views.isEmpty()) null else 6,
            )
        )
        return subId
    }

    fun emitPackageUnsubscribe(subId: Long) {
        if (subId == 0L) return
        val st = pkgSubs.remove(subId) ?: return
        if (st.ended) return
        st.waiters.finish(Result.success(PkgEventItem.End))
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_PACKAGE_UNSUBSCRIBE.toDouble()),
                    Value.Number(subId.toDouble()),
                ),
            )
        )
    }

    suspend fun nextPackageEvent(callId: Long, subId: Long): PkgEventItem? {
        rt.ensureTurnThread()
        val st = pkgSubs[subId] ?: return null
        val item = st.queue.removeFirstOrNull() ?: return rt.awaitItem(st.waiters, st.queue, callId)
        if (st.ended && st.queue.isEmpty()) pkgSubs.remove(subId)
        return item
    }

    fun takeMainClosure(closureId: Long): ((Int, Any?, Any?, Any?) -> Unit)? =
        mainClosuresLock.withLock { mainClosures.remove(closureId) }

    fun removeMainClosure(closureId: Long) {
        mainClosuresLock.withLock { mainClosures.remove(closureId) }
    }

    fun flushDeferredCleanups() {
        if (!rt.shared.hasDeferredCleanups()) return
        for (subId in rt.shared.drainUnsubscribedLifeSubs()) {
            unsubscribeLifeOnTurnThread(subId)
        }
        for (tid in rt.shared.drainCancelledTimers()) {
            clearTimerOnTurnThread(tid)
        }
        for (taskId in rt.shared.drainEndedLifeTasks()) {
            emitEndLifeTask(taskId)
        }
        for (leaseId in rt.shared.drainClosedPickedLeases()) {
            emitClosePickedLease(leaseId)
        }
        for (watchId in rt.shared.drainStoppedWatches()) {
            emitStopWatch(watchId)
        }
        for (subId in rt.shared.drainUnsubscribedPackages()) {
            emitPackageUnsubscribe(subId)
        }
    }

    fun refuseRequest(request: Long, error: ExactError): Boolean {
        val slot = serviceReplies.remove(request) ?: return false
        slot.fail(error)
        return true
    }

    fun dropCall(callId: Long) {
        val dropErr = ExactError("E_CANCELLED", "the call was dropped")
        // Exact ends the subscriptions of a call that it dropped.
        for ((subId, st) in pkgSubs.filterValues { it.callId == callId }) {
            pkgSubs.remove(subId)
            st.waiters.finish(Result.success(PkgEventItem.End))
        }
        val tIter = timers.entries.iterator()
        while (tIter.hasNext()) {
            val e = tIter.next()
            val timerId = e.key
            val entry = e.value
            if (entry.first == callId) {
                tIter.remove()
                entry.second.cancelWith(dropErr)
                emitTimerClear(timerId)
            }
        }
        val sIter = serviceReplies.entries.iterator()
        while (sIter.hasNext()) {
            val e = sIter.next()
            if (e.value.callId == callId) {
                // Leave LifeTask, FileOpenPicked, and FileWatchStart in the map with their waiter
                // marked cancelled so a late host reply still triggers immediate OS cleanup!
                when (val slot = e.value) {
                    is ServiceSlot.LifeTask -> slot.waiter.cancelWith(dropErr)
                    is ServiceSlot.FileOpenPicked -> slot.waiter.cancelWith(dropErr)
                    is ServiceSlot.FileWatchStart -> slot.waiter.cancelWith(dropErr)
                    else -> {
                        sIter.remove()
                        slot.fail(dropErr)
                    }
                }
            }
        }
    }

    fun clearOnClose() {
        val cancelErr = CallCancelledException()
        for (entry in timers.values.toList()) {
            entry.second.cancelWith(cancelErr)
        }
        timers.clear()
        for (sub in lifeSubs.values) sub.waiters.finish(Result.success(null))
        lifeSubs.clear()
        for (w in watchers.values) w.waiters.finish(Result.success(null))
        watchers.clear()
        for (p in pkgSubs.values) p.waiters.finish(Result.success(PkgEventItem.End))
        pkgSubs.clear()
        for (slot in serviceReplies.values.toList()) {
            slot.fail(cancelErr)
        }
        serviceReplies.clear()
        mainClosuresLock.withLock { mainClosures.clear() }
    }

    fun hear(kind: Int, fields: List<Value>, views: List<IncomingView>): Boolean = when (kind) {
        Abi.EVENT_CLOCK -> {
            if (fields.size != 6) return false
            val ws = fields[1].whole ?: return false
            val wn = fields[2].whole ?: return false
            val ms = fields[3].whole ?: return false
            val mn = fields[4].whole ?: return false
            val words = (fields[5] as? Value.List)?.items ?: return false
            if (words.size != 8) return false
            val entropy = LongArray(8)
            for (i in 0 until 8) entropy[i] = words[i].whole ?: return false
            updateClock(ws, wn, ms, mn, entropy)
            true
        }
        Abi.EVENT_TIMER_FIRED -> {
            if (fields.size != 2) return false
            val tid = fields[1].whole ?: return false
            timers.remove(tid)?.second?.resolve(Result.success(Unit))
            true
        }
        Abi.EVENT_LIFE -> {
            if (fields.size != 3) return false
            val k = fields[1].wholeInt ?: return false
            val tid = fields[2].whole ?: return false
            if (k == Abi.LIFE_FOREGROUND) lifeState = LifeState.FOREGROUND
            else if (k == Abi.LIFE_BACKGROUND) lifeState = LifeState.BACKGROUND
            val ev = LifeEvent.fromWire(k, tid)
            if (ev != null) {
                for (sub in lifeSubs.values) {
                    if (!sub.waiters.give(ev)) sub.queue.addLast(ev)
                }
            }
            true
        }
        Abi.EVENT_LIFE_TASK_RESULT -> {
            if (fields.size != 7) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val taskId = fields[3].whole ?: return false
            val remOpt = fields[4] as? Value.Option ?: return false
            val remMs = if (remOpt.value != null) {
                remOpt.value.whole ?: return false
            } else {
                null
            }
            val code = fields[5].text ?: return false
            val msg = fields[6].text ?: return false
            val slot = serviceReplies.remove(req)
            if (slot != null) {
                if (slot is ServiceSlot.LifeTask) {
                    if (ok) {
                        if (slot.waiter.isWaiting()) {
                            if (!slot.waiter.resolve(Result.success(LifeTaskInfo(taskId, remMs))) &&
                                taskId != 0L
                            ) {
                                emitEndLifeTask(taskId)
                            }
                        } else if (taskId != 0L) {
                            emitEndLifeTask(taskId)
                        }
                    } else {
                        slot.waiter.resolve(Result.failure(ExactError(code, msg)))
                    }
                } else {
                    slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_SECRET_RESULT -> {
            if (fields.size != 7) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val optPlace = fields[3] as? Value.Option ?: return false
            var data: ByteArray? = null
            if (optPlace.value != null) {
                val place = optPlace.value.wholeInt ?: return false
                if (place < 0 || place >= views.size) return false
                val view = views[place]
                data = view.raw.copyAll(view.handle, view.length) ?: return false
            }
            val code = fields[5].text ?: return false
            val msg = fields[6].text ?: return false
            val slot = serviceReplies.remove(req)
            if (slot != null) {
                if (slot is ServiceSlot.Secret) {
                    val res = if (ok) Result.success(ServiceDataReply(data, fields[4]))
                    else Result.failure(ExactError(code, msg))
                    slot.waiter.resolve(res)
                } else {
                    slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_FILE_RESULT -> {
            if (fields.size != 7) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val optPlace = fields[3] as? Value.Option ?: return false
            var data: ByteArray? = null
            if (optPlace.value != null) {
                val place = optPlace.value.wholeInt ?: return false
                if (place < 0 || place >= views.size) return false
                val view = views[place]
                data = view.raw.copyAll(view.handle, view.length) ?: return false
            }
            val meta = fields[4]
            val code = fields[5].text ?: return false
            val msg = fields[6].text ?: return false
            val slot = serviceReplies.remove(req)
            if (slot != null) {
                when (slot) {
                    is ServiceSlot.File -> {
                        val res = if (ok) Result.success(ServiceDataReply(data, meta))
                        else Result.failure(ExactError(code, msg))
                        slot.waiter.resolve(res)
                    }
                    is ServiceSlot.FileOpenPicked -> {
                        if (ok && !slot.waiter.isWaiting()) {
                            cleanupPickedMeta(meta)
                        } else if (ok) {
                            if (!slot.waiter.resolve(Result.success(ServiceDataReply(data, meta)))) {
                                cleanupPickedMeta(meta)
                            }
                        } else {
                            slot.waiter.resolve(Result.failure(ExactError(code, msg)))
                        }
                    }
                    is ServiceSlot.FileWatchStart -> {
                        if (ok) {
                            val watchId = meta.whole ?: 0L
                            if (!slot.waiter.isWaiting()) {
                                if (watchId != 0L) emitStopWatch(watchId)
                            } else {
                                // Register before any later `EVENT_FILE_CHANGED` in this same batch.
                                if (watchId != 0L) registerWatch(watchId)
                                if (!slot.waiter.resolve(Result.success(ServiceDataReply(data, meta))) &&
                                    watchId != 0L
                                ) {
                                    emitStopWatch(watchId)
                                }
                            }
                        } else {
                            slot.waiter.resolve(Result.failure(ExactError(code, msg)))
                        }
                    }
                    else -> slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_FILE_CHANGED -> {
            if (fields.size != 4) return false
            val watchId = fields[1].whole ?: return false
            val changeCode = fields[2].wholeInt ?: return false
            val path = fields[3].text ?: return false
            val kind = Files.ChangeKind.fromWire(changeCode)
            if (kind != null) {
                val state = watchers[watchId]
                if (state != null) {
                    val change = Files.Change(kind, path)
                    if (!state.waiters.give(change)) state.queue.addLast(change)
                }
            }
            true
        }
        Abi.EVENT_BG_RESULT -> {
            if (fields.size != 6) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val code = fields[4].text ?: return false
            val msg = fields[5].text ?: return false
            val slot = serviceReplies.remove(req)
            if (slot != null) {
                if (slot is ServiceSlot.Bg) {
                    val res = if (ok) Result.success(fields[3])
                    else Result.failure(ExactError(code, msg))
                    slot.waiter.resolve(res)
                } else {
                    slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_PLATFORM_MAIN_RESULT -> {
            if (fields.size != 5) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val code = fields[3].text ?: return false
            val msg = fields[4].text ?: return false
            val slot = serviceReplies.remove(req)
            if (slot != null) {
                if (slot is ServiceSlot.PlatformMain) {
                    val res = if (ok) Result.success(Unit)
                    else Result.failure(ExactError(code, msg))
                    slot.waiter.resolve(res)
                } else {
                    slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_PACKAGE_RESULT -> {
            if (fields.size != 7) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val replyViews = readViewsList(fields[4], views) ?: return false
            val code = fields[5].text ?: return false
            val msg = fields[6].text ?: return false
            val slot = serviceReplies.remove(req)
            if (slot != null) {
                when (slot) {
                    is ServiceSlot.PackageCall -> {
                        val res = if (ok) {
                            Result.success(PackageReplyRaw(fields[3], replyViews))
                        } else {
                            Result.failure(ExactError(code, msg))
                        }
                        slot.waiter.resolve(res)
                    }
                    else -> slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_PACKAGE_EVENT -> {
            if (fields.size != 7) return false
            val subId = fields[1].whole ?: return false
            val evKind = fields[2].wholeInt ?: return false
            val evViews = readViewsList(fields[4], views) ?: return false
            val code = fields[5].text ?: return false
            val msg = fields[6].text ?: return false
            val st = pkgSubs[subId]
            if (st != null) {
                val item: PkgEventItem = when (evKind) {
                    Abi.PKG_EVENT_ITEM -> PkgEventItem.Item(fields[3], evViews)
                    Abi.PKG_EVENT_END -> PkgEventItem.End
                    Abi.PKG_EVENT_ERROR -> PkgEventItem.Failure(code, msg)
                    else -> return false
                }
                if (item is PkgEventItem.Item) {
                    if (!st.waiters.give(item)) st.queue.addLast(item)
                } else if (st.waiters.isEmpty()) {
                    st.ended = true
                    st.queue.addLast(item)
                } else {
                    pkgSubs.remove(subId)
                    st.waiters.finish(Result.success(item))
                }
            }
            true
        }
        Abi.EVENT_STREAM_DEMAND -> {
            if (fields.size != 3) return false
            val callId = fields[1].whole ?: return false
            val credits = fields[2].wholeInt ?: return false
            rt.streams[callId]?.grantDemand(credits)
            true
        }
        else -> false
    }

    private fun readViewsList(value: Value, views: List<IncomingView>): List<ByteArray>? {
        val places = (value as? Value.List)?.items ?: return null
        val out = ArrayList<ByteArray>(places.size)
        for (p in places) {
            val idx = p.wholeInt ?: return null
            if (idx < 0 || idx >= views.size) return null
            val v = views[idx]
            val bytes = v.raw.copyAll(v.handle, v.length) ?: return null
            out.add(bytes)
        }
        return out
    }

    private fun cleanupPickedMeta(meta: Value) {
        val fields = (meta as? Value.List)?.items ?: return
        val leaseId = fields.getOrNull(0)?.whole ?: 0L
        if (leaseId > 0L) emitClosePickedLease(leaseId)
        val fdOpt = fields.getOrNull(2) as? Value.Option
        val fdNum = fdOpt?.value?.number
        if (fdNum != null) {
            val fd = fdNum.toInt()
            if (fd >= 0) platformCloseFd(fd)
        }
    }
}

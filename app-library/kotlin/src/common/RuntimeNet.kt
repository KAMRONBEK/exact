// Per-opening networking runtime for streaming HTTP, uploads, background transfers, and
// WebSockets (LLP 1279 step 5b). Shared unchanged between JVM/Android and WebAssembly.
package exact.app

private const val HTTP_UPLOAD_CHUNK_BYTES = 256 * 1024
private const val WS_MAX_IN_FLIGHT_FRAMES = 64
private const val WS_MAX_IN_FLIGHT_BYTES = 256 * 1024

/** The body of one upload. Its sender may close it from any thread. */
internal class UploadChannelState {
    var requestId: Long? = null
    var wantBytes: Long = 0L
    val wantWaiters = WaiterQueue<Unit>()
    var closed: Boolean = false
    var eofSent: Boolean = false
    var failed: Http.Error? = null

    /** Ends every send, now and later, with [error]. */
    fun fail(error: Http.Error) {
        if (failed == null) failed = error
        wantWaiters.finish(Result.success(Unit))
    }
}

internal data class HttpHeadInfo(val status: Int, val headers: List<Http.Header>)

internal class HttpStreamState(
    val callId: Long,
    val progress: ((Http.Progress) -> Unit)?,
    val upload: UploadChannelState?,
    /** True while Exact owes a chunk. It sends the first one of a streamed reply unasked. */
    var readInFlight: Boolean,
) {
    var head: Result<HttpHeadInfo>? = null
    val headWaiters = WaiterQueue<HttpHeadInfo>()
    val chunks = ArrayDeque<ByteArray>()
    val chunkWaiters = WaiterQueue<ByteArray?>()
    var done: Boolean = false
    var error: Http.Error? = null
    var fileDone: Long? = null
    val fileWaiters = WaiterQueue<Long>()

    /** Ends the request, and every wait on it, with [error]. */
    fun fail(error: Http.Error) {
        if (head == null) head = Result.failure(error)
        if (this.error == null) this.error = error
        done = true
        finishWaiters(error)
        upload?.fail(error)
    }

    fun finishWaiters(error: Throwable) {
        headWaiters.finish(Result.failure(error))
        chunkWaiters.finish(Result.failure(error))
        fileWaiters.finish(Result.failure(error))
    }

    /** Ends the upload of a request that is over. */
    fun endUpload() {
        if (upload == null || upload.eofSent) return
        upload.fail(
            Http.Error(
                Http.ErrorKind.OTHER,
                "the reply ended before the request body was sent",
                "E_CLOSED",
            )
        )
    }
}

internal data class WsOpenedInfo(val protocol: String, val headers: List<Http.Header>)

internal class WsSocketState(val callId: Long) {
    /** Null while the socket connects. An open one no longer ends with the call that asked for it. */
    var opened: Result<WsOpenedInfo>? = null
    val openWaiters = WaiterQueue<WsOpenedInfo>()
    val messages = ArrayDeque<Socket.Message>()
    val recvWaiters = WaiterQueue<Socket.Message?>()
    var readPending = false
    var nextSeq: Long = 0L
    val pendingSends = LinkedHashMap<Long, Int>()
    var pendingSendBytes: Int = 0
    val sendWaiters = WaiterQueue<Unit>()
    var sendError: Socket.Error? = null
    var closeSent: Boolean = false
    var closed: Socket.CloseInfo? = null
    val closeWaiters = WaiterQueue<Socket.CloseInfo>()
    var failed: Socket.Error? = null

    /** Ends the socket, and every wait on it, with [error]. */
    fun fail(error: Socket.Error) {
        if (opened == null) opened = Result.failure(error)
        if (failed == null) failed = error
        finishWaiters(error)
    }

    fun finishWaiters(error: Throwable) {
        openWaiters.finish(Result.failure(error))
        recvWaiters.finish(Result.failure(error))
        sendWaiters.finish(Result.failure(error))
        closeWaiters.finish(Result.failure(error))
    }
}

private class TransferSubState {
    val queue = ArrayDeque<Http.TransferEvent>()
    val waiters = WaiterQueue<Http.TransferEvent?>()
}

internal class NetRuntime(private val rt: Runtime) {
    private val httpStreams = LinkedHashMap<Long, HttpStreamState>()
    private val sockets = LinkedHashMap<Long, WsSocketState>()
    private var nextSocketId: Long = 0L
    private var nextTransferSubId: Long = 0L
    private val transferSubs = LinkedHashMap<Long, TransferSubState>()

    // --- Streaming HTTP & File Responses ---

    suspend fun httpOpenStream(callId: Long, request: Http.Request): Http.StreamReply {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val (reqId, st) = startHttpOpen(
            callId = callId,
            request = request,
            responseSpec = Value.List(listOf(Value.Number(Abi.HTTP_RESPONSE_STREAM.toDouble()))),
            streamed = true,
        )
        val head = awaitHttpHead(callId, reqId, st)
        return Http.StreamReply(rt, rt.shared, reqId, st, head.status, head.headers)
    }

    suspend fun httpSaveToFile(callId: Long, request: Http.Request, path: String): Http.FileReply {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val (reqId, st) = startHttpOpen(
            callId = callId,
            request = request,
            responseSpec = Value.List(
                listOf(Value.Number(Abi.HTTP_RESPONSE_FILE.toDouble()), Value.Text(path))
            ),
            streamed = false,
        )
        val head = awaitHttpHead(callId, reqId, st)
        val written = awaitHttpFileDone(callId, reqId, st)
        return Http.FileReply(head.status, head.headers, written)
    }

    private fun startHttpOpen(
        callId: Long,
        request: Http.Request,
        responseSpec: Value,
        streamed: Boolean,
    ): Pair<Long, HttpStreamState> {
        val rootId = rt.rootCallIdOf(callId)
        val reqId = rt.allocRequestId()
        var uploadState: UploadChannelState? = null
        var inlineBody: ByteArray? = null
        val bodySpec: Value = when (val src = request.bodySource) {
            HttpBodySource.None -> Value.List(listOf(Value.Number(Abi.HTTP_BODY_NONE.toDouble())))
            is HttpBodySource.Bytes -> {
                inlineBody = src.bytes
                Value.List(listOf(Value.Number(Abi.HTTP_BODY_BYTES.toDouble()), Value.Number(0.0)))
            }
            is HttpBodySource.Stream -> {
                val up = src.stream.state
                if (up.requestId != null) {
                    throw Http.Error(Http.ErrorKind.INVALID_INPUT, "bodyStream was already attached to a request")
                }
                up.requestId = reqId
                uploadState = up
                val lenVal = src.stream.length?.let { Value.some(Value.Number(it.toDouble())) } ?: Value.none
                Value.List(listOf(Value.Number(Abi.HTTP_BODY_STREAM.toDouble()), lenVal))
            }
            is HttpBodySource.File -> Value.List(
                listOf(
                    Value.Number(Abi.HTTP_BODY_FILE.toDouble()),
                    Value.Text(src.path),
                    Value.Number((src.offset ?: 0L).toDouble()),
                    src.length?.let { Value.some(Value.Number(it.toDouble())) } ?: Value.none,
                )
            )
        }
        val encodedTimeout = when (val t = request.timeout) {
            Http.Timeout.Idle -> Value.none
            Http.Timeout.None -> Value.some(Value.Number(0.0))
            is Http.Timeout.Milliseconds -> Value.some(Value.Number(t.ms.toDouble()))
        }
        val st = HttpStreamState(rootId, request.progressHandler, uploadState, streamed)
        httpStreams[reqId] = st
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = reqId,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_HTTP_OPEN.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(reqId.toDouble()),
                    Value.Text(request.method),
                    Value.Text(request.url),
                    encodeExactHeaders(request.headers),
                    bodySpec,
                    responseSpec,
                    encodedTimeout,
                    Value.Bool(request.progressHandler != null),
                ),
                body = inlineBody,
                httpOpenBody = inlineBody != null,
            )
        )
        if (uploadState != null && uploadState.closed && !uploadState.eofSent) {
            uploadState.eofSent = true
            emitHttpBodyChunk(reqId, null, eof = true)
        }
        return Pair(reqId, st)
    }

    private suspend fun awaitHttpHead(
        callId: Long,
        reqId: Long,
        st: HttpStreamState,
    ): HttpHeadInfo {
        st.head?.let { return it.getOrThrow() }
        return awaitOrCancel(st.headWaiters, callId, reqId)
    }

    private suspend fun awaitHttpFileDone(
        callId: Long,
        reqId: Long,
        st: HttpStreamState,
    ): Long {
        st.fileDone?.let { return it }
        st.error?.let { throw it }
        return awaitOrCancel(st.fileWaiters, callId, reqId)
    }

    /** Waits for what only this task can use, so the request ends when the task stops waiting. */
    private suspend fun <T> awaitOrCancel(
        queue: WaiterQueue<T>,
        callId: Long,
        reqId: Long,
    ): T = try {
        rt.awaitIn(queue, callId) { rt.shared.scheduleHttpCancel(reqId) }
    } catch (t: Throwable) {
        cancelHttpOnTurnThread(reqId)
        throw t
    }

    suspend fun httpNextChunk(callId: Long, reqId: Long, st: HttpStreamState): ByteArray? {
        rt.ensureTurnThread()
        st.chunks.removeFirstOrNull()?.let { return it }
        st.error?.let { throw it }
        if (st.done) return null
        rt.checkNotCancelled(callId)
        askHttpRead(reqId, st)
        return rt.awaitItem(st.chunkWaiters, st.chunks, callId)
    }

    suspend fun httpSendBody(callId: Long, up: UploadChannelState, data: ByteArray) {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        var offset = 0
        while (offset < data.size) {
            up.failed?.let { throw it }
            if (up.closed || up.eofSent) {
                throw Http.Error(
                    Http.ErrorKind.INVALID_INPUT, "upload body stream is closed", "E_INVALID"
                )
            }
            val reqId = up.requestId
            if (reqId == null || up.wantBytes <= 0L) {
                rt.awaitIn(up.wantWaiters, callId)
                continue
            }
            val avail = minOf(up.wantBytes, HTTP_UPLOAD_CHUNK_BYTES.toLong()).toInt().coerceAtLeast(1)
            val take = minOf(avail, data.size - offset)
            val chunk = if (offset == 0 && take == data.size) {
                data
            } else {
                data.copyOfRange(offset, offset + take)
            }
            up.wantBytes = (up.wantBytes - take.toLong()).coerceAtLeast(0L)
            emitHttpBodyChunk(reqId, chunk, eof = false)
            offset += take
        }
    }

    private fun askHttpRead(reqId: Long, st: HttpStreamState) {
        if (st.readInFlight) return
        st.readInFlight = true
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_HTTP_READ.toDouble()),
                    Value.Number(reqId.toDouble()),
                ),
            )
        )
    }

    private fun emitHttpBodyChunk(reqId: Long, chunk: ByteArray?, eof: Boolean) {
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = reqId,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_HTTP_BODY_CHUNK.toDouble()),
                    Value.Number(reqId.toDouble()),
                    Value.none,
                    Value.Bool(eof),
                ),
                body = chunk,
                viewIndex = 2,
            )
        )
    }

    fun cancelHttpOnTurnThread(reqId: Long) {
        val st = httpStreams.remove(reqId) ?: return
        st.fail(Http.Error(Http.ErrorKind.CANCELLED, "HTTP stream cancelled"))
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_HTTP_CANCEL.toDouble()),
                    Value.Number(reqId.toDouble()),
                ),
            )
        )
    }

    fun sendBodyEofOnTurnThread(up: UploadChannelState) {
        // A send that still waits finds the body closed.
        up.wantWaiters.finish(Result.success(Unit))
        val reqId = up.requestId ?: return
        if (up.eofSent || !httpStreams.containsKey(reqId)) return
        up.eofSent = true
        emitHttpBodyChunk(reqId, null, eof = true)
    }

    // --- Background Transfers ---

    suspend fun transferOp(callId: Long, action: Int, transferId: String, extra: Value): Value {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val number = rt.allocRequestId()
        val waiter = Waiter<Value>()
        rt.services.registerSlot(number, ServiceSlot.Transfer(rootId, waiter))
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = number,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_TRANSFER.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(number.toDouble()),
                    Value.Number(action.toDouble()),
                    Value.Text(transferId),
                    extra,
                ),
            )
        )
        return try {
            rt.awaitWaiter(callId, waiter)
        } catch (e: ExactError) {
            throw Http.Error.fromTransfer(e)
        }
    }

    fun subscribeTransfers(): Long {
        val subId = ++nextTransferSubId
        transferSubs[subId] = TransferSubState()
        return subId
    }

    fun unsubscribeTransferOnTurnThread(subId: Long) {
        val sub = transferSubs.remove(subId) ?: return
        sub.waiters.finish(Result.success(null))
    }

    suspend fun nextTransferEvent(callId: Long, subId: Long): Http.TransferEvent? {
        rt.ensureTurnThread()
        val sub = transferSubs[subId] ?: return null
        return sub.queue.removeFirstOrNull() ?: rt.awaitItem(sub.waiters, sub.queue, callId)
    }

    // --- WebSockets ---

    suspend fun wsConnect(
        callId: Long,
        url: String,
        headers: List<Http.Header>,
        protocols: List<String>,
    ): Socket {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        val rootId = rt.rootCallIdOf(callId)
        val sid = ++nextSocketId
        val st = WsSocketState(rootId)
        sockets[sid] = st
        rt.enqueueWork(
            WorkItem(
                call = rootId,
                request = sid,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_WS_CONNECT.toDouble()),
                    Value.Number(rootId.toDouble()),
                    Value.Number(sid.toDouble()),
                    Value.Text(url),
                    encodeExactHeaders(headers),
                    Value.List(protocols.map { Value.Text(it) }),
                ),
            )
        )
        val opened = try {
            rt.awaitIn(st.openWaiters, callId) { rt.shared.scheduleWsClose(sid) }
        } catch (t: Throwable) {
            closeWsOnTurnThread(sid)
            throw t
        }
        return Socket(rt, rt.shared, sid, opened.protocol, opened.headers, st)
    }

    suspend fun wsSend(
        callId: Long,
        sid: Long,
        st: WsSocketState,
        kind: Int,
        payload: ByteArray,
    ) {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        while (true) {
            st.failed?.let { throw it }
            st.sendError?.let { throw it }
            if (st.closed != null || st.closeSent) {
                throw Socket.Error(Http.ErrorKind.NO_CONNECTION, "WebSocket is closed")
            }
            val withinFrames = st.pendingSends.size < WS_MAX_IN_FLIGHT_FRAMES
            val withinBytes = st.pendingSends.isEmpty() ||
                st.pendingSendBytes + payload.size <= WS_MAX_IN_FLIGHT_BYTES
            if (withinFrames && withinBytes) break
            rt.awaitIn(st.sendWaiters, callId)
        }
        val seq = ++st.nextSeq
        st.pendingSends[seq] = payload.size
        st.pendingSendBytes += payload.size
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = sid,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_WS_SEND.toDouble()),
                    Value.Number(sid.toDouble()),
                    Value.Number(seq.toDouble()),
                    Value.Number(kind.toDouble()),
                    Value.none,
                ),
                body = if (payload.isEmpty()) null else payload,
                viewIndex = 4,
            )
        )
    }

    suspend fun wsFlush(callId: Long, st: WsSocketState) {
        rt.ensureTurnThread()
        rt.checkNotCancelled(callId)
        while (st.pendingSends.isNotEmpty()) {
            st.failed?.let { throw it }
            st.sendError?.let { throw it }
            if (st.closed != null) {
                throw Socket.Error(Http.ErrorKind.NO_CONNECTION, "WebSocket closed while flushing")
            }
            rt.awaitIn(st.sendWaiters, callId)
        }
        st.sendError?.let { throw it }
    }

    suspend fun wsRecv(callId: Long, sid: Long, st: WsSocketState): Socket.Message? {
        rt.ensureTurnThread()
        if (st.messages.isNotEmpty()) return st.messages.removeFirst()
        st.failed?.let { throw it }
        if (st.closed != null) return null
        rt.checkNotCancelled(callId)
        askWsRead(sid, st)
        return rt.awaitItem(st.recvWaiters, st.messages, callId)
    }

    suspend fun wsClose(
        callId: Long,
        sid: Long,
        st: WsSocketState,
        code: Int,
        reason: String,
    ): Socket.CloseInfo {
        rt.ensureTurnThread()
        st.closed?.let { return it }
        st.failed?.let { throw it }
        rt.checkNotCancelled(callId)
        try {
            wsFlush(callId, st)
        } catch (_: Socket.Error) {
            // What could not be sent does not keep the socket open.
        }
        st.closed?.let { return it }
        st.failed?.let { throw it }
        emitWsClose(sid, st, code, reason)
        return rt.awaitIn(st.closeWaiters, callId)
    }

    fun closeWsOnTurnThread(sid: Long) {
        val st = sockets[sid] ?: return
        emitWsClose(sid, st, 1000, "")
    }

    private fun askWsRead(sid: Long, st: WsSocketState) {
        if (st.readPending || st.failed != null || st.closed != null || st.messages.isNotEmpty()) return
        st.readPending = true
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_WS_READ.toDouble()),
                    Value.Number(sid.toDouble()),
                ),
            )
        )
    }

    private fun emitWsClose(sid: Long, st: WsSocketState, code: Int, reason: String) {
        if (st.closeSent) return
        st.closeSent = true
        rt.enqueueWork(
            WorkItem(
                call = Abi.SESSION,
                request = null,
                fields = mutableListOf(
                    Value.Number(Abi.WORK_WS_CLOSE.toDouble()),
                    Value.Number(sid.toDouble()),
                    Value.Number(code.toDouble()),
                    Value.Text(reason),
                ),
            )
        )
    }

    // --- Cleanup, Wasm Refusals, and Event Dispatch ---

    fun flushDeferredCleanups() {
        if (!rt.shared.hasDeferredCleanups()) return
        for (reqId in rt.shared.drainCancelledHttp()) {
            cancelHttpOnTurnThread(reqId)
        }
        for (up in rt.shared.drainHttpBodyEofs()) {
            sendBodyEofOnTurnThread(up)
        }
        for (sid in rt.shared.drainClosedSockets()) {
            closeWsOnTurnThread(sid)
        }
        for (subId in rt.shared.drainUnsubscribedTransfers()) {
            unsubscribeTransferOnTurnThread(subId)
        }
    }

    fun refuseWork(item: WorkItem, code: String, why: String): Boolean {
        val kind = item.fields.firstOrNull()?.wholeInt ?: return false
        val req = item.request ?: return false
        return when (kind) {
            Abi.WORK_HTTP_OPEN, Abi.WORK_HTTP_BODY_CHUNK -> {
                val st = httpStreams.remove(req) ?: return false
                st.fail(Http.Error(Http.ErrorKind.INVALID_INPUT, why, code))
                true
            }
            Abi.WORK_WS_CONNECT, Abi.WORK_WS_SEND -> {
                val st = sockets.remove(req) ?: return false
                st.fail(Socket.Error(Http.ErrorKind.INVALID_INPUT, why))
                true
            }
            else -> false
        }
    }

    fun dropCall(callId: Long) {
        // Exact stops the requests of a call that it dropped, but not its sockets.
        val httpErr = Http.Error(Http.ErrorKind.CANCELLED, "the call that sent it was dropped")
        for ((reqId, st) in httpStreams.filterValues { it.callId == callId }) {
            httpStreams.remove(reqId)
            st.fail(httpErr)
        }
        val wsErr = Socket.Error(
            Http.ErrorKind.CANCELLED, "the call that opened the WebSocket was dropped"
        )
        for ((sid, st) in sockets.filterValues { it.callId == callId && it.opened == null }) {
            sockets.remove(sid)
            emitWsClose(sid, st, 1000, "")
            st.fail(wsErr)
        }
    }

    fun clearOnClose() {
        val cancelErr = CallCancelledException()
        for (st in httpStreams.values) {
            st.done = true
            st.finishWaiters(cancelErr)
            st.upload?.wantWaiters?.finish(Result.failure(cancelErr))
        }
        httpStreams.clear()
        for (st in sockets.values) st.finishWaiters(cancelErr)
        sockets.clear()
        for (sub in transferSubs.values) sub.waiters.finish(Result.success(null))
        transferSubs.clear()
    }

    fun hearNet(kind: Int, fields: List<Value>, views: List<IncomingView>): Boolean = when (kind) {
        Abi.EVENT_HTTP_HEAD -> {
            if (fields.size != 4) return false
            val req = fields[1].whole ?: return false
            val status = fields[2].wholeInt ?: return false
            if (status < 0 || status > 0xffff) return false
            val headers = decodeExactHeaders(fields[3]) ?: return false
            val st = httpStreams[req]
            if (st != null) {
                val info = Result.success(HttpHeadInfo(status, headers))
                st.head = info
                st.headWaiters.finish(info)
            }
            true
        }
        Abi.EVENT_HTTP_CHUNK -> {
            if (fields.size != 4) return false
            val req = fields[1].whole ?: return false
            val optPlace = fields[2] as? Value.Option ?: return false
            val done = fields[3].bool ?: return false
            var bytes: ByteArray? = null
            if (optPlace.value != null) {
                val place = optPlace.value.wholeInt ?: return false
                if (place < 0 || place >= views.size) return false
                val view = views[place]
                bytes = view.raw.copyAll(view.handle, view.length) ?: return false
            }
            val st = if (done) httpStreams.remove(req) else httpStreams[req]
            if (st != null) {
                st.readInFlight = false
                if (bytes != null && bytes.isNotEmpty() && !st.chunkWaiters.give(bytes)) {
                    st.chunks.addLast(bytes)
                }
                if (done) {
                    st.done = true
                    st.chunkWaiters.finish(Result.success(null))
                    st.endUpload()
                } else if (!st.chunkWaiters.isEmpty()) {
                    askHttpRead(req, st)
                }
            }
            true
        }
        Abi.EVENT_HTTP_BODY_WANT -> {
            if (fields.size != 3) return false
            val req = fields[1].whole ?: return false
            val maxBytes = fields[2].whole ?: return false
            val up = httpStreams[req]?.upload
            if (up != null) {
                up.wantBytes += maxBytes
                up.wantWaiters.finish(Result.success(Unit))
            }
            true
        }
        Abi.EVENT_HTTP_FILE_DONE -> {
            if (fields.size != 3) return false
            val req = fields[1].whole ?: return false
            val written = fields[2].whole ?: return false
            val st = httpStreams.remove(req)
            if (st != null) {
                st.fileDone = written
                st.done = true
                st.fileWaiters.finish(Result.success(written))
                st.endUpload()
            }
            true
        }
        Abi.EVENT_HTTP_PROGRESS -> {
            if (fields.size != 5) return false
            val req = fields[1].whole ?: return false
            val dir = fields[2].whole ?: return false
            val done = fields[3].whole ?: return false
            val totalOpt = fields[4] as? Value.Option ?: return false
            val total = if (totalOpt.value != null) {
                totalOpt.value.whole ?: return false
            } else {
                null
            }
            httpStreams[req]?.progress?.invoke(Http.Progress(dir == 0L, done, total))
            true
        }
        Abi.EVENT_HTTP_FAILED -> {
            if (fields.size != 4) return false
            val req = fields[1].whole ?: return false
            val kindCode = fields[2].wholeInt ?: return false
            val reason = fields[3].text ?: return false
            httpStreams.remove(req)?.fail(Http.Error.fromWire(kindCode, reason))
            true
        }
        Abi.EVENT_TRANSFER_RESULT -> {
            if (fields.size != 6) return false
            val req = fields[1].whole ?: return false
            val ok = fields[2].bool ?: return false
            val code = fields[4].text ?: return false
            val msg = fields[5].text ?: return false
            val slot = rt.services.takeSlot(req)
            if (slot != null) {
                if (slot is ServiceSlot.Transfer) {
                    val res = if (ok) Result.success(fields[3]) else Result.failure(ExactError(code, msg))
                    slot.waiter.resolve(res)
                } else {
                    slot.fail(ExactError("E_PROTOCOL", "mismatched service reply"))
                }
            }
            true
        }
        Abi.EVENT_TRANSFER_EVENT -> {
            if (fields.size != 9) return false
            val tid = fields[1].text ?: return false
            val evKind = fields[2].wholeInt ?: return false
            val bytesDone = fields[3].whole ?: return false
            val totalOpt = fields[4] as? Value.Option ?: return false
            val bytesTotal = if (totalOpt.value != null) totalOpt.value.whole ?: return false else null
            val statusOpt = fields[5] as? Value.Option ?: return false
            val status = if (statusOpt.value != null) statusOpt.value.wholeInt ?: return false else null
            val errOpt = fields[6] as? Value.Option ?: return false
            val errMsg = if (errOpt.value != null) errOpt.value.text ?: return false else null
            val headers = decodeExactHeaders(fields[7]) ?: return false
            val bodyOpt = fields[8] as? Value.Option ?: return false
            val body = if (bodyOpt.value != null) {
                val b64 = bodyOpt.value.text ?: return false
                decodeExactBase64(b64) ?: return false
            } else {
                null
            }
            val ev = Http.TransferEvent.fromWire(
                tid, evKind, bytesDone, bytesTotal, status, errMsg, headers, body
            )
            if (ev != null) {
                for (sub in transferSubs.values) {
                    if (!sub.waiters.give(ev)) sub.queue.addLast(ev)
                }
            }
            true
        }
        Abi.EVENT_WS_OPENED -> {
            if (fields.size != 4) return false
            val sid = fields[1].whole ?: return false
            val proto = fields[2].text ?: return false
            val headers = decodeExactHeaders(fields[3]) ?: return false
            val st = sockets[sid]
            if (st != null) {
                val info = Result.success(WsOpenedInfo(proto, headers))
                st.opened = info
                st.openWaiters.finish(info)
            }
            true
        }
        Abi.EVENT_WS_MESSAGE -> {
            if (fields.size != 4) return false
            val sid = fields[1].whole ?: return false
            val msgKind = fields[2].wholeInt ?: return false
            val optPlace = fields[3] as? Value.Option ?: return false
            val payload: ByteArray = if (optPlace.value != null) {
                val place = optPlace.value.wholeInt ?: return false
                if (place < 0 || place >= views.size) return false
                val view = views[place]
                view.raw.copyAll(view.handle, view.length) ?: return false
            } else {
                ByteArray(0)
            }
            val st = sockets[sid]
            if (st != null) {
                st.readPending = false
                fun deliver(kind: Int, bytes: ByteArray): Boolean {
                    val msg = when (kind) {
                        Abi.WS_TEXT -> try {
                            Socket.Message.Text(bytes.decodeToString(throwOnInvalidSequence = true))
                        } catch (_: Exception) {
                            sockets.remove(sid)
                            emitWsClose(sid, st, 1007, "invalid UTF-8")
                            st.fail(Socket.Error(Http.ErrorKind.PROTOCOL, "WebSocket text frame is not valid UTF-8"))
                            return true
                        }
                        Abi.WS_BINARY -> Socket.Message.Binary(bytes)
                        Abi.WS_PING -> Socket.Message.Ping(bytes)
                        Abi.WS_PONG -> Socket.Message.Pong(bytes)
                        else -> return false
                    }
                    if (!st.recvWaiters.give(msg)) st.messages.addLast(msg)
                    return true
                }
                if (msgKind != 0 && !deliver(msgKind, payload)) return false
                var at = if (msgKind == 0) 0 else payload.size
                while (at < payload.size && st.failed == null) {
                    if (payload.size - at < 5) return false
                    val kind = payload[at++].toInt()
                    var size = 0
                    for (i in 0..3) size = size or ((payload[at++].toInt() and 255) shl (8 * i))
                    if (size !in 0..(payload.size - at)) return false
                    if (!deliver(kind, payload.copyOfRange(at, at + size))) return false
                    at += size
                }
                if (!st.recvWaiters.isEmpty()) askWsRead(sid, st)
            }
            true
        }
        Abi.EVENT_WS_SENT -> {
            if (fields.size != 5) return false
            val sid = fields[1].whole ?: return false
            val seq = fields[2].whole ?: return false
            val ok = fields[3].bool ?: return false
            val reason = fields[4].text ?: return false
            val st = sockets[sid]
            if (st != null) {
                val len = st.pendingSends.remove(seq)
                if (len != null) {
                    st.pendingSendBytes = (st.pendingSendBytes - len).coerceAtLeast(0)
                }
                if (!ok && st.sendError == null) {
                    st.sendError = Socket.Error(Http.ErrorKind.NO_CONNECTION, reason)
                }
                st.sendWaiters.finish(Result.success(Unit))
            }
            true
        }
        Abi.EVENT_WS_CLOSED -> {
            if (fields.size != 5) return false
            val sid = fields[1].whole ?: return false
            val code = fields[2].wholeInt ?: return false
            if (code < 0 || code > 0xffff) return false
            val reason = fields[3].text ?: return false
            val clean = fields[4].bool ?: return false
            val st = sockets.remove(sid)
            if (st != null) {
                val info = Socket.CloseInfo(code, reason, clean)
                if (st.opened == null) {
                    val openErr = Socket.Error(
                        Http.ErrorKind.NO_CONNECTION,
                        "WebSocket closed before opening ($code: $reason)",
                    )
                    st.opened = Result.failure(openErr)
                    st.openWaiters.finish(Result.failure(openErr))
                }
                st.closed = info
                st.recvWaiters.finish(Result.success(null))
                st.sendWaiters.finish(Result.success(Unit))
                st.closeWaiters.finish(Result.success(info))
            }
            true
        }
        Abi.EVENT_WS_FAILED -> {
            if (fields.size != 6) return false
            val sid = fields[1].whole ?: return false
            val kindCode = fields[2].wholeInt ?: return false
            val reason = fields[3].text ?: return false
            val statusOpt = fields[4] as? Value.Option ?: return false
            val status = if (statusOpt.value != null) statusOpt.value.wholeInt ?: return false else null
            val headers = decodeExactHeaders(fields[5]) ?: return false
            sockets.remove(sid)?.fail(Socket.Error.fromWire(kindCode, reason, status, headers))
            true
        }
        else -> false
    }
}

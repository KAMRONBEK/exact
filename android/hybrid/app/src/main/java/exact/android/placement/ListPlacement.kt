package exact.android

import java.nio.ByteBuffer
import kotlin.math.round

internal const val LIST_PLACEMENT = true

// Without list placement the scene inherits the selected scroll snap base directly.
open class PlacementOwner : KeyboardOwner() {
    internal val placements = ListPlacement()
}

internal fun SceneState.shownScrollY(node: SceneNode) =
    keyboardMotion.shownScrollY(node, if (node.placesAcross) node.scrollY else placements.shown(this, node, node.scrollY))

// The offset, the range and the size of a list along the axis of its rows.
private inline var SceneNode.along: Float
    get() = if (placesAcross) scrollX else scrollY
    set(value) = if (placesAcross) scrollX = value else scrollY = value
private inline val SceneNode.maximum: Float get() = if (placesAcross) maxScrollX else maxScrollY

private inline val SceneNode.fromRight: Boolean get() = RTL_STRIP && placesAcross && leftward
private inline val SceneNode.listEnd: Float get() = if (fromRight) 0f else maximum

internal fun SceneState.reportLists(above: List<Int>) = placements.report(this, above)

internal object PlacementNative {
    @JvmStatic external fun scale(h: Long, density: Float)
    @JvmStatic external fun answer(
        h: Long, revision: Long, node: Int, generation: Int,
        sequence: Int, epoch: Int, run: Int, applied: Float, offset: Float, cancelled: Boolean, now: Long,
    )
    @JvmStatic external fun scroll(
        h: Long, revision: Long, node: Int, generation: Int,
        offset: Float, maximum: Float, live: Boolean, completed: Boolean, now: Long,
    )
}

/** Capture the shown target before posting to the owner. A pooled SceneNode can already
 * represent a different mount when the owner takes the message. */
internal data class ListReport(
    val revision: Long, val id: Int, val generation: Int, val offset: Float, val maximum: Float,
    val live: Boolean = false, val completed: Boolean = false, val resting: Boolean = false,
    val sequence: Int? = null, val epoch: Int = 0, val run: Int = 0,
    val applied: Float = 0f, val cancelled: Boolean = false,
) {
    fun send(h: Long, now: Long) {
        if (sequence == null) {
            PlacementNative.scroll(h, revision, id, generation, offset, maximum, live, completed, now)
        } else {
            PlacementNative.answer(h, revision, id, generation, sequence, epoch, run, applied, offset, cancelled, now)
        }
    }

    /** The offsets between which core needs no report, or an empty range if it needs each. A new
     * scene carries the interval of its lists, so there is none then. A report that waits for a
     * scene on its way must take back the interval of an older offset. */
    fun quiet(h: Long, outcome: DrainOutcome): FloatArray? {
        if (outcome == DrainOutcome.DELTA) return null
        val range = floatArrayOf(Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY)
        Native.quietInterval(h, id, range)
        return range
    }
}

/** The offset that the app wrote along the axis of the list's rows. */
private fun ScrollRequest.along(list: SceneNode) = if (list.placesAcross) left else top

internal class ListPlacement {
    private data class Request(
        val sequence: Int, val epoch: Int, val kind: Int, val run: Int, val total: Float,
        val shownShift: Double? = null,
    )

    private object RestOnCommit

    private class OldRow(val generation: Int, val start: Float, val size: Float)

    private class MovedRow(val at: Float, val now: Float, val visible: Boolean)

    private class Mount(val generation: Int) {
        var viewport = 0f
        var before: HashMap<Int, OldRow>? = null
        var offset = 0f
        var written: Float? = null
        var latest = 0
        var epoch = 0
        var gesture: Any? = null
        var scrolled = false
        var run = 0
        var applied = 0f
        var request: Request? = null
        var maximum: Float? = null
        var liveReport: ListReport? = null
        // The last position sent during a gesture.
        var reported = 0f
        var restReport: ListReport? = null
        val holding get() = gesture != null || restReport != null

        fun current(next: Request?): Request? =
            if (next != null && Integer.compareUnsigned(next.sequence, latest) <= 0) request else next

        // A gesture begun since keeps the rows on screen if the request
        // says how far they moved.
        fun ends(request: Request) =
            request.kind == 0 && (request.run == 0 || Integer.compareUnsigned(request.epoch, epoch) >= 0)

        private fun remainder(request: Request) =
            request.total.toDouble() - if (run == request.run) applied else 0f

        fun unapplied(request: Request) = request.shownShift ?: remainder(request)

        fun held() = request?.takeUnless(::ends)?.let(::unapplied) ?: 0.0

        // At delivery the reader can be looking at different rows from
        // those at publication. A grouped slot can stand still while rows move in its card.
        fun resolve(scene: SceneState, list: SceneNode, next: Request): Request {
            if (!holding || ends(next) || Integer.compareUnsigned(next.sequence, latest) <= 0) return next
            val held = held()
            // Bounds already moved the offset with the right edge. Compare the old
            // visible rows with the old clip before applying that movement again.
            val rtl = list.fromRight
            val start = ((if (rtl) offset else list.along) + held).coerceAtLeast(0.0)
            // Core keeps a reader at the start there. Without a shift from Core
            // the rows on screen at the start are the ones it knows about.
            // A trip to the end shifts no rows while the finger rests.
            val known = request?.takeUnless(::ends)?.let(::remainder) ?: 0.0
            if (rtl && list.along + held >= list.maximum && remainder(next) == known) {
                return next.copy(shownShift = held)
            }
            if (!rtl && start <= 0 && remainder(next) == known) return next.copy(shownShift = start - list.along)
            val rows = ArrayList<MovedRow>()
            fun visit(id: Int, oldStart: Float, newStart: Float, levels: Int) {
                val row = scene.nodes[id] ?: return
                if (row.children.isEmpty()) return
                val prior = before?.get(id)
                if (prior == null && row.mountedAt == scene.revision) return
                if (prior != null && prior.generation != row.generation) return
                val now = if (list.placesAcross) row.x else row.y
                val at = oldStart + (prior?.start ?: now)
                val size = prior?.size ?: if (list.placesAcross) row.width else row.height
                if (size <= 0 || at >= start + 2 * viewport || at + size <= start - viewport) return
                if (levels > 0) {
                    for (child in row.children) visit(child, at, newStart + now, levels - 1)
                    return
                }
                val visible = at < start + viewport && at + size > start
                if (rtl) rows += MovedRow(at + size, newStart + now + row.width, visible)
                else rows += MovedRow(at, newStart + now, visible)
            }
            // Grouped lists add a slot, section and card above each row wrapper. Only wrappers
            // with children count. Spacers are empty and nested content moves with its row.
            val levels = if (next.kind == 2) 3 else 0
            for (id in list.children) visit(id, 0f, 0f, levels)
            rows.sortBy { if (rtl) -it.at else it.at }
            // A first row that stands while Core moved the reader is a "Loading…" row with a page
            // behind it.
            if (remainder(next) != 0.0 && rows.firstOrNull()?.let { it.now == it.at } == true) rows.removeAt(0)
            val shown = rows.indices.filter { rows[it].visible }
            if (shown.isEmpty()) {
                if (next.kind == 2) return next
                val old = before ?: return next
                if (old.values.none { it.start < start + viewport && it.start + it.size > start }) return next
            }
            // The reader's row is the first visible one that still stands between its old
            // neighbours. A row that a reorder takes away does not carry the reader along.
            fun ordered(a: Float, b: Float) = if (rtl) a > b else a < b
            val row = shown.firstOrNull { i ->
                (i == 0 || ordered(rows[i - 1].now, rows[i].now)) &&
                    (i == rows.lastIndex || ordered(rows[i].now, rows[i + 1].now))
            } ?: shown.firstOrNull()
            val shift = row?.let { round((rows[it].now - rows[it].at) * 64) / 64.0 } ?: 0.0
            val resize = if (rtl) list.width - viewport else 0f
            return next.copy(shownShift = start - list.along + shift - resize)
        }
    }

    private val mounts = HashMap<Int, Mount>()
    private var incoming: Map<Int, Pair<Int, Request?>>? = null
    private var renewals = SceneNode.EMPTY_INTS
    private var recovering = false
    private var sessionGeneration = 0
    private lateinit var send: (ListReport) -> Unit
    private lateinit var moved: (SceneNode) -> Unit

    /** Notes where a row is before the scene moves or removes it. */
    fun remember(scene: SceneState, node: SceneNode, retiring: Boolean = false) {
        if (node.children.isEmpty() || mounts.isEmpty()) return
        var parent = node.parentId
        var levels = 0
        while (parent !in mounts && levels < 3) {
            parent = scene.nodes[parent]?.parentId ?: return
            levels++
        }
        val state = mounts[parent] ?: return
        if (!state.holding || (retiring && levels > 0)) return
        val across = LIST_STRIP && scene.nodes[parent]?.placesAcross == true
        val start = if (across) node.x else node.y
        val size = if (across) node.width else node.height
        // Scrolling recycles offscreen wrappers without editing the rows.
        if (retiring) {
            val shown = state.offset + state.held()
            if (start + size <= shown || start >= shown + state.viewport) return
        }
        val rows = state.before ?: HashMap<Int, OldRow>().also { state.before = it }
        rows[node.id] = OldRow(node.generation, start, size)
    }

    /** Decode a complete set, including mounts whose previous request was withdrawn.
     * Commit only after the rest of the publication has passed validation. */
    fun read(scene: SceneState, buf: ByteBuffer, renewed: IntArray = SceneNode.EMPTY_INTS) {
        val next = LinkedHashMap<Int, Pair<Int, Request?>>()
        if (::send.isInitialized || (buf.remaining() >= 4 && buf.getInt(buf.position()) == 0x504c5845)) {
            check(buf.remaining() >= 8 && buf.int == 0x504c5845) { "Invalid EXLP header" }
            val count = buf.int
            check(count in 0..(buf.remaining() / 12)) { "Invalid EXLP mount count" }
            repeat(count) {
                check(buf.remaining() >= 12)
                val id = buf.int
                val generation = buf.int
                val node = scene.nodes[id]
                check(node != null && node.isScrollable && node.generation == generation && id !in next)
                // Restore before native views read their positions. Never mutate the accepted mount here.
                if (recovering && sessionGeneration == scene.generation && id !in renewed) {
                    val state = mounts[id]
                    if (state?.generation == generation) {
                        val position = scene.scrollRequests?.get(id)
                        if (position != null) {
                            val written = position.along(node)
                            val writes = written != null && written != state.written
                            if (node.placesAcross) position.writeX = writes else position.writeY = writes
                        }
                        if (position == null || !(if (node.placesAcross) position.writeX else position.writeY)) {
                            node.along = state.offset
                        }
                    }
                }
                val sequence = buf.int
                val request = if (sequence == 0) null else {
                    check(buf.remaining() >= 16)
                    val epoch = buf.int
                    val kind = buf.int
                    val run = buf.int
                    val total = buf.float
                    check(total.isFinite() && (kind == 0 && (run != 0 || total == 0f) || kind in 1..2 && run != 0))
                    val nextRequest = Request(sequence, epoch, kind, run, total)
                    val state = mounts[id]
                    if (state?.generation == generation && id !in renewed && sessionGeneration == scene.generation) {
                        state.resolve(scene, node, nextRequest)
                    } else nextRequest
                }
                next[id] = generation to request
            }
        }
        incoming = next
        renewals = renewed
    }

    // A refused incremental delta clears the node pool. The next whole scene
    // restores each surviving mount without replaying its answered sequence.
    fun resetOnDecodeFailure() {
        incoming = null
        for (state in mounts.values) state.before = null
        recovering = true
    }

    // Native sheets route authored scroll writes before commit. The decoded
    // set is complete, so a missing row already means the list left placement.
    fun owns(node: SceneNode) = incoming?.let { it[node.id]?.first == node.generation }
        ?: (mounts[node.id]?.generation == node.generation)

    // Core has already moved the rows and their quiet interval. Keep the gesture
    // and its reports in platform coordinates until the placement settles.
    // The gesture can have yet to reach the [offset] along the list.
    fun shown(scene: SceneState, node: SceneNode, offset: Float): Float {
        val state = mounts[node.id] ?: return offset
        if (!state.holding || state.generation != node.generation) return offset
        // Native views project the incoming scene before commit.
        val rows = incoming
        val request = if (rows == null) state.request else {
            if (sessionGeneration != scene.generation || node.id in renewals) return offset
            state.current(rows[node.id]?.second)
        }
        if (request == null) return offset
        // A pinned End can supersede a translated prepend while its rest
        // report is in flight. Draw the destination until the native write.
        if (state.ends(request)) {
            return if (state.restReport != null && request.epoch == state.epoch) node.listEnd else offset
        }
        return (offset + state.unapplied(request)).toFloat().coerceIn(0f, node.maximum)
    }

    private fun translating(node: SceneNode): Mount? = mounts[node.id]?.takeIf {
        val request = it.request
        it.generation == node.generation && it.holding && request != null && !it.ends(request)
    }

    // Translate the measured end back into gesture coordinates. A simultaneous
    // shrink below the anchor must also leave a stationary finger in place.
    fun gestureMax(node: SceneNode): Float {
        val state = translating(node) ?: return node.maximum
        return (node.maximum - state.held()).toFloat().coerceAtLeast(node.along)
    }

    // The first row is above the gesture's own start after a prepend and
    // below it after a removal.
    fun gestureMin(node: SceneNode): Float = translating(node)?.let { -it.held().toFloat() } ?: 0f

    fun attach(deliver: (ListReport) -> Unit, invalidate: (SceneNode) -> Unit) {
        send = deliver
        moved = invalidate
    }

    fun commit(scene: SceneState) {
        val rows = incoming ?: return
        if (sessionGeneration != scene.generation) {
            mounts.clear()
            sessionGeneration = scene.generation
        }
        for (id in renewals) mounts.remove(id)
        mounts.keys.retainAll(rows.keys)
        for ((id, row) in rows) {
            val state = mounts[id]?.takeIf { it.generation == row.first }
                ?: Mount(row.first).also { mounts[id] = it }
            state.before = null
            val node = scene.nodes.getValue(id)
            state.viewport = if (node.placesAcross) node.width else node.height
            state.written = scene.scrollRequests?.get(id)?.along(node)
            val request = state.current(row.second)
            if (request != null) state.latest = request.sequence
            state.request = request
        }
        // A placement can reveal a field and scroll another list synchronously.
        // Reconcile every request before any canvas can report a movement.
        incoming = null
        recovering = false
        for (id in rows.keys) {
            val node = scene.nodes.getValue(id)
            val state = mounts.getValue(id)
            val wrote = scene.wroteScroll(id, node.placesAcross)
            if (state.gesture != null && state.gesture !== RestOnCommit && wrote && state.offset != node.along) {
                move(scene, node, force = false)
            }
            // A step back from the first row must move the rows at once.
            if (!wrote && (!node.fromRight || state.holding) && node.along < gestureMin(node)) {
                node.along = gestureMin(node)
                state.offset = node.along
            }
            // A bounds change moves the gesture with the right edge even without a touch event.
            if (node.fromRight && state.holding) state.offset = node.along
            if (state.gesture === RestOnCommit) rest(scene, id, RestOnCommit)
            else settle(scene, node, state, wrote)
        }
    }

    private fun reportedOffset(node: SceneNode, minimum: Float, maximum: Float): Float {
        val offset = node.along.coerceIn(minimum, maximum)
        return if (node.fromRight) offset - minimum else offset
    }

    private fun report(scene: SceneState, node: SceneNode): ListReport {
        val minimum = gestureMin(node)
        val maximum = gestureMax(node)
        // Core subtracts the reported offset from the right edge before adding the
        // pending displacement. Measure both from the same translated left edge.
        val end = if (node.fromRight) (node.maximum - minimum).coerceAtLeast(0f) else maximum
        return ListReport(scene.revision, node.id, node.generation, reportedOffset(node, minimum, maximum), end)
    }

    // Acknowledgements carry no range. Core uses the scene's own right edge.
    private fun ListReport.gesture(node: SceneNode, epoch: Int, resting: Boolean = false) =
        copy(sequence = 0, epoch = epoch, resting = resting, offset = if (node.fromRight) node.along else offset)

    fun begin(scene: SceneState, id: Int, gesture: Any) {
        val node = scene.nodes[id] ?: return
        val state = mounts[id]?.takeIf { it.generation == node.generation } ?: return
        state.liveReport = null
        state.restReport = null
        state.gesture = gesture
        state.scrolled = false
        state.epoch++
        val start = report(scene, node)
        state.reported = start.offset
        send(start.gesture(node, state.epoch))
    }

    private fun sendLive(state: Mount, position: ListReport) {
        val report = position.copy(live = true)
        state.liveReport = report
        state.reported = report.offset
        send(report)
    }

    fun move(scene: SceneState, node: SceneNode, force: Boolean): Boolean {
        val state = mounts[node.id]?.takeIf { it.generation == node.generation } ?: return false
        // Accessibility and reorder steps are discrete user scrolls.
        val discrete = state.gesture == null
        if (discrete) begin(scene, node.id, node)
        if (state.offset != node.along) state.scrolled = true
        state.offset = node.along
        if (discrete) {
            rest(scene, node.id, node)
        } else if (state.liveReport == null &&
            shouldWakeForScroll(shown(scene, node, node.along), node.quietLo, node.quietHi, force)
        ) {
            sendLive(state, report(scene, node))
        }
        return true
    }

    /** Core keeps a list's rows in place if a picture loads above the position it knows.
     * Report one that a drag held back if the picture is before the screen. */
    fun report(scene: SceneState, above: List<Int>) {
        for ((id, state) in mounts) {
            val list = scene.nodes[id]?.takeIf { it.generation == state.generation && state.gesture != null } ?: continue
            val start = shown(scene, list, list.along)
            val passed = above.any { picture ->
                var row = scene.nodes[picture]
                while (row != null && row.parentId != id) row = scene.nodes[row.parentId]
                row != null && when {
                    list.fromRight -> row.x + row.width > start + list.width
                    list.placesAcross -> row.x < start
                    else -> row.y < start
                }
            }
            val position = report(scene, list)
            if (passed && position.offset != state.reported) sendLive(state, position)
        }
    }

    fun delivered(scene: SceneState, report: ListReport, quiet: FloatArray? = null) {
        val state = mounts[report.id] ?: return
        if (quiet != null) {
            scene.nodes[report.id]?.takeIf { it.generation == report.generation }?.let {
                it.quietLo = quiet[0]
                it.quietHi = quiet[1]
            }
        }
        when {
            state.restReport === report -> state.restReport = null
            state.liveReport === report -> state.liveReport = null
            else -> return
        }
        val node = scene.nodes[report.id]?.takeIf { it.generation == state.generation } ?: return
        if (report.resting) {
            // A recovery or publication under way will settle the surviving mount.
            if (!recovering && incoming == null) settle(scene, node, state)
        } else if (reportedOffset(node, gestureMin(node), gestureMax(node)) != report.offset) {
            // Recheck any motion during delivery against the new quiet interval.
            move(scene, node, force = false)
        }
    }

    fun rest(scene: SceneState, id: Int, gesture: Any?) {
        val state = mounts[id] ?: return
        if (gesture == null || state.gesture !== gesture) return
        // A sheet can stop a fling before the batch revoking its correction commits.
        // A finger can also lift while a refused delta has left the node pool empty.
        if (recovering || incoming != null) {
            state.gesture = RestOnCommit
            return
        }
        val node = scene.nodes[id] ?: return
        if (node.generation != state.generation) return
        val last = report(scene, node)
        state.gesture = null
        state.liveReport = null
        // The owner can withdraw the run on any live sample or on the last
        // report. Wait for the UI to receive that decision, even on an empty drain.
        val finish = last.gesture(node, state.epoch, resting = true)
        state.restReport = finish
        send(last.copy(live = state.scrolled, completed = state.scrolled))
        send(finish)
    }

    private fun settle(scene: SceneState, node: SceneNode, state: Mount, wrote: Boolean = false) {
        val request = state.request
        if (state.restReport != null && request != null) return
        val cancelled = request != null && state.ends(request) && Integer.compareUnsigned(request.epoch, state.epoch) < 0
        if (state.gesture != null && !cancelled) return
        val maximum = node.maximum
        val previous = state.maximum
        state.maximum = maximum
        val old = node.along
        if (state.gesture == null) {
            val proposed = when {
                cancelled || request == null -> old
                state.ends(request) -> node.listEnd
                else -> (old + state.unapplied(request)).toFloat()
            }
            val target = proposed.coerceIn(0f, maximum)
            if (target != proposed) node.inputToken?.scroll?.let {
                if (node.placesAcross) it.x = 0.0 else it.y = 0.0
            }
            if (request != null && request.run != 0) {
                state.run = request.run
                state.applied = request.total
            }
            if (old != target) node.along = target
        }
        val stationary = state.offset == node.along && old == node.along
        state.offset = node.along
        if (!wrote && request == null && stationary && previous == maximum) return
        val observed = report(scene, node)
        if (request != null) {
            state.request = null
            send(observed.copy(sequence = request.sequence, epoch = state.epoch,
                run = state.run, applied = state.applied, cancelled = cancelled))
        }
        // Acknowledge before reporting the observed position so core recognises the echo.
        if (!cancelled || old != node.along) send(observed)
        // Retire the request before a field reveal can call back into placement.
        if (old != node.along) moved(node)
    }
}

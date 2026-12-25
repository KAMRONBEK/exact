package exact.android

import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val LIST_PLACEMENT = true

// Without list placement the scene inherits the selected scroll snap base directly.
open class PlacementOwner : KeyboardOwner() {
    internal val placements = ListPlacement()
}

internal fun SceneState.shownScrollY(node: SceneNode) =
    keyboardMotion.shownScrollY(node, placements.shownScrollY(this, node))

internal object PlacementNative {
    @JvmStatic external fun scale(h: Long, density: Float)
    @JvmStatic external fun answer(
        h: Long, revision: Long, node: Int, generation: Int,
        sequence: Int, epoch: Int, run: Int, applied: Float, offset: Float, cancelled: Boolean,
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
            PlacementNative.answer(h, revision, id, generation, sequence, epoch, run, applied, offset, cancelled)
        }
    }
}

internal class ListPlacement {
    private data class Request(
        val sequence: Int, val epoch: Int, val end: Boolean, val run: Int, val total: Float,
        val shownShift: Double? = null,
    )

    private object RestOnCommit

    private class OldRow(val generation: Int, val y: Float, val height: Float)

    private class Mount(val generation: Int) {
        var viewport = 0f
        var before: HashMap<Int, OldRow>? = null
        var offset = 0f
        var top: Float? = null
        var latest = 0
        var epoch = 0
        var gesture: Any? = null
        var scrolled = false
        var run = 0
        var applied = 0f
        var request: Request? = null
        var maximum: Float? = null
        var liveReport: ListReport? = null
        var restReport: ListReport? = null
        val holding get() = gesture != null || restReport != null

        fun current(next: Request?): Request? =
            if (next != null && Integer.compareUnsigned(next.sequence, latest) <= 0) request else next

        // A gesture begun since keeps the rows on screen if the request
        // says how far they moved.
        fun ends(request: Request) =
            request.end && (request.run == 0 || Integer.compareUnsigned(request.epoch, epoch) >= 0)

        private fun remainder(request: Request) =
            request.total.toDouble() - if (run == request.run) applied else 0f

        fun unapplied(request: Request) = request.shownShift ?: remainder(request)

        fun held() = request?.takeUnless(::ends)?.let(::unapplied) ?: 0.0

        // At delivery the reader can be looking at different rows from
        // those at publication. Only a new correction needs a vote.
        fun resolve(scene: SceneState, list: SceneNode, next: Request): Request {
            if (!holding || ends(next) || Integer.compareUnsigned(next.sequence, latest) <= 0) return next
            val held = held()
            val start = (list.scrollY + held).coerceAtLeast(0.0)
            // Core keeps a reader at the start there. Without a shift from Core
            // the rows on screen at the start are the ones it knows about.
            // A trip to the end shifts no rows while the finger rests.
            val known = request?.takeUnless(::ends)?.let(::remainder) ?: 0.0
            if (start <= 0 && remainder(next) == known) return next.copy(shownShift = start - list.scrollY)
            val votes = HashMap<Int, Int>()
            var count = 0
            var top = Float.POSITIVE_INFINITY
            var first = 0
            for (id in list.children) {
                val row = scene.nodes[id] ?: continue
                if (row.children.isEmpty()) continue
                val prior = before?.get(id)
                if (prior == null && row.mountedAt == scene.revision) continue
                if (prior != null && prior.generation != row.generation) continue
                val y = prior?.y ?: row.y
                val h = prior?.height ?: row.height
                if (h <= 0 || y >= start + viewport || y + h <= start) continue
                val delta = row.y - y
                val shift = (abs(delta) * 64).roundToInt() * if (delta < 0) -1 else 1
                if (y < top) {
                    top = y
                    first = shift
                }
                votes[shift] = (votes[shift] ?: 0) + 1
                count++
            }
            if (count == 0) {
                val old = before ?: return next
                if (old.values.none { it.y < start + viewport && it.y + it.height > start }) return next
            }
            val shift = votes.entries.firstOrNull { it.value > count / 2 }?.key ?: first
            return next.copy(shownShift = start - list.scrollY + shift / 64.0)
        }
    }

    private val mounts = HashMap<Int, Mount>()
    private var incoming: Map<Int, Pair<Int, Request?>>? = null
    private var renewals = SceneNode.EMPTY_INTS
    private var recovering = false
    private var sessionGeneration = 0
    private lateinit var send: (ListReport) -> Unit
    private lateinit var moved: (SceneNode) -> Unit

    fun remember(node: SceneNode, y: Float, height: Float, retiring: Boolean = false) {
        val state = mounts[node.parentId] ?: return
        if (!state.holding || node.children.isEmpty()) return
        // Scrolling recycles offscreen wrappers without editing the rows.
        if (retiring) {
            val start = state.offset + state.held()
            if (y + height <= start || y >= start + state.viewport) return
        }
        val rows = state.before ?: HashMap<Int, OldRow>().also { state.before = it }
        rows[node.id] = OldRow(node.generation, y, height)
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
                        if (position != null) position.writeY = position.top != null && position.top != state.top
                        if (position?.writeY != true) node.scrollY = state.offset
                    }
                }
                val sequence = buf.int
                val request = if (sequence == 0) null else {
                    check(buf.remaining() >= 16)
                    val epoch = buf.int
                    val kind = buf.int
                    val run = buf.int
                    val total = buf.float
                    check(total.isFinite() && (kind == 0 && (run != 0 || total == 0f) || kind == 1 && run != 0))
                    val nextRequest = Request(sequence, epoch, kind == 0, run, total)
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
    fun shownScrollY(scene: SceneState, node: SceneNode): Float {
        val state = mounts[node.id] ?: return node.scrollY
        if (!state.holding || state.generation != node.generation) return node.scrollY
        // Native views project the incoming scene before commit.
        val rows = incoming
        val request = if (rows == null) state.request else {
            if (sessionGeneration != scene.generation || node.id in renewals) return node.scrollY
            state.current(rows[node.id]?.second)
        }
        if (request == null) return node.scrollY
        // A pinned End can supersede a translated prepend while its rest
        // report is in flight. Draw the destination until the native write.
        if (state.ends(request)) {
            return if (state.restReport != null && request.epoch == state.epoch) node.maxScrollY else node.scrollY
        }
        return (node.scrollY + state.unapplied(request)).toFloat().coerceIn(0f, node.maxScrollY)
    }

    private fun translating(node: SceneNode): Mount? = mounts[node.id]?.takeIf {
        val request = it.request
        it.generation == node.generation && it.holding && request != null && !it.ends(request)
    }

    // Translate the measured end back into gesture coordinates. A simultaneous
    // shrink below the anchor must also leave a stationary finger in place.
    fun gestureMaxY(node: SceneNode): Float {
        val state = translating(node) ?: return node.maxScrollY
        return (node.maxScrollY - state.held()).toFloat().coerceAtLeast(node.scrollY)
    }

    // The first row is above the gesture's own start after a prepend and
    // below it after a removal.
    fun gestureMinY(node: SceneNode): Float = translating(node)?.let { -it.held().toFloat() } ?: 0f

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
            state.viewport = scene.nodes.getValue(id).height
            state.top = scene.scrollRequests?.get(id)?.top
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
            val wroteTop = scene.wroteScroll(id, false)
            if (state.gesture != null && state.gesture !== RestOnCommit && wroteTop && state.offset != node.scrollY) {
                move(scene, node, force = false)
            }
            // A step back from the first row must move the rows at once.
            if (!wroteTop && node.scrollY < gestureMinY(node)) {
                node.scrollY = gestureMinY(node)
                state.offset = node.scrollY
            }
            if (state.gesture === RestOnCommit) rest(scene, id, RestOnCommit)
            else settle(scene, node, state, wroteTop)
        }
    }

    private fun report(scene: SceneState, node: SceneNode): ListReport {
        val maximum = gestureMaxY(node)
        return ListReport(scene.revision, node.id, node.generation, node.scrollY.coerceIn(gestureMinY(node), maximum), maximum)
    }

    fun begin(scene: SceneState, id: Int, gesture: Any) {
        val node = scene.nodes[id] ?: return
        val state = mounts[id]?.takeIf { it.generation == node.generation } ?: return
        state.liveReport = null
        state.restReport = null
        state.gesture = gesture
        state.scrolled = false
        state.epoch++
        send(report(scene, node).copy(sequence = 0, epoch = state.epoch))
    }

    fun move(scene: SceneState, node: SceneNode, force: Boolean): Boolean {
        val state = mounts[node.id]?.takeIf { it.generation == node.generation } ?: return false
        // Accessibility and reorder steps are discrete user scrolls.
        val discrete = state.gesture == null
        if (discrete) begin(scene, node.id, node)
        if (state.offset != node.scrollY) state.scrolled = true
        state.offset = node.scrollY
        if (discrete) {
            rest(scene, node.id, node)
        } else if (state.liveReport == null &&
            shouldWakeForScroll(shownScrollY(scene, node), node.quietLo, node.quietHi, force)
        ) {
            val report = report(scene, node).copy(live = true)
            state.liveReport = report
            send(report)
        }
        return true
    }

    fun delivered(scene: SceneState, report: ListReport) {
        val state = mounts[report.id] ?: return
        when {
            state.restReport === report -> state.restReport = null
            state.liveReport === report -> state.liveReport = null
            else -> return
        }
        val node = scene.nodes[report.id]?.takeIf { it.generation == state.generation } ?: return
        if (report.resting) {
            // A recovery or publication under way will settle the surviving mount.
            if (!recovering && incoming == null) settle(scene, node, state)
        } else if (node.scrollY.coerceIn(gestureMinY(node), gestureMaxY(node)) != report.offset) {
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
        val finish = last.copy(sequence = 0, epoch = state.epoch, resting = true)
        state.restReport = finish
        send(last.copy(live = state.scrolled, completed = state.scrolled))
        send(finish)
    }

    private fun settle(scene: SceneState, node: SceneNode, state: Mount, wroteTop: Boolean = false) {
        val request = state.request
        if (state.restReport != null && request != null) return
        val cancelled = request != null && state.ends(request) && Integer.compareUnsigned(request.epoch, state.epoch) < 0
        if (state.gesture != null && !cancelled) return
        val maximum = node.maxScrollY
        val previous = state.maximum
        state.maximum = maximum
        val old = node.scrollY
        if (state.gesture == null) {
            val target = when {
                cancelled || request == null -> old
                state.ends(request) -> maximum
                else -> (old + state.unapplied(request)).toFloat()
            }.coerceIn(0f, maximum)
            if (request != null && request.run != 0) {
                state.run = request.run
                state.applied = request.total
            }
            if (old != target) node.scrollY = target
        }
        val stationary = state.offset == node.scrollY && old == node.scrollY
        state.offset = node.scrollY
        if (!wroteTop && request == null && stationary && previous == maximum) return
        val observed = report(scene, node)
        if (request != null) {
            state.request = null
            send(observed.copy(sequence = request.sequence, epoch = state.epoch,
                run = state.run, applied = state.applied, cancelled = cancelled))
        }
        // Acknowledge before reporting the observed position so core recognises the echo.
        if (!cancelled || old != node.scrollY) send(observed)
        // Retire the request before a field reveal can call back into placement.
        if (old != node.scrollY) moved(node)
    }
}

package exact.android

import android.view.View
import java.nio.ByteBuffer

internal const val MOTION_RESULTS = true

/** `"EXMA"`, before the tickets and elements of the motions that actions await in a scene. */
private const val AWAITED_MAGIC = 0x45584D41

/** A reveal and a motion answer with the same event. */
private const val MOTION_END = 61

private const val EXIT = "exit"

/** After a track that has come to its end. */
private const val ENDED = " ended"

open class MotionResultsOwner : ShortcutOwner() {
    internal var motionResults: MotionResults? = null
}

/** Tells the app when a motion that `motion("id", then=action)` awaits has ended (LLP 1172.012 E13). */
internal class MotionResults(
    private val scene: SceneState,
    private val page: ExactCanvasView,
    private val sheet: (SceneNode) -> ExactCanvasView?,
) {
    /** What one update starts on an element. [before] is what the element already played. */
    private class Awaited(val ticket: Int, val id: Int, val before: Set<String>, var start: String?) {
        /** Null until every change of the update is in. */
        var left: Set<String>? = null
        var outcome: String? = null
        var ended = 0L

        fun end(how: String, revision: Long) {
            outcome = how
            ended = revision
        }
    }

    private val awaited = ArrayList<Awaited>()
    private var pending = emptyList<Awaited>()
    /** The revision that every player has heard of. */
    private var shown = 0L
    private val frame = Runnable(::advance)

    /** The old tree still identifies each element's canvas and layout target. */
    fun begin(tickets: List<Pair<Int, Int>>) {
        look()
        if (tickets.isNotEmpty()) pending = tickets.map { (ticket, id) ->
            // Lengthening a finished animation keeps its name and rank. A transition can start anew.
            val before = tracks(id).mapNotNullTo(HashSet()) {
                when {
                    it == EXIT -> null
                    it.startsWith('@') || it.startsWith("gesture @") -> it.removeSuffix(ENDED)
                    else -> it
                }
            }
            Awaited(ticket, id, before, start(id))
        }
    }

    fun reset() {
        page.removeCallbacks(frame)
        pending = emptyList()
        // The recovered scene must release the engine's tickets for earlier, accepted updates.
        for (motion in awaited) if (motion.outcome == null) motion.end("cancelled", shown)
    }

    fun detach(canvas: ExactCanvasView) {
        if (canvas !== page) return
        reset()
        awaited.clear()
        scene.motionResults = null
    }

    /** Every change of the update is in. */
    fun settle() {
        shown = scene.revision
        if (pending.isNotEmpty()) {
            awaited.addAll(pending)
            pending = emptyList()
        }
        if (awaited.isEmpty()) return
        for (motion in awaited) if (motion.outcome == null) {
            val playing = tracks(motion.id)
            val left = motion.left
            // A new explicit start replaces the box's animations. Clearing the start lets them continue.
            val start = start(motion.id)
            val restart = start != null && start != motion.start
            motion.start = start
            if (left == null) {
                motion.left = playing.filterTo(HashSet()) {
                    !it.endsWith(ENDED) && (it !in motion.before || restart && it.startsWith('@'))
                }
            } else if (left.any {
                // The engine forgets a replaced exit. A track can also end during this update.
                (restart && it.startsWith('@')) || (it != EXIT && it !in playing && it + ENDED !in playing)
            }) {
                motion.end("cancelled", shown)
            }
        }
        look()
        schedule(page)
    }

    /** Android can run a posted frame while the window is hidden and cannot take focus. */
    fun schedule(canvas: ExactCanvasView) {
        if (canvas !== page || awaited.isEmpty()) return
        page.removeCallbacks(frame)
        if (page.windowVisibility == View.VISIBLE) page.postOnAnimation(frame)
    }

    /** The frame before this one has shown the last pose of each motion that had ended by then. */
    private fun advance() {
        if (page.windowVisibility != View.VISIBLE) return
        val root = scene.roots.firstOrNull()?.let(scene.nodes::get)
        val done = if (root == null) emptyList() else awaited.filter { it.outcome != null }
        awaited.removeAll(done)
        look()
        if (awaited.isNotEmpty()) page.postOnAnimation(frame)
        if (root != null) for (motion in done) {
            page.onGestureCommit(motion.ended, root.id, root.generation, MOTION_END, "${motion.ticket} ${motion.outcome}")
        }
    }

    private fun look() {
        for (motion in awaited) if (motion.outcome == null) {
            val left = motion.left?.intersect(tracks(motion.id)) ?: continue
            motion.left = left
            if (left.isEmpty()) motion.end("finished", shown)
        }
    }

    private fun start(id: Int): String? {
        if (!ANIMATION_START) return null
        val node = scene.nodes[id] ?: return null
        return (sheet(node) ?: page).gestures.animationStart(id)
    }

    /** What the element plays, and with [ENDED] what it has played to the end. */
    private fun tracks(id: Int): Set<String> {
        val node = scene.nodes[id]
        val tracks = if (node == null) mutableSetOf() else (sheet(node) ?: page).gestures.motionTracks(id).toMutableSet()
        // Only the layout player advances the clock and applies its sample.
        if (LAYOUT_MOTION && node != null) {
            val box = "layout ${node.x} ${node.y} ${node.width} ${node.height}"
            tracks.add(if (node.animatingLayout) box else box + ENDED)
        }
        if (EXIT_MOTION && scene.exits.plays(id)) tracks.add(EXIT)
        return tracks
    }
}

internal fun SceneState.readAwaited(buf: ByteBuffer) {
    val results = motionResults
    if (buf.remaining() < 8 || buf.getInt(buf.position()) != AWAITED_MAGIC) return results?.begin(emptyList()) ?: Unit
    buf.int
    val count = buf.int
    check(count in 1..buf.remaining() / 8) { "invalid EXMA count" }
    val tickets = List(count) { buf.int to buf.int }
    checkNotNull(results) { "no canvas follows the motions" }.begin(tickets)
}

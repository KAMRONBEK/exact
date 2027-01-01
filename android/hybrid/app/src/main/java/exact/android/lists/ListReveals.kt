package exact.android

import android.widget.OverScroller
import java.nio.ByteBuffer
import kotlin.math.roundToInt

internal const val LIST_REVEALS = true
private val SceneNode.windowedScroll: Boolean get() = scrollFlags.toInt() and 128 != 0

private fun aligned(
    current: Float, port: Float, low: Float, high: Float,
    start: Float, end: Float, alignment: Int,
): Float {
    val spare = (port - (high - low)).coerceAtLeast(0f)
    val scale = if (start + end > spare) spare / (start + end) else 1f
    val lo = low - start * scale
    val hi = high + end * scale
    return when (alignment) {
        0 -> lo
        1 -> (lo + hi - port) / 2f
        2 -> hi - port
        else -> {
            val before = lo < current
            val after = hi > current + port
            if (before == after) current else if (before == (hi - lo <= port)) lo else hi - port
        }
    }
}

// Where a box is in its parent, with its CSS translation and its column in a split view.
private fun SceneState.placedX(node: SceneNode) = node.x + transforms.dx(node) + (columnOf(node.id)?.colX ?: 0f)
private fun SceneState.placedY(node: SceneNode) = node.y + transforms.dy(node)

private class RowReveal(
    val id: Int,
    val generation: Int,
    val block: Int,
    val inline: Int,
    val offset: Float?,
    val edges: Map<Int, FloatArray>,
) {
    // Resolve the complete chain before moving anything. A hidden outer scroller
    // must not let an inner view move under a closed dialog or a retired route. Null when hidden.
    fun steps(scene: SceneState, root: Int, settled: Boolean = false): List<ListStep>? {
        val row = scene.nodes[id] ?: return null
        // An empty box still has a place, such as the spacer above the first row (CSSOM View).
        if (row.generation != generation) return null
        val margin = edges[id]
        val before = margin?.get(3) ?: 0f
        val above = margin?.get(0) ?: 0f
        var x = scene.placedX(row) - before
        var y = scene.placedY(row) - above
        val width = (row.width + before + (margin?.get(1) ?: 0f)).coerceAtLeast(0f)
        val height = (row.height + above + (margin?.get(2) ?: 0f)).coerceAtLeast(0f)
        val steps = ArrayList<ListStep>()
        val attached = scene.walkScrollChain(row, root) { node ->
            if (node !== row) {
                if (node.isScrollable && node.inert) {
                    x -= node.scrollX
                    y -= node.scrollY
                } else if (node.isScrollable && (offset == null || steps.isEmpty())) {
                    if (node.width <= 0f || node.height <= 0f) return null
                    val padding = edges[node.id]
                    val across = node.canScrollX && !node.canScrollY
                    val left = when {
                        offset == null -> aligned(node.scrollX, node.width, x, x + width,
                            padding?.get(3) ?: 0f, padding?.get(1) ?: 0f, inline)
                        RTL_STRIP && across && node.placesAcross && node.leftward -> x + width - node.width - offset
                        across -> x + offset
                        else -> node.scrollX
                    }.coerceIn(0f, node.maxScrollX)
                    val top = when {
                        offset == null -> aligned(node.scrollY, node.height, y, y + height,
                            padding?.get(0) ?: 0f, padding?.get(2) ?: 0f, block)
                        across -> node.scrollY
                        else -> y + offset
                    }.coerceIn(0f, node.maxScrollY)
                    steps.add(ListStep(node, left, top))
                    // On the last frame the inner scrollers have already landed.
                    // Measurements can shift the row under their settled offsets.
                    x -= if (settled) node.scrollX else left
                    y -= if (settled) node.scrollY else top
                }
                x += scene.placedX(node)
                y += scene.placedY(node)
            }
        }
        return steps.takeIf { attached }
    }

    fun landing(scene: SceneState, root: Int, owner: Int, gen: Int): ListLanding = {
        steps(scene, root, settled = true)?.firstOrNull { it.owner.id == owner && it.owner.generation == gen }?.let {
            it.left to it.top
        }
    }
}

// Where a `scrollBy` takes a scroller from here. Null when the scroller is hidden.
private fun SceneState.scrollStep(node: SceneNode?, x: Float, y: Float, root: Int): List<ListStep>? {
    if (node == null || !node.isScrollable || !walkScrollChain(node, root) {}) return null
    val left = (node.scrollX + x).coerceIn(0f, node.maxScrollX)
    return listOf(ListStep(node, left, (node.scrollY + y).coerceIn(0f, node.maxScrollY)))
}

internal fun SceneState.revealRows(
    buf: ByteBuffer,
    fingerDown: Boolean,
    dragId: Int,
    reportDrag: (SceneNode) -> Unit,
    glideId: Int,
    onGlideTarget: (moving: Boolean) -> Unit,
    root: Int = 0,
    follow: ((ticket: Int, look: () -> List<ListStep>?, reveal: () -> Unit) -> Unit)? = null,
    move: (SceneNode, Float, Float, ListLanding?) -> Unit,
) {
    var edges = HashMap<Int, FloatArray>()
    var ticket = 0
    while (buf.hasRemaining()) {
        val id = buf.int
        val kind = buf.int
        if (kind == 0) {
            edges[id] = FloatArray(4) { buf.int / 64f }
            continue
        }
        if (REVEAL_RESULTS && kind == REVEAL_TICKET) {
            // No reveal follows the ticket of a target that is not there.
            if (buf.int == 0) ticket = id else follow?.invoke(id, { null }) {}
            buf.position(buf.position() + 12)
            continue
        }
        val block = buf.int
        val inline = buf.int
        val smooth = buf.int == 1
        buf.int
        val last = (buf.position() until buf.limit() step 24).none { buf.movesScroller(it) }
        val row = nodes[id]
        val reveal = RowReveal(id, row?.generation ?: 0, block, inline, if (kind == 2) Float.fromBits(block) else null, edges)
        val look = { settled: Boolean ->
            if (kind == SCROLL_BY) scrollStep(row, Float.fromBits(block), Float.fromBits(inline), root)
            else reveal.steps(this, root, settled)
        }
        val run = {
            // Identify a replacement on the outer scroller before moving the inner one.
            val steps = look(false).orEmpty().filter { step ->
                val moving = step.left != step.owner.scrollX || step.top != step.owner.scrollY
                if (step.owner.id == glideId) onGlideTarget(moving)
                moving
            }
            for ((index, step) in steps.withIndex()) {
                val owner = step.owner
                if (owner.id == dragId) {
                    reportDrag(owner)
                    break
                }
                // One OverScroller drives the canvas. Finish inner moves before
                // animating the outermost move, which depends on their endpoints.
                val animate = smooth && !fingerDown && last && index == steps.lastIndex
                val landing = if (animate) reveal.landing(this, root, owner.id, owner.generation) else null
                move(owner, step.left, step.top, landing)
            }
        }
        if (REVEAL_RESULTS && follow != null) follow(ticket, { look(true) }, run) else run()
        ticket = 0
        edges = HashMap()
    }
}

internal fun startListScroll(scroller: OverScroller, node: SceneNode, x: Float, y: Float, density: Float) {
    if (node.windowedScroll) {
        // The old rows may already be gone. Animate the approach inside the new window.
        node.scrollX = node.scrollX.coerceIn(x - node.width / 4f, x + node.width / 4f)
        node.scrollY = node.scrollY.coerceIn(y - node.height / 4f, y + node.height / 4f)
    }
    node.glideX = 0f
    val sx = (node.scrollX * density).roundToInt()
    val sy = (node.scrollY * density).roundToInt()
    scroller.startScroll(sx, sy, (x * density).roundToInt() - sx, (y * density).roundToInt() - sy)
}

// A new window can remove the destination row while its owner stays visible.
internal fun SceneState.glideOwner(hit: CanvasHitResult?, id: Int, root: Int): SceneNode? =
    nodes[id]?.takeIf { hit?.live(this, id, root) == true }

package exact.android

import android.view.KeyEvent
import android.view.MotionEvent

internal fun GestureController.pressSample(canvas: ExactCanvasView, event: MotionEvent, index: Int, id: Int, detail: Int): String {
    var x = event.getX(index) / density
    var y = event.getY(index) / density
    val point = scene.tapPositions(longArrayOf(id.toLong()), canvasRoot, x, y, ::transformFor)
    // A popover can own a smaller window. Both canvases share screen coordinates.
    canvas.pressViewport?.let { viewport ->
        val origin = IntArray(2).also(canvas::getLocationOnScreen)
        val base = IntArray(2).also(viewport::getLocationOnScreen)
        x += (origin[0] - base[0]) / density
        y += (origin[1] - base[1]) / density
    }
    val state = event.metaState
    var modifiers = 0
    if (state and KeyEvent.META_SHIFT_ON != 0) modifiers = modifiers or 1
    if (state and KeyEvent.META_CTRL_ON != 0) modifiers = modifiers or 2
    if (state and KeyEvent.META_ALT_ON != 0) modifiers = modifiers or 4
    if (state and KeyEvent.META_META_ON != 0) modifiers = modifiers or 8
    val release = "$x,$y,$modifiers,$detail"
    if (point.isEmpty()) return release
    return "$release,${Double.fromBits(point[1])},${Double.fromBits(point[2])}"
}

// Track slop from touch-down, but project the lift in the canvas as it is now.
internal fun GestureController.liftPositions(event: MotionEvent, index: Int, chain: LongArray): LongArray? {
    if (chain.isEmpty()) return null
    val rows = scene.tapPositions(chain, canvasRoot, event.getX(index) / density, event.getY(index) / density, ::transformFor)
    // An empty buffer selects contact-space recognition. A detached or singular
    // target must instead fail the local projection.
    return if (rows.isEmpty()) longArrayOf(chain[0], Double.NaN.toBits(), Double.NaN.toBits()) else rows
}

// Follow the captured path even if the lift is outside the box or over another child.
internal fun SceneState.tapPositions(
    chain: LongArray, root: Int, xDp: Float, yDp: Float,
    transformFor: (Int) -> GestureController.TransformState?,
): LongArray {
    // Start at the deepest captured target still connected to this canvas.
    val path = ArrayList<SceneNode>()
    for (target in chain) {
        var id = target.toInt()
        while (id != 0 && path.size < MAX_SCENE_DEPTH) {
            val node = nodes[id] ?: break
            path.add(node)
            if (id == root) break
            id = node.parentId
        }
        val connected = if (root == 0) id == 0 else path.lastOrNull()?.id == root
        if (connected) break
        path.clear()
    }
    val positions = LongArray(chain.size * 3)
    var x = xDp
    var y = yDp
    var index = chain.lastIndex
    for (i in path.indices.reversed()) {
        val node = path[i]
        if (node.id != root) {
            x -= node.shownX + transforms.dx(node) + (columnOf(node.id)?.colX ?: 0f)
            y -= node.shownY + transforms.dy(node)
        }
        val gt = transformFor(node.id)
        if (gt != null && gt.hasNonIdentity()) {
            if (gt.scale <= 0f) break
            gt.localPoint(x, y, node.shownWidth, gt.heightOr(node.shownHeight)) { nx, ny ->
                x = nx
                y = ny
            }
        }
        if (node.id.toLong() == chain[index]) {
            positions[index * 3] = chain[index]
            positions[index * 3 + 1] = x.toDouble().toBits()
            positions[index * 3 + 2] = y.toDouble().toBits()
            if (--index < 0) return positions
        }
        if (node.isScrollable) {
            x += node.scrollX
            y += shownScrollY(node)
        }
    }
    return positions.copyOfRange((index + 1) * 3, positions.size)
}

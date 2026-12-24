package exact.android

import android.view.MotionEvent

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

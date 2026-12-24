package exact.android

import java.nio.ByteBuffer

internal const val HIT_SLOP = true

open class HitSlopHost : ShadowHost() {
    /** Top, right, bottom and left in dp. */
    private val slops = HashMap<SceneNode, FloatArray>()
    private val holders = HashSet<SceneNode>()
    private var indexedAt = -1L

    private val SceneNode.cutsHitSlop get() = isScrollable || clipEnabled

    internal fun removeHitSlop(node: SceneNode) {
        slops.remove(node)
    }

    internal fun readHitSlop(node: SceneNode, buf: ByteBuffer) {
        if (buf.get(buf.position()).toInt() == 0x20) {
            buf.get()
            slops[node] = FloatArray(4) { buf.float }
        } else removeHitSlop(node)
    }

    internal fun inHitSlop(node: SceneNode, x: Float, y: Float, height: Float): Boolean {
        val (top, right, bottom, left) = slops[node] ?: return false
        return !node.cutsHitSlop &&
            y >= -top && x <= node.shownWidth + right && y <= height + bottom && x >= -left
    }

    /** Slop under [node] can hold a point that is outside its box. */
    internal fun holdsHitSlop(node: SceneNode) = node in holders

    internal fun SceneState.indexHitSlop() {
        if (indexedAt == applyStamp) return
        indexedAt = applyStamp
        holders.clear()
        for (box in slops.keys) {
            var node = nodeById(box.parentId)
            while (node != null && !node.cutsHitSlop && holders.add(node)) node = nodeById(node.parentId)
        }
    }
}

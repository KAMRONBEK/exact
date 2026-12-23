package exact.android

/** Decides which scroll offsets the core hears of. An offset it has no use for yet waits until the scroll settles. */
internal class ScrollReports(private val scene: SceneState, private val onReport: (Int, Float) -> Unit) {
    private var deferredNodeId = 0
    private var deferredGeneration = 0
    private var deferredAcross = false
    private var pending: LinkedHashMap<Int, Pair<Int, Boolean>>? = null
    private var lastNodeId = 0
    private var lastOffset = -1f
    private var lastGeneration = 0
    private var lastAcross = false
    private var inFlight = false

    /** Forget the offsets that an app write replaced. */
    fun dropReplaced() {
        if (scene.replaceDeferredScroll(deferredNodeId, deferredGeneration, deferredAcross)) deferredNodeId = 0
        if (scene.wroteScroll(lastNodeId, lastAcross)) lastNodeId = 0
    }

    fun dropDeferred(nodeId: Int) {
        if (nodeId == deferredNodeId) deferredNodeId = 0
    }

    fun queueWrites(root: Int) {
        pending = scene.queueScrollWrites(pending, root)
    }

    fun dropWrite(nodeId: Int) {
        pending?.remove(nodeId)
    }

    fun sendPending(root: Int) {
        val pending = pending ?: return
        if (!inFlight) scene.takePendingScroll(pending, root)?.let(::send)
    }

    fun complete(nodeId: Int, hasDelta: Boolean, quietLo: Float, quietHi: Float, root: Int, settled: Boolean) {
        inFlight = false
        if (!hasDelta) {
            val node = scene.nodes[nodeId]
            if (node != null && node.generation == lastGeneration &&
                node.reportsScrollX == lastAcross && quietLo <= quietHi
            ) {
                node.quietLo = quietLo
                node.quietHi = quietHi
            }
        }
        sendPending(root)
        flush(root, settled)
    }

    fun offer(node: SceneNode, force: Boolean) {
        if (LIST_PLACEMENT && !node.reportsScrollX && scene.placements.move(scene, node, force)) return
        val offset = node.reportOffset
        if (ExactCanvasView.isUnboundedQuiet(node.quietLo, node.quietHi)) {
            dropDeferred(node.id)
            return
        }
        val defer = inFlight || !ExactCanvasView.shouldWakeForScroll(offset, node.quietLo, node.quietHi, force)
        // A second scroller can take over before the first one's report returns.
        if (pending == null && defer && deferredNodeId != 0 && deferredNodeId != node.id) {
            pending = LinkedHashMap()
        }
        val pending = pending
        if (pending != null) {
            deferredNodeId = pending.nextDeferred(
                deferredNodeId, deferredGeneration, deferredAcross, node.id, defer,
            )
        } else if (defer || deferredNodeId == node.id) {
            deferredNodeId = if (defer) node.id else 0
        }
        if (defer) {
            deferredGeneration = node.generation
            deferredAcross = node.reportsScrollX
            return
        }
        if (!force && lastNodeId == node.id && lastGeneration == node.generation &&
            lastAcross == node.reportsScrollX && offset == lastOffset
        ) return
        send(node)
    }

    private fun send(node: SceneNode) {
        lastNodeId = node.id
        lastGeneration = node.generation
        lastAcross = node.reportsScrollX
        lastOffset = node.reportOffset
        inFlight = true
        onReport(node.id, lastOffset)
    }

    fun flush(root: Int, settled: Boolean = true) {
        if (deferredNodeId == 0 || inFlight) return
        val node = scene.nodes[deferredNodeId]
        deferredNodeId = 0
        if (node == null || node.generation != deferredGeneration || node.reportsScrollX != deferredAcross) return
        if (!scene.canReplayScroll(node, root)) return
        offer(node, force = settled)
    }
}

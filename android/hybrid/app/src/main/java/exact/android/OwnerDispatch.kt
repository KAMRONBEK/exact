package exact.android

// A press, a scroll report and a gesture reach the session on its owner thread.

internal fun ExactActivity.dispatchPressOnOwner(rev: Long, node: Int, gen: Int) {
    checkInputFrame()
    if (DATE_PICKERS || SELECT_MENUS) {
        val commit = { value: String ->
            checkInputFrame()
            owner.execute {
                val h = sessionHandle
                if (h == 0L) return@execute
                Native.text(h, rev, node, gen, value, false, nowMs())
                drainOwner()
            }
        }
        if (DATE_PICKERS && scene.showPicker(this, node, gen, darkMode, commit)) return
        if (SELECT_MENUS) {
            val canvas = scene.nodes[node]?.let(dialogHost::sheetCanvasFor) ?: canvasView
            if (scene.showMenu(this, node, gen, darkMode, canvas, commit)) return
        }
    }
    owner.execute {
        val h = sessionHandle; if (h == 0L) return@execute
        externalLink.dispatchPress(this, appHandle, h, rev, node, gen, nowMs())
        drainOwner()
    }
}

internal fun ExactActivity.dispatchScrollReportOnOwner(targetCanvas: ExactCanvasView, nodeId: Int, offset: Float) {
    owner.post {
        val h = sessionHandle
        if (h == 0L) return@post
        scrollWakeCount += 1
        Native.scroll(h, nodeId, offset, nowMs())
        val outcome = drainOwner()
        val hadDelta = outcome != DrainOutcome.IDLE
        val lo: Float
        val hi: Float
        if (!hadDelta && Native.quietInterval(h, nodeId, quietScratch)) {
            lo = quietScratch[0]
            hi = quietScratch[1]
        } else {
            lo = Float.POSITIVE_INFINITY
            hi = Float.NEGATIVE_INFINITY
        }
        postOwnerResult {
            if (!activityDestroyed) targetCanvas.onScrollReportComplete(nodeId, hadDelta, lo, hi)
        }
    }
}

internal fun ExactActivity.dispatchGestureCommitOnOwner(
    targetCanvas: ExactCanvasView,
    rev: Long,
    node: Int,
    gen: Int,
    wireKind: Int,
    payload: String,
) {
    val settled = targetCanvas.releaseSettlement(node, wireKind)
    checkInputFrame()
    owner.execute {
        val h = sessionHandle
        if (h != 0L) {
            if (PRESS_DETAIL && pointerPress(wireKind, payload)) {
                externalLink.dispatchPress(this, appHandle, h, rev, node, gen, nowMs(), payload)
                drainOwner()
                return@execute
            }
            val ok = Native.nativeEvent(h, rev, node, gen, wireKind, payload, nowMs())
            if (wireKind == 17 && !ok) postOwnerResult { targetCanvas.rejectReorderHold() }
            if (settled != null && (ok || wireKind == HEIGHT_HANDLE)) {
                drainOwnerAndNotifyUi(settled)
            } else {
                drainOwner()
            }
        }
    }
}

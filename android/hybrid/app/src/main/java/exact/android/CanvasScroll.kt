package exact.android

import android.view.MotionEvent
import exact.android.ExactCanvasView.Companion.SCROLL_AXIS_X
import exact.android.ExactCanvasView.ScrollStepResult

// Offsets that a reveal or a wheel gives the canvas view. The state of the scroll stays in the view.

/** `inFront` tells whether no modal dialog covers the canvas that draws from this root. A closed sheet is not in front. */
internal fun ExactCanvasView.revealRows(
    buf: java.nio.ByteBuffer, finalBatch: Boolean, inFront: ((root: Int) -> Boolean)? = null,
) {
    if (LIST_REVEALS) {
        val busy = dragging || gestures.isReorderAutoScrolling()
        val drag = if (busy) activeScrollId else 0
        val glide = if (flinging || wheeling) activeScrollId else 0
        // Whether the row in hand also moves the list that glides.
        var retargeted = false
        scene.revealRows(
            buf, touchOwner != -1 || busy, drag, { reports.offer(it, true) }, glide,
            onGlideTarget = { moving ->
                retargeted = moving
                if (moving) reports.discardDeferred(glide) else stopScroll()
            },
            root = renderRootOverride,
            follow = if (REVEAL_RESULTS) renderRootOverride.let { root ->
                { ticket, look, reveal ->
                    followReveal(ticket, { if (inFront?.invoke(root) != false) look() else null }, reveal)
                }
            } else null,
        ) { node, x, y, landing ->
            // Stopping a swipe flushes its last offset. A reveal has already replaced it.
            reports.discardDeferred(node.id)
            // One scroller drives the canvas. An earlier glide arrives before another list takes it.
            val list = if (flinging && !retargeted && activeScrollId != node.id)
                scene.glideOwner(downHit, activeScrollId, renderRootOverride) else null
            if (list != null) downHit?.landing?.invoke()?.let { (left, top) ->
                if (list.moveScroll(left, top)) reports.moved(list)
                scrolledLocally(list)
                invalidate()
            }
            if (flinging || wheeling) {
                if (list == null && activeScrollId != node.id) letGo() else stopScroll(activeScrollId != node.id)
            }
            if (SCROLL_SNAP) settles?.take(node)
            if (landing == null || !finalBatch || !android.animation.ValueAnimator.areAnimatorsEnabled()) {
                applyScrollStep(node, ScrollStepResult(x, y))
            } else {
                reports.discard(node.id)
                activeScrollId = node.id
                downHit = CanvasHitResult(rootOverride = renderRootOverride).apply {
                    trackScroll(node, landing)
                }
                startListScroll(scroller, node, x, y, density)
                flinging = true
                scrolledLocally(node)
                postOnAnimation(flingRunnable)
            }
        }
    }
}

internal fun ExactCanvasView.revealField(focus: FieldFocus): Boolean {
    val moved = focus.reveal(scene, renderRootOverride) { node, y ->
        applyScrollStep(node, ScrollStepResult(node.scrollX, y), syncOverlays = false)
    }
    // An outer scroller can still clip the field until every offset has been applied.
    if (moved) onLocalScroll()
    return moved
}

internal fun ExactCanvasView.scrollByWheel(event: MotionEvent, nativeFirst: Boolean): Boolean {
    if (!CANVAS_SCROLL) return false
    val blocked = touchOwner != -1 || ExactPredictiveBack.ENABLED && predictiveBack?.inProgress == true
    return scene.dispatchWheel(this, event, density, blocked, nativeFirst) { node, hit, axis, offset ->
        if (!wheeling || activeScrollId != node.id || activeScrollAxis != axis) {
            if (activeScrollId == node.id) stopForGesture() else letGo()
            if (SCROLL_SNAP) settles?.take(node)
            downHit = hit
            activeScrollId = node.id
            activeScrollAxis = axis
            scene.holdForWheel(node, axis, hit)
            if (SWIPE_ROWS && axis == SCROLL_AXIS_X) swipes?.rowMoves(node)
            if (SCROLL_SNAP) scene.beginSnap(node, axis == SCROLL_AXIS_X, scroller, density)
            wheelEnd = Runnable {
                wheelEnd = null
                releaseScroll(owner = -1, index = -1)
                if (LIST_PLACEMENT && !flinging) restPlaced()
                if (SCROLL_ZOOM && !flinging) reportPan(scene.nodes[activeScrollId])
                if (!flinging) reports.end()
            }
        } else {
            removeCallbacks(wheelEnd)
        }
        // A wheel has no release. Settle after 120 ms without another step.
        postDelayed(checkNotNull(wheelEnd), 120L)
        moveAlong(node, axis == SCROLL_AXIS_X, offset)
        invalidate()
    }
}

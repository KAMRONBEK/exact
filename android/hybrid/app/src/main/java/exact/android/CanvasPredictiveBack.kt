package exact.android

import android.os.SystemClock

// The canvas view's part of a predictive back gesture. Its state stays in the view.

private fun ExactCanvasView.ensurePredictiveBack(): PredictiveBackController =
    predictiveBack ?: PredictiveBackController().also { predictiveBack = it }

internal fun ExactCanvasView.ensurePbRender(): ExactPredictiveBackRenderer =
    pbRender ?: ExactPredictiveBackRenderer(density) {
        val pb = predictiveBack
        if (!isAttachedToWindow || pb == null) {
            cancelPredictiveBackImmediate(clearGestureFence = true)
            return@ExactPredictiveBackRenderer
        }
        val more = pb.stepAnimation(SystemClock.uptimeMillis())
        if (!more) pbRender?.discardExitSnapshot()
        notifyPredictiveBackTransform()
        invalidate()
        if (more) pbRender?.stepRunnable?.let { postOnAnimation(it) }
    }.also { pbRender = it }

internal fun ExactCanvasView.notifyPredictiveBackTransform() {
    if (!ExactPredictiveBack.ENABLED) return
    val listener = onPredictiveBackTransformChanged ?: return
    val pb = predictiveBack
    val outId = if (renderRootOverride == 0 && pb != null && pb.isActive) pb.outgoingNodeId else 0
    val frame = if (outId != 0) currentPredictiveBackFrame() else null
    if (frame == null) return listener(null, 0, 0f, 0f)
    val origin = ExactPredictiveBack.absOriginPx(scene, outId, density)
    listener(frame, outId, ExactPredictiveBack.unpackOriginX(origin), ExactPredictiveBack.unpackOriginY(origin))
}

internal fun ExactCanvasView.outgoingHasRenderConflict(pb: PredictiveBackController): Boolean {
    val outId = pb.outgoingNodeId
    if (outId == 0 || scene.nodes[outId] == null) return false
    if (nodeHasRenderOverlay(outId) ||
        ((EXACT_NATIVE_VIEWS_ENABLED || WEB_FRAMES) && pb.anyIncomingMatches(this::nodeHasRenderOverlay))
    ) {
        return true
    }
    val gt = gestures.transformFor(outId)
    return gt != null && (gt.hasNonIdentity() || !gt.heightOverride.isNaN())
}

private fun ExactCanvasView.clearCommitSafetyTimer() {
    commitSafetyRunnable?.let { removeCallbacks(it) }
    commitSafetyToken = 0L
}

private fun ExactCanvasView.scheduleCommitSafetyTimer(token: Long) {
    commitSafetyRunnable?.let { removeCallbacks(it) }
    commitSafetyToken = token
    val r = commitSafetyRunnable ?: Runnable {
        val pb = predictiveBack
        if (pb != null && pb.onCommitTimeout(commitSafetyToken)) {
            commitSafetyToken = 0L
            pbRender?.discardExitSnapshot()
            swallowingTouchForPredictiveBack = false
            notifyPredictiveBackTransform()
            invalidate()
        }
    }.also { commitSafetyRunnable = it }
    postDelayed(r, ExactPredictiveBack.COMMIT_SAFETY_TIMEOUT_MS)
}

internal fun ExactCanvasView.onPredictiveBackStarted(swipeEdge: Int, touchYPx: Float, hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = ensurePredictiveBack()
    val wasActive = pb.isActive
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        pbRender?.discardExitSnapshot()
    }
    val started = pb.onStarted(scene, swipeEdge, touchYPx, ExactPredictiveBack.isReducedMotion(), hasOpenDialog)
    if (wheeling && pb.inProgress) stopScroll()
    if (started) {
        if (outgoingHasRenderConflict(pb)) {
            if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
            pb.suppressVisualPreviewKeepSwipe()
        } else {
            ensurePbRender()
            cancelActiveInteractionForPredictiveBack()
        }
    }
    if (wasActive || pb.isActive) {
        notifyPredictiveBackTransform()
        invalidate()
    }
}

internal fun ExactCanvasView.onPredictiveBackProgressed(progress: Float, swipeEdge: Int, touchYPx: Float) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    if (pb.onProgressed(progress, swipeEdge, touchYPx)) {
        if (outgoingHasRenderConflict(pb)) {
            pb.suppressVisualPreviewKeepSwipe()
            pbRender?.discardExitSnapshot()
        }
        notifyPredictiveBackTransform()
        invalidate()
    }
}

internal fun ExactCanvasView.onPredictiveBackCancelled() {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    if (pb.onCancelled(SystemClock.uptimeMillis())) {
        postOnAnimation(ensurePbRender().stepRunnable)
    } else if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        pbRender?.discardExitSnapshot()
    }
    if (wasActive || pb.isActive) {
        notifyPredictiveBackTransform()
        invalidate()
    }
}

internal fun ExactCanvasView.onPredictiveBackInvoked(): Long {
    if (!ExactPredictiveBack.ENABLED) return -1L
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    val pb = ensurePredictiveBack()
    val token = pb.onInvoked()
    if (pb.phase == ExactPredictiveBack.Phase.COMMITTING) {
        if (wheeling) stopScroll()
        if (token > 0L) scheduleCommitSafetyTimer(token)
        if (!pb.isActive) pbRender?.discardExitSnapshot()
    } else if (!pb.isActive) {
        clearCommitSafetyTimer()
        pbRender?.discardExitSnapshot()
    }
    notifyPredictiveBackTransform()
    invalidate()
    return token
}

internal fun ExactCanvasView.lastPredictiveBackExpectedVisit(): Long =
    if (ExactPredictiveBack.ENABLED) {
        predictiveBack?.lastInvokedExpectedVisit ?: ExactPredictiveBack.UNSET_VISIT
    } else {
        ExactPredictiveBack.UNSET_VISIT
    }

internal fun ExactCanvasView.onPredictiveBackSceneUpdated(hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val transitioned = pb.onSceneUpdated(scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
    if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        clearCommitSafetyTimer()
    }
    if (pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
        val r = ensurePbRender().stepRunnable
        removeCallbacks(r)
        postOnAnimation(r)
    } else if (transitioned) {
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
    } else if (pb.isActive && outgoingHasRenderConflict(pb)) {
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
        pb.suppressVisualPreviewKeepSwipe()
    }
    notifyPredictiveBackTransform()
}

internal fun ExactCanvasView.onPredictiveBackCommitSettled(token: Long, hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val needsAnim = pb.onCommitSettled(token, scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
    if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        clearCommitSafetyTimer()
    }
    if (needsAnim) {
        val r = ensurePbRender().stepRunnable
        removeCallbacks(r)
        postOnAnimation(r)
    } else if (!pb.isActive) {
        pbRender?.discardExitSnapshot()
    }
    notifyPredictiveBackTransform()
    invalidate()
}

internal fun ExactCanvasView.onPredictiveBackCallbackUnregistered() {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
    pb.onCallbackUnregistered()
    if (!pb.isActive) {
        clearCommitSafetyTimer()
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
        swallowingTouchForPredictiveBack = false
        if (wasActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }
}

internal fun ExactCanvasView.cancelPredictiveBackImmediate(clearGestureFence: Boolean = false) {
    if (!ExactPredictiveBack.ENABLED) return
    clearCommitSafetyTimer()
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    pbRender?.discardExitSnapshot()
    swallowingTouchForPredictiveBack = false
    val pb = predictiveBack ?: return
    val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
    pb.resetImmediate(clearGestureFence)
    if (wasActive) {
        notifyPredictiveBackTransform()
        invalidate()
    }
}

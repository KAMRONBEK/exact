package exact.android

import android.graphics.Canvas
import android.graphics.RectF
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View

// The canvas view's part of a predictive back gesture. Its state stays in the view.

private fun ExactCanvasView.ensurePredictiveBack(): PredictiveBackController =
    predictiveBack ?: PredictiveBackController().also {
        predictiveBack = it
        scene.beforeRemovals = ::keepLeavingPage
    }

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

internal fun ExactCanvasView.notifyPredictiveBackTransform(renewed: Boolean = false) {
    if (!ExactPredictiveBack.ENABLED) return
    if (SHARED_ELEMENTS && renderRootOverride == 0) scene.shared.follow(this, renewed)
    val listener = onPredictiveBackTransformChanged ?: return
    val pb = predictiveBack
    val outId = when {
        renderRootOverride != 0 || pb == null || !pb.isActive -> 0
        // The fields of the page that is in place come into view with it.
        pb.slidesOver -> pb.incomingNodeId
        else -> pb.outgoingNodeId
    }
    val frame = if (outId != 0) currentPredictiveBackFrame() else null
    if (frame == null) return listener(null, 0, 0f, 0f)
    val origin = ExactPredictiveBack.absOriginPx(scene, outId, density)
    listener(frame, outId, ExactPredictiveBack.unpackOriginX(origin), ExactPredictiveBack.unpackOriginY(origin))
}

/** Where the page shows that a Back gesture let go: its scale, and the offset that places it, in dp. */
internal fun ExactCanvasView.heldPage(): FloatArray? {
    val pb = predictiveBack
    if (pb == null || pb.phase != ExactPredictiveBack.Phase.COMMITTING) return null
    val frame = currentPredictiveBackFrame() ?: return null
    val origin = ExactPredictiveBack.absOriginPx(scene, pb.outgoingNodeId, density)
    val rest = 1f - frame.outgoingScale
    return floatArrayOf(
        frame.outgoingScale,
        ((ExactPredictiveBack.unpackOriginX(origin) + frame.pivotXPx) * rest + frame.outgoingTxPx) / density,
        ((ExactPredictiveBack.unpackOriginY(origin) + frame.pivotYPx) * rest + frame.outgoingTyPx) / density,
    )
}

/** End the preview, because its picture of the page holds an element that flies on. */
internal fun ExactCanvasView.letGoOfPage() {
    predictiveBack?.suppressVisualPreviewKeepSwipe()
    pbRender?.discardExitSnapshot()
}

internal fun ExactCanvasView.outgoingHasRenderConflict(pb: PredictiveBackController): Boolean {
    val outId = pb.outgoingNodeId
    if (outId == 0 || scene.nodes[outId] == null) return false
    if (nodeHasRenderOverlay(outId) ||
        ((EXACT_NATIVE_VIEWS_ENABLED || WEB_FRAMES) && pb.anyIncomingMatches(this::nodeHasRenderOverlay))
    ) {
        return true
    }
    return hasTransform(outId)
}

private fun ExactCanvasView.hasTransform(id: Int): Boolean {
    val gt = gestures.transformFor(id)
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
    val started = pb.onStarted(scene, swipeEdge, touchYPx, keepsPagesStill(), hasOpenDialog)
    if (wheeling && pb.inProgress) stopScroll()
    if (started) {
        if (outgoingHasRenderConflict(pb)) {
            if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
            takeAwayPointers()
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

/** Whether this touch belongs to a Back gesture, so that the page hears none of it. */
internal fun ExactCanvasView.predictiveBackTakes(event: MotionEvent): Boolean {
    val action = event.actionMasked
    if (swallowingTouchForPredictiveBack) {
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            swallowingTouchForPredictiveBack = false
        }
        return true
    }
    val pb = predictiveBack
    if (pb != null && pb.isActive && action != MotionEvent.ACTION_CANCEL) {
        if ((pb.phase == ExactPredictiveBack.Phase.SETTLING_CANCEL ||
                pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) &&
            action == MotionEvent.ACTION_DOWN
        ) {
            cancelPredictiveBackImmediate()
        } else {
            if (action == MotionEvent.ACTION_DOWN) {
                swallowingTouchForPredictiveBack = true
            }
            return true
        }
    }
    return false
}

internal fun ExactCanvasView.onPredictiveBackInvoked(): Long {
    // A Back button has no swipe, and the page may leave with the element that is held.
    takeAwayPointers()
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

/** A person who explores the screen by touch needs each element where it will stay. */
private fun ExactCanvasView.keepsPagesStill() = ExactPredictiveBack.isReducedMotion() || ax.isTouchExplorationActive()

private fun ExactCanvasView.movesPages() =
    isShown && windowVisibility == View.VISIBLE && isHardwareAccelerated && !keepsPagesStill()

/** A change is about to remove these nodes. Keep how the top page looks if it is one of them and slides away. */
internal fun ExactCanvasView.keepLeavingPage(removed: IntArray) {
    if (!ExactPredictiveBack.ENABLED || removed.isEmpty() || !movesPages()) return
    val pb = predictiveBack ?: return
    val page = pb.leavingPage(scene, removed, density) ?: return
    if (isOutOfPlace(page.id)) return pb.forgetLeavingPage()
    val flies = SHARED_ELEMENTS && scene.shared.flies(scene, page.id, pb.leavesTo)
    if (UNIFORM && !pb.leavesOver && !flies && scene.uniform.keeps(this, page.id)) return leaveRipple(page.id)
    if (SHARED_ELEMENTS) scene.shared.without(scene, page.id, pb.leavesTo) { record(page, pb.leavesOver) } else record(page, pb.leavesOver)
    leaveRipple(page.id)
}

/** The picture of a page has neither its turn nor its offset. */
private fun ExactCanvasView.isOutOfPlace(page: Int) = scene.transforms.hasTransform(page) || hasTransform(page)

private fun ExactCanvasView.record(page: SceneNode, over: Boolean) {
    val width = page.shownWidth * density
    val height = page.shownHeight * density
    ensurePbRender().recordLeaving(scene, page, width, height, isDarkMode, over) {
        drawNodeBody(it, page, width, height, childrenCanCache = true, suppressVideoPunch = true)
    }
}

internal val ExactCanvasView.recordsPage get() = ExactPredictiveBack.ENABLED && pbRender?.recording == true

/** `page` goes away, and the ripple of a finished press in it goes along. */
private fun ExactCanvasView.leaveRipple(page: Int) {
    if (ripple.released && ExactPredictiveBack.isDescendantOrSelf(scene, ripple.targetId, page)) ripple.leave(pageBox(page))
}

/** Draw what is left of the old page over the new one, which is in its place. */
internal fun ExactCanvasView.drawOldPage(canvas: Canvas, pb: PredictiveBackController) {
    if (!pb.slidesOver) pbRender?.drawCommitExitOverlay(canvas, density, pb)
    else currentPredictiveBackFrame()?.let { pbRender?.drawOver(canvas, scene, pb.incomingNodeId, it) }
}

/** The old page of a slide while it still shows: how far it has moved, in px, and its opacity. */
internal fun ExactCanvasView.oldPage(): Pair<Float, Float>? {
    val pb = predictiveBack?.takeIf { it.sliding } ?: return null
    val frame = currentPredictiveBackFrame() ?: return null
    val old = if (pb.outgoingNodeId == 0) frame.outgoingTxPx to frame.outgoingAlpha else frame.incomingTxPx to frame.incomingAlpha
    return old.takeIf { it.second > 0f }
}

/** How much an old page that goes away over the new one shows of this node of the new one. */
internal fun ExactCanvasView.uncovered(id: Int): Float {
    if (!ExactPredictiveBack.ENABLED) return 1f
    val pb = predictiveBack?.takeIf { it.slidesOver && ExactPredictiveBack.isDescendantOrSelf(scene, id, it.incomingNodeId) }
    val frame = pb?.let { currentPredictiveBackFrame() } ?: return 1f
    return if (PAGE_KEYFRAMES) frame.uncovers(scene, id, pb.incomingNodeId, density, ::gestureTransform) else frame.incomingAlpha
}

/** The box of a page in the canvas, in px. */
internal fun ExactCanvasView.pageBox(id: Int): RectF {
    val page = scene.nodes[id] ?: return RectF()
    val origin = ExactPredictiveBack.absOriginPx(scene, id, density)
    val x = ExactPredictiveBack.unpackOriginX(origin)
    val y = ExactPredictiveBack.unpackOriginY(origin)
    return RectF(x, y, x + page.shownWidth * density, y + page.shownHeight * density)
}

/**
 * Whether the touch began on a page that was going away. Neither that page nor the fields and views of
 * the next one hear it, so a second tap does nothing.
 */
internal fun ExactCanvasView.oldPageTakes(event: MotionEvent): Boolean {
    val render = pbRender ?: return false
    val action = event.actionMasked
    if (action == MotionEvent.ACTION_DOWN) {
        render.takesTouch = oldPage() != null &&
            pageBox(predictiveBack?.incomingNodeId ?: 0).contains(event.x - left, event.y - top)
    }
    val takes = render.takesTouch
    if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) render.takesTouch = false
    return takes
}

internal fun ExactCanvasView.onPredictiveBackSceneUpdated(hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = ensurePredictiveBack()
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
    val still = hasOpenDialog || MOTION_TRANSACTION && scene.still || !movesPages()
    val grows = !(SHARED_ELEMENTS && scene.shared.moves(scene))
    if (pb.onPagesChanged(scene, still, density, width.toFloat(), height.toFloat(), SystemClock.uptimeMillis(), grows)) {
        clearCommitSafetyTimer()
        val old = scene.nodes[pb.coveredNodeId]
        if (outgoingHasRenderConflict(pb) || pb.slidesOver && old != null && isOutOfPlace(old.id)) {
            pb.suppressVisualPreviewKeepSwipe()
        } else {
            if (pressedId != 0 || draggingScroll) cancelActiveInteractionForPredictiveBack()
            if (old != null) {
                if (pb.slidesOver) record(old, over = true)
                leaveRipple(old.id)
            }
            postOnAnimation(ensurePbRender().stepRunnable)
        }
    }
    pbRender?.settleLeaving(pb.sliding && pb.outgoingNodeId == 0)
    notifyPredictiveBackTransform(renewed = true)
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
    // Also a page kept for a change that then failed.
    pbRender?.settleLeaving(false)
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

internal fun ExactCanvasView.currentPredictiveBackFrame(): ExactPredictiveBack.StackFrame? {
    if (!ExactPredictiveBack.ENABLED) return null
    val pb = predictiveBack ?: return null
    if (!pb.isActive) return null
    val outNode = if (pb.outgoingNodeId != 0) scene.nodes[pb.outgoingNodeId] else null
    val wPx = if (outNode != null && outNode.width > 0f) outNode.width * density else width.toFloat()
    val hPx = if (outNode != null && outNode.height > 0f) outNode.height * density else height.toFloat()
    return pb.currentFrame(wPx, hPx, density)
}

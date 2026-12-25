package exact.android

import android.graphics.Canvas

// Rules of the canvas that hold no state of a view.

internal fun ExactCanvasView.Companion.isRippleTargetLive(scene: SceneState, nodeId: Int, generation: Int, rootOverride: Int = 0): Boolean =
    isCanvasTargetLive(scene, nodeId, generation, rootOverride) && scene.nodes[nodeId]?.isDisabled == false

internal fun ExactCanvasView.Companion.accessibilityScrollAxis(node: SceneNode, forward: Boolean, axis: Int): Int =
    computeCanvasAccessibilityScrollAxis(node, forward, axis)

internal fun ExactCanvasView.Companion.computeAccessibilityScrollStep(node: SceneNode, forward: Boolean, axis: Int = SCROLL_AXIS_NONE): ExactCanvasView.ScrollStepResult? =
    computeCanvasAccessibilityScrollStep(node, forward, axis)

internal fun ExactCanvasView.Companion.tryDrawSimpleNode(
    canvas: Canvas,
    scene: SceneState,
    node: SceneNode,
    xPx: Float,
    yPx: Float,
    wPx: Float,
    hPx: Float,
    colClipWPx: Float,
    gt: GestureController.TransformState?,
    isIncomingPreview: Boolean,
    isOutgoingPreview: Boolean,
    primitives: CanvasPrimitives,
): Boolean =
    colClipWPx <= 0f && (gt == null || !gt.hasNonIdentity()) &&
        (!ExactPredictiveBack.ENABLED || (!isIncomingPreview && !isOutgoingPreview)) &&
        primitives.tryDrawSimpleLeaf(canvas, scene, node, xPx, yPx, wPx, hPx)

internal fun ExactCanvasView.nodeHasRenderOverlay(id: Int): Boolean {
    val k = scene.nodes[id]?.kind
    val vidCheck = if (EXACT_NATIVE_VIEWS_ENABLED) (videoSpecAncestorCheck ?: videoAncestorCheck) else videoAncestorCheck
    return k == KIND_VIDEO ||
        (WEB_FRAMES && scene.frames?.hasFrameIn(id) == true) ||
        (nativeViewsEnabled && k == KIND_NATIVE_VIEW) ||
        vidCheck?.invoke(id) == true ||
        (nativeViewsEnabled && (nativeViewSpecAncestorCheck ?: nativeViewAncestorCheck)?.invoke(id) == true)
}

internal fun ExactCanvasView.previewConflictCheck(): ((Int) -> Boolean)? {
    if (WEB_FRAMES) return this::nodeHasRenderOverlay
    if (!EXACT_NATIVE_VIEWS_ENABLED) return videoAncestorCheck
    val vidCheck = videoSpecAncestorCheck ?: videoAncestorCheck
    val nvCheck = nativeViewSpecAncestorCheck ?: nativeViewAncestorCheck ?: return vidCheck
    return { id -> vidCheck?.invoke(id) == true || nvCheck(id) }
}

internal fun ExactCanvasView.isRotatedOverlayChild(child: SceneNode, cgt: GestureController.TransformState?): Boolean =
    (EXACT_NATIVE_VIEWS_ENABLED || WEB_FRAMES) &&
        cgt != null &&
        (cgt.rotateDeg != 0f || cgt.scale != 1f) &&
        (child.kind == KIND_VIDEO ||
            videoAncestorCheck?.invoke(child.id) == true ||
            (nativeViewsEnabled && child.kind == KIND_NATIVE_VIEW))

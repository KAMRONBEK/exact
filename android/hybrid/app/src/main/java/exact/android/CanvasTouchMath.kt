package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RenderNode
import android.os.Build
import android.view.MotionEvent
import android.view.VelocityTracker
import android.widget.EdgeEffect
import android.widget.OverScroller
import kotlin.math.abs
import kotlin.math.roundToInt

internal typealias NativeViewPreLayerPunch = (
    Canvas,
    SceneNode,
    Float,
    Float,
    Float,
    Float,
    Int,
    (Int) -> GestureController.TransformState?,
    (Canvas, SceneNode, Float, Float) -> Unit,
) -> Unit

internal fun isCanvasTargetLive(
    scene: SceneState,
    nodeId: Int,
    generation: Int,
    rootOverride: Int = 0,
    captured: Boolean = false,
    released: Boolean = false,
): Boolean {
    if (nodeId == 0) return false
    var node = scene.nodes[nodeId] ?: return false
    if (node.generation != generation || (!captured && !released && node.inert)) return false
    val maxSteps = scene.nodes.size
    var steps = 0
    while (steps <= maxSteps) {
        val allowDialogRoot = rootOverride != 0 && node.id == rootOverride
        if (node.isDialogRoot && !allowDialogRoot) return false
        if (!captured && (node.isCovered || node.unseen)) return false
        if (allowDialogRoot) return true
        val pid = node.parentId
        if (pid == 0) return rootOverride == 0 && node.id in scene.roots
        if (pid == node.id) return false
        node = scene.nodes[pid] ?: return false
        steps++
    }
    return false
}

// On the first accepted move, only travel beyond touch slop belongs to the
// scroller. Measuring from DOWN keeps it independent of intermediate samples.
// A diagonal crossing may still be inside the threshold on the chosen axis.
internal fun canvasScrollDelta(current: Float, previous: Float, down: Float, slopPx: Int, starting: Boolean): Float {
    if (!starting) return current - previous
    val distance = current - down
    val slop = slopPx.toFloat()
    return distance - distance.coerceIn(-slop, slop)
}

// Android can split fingers between the canvas (origin 0) and native children.
// Only the stream whose DOWN was accepted may move or finish the contact.
internal inline fun routeCanvasTouch(
    owner: Int,
    origin: Int,
    action: Int,
    setOwner: (Int) -> Unit,
    dispatch: () -> Boolean,
): Boolean {
    if (owner != origin && (owner != -1 || action != MotionEvent.ACTION_DOWN)) return false
    val handled = dispatch()
    when (action) {
        MotionEvent.ACTION_DOWN -> setOwner(if (handled) origin else -1)
        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> setOwner(-1)
    }
    return handled
}

internal inline fun MotionEvent.dispatchCancel(dispatch: (MotionEvent) -> Unit) {
    val cancel = MotionEvent.obtain(this)
    try {
        cancel.action = MotionEvent.ACTION_CANCEL
        dispatch(cancel)
    } finally {
        cancel.recycle()
    }
}

abstract class CanvasTouchOrigin internal constructor() {
    private var left = 0f
    internal var top = 0f
        private set

    // Use the canvas origin at touch-down even when a resizing sheet moves its window.
    internal fun rememberTouchOrigin(event: MotionEvent) {
        left = event.rawX - event.x
        top = event.rawY - event.y
    }
    internal fun reservesDrag(kind: Int, event: MotionEvent, downX: Float, downY: Float) =
        kind == PHOTO_HANDLE || abs(touchY(event) - downY) >= abs(touchX(event) - downX)
    internal fun touchX(event: MotionEvent, index: Int = 0) = event.getRawX(index) - left
    internal fun touchY(event: MotionEvent, index: Int = 0) = event.getRawY(index) - top

    internal fun addTouchSample(tracker: VelocityTracker, event: MotionEvent, x: Float, y: Float) {
        if (x == event.x && y == event.y) return tracker.addMovement(event)
        val moved = MotionEvent.obtain(event)
        try {
            moved.setLocation(x, y)
            tracker.addMovement(moved)
        } finally {
            moved.recycle()
        }
    }
}

internal fun horizontalDrag(dx: Float, dy: Float) = abs(dx) > abs(dy)

internal fun pickCanvasScrollAxisLock(
    scene: SceneState,
    scrollChain: IntArray,
    fallbackScrollId: Int,
    totalDxPx: Float,
    totalDyPx: Float,
): ExactCanvasView.ScrollAxisLock {
    val preferHorizontal = horizontalDrag(totalDxPx, totalDyPx)
    if (preferHorizontal) {
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollX) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_X)
        }
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollY) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_Y)
        }
    } else {
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollY) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_Y)
        }
        for (id in scrollChain) {
            val n = scene.nodes[id] ?: continue
            if (n.canScrollX) return ExactCanvasView.ScrollAxisLock(id, ExactCanvasView.SCROLL_AXIS_X)
        }
    }
    val fallback = scene.nodes[fallbackScrollId]
    if (fallback != null && fallback.isScrollable) {
        if (fallback.canScrollX && (!fallback.canScrollY || preferHorizontal)) {
            return ExactCanvasView.ScrollAxisLock(fallbackScrollId, ExactCanvasView.SCROLL_AXIS_X)
        }
        if (fallback.canScrollY) {
            return ExactCanvasView.ScrollAxisLock(fallbackScrollId, ExactCanvasView.SCROLL_AXIS_Y)
        }
        val axis = if (preferHorizontal) {
            ExactCanvasView.SCROLL_AXIS_X
        } else {
            ExactCanvasView.SCROLL_AXIS_Y
        }
        return ExactCanvasView.ScrollAxisLock(fallbackScrollId, axis)
    }
    return ExactCanvasView.ScrollAxisLock(0, ExactCanvasView.SCROLL_AXIS_NONE)
}

// Forward and backward prefer a vertical page. A directional request never switches axes.
// Forward follows reading order. Left and right always name physical directions.
@Suppress("NOTHING_TO_INLINE")
private inline fun SceneNode.towardRight(forward: Boolean, axis: Int) =
    if (RTL_STRIP && axis == ExactCanvasView.SCROLL_AXIS_NONE && placesAcross && leftward) !forward else forward

internal fun computeCanvasAccessibilityScrollAxis(node: SceneNode, forward: Boolean, axis: Int): Int {
    if (axis != ExactCanvasView.SCROLL_AXIS_X && node.canScrollY) {
        val remaining = if (forward) node.maxScrollY - node.scrollY else node.scrollY
        if (remaining > 0.5f) return ExactCanvasView.SCROLL_AXIS_Y
    }
    if (axis != ExactCanvasView.SCROLL_AXIS_Y && node.canScrollX) {
        val remaining = if (node.towardRight(forward, axis)) node.maxScrollX - node.scrollX else node.scrollX
        if (remaining > 0.5f) return ExactCanvasView.SCROLL_AXIS_X
    }
    return ExactCanvasView.SCROLL_AXIS_NONE
}

internal fun computeCanvasAccessibilityScrollStep(
    node: SceneNode,
    forward: Boolean,
    axis: Int = ExactCanvasView.SCROLL_AXIS_NONE,
): ExactCanvasView.ScrollStepResult? {
    val direction = if (forward) 1f else -1f
    return when (computeCanvasAccessibilityScrollAxis(node, forward, axis)) {
        ExactCanvasView.SCROLL_AXIS_Y -> {
            val page = (node.shownHeight * 0.8f).coerceAtLeast(1f)
            ExactCanvasView.ScrollStepResult(
                node.scrollX,
                (node.scrollY + direction * page).coerceIn(0f, node.maxScrollY),
            )
        }
        ExactCanvasView.SCROLL_AXIS_X -> {
            val page = (node.shownWidth * 0.8f).coerceAtLeast(1f)
            ExactCanvasView.ScrollStepResult(
                (node.scrollX + if (node.towardRight(forward, axis)) page else -page).coerceIn(0f, node.maxScrollX),
                node.scrollY,
            )
        }
        else -> null
    }
}

/**
 * Whether `(x, y)` inside `[0, width] x [0, height]` lies outside the arc of a corner. [radii] holds x and y of
 * each corner, clockwise from the top left. Shared by hit testing, accessibility and the checks of what covers a view.
 */
internal fun pointOutsideClosedRoundedCorners(x: Float, y: Float, width: Float, height: Float, radii: FloatArray): Boolean {
    for (i in 0..6 step 2) {
        val rx = radii[i]
        val ry = radii[i + 1]
        if (rx <= 0.5f || ry <= 0.5f) continue
        val dx = rx - if (i == 0 || i == 6) x else width - x
        val dy = ry - if (i < 4) y else height - y
        if (dx <= 0f || dy <= 0f) continue
        val a = dx / rx
        val b = dy / ry
        if (a * a + b * b > 1f + 1e-3f / (rx * ry)) return true
    }
    return false
}

/** Whether `(x, y)` lies outside a box `[0, width) x [0, height)` with these corners. */
internal fun pointOutsideRoundedRect(x: Float, y: Float, width: Float, height: Float, radii: FloatArray): Boolean =
    x < 0f || x >= width || y < 0f || y >= height || pointOutsideClosedRoundedCorners(x, y, width, height, radii)

/** The corners of a box with the size [w] by [h], or null where all are square. */
internal fun SceneNode.fittedRadii(w: Float, h: Float): FloatArray? =
    if (isRound) radii(FloatArray(8)).also { insetRadii(it, w, h, 0f, 0f, 0f, 0f) } else null

internal fun FloatArray.scaled(x: Float, y: Float) = FloatArray(size) { this[it] * if (it % 2 == 0) x else y }

/** Shared rounded-corner boundary check for `KIND_NATIVE_VIEW` touch and Explore-by-Touch. */
internal fun pointInsideRoundedNativeNode(
    node: SceneNode,
    localX: Float,
    localY: Float,
    effH: Float,
): Boolean {
    val radii = node.fittedRadii(node.shownWidth, effH) ?: return true
    return localX >= 0f && localX <= node.shownWidth && localY >= 0f && localY <= effH &&
        !pointOutsideClosedRoundedCorners(localX, localY, node.shownWidth, effH, radii)
}

/** Whether an app can show a view behind the canvas. */
internal const val EXACT_HOLES_ENABLED = EXACT_NATIVE_VIEWS_ENABLED || EXACT_VIDEO_ENABLED || WEB_FRAMES

/** Whether [id] lies inside the box [ancestor]. */
internal fun SceneState.isWithin(id: Int, ancestor: Int): Boolean {
    var parent = nodes[id]?.parentId ?: 0
    var depth = 0
    while (parent != 0 && parent != ancestor && depth++ < MAX_SCENE_DEPTH) parent = nodes[parent]?.parentId ?: 0
    return parent != 0 && parent == ancestor
}

/** Only a canvas with video needs to track which pictures its stretched rows drew. */
internal class VideoPaint(
    val inRow: (SceneNode, Canvas, Float, Float) -> Unit,
    val endFrame: () -> Unit,
    /** A null canvas asks whether this video has its own mask. */
    val stacked: ((SceneNode, Canvas?, Float, Float) -> Boolean)?,
    val place: (Int) -> MediaPlace?,
)

internal class ScrollEdges(context: Context) {
    val top = EdgeEffect(context)
    val bottom = EdgeEffect(context)
    val left = EdgeEffect(context)
    val right = EdgeEffect(context)
    val active get() = !top.isFinished || !bottom.isFinished || !left.isFinished || !right.isFinished

    /** Each tells whether a scroller shows a view that must stay behind the canvas, such as an iframe. */
    var behind: List<(Int) -> Boolean> = emptyList()

    /**
     * Whether a stretched viewport is being recorded. A hole in the recording shows the page and
     * not the view behind the canvas, so such a view draws in the recording.
     */
    var recording = false

    /** Whether the content of [id] is drawn stretched. It stays still when a view of it must stay behind the canvas. */
    fun stretches(id: Int) = Build.VERSION.SDK_INT >= 31 && id != 0 && active && behind.none { it(id) }

    /** Apply [punch] to every view but those that [scroller] draws stretched, which need no hole. */
    fun holes(
        scene: SceneState, scroller: Int, punch: (Canvas, SceneNode, Float, Float) -> Unit,
    ): (Canvas, SceneNode, Float, Float) -> Unit = if (!stretches(scroller)) punch else { canvas, node, wPx, hPx ->
        if (!scene.isWithin(node.id, scroller)) punch(canvas, node, wPx, hPx)
    }

    fun finish() {
        top.finish()
        bottom.finish()
        left.finish()
        right.finish()
    }

    fun release() {
        top.onRelease()
        bottom.onRelease()
        left.onRelease()
        right.onRelease()
    }

    inline fun draw(
        canvas: Canvas, owner: Int, wPx: Float, hPx: Float, pastX: Float = 0f, pastY: Float = 0f,
        content: (Canvas) -> Unit,
    ): Boolean {
        if (owner == 0 || !active) {
            content(canvas)
            return false
        }
        if (Build.VERSION.SDK_INT < 31 || !canvas.isHardwareAccelerated || wPx < 1f || hPx < 1f) {
            content(canvas)
            return drawEdges(canvas, wPx, hPx)
        }
        if (EXACT_HOLES_ENABLED && !stretches(owner)) {
            finish()
            content(canvas)
            return false
        }
        // Stretch affects the entire recording and accumulates on a reused
        // RenderNode. Only View can clear it. Isolate this frame's viewport.
        val layer = RenderNode("scroll")
        // The recording ends at its bounds, so it holds what the scroller draws past its edges.
        val x = if (SCROLL_CLIP) pastX.roundToInt() else 0
        val y = if (SCROLL_CLIP) pastY.roundToInt() else 0
        layer.setPosition(-x, -y, wPx.roundToInt() + x, hPx.roundToInt() + y)
        val target = layer.beginRecording()
        if (SCROLL_CLIP) target.translate(x.toFloat(), y.toFloat())
        val more = try {
            if (EXACT_HOLES_ENABLED) recording = true
            content(target)
            drawEdges(target, wPx, hPx)
        } finally {
            if (EXACT_HOLES_ENABLED) recording = false
            layer.endRecording()
        }
        canvas.drawRenderNode(layer)
        // The frame after the stretch shows the views behind the canvas again.
        return more || EXACT_HOLES_ENABLED && !active
    }

    fun drawEdges(canvas: Canvas, wPx: Float, hPx: Float): Boolean {
        var needsInvalidate = false
        if (!top.isFinished) {
            val es = canvas.save()
            top.setSize(wPx.roundToInt(), hPx.roundToInt())
            if (top.draw(canvas)) needsInvalidate = true
            canvas.restoreToCount(es)
        }
        if (!bottom.isFinished) {
            val es = canvas.save()
            canvas.translate(wPx, hPx)
            canvas.rotate(180f)
            bottom.setSize(wPx.roundToInt(), hPx.roundToInt())
            if (bottom.draw(canvas)) needsInvalidate = true
            canvas.restoreToCount(es)
        }
        if (!left.isFinished) {
            val es = canvas.save()
            canvas.rotate(270f)
            canvas.translate(-hPx, 0f)
            left.setSize(hPx.roundToInt(), wPx.roundToInt())
            if (left.draw(canvas)) needsInvalidate = true
            canvas.restoreToCount(es)
        }
        if (!right.isFinished) {
            val es = canvas.save()
            canvas.rotate(90f)
            canvas.translate(0f, -wPx)
            right.setSize(hPx.roundToInt(), wPx.roundToInt())
            if (right.draw(canvas)) needsInvalidate = true
            canvas.restoreToCount(es)
        }
        return needsInvalidate
    }
}

internal inline fun isNodeOccludedByOpaqueChild(
    scene: SceneState,
    node: SceneNode,
    parentHasRadius: Boolean,
    pbOutId: Int,
    nativeViewsEnabled: Boolean,
    transformFor: (Int) -> GestureController.TransformState?,
): Boolean {
    if (parentHasRadius || node.isScrollable || node.children.isEmpty()) return false
    for (cid in node.children) {
        if (pbOutId != 0 && cid == pbOutId) continue
        val child = scene.nodeById(cid) ?: continue
        if ((NATIVE_CONTROLS && child.nativeControl) || child.isCovered || child.isDialogRoot || child.opacity < 0.999f || scene.transforms.hasTransform(child.id)) continue
        if (nativeViewsEnabled && child.kind == KIND_NATIVE_VIEW) continue
        if (SHARED_ELEMENTS && (scene.shared.hides(child) || scene.shared.opacity(child.id) < 1f)) continue
        if (NODE_TRANSFORMS) {
            val cgt = transformFor(child.id)
            if (cgt != null && (cgt.opacity < 0.999f || cgt.hasNonIdentity() || !cgt.heightOverride.isNaN())) continue
        }
        // Glass can switch back to sampling the parent on this frame.
        if (MATERIAL_BACKDROPS && child.backdrop != null) continue
        if (!scene.hasOpaqueBackground(child, 255)) continue
        if (child.radiusTL > 0f || child.radiusTR > 0f || child.radiusBR > 0f || child.radiusBL > 0f) continue
        if (child.shownX <= 0.5f &&
            child.shownY <= 0.5f &&
            child.shownX + child.shownWidth >= node.shownWidth - 0.5f &&
            child.shownY + child.shownHeight >= node.shownHeight - 0.5f
        ) {
            return true
        }
    }
    return false
}

private fun radiiFit(radii: FloatArray, width: Float, height: Float): Boolean {
    for (i in radii.indices step 2) {
        val fits = radii[i] <= width && radii[i + 1] <= height
        if (!fits) return false
    }
    return true
}

internal class BoxPath : Path() {
    private class Cuts {
        val box = Path()
        val corner = Path()
        val radii = FloatArray(8)
    }

    private var cuts: Cuts? = null

    /**
     * The box inside a border, or one that a spread moved from there. [r] comes from [insetRadii]. Beside a wide
     * border a curve can reach past the opposite side. [addRoundRect] would shrink every corner then, so each
     * curve cuts the box on its own.
     */
    private fun innerBox(left: Float, top: Float, right: Float, bottom: Float, r: FloatArray): Path {
        val cuts = cuts ?: Cuts().also { cuts = it }
        cuts.box.rewind()
        cuts.box.addRect(left, top, right, bottom, Direction.CW)
        for (i in 0..6 step 2) {
            val x = r[i]
            val y = r[i + 1]
            if (x <= 0f || y <= 0f) continue
            cuts.radii.fill(0f)
            cuts.radii[i] = x
            cuts.radii[i + 1] = y
            val atLeft = i == 0 || i == 6
            val atTop = i < 4
            cuts.corner.rewind()
            cuts.corner.addRoundRect(
                if (atLeft) left else minOf(left, right - x), if (atTop) top else minOf(top, bottom - y),
                if (atLeft) maxOf(right, left + x) else right, if (atTop) maxOf(bottom, top + y) else bottom,
                cuts.radii, Direction.CW,
            )
            cuts.box.op(cuts.corner, Op.INTERSECT)
        }
        return cuts.box
    }

    /** Becomes the box inside a border, whose corners [insetRadii] gives. */
    fun setInnerBox(left: Float, top: Float, right: Float, bottom: Float, radii: FloatArray) {
        rewind()
        if (radiiFit(radii, right - left, bottom - top)) {
            addRoundRect(left, top, right, bottom, radii, Direction.CW)
        } else {
            set(innerBox(left, top, right, bottom, radii))
        }
    }

    /** Cuts out what [setInnerBox] sets. The box lies within this path. */
    fun subtractInnerBox(left: Float, top: Float, right: Float, bottom: Float, radii: FloatArray) {
        if (radiiFit(radii, right - left, bottom - top)) {
            addRoundRect(left, top, right, bottom, radii, Direction.CCW)
        } else {
            op(innerBox(left, top, right, bottom, radii), Op.DIFFERENCE)
        }
    }

    /** Becomes the area of a border with the outer corners [radii], which end as the inner ones. */
    fun setBorderRing(wPx: Float, hPx: Float, bt: Float, br: Float, bb: Float, bl: Float, radii: FloatArray) {
        reset()
        addRoundRect(0f, 0f, wPx, hPx, radii, Direction.CW)
        insetRadii(radii, wPx, hPx, bt, br, bb, bl)
        if (wPx - bl - br > 0f && hPx - bt - bb > 0f) subtractInnerBox(bl, bt, wPx - br, hPx - bb, radii)
    }
}

/** [path] and the outer [radii] are scratch space. Pass null for square corners. */
internal fun drawBoxBorders(
    canvas: Canvas,
    wPx: Float,
    hPx: Float,
    bt: Float,
    br: Float,
    bb: Float,
    bl: Float,
    cTop: Int,
    cRight: Int,
    cBottom: Int,
    cLeft: Int,
    radii: FloatArray?,
    path: BoxPath,
    strokePaint: BorderStroke,
    fillPaint: Paint,
) {
    if (bt <= 0f && br <= 0f && bb <= 0f && bl <= 0f) return
    if (BORDER_PATTERNS && strokePaint.patterns != 0 && drawBorderPatterns(
            canvas, wPx, hPx, floatArrayOf(bt, br, bb, bl), intArrayOf(cTop, cRight, cBottom, cLeft), radii,
            path, strokePaint, fillPaint,
        )
    ) return
    val uniformWidth = bt == br && br == bb && bb == bl && bt > 0f
    val uniformColor = cTop == cRight && cRight == cBottom && cBottom == cLeft
    val uniformRadius = radii == null || radii.all { it == radii[0] }
    if (uniformWidth && uniformColor && uniformRadius && cTop != 0) {
        strokePaint.strokeWidth = bt
        strokePaint.color = cTop
        val half = bt * 0.5f
        if (radii != null) {
            val r = (radii[0] - half).coerceAtLeast(0f)
            canvas.drawRoundRect(half, half, wPx - half, hPx - half, r, r, strokePaint)
        } else {
            canvas.drawRect(half, half, wPx - half, hPx - half, strokePaint)
        }
        return
    }
    val ink = if (bt > 0f) cTop else if (br > 0f) cRight else if (bb > 0f) cBottom else cLeft
    fun inked(width: Float, color: Int) = width <= 0f || color == ink
    val oneInk = inked(bt, cTop) && inked(br, cRight) && inked(bb, cBottom) && inked(bl, cLeft)
    if (radii != null && oneInk && (ink ushr 24) != 0) {
        // One path, because drawing the edges apart leaves a line along sides without a border.
        path.setBorderRing(wPx, hPx, bt, br, bb, bl, radii)
        fillPaint.color = ink
        canvas.drawPath(path, fillPaint)
        return
    }
    if (bt > 0f && cTop != 0) {
        fillPaint.color = cTop
        canvas.drawRect(0f, 0f, wPx, bt, fillPaint)
    }
    if (bb > 0f && cBottom != 0) {
        fillPaint.color = cBottom
        canvas.drawRect(0f, hPx - bb, wPx, hPx, fillPaint)
    }
    if (bl > 0f && cLeft != 0) {
        fillPaint.color = cLeft
        canvas.drawRect(0f, 0f, bl, hPx, fillPaint)
    }
    if (br > 0f && cRight != 0) {
        fillPaint.color = cRight
        canvas.drawRect(wPx - br, 0f, wPx, hPx, fillPaint)
    }
}

// Core chooses the observed axis. A clipped child can overflow in both directions.
internal fun SceneNode.moveScroll(x: Float, y: Float): Boolean {
    val before = reportOffset
    val token = inputIdentity()
    val motion = token.scroll ?: ScrollMotion().also { token.scroll = it }
    motion.x += x.toDouble() - scrollX
    motion.y += y.toDouble() - scrollY
    scrollX = x
    scrollY = y
    return reportOffset != before
}

internal interface VideoTouch {
    val accessibilityView: android.view.View? get() = null
    fun drawOverPoster(canvas: Canvas?) {}
    fun hitsBar(fromBottomDp: Float): Boolean
    fun tap()
}

/** A date, a file input, a `select`, a checkbox and a switch have an action of their own, which needs no record of the press. */
internal fun SceneState.recordsPress(id: Int) = !(DATE_PICKERS && isPicker(id)) &&
    !(SELECT_MENUS && isSelect(id)) && !(FILE_INPUTS && isFileInput(id)) && !(TOGGLES && nodes[id]?.isToggle == true)

internal fun shouldFirePressOnUp(
    dragging: Boolean,
    downTargetId: Int,
    downTargetGen: Int,
    scene: SceneState,
    downX: Float,
    downY: Float,
    upX: Float,
    upY: Float,
    touchSlopPx: Float,
    videoTap: VideoTouch? = null,
): Boolean {
    if (dragging || downTargetId == 0) return false
    // The down point passed the transformed hit test. Motion within slop stays a tap.
    if (ExactCanvasView.exceededTouchSlop(abs(upX - downX), abs(upY - downY), touchSlopPx)) return false
    val live = scene.nodes[downTargetId] ?: return false
    if (live.inert || live.isDisabled || live.isPointerNone || live.generation != downTargetGen) return false
    if (EXACT_VIDEO_CONTROLS_ENABLED && videoTap != null) {
        return live.kind == KIND_VIDEO && scene.videoControls?.invoke(live.id) === videoTap
    }
    return live.isPressable || INLINE_ATOMS && live.hearsAtoms
}

internal fun VelocityTracker?.scrollVelocity(owner: Int, index: Int, across: Boolean, maxFlingVel: Int): Float =
    if (index < 0) 0f else this?.let {
        it.computeCurrentVelocity(1000, maxFlingVel.toFloat())
        when {
            owner < 0 -> if (across) -it.xVelocity else -it.yVelocity
            across -> -it.getXVelocity(owner)
            else -> -it.getYVelocity(owner)
        }
    } ?: 0f

@Suppress("NOTHING_TO_INLINE")
internal inline fun SceneState.scrollStart(node: SceneNode, across: Boolean): Float =
    if (LIST_PLACEMENT && across == node.placesAcross) placements.gestureMin(node) else 0f

internal fun SceneState.scrollLimit(node: SceneNode, across: Boolean): Float =
    if (LIST_PLACEMENT && across == node.placesAcross) placements.gestureMax(node)
    else if (across) node.maxScrollX else node.maxScrollY

internal fun OverScroller.releaseScroll(
    scene: SceneState, node: SceneNode, across: Boolean, velocity: Float, minVelocity: Int, density: Float,
): Boolean {
    val minimum = scene.scrollStart(node, across)
    val maximum = scene.scrollLimit(node, across)
    val coast = abs(velocity) >= minVelocity
    if (maximum <= minimum || (!coast && !SCROLL_SNAP)) return false
    val x = (node.scrollX * density).roundToInt()
    val y = (node.scrollY * density).roundToInt()
    if (!SCROLL_SNAP) node.glideX = 0f
    var moves = false
    if (coast) {
        val start = (minimum * density).roundToInt()
        val limit = (maximum * density).roundToInt()
        if (across) {
            fling(x, y, velocity.roundToInt(), 0, start, limit, y, y)
        } else {
            fling(x, y, 0, velocity.roundToInt(), x, x, start, limit)
        }
        // A fling against an edge ends where it starts.
        moves = if (across) finalX != x else finalY != y
    }
    if (!SCROLL_SNAP) return moves

    // Choose in document points before rounding the destination to a display pixel.
    val projected = when {
        !coast -> if (across) node.scrollX else node.scrollY
        across -> finalX / density
        else -> finalY / density
    }
    val target = scene.keyboardMotion.settled { scene.snapTarget(node, across, projected, velocity / density) }
    node.glideX = 0f
    if (target == projected) return moves
    val delta = (target * density).roundToInt() - (if (across) x else y)
    if (delta == 0) {
        if (coast) forceFinished(true)
        return false
    }
    startScroll(x, y, if (across) delta else 0, if (across) 0 else delta)
    return true
}

internal fun isUnboundedQuiet(quietLo: Float, quietHi: Float): Boolean =
    quietLo == Float.NEGATIVE_INFINITY && quietHi == Float.POSITIVE_INFINITY

internal fun shouldWakeForScroll(y: Float, quietLo: Float, quietHi: Float, force: Boolean): Boolean =
    !isUnboundedQuiet(quietLo, quietHi) && (force || y < quietLo || y > quietHi)

// The canvas's own code, clear of the engine's native event kinds.
internal const val SCROLL_ENDED = 255

internal class CanvasScrollReports(
    private val scene: SceneState, private val onEnd: (SceneNode, String) -> Unit = { _, _ -> },
    private val snaps: SnapChanges? = null, private val onScrollReport: (Int, Float) -> Unit,
) {
    private val moved = ArrayList<ScrollOwner>(1)
    val owesEnd get() = moved.isNotEmpty() || SNAP_CHANGES && snaps?.owes == true
    private var deferred: ScrollOwner? = null
    private var pendingScrolls = if (LIST_REVEALS) LinkedHashMap<Int, ScrollOwner>() else null
    private var lastReported: ScrollOwner? = null
    private var lastReportedOffset = -1f
    private var scrollReportInFlight = false
    private var writesQueuedAt = -1L

    /** Whether this movement is the first to owe a `scrollend`. A placed list reports its own. */
    fun moved(node: SceneNode): Boolean {
        if (SNAP_CHANGES) snaps?.moved(node)
        return node.reportsScrollEnd &&
            !(LIST_PLACEMENT && (LIST_STRIP || !node.reportsScrollX) && scene.placements.owns(node)) &&
            moved.none { it.matches(node) } && moved.add(ScrollOwner(node))
    }

    /**
     * The movement came to rest: `scrollend` runs once, however many frames it took. A scroller that
     * goes on to its stop by itself ends by its id.
     */
    fun end(only: Int = 0) {
        if (SNAP_CHANGES) snaps?.rested(only)
        val due = moved.filter { (only == 0 || it.id == only) && !(SCROLL_SNAP && it.id in scene.unrested) }
        moved.removeAll(due)
        due.mapNotNull { scene.nodes[it.id]?.takeIf(it::matches) }.forEach(::sendEnd)
    }

    /** A row that closes by itself owes its end apart from the scroller that the finger moves. */
    fun slid(node: SceneNode, rested: Boolean) {
        moved.removeAll { it.matches(node) }
        if (rested && node.reportsScrollEnd) sendEnd(node)
    }

    private fun sendEnd(node: SceneNode) =
        onEnd(node, "${node.reportOffset}/${if (node.reportsScrollX) node.maxScrollX else node.maxScrollY}")

    fun discardAuthored(root: Int = 0, captured: Int = 0) {
        fun lost(owner: ScrollOwner) = scene.nodes[owner.id]?.let {
            owner.matches(it) && scene.canReplayScroll(it, root, owner.throughFade || owner.id == captured)
        } != true

        // The reply still releases the queue, but cannot silence an owner that reappears.
        lastReported = lastReported?.takeUnless(::lost)
        pendingScrolls?.let { if (it.isNotEmpty()) it.values.removeAll(::lost) }
        // A reveal can replace the queued write before the final gesture sync.
        deferred = deferred?.takeUnless {
            lost(it) || (writesQueuedAt != scene.applyStamp && scene.replaceDeferredScroll(it.id, it.generation, it.across))
        }
    }

    fun resetAuthored() {
        lastReported = lastReported?.takeUnless { scene.wroteScroll(it.id, it.across) }
        pendingScrolls?.values?.removeAll { scene.replaceDeferredScroll(it.id, it.generation, it.across) }
    }

    fun queueWrites(root: Int) {
        pendingScrolls = scene.queueScrollWrites(pendingScrolls, root) { moved(it) }
        deferred = deferred?.takeUnless { pendingScrolls?.containsKey(it.id) == true }
        writesQueuedAt = scene.applyStamp
    }

    fun discardDeferred(id: Int) {
        if (deferred?.id == id) deferred = null
    }

    fun discard(id: Int) {
        if (lastReported?.id == id) lastReported = null
        discardDeferred(id)
        pendingScrolls?.remove(id)
    }

    fun sendPending(renderRootOverride: Int, captured: Int = 0, moving: Int = 0) {
        val pending = pendingScrolls ?: return
        if (scrollReportInFlight) return
        // Only the reply tells us whether the displaced drag still needs to wake the engine.
        val held = pending[if (captured != 0) captured else moving]
        val node = held?.let { scene.nodes[it.id] }
        if (held != null && !held.settled && node != null && held.matches(node) &&
            node.reportOffset in node.quietLo..node.quietHi
        ) {
            deferred?.let { pending[it.id] = it }
            deferred = pending.remove(held.id)
        }
        scene.takePendingScroll(pending, renderRootOverride, captured)?.let { sendScrollReport(it) }
    }

    fun complete(nodeId: Int, hasDelta: Boolean, quietLo: Float, quietHi: Float) {
        scrollReportInFlight = false
        val owner = lastReported ?: return
        if (hasDelta || nodeId != owner.id) return
        val node = scene.nodes[nodeId] ?: return
        if (owner.matches(node) && quietLo <= quietHi) {
            node.quietLo = quietLo
            node.quietHi = quietHi
        }
    }

    fun offer(node: SceneNode, force: Boolean) {
        if (LIST_PLACEMENT && (LIST_STRIP || !node.reportsScrollX) && scene.placements.move(scene, node, force)) return
        val offset = node.reportOffset
        if (isUnboundedQuiet(node.quietLo, node.quietHi)) {
            discardDeferred(node.id)
            return
        }
        val defer = scrollReportInFlight || !shouldWakeForScroll(offset, node.quietLo, node.quietHi, force)
        val owner = if (defer && force) ScrollOwner(node, settled = true) else ownerOf(node)
        if (defer && pendingScrolls == null && deferred?.let { it.id != node.id } == true) {
            pendingScrolls = LinkedHashMap()
        }
        val pending = pendingScrolls
        if (pending != null) {
            deferred = pending.nextDeferred(deferred, owner, defer)
        } else if (defer || deferred?.id == node.id) {
            deferred = if (defer) owner else null
        }
        if (defer) return
        if (!force && lastReported === owner && offset == lastReportedOffset) return
        sendScrollReport(node, owner)
    }

    private fun ownerOf(node: SceneNode): ScrollOwner =
        lastReported?.takeIf { it.matches(node) }
            ?: deferred?.takeIf { !it.settled && it.matches(node) }
            ?: ScrollOwner(node)

    private fun sendScrollReport(node: SceneNode, owner: ScrollOwner = ownerOf(node)) {
        lastReported = owner
        lastReportedOffset = node.reportOffset
        // A captured move can report a hidden write before visibility returns.
        scene.scrollRequests?.get(node.id)?.takeIf {
            it.generation == owner.generation && it.across == owner.across
        }?.reportDue = false
        scrollReportInFlight = true
        onScrollReport(node.id, lastReportedOffset)
    }

    // A reply during a wheel handoff can make the old offset quiet before a reveal replaces it.
    fun finishWheel(root: Int) {
        if (!scrollReportInFlight) flush(root)
    }

    fun flush(renderRootOverride: Int, settled: Boolean = true, captured: Int = 0) {
        if (scrollReportInFlight) {
            if (!settled) return
            // A sibling reveal can move the last drag sample into the pending queue.
            val last = deferred?.takeIf { captured == 0 || it.id == captured } ?: pendingScrolls?.get(captured) ?: return
            val node = scene.nodes[last.id] ?: return
            if (!last.matches(node)) return
            val faded = captured != 0 && !scene.canReplayScroll(node, renderRootOverride) &&
                scene.canReplayScroll(node, renderRootOverride, captured = true)
            if (faded || !last.settled) {
                val report = ScrollOwner(node, throughFade = faded, settled = true)
                if (last === deferred) deferred = report else pendingScrolls?.put(captured, report)
            }
            return
        }
        val owner = deferred ?: return
        val node = scene.nodes[owner.id]
        val held = owner.id == captured
        deferred = null
        if (node != null && owner.matches(node) &&
            scene.canReplayScroll(node, renderRootOverride, held || owner.throughFade)
        ) offer(node, force = settled || owner.settled)
    }
}

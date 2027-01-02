package exact.android

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.os.SystemClock
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.VelocityTracker
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.widget.OverScroller
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sqrt

internal const val SCROLL_ZOOM = true

/** On a scroller: a person zooms its child, and its scroll row ends with the most that it grows. */
private const val FLAG_SCROLL_ZOOM = FLAG_FIELD_BLUR

private const val ZOOM_END = 83
private const val DOUBLE_TAP = 2f
private const val GLIDE_MS = 300f
private const val AX_ZOOM_IN = 0x02060000
private const val AX_ZOOM_OUT = 0x02070000

private const val SHARP_SIDE = 2048f

/** Half of the image store's cache, at 4 bytes a pixel: a picture that does not fit is decoded again for each frame. */
private val sharpPixels = (Runtime.getRuntime().maxMemory() / 8L).coerceIn(12L shl 20, 32L shl 20) / 8f

/** Where one axis starts to draw the child, and how far the scroller reaches. */
internal class ZoomAxis(val start: Float, val extent: Float)

/**
 * The child is in the middle while it is smaller than the port. A child that was larger at zoom 1 keeps
 * the room that its layout has around it.
 */
internal fun zoomAxis(port: Float, from: Float, size: Float, content: Float, scale: Float): ZoomAxis {
    val shown = size * scale
    if (shown <= port) return ZoomAxis((port - shown) / 2f, port)
    return if (size > port) ZoomAxis(from, shown + maxOf(0f, content - size)) else ZoomAxis(0f, shown)
}

/** How far a person has zoomed one scroller (LLP 1172.002). */
internal class Zoom(val id: Int, val generation: Int, var initial: Float, val centerX: Float, val centerY: Float) {
    var reports = false
    var last: String? = null
    var most = 1f
    var scale = 1f
    var child: SceneNode? = null
    var childId = 0
    var childGeneration = 0
    var source = ""
    var x = ZoomAxis(0f, 0f)
    var y = ZoomAxis(0f, 0f)
    val sample = GestureController.TransformState()

    // Layout can replace the nodes and clamp their offsets before placeZooms runs.
    var portW = 0f
    var portH = 0f
    var width = 0f
    var height = 0f
    var offsetX = 0f
    var offsetY = 0f
    var aspect = 0f
    var picture: WeakReference<Bitmap>? = null

    fun remember(node: SceneNode) {
        offsetX = node.scrollX
        offsetY = node.scrollY
    }

    /** Distance from the middle of the picture scales with the fitted pixels, excluding the margins. */
    fun resize(node: SceneNode): ZoomPoint? {
        val child = child ?: return null
        if (scale <= 1f || width <= 0f || height <= 0f || child.width <= 0f || child.height <= 0f ||
            (portW == node.width && portH == node.height && width == child.width && height == child.height)
        ) return null
        fun fitted(w: Float, h: Float) = if (child.objectFit == FIT_CONTAIN) minOf(w, h * aspect) else maxOf(w, h * aspect)
        val ratio = if (aspect > 0f && (child.objectFit == FIT_CONTAIN || child.objectFit == FIT_COVER))
            fitted(child.width, child.height) / fitted(width, height) else null
        val dx = offsetX + portW / 2f - x.start - width * scale / 2f
        val dy = offsetY + portH / 2f - y.start - height * scale / 2f
        val change = minOf(scale, most) / scale
        return ZoomPoint(dx * change * (ratio ?: (child.width / width)), dy * change * (ratio ?: (child.height / height)))
    }

    /** How much larger the pictures inside are decoded, until the zoom is back at 1. */
    var detail = 1f
    var motion: Runnable? = null

    fun place(node: SceneNode, to: Float) {
        val child = child ?: return
        portW = node.width
        portH = node.height
        width = child.width
        height = child.height
        scale = to.coerceIn(1f, most)
        x = zoomAxis(node.width, child.x, child.width, node.contentWidth, scale)
        y = zoomAxis(node.height, child.y, child.height, node.contentHeight, scale)
        // A transform scales about the middle of the box.
        sample.tx = x.start - child.x + (scale - 1f) * child.width / 2f
        sample.ty = y.start - child.y + (scale - 1f) * child.height / 2f
        sample.scale = scale
        sample.scaleY = scale
        node.travelX = node.maxScrollX
        if (scale == 1f) {
            detail = 1f
            picture = null
        } else while (detail < minOf(scale, 4f)) detail *= 2f
    }
}

open class ZoomNode : ScrollClipNode() {
    internal var zoom: Zoom? = null
}

internal val SceneNode.extentX: Float get() = zoom?.takeIf { it.child != null }?.x?.extent ?: contentWidth
internal val SceneNode.extentY: Float get() = zoom?.takeIf { it.child != null }?.y?.extent ?: contentHeight
internal val SceneNode.isZoomed: Boolean get() = (zoom?.scale ?: 1f) > 1f
internal val SceneNode.zooms: Boolean get() = zoom != null

private class Tap(val node: Int, val time: Long, val x: Float, val y: Float)

open class ScrollZoomHost : PullRefreshHost() {
    /** By the id of the scroller: a whole delta replaces the nodes. */
    internal val zooms = HashMap<Int, Zoom>()
    /** By the id of the child. */
    internal val zoomedChildren = HashMap<Int, Zoom>()
    internal var zoomTouch: ZoomTouch? = null
    private var lastTap: Tap? = null

    /** Whether a tap follows another one closely enough to make a double tap. */
    internal fun pairs(node: SceneNode, down: MotionEvent, at: MotionEvent, slop: Int): Boolean {
        val last = lastTap
        val pair = last != null && last.node == node.id && hypot(at.x - last.x, at.y - last.y) < slop &&
            down.eventTime - last.time <= ViewConfiguration.getDoubleTapTimeout()
        lastTap = if (pair) null else Tap(node.id, at.eventTime, at.x, at.y)
        return pair
    }

    internal fun forgetTap() {
        lastTap = null
    }
}

internal fun SceneNode.rememberZoomOffset() { zoom?.remember(this) }
internal fun SceneNode.forgetZoom() {
    zoom = null
}

internal fun SceneState.readZoom(node: SceneNode, buf: ByteBuffer) {
    if (node.flags and FLAG_SCROLL_ZOOM == 0 || !node.isScrollable) {
        node.zoom = null
        return
    }
    val most = buf.float.also { check(it.isFinite() && it >= 1f) { "invalid zoom" } }
    val initial = buf.float
    val x = buf.float
    val y = buf.float
    check(initial in 1f..most && x in 0f..1f && y in 0f..1f) { "invalid initial zoom" }
    val reports = buf.float
    check(reports == 0f || reports == 1f) { "invalid zoom reporting flag" }
    val zoom = zooms[node.id]?.takeIf { it.generation == node.generation }
        ?: Zoom(node.id, node.generation, initial, x, y).also { zooms[node.id] = it }
    zoom.most = most
    if (zoom.reports != (reports == 1f)) zoom.last = null
    zoom.reports = reports == 1f
    node.zoom = zoom
}

/** Follows a new layout. A new child, or a new picture in it, starts at 1. */
internal fun SceneState.placeZooms(canvas: ExactCanvasView) {
    if (zooms.isEmpty()) return
    zoomedChildren.clear()
    zooms.entries.removeAll { (id, zoom) ->
        (nodes[id]?.zoom !== zoom).also { if (it) canvas.stop(zoom) }
    }
    for ((id, zoom) in zooms) {
        val node = nodes.getValue(id)
        val child = node.children.firstOrNull { it in nodes }?.let { nodes[it] }
        val same = child != null && zoom.childId == child.id && zoom.childGeneration == child.generation &&
            zoom.source == child.imageUrl
        if (!same) {
            canvas.stop(zoom)
            if (zoom.child != null) zoom.initial = 1f
            zoom.scale = zoom.initial
            zoom.last = null
            zoom.aspect = 0f
            zoom.childId = child?.id ?: 0
            zoom.childGeneration = child?.generation ?: 0
            zoom.source = child?.imageUrl ?: ""
        }
        zoom.child = child ?: continue
        zoomedChildren[child.id] = zoom
        val centre = zoom.resize(node)
        zoom.place(node, zoom.scale)
        if (zoom.initial > 1f) {
            if (child.width <= 0f || child.height <= 0f || node.width <= 0f || node.height <= 0f) continue
            val x = zoom.x.start + zoom.centerX * child.width * zoom.scale - node.width / 2f
            val y = zoom.y.start + zoom.centerY * child.height * zoom.scale - node.height / 2f
            node.moveScroll(x.coerceIn(0f, node.maxScrollX), y.coerceIn(0f, node.maxScrollY))
            zoom.remember(node)
        } else if (centre != null) {
            canvas.stop(zoom)
            canvas.panTo(node,
                zoom.x.start + (child.width * zoom.scale - node.width) / 2f + centre.x,
                zoom.y.start + (child.height * zoom.scale - node.height) / 2f + centre.y)
        } else if (node.scrollX > node.maxScrollX || node.scrollY > node.maxScrollY) {
            canvas.panTo(node, node.scrollX, node.scrollY)
        } else zoom.remember(node)
        zoom.initial = 1f
    }
}

internal fun SceneState.anyZoomed() = zoomedChildren.values.any { it.sample.hasNonIdentity() }

/** The transform of a child that its scroller places. */
internal fun SceneState.zoomed(id: Int, base: GestureController.TransformState?): GestureController.TransformState? {
    val sample = zoomedChildren[id]?.sample ?: return base
    // The child can fade in the meantime.
    sample.opacity = base?.opacity ?: 1f
    sample.opacityOverride = base?.opacityOverride ?: Float.NaN
    return if (sample.hasNonIdentity()) sample else base
}

/** Zooms with what lay under [from] in the port at [to], as near as the extent allows. */
private fun ExactCanvasView.zoomTo(node: SceneNode, zoom: Zoom, scale: Float, from: ZoomPoint, to: ZoomPoint) {
    val child = zoom.child ?: return
    if (child.width <= 0f || child.height <= 0f) return
    val across = (node.scrollX + from.x - zoom.x.start) / zoom.scale
    val down = (node.scrollY + from.y - zoom.y.start) / zoom.scale
    zoom.place(node, scale)
    panTo(node, zoom.x.start + across * zoom.scale - to.x, zoom.y.start + down * zoom.scale - to.y)
}

private fun ExactCanvasView.stop(zoom: Zoom) {
    removeCallbacks(zoom.motion ?: return)
    zoom.motion = null
}

/** Runs [step] in each frame until it returns false. */
private fun ExactCanvasView.animate(zoom: Zoom, step: () -> Boolean) {
    stop(zoom)
    zoom.motion = object : Runnable {
        override fun run() {
            if (zoom.motion !== this) return
            if (step()) return postOnAnimation(this)
            zoom.motion = null
            restPan(zoom)
        }
    }.also { postOnAnimation(it) }
}

private fun ExactCanvasView.glideTo(scene: SceneState, id: Int, zoom: Zoom, scale: Float, at: ZoomPoint) {
    val node = scene.nodes[id] ?: return
    if (!ValueAnimator.areAnimatorsEnabled()) {
        stop(zoom)
        zoomTo(node, zoom, scale, at, at)
        return restPan(zoom)
    }
    val from = zoom.scale
    val began = SystemClock.uptimeMillis()
    // Every frame starts from here, so that the offsets do not round 20 times.
    val child = zoom.childId
    val across = (node.scrollX + at.x - zoom.x.start) / from
    val down = (node.scrollY + at.y - zoom.y.start) / from
    animate(zoom) {
        val now = scene.nodes[id]?.takeIf { it.zoom === zoom && zoom.childId == child }
        val way = ((SystemClock.uptimeMillis() - began) / GLIDE_MS).coerceIn(0f, 1f)
        if (now != null) {
            zoom.place(now, from * (scale / from).pow(1f - (1f - way).pow(3)))
            panTo(now, zoom.x.start + across * zoom.scale - at.x, zoom.y.start + down * zoom.scale - at.y)
        }
        now != null && way < 1f
    }
}

/** A point in the port of a scroller, in dp. */
internal class ZoomPoint(val x: Float, val y: Float)

/** A touch that began on a scroller that zooms. */
internal class ZoomTouch(
    private val canvas: ExactCanvasView, private val scene: SceneState, private val hit: CanvasHitResult,
    private val node: SceneNode, val zoom: Zoom, private val place: FieldPlacement, down: MotionEvent,
) : ScaleGestureDetector.SimpleOnScaleGestureListener() {
    private val down = MotionEvent.obtain(down)
    private val detector = ScaleGestureDetector(canvas.context, this).apply { isQuickScaleEnabled = false }
    private val tracker = VelocityTracker.obtain()
    private val taps = (node.motion?.policy ?: 0) and MANIPULATION == 0 && hit.pressableId == 0 && hit.gestures.isEmpty() &&
        hit.videoTap == null
    private var pointer = down.getPointerId(0)
    private var lastX = down.x
    private var lastY = down.y
    private var focus = ZoomPoint(0f, 0f)

    /** Whether the zoom has the touch. Until then the page can still scroll with it. */
    var claimed = false
        private set

    init {
        detector.onTouchEvent(down)
        tracker.addMovement(down)
    }

    val live get() = scene.nodes[node.id] === node && node.zoom === zoom

    private fun point(x: Float, y: Float) = ZoomPoint(
        (x / canvas.density - place.x) / place.scale, (y / canvas.density - place.y) / place.scaleY,
    )

    private fun claim(event: MotionEvent) {
        if (claimed) return
        claimed = true
        scene.forgetTap()
        canvas.yieldTouch(event)
    }

    override fun onScaleBegin(detector: ScaleGestureDetector): Boolean {
        focus = point(detector.focusX, detector.focusY)
        return true
    }

    override fun onScale(detector: ScaleGestureDetector): Boolean {
        val to = point(detector.focusX, detector.focusY)
        canvas.zoomTo(node, zoom, zoom.scale * detector.scaleFactor, focus, to)
        focus = to
        return true
    }

    /** Whether a drag of one finger pans the photo. At an edge, a scroller around it takes the drag. */
    private fun pans(dx: Float, dy: Float): Boolean {
        if (!node.isZoomed) return false
        val across = horizontalDrag(dx, dy)
        val offset = if (across) node.scrollX else node.scrollY
        val limit = if (across) node.maxScrollX else node.maxScrollY
        val room = if ((if (across) dx else dy) < 0f) limit - offset else offset
        val way = panWay(dx, dy)
        val outer = hit.scrollables.indices.any { index ->
            hit.scrollerAt(index, scene, way)?.let { it.id != node.id && if (across) it.canScrollX else it.canScrollY } == true
        }
        if (room > 0.5f || !outer) return true
        hit.pass(node.id)
        return false
    }

    fun move(event: MotionEvent): Boolean {
        detector.onTouchEvent(event)
        tracker.addMovement(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_POINTER_DOWN -> claim(event)
            MotionEvent.ACTION_POINTER_UP -> {
                val left = if (event.actionIndex == 0) 1 else 0
                pointer = event.getPointerId(left)
                lastX = event.getX(left)
                lastY = event.getY(left)
                tracker.clear()
            }
            MotionEvent.ACTION_MOVE -> if (event.pointerCount == 1) drag(event)
            MotionEvent.ACTION_UP -> if (claimed) release() else tap(event)
            MotionEvent.ACTION_CANCEL -> if (claimed) canvas.restPan(zoom)
        }
        return claimed
    }

    private fun drag(event: MotionEvent) {
        val index = event.findPointerIndex(pointer)
        if (index < 0) return
        val x = event.getX(index)
        val y = event.getY(index)
        if (!claimed) {
            val dx = x - down.x
            val dy = y - down.y
            if (!ExactCanvasView.exceededTouchSlop(abs(dx), abs(dy), canvas.touchSlop.toFloat())) return
            if (!pans(dx, dy)) return scene.dropZoomTouch()
            claim(event)
            val slop = minOf(1f, canvas.touchSlop / hypot(dx, dy))
            lastX = down.x + dx * slop
            lastY = down.y + dy * slop
        }
        val byX = (x - lastX) / canvas.density / place.scale
        val byY = (y - lastY) / canvas.density / place.scaleY
        canvas.panTo(node, node.scrollX - byX, node.scrollY - byY)
        lastX = x
        lastY = y
    }

    private fun release() {
        val density = canvas.density
        tracker.computeCurrentVelocity(1000, ViewConfiguration.get(canvas.context).scaledMaximumFlingVelocity.toFloat())
        val vx = -tracker.getXVelocity(pointer) / place.scale
        val vy = -tracker.getYVelocity(pointer) / place.scaleY
        val least = ViewConfiguration.get(canvas.context).scaledMinimumFlingVelocity
        if (!node.isZoomed || hypot(vx, vy) < least) return canvas.restPan(zoom)
        val scroller = OverScroller(canvas.context)
        scroller.fling(
            (node.scrollX * density).roundToInt(), (node.scrollY * density).roundToInt(), vx.roundToInt(), vy.roundToInt(),
            0, (node.maxScrollX * density).roundToInt(), 0, (node.maxScrollY * density).roundToInt(),
        )
        canvas.animate(zoom) {
            val moves = live && scroller.computeScrollOffset()
            if (moves) canvas.panTo(node, scroller.currX / density, scroller.currY / density)
            moves
        }
    }

    private fun tap(event: MotionEvent) {
        val slop = ViewConfiguration.get(canvas.context).scaledDoubleTapSlop
        if (!taps || event.eventTime - down.eventTime >= ViewConfiguration.getLongPressTimeout()) return scene.forgetTap()
        if (!scene.pairs(node, down, event, slop)) return
        canvas.glideTo(scene, node.id, zoom, if (zoom.scale > 1f) 1f else DOUBLE_TAP, point(event.x, event.y))
    }

    fun close() {
        down.recycle()
        tracker.recycle()
    }
}

private fun SceneState.dropZoomTouch() {
    zoomTouch?.close()
    zoomTouch = null
}

/** Remember a touch that begins on a scroller that zooms. */
internal fun SceneState.holdZoom(canvas: ExactCanvasView, hit: CanvasHitResult, event: MotionEvent) {
    dropZoomTouch()
    val node = hit.scrollables.firstNotNullOfOrNull { id -> nodes[id]?.takeIf { it.zoom != null } } ?: return forgetTap()
    val zoom = node.zoom ?: return
    if (zoom.motion != null) {
        canvas.stop(zoom)
        canvas.restPan(zoom)
    }
    val place = FieldPlacement()
    if (!place.resolve(this, node, canvas.renderRootOverride, canvas.density, canvas::restingTransform)) return
    zoomTouch = ZoomTouch(canvas, this, hit, node, zoom, place, event)
}

/** Zoom or pan with a touch. False leaves the touch to the canvas. */
internal fun SceneState.touchZoom(canvas: ExactCanvasView, event: MotionEvent): Boolean {
    val touch = zoomTouch ?: return false
    if (!touch.claimed && (!touch.live || canvas.draggingScroll)) {
        dropZoomTouch()
        return false
    }
    // A touch that lost its photo still belongs to it.
    val takes = !touch.live || touch.move(event)
    val action = event.actionMasked
    if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) dropZoomTouch()
    return takes
}

internal fun SceneState.cancelZoomTouch(canvas: ExactCanvasView) {
    zoomTouch?.takeIf { it.claimed }?.let { canvas.restPan(it.zoom) }
    dropZoomTouch()
}

/** The scroller whose zoom a screen reader changes on this node: the scroller or its child. */
private fun SceneState.zoomingFor(node: SceneNode): SceneNode? =
    (if (node.zoom != null) node else nodes[node.parentId]?.takeIf { it.zoom?.childId == node.id })
        ?.takeIf { !it.isDisabled && it.zoom?.child != null }

internal fun SceneState.offerZoom(info: AccessibilityNodeInfo, node: SceneNode) {
    val zoom = zoomingFor(node)?.zoom ?: return
    if (zoom.scale < zoom.most) info.addAction(AccessibilityAction(AX_ZOOM_IN, "Zoom in"))
    if (zoom.scale > 1f) info.addAction(AccessibilityAction(AX_ZOOM_OUT, "Zoom out"))
}

internal fun SceneState.zoomByAction(canvas: ExactCanvasView, node: SceneNode, action: Int): Boolean {
    if (action != AX_ZOOM_IN && action != AX_ZOOM_OUT) return false
    val scroller = zoomingFor(node) ?: return false
    val zoom = scroller.zoom ?: return false
    val to = (if (action == AX_ZOOM_IN) zoom.scale * DOUBLE_TAP else zoom.scale / DOUBLE_TAP).coerceIn(1f, zoom.most)
    if (to == zoom.scale) return false
    canvas.glideTo(this, scroller.id, zoom, to, ZoomPoint(scroller.width / 2f, scroller.height / 2f))
    return true
}

/** Moves a zoomed scroller on both axes. [restPan] ends the movement. */
private fun ExactCanvasView.panTo(node: SceneNode, x: Float, y: Float) {
    val report = node.moveScroll(x.coerceIn(0f, node.maxScrollX), y.coerceIn(0f, node.maxScrollY))
    scrolledLocally(node)
    if (report) {
        reports.moved(node)
        reports.offer(node, force = false)
    }
    invalidate()
}

internal fun ExactCanvasView.reportPan(node: SceneNode?) {
    node?.zoom?.let { reportZoom(it) }
}

private fun ExactCanvasView.restPan(zoom: Zoom) {
    reportZoom(zoom)
    reports.flush(renderRootOverride)
    reports.end()
}

private fun ExactCanvasView.reportZoom(zoom: Zoom) {
    val node = scene.nodes[zoom.id]
    if (node != null && node.zoom === zoom && zoom.reports && zoom.width > 0f && zoom.height > 0f) {
        val x = (node.scrollX + node.width / 2f - zoom.x.start) / (zoom.width * zoom.scale)
        val y = (node.scrollY + node.height / 2f - zoom.y.start) / (zoom.height * zoom.scale)
        val value = "${zoom.scale},${x.coerceIn(0f, 1f)},${y.coerceIn(0f, 1f)}"
        if (zoom.last != value) {
            zoom.last = value
            commitGesture(node.id, ZOOM_END, value)
        }
    }
}

/** The picture for a box of this size, or a sharper one where a zoom enlarges it and that one is ready. */
internal inline fun SceneState.pictureFor(node: SceneNode, w: Float, h: Float, fetch: (Int, Int) -> Bitmap?): Bitmap? {
    val by = detailOf(node, w, h)
    val sharp = if (by > 1.1f) fetch(ceil(w * by).toInt(), ceil(h * by).toInt()) else null
    val bitmap = sharp ?: fetch(ceil(w).toInt(), ceil(h).toInt())
    if (zoomedChildren.isEmpty()) return bitmap
    val zoom = zoomedChildren[node.id] ?: return bitmap
    // Keep drawing the old size during a turn without keeping evicted pixels alive.
    if (bitmap == null) return zoom.picture?.get()
    zoom.aspect = bitmap.width.toFloat() / bitmap.height
    if (zoom.scale > 1f && zoom.picture?.get() !== bitmap) zoom.picture = WeakReference(bitmap)
    return bitmap
}

internal fun SceneState.detailOf(node: SceneNode, w: Float, h: Float): Float {
    // Another fit, or a blur, draws a larger bitmap in another way.
    if (zoomedChildren.isEmpty() || node.objectFit !in intArrayOf(FIT_FILL, FIT_CONTAIN, FIT_COVER)) return 1f
    var at: SceneNode? = node
    while (at != null) {
        zoomedChildren[at.id]?.let { zoom ->
            var width = w
            var height = h
            var detail = zoom.detail
            // The decoder fills the request on both axes. A contained image may already
            // have enough pixels at the ordinary size when the port is wide.
            if (at === node && zoom.aspect > 0f && node.objectFit == FIT_CONTAIN) {
                width = maxOf(w, h * zoom.aspect)
                height = width / zoom.aspect
                detail *= minOf(w, h * zoom.aspect) / width
            }
            return minOf(detail, SHARP_SIDE / maxOf(width, height), sqrt(sharpPixels / (width * height))).coerceAtLeast(1f)
        }
        at = nodes[at.parentId]
    }
    return 1f
}

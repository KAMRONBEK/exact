package exact.android

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.view.Choreographer
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import kotlin.math.abs

internal const val SHARED_ELEMENTS = true

/** How a view transition moves by default: https://drafts.csswg.org/css-view-transitions-1/#ua-styles */
private val EASE = CanvasTiming(curve = 1, duration = 0.25f, delay = 0f, p1 = 0f, p2 = 0f, p3 = 0f, p4 = 0f)

/** The elements that fly in from the place where another element showed their name (LLP 1013.000). */
open class SharedOwner : ElementActionOwner() {
    internal val shared = SharedElements()
}

/**
 * An element as the window shows it, in dp. [opacity] counts the boxes around it. [fits] is the share that each
 * `object-fit` has in the place of its picture. [cut] is whether a box around it hides a part of it.
 */
private class Look(
    val x: Float, val y: Float, val width: Float, val height: Float, val radii: FloatArray, val background: Int,
    val opacity: Float, val fits: FloatArray, val cut: Boolean = false,
) {
    /** The same element on a page that the preview of Back has scaled and moved. */
    fun on(page: FloatArray): Look {
        val (scale, dx, dy) = page
        return Look(
            x * scale + dx, y * scale + dy, width * scale, height * scale,
            FloatArray(8) { radii[it] * scale }, background, opacity, fits,
        )
    }

    fun toward(to: Look, part: Float): Look {
        fun mix(from: Float, to: Float) = from + (to - from) * part
        return Look(
            mix(x, to.x), mix(y, to.y), mix(width, to.width), mix(height, to.height),
            FloatArray(8) { mix(radii[it], to.radii[it]) }, mix(background, to.background, part),
            mix(opacity, to.opacity), FloatArray(fits.size) { mix(fits[it], to.fits[it]) },
        )
    }
}

private class Holder(val id: Int, val generation: Int)

/** Where a flight began, in the coordinates of the parent of the element that flies. */
private class Flight(val x: Float, val y: Float, val from: Look)

/** Moves [parts] from 0 to 1. The motion library moves a box one unit across for each. */
internal class Fades(
    private val scene: SceneState, private val parts: HashMap<Int, Float>, private val show: () -> Unit,
) : Choreographer.FrameCallback {
    private val out = DoubleArray(4)
    private var handle = 0L
    private var scheduled = false

    fun start(id: Int, timing: CanvasTiming) {
        if (!ValueAnimator.areAnimatorsEnabled()) return
        if (handle == 0L) handle = LayoutNative.create()
        check(LayoutNative.advance(handle, System.nanoTime() * 1e-9))
        check(LayoutNative.observe(handle, id, 0.0, 0.0, 0.0, 0.0, -1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0))
        with(timing) {
            check(LayoutNative.observe(handle, id, 1.0, 0.0, 0.0, 0.0, curve, duration.toDouble(), delay.toDouble(),
                p1.toDouble(), p2.toDouble(), p3.toDouble(), p4.toDouble()))
        }
        parts[id] = 0f
        sample()
    }

    private fun sample() {
        for (id in parts.keys.toList()) {
            scene.markEnclosingRowDirty(id)
            if (LayoutNative.sample(handle, id, out)) parts[id] = out[0].toFloat().coerceIn(0f, 1f) else parts.remove(id)
        }
        if (parts.isEmpty()) return clear()
        if (!scheduled) Choreographer.getInstance().postFrameCallback(this)
        scheduled = true
    }

    override fun doFrame(frameTimeNanos: Long) {
        scheduled = false
        if (handle == 0L) return
        check(LayoutNative.advance(handle, frameTimeNanos * 1e-9))
        if (ValueAnimator.areAnimatorsEnabled()) sample() else clear()
        show()
    }

    fun clear() {
        if (scheduled) Choreographer.getInstance().removeFrameCallback(this)
        scheduled = false
        for (id in parts.keys) scene.markEnclosingRowDirty(id)
        parts.clear()
        if (handle != 0L) LayoutNative.destroy(handle)
        handle = 0L
    }
}

internal class SharedElements {
    private val names = HashMap<Int, String>()
    private val leaving = HashMap<String, Look>()
    private val flights = HashMap<Int, Flight>()
    private val pictures = HashMap<String, WeakReference<Bitmap>>()

    /** The element that shows each name, or null while several do. */
    private var holders = HashMap<String, Holder?>()

    /** The canvas, whose preview of Back also moves the pages. */
    var view: ExactCanvasView? = null
        set(value) {
            layer?.lower()
            layer = null
            field = value
        }
    private var layer: RaisedLayer? = null

    /** The flying element that [draw] draws, as it looks now. */
    private var drawn: Pair<SceneNode, Look>? = null

    /** How opaque each picture is that fades in where it is, from 0 to 1. */
    internal val fading = HashMap<Int, Float>(0)
    internal var fades: Fades? = null
    private val picturePaint by lazy { Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG) }

    /** The page that a Back gesture let go: its scale, and the offset that places it, in dp. */
    var held: FloatArray? = null

    /** A flight leaves that page from an element that the preview of Back did not carry. */
    private var tears = false

    /** The page that a finger moves, or 0. */
    private var page = 0

    /** The elements of that page, each with the one of the same name on the page beneath. */
    private var pairs = emptyMap<Int, Int>()

    /** The displayed start of each flight a swipe took over, and where a return began. */
    private var interrupted = emptyMap<Int, Look>()
    private var returningFrom = 0f

    /** Which named elements the recording of a closing page left out. */
    private var omitted = emptyMap<Int, Boolean>()

    /** How far each of them is on its way to the other, from 0 to 1. */
    private var part = 0f

    /** The elements whose place stays empty, because another one shows for them. */
    private var hidden = emptySet<Int>()

    /** Whether the pages move or fade, so that an element that has landed cannot go back to its own yet. */
    private var paging = false

    val flying get() = flights.isNotEmpty()

    /** Whether an element is on its way to another place. A flight can also start and end in the same place. */
    fun moves(scene: SceneState) = flying && flights.keys.any { scene.nodeById(it)?.animatingLayout == true }

    fun read(scene: SceneState, node: SceneNode, buf: ByteBuffer) {
        if (buf.get(buf.position()).toInt() != 0x26) {
            names.remove(node.id)
            return
        }
        buf.get()
        names[node.id] = scene.readUtf8(buf)
    }

    /** Remember how the elements look that a change removes or mounts anew. */
    fun leave(scene: SceneState, ids: IntArray) {
        for (id in ids) {
            val name = names.remove(id) ?: continue
            if (held == null) held = view?.heldPage()
            if (holders[name]?.id == id) look(scene, id)?.let { leaving[name] = held?.takeIf { id !in pairs }?.let(it::on) ?: it }
            flights.remove(id)
            fading.remove(id)
        }
    }

    /** After a change, let each name fly to the element that shows it now. */
    fun commit(scene: SceneState, whole: Boolean) {
        if (names.isEmpty() && holders.isEmpty()) return
        if (whole) names.keys.retainAll { scene.nodeById(it) != null }
        val before = holders
        val now = HashMap<String, Holder?>()
        for ((id, name) in names) {
            val node = scene.nodeById(id) ?: continue
            if (scene.isPresented(node)) now[name] = if (name in now) null else Holder(id, node.generation)
        }
        holders = now
        // Read each start first, while the flights that end here still show how their element looks.
        val starts = ArrayList<Pair<Int, Look>>()
        val left = HashSet<Int>()
        if (!whole && !(MOTION_TRANSACTION && scene.still) && (held != null || view?.predictiveBack?.let { it.isActive && !it.sliding } != true)) {
            for ((name, holder) in now) {
                val old = before[name] ?: continue
                if (holder == null || holder.id == old.id && holder.generation == old.generation) continue
                if (scene.layoutMotion.staysStill(holder.id)) continue
                val from = leaving[name] ?: look(scene, old.id)
                if (fadesIn(scene, holder.id, old.id, from)) {
                    val fades = fades ?: Fades(scene, fading) { view?.layoutFrame() }.also { fades = it }
                    scene.layoutMotion.transition(holder.id)?.let { fades.start(holder.id, it) }
                    continue
                }
                starts.add(holder.id to (from ?: continue))
                left.add(old.id)
                tears = tears || old.id !in pairs
            }
        }
        prune(scene)
        for ((id, from) in starts) fly(scene, checkNotNull(scene.nodeById(id)), from)
        // A change can give a card its name as the page closes. A recording with the wrong
        // elements would show two copies of a picture, or leave a hole in the page.
        if (omitted.any { (id, skipped) -> skipped != (id in left) }) view?.predictiveBack?.forgetLeavingPage()
        omitted = emptyMap()
        if (starts.isNotEmpty()) hide(scene, covered(scene, hidden + left))
        leaving.clear()
        pictures.keys.retainAll(names.values.toSet())
    }

    /**
     * Once the boxes have begun to move, forget the flights that had nothing to animate. With routes, [follow] does
     * so when it knows whether this change also moves the pages.
     */
    fun settle(scene: SceneState) {
        if (!ExactPredictiveBack.ENABLED || view == null) prune(scene)
        if (flying && held != null && tears) view?.letGoOfPage()
        held = null
        tears = false
    }

    /** Forget the flights that have ended or whose element no longer shows its name. */
    fun prune(scene: SceneState) {
        if (flying) flights.keys.retainAll { id ->
            val stays = holders[names[id].orEmpty()]?.id == id && (paging || scene.nodeById(id)?.animatingLayout == true)
            if (!stays) scene.markEnclosingRowDirty(id)
            stays
        }
        if (!flying && page == 0) hide(scene, emptySet())
    }

    /**
     * While a finger moves a page, take along each element whose name is also on the page beneath. It is as far on its
     * way there as the page is on its own. A change of the scene has `renewed` the elements.
     */
    fun follow(canvas: ExactCanvasView, renewed: Boolean) {
        val pb = canvas.predictiveBack ?: return
        val scene = canvas.scene
        val top = scene.nodes[pb.followed]
        val above = top?.id ?: 0
        // A page that grows takes its elements along.
        paging = pb.isActive && !pb.zooming
        part = pb.easedProgress
        if (above != page || renewed && above != 0) {
            val started = above != page
            page = above
            pairs = if (above == 0) emptyMap() else between(scene, above, pb.incomingNodeIds)
            if (started) {
                interrupted = if (!flying || pairs.isEmpty()) emptyMap() else pairs.keys.filter { it in flights }
                    .associateWith { onPage(scene, checkNotNull(scene.nodeById(it))) }
                returningFrom = 0f
                if (above != 0) land(scene, above)
            }
            hide(scene, if (above != 0) pairs.keys + pairs.values else if (flying) covered(scene, hidden) else emptySet())
            if (pairs.isNotEmpty() && layer == null) layer = canvas.raise { canvas.drawFlights(scene, it) }
        }
        if (interrupted.isNotEmpty() && returningFrom == 0f && pb.phase == ExactPredictiveBack.Phase.SETTLING_CANCEL) {
            returningFrom = part
        }
        prune(scene)
        // A field is a view of its own and would stay when its page fades.
        pb.fades = pairs.isNotEmpty() && top != null && scene.isDrawn(top)
    }

    /** Whether an element will fly from the page `above` to the page `beneath`. */
    fun flies(scene: SceneState, above: Int, beneath: Int) = between(scene, above, intArrayOf(beneath)).isNotEmpty()

    /** Take a picture of the page `above` without the elements that will fly from it to the page `beneath`. */
    fun without(scene: SceneState, above: Int, beneath: Int, picture: () -> Unit) {
        val fly = between(scene, above, intArrayOf(beneath)).keys
        val before = hidden
        hide(scene, before + fly)
        try {
            omitted = buildMap {
                for (id in names.keys) {
                    val node = scene.nodeById(id) ?: continue
                    if (scene.shows(node, above)) put(id, hides(node))
                }
            }
            picture()
        } finally {
            hide(scene, before)
        }
    }

    /** The elements in view on the page `above` that have a name in common with one on a page `beneath`. */
    private fun between(scene: SceneState, above: Int, beneath: IntArray): Map<Int, Int> {
        if (names.isEmpty()) return emptyMap()
        val upper = HashMap<String, Int>()
        val lower = HashMap<String, Int>()
        for ((id, name) in names) {
            val node = scene.nodeById(id) ?: continue
            val on = if (scene.shows(node, above)) upper else if (beneath.any { scene.shows(node, it) }) lower else continue
            // A name that several elements show belongs to none.
            on[name] = if (name in on) 0 else id
        }
        val out = HashMap<Int, Int>()
        for ((name, id) in upper) {
            val to = lower[name]?.takeUnless(scene.layoutMotion::staysStill) ?: continue
            if (listOf(id, to).all { at -> scene.nodeById(at)?.let { scene.isCanvasOnly(it) && look(scene, at) != null } == true }) out[id] = to
        }
        return out
    }

    private fun covered(scene: SceneState, ids: Set<Int>) =
        ids.filterTo(HashSet()) { id -> scene.nodeById(id)?.let { !scene.isPresented(it) } == true }

    private fun hide(scene: SceneState, ids: Set<Int>) {
        if (ids == hidden) return
        for (id in ids + hidden) if (id !in ids || id !in hidden) scene.markEnclosingRowDirty(id)
        hidden = ids
    }

    /**
     * Whether a picture with a layout transition of its own fades in where it is. It does so when the smaller of its
     * two places on one screen is out of view or cut by a box around it: a flight would show what that box hides.
     */
    private fun fadesIn(scene: SceneState, id: Int, old: Int, from: Look?): Boolean {
        val node = scene.nodeById(id) ?: return false
        if (node.kind != KIND_IMAGE || scene.layoutMotion.transition(id) == null) return false
        // A closing page is recorded or held, and one that opens covers the page of the other picture.
        if (held != null || omitted.isNotEmpty() || scene.nodeById(old)?.let { !scene.isPresented(it) } == true) return false
        val to = look(scene, id) ?: return false
        if (from == null) return true
        return if (from.width * from.height < to.width * to.height) from.cut else to.cut
    }

    /** The share of its opacity that an element has while it fades in. */
    fun opacity(id: Int) = if (fading.isEmpty()) 1f else fading[id] ?: 1f

    /** The transform of an element, with its fade. */
    fun faded(id: Int, transform: GestureController.TransformState?): GestureController.TransformState? {
        val part = opacity(id)
        if (part == 1f) return transform
        val out = GestureController.TransformState()
        if (transform != null) {
            out.tx = transform.tx
            out.ty = transform.ty
            out.scale = transform.scale
            out.scaleY = transform.scaleY
            out.rotateDeg = transform.rotateDeg
            out.opacity = transform.opacity
            out.opacityOverride = transform.opacityOverride
            out.heightOverride = transform.heightOverride
        }
        out.opacity *= part
        return out
    }

    private fun fly(scene: SceneState, node: SceneNode, from: Look) {
        val to = look(scene, node.id) ?: return
        if (!scene.isCanvasOnly(node)) return
        val start = if (node.keepsSize(scene)) node.leadingAt(from, to.opacity) else from
        val flight = Flight(node.shownX + start.x - to.x, node.shownY + start.y - to.y, start)
        flights[node.id] = flight
        if (layer == null) layer = view?.let { page -> page.raise { page.drawFlights(scene, it) } }
        scene.layoutMotion.fly(node, flight.x, flight.y, start.width, start.height, EASE)
    }

    /** End the flights on the moving page. A header or a rail can still be moving on its own. */
    fun land(scene: SceneState, above: Int = 0) {
        flights.keys.retainAll { id ->
            if (above != 0 && !ExactPredictiveBack.isDescendantOrSelf(scene, id, above)) return@retainAll true
            scene.layoutMotion.land(id)
            scene.markEnclosingRowDirty(id)
            false
        }
    }

    /** A flying element is drawn above the page, so its own place stays empty. */
    fun hides(node: SceneNode) =
        flying && (paging || node.animatingLayout) && node.id in flights || hidden.isNotEmpty() && node.id in hidden

    /** Visits the elements whose own place stays empty. */
    fun forEachHidden(scene: SceneState, visit: (Int) -> Unit) {
        if (!flying && hidden.isEmpty()) return
        for (id in flights.keys + hidden) if (scene.nodeById(id)?.let(::hides) == true) visit(id)
    }

    /**
     * The element's picture. Until that is decoded, the picture that its name showed last. On the way to a smaller
     * box, the larger one, which stays sharp.
     */
    fun picture(node: SceneNode, ready: Bitmap?): Bitmap? {
        val name = names[node.id] ?: return ready
        val last = pictures[name]?.get()?.takeIf { !it.isRecycled }
        if (ready == null || last != null && last.width > ready.width && hides(node)) return last
        if (last !== ready) pictures[name] = WeakReference(ready)
        return ready
    }

    /** Draw the flying elements with the canvas, or above its page once they have a layer there. */
    fun paint(scene: SceneState, canvas: Canvas, view: ExactCanvasView) {
        val layer = layer
        if (layer == null) view.drawFlights(scene, canvas) else if (canvas.isHardwareAccelerated) layer.record()
    }

    /**
     * Draw the flying elements. Each keeps the width of its layout and is scaled to the box it has now, so what it
     * holds grows with it. Its height, corners, background and opacity change on the way.
     */
    fun draw(scene: SceneState, canvas: Canvas, density: Float, body: (SceneNode, Float, Float) -> Unit) {
        for (id in if (pairs.isEmpty()) flights.keys else flights.keys + pairs.keys) {
            val node = scene.nodeById(id)?.takeIf(::hides) ?: continue
            val shown = shown(scene, node)
            if (node.width <= 0f || shown.width <= 0f) continue
            val radii = node.radii()
            val background = node.bgColor
            val opacity = node.opacity
            val sample = node.layoutSample
            val scale = shown.width / node.width
            val height = shown.height / scale
            canvas.save()
            canvas.translate(shown.x * density, shown.y * density)
            canvas.scale(scale, scale)
            try {
                node.layoutSample = doubleArrayOf(node.shownX.toDouble(), node.shownY.toDouble(), node.width.toDouble(), height.toDouble())
                node.wear(FloatArray(8) { shown.radii[it] / scale }, shown.background)
                node.opacity = shown.opacity
                drawn = node to shown
                body(node, node.width * density, height * density)
            } finally {
                node.layoutSample = sample
                node.wear(radii, background)
                node.opacity = opacity
                drawn = null
                canvas.restore()
            }
        }
    }

    /**
     * Where the picture of the flying [node] lies in its box of [w] by [h] pixels, or null where its own `object-fit`
     * says so. Between two values of `object-fit` it goes from the place that one gives it to that of the other. A
     * picture that keeps its proportions in both keeps them on the way. One in its own size does not grow with its box.
     */
    fun place(node: SceneNode, bw: Float, bh: Float, w: Float, h: Float, density: Float): RectF? {
        val (_, look) = drawn?.takeIf { it.first === node } ?: return null
        val fits = look.fits
        if (node.objectFit in intArrayOf(FIT_FILL, FIT_CONTAIN, FIT_COVER) && fits[node.objectFit] == 1f) return null
        // The pixels of the screen, on which the edges of a picture at rest lie.
        val scale = look.width / node.width
        val at = RectF()
        val sum = FloatArray(4)
        for (fit in fits.indices) {
            val share = fits[fit]
            if (share == 0f) continue
            fitImage(at, fit, bw, bh, w * scale, h * scale, density)
            sum[0] += at.left * share
            sum[1] += at.top * share
            sum[2] += at.right * share
            sum[3] += at.bottom * share
        }
        return RectF(sum[0] / scale, sum[1] / scale, sum[2] / scale, sum[3] / scale)
    }

    /** Draw the picture of a flying element whose `object-fit` changes. False for any other. */
    fun drawPicture(canvas: Canvas, node: SceneNode, picture: Bitmap, w: Float, h: Float, density: Float): Boolean {
        if (node.hasTextColor) return false
        val at = place(node, picture.width.toFloat(), picture.height.toFloat(), w, h, density) ?: return false
        canvas.save()
        canvas.clipRect(0f, 0f, w, h)
        if (node.isRound) {
            // At rest equal corners round what shows of the picture, and unequal ones the box.
            val radii = node.radii(FloatArray(8), density)
            val box = RectF(0f, 0f, w, h).also { if (radii.all { r -> r == radii[0] }) it.intersect(at) }
            canvas.clipPath(Path().apply { addRoundRect(box, radii, Path.Direction.CW) })
        }
        canvas.drawBitmap(picture, null, at, picturePaint)
        canvas.restore()
        return true
    }

    fun clear() {
        names.clear()
        holders.clear()
        leaving.clear()
        flights.clear()
        pictures.clear()
        fades?.clear()
        page = 0
        pairs = emptyMap()
        interrupted = emptyMap()
        omitted = emptyMap()
        hidden = emptySet()
    }

    /** The element as it shows, or null while it is out of view. */
    private fun look(scene: SceneState, id: Int): Look? {
        val node = scene.nodeById(id) ?: return null
        val (x, y) = scene.origin(node)
        return if (scene.isInView(node, x, y)) shown(scene, node) else null
    }

    /** The opacity that shows of the element inside all the boxes around it. */
    private fun opacityOf(scene: SceneState, node: SceneNode): Float {
        var opacity = 1f
        scene.anyAbove(node) {
            opacity *= faded(it.id, view?.gestureTransform(it.id)).drawnOpacity(it.opacity)
            false
        }
        return opacity
    }

    private fun onPage(scene: SceneState, node: SceneNode): Look {
        val (x, y) = scene.origin(node)
        val opacity = opacityOf(scene, node)
        return flights[node.id]?.takeIf { node.animatingLayout }?.look(node, x, y, opacity) ?: Look(
            x, y, node.shownWidth, node.shownHeight, node.radii(), node.bgColor,
            opacity, node.fits(), scene.isCut(node, x, y),
        )
    }

    private fun shown(scene: SceneState, node: SceneNode): Look {
        val own = onPage(scene, node)
        val to = pairs[node.id]?.let(scene::nodeById) ?: return own
        val target = onPage(scene, to)
        val end = if (to.keepsSize(scene)) node.leadingAt(target, own.opacity) else target
        val start = interrupted[node.id] ?: return own.toward(end, part)
        if (returningFrom == 0f) return start.toward(end, part)
        return own.toward(start.toward(end, returningFrom), part / returningFrom)
    }
}

private fun ExactCanvasView.drawFlights(scene: SceneState, canvas: Canvas) =
    scene.shared.draw(scene, canvas, primitives.density) { node, width, height ->
        drawNodeBody(canvas, node, width, height, childrenCanCache = false, childCacheDepth = 1)
    }

private fun SceneNode.radii() = radii(FloatArray(8))

/** Letters that are scaled between two sizes blur, so a label with a layout transition only moves. */
private fun SceneNode.keepsSize(scene: SceneState) = kind == KIND_TEXT && scene.layoutMotion.transition(id) != null

/** The element as it is laid out, with the middle of its leading edge where the other one had it. */
private fun SceneNode.leadingAt(other: Look, opacity: Float): Look {
    val left = if (flags and FLAG_LAYOUT_RTL != 0) other.x + other.width - width else other.x
    return Look(left, other.y + (other.height - height) / 2, width, height, radii(), bgColor, opacity, fits())
}

private fun SceneNode.fits() = FloatArray(FIT_SCALE_DOWN + 1) { if (it == objectFit) 1f else 0f }

private fun SceneNode.wear(radii: FloatArray, background: Int) {
    radiusTL = radii[0]
    radiusTR = radii[2]
    radiusBR = radii[4]
    radiusBL = radii[6]
    val down = FloatArray(4) { radii[2 * it + 1] }
    radiiY = down.takeIf { (0..3).any { i -> down[i] != radii[2 * i] } }
    bgColor = background
}

/** The look on the way, as far along as the side of the box that has the longest way. */
private fun Flight.look(node: SceneNode, x: Float, y: Float, opacity: Float): Look {
    val start = floatArrayOf(this.x, this.y, from.width, from.height)
    val end = floatArrayOf(node.x, node.y, node.width, node.height)
    val shown = floatArrayOf(node.shownX, node.shownY, node.shownWidth, node.shownHeight)
    val side = (0..3).maxBy { abs(end[it] - start[it]) }
    val way = end[side] - start[side]
    val part = if (way == 0f) 1f else ((shown[side] - start[side]) / way).coerceIn(0f, 1f)
    val rest = Look(x, y, shown[2], shown[3], node.radii(), node.bgColor, opacity, node.fits())
    return Look(x, y, shown[2], shown[3], from.radii, from.background, from.opacity, from.fits).toward(rest, part)
}

/** Mix two colours as CSS does, weighed by their alpha. */
private fun mix(from: Int, to: Int, part: Float): Int {
    if (from == to) return to
    val a = (from ushr 24) * (1 - part)
    val b = (to ushr 24) * part
    if (a + b < 0.5f) return 0
    fun channel(shift: Int) =
        Math.round(((from ushr shift and 255) * a + (to ushr shift and 255) * b) / (a + b)) shl shift
    return (Math.round(a + b) shl 24) or channel(16) or channel(8) or channel(0)
}

/** Whether a box around the element hides a part of it. Rounding can leave less than a pixel outside. */
private fun SceneState.isCut(node: SceneNode, x: Float, y: Float) = anyAbove(node) {
    if (it === node || !it.cutsContent) return@anyAbove false
    val (left, top) = origin(it)
    x < left - 1f || y < top - 1f ||
        x + node.shownWidth > left + it.shownWidth + 1f || y + node.shownHeight > top + it.shownHeight + 1f
}

/** Whether the element belongs to a page in view. A dialog has a window of its own. */
private fun SceneState.isPresented(node: SceneNode) = !anyAbove(node) { it.isCovered || it.isDialogRoot }

/** Whether the element is on this page and shows there while the page does. */
private fun SceneState.shows(node: SceneNode, page: Int): Boolean {
    var at = node
    while (at.id != page) {
        if (at.isCovered || at.isDialogRoot) return false
        at = nodeById(at.parentId) ?: return false
    }
    return true
}

/** Whether the canvas draws all of the element. A field or a video is a view of its own. */
private fun SceneState.isCanvasOnly(node: SceneNode): Boolean = when (node.kind) {
    KIND_FIELD, KIND_VIDEO, KIND_FRAME, KIND_NATIVE_VIEW -> false
    else -> !(NATIVE_CONTROLS && node.nativeControl) && node.children.all { id -> nodeById(id)?.let(::isCanvasOnly) != false }
}

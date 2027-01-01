package exact.android

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Path
import android.graphics.RectF
import android.graphics.RenderNode
import android.view.animation.AnimationUtils
import java.nio.ByteBuffer
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.roundToInt

internal const val EXIT_MOTION = true

/** How far a picture reaches past the box of its element, in dp, for what the element draws outside. */
private const val MARGIN = 32f

/** The elements that have left the scene and still play `-exact-exit-animation` (LLP 1063). */
open class ExitOwner : SharedOwner() {
    internal val exits = ExitMotion()
}

private object ExitNative {
    @JvmStatic external fun play(
        wire: ByteArray, width: Double, height: Double,
        x: Double, y: Double, scaleX: Double, scaleY: Double, rotate: Double, opacity: Double,
        prior: Long, age: Double,
    ): Long
    @JvmStatic external fun sample(handle: Long, seconds: Double, out: DoubleArray): Boolean
    @JvmStatic external fun address(handle: Long, wire: String?): ByteArray?
    @JvmStatic external fun turn(handle: Long, wire: String?, seconds: Double): Boolean
    @JvmStatic external fun back(handle: Long, seconds: Double, width: Double, height: Double, look: DoubleArray): Boolean
    @JvmStatic external fun end(handle: Long)
}

/**
 * The box of a field that an element leaves over. The canvas draws the field itself in the scroller [port],
 * after the rest of its content. With 0 the field is a view above the canvas.
 */
private class Crossed(val port: Int, val box: RectF)

/**
 * The picture of an element, and where its box was in its parent, in dp. The box is rounded at [restX], [restY],
 * which hold the authored translation, or not at all.
 */
private class Leaving(
    val id: Int, val on: ExactCanvasView, val parent: Int, val generation: Int, val x: Float, val y: Float,
    val picture: RenderNode, val margin: Float, var handle: Long, val cut: Boolean,
    val snaps: Boolean, val restX: Float, val restY: Float, val mount: Long,
) {
    val address = ExitNative.address(handle, null)?.let(ByteBuffer::wrap)
    val began = AnimationUtils.currentAnimationTimeMillis()

    /** Where the parent is on the canvas, and the fields there that it leaves over. */
    var place: FieldPlacement? = null
    var fields: List<Crossed> = emptyList()
}

private class Returning(node: SceneNode, val on: ExactCanvasView, val handle: Long, val began: Long) {
    val id = node.id
    val parent = node.parentId
    val mount = node.mountedAt
    val pose = GestureController.TransformState()
}

internal class ExitMotion {
    private val returning = HashMap<Int, Returning>(0)
    private val arrivals = HashMap<Pair<Int, ByteBuffer>, Pair<SceneNode, String?>>(0)
    private val leaving = ArrayList<Leaving>(0)
    private val look = DoubleArray(6)
    private var recorded: SceneNode? = null
    private var changed = false
    private val layers = HashMap<ExactCanvasView, RaisedLayer>(0)
    var view: ExactCanvasView? = null
    /** The canvas of the open dialog that holds an element. */
    var sheet: ((SceneNode) -> ExactCanvasView?)? = null
    val resuming get() = returning.isNotEmpty()
    val running get() = leaving.isNotEmpty() || resuming

    /** Whether an element that has gone still plays its exit, though the window may show no frames. */
    fun plays(id: Int) = ValueAnimator.areAnimatorsEnabled() && leaving.any { it.id == id && show(it) }

    /** Take the pictures while the elements are still in the scene. */
    fun read(scene: SceneState, buf: ByteBuffer) {
        val count = buf.int
        check(count in 0..buf.remaining() / 12) { "invalid exit count $count (remaining=${buf.remaining()})" }
        repeat(count) {
            val id = buf.int
            val owner = buf.int
            val length = buf.int
            check(length in 0..buf.remaining()) { "invalid exit length $length (remaining=${buf.remaining()})" }
            val wire = ByteArray(length).also(buf::get)
            val shown = scene.nodeById(id) ?: return@repeat
            val node = scene.nodeById(owner) ?: return@repeat
            check(shown === node || shown.role == ROLE_LISTITEM && shown.children.singleOrNull() == owner)
            leave(scene, shown, node, wire)
        }
    }

    private fun leave(scene: SceneState, shown: SceneNode, node: SceneNode, wire: ByteArray) {
        if (!ValueAnimator.areAnimatorsEnabled()) return
        val view = sheet?.invoke(node) ?: view ?: return
        if (node.isDialogRoot || scene.anyAbove(node) { it.isCovered }) return
        // A row also leaves a list because it has scrolled away.
        val (left, top) = scene.origin(node)
        if (!scene.isInView(node, left, top)) return
        val own = view.gestureTransform(node.id)
        val height = own.heightOr(node.shownHeight)
        val margin = if (BOX_SHADOWS) max(MARGIN, scene.shadowOutset) else MARGIN
        recorded = node
        val snaps = view.snaps(node, height)
        val picture = try {
            view.picture(node, margin)
        } finally {
            recorded = null
        }
        val dx = scene.transforms.dx(node)
        val dy = scene.transforms.dy(node)
        val prior = returning[node.id]
        val handle = ExitNative.play(
            wire, node.shownWidth.toDouble(), height.toDouble(),
            (dx + (own?.tx ?: 0f)).toDouble(),
            (dy + (own?.ty ?: 0f)).toDouble(),
            (own?.scale ?: 1f).toDouble(), (own?.scaleY ?: 1f).toDouble(), (own?.rotateDeg ?: 0f).toDouble(),
            own.drawnOpacity(node.opacity).toDouble(),
            prior?.handle ?: 0L, if (prior == null) 0.0 else (AnimationUtils.currentAnimationTimeMillis() - prior.began) / 1000.0,
        )
        if (handle == 0L) return
        // A list removes its item too. Record only the row, with its own pivot and live transform.
        val parent = scene.nodeById(shown.parentId)
        val x = if (shown === node) 0f else shown.shownX
        val y = if (shown === node) 0f else shown.shownY
        leaving.add(
            Leaving(
                shown.id, view, shown.parentId, parent?.generation ?: 0, x + node.shownX, y + node.shownY, picture, margin, handle,
                parent?.clipEnabled == true, snaps, x + node.x + dx, y + node.y + dy, parent?.mountedAt ?: 0,
            ),
        )
        changed = true
    }

    val recording get() = recorded != null

    /** Whether the element goes into its picture now. That has no opacity, as the exit plays it. */
    fun records(node: SceneNode) = recorded === node

    /** A field is a view of its own and goes at once, so the picture holds a copy of it. */
    fun drawField(fields: ExactFieldHost?, canvas: Canvas, node: SceneNode) {
        val field = fields?.bindings?.get(node.id)?.view ?: return
        if (field.width <= 0 || field.height <= 0) return
        val copy = Bitmap.createBitmap(field.width, field.height, Bitmap.Config.ARGB_8888)
        field.draw(Canvas(copy))
        canvas.drawBitmap(copy, 0f, 0f, null)
    }

    /** Only a new mount can take a picture. A list can have a new item around the returning row. */
    fun arrive(scene: SceneState, node: SceneNode, program: String?, buf: ByteBuffer) {
        val match = leaving.isNotEmpty() && node.mountedAt == scene.revision
        val wire: String?
        val address = if (program == null) {
            wire = null
            val size = buf.int
            check(size in 1..buf.remaining()) { "invalid exit address length" }
            val start = buf.position()
            buf.position(start + size)
            if (!match) return
            ByteBuffer.wrap(buf.array(), buf.arrayOffset() + start, size)
        } else {
            if (!match) return
            wire = program.substringAfter(':')
            ExitNative.address(0, wire)?.let(ByteBuffer::wrap) ?: return
        }
        val item = scene.nodeById(node.parentId)
        val shown = if (item != null && item.role == ROLE_LISTITEM && item.mountedAt == scene.revision &&
            item.children.singleOrNull() == node.id) item else node
        arrivals[shown.parentId to address] = node to wire
    }

    fun visual(id: Int): GestureController.TransformState? = returning[id]?.pose

    fun forEachReturning(visit: (Int) -> Unit) = returning.keys.forEach(visit)

    /** Only the exit's properties override the live view. The others keep following its own player. */
    private fun Returning.sample(scene: SceneState, now: Long): Boolean {
        val node = scene.nodeById(id) ?: return false
        if (node.mountedAt != mount || node.parentId != parent) return false
        val live = on.gestures.transformFor(id)
        val dx = scene.transforms.dx(node)
        val dy = scene.transforms.dy(node)
        look[0] = (dx + (live?.tx ?: 0f)).toDouble()
        look[1] = (dy + (live?.ty ?: 0f)).toDouble()
        look[2] = (live?.scale ?: 1f).toDouble()
        look[3] = (live?.scaleY ?: 1f).toDouble()
        look[4] = (live?.rotateDeg ?: 0f).toDouble()
        look[5] = live.drawnOpacity(node.opacity).toDouble()
        if (!ExitNative.back(handle, (now - began) / 1000.0, node.shownWidth.toDouble(), node.shownHeight.toDouble(), look)) return false
        with(pose) {
            tx = look[0].toFloat() - dx
            ty = look[1].toFloat() - dy
            scale = look[2].toFloat()
            scaleY = look[3].toFloat()
            rotateDeg = look[4].toFloat()
            opacityOverride = look[5].toFloat().coerceIn(0f, 1f)
            heightOverride = live?.heightOverride ?: Float.NaN
        }
        return true
    }

    private fun advance(scene: SceneState, now: Long, still: Boolean, canvas: ExactCanvasView? = null) {
        val entries = returning.values.iterator()
        while (entries.hasNext()) {
            val row = entries.next()
            if (canvas != null && row.on !== canvas) continue
            if (still || !row.sample(scene, now)) {
                entries.remove()
                ExitNative.end(row.handle)
                changed = true
            }
        }
    }

    /** End the picture and start the new view from its pose before either can be drawn. */
    fun commit(scene: SceneState, whole: Boolean): Boolean {
        if (running) {
            val now = AnimationUtils.currentAnimationTimeMillis()
            val still = whole || !ValueAnimator.areAnimatorsEnabled()
            advance(scene, now, still)
            drop { left ->
                val parent = scene.nodeById(left.parent)
                if (still || left.parent != 0 && (parent?.generation != left.generation || parent.mountedAt != left.mount)) return@drop true
                val match = left.address?.let { arrivals.remove(left.parent to it) } ?: return@drop !show(left, now)
                val (node, wire) = match
                if (ExitNative.turn(left.handle, wire, (now - left.began) / 1000.0)) {
                    val back = Returning(node, left.on, left.handle, now)
                    returning[node.id] = back
                    left.handle = 0
                    back.sample(scene, now)
                }
                true
            }
        }
        arrivals.clear()
        return changed.also { changed = false }
    }

    /** Set how each element looks in this frame. True while one is still on its way. */
    fun step(scene: SceneState, canvas: ExactCanvasView): Boolean {
        if (!running) return false
        val still = !ValueAnimator.areAnimatorsEnabled()
        val now = AnimationUtils.currentAnimationTimeMillis()
        if (returning.values.any { it.on === canvas }) {
            advance(scene, now, still, canvas)
            canvas.ax.markGeometryStale()
            canvas.gestures.onTransformUpdated?.invoke()
        }
        drop { still || !show(it, now) }
        if (changed) scene.rebuildGestureAncestors()
        changed = false
        leaving.forEach { if (it.on === canvas) it.findFields(scene, canvas) }
        return running
    }

    private fun Leaving.findFields(scene: SceneState, canvas: ExactCanvasView) {
        fields = emptyList()
        if (scene.editableIds.isEmpty()) return
        val density = canvas.primitives.density
        val root = canvas.renderRootOverride
        val holder = scene.nodeById(parent)
        val place = FieldPlacement(turns = true, open = true)
        if (holder != null && !place.resolve(scene, holder, root, density, canvas::gestureTransform)) return
        this.place = place
        fields = scene.editableIds.mapNotNull { id ->
            val view = canvas.fieldHost?.bindings?.get(id)?.view ?: return@mapNotNull null
            val field = scene.nodeById(id)?.takeIf { scene.paintsBefore(it, parent) } ?: return@mapNotNull null
            val port = if (view.drawInPort) view.port else 0
            // What leaves the scroller itself, or a box outside it, is drawn after the field anyway.
            if (port != 0 && (port == parent || holder == null || !scene.anyAbove(holder) { it.id == port })) return@mapNotNull null
            FieldPlacement(turns = true).run {
                if (!resolve(scene, field, root, density, canvas::gestureTransform) || right <= left || bottom <= top) return@run null
                Crossed(port, around(left, top, right, bottom))
            }
        }
    }

    /** Show over each field above the canvas what leaves over it. The canvas shows the rest, below what the page draws later. */
    fun paint(canvas: ExactCanvasView) {
        val over = leaving.any { it.on === canvas && it.crosses(0) }
        val layer = layers[canvas]
        when {
            !over -> layers.remove(canvas)?.lower()
            layer != null -> layer.record()
            else -> canvas.raise { drawOverFields(canvas, it) }?.let {
                layers[canvas] = it
                it.record()
            }
        }
    }

    /** Show over the fields that the canvas has just drawn in the scroller [port] what leaves over them. */
    private fun drawOverPort(view: ExactCanvasView, canvas: Canvas, port: SceneNode, dx: Float, dy: Float) {
        val density = view.primitives.density
        val at = FieldPlacement()
        if (!at.resolve(view.scene, port, view.renderRootOverride, density, view::gestureTransform) || at.alpha <= 0f) return
        canvas.save()
        // From the content of the scroller back to the page, where the boxes of the fields are.
        canvas.translate(-dx, -dy)
        canvas.scale(1f / at.scale, 1f / at.scaleY)
        canvas.translate(-(at.x * density).roundToInt().toFloat(), -(at.y * density).roundToInt().toFloat())
        view.primitives.grid.within(0f, 0f, whole = false) { drawOverFields(view, canvas, port.id, at.alpha) }
        canvas.restore()
    }

    /** The canvas already has the opacity [shown] of the scroller [port]. */
    private fun drawOverFields(view: ExactCanvasView, canvas: Canvas, port: Int = 0, shown: Float = 1f) {
        val scene = view.scene
        val density = view.primitives.density
        for (left in leaving) {
            val place = left.place ?: continue
            if (left.on !== view || !left.crosses(port)) continue
            val alpha = place.alpha / shown
            val holder = scene.nodeById(left.parent)
            val save = canvas.save()
            canvas.clipPath(left.fields.filter { it.port == port }.outline { x, y -> x * density to y * density })
            if (alpha < 1f) canvas.saveLayerAlpha(0f, 0f, view.width.toFloat(), view.height.toFloat(), (alpha * 255).roundToInt())
            if (holder == null) left.drawAt(canvas, view.primitives)
            else view.onGridOf(holder, canvas) { _, _, _, _ -> left.drawAt(canvas, view.primitives) }
            canvas.restoreToCount(save)
        }
    }

    /** Whether it leaves over a field in this scroller, or over a field that is a view for 0. */
    private fun Leaving.crosses(port: Int) = fields.any { it.port == port }

    /** Both halves start at the pixel the layout gave the picture before the exit began. */
    private fun Leaving.drawAt(canvas: Canvas, primitives: CanvasPrimitives) {
        val grid = primitives.grid
        val density = primitives.density
        fun offset(shown: Float, rest: Float, fraction: Float): Float {
            val origin = if (grid.whole) fraction else 0f
            val correction = if (snaps) pastPixel(fraction + rest * density) else 0f
            return shown * density + origin - correction - margin * density
        }
        canvas.translate(offset(x, restX, grid.x), offset(y, restY, grid.y))
        canvas.drawRenderNode(picture)
    }

    fun holds(parent: Int) = running && leaving.any { it.parent == parent }

    /** The engine gives no clip to a box without children, so one that has lost its last child still cuts here. */
    fun cuts(node: SceneNode) = running && !node.clipEnabled && leaving.any { it.parent == node.id && it.cut }

    fun forEachParent(visit: (Int) -> Unit) {
        leaving.forEach { if (it.parent != 0) visit(it.parent) }
        returning.values.forEach { if (it.parent != 0) visit(it.parent) }
    }

    /** Draw what has left [parent] over what is still in it. */
    fun draw(
        scene: SceneState, canvas: Canvas, parent: Int, primitives: CanvasPrimitives,
        dx: Float = 0f, dy: Float = 0f,
    ) {
        if (leaving.isEmpty() || scene.backdrops.stopped || !canvas.isHardwareAccelerated) return
        if (!scene.backdrops.recording) leaving.firstOrNull { it.crosses(parent) }?.let { left ->
            scene.nodeById(parent)?.let { drawOverPort(left.on, canvas, it, dx, dy) }
        }
        for (left in leaving) {
            if (left.parent != parent) continue
            canvas.save()
            val place = left.place
            if (place != null && left.fields.isNotEmpty() && !scene.backdrops.recording) {
                canvas.clipOutPath(left.fields.outline { px, py ->
                    val (ownX, ownY) = place.unshown(px, py)
                    ownX * primitives.density - dx to ownY * primitives.density - dy
                })
            }
            left.drawAt(canvas, primitives)
            canvas.restore()
        }
    }

    /** Draw what has left over the whole page, for a renderer that draws the page without the host's walk. */
    fun drawOver(view: ExactCanvasView, canvas: Canvas) {
        for (parent in leaving.filter { it.on === view }.map { it.parent }.distinct()) {
            val save = canvas.save()
            val node = view.scene.nodeById(parent)
            if (node == null) draw(view.scene, canvas, parent, view.primitives)
            else view.onGridOf(node, canvas) { _, _, dx, dy -> draw(view.scene, canvas, parent, view.primitives, dx, dy) }
            canvas.restoreToCount(save)
        }
    }

    fun detach(canvas: ExactCanvasView) {
        if (!running) return
        advance(canvas.scene, 0L, still = true, canvas = canvas)
        drop { it.on === canvas }
        if (changed) canvas.scene.rebuildGestureAncestors()
        changed = false
    }

    fun clear() {
        drop { true }
        returning.values.forEach { ExitNative.end(it.handle) }
        returning.clear()
        arrivals.clear()
    }

    private fun show(left: Leaving, now: Long = AnimationUtils.currentAnimationTimeMillis()): Boolean {
        val density = view?.primitives?.density ?: return false
        val seconds = (now - left.began) / 1000.0
        if (!ExitNative.sample(left.handle, seconds, look)) return false
        with(left.picture) {
            setTranslationX(look[0].toFloat() * density)
            setTranslationY(look[1].toFloat() * density)
            setScaleX(look[2].toFloat())
            setScaleY(look[3].toFloat())
            setRotationZ(look[4].toFloat())
            setAlpha(look[5].toFloat().coerceIn(0f, 1f))
        }
        return true
    }

    private inline fun drop(crossinline goes: (Leaving) -> Boolean) {
        val gone = leaving.removeAll { left -> goes(left).also { if (it && left.handle != 0L) ExitNative.end(left.handle) } }
        changed = changed || gone
        if (gone) layers.entries.removeAll { (canvas, layer) ->
            leaving.none { it.on === canvas }.also { if (it) layer.lower() }
        }
    }
}

/** The boxes as one path, with each corner where [at] puts it. */
private inline fun List<Crossed>.outline(at: (Float, Float) -> Pair<Float, Float>) = Path().also { path ->
    for (box in this.map { it.box }) {
        for ((i, corner) in listOf(box.left to box.top, box.right to box.top, box.right to box.bottom, box.left to box.bottom).withIndex()) {
            val (x, y) = at(corner.first, corner.second)
            if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
        }
        path.close()
    }
}

/** Whether the page paints [field] before what leaves the box [parent], which goes over all that is in the box. */
private fun SceneState.paintsBefore(field: SceneNode, parent: Int): Boolean {
    val outside = generateSequence(parent) { id -> if (id == 0) null else nodeById(id)?.parentId ?: 0 }.toList()
    var below = field
    repeat(MAX_SCENE_DEPTH) {
        when (val at = outside.indexOf(below.parentId)) {
            -1 -> below = nodeById(below.parentId) ?: return false
            0 -> return true
            else -> {
                val order = nodeById(outside[at])?.children ?: roots
                return order.indexOf(below.id) < order.indexOf(outside[at - 1])
            }
        }
    }
    return false
}

/** Whether the canvas rounds the box of [node] to pixels, as `drawNode` decides it. */
private fun ExactCanvasView.snaps(node: SceneNode, height: Float): Boolean =
    node.kind != KIND_TEXT && !isOverlayLeaf(node, node.shownWidth * primitives.density, height * primitives.density) &&
        videoAncestorCheck?.invoke(node.id) != true &&
        !(nativeViewsEnabled && nativeViewAncestorCheck?.invoke(node.id) == true)

/** Rebuild the pixel grid from the outside in. On the overlay, clip each box before turning its children. */
private fun ExactCanvasView.onGridOf(
    node: SceneNode, overlay: Canvas? = null, content: Boolean = true,
    draw: (Float, Float, Float, Float) -> Unit,
) {
    val parent = if (node.isDialogRoot) null else scene.nodeById(node.parentId)
    val inside = {
        val grid = primitives.grid
        val density = primitives.density
        val sample = gestureTransform(node.id)
        val height = sample.heightOr(node.shownHeight)
        val snaps = snaps(node, height)
        val dx = scene.transforms.dx(node)
        val dy = scene.transforms.dy(node)
        val column = (scene.columnOf(node.id)?.colX ?: 0f) * density
        fun x(v: Float) = if (node.isDialogRoot) 0f else (v + dx) * density + column
        fun y(v: Float) = if (node.isDialogRoot) 0f else (v + dy) * density
        val gx = pastPixel(grid.x + x(if (snaps) node.x else node.shownX))
        val gy = pastPixel(grid.y + y(if (snaps) node.y else node.shownY))
        if (overlay != null) {
            val left = x(node.shownX) + (if (grid.whole) grid.x else 0f) - (if (snaps) gx else 0f)
            val top = y(node.shownY) + (if (grid.whole) grid.y else 0f) - (if (snaps) gy else 0f)
            overlay.translate(left + (sample?.tx ?: 0f) * density, top + (sample?.ty ?: 0f) * density)
        }
        grid.within(gx, gy, snaps) {
            val rounds = snaps && !node.animatingLayout
            var widthPx = node.shownWidth * density
            var heightPx = height * density
            if (rounds) widthPx = pixelsAcross(gx, widthPx)
            if (rounds && height == node.shownHeight) heightPx = pixelsAcross(gy, heightPx)
            if (overlay != null) {
                if (sample != null) {
                    if (sample.rotateDeg != 0f) overlay.rotate(sample.rotateDeg, widthPx / 2, heightPx / 2)
                    if (sample.scaled) overlay.scale(sample.scale, sample.scaleY, widthPx / 2, heightPx / 2)
                }
                if ((node.clipEnabled || scene.exits.cuts(node)) && (node.isRound || !node.isScrollable)) {
                    primitives.clipChildren(overlay, node, widthPx, heightPx, node.isRound)
                }
                if (node.isScrollable) {
                    val pastX = node.clipPastX * density
                    val pastY = node.clipPastY * density
                    overlay.clipRect(-pastX, -pastY, widthPx + pastX, heightPx + pastY)
                }
            }
            if (content && node.isScrollable) {
                grid.scrolled(node, scene.shownScrollX(node), scene.shownScrollY(node), density) { tx, ty ->
                    overlay?.translate(tx, ty)
                    draw(widthPx, heightPx, tx, ty)
                }
            } else draw(widthPx, heightPx, 0f, 0f)
        }
    }
    if (parent == null) inside() else onGridOf(parent, overlay) { _, _, _, _ -> inside() }
}

private fun ExactCanvasView.picture(node: SceneNode, margin: Float): RenderNode {
    val picture = RenderNode("exit")
    picture.setClipToBounds(false)
    onGridOf(node, content = false) { width, tall, _, _ ->
        val edge = margin * primitives.density
        picture.setPosition(0, 0, ceil(width + 2 * edge).toInt(), ceil(tall + 2 * edge).toInt())
        picture.setPivotX(width / 2 + edge)
        picture.setPivotY(tall / 2 + edge)
        val canvas = picture.beginRecording()
        canvas.translate(edge, edge)
        drawNodeBody(canvas, node, width, tall, childrenCanCache = false, childCacheDepth = 1, suppressVideoPunch = true)
        picture.endRecording()
    }
    return picture
}

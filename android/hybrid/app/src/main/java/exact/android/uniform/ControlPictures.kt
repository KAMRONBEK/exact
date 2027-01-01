package exact.android

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import kotlin.math.roundToInt

/**
 * What the host draws in the box of a control. The renderer draws the box, and shows a picture of the rest
 * (LLP 1172.023.007 D16).
 */
internal class ControlPictures {
    /** The controls that the renderer has a picture of, by their nodes, each with its colours in that. */
    private val drawn = HashMap<Int, Int>()
    /** Those that move by themselves or with a finger. */
    val moving = HashSet<Int>()
    private var dark = false
    /** What the last one was drawn on, and the last one of each that moves. */
    private var paper: Bitmap? = null
    private val papers = HashMap<Int, Bitmap>()

    /** Draws those again that look different now. */
    fun renew(host: ExactCanvasView, view: Long, moves: Set<Int>, whole: Boolean) {
        for (node in changed(host, moves, whole)) draw(host, view, node)
    }

    /**
     * Those that look different from their pictures. The host draws all of one that is in [moves], but not for a [whole]
     * frame, for which one that is [moving] has another picture each time.
     */
    internal fun changed(host: ExactCanvasView, moves: Set<Int>, whole: Boolean): List<SceneNode> {
        if (drawn.isEmpty()) return emptyList()
        val all = dark != host.isDarkMode
        dark = host.isDarkMode
        drawn.keys.removeAll { host.scene.nodes[it]?.isDrawnControl != true }
        return drawn.keys.mapNotNull { host.scene.nodes[it] }.filter {
            if (it.id in moves && (!whole || it.id in moving)) return@filter whole
            all || it.renderDirty || drawn[it.id] != colours(host, it)
        }
    }


    /** Draws those that the renderer has just asked for. */
    fun give(host: ExactCanvasView, view: Long) {
        // It asks for frames until it has a picture, so one that is gone gets an empty one.
        for (id in UniformNative.controls(view)) draw(host, view, host.scene.nodes[id] ?: SceneNode(id))
    }

    fun rest() {
        paper = null
        papers.clear()
    }

    private fun draw(host: ExactCanvasView, view: Long, node: SceneNode) =
        UniformNative.field(view, node.id, picture(host, node), node.id in moving)

    internal fun picture(host: ExactCanvasView, node: SceneNode): Bitmap {
        drawn[node.id] = colours(host, node)
        node.renderDirty = false
        val density = host.primitives.density
        val width = (node.shownWidth * density).roundToInt().coerceAtLeast(1)
        val height = (node.shownHeight * density).roundToInt().coerceAtLeast(1)
        val moves = node.id in moving
        val picture = (if (moves) papers[node.id] else paper)?.takeIf { it.width == width && it.height == height }
            ?.apply { eraseColor(Color.TRANSPARENT) }
            ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { if (moves) papers[node.id] = it else paper = it }
        val (canvas, w, h) = Triple(Canvas(picture), width.toFloat(), height.toFloat())
        val paint = host.primitives.fillPaint
        when {
            node.kind == KIND_BUTTON -> host.primitives.drawButtonCaption(canvas, host.scene, node, w, h, host.symbols, host.ink())
            PROGRESS && node.kind == KIND_PROGRESS -> {
                val turns = !node.isAxValued && ValueAnimator.areAnimatorsEnabled()
                canvas.drawProgress(node, w, h, density, paint, if (turns) SystemClock.uptimeMillis() else 0L)
            }
            TOGGLES && node.isToggle -> canvas.drawToggle(host.scene, node, w, h, paint)
            SLIDERS && node.kind == KIND_RANGE -> canvas.drawSlider(host.scene, node, w, h, density, paint)
        }
        return picture
    }

    /** Stands for the colours that a pointer changes without a change of the scene. */
    private fun colours(host: ExactCanvasView, node: SceneNode): Int {
        val face = if (HOVER_LOOK && node.kind == KIND_BUTTON) host.scene.buttonCaption(node).face else null
        return node.textColor * 31 + (face?.textColor ?: 0)
    }
}

/** Whether the host draws what is in the box of a node that is no view. */
internal val SceneNode.isDrawnControl
    get() = kind == KIND_BUTTON || PROGRESS && kind == KIND_PROGRESS || TOGGLES && isToggle || SLIDERS && kind == KIND_RANGE

/** Whether the host draws all of a node: a control, or what it cuts a hole for, with the poster of a video. */
internal val SceneNode.isHosts
    get() = isDrawnControl || kind == KIND_VIDEO || kind == KIND_FRAME || kind == KIND_NATIVE_VIEW

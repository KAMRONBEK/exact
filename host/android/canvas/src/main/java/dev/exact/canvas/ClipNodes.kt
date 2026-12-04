package dev.exact.canvas

import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Outline
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.RenderNode
import android.os.Build

/**
 * Stack of [RenderNode] outline clips for exact integer-aligned circular
 * rounded-rectangle clips (opcode 4) in root replay on API 30+.
 *
 * Clipping via `RenderNode.setOutline` + `setClipToOutline(true)` expresses the
 * clip as a node outline rather than `Canvas.clipPath`. Each node is positioned
 * at `(0, 0, r, b)` with its outline at `(l, t, r, b)` so inner recording keeps
 * the outer coordinate space without shifting `shiftX`/`shiftY` or rebasing
 * descendant transforms. Each clip allocates a fresh [RenderNode] so retained
 * display lists never alias a re-recorded node.
 */
internal class ClipNodes {
    internal class Open(
        val depth: Int,
        val node: RenderNode,
        val outer: Canvas,
        var parentPlacements: ArrayList<PaintedOrigins.Placement>?,
    )

    private val stack = ArrayList<Open>(4)
    private val outline = Outline()
    private val vals = FloatArray(9)
    private val outerClip = Rect()

    var activeCanvas: Canvas? = null
        private set
    var activeNode: RenderNode? = null
        private set
    val activeBounds = Rect()
    internal var promotedCount = 0
        private set

    fun depth(): Int = stack.size

    fun topClipBase(): Int = if (stack.isEmpty()) 0 else stack[stack.size - 1].depth

    fun isTop(matrixDepth: Int): Boolean =
        stack.isNotEmpty() && stack[stack.size - 1].depth == matrixDepth

    fun setParentPlacements(p: ArrayList<PaintedOrigins.Placement>?) {
        stack[stack.size - 1].parentPlacements = p
    }

    fun tryPush(
        outer: Canvas,
        current: Matrix,
        rect: RectF,
        rx: Float,
        ry: Float,
        matrixDepth: Int,
        parentPlacements: ArrayList<PaintedOrigins.Placement>?,
    ): Boolean {
        // On Android 10 (API 29), HWUI's SkiaCanvas::clipPath is non-antialiased while
        // RenderNode outline clips are antialiased; promote only from API 30 where both match.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || !outer.isHardwareAccelerated) return false
        current.getValues(vals)
        val sx = vals[0]; val ky = vals[3]
        val kx = vals[1]; val sy = vals[4]
        if (kx != 0f || ky != 0f || vals[6] != 0f || vals[7] != 0f || vals[8] != 1f || sx <= 0f || sy <= 0f) {
            return false
        }
        if (sx != sy || rx != ry) return false
        // Skia shrinks overlapping radii in the path's local coordinates, where at a large offset the corner
        // points can round to a radius other than the outline's.
        if (2.0 * rx > rect.width() || 2.0 * ry > rect.height()) return false
        val rad = rx.toDouble() * sx
        if (rad <= 0.0 || !rad.isFinite()) return false
        val fl = rect.left.toDouble() * sx + vals[2]
        val ft = rect.top.toDouble() * sy + vals[5]
        val fr = rect.right.toDouble() * sx + vals[2]
        val fb = rect.bottom.toDouble() * sy + vals[5]
        val lL = Math.round(fl)
        val tL = Math.round(ft)
        val rL = Math.round(fr)
        val bL = Math.round(fb)
        if (fl != lL.toDouble() || ft != tL.toDouble() || fr != rL.toDouble() || fb != bL.toDouble()) {
            return false
        }
        // Require float arithmetic (as Skia uses for clipPath) to land on the exact same
        // outer integers and corner tangent offsets.
        val lF = lL.toFloat(); val tF = tL.toFloat(); val rF = rL.toFloat(); val bF = bL.toFloat()
        if (rect.left * sx + vals[2] != lF ||
            rect.top * sy + vals[5] != tF ||
            rect.right * sx + vals[2] != rF ||
            rect.bottom * sy + vals[5] != bF
        ) {
            return false
        }
        val radF = rad.toFloat()
        if (radF <= 0f ||
            ((rect.left + rx) * sx + vals[2]) - lF != radF ||
            rF - ((rect.right - rx) * sx + vals[2]) != radF ||
            ((rect.top + ry) * sy + vals[5]) - tF != radF ||
            bF - ((rect.bottom - ry) * sy + vals[5]) != radF
        ) {
            return false
        }
        if (lL < 0L || tL < 0L || rL <= lL || bL <= tL || rL > MAX_CLIP_DIM || bL > MAX_CLIP_DIM) {
            return false
        }
        val l = lL.toInt(); val t = tL.toInt(); val r = rL.toInt(); val b = bL.toInt()
        // Only promote clips that lie inside the outer canvas's current device clip bounds,
        // so caller clips and clipBounds queries on inner canvases stay exact.
        val outerSave = outer.save()
        outer.setMatrix(null)
        val hasOuterClip = outer.getClipBounds(outerClip)
        outer.restoreToCount(outerSave)
        if (!hasOuterClip || l < outerClip.left || t < outerClip.top || r > outerClip.right || b > outerClip.bottom) {
            return false
        }
        val node = RenderNode("exact clip")
        node.setPosition(0, 0, r, b)
        outline.setRoundRect(l, t, r, b, radF)
        node.setOutline(outline)
        node.setClipToOutline(true)
        val inner = node.beginRecording(r, b)
        inner.clipRect(l, t, r, b)
        inner.setMatrix(current)
        stack.add(Open(matrixDepth, node, outer, parentPlacements))
        activeCanvas = inner
        activeNode = node
        activeBounds.set(l, t, r, b)
        promotedCount++
        return true
    }

    fun pop(identity: Matrix): Open {
        val top = stack.removeAt(stack.size - 1)
        activeCanvas = null
        activeNode = null
        top.node.endRecording()
        top.outer.save()
        top.outer.setMatrix(identity)
        top.outer.drawRenderNode(top.node)
        top.outer.restore()
        return top
    }

    private companion object {
        private const val MAX_CLIP_DIM = 16384L
    }
}

package exact.android

import android.graphics.Canvas
import android.graphics.Outline
import android.graphics.Rect
import android.view.View
import android.view.ViewOutlineProvider
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/** The pixels that cover [size] dp at any place. A size that is whole but for the error of a float gets no pixel more. */
internal fun mediaPixels(size: Float, density: Float) = ceil(size * density - 0.01f).toInt().coerceAtLeast(1)

internal class VideoProjection(
    val leftDp: Float,
    val topDp: Float,
    val widthDp: Float,
    val heightDp: Float,
    val visLeft: Float,
    val visTop: Float,
    val visRight: Float,
    val visBottom: Float,
    val localClipLeftDp: Float,
    val localClipTopDp: Float,
    val localClipRightDp: Float,
    val localClipBottomDp: Float,
    val alpha: Float,
    val scale: Float,
    val scaleY: Float,
    val rotationDeg: Float,
) {
    fun place(density: Float): MediaPlace {
        val upright = scale == 1f && scaleY == 1f && rotationDeg == 0f
        val left = (leftDp * density).roundToInt()
        val top = (topDp * density).roundToInt()
        val width = mediaPixels(widthDp, density)
        val height = mediaPixels(heightDp, density)
        fun x(at: Float) = (if (upright) ((leftDp + at) * density).roundToInt() - left else (at * density).roundToInt()).coerceIn(0, width)
        fun y(at: Float) = (if (upright) ((topDp + at) * density).roundToInt() - top else (at * density).roundToInt()).coerceIn(0, height)
        val clip = Rect(x(localClipLeftDp), y(localClipTopDp), x(localClipRightDp), y(localClipBottomDp))
        val whole = clip.left == 0 && clip.top == 0 && clip.right == width && clip.bottom == height
        return MediaPlace(
            upright, left, top, width, height, left - leftDp * density, top - topDp * density,
            x(widthDp).coerceAtLeast(1), y(heightDp).coerceAtLeast(1), clip.takeUnless { whole },
        )
    }
}

internal class VideoAffine2D {
    // Column-vector 2D affine matrix: x' = a*x + c*y + tx, y' = b*x + d*y + ty
    var a: Float = 1f
    var b: Float = 0f
    var c: Float = 0f
    var d: Float = 1f
    var tx: Float = 0f
    var ty: Float = 0f

    fun preTranslate(dx: Float, dy: Float) {
        tx += a * dx + c * dy
        ty += b * dx + d * dy
    }

    fun preRotate(deg: Float, px: Float, py: Float) {
        preTranslate(px, py)
        val rad = deg * (Math.PI / 180.0)
        val cosV = cos(rad).toFloat()
        val sinV = sin(rad).toFloat()
        val na = a * cosV + c * sinV
        val nb = b * cosV + d * sinV
        val nc = -a * sinV + c * cosV
        val nd = -b * sinV + d * cosV
        a = na; b = nb; c = nc; d = nd
        preTranslate(-px, -py)
    }

    fun preScale(sx: Float, sy: Float, px: Float, py: Float) {
        preTranslate(px, py)
        a *= sx; b *= sx
        c *= sy; d *= sy
        preTranslate(-px, -py)
    }

    fun mapX(x: Float, y: Float): Float = a * x + c * y + tx
    fun mapY(x: Float, y: Float): Float = b * x + d * y + ty

    fun mapRectBounds(l: Float, t: Float, r: Float, b: Float, out: FloatArray) {
        val x0 = mapX(l, t); val y0 = mapY(l, t)
        val x1 = mapX(r, t); val y1 = mapY(r, t)
        val x2 = mapX(l, b); val y2 = mapY(l, b)
        val x3 = mapX(r, b); val y3 = mapY(r, b)
        out[0] = min(min(x0, x1), min(x2, x3))
        out[1] = min(min(y0, y1), min(y2, y3))
        out[2] = max(max(x0, x1), max(x2, x3))
        out[3] = max(max(y0, y1), max(y2, y3))
    }

    fun invertTo(out: VideoAffine2D): Boolean {
        val det = a * d - b * c
        if (abs(det) < 1e-6f) return false
        val invDet = 1f / det
        out.a = d * invDet
        out.b = -b * invDet
        out.c = -c * invDet
        out.d = a * invDet
        out.tx = (c * ty - d * tx) * invDet
        out.ty = (b * tx - a * ty) * invDet
        return true
    }
}

/** A media surface takes a fade's end value, except while it replaces a departing picture. */
internal fun SceneState.mediaOpacity(node: SceneNode, sample: GestureController.TransformState?): Float {
    val opacity = if (EXIT_MOTION) exits.visual(node.id).opacityOr(node.opacity) else node.opacity
    return opacity * (sample?.opacity ?: 1f)
}

/**
 * Project a media surface through the same ancestor transforms, scroll offsets and clips
 * as `ExactCanvasView`. A poster may attach to a box before a player exists.
 * A [density] moves scroll offsets to whole pixels, as the canvas does.
 * Returns `null` when covered, zero-opacity, zero-sized, or clipped completely out of view.
 */
internal fun projectMediaGeometry(
    scene: SceneState,
    node: SceneNode,
    hiddenReorderRowId: Int = 0,
    density: Float = 0f,
    transformFor: (Int) -> GestureController.TransformState? = { null },
): VideoProjection? {
    if (node.isCovered || node.isDialogRoot || node.opacity <= 0f || node.shownWidth <= 0f ||
        (hiddenReorderRowId != 0 && node.id == hiddenReorderRowId)
    ) {
        return null
    }
    val gtSelf = transformFor(node.id)
    val effH = gtSelf.heightOr(node.shownHeight)
    if (effH <= 0f) return null
    var effAlpha = scene.mediaOpacity(node, gtSelf)
    if (effAlpha <= 0f) return null

    val chain = ArrayList<SceneNode>()
    chain.add(node)
    var pid = node.parentId
    while (pid != 0 && chain.size <= MAX_SCENE_DEPTH) {
        if (hiddenReorderRowId != 0 && pid == hiddenReorderRowId) return null
        val p = scene.nodes[pid] ?: return null
        if (p.isCovered || p.isDialogRoot || p.opacity <= 0f) return null
        val pgt = transformFor(pid)
        effAlpha *= scene.mediaOpacity(p, pgt)
        if (effAlpha <= 0f) return null
        chain.add(p)
        pid = p.parentId
    }

    val m = VideoAffine2D()
    var clipLeft = Float.NEGATIVE_INFINITY
    var clipTop = Float.NEGATIVE_INFINITY
    var clipRight = Float.POSITIVE_INFINITY
    var clipBottom = Float.POSITIVE_INFINITY
    val bounds = FloatArray(4)

    for (i in chain.lastIndex downTo 0) {
        val p = chain[i]
        val pgt = if (i == 0) gtSelf else transformFor(p.id)
        val col = scene.columnOf(p.id)
        val pH = pgt.heightOr(p.shownHeight)
        m.preTranslate(
            p.shownX + scene.transforms.dx(p) + (col?.colX ?: 0f) + (pgt?.tx ?: 0f),
            p.shownY + scene.transforms.dy(p) + (pgt?.ty ?: 0f),
        )
        if (pgt != null && pgt.hasNonIdentity()) {
            if (pgt.rotateDeg != 0f) {
                m.preRotate(pgt.rotateDeg, p.shownWidth * 0.5f, pH * 0.5f)
            }
            if (pgt.scaled) {
                m.preScale(pgt.scale, pgt.scaleY, p.shownWidth * 0.5f, pH * 0.5f)
            }
        }
        if (col != null && col.colW > 0f) {
            m.mapRectBounds(0f, 0f, col.colW, max(pH, 1e6f), bounds)
            clipLeft = max(clipLeft, bounds[0])
            clipRight = min(clipRight, bounds[2])
        }
        if (i == 0) break
        if (p.isScrollable) {
            m.mapRectBounds(0f, 0f, p.shownWidth, pH, bounds)
            m.preTranslate(-wholePixels(scene.shownScrollX(p), density), -wholePixels(scene.shownScrollY(p), density))
        } else if (p.clipEnabled) {
            m.mapRectBounds(p.clipX, p.clipY, p.clipX + p.shownClipW, p.clipY + p.shownClipH, bounds)
        } else {
            continue
        }
        clipLeft = max(clipLeft, bounds[0])
        clipTop = max(clipTop, bounds[1])
        clipRight = min(clipRight, bounds[2])
        clipBottom = min(clipBottom, bounds[3])
    }

    // A poster is box content. Keep its own clip local so a rotated bounding box
    // cannot widen it. A player occupies the video node itself.
    var localClipL = 0f
    var localClipT = 0f
    var localClipR = node.shownWidth
    var localClipB = effH
    val poster = node.kind != KIND_VIDEO
    if (poster && (node.isScrollable || node.clipEnabled)) {
        val scroll = node.isScrollable
        val x = if (scroll) wholePixels(scene.shownScrollX(node), density) else node.clipX
        val y = if (scroll) wholePixels(scene.shownScrollY(node), density) else node.clipY
        val w = if (scroll) node.shownWidth else node.shownClipW
        val h = if (scroll) effH else node.shownClipH
        if (scroll) m.preTranslate(-x, -y)
        localClipL = max(0f, x)
        localClipT = max(0f, y)
        localClipR = min(localClipR, x + w)
        localClipB = min(localClipB, y + h)
        if (localClipR <= localClipL || localClipB <= localClipT) return null
    }

    m.mapRectBounds(localClipL, localClipT, localClipR, localClipB, bounds)
    val visLeft = max(bounds[0], clipLeft)
    val visTop = max(bounds[1], clipTop)
    val visRight = min(bounds[2], clipRight)
    val visBottom = min(bounds[3], clipBottom)
    if (visRight <= visLeft || visBottom <= visTop) return null

    // Use the view's center pivot only for scale and rotation. Adding and subtracting
    // half a fractional size can shift a translated edge by a pixel.
    val effScale = hypot(m.a.toDouble(), m.b.toDouble()).toFloat().coerceAtLeast(0.0001f)
    // A mirrored box has a negative determinant.
    val effScaleY = (m.a * m.d - m.b * m.c) / effScale
    val effRotate = Math.toDegrees(atan2(m.b.toDouble(), m.a.toDouble())).toFloat()
    val translated = m.a == 1f && m.b == 0f && m.c == 0f && m.d == 1f
    val halfW = node.shownWidth * 0.5f
    val halfH = effH * 0.5f
    val leftDp = if (translated) m.tx else m.mapX(halfW, halfH) - halfW
    val topDp = if (translated) m.ty else m.mapY(halfW, halfH) - halfH

    // Project the root-space visible intersection back into the TextureView's local
    // unscaled coordinates for `View.clipBounds`.
    if (visLeft > bounds[0] + 0.01f || visTop > bounds[1] + 0.01f ||
        visRight < bounds[2] - 0.01f || visBottom < bounds[3] - 0.01f
    ) {
        val inv = VideoAffine2D()
        if (m.invertTo(inv)) {
            inv.mapRectBounds(visLeft, visTop, visRight, visBottom, bounds)
            localClipL = bounds[0].coerceIn(localClipL, localClipR)
            localClipT = bounds[1].coerceIn(localClipT, localClipB)
            localClipR = bounds[2].coerceIn(localClipL, localClipR)
            localClipB = bounds[3].coerceIn(localClipT, localClipB)
            // Player lifetime follows the root intersection even when its local crop is empty.
            if (poster && (localClipR <= localClipL || localClipB <= localClipT)) return null
        }
    }

    return VideoProjection(
        leftDp = leftDp,
        topDp = topDp,
        widthDp = node.shownWidth,
        heightDp = effH,
        visLeft = visLeft,
        visTop = visTop,
        visRight = visRight,
        visBottom = visBottom,
        localClipLeftDp = localClipL,
        localClipTopDp = localClipT,
        localClipRightDp = localClipR,
        localClipBottomDp = localClipB,
        alpha = effAlpha.coerceIn(0f, 1f),
        scale = effScale,
        scaleY = effScaleY,
        rotationDeg = effRotate,
    )
}

// Clear the enclosing canvas before a translucent ancestor opens its own layer.
// Clearing only that layer would leave an opaque background over the media.
internal fun punchMediaDescendants(
    canvas: Canvas,
    scene: SceneState,
    container: SceneNode,
    wPx: Float,
    hPx: Float,
    density: Float,
    viewHeightPx: Float,
    hiddenReorderRowId: Int,
    transformFor: (Int) -> GestureController.TransformState?,
    ancestorCheck: (Int) -> Boolean,
    punchLeaf: (Canvas, SceneNode, Float, Float) -> Unit,
    depth: Int = 0,
) {
    if (depth >= MAX_SCENE_DEPTH || container.children.isEmpty()) return
    val scSave = canvas.save()
    if (container.isScrollable) {
        canvas.clipRect(0f, 0f, wPx, hPx)
        canvas.translate(
            -(scene.shownScrollX(container) * density).roundToInt().toFloat(),
            -(scene.shownScrollY(container) * density).roundToInt().toFloat(),
        )
    } else if (container.clipEnabled) {
        canvas.clipRect(
            container.clipX * density,
            container.clipY * density,
            (container.clipX + container.shownClipW) * density,
            (container.clipY + container.shownClipH) * density,
        )
    }
    for (cid in container.children) {
        val child = scene.nodes[cid] ?: continue
        if (child.isCovered || child.isDialogRoot || child.opacity <= 0f || child.id == hiddenReorderRowId) continue
        val surface = child.kind == KIND_VIDEO || (WEB_FRAMES && child.kind == KIND_FRAME)
        val isAncestor = ancestorCheck(child.id)
        if (!surface && !isAncestor) continue
        val cgt = transformFor(child.id)
        if (cgt != null && cgt.opacity <= 0f) continue
        val colEntry = scene.columnOf(child.id)
        val cxPx = (child.shownX + scene.transforms.dx(child) + (colEntry?.colX ?: 0f)) * density
        val cyPx = (child.shownY + scene.transforms.dy(child)) * density
        val cwPx = child.shownWidth * density
        val cEffH = cgt.heightOr(child.shownHeight)
        val chPx = cEffH * density
        val cSave = canvas.save()
        if (cgt != null && cgt.hasNonIdentity()) {
            canvas.translate(cxPx + cgt.tx * density, cyPx + cgt.ty * density)
            if (cgt.rotateDeg != 0f) canvas.rotate(cgt.rotateDeg, cwPx * 0.5f, chPx * 0.5f)
            if (cgt.scaled) canvas.scale(cgt.scale, cgt.scaleY, cwPx * 0.5f, chPx * 0.5f)
        } else {
            canvas.translate(cxPx, cyPx)
        }
        if (colEntry != null && colEntry.colW > 0f) {
            canvas.clipRect(0f, 0f, colEntry.colW * density, chPx.coerceAtLeast(viewHeightPx))
        }
        if (surface) punchLeaf(canvas, child, cwPx, chPx)
        if (isAncestor) {
            punchMediaDescendants(
                canvas,
                scene,
                child,
                cwPx,
                chPx,
                density,
                viewHeightPx,
                hiddenReorderRowId,
                transformFor,
                ancestorCheck,
                punchLeaf,
                depth + 1,
            )
        }
        canvas.restoreToCount(cSave)
    }
    canvas.restoreToCount(scSave)
}

/** Collect the videos in paint order. Return the number of nodes visited so tests can check subtree pruning. */
internal fun collectVideoPaintOrder(
    scene: SceneState,
    videoIds: Set<Int>,
    ancestors: Set<Int>,
    out: MutableList<Int>,
    hiddenReorderRowId: Int = 0,
): Int {
    if (videoIds.isEmpty()) return 0
    var stackIds = IntArray(64)
    var stackDepths = IntArray(64)
    var sp = 0
    fun push(id: Int, depth: Int) {
        if (sp == stackIds.size) {
            stackIds = stackIds.copyOf(stackIds.size * 2)
            stackDepths = stackDepths.copyOf(stackDepths.size * 2)
        }
        stackIds[sp] = id
        stackDepths[sp] = depth
        sp++
    }
    for (i in scene.roots.size - 1 downTo 0) {
        val rootId = scene.roots[i]
        if (!videoIds.contains(rootId) && !ancestors.contains(rootId)) continue
        push(rootId, 0)
    }
    var visited = 0
    while (sp > 0) {
        sp--
        val id = stackIds[sp]
        val depth = stackDepths[sp]
        if (depth >= MAX_SCENE_DEPTH) continue
        val node = scene.nodes[id] ?: continue
        visited++
        if (node.isCovered || node.isDialogRoot || node.opacity <= 0f || (hiddenReorderRowId != 0 && id == hiddenReorderRowId)) continue
        if (node.kind == KIND_VIDEO && videoIds.contains(id)) {
            out.add(id)
        }
        if (ancestors.contains(id) && node.children.isNotEmpty() && depth + 1 < MAX_SCENE_DEPTH) {
            val children = node.children
            for (i in children.size - 1 downTo 0) {
                val cid = children[i]
                if (!videoIds.contains(cid) && !ancestors.contains(cid)) continue
                push(cid, depth + 1)
            }
        }
    }
    return visited
}

/**
 * Assign strictly increasing negative `View.z` values in paint order so visible video
 * `TextureView`s reorder without `removeViewAt`/`addView` detaching surfaces while
 * staying behind `ExactCanvasView` (`z = 0f`).
 */
internal fun computeVideoStackZ(orderedLiveIds: List<Int>): Map<Int, Float> {
    val count = orderedLiveIds.size
    if (count == 0) return emptyMap()
    val out = LinkedHashMap<Int, Float>(count)
    for (i in 0 until count) {
        out[orderedLiveIds[i]] = -(count - i).toFloat()
    }
    return out
}

/**
 * How much of a [tw] by [th] box a [vw] by [vh] picture takes. [fit] is that of
 * `SceneVideoMedia`: 0 = platform default (contain), 1 = fill, 2 = contain, 3 = cover,
 * 4 = none, 5 = scale-down.
 */
internal fun fitScale(fit: Int, vw: Float, vh: Float, tw: Float, th: Float): FloatArray {
    val contain = min(tw / vw, th / vh)
    val scale = when (fit) {
        1 -> return floatArrayOf(1f, 1f)
        3 -> max(tw / vw, th / vh)
        4 -> 1f
        5 -> min(1f, contain)
        else -> contain
    }
    return floatArrayOf(vw * scale / tw, vh * scale / th)
}

/** A video that can float, with the [place] of its picture in the window. */
internal class Film(val width: Int, val height: Int, val place: Rect?)

/** The seen part of a [vw] by [vh] picture in the [w] by [h] box of [view], from the corner of the window. */
internal fun picturePlace(view: View, w: Int, h: Int, clip: Rect?, fit: Int, vw: Int, vh: Int): Rect? {
    val (sx, sy) = fitScale(fit, vw.toFloat(), vh.toFloat(), w.toFloat(), h.toFloat())
    val dx = max(0f, w * (1f - sx) * 0.5f).roundToInt()
    val dy = max(0f, h * (1f - sy) * 0.5f).roundToInt()
    val place = Rect(dx, dy, w - dx, h - dy)
    if (clip != null && !place.intersect(clip)) return null
    val at = IntArray(2)
    view.getLocationInWindow(at)
    place.offset(at[0], at[1])
    return place
}

internal fun computeVideoAncestors(scene: SceneState, videoIds: Set<Int>): HashSet<Int> {
    val next = HashSet<Int>(videoIds.size.coerceAtLeast(4) * 4)
    for (vid in videoIds) {
        var cur = scene.nodes[vid]?.parentId ?: 0
        var depth = 0
        while (cur != 0 && depth < MAX_SCENE_DEPTH) {
            if (!next.add(cur)) break
            cur = scene.nodes[cur]?.parentId ?: 0
            depth++
        }
    }
    return next
}

internal fun SceneNode.videoRadius(density: Float): Float {
    // The canvas clips asymmetric corners through the hole it clears.
    val uniform = radiiY == null && abs(radiusTL - radiusTR) < 0.01f &&
        abs(radiusTR - radiusBR) < 0.01f &&
        abs(radiusBR - radiusBL) < 0.01f
    return if (uniform) radiusTL * density else 0f
}

internal fun View.applyVideoOutline(radiusPx: Float) {
    if (radiusPx > 0.5f) {
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                outline.setRoundRect(0, 0, view.width, view.height, radiusPx)
            }
        }
        clipToOutline = true
    } else {
        clipToOutline = false
        outlineProvider = ViewOutlineProvider.BACKGROUND
    }
}

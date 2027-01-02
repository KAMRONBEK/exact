package exact.android

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import android.graphics.PorterDuffXfermode
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.RenderNode
import android.graphics.Shader
import android.text.Layout
import android.text.StaticLayout
import android.text.TextDirectionHeuristics.FIRSTSTRONG_LTR
import android.text.TextUtils
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

internal fun SceneNode.captionTint(color: Int): Int {
    if (!isDisabled) return color
    val alpha = ((color ushr 24) * 0.38f).roundToInt()
    return (alpha shl 24) or (color and 0xffffff)
}

internal fun ExactCanvasView.isStackedVideo(node: SceneNode) =
    VIDEO_ALPHA && node.kind == KIND_VIDEO && videoPaint?.stacked?.invoke(node, null, 0f, 0f) == true

internal fun ExactCanvasView.poster(node: SceneNode, wPx: Float, hPx: Float): Bitmap? =
    if (VIDEO_POSTER && node.kind == KIND_VIDEO && node.imageUrl.isNotEmpty() && wPx > 0f && hPx > 0f &&
        filmShows?.invoke(node.id) != true
    ) imageBitmap(node) else null

internal fun ExactCanvasView.drawPoster(
    canvas: Canvas, node: SceneNode, poster: Bitmap?, wPx: Float, hPx: Float, hasRadius: Boolean,
) {
    val controls = if (EXACT_VIDEO_CONTROLS_ENABLED) scene.videoControls?.invoke(node.id) else null
    if (poster == null) {
        controls?.drawOverPoster(null)
    } else if (controls == null) {
        primitives.drawFittedBitmap(canvas, poster, node, wPx, hPx, hasRadius)
    } else {
        val save = canvas.save()
        if (hasRadius) canvas.clipPath(primitives.roundPath(node, wPx, hPx))
        else canvas.clipRect(0f, 0f, wPx, hPx)
        primitives.drawFittedBitmap(canvas, poster, node, wPx, hPx, hasRadius = false)
        controls.drawOverPoster(canvas)
        canvas.restoreToCount(save)
    }
}

/** Whether the canvas draws a video itself, so it clears no shape for the view behind it. */
internal fun ExactCanvasView.drawsVideo(node: SceneNode, wPx: Float, hPx: Float) =
    isStackedVideo(node) || (VIDEO_POSTER && poster(node, wPx, hPx) != null)

/** Where the view of a video or a web page lies, or null when the canvas keeps the place of the layout. */
internal fun ExactCanvasView.mediaPlace(node: SceneNode): MediaPlace? = when {
    renderRootOverride != 0 -> null
    EXACT_VIDEO_ENABLED && node.kind == KIND_VIDEO -> videoPaint?.place?.invoke(node.id)
    WEB_FRAMES && node.kind == KIND_FRAME -> scene.frames?.place(node.id)
    else -> null
}?.takeIf { it.upright }

/** Cut the hole of [node] before the layer of a box around it opens. [canvas] is at its place in the layout. */
internal fun ExactCanvasView.punchAhead(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float) {
    val place = mediaPlace(node) ?: return punchVideoShape(canvas, node, wPx, hPx)
    val save = canvas.save()
    canvas.translate(place.dx, place.dy)
    punchVideoShape(canvas, node, place.boxWidth.toFloat(), place.boxHeight.toFloat())
    canvas.restoreToCount(save)
}

internal fun ExactCanvasView.punchVideoShape(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float) {
    if (drawsVideo(node, wPx, hPx)) return
    if (EXACT_NATIVE_VIEWS_ENABLED && node.kind == KIND_NATIVE_VIEW) {
        val s = nativeViewPunchClipOut?.invoke(canvas, node.id, density, wPx, hPx) ?: ExactCanvasView.PUNCH_SKIP_HIDDEN
        if (s == ExactCanvasView.PUNCH_SKIP_HIDDEN) return
        primitives.punchClearShape(canvas, node, wPx, hPx)
        if (s >= 0) canvas.restoreToCount(s)
        return
    }
    if (EXACT_VIDEO_ENABLED && node.kind == KIND_VIDEO && edges.recording) {
        val save = canvas.save()
        // The `object-fit` of a TextureView can reach past its box.
        canvas.clipPath(primitives.roundPath(node, wPx, hPx))
        videoPaint?.inRow?.invoke(node, canvas, wPx, hPx)
        canvas.restoreToCount(save)
        return
    }
    if (videoVisibleCheck?.invoke(node.id) == true || (WEB_FRAMES && scene.frames?.visible(node.id) == true)) {
        val clip = mediaPlace(node)?.clip
        val save = if (clip != null) canvas.save() else -1
        // The edge of a box around the view can fall between two pixels, and the view has one of them.
        if (clip != null) canvas.clipRect(clip.left.toFloat(), clip.top.toFloat(), clip.right.toFloat(), clip.bottom.toFloat())
        primitives.punchClearShape(canvas, node, wPx, hPx)
        if (save >= 0) canvas.restoreToCount(save)
    }
}

internal fun ExactCanvasView.drawImage(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean) {
    val ready = imageBitmap(node)
    // A shared picture holds the image itself, never its stand-in or a part of the fade.
    if (IMAGE_FADES && !canvas.isSharePicture) return drawFading(canvas, node, ready, wPx, hPx, hasRadius)
    if (ready != null) {
        drawPicture(canvas, ready, node, wPx, hPx, hasRadius)
    } else canvas.missingShareContent(wPx, hPx)
}

/** Draws one picture of an image, by its `object-fit` or by the place it has in a shared element that moves. */
internal fun ExactCanvasView.drawPicture(canvas: Canvas, picture: Bitmap, node: SceneNode, w: Float, h: Float, rounded: Boolean) {
    if (SHARED_ELEMENTS && scene.shared.drawPicture(canvas, node, picture, w, h, density)) return
    primitives.drawFittedBitmap(canvas, picture, node, w, h, rounded)
}

/**
 * The picture is requested at the size of the layout, so it is the same one wherever its box lies between the pixels.
 * One that is not for the host to draw is null once the uniform renderer has it.
 */
internal fun ExactCanvasView.imageBitmap(node: SceneNode, draws: Boolean = true): Bitmap? {
    val requestW = (scene.keyboardMotion.imageWidth(node) ?: node.width) * density
    val requestH = (scene.keyboardMotion.imageHeight(node) ?: node.height) * density
    val fit = if (IMAGE_BLUR) scene.imageFit(node, density) else node.objectFit
    val ready = scene.pictureFor(node, requestW, requestH) { w, h ->
        if (UNIFORM && !draws) {
            // The scene asks for the size of the box, and only this for the larger one of a zoom.
            images.getUnlessGiven(node.imageUrl, w, h, fit, asks = SCROLL_ZOOM && w > ceil(requestW))
        } else images.getOrFetch(node.imageUrl, w, h, fit)
    }
    val sharp = if (SHARED_ELEMENTS) scene.shared.picture(node, ready) else ready
    return if (IMAGE_BLUR) scene.shownImage(node, sharp) else sharp
}

/**
 * Set [to] to where `object-fit` puts a picture of [bw] by [bh] pixels in a box of [w] by [h] device pixels.
 * A pixel of the picture is one layout unit, as on the web, so its own size has [density] device pixels for each.
 * In a box of whole pixels the edges of a picture that is not cut to cover it are whole ones too, so they stay sharp.
 */
internal fun fitImage(to: RectF, fit: Int, bw: Float, bh: Float, w: Float, h: Float, density: Float) {
    val scale = when (fit) {
        FIT_COVER -> maxOf(w / bw, h / bh)
        FIT_CONTAIN -> minOf(w / bw, h / bh)
        FIT_NONE -> density
        FIT_SCALE_DOWN -> minOf(density, w / bw, h / bh)
        else -> return to.set(0f, 0f, w, h)
    }
    var width = bw * scale
    var height = bh * scale
    var left = (w - width) * 0.5f
    var top = (h - height) * 0.5f
    if (fit != FIT_COVER && w == floor(w) && h == floor(h)) {
        width = pixelsAcross(pastPixel(left), width)
        height = pixelsAcross(pastPixel(top), height)
        left -= pastPixel(left)
        top -= pastPixel(top)
    }
    to.set(left, top, left + width, top + height)
}

/** Whether a line that is wider than the box is cut at its edges, without an ellipsis. */
internal val SceneNode.cutsLine: Boolean get() = singleLine && !ellipsize

/** A box that is fitted to its line can be narrower than the line by the rounding of the two widths. */
internal const val LINE_ROUNDING_PX = 0.5f

/** Glyphs can reach past the box of a container that is fitted to them, so its recording does not clip. */
internal fun SceneNode.newRecording() = RenderNode("node-$id").also {
    it.setClipToBounds(false)
    renderNode = it
}

/** [clip] cuts to the clip box of [node]. */
internal inline fun Canvas.drawLabel(
    node: SceneNode,
    density: Float,
    wPx: Float,
    hPx: Float,
    clip: () -> Unit,
    overflows: (Float) -> Boolean,
    drawGlyphs: () -> Boolean,
    drawText: (Float) -> Unit,
) {
    val edges = node.fieldHints
    val width = (if (edges == null) node.width else node.width - edges.left - edges.right).coerceAtLeast(0f) * density
    var saved = -1
    val resizing = node.animatingLayout && (node.shownWidth != node.width || node.shownHeight != node.height)
    if (node.clipEnabled) {
        saved = save()
        clip()
    } else if (resizing || node.cutsLine && overflows(width)) {
        // The ink of a line that fits can still reach past the box, as an italic letter's does.
        saved = save()
        clipRect(0f, 0f, wPx, hPx)
    }
    // Glyph positions already include the insets. The fallback wraps at the
    // committed content width even while the visible bounds animate.
    if (!drawGlyphs()) {
        if (edges != null) {
            if (saved < 0) saved = save()
            translate(edges.left * density, edges.top * density)
        }
        drawText(width)
    }
    if (saved >= 0) restoreToCount(saved)
}

internal val SceneNode.isRound: Boolean get() = radiusTL > 0f || radiusTR > 0f || radiusBR > 0f || radiusBL > 0f

/** Whether the clip box cuts the content. A scroller with square corners cuts to its whole viewport instead. */
internal val SceneNode.cutsToClipBox: Boolean get() = clipEnabled && (isRound || !isScrollable)

/** How far [v] is past the whole pixel that is nearest to it. */
internal fun pastPixel(v: Float): Float = v - floor(v + 0.5f)

/**
 * Where the content of the node being drawn lies between the pixels of the screen. A box is drawn from the
 * pixel nearest to its left and top edge to the one nearest to its right and bottom edge. Its place is
 * rounded once, from the layout, so it is the same in a recording as directly on the screen.
 */
internal class PixelGrid {
    /** How far the layout origin of the content is past the whole pixel nearest to it. */
    @JvmField var x = 0f
    @JvmField var y = 0f

    /** Whether the canvas stands on that whole pixel. Otherwise it stands at the layout origin. */
    @JvmField var whole = false

    inline fun within(x: Float, y: Float, whole: Boolean, draw: () -> Unit) {
        val outerX = this.x
        val outerY = this.y
        val outerWhole = this.whole
        this.x = x
        this.y = y
        this.whole = whole
        draw()
        this.x = outerX
        this.y = outerY
        this.whole = outerWhole
    }
}

/** The whole pixels between the edges of a box that begins at [past]. A hairline keeps one. */
internal fun pixelsAcross(past: Float, length: Float): Float {
    val across = floor(past + length + 0.5f)
    return if (length > 1f / 16f) maxOf(1f, across) else across
}

/**
 * The recording of a node's content, made again by [draw] when the content or its place [x], [y] between the
 * pixels has changed. The node is never turned or scaled, so its pivot is free to hold that place.
 */
internal inline fun SceneNode.recorded(wPx: Float, hPx: Float, x: Float, y: Float, draw: (Canvas) -> Unit): RenderNode {
    val w = ceil(wPx).toInt().coerceAtLeast(1)
    val h = ceil(hPx).toInt().coerceAtLeast(1)
    val recording = renderNode ?: newRecording()
    if (renderDirty || recording.width != w || recording.height != h || !recording.hasDisplayList() ||
        abs(recording.pivotX - x) > 1f / 256f || abs(recording.pivotY - y) > 1f / 256f
    ) {
        recording.setPosition(0, 0, w, h)
        recording.setPivotX(x)
        recording.setPivotY(y)
        draw(recording.beginRecording(w, h))
        recording.endRecording()
        renderDirty = false
    }
    return recording
}

/**
 * Reusable HWUI drawing primitives and scratch buffers owned per [ExactCanvasView] instance:
 * fills, borders, video cutout shapes, rounded hardware `BitmapShader` images, and single-line /
 * `StaticLayout` Tier-1 text.
 */
internal class CanvasPrimitives(
    val density: Float,
    val measurer: TextMeasurer,
    private val vectors: ExactVectorRenderer,
    val themeState: ExactThemeState,
) : BackdropCanvas() {
    val grid = PixelGrid()
    val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private var clearVideoPaint: Paint? = null
    // Paint() can antialias a fraction of the background past the whole-pixel clip.
    private val rectFillPaint = Paint(0)
    val strokePaint = BorderStroke(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val bitmapPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val shaderPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private var clearPaint: Paint? = null
    private var lastTintColor: Int = 0
    private var lastTintFilter: PorterDuffColorFilter? = null
    private val shaderMatrix = Matrix()
    private val tmpSrcRect = Rect()
    private val tmpDstRect = RectF()
    private val tmpPath = BoxPath()
    private val tmpRadii = FloatArray(8)

    private fun captionInk(node: SceneNode, part: SceneNode, fallback: Int) = when {
        part.hasTextColor -> part.textColor
        node.hasTextColor -> node.textColor
        else -> fallback
    }

    private fun hasBorder(node: SceneNode): Boolean =
        node.borderLeft > 0f || node.borderTop > 0f || node.borderRight > 0f || node.borderBottom > 0f

    fun isInvisibleLeaf(node: SceneNode, scene: SceneState): Boolean =
        node.kind == KIND_BOX &&
            node.children.isEmpty() &&
            node.bgColor == 0 &&
            (!BOX_SHADOWS || !scene.castsShadow(node)) &&
            (!EXACT_GRADIENTS_ENABLED || !scene.gradients.hasGradient(node.id)) &&
            !(EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.drawn(node.id)) &&
            !hasBorder(node)

    /**
     * The colour a press ripples in: the pressed node's content colour, the colour of the first
     * visible text or symbol inside it, as Material's ripple takes `LocalContentColor`. A child
     * with its own background is another surface and is not searched. Where the node holds no
     * text or symbol, the scheme's ink.
     */
    fun contentColour(scene: SceneState, node: SceneNode, fallbackInk: Int, depth: Int = 0): Int {
        if (depth == 0 && node.kind == KIND_BUTTON && node.width > 0f && node.height > 0f) {
            val caption = scene.buttonCaption(node)
            val part = caption.face ?: caption.symbol
            if (part != null) {
                val ink = captionInk(node, part, fallbackInk)
                if ((ink ushr 24) != 0) return ink
            }
        }
        if (TOGGLES && depth == 0 && node.isToggle) return node.textColor
        if (node.kind == KIND_TEXT && node.text.isNotEmpty() && node.width > 0f && node.height > 0f) {
            if (!node.hasTextColor) return fallbackInk
            if ((node.textColor ushr 24) != 0) return node.textColor
        }
        if (node.kind == KIND_IMAGE && node.imageUrl.startsWith("exact-vec:") && node.width > 0f && node.height > 0f) {
            if ((node.textColor ushr 24) != 0) return node.textColor
            if (!node.hasTextColor) return fallbackInk
        }
        if (node.kind == KIND_SVG && node.width > 0f && node.height > 0f) {
            return vectors.currentColorOf(node.id, fallbackInk, themeState.onSurfaceArgb(false), themeState.onSurfaceArgb(true))
        }
        if (depth < MAX_SCENE_DEPTH) {
            for (id in if (PAINT_ORDER) node.readingChildren else node.children) {
                val child = scene.nodes[id] ?: continue
                if (child.isCovered || child.isDialogRoot || child.opacity <= 0f || (child.bgColor ushr 24) != 0 || (EXACT_GRADIENTS_ENABLED && scene.gradients.isPainted(child.id))) continue
                val colour = contentColour(scene, child, fallbackInk, depth + 1)
                if (colour != 0) return colour
            }
        }
        return if (depth == 0) fallbackInk else 0
    }

    fun drawSymbol(
        canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float,
        symbols: ExactSymbolRenderer, fallbackInk: Int,
    ) {
        val tint = if (node.hasTextColor) node.textColor else fallbackInk
        if ((tint ushr 24) == 0) return
        // The box can be a pixel larger or smaller than the layout. The symbol keeps its size, in the middle of it.
        val w = (node.shownWidth * density).takeIf { abs(it - wPx) <= 1f } ?: wPx
        val h = (node.shownHeight * density).takeIf { abs(it - hPx) <= 1f } ?: hPx
        val save = canvas.save()
        canvas.translate((wPx - w) * 0.5f, (hPx - h) * 0.5f)
        symbols.draw(canvas, node.imageUrl, tint, w, h)
        canvas.restoreToCount(save)
    }

    fun drawButtonCaption(
        canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float,
        symbols: ExactSymbolRenderer, fallbackInk: Int,
    ) {
        val caption = scene.buttonCaption(node)
        val symbol = caption.symbol
        fun tint(part: SceneNode) = node.captionTint(captionInk(node, part, fallbackInk))
        val menu = SELECT_MENUS && scene.isSelect(node.id) && !node.isFieldBare
        if (menu) canvas.drawArrow(node, wPx, hPx, density, fillPaint.apply { color = tint(node) })
        val face = caption.face ?: symbol ?: return
        val paint = measurer.drawPaintFor(face, tint(face))
        val lines = linesFor(scene, face, fallbackInk).forCaption(node)
        val hints = if (menu) besideArrow(node) else node.fieldHints
        val packed = hints?.traits ?: 0
        val placement = packed and 7
        val faceFlags = packed ushr 3
        val textAlign = (packed ushr 10) and 7
        val padTop = if ((faceFlags and 1) != 0) hints!!.top * density else 0f
        val padRight = if ((faceFlags and 2) != 0) hints!!.right * density else 0f
        val padBottom = if ((faceFlags and 4) != 0) hints!!.bottom * density else 0f
        val padLeft = if ((faceFlags and 8) != 0) hints!!.left * density else 0f
        val availW = (wPx - padLeft - padRight).coerceAtLeast(0f)
        val availH = (hPx - padTop - padBottom).coerceAtLeast(0f)
        val size = if (symbol == null) 0f else minOf(availW, availH, symbol.fontSize * density)
        val written = symbol != null && caption.title.isNotEmpty() && (faceFlags and 16) != 0
        val gap = if (written) hints!!.scrollMarginTop * density else 0f
        val isRtl = (node.flags and FLAG_LAYOUT_RTL) != 0
        fun alignedX(itemW: Float): Float = when (textAlign) {
            1 -> if (isRtl) padLeft + availW - itemW else padLeft
            2 -> if (isRtl) padLeft else padLeft + availW - itemW
            3 -> padLeft
            4 -> padLeft + availW - itemW
            else -> padLeft + (availW - itemW) / 2f
        }
        val save = canvas.save()
        canvas.clipRect(0f, 0f, wPx, hPx)
        if (placement == 3 || placement == 4) {
            val label = TextUtils.ellipsize(caption.title, paint, availW, TextUtils.TruncateAt.END).toString()
            val textWidth = paint.measureText(label)
            val textHeight = if (label.isEmpty()) 0f else paint.descent() - paint.ascent()
            val spacing = if (label.isEmpty() || symbol == null) 0f else gap
            val topY = padTop + (availH - size - spacing - textHeight) / 2f
            if (label.isNotEmpty()) {
                val y = if (placement == 3) topY + size + spacing else topY
                val x = alignedX(textWidth)
                val baseline = y - paint.ascent()
                canvas.drawInkedLine(lines, x, baseline, textWidth, paint, density) { canvas.drawText(label, x, baseline, paint) }
            }
            if (symbol != null) {
                val y = if (placement == 3) topY else topY + textHeight + spacing
                canvas.translate(alignedX(size), y)
                val symTint = tint(symbol)
                if ((symTint ushr 24) != 0) symbols.draw(canvas, symbol.imageUrl, symTint, size, size)
            }
        } else {
            val logicalLeading = when (placement) {
                1 -> true
                2 -> false
                else -> caption.leading
            }
            val leading = if (isRtl) !logicalLeading else logicalLeading
            val room = (availW - size - gap).coerceAtLeast(0f)
            val label = TextUtils.ellipsize(caption.title, paint, room, TextUtils.TruncateAt.END).toString()
            val textWidth = paint.measureText(label)
            val spacing = if (label.isEmpty()) 0f else gap
            val left = alignedX(textWidth + spacing + size)
            val midY = padTop + availH / 2f
            if (label.isNotEmpty()) {
                val x = if (leading) left + size + spacing else left
                val baseline = midY - (paint.ascent() + paint.descent()) / 2f
                canvas.drawInkedLine(lines, x, baseline, textWidth, paint, density) { canvas.drawText(label, x, baseline, paint) }
            }
            if (symbol != null) {
                val x = if (leading) left else left + textWidth + spacing
                canvas.translate(x, midY - size / 2f)
                val symTint = tint(symbol)
                if ((symTint ushr 24) != 0) symbols.draw(canvas, symbol.imageUrl, symTint, size, size)
            }
        }
        canvas.restoreToCount(save)
    }

    /** Draw the box's blurred backdrop under its own paint. True when the recorded pass stops here. */
    fun drawBackdropBlur(canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean): Boolean {
        val blur = scene.backdrops
        if (blur.reaches(canvas, node.id, wPx, hPx)) return true
        if (!blur.drawn(node.id)) return false
        val save = canvas.save()
        if (hasRadius) clipCorners(canvas, node, wPx, hPx)
        blur.draw(canvas, node.id)
        canvas.restoreToCount(save)
        return false
    }

    fun drawBackground(canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean) {
        if (!EXACT_GRADIENTS_ENABLED || (node.bgColor != 0 && !scene.gradients.isOpaque(node.id))) {
            drawColour(canvas, node, wPx, hPx, hasRadius)
        }
        if (EXACT_GRADIENTS_ENABLED) {
            val gradient = scene.gradients.paintFor(node.id, wPx, hPx) ?: return
            drawFill(canvas, gradient, node, wPx, hPx, hasRadius)
            gradient.shader = null
        }
    }

    /** Draws the background of a box beneath its gradient: the page behind it, blurred and tinted, or a colour. */
    fun drawColour(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean) {
        val blurred = MATERIAL_BACKDROPS && node.backdrop != null && drawBackdrop(
            canvas, node, density, wPx, hPx, if (hasRadius) roundPath(node, wPx, hPx) else null,
        )
        if (blurred) return
        val paint = if (hasRadius) fillPaint else rectFillPaint
        paint.color = if (MATERIAL_BACKDROPS) node.paintedBackground else node.bgColor
        drawFill(canvas, paint, node, wPx, hPx, hasRadius)
    }

    internal fun canUseBelowPage(scene: SceneState, page: SceneNode, width: Int, hasGesture: Boolean): Boolean =
        page.kind == KIND_BOX && !page.isCovered && !page.isDialogRoot &&
            page.opacity >= 1f && page.bgColor ushr 24 == 255 &&
            page.shownX == 0f && page.shownY == 0f && (page.shownWidth * density).roundToInt() == width &&
            page.radiusTL <= 0f && page.radiusTR <= 0f && page.radiusBL <= 0f && page.radiusBR <= 0f &&
            !page.animatingLayout && scene.columnOf(page.id) == null && !scene.transforms.hasTransform(page.id) &&
            !hasGesture && !(EXACT_GRADIENTS_ENABLED && scene.gradients.hasGradient(page.id))

    private var fullPageId = 0
    private var fullPageMount = 0L
    private var fullPageHeight = 0

    /** Whether an opaque page covered the whole canvas in the last frame. */
    var pageFillsWindow = false
        private set

    /** Paint what [page] does not cover. In a window without a background, old pixels would stay there. */
    fun drawBelowPage(
        canvas: Canvas,
        scene: SceneState,
        page: SceneNode?,
        width: Int,
        height: Int,
        hasGesture: Boolean,
        ground: Int,
    ) {
        pageFillsWindow = false
        if (page == null || !canUseBelowPage(scene, page, width, hasGesture)) {
            fullPageId = 0
            drawGround(canvas, 0, width, height, ground)
            return
        }
        val bottom = (page.shownHeight * density).roundToInt()
        if (bottom >= height) {
            pageFillsWindow = true
            fullPageId = page.id
            fullPageMount = page.mountedAt
            fullPageHeight = height
            return
        }
        val shrunk = bottom > 0 && fullPageId == page.id && fullPageMount == page.mountedAt && fullPageHeight == height
        drawGround(canvas, bottom, width, height, if (shrunk) page.bgColor else ground)
    }

    fun drawGround(canvas: Canvas, top: Int, width: Int, height: Int, color: Int) {
        if (color == 0) return
        rectFillPaint.color = color
        canvas.drawRect(0f, top.toFloat(), width.toFloat(), height.toFloat(), rectFillPaint)
    }

    /**
     * Draw a simple solid-fill leaf box directly at `(xPx, yPx)` without `canvas.save` / `translate`
     * / `restoreToCount` overhead. Returns `false` if the node needs the general path (children,
     * borders, gradients, non-uniform radius, opacity, column clip, or non-BOX kind).
     */
    fun tryDrawSimpleLeaf(
        canvas: Canvas,
        scene: SceneState,
        node: SceneNode,
        xPx: Float,
        yPx: Float,
        wPx: Float,
        hPx: Float,
    ): Boolean {
        if (node.kind != KIND_BOX || node.children.isNotEmpty() || node.opacity < 0.999f ||
            hasBorder(node) || (BOX_SHADOWS && scene.castsShadow(node)) ||
            (MATERIAL_BACKDROPS && node.backdrop != null) ||
            (EXACT_GRADIENTS_ENABLED && scene.gradients.hasGradient(node.id)) ||
            (EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.drawn(node.id))
        ) {
            return false
        }
        val bg = node.bgColor
        if (bg == 0 || wPx <= 0f || hPx <= 0f) return true
        val hasRadius = node.radiusTL > 0f || node.radiusTR > 0f || node.radiusBR > 0f || node.radiusBL > 0f
        if (!hasRadius) {
            rectFillPaint.color = bg
            canvas.drawRect(xPx, yPx, xPx + wPx, yPx + hPx, rectFillPaint)
            return true
        }
        if (uniformRadius(node)) {
            fillPaint.color = bg
            val r = node.radiusTL * density
            canvas.drawRoundRect(xPx, yPx, xPx + wPx, yPx + hPx, r, r, fillPaint)
            return true
        }
        return false
    }

    /** Open a translucent layer for [node]. A shadow in it can reach past the node's box. */
    fun saveLayer(canvas: Canvas, scene: SceneState, node: SceneNode, wPx: Float, hPx: Float, opacity: Float): Int {
        val alpha = (opacity * 255f).roundToInt().coerceIn(0, 255)
        if (BOX_SHADOWS && scene.shadowBranch(node)) return canvas.saveLayerAlpha(null, alpha)
        // The layer clips, and the ink of a letter can reach past the box, though by less than the letter is high.
        val ink = if (node.children.isEmpty() && node.kind != KIND_TEXT) 0f else minOf(hPx, 32f * density)
        return canvas.saveLayerAlpha(-ink, -ink, wPx + ink, hPx + ink, alpha)
    }

    fun punchClearShape(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float) {
        if (wPx <= 0f || hPx <= 0f) return
        val clear = clearPaint ?: Paint(Paint.ANTI_ALIAS_FLAG).also {
            it.xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR)
            clearPaint = it
        }
        val hasRadius = node.radiusTL > 0f || node.radiusTR > 0f || node.radiusBR > 0f || node.radiusBL > 0f
        drawFill(canvas, clear, node, wPx, hPx, hasRadius)
    }

    private fun drawFill(canvas: Canvas, paint: Paint, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean) {
        if (!hasRadius) {
            canvas.drawRect(0f, 0f, wPx, hPx, paint)
        } else if (uniformRadius(node)) {
            val r = node.radiusTL * density
            canvas.drawRoundRect(0f, 0f, wPx, hPx, r, r, paint)
        } else {
            canvas.drawPath(roundPath(node, wPx, hPx), paint)
        }
    }

    /** Cuts to what [node] shows of its content: its viewport, its clip box or both. */
    fun clipContent(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float) {
        if (node.isScrollable) canvas.clipRect(0f, 0f, wPx, hPx)
        if (node.cutsToClipBox) clipChildren(canvas, node, wPx, hPx, node.isRound)
    }

    /** Cuts to the clip box of [node], or to the inner edge of its borders after its last child has left. */
    fun clipChildren(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean) {
        val emptied = EXIT_MOTION && !node.clipEnabled
        val snaps = grid.whole && !node.animatingLayout
        fun x(edge: Float) = if (snaps) floor(grid.x + edge * density + 0.5f) else edge * density
        fun y(edge: Float) = if (snaps) floor(grid.y + edge * density + 0.5f) else edge * density
        // A gesture can hold the box at another height than its layout has, and rounding moves it by a pixel at most.
        val height = if (abs(hPx - node.shownHeight * density) <= 1f) node.shownHeight else hPx / density
        val left = x(if (emptied) node.borderLeft else node.clipX)
        val top = y(if (emptied) node.borderTop else node.clipY)
        val right = if (emptied) maxOf(left, x(node.shownWidth - node.borderRight)) else x(node.clipX + node.shownClipW)
        val bottom = if (emptied) maxOf(top, y(height - node.borderBottom)) else y(node.clipY + node.shownClipH)
        if (!hasRadius || left >= right || top >= bottom) {
            canvas.clipRect(left, top, right, bottom)
            return
        }
        val radii = outerRadii(node)
        insetRadii(
            radii, wPx, hPx,
            node.borderTop * density, node.borderRight * density, node.borderBottom * density, node.borderLeft * density,
        )
        tmpPath.setInnerBox(left, top, right, bottom, radii)
        canvas.clipPath(tmpPath)
    }

    /** An [opacity] below one is for a box that no layer fades. */
    fun drawBorders(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float, hasRadius: Boolean, opacity: Float = 1f) {
        if (!hasBorder(node) || opacity <= 0f) return
        val layer = if (opacity < 0.999f) canvas.saveLayerAlpha(0f, 0f, wPx, hPx, (opacity * 255f).roundToInt()) else -1
        drawBoxBorders(
            canvas = canvas,
            wPx = wPx,
            hPx = hPx,
            bt = node.borderTop * density,
            br = node.borderRight * density,
            bb = node.borderBottom * density,
            bl = node.borderLeft * density,
            cTop = node.borderColorTop,
            cRight = node.borderColorRight,
            cBottom = node.borderColorBottom,
            cLeft = node.borderColorLeft,
            radii = if (hasRadius) outerRadii(node) else null,
            path = tmpPath,
            strokePaint = strokePaint,
            fillPaint = fillPaint,
        )
        if (layer >= 0) canvas.restoreToCount(layer)
    }

    fun drawFittedBitmap(
        canvas: Canvas,
        bmp: Bitmap,
        node: SceneNode,
        wPx: Float,
        hPx: Float,
        hasRadius: Boolean,
    ) {
        val bw = bmp.width.toFloat()
        val bh = bmp.height.toFloat()
        if (bw <= 0f || bh <= 0f) return
        // Authored transparent tint (`#00000000` or any alpha == 0) renders completely invisible.
        if (node.hasTextColor && (node.textColor ushr 24) == 0) return

        fitImage(tmpDstRect, node.objectFit, bw, bh, wPx, hPx, density)
        val filter = if (node.hasTextColor) tintFilter(node.textColor) else null
        if (hasRadius) {
            // Single hardware textured rounded-rect draw call via cached BitmapShader (avoids clipPath stalls & per-frame allocation).
            val shader = if (node.cachedShader != null &&
                node.cachedShaderBmp === bmp &&
                node.cachedShaderW == wPx &&
                node.cachedShaderH == hPx &&
                node.cachedShaderFit == node.objectFit
            ) {
                node.cachedShader!!
            } else {
                val created = BitmapShader(bmp, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
                shaderMatrix.setScale(tmpDstRect.width() / bw, tmpDstRect.height() / bh)
                shaderMatrix.postTranslate(tmpDstRect.left, tmpDstRect.top)
                created.setLocalMatrix(shaderMatrix)
                node.cachedShader = created
                node.cachedShaderBmp = bmp
                node.cachedShaderW = wPx
                node.cachedShaderH = hPx
                node.cachedShaderFit = node.objectFit
                created
            }
            shaderPaint.shader = shader
            shaderPaint.colorFilter = filter
            val drawLeft = maxOf(0f, tmpDstRect.left)
            val drawTop = maxOf(0f, tmpDstRect.top)
            val drawRight = minOf(wPx, tmpDstRect.right)
            val drawBottom = minOf(hPx, tmpDstRect.bottom)
            if (uniformRadius(node)) {
                val r = node.radiusTL * density
                canvas.drawRoundRect(drawLeft, drawTop, drawRight, drawBottom, r, r, shaderPaint)
            } else {
                canvas.drawPath(roundPath(node, wPx, hPx), shaderPaint)
            }
            shaderPaint.colorFilter = null
            shaderPaint.shader = null
            return
        }

        bitmapPaint.colorFilter = filter
        tmpSrcRect.set(0, 0, bmp.width, bmp.height)
        val needsClip = tmpDstRect.left < 0f || tmpDstRect.top < 0f || tmpDstRect.right > wPx || tmpDstRect.bottom > hPx
        if (needsClip) {
            val s = canvas.save()
            canvas.clipRect(0f, 0f, wPx, hPx)
            canvas.drawBitmap(bmp, tmpSrcRect, tmpDstRect, bitmapPaint)
            canvas.restoreToCount(s)
        } else {
            canvas.drawBitmap(bmp, tmpSrcRect, tmpDstRect, bitmapPaint)
        }
        bitmapPaint.colorFilter = null
    }

    private fun tintFilter(color: Int): PorterDuffColorFilter {
        val cached = lastTintFilter
        if (cached != null && color == lastTintColor) return cached
        lastTintColor = color
        return PorterDuffColorFilter(color, PorterDuff.Mode.SRC_IN).also { lastTintFilter = it }
    }

    /** Whether the one line of a nowrap label is wider than its content box, which is [wPx] wide. */
    fun overflows(scene: SceneState, node: SceneNode, wPx: Float, fallbackInk: Int): Boolean {
        scene.tier2.overflows(node, density)?.let { return it }
        if (INLINE_PARAGRAPHS && node.children.isNotEmpty()) {
            drawParagraph(null, scene, node, wPx, fallbackInk)
        } else {
            if (node.singleLineState == 1) return false
            val color = if (node.hasTextColor) node.textColor else fallbackInk
            if (fitsLine(node, measurer.drawPaintFor(node, color), wPx)) return false
            obtainLayout(node, wPx, color, scene, fallbackInk) { node.text }
        }
        return node.singleLineWidthPx > wPx + LINE_ROUNDING_PX
    }

    fun fitsLine(node: SceneNode, paint: LabelPaint, wPx: Float): Boolean {
        if (node.singleLineState == 0) {
            val text = node.text
            node.singleLineState = 2
            val grows = lineOf(node.lineHeight) == 0f && paint.growsFor(text, node.fontFamily)
            val oneLine = node.singleLine || node.maxLines == 1
            if (text.indexOf('\n') < 0 && (!oneLine || text.indexOf('\r') < 0)) {
                val tw = paint.measureText(text)
                if (tw <= wPx || (!oneLine && tw <= wPx + 1.5f)) {
                    // drawText takes the direction of the first letter. The layout takes the authored one, and
                    // places a line that a glyph of another font makes higher.
                    val turns = node.flags and FLAG_LAYOUT_RTL != 0 && !FIRSTSTRONG_LTR.isRtl(text, 0, text.length)
                    node.singleLineState = if (grows || turns) 3 else 1
                    node.singleLineWidthPx = tw
                }
            }
        }
        return node.singleLineState == 1
    }

    fun drawTextFast(canvas: Canvas, node: SceneNode, wPx: Float, fallbackInk: Int, scene: SceneState? = null) {
        val color = if (node.hasTextColor) node.textColor else fallbackInk
        if (node.singleLineState < 2) {
            val drawPaint = measurer.drawPaintFor(node, color)
            if (fitsLine(node, drawPaint, wPx)) {
                val left = lineLeft(node, wPx)
                val baseline = leading(node, drawPaint) - drawPaint.ascent()
                scene.drawInk(node, canvas, drawPaint, density) {
                    canvas.drawInkedLine(linesFor(scene, node, fallbackInk), left, baseline, node.singleLineWidthPx, drawPaint, density) {
                        canvas.drawText(node.text, left, baseline, drawPaint)
                    }
                }
                return
            }
        }
        val layout = obtainLayout(node, wPx, color, scene, fallbackInk) { node.text }
        val shiftPx = textLeading(node, layout)
        val save = if (shiftPx != 0f) canvas.save() else -1
        if (save >= 0) canvas.translate(0f, shiftPx)
        scene.drawInk(node, canvas, layout.paint, density) { layout.drawInked(canvas) }
        if (save >= 0) canvas.restoreToCount(save)
    }

    /** The lines that [drawTextFast] shows. [at] receives where they begin in the box of the text. */
    inline fun linesOf(
        node: SceneNode, fallbackInk: Int, scene: SceneState? = null, at: (Float, Float) -> Unit,
    ): StaticLayout {
        val edges = node.fieldHints
        val box = (if (edges == null) node.width else node.width - edges.left - edges.right).coerceAtLeast(0f) * density
        val color = if (node.hasTextColor) node.textColor else fallbackInk
        val single = node.singleLineState == 1 ||
            node.singleLineState == 0 && fitsLine(node, measurer.drawPaintFor(node, color), box)
        // A pixel more keeps a single line from wrapping. The layout can put it at either end of this width.
        val width = if (single) node.singleLineWidthPx + 1f else box
        val layout = obtainLayout(node, width, color, scene, fallbackInk) { node.text }
        at(if (single) lineLeft(node, box) - layout.getLineLeft(0) else 0f, textLeading(node, layout))
        return layout
    }

    fun lineLeft(node: SceneNode, wPx: Float): Float = when (node.textAlign) {
        1 -> ((wPx - node.singleLineWidthPx) * 0.5f).coerceAtLeast(0f)
        2 -> (wPx - node.singleLineWidthPx).coerceAtLeast(0f)
        else -> 0f
    }

    fun leading(node: SceneNode, paint: LabelPaint): Float {
        val lineHeight = drawnLine(node, paint)
        if (!lineHeight.isFinite() || lineHeight <= 0f) return 0f
        return lineLeadingShiftPx(paint.ascent(), paint.descent(), lineHeight * density)
    }

    private fun drawnLine(node: SceneNode, paint: LabelPaint): Float =
        lineOf(node.lineHeight).let { if (FONT_LINES && it == 0f) paint.normalLine(density) else it }

    internal inline fun obtainLayout(
        node: SceneNode,
        wPx: Float,
        color: Int,
        scene: SceneState? = null,
        fallbackInk: Int = color,
        content: () -> CharSequence,
    ): StaticLayout {
        val widthInt = ceil(wPx).toInt().coerceAtLeast(1)
        val cached = node.cachedLayout
        if (cached != null && node.cachedLayoutWidthPx == widthInt && (!HOVER_LOOK || cached.showsInk(color))) {
            return cached
        }
        val drawPaint = (if (INLINE_ATOMS) node.atomPaint(measurer, color) else null) ?: measurer.drawPaintFor(node, color)
        val align = when (node.textAlign) {
            1 -> Layout.Alignment.ALIGN_CENTER
            // The SDK hides the physical edges. ALIGN_OPPOSITE turns with each paragraph's direction.
            2 -> Layout.Alignment.valueOf("ALIGN_RIGHT")
            3 -> Layout.Alignment.valueOf("ALIGN_LEFT")
            else -> Layout.Alignment.ALIGN_NORMAL
        }
        val source = content()
        val plain = if (source is String) node.layoutText(source) else source
        val text = inked(plain, scene, node, fallbackInk)
        if (INLINE_CONTROLS) drawPaint.density = density
        // Without an ellipsis, setMaxLines still wraps. Give nowrap text its natural width and clip the ink.
        val lineWidth = if (node.cutsLine) {
            node.singleLineWidthPx = Layout.getDesiredWidth(text, drawPaint)
            maxOf(widthInt, ceil(node.singleLineWidthPx).toInt())
        } else if (node.singleLineState == 3) maxOf(widthInt, ceil(node.singleLineWidthPx).toInt()) else widthInt
        val line = lineOf(node.lineHeight)
        val grows = FONT_LINES && line == 0f && plain is String && drawPaint.tallGlyphs(plain, 0, plain.length) != null
        val layout = measurer.layout(
            text, drawPaint, lineWidth, if (plain is String && !grows) drawnLine(node, drawPaint) else line, node.maxLines, align, node.ellipsize,
            if (node.cutsMiddle) TextUtils.TruncateAt.MIDDLE else TextUtils.TruncateAt.END, lineRoom(node.lineHeight),
            wraps = !node.singleLine, rtl = node.flags and FLAG_LAYOUT_RTL != 0,
        )
        node.cachedLayout = layout
        node.cachedLayoutWidthPx = widthInt
        return layout
    }

    private fun uniformRadius(n: SceneNode): Boolean =
        n.radiiY == null && n.radiusTL == n.radiusTR && n.radiusTR == n.radiusBR && n.radiusBR == n.radiusBL

    fun outerRadii(n: SceneNode): FloatArray = n.radii(tmpRadii, density)

    fun clipCorners(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float) {
        canvas.clipPath(roundPath(node, wPx, hPx))
    }

    fun roundPath(n: SceneNode, wPx: Float, hPx: Float): BoxPath {
        tmpPath.rewind()
        tmpPath.addRoundRect(0f, 0f, wPx, hPx, outerRadii(n), Path.Direction.CW)
        return tmpPath
    }
}

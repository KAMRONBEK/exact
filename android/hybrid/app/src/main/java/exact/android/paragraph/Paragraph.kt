package exact.android

import android.graphics.Canvas
import android.text.Layout
import android.text.Spannable
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextPaint
import android.text.style.LineHeightSpan
import android.text.style.MetricAffectingSpan
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.TreeMap

internal const val INLINE_PARAGRAPHS = true

internal inline fun CharSequence.visitInlinePaints(start: Int, end: Int, visit: (TextPaint, Int, Int) -> Unit): Boolean {
    if (this !is Spanned) return false
    val runs = getSpans(start, end, InlineStyle::class.java)
    for (run in runs) visit(run.style, maxOf(start, getSpanStart(run)), minOf(end, getSpanEnd(run)))
    return runs.isNotEmpty()
}

internal fun CharSequence.hasInlineGap(): Boolean =
    this is Spanned && getSpans(0, length, InlineStyle::class.java).any { it.style.hasLineGap }

internal fun CharSequence.inlinePaintAt(at: Int): TextPaint? =
    (this as? Spanned)?.getSpans(at, at + 1, InlineStyle::class.java)?.firstOrNull()?.style

internal fun CharSequence.nextInlineChange(at: Int): Int =
    (this as? Spanned)?.nextSpanTransition(at, length, InlineStyle::class.java) ?: length

/** Whether a run has a font of another height than [strut], the text's own. */
internal fun CharSequence.mixesHeights(strut: TextPaint): Boolean {
    val own = strut.fontMetricsInt
    return this is Spanned && getSpans(0, length, InlineStyle::class.java).any {
        val run = it.style.fontMetricsInt
        run.ascent != own.ascent || run.descent != own.descent
    }
}

/** Gives the line at [index], the last that shows, its height in [whole], the same text without an ellipsis. */
internal fun Spannable.keepLastLine(whole: Layout, index: Int) {
    if (whole.lineCount <= index + 1) return
    val first = whole.getLineStart(index)
    val ascent = whole.getLineAscent(index)
    val descent = whole.getLineDescent(index)
    val height = LineHeightSpan { _, start, _, _, _, metrics ->
        if (start == first) {
            metrics.ascent = ascent
            metrics.descent = descent
            metrics.top = ascent
            metrics.bottom = descent
        }
    }
    setSpan(height, 0, length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
}

/** The room of a run's language tag, which zeros fill (`exact_schema::Language`). */
private const val LANGUAGE_BYTES = 11

internal class PlanTextMeasurer(density: Float, fonts: ExactFontRegistry?, shaper: Any?) :
    TextMeasurer(density, fonts, shaper) {
    fun measureRuns(
        text: String,
        fontSize: Float,
        fontWeight: Int,
        fontFamily: Int,
        italic: Boolean,
        lineHeight: Float,
        spacingDp: Float,
        tabularNums: Boolean,
        maxWidth: Float,
        maxLines: Int,
        out: FloatArray,
        runs: ByteArray?,
    ) {
        if (runs == null || text.isEmpty()) {
            measure(text, fontSize, fontWeight, fontFamily, italic, lineHeight, spacingDp, tabularNums, maxWidth, maxLines, out)
            return
        }
        if (TEXT_LANGUAGE && runs.size == LANGUAGE_BYTES) {
            inLanguage(ByteBuffer.wrap(runs).language()).measure(
                text, fontSize, fontWeight, fontFamily, italic, lineHeight, spacingDp, tabularNums, maxWidth, maxLines, out,
            )
            return
        }
        val paint = paintFor(fontSize, fontWeight, fontFamily, italic, tabularNums, spacingDp)
        val styled = styledText(text, runs, if (isMinContent(maxWidth)) Float.POSITIVE_INFINITY else maxWidth)
        val width = offerPx(maxWidth, styled, paint)
        measureLines(styled, paint, width, lineOf(lineHeight), maxLines, out, isMinContent(maxWidth), lineRoom(lineHeight))
    }

    private fun styledText(text: String, runs: ByteArray, maxWidth: Float): Spannable {
        val result = if (INLINE_ATOMS) SpannableStringBuilder() else SpannableString(text)
        val buf = ByteBuffer.wrap(runs).order(ByteOrder.LITTLE_ENDIAN)
        var start = 0
        while (buf.hasRemaining()) {
            val end = buf.int
            val size = buf.float
            val weight = buf.short.toInt() and 0xFFFF
            val family = buf.short.toInt() and 0xFFFF
            val italic = buf.get().toInt() != 0
            val tabular = buf.get().toInt() != 0
            val spacing = buf.float
            val measurer = if (TEXT_LANGUAGE) inLanguage(buf.language()) else this
            val paint = measurer.paintFor(size, weight, family, italic, tabular, spacing)
            if (INLINE_ATOMS) {
                (result as SpannableStringBuilder).appendMeasured(text.substring(start, end), paint, offerPx(maxWidth, "", paint), density)
            } else if (end > start) result.setSpan(InlineStyle(paint), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            start = end
        }
        return result
    }

    private fun ByteBuffer.language(): String {
        val bytes = ByteArray(LANGUAGE_BYTES).also { get(it) }
        return String(bytes, Charsets.US_ASCII).trimEnd('\u0000')
    }
}

internal class InlineStyle(val style: LabelPaint, private val background: Int = 0) : MetricAffectingSpan() {
    private var showsLetters = true
    private var showsBackground = true

    companion object {
        /** Draw the backgrounds of the runs, then what [between] draws, then their letters. */
        fun drawApart(layout: Layout, canvas: Canvas, letters: (() -> Unit)? = null, between: () -> Unit) {
            val text = layout.text as Spanned
            val runs = text.getSpans(0, text.length, InlineStyle::class.java)
            fun show(backgrounds: Boolean, letters: Boolean) {
                for (run in runs) {
                    run.showsBackground = backgrounds
                    run.showsLetters = letters
                }
                if (INLINE_ATOMS) text.showPills(backgrounds, letters)
            }
            show(backgrounds = true, letters = false)
            layout.draw(canvas)
            between()
            show(backgrounds = false, letters = true)
            if (letters == null) layout.draw(canvas) else letters()
            show(backgrounds = true, letters = true)
        }
    }

    override fun updateMeasureState(paint: TextPaint) {
        paint.textSize = style.textSize
        paint.letterSpacing = style.letterSpacing
        paint.typeface = style.typeface
        paint.fontFeatureSettings = style.fontFeatureSettings
        if (TEXT_LANGUAGE) paint.textLocales = style.textLocales
    }

    override fun updateDrawState(paint: TextPaint) {
        updateMeasureState(paint)
        paint.color = if (showsLetters) style.color else 0
        paint.bgColor = if (showsBackground) background else 0
        if (TEXT_DECORATION) {
            paint.isUnderlineText = style.isUnderlineText
            paint.isStrikeThruText = style.isStrikeThruText
        }
    }
}

/**
 * Inline leaves have no layout boxes. The paragraph owns both their paint and their spoken text.
 * Each leaf comes with the nearest background inside the paragraph, whose own box paints the rest.
 */
internal fun SceneState.textRuns(
    node: SceneNode, accessible: Boolean, background: Int = 0, visit: (SceneNode, Int) -> Unit,
) {
    if (node.kind != KIND_TEXT || node.isCovered || (accessible && (node.isAxHidden || node.inert))) return
    if (node.children.isEmpty()) {
        if (node.text.isNotEmpty()) visit(node, background)
        return
    }
    for (id in if (PAINT_ORDER) node.readingChildren else node.children) {
        val run = nodes[id] ?: continue
        textRuns(run, accessible, if (run.bgColor ushr 24 != 0) run.bgColor else background, visit)
    }
}

internal fun SceneState.paragraphText(node: SceneNode, accessible: Boolean): String =
    if (node.children.isEmpty()) node.text
    else buildString { textRuns(node, accessible) { run, _ -> append(run.text) } }

internal fun SceneNode.paragraphInk(inherited: Int): Int = if (hasTextColor) textColor else inherited

private fun SceneState.paintsRuns(node: SceneNode): Boolean {
    for (id in node.children) {
        val run = nodes[id] ?: continue
        if (run.bgColor ushr 24 != 0 || INLINE_ATOMS && run.hasPills || paintsRuns(run)) return true
    }
    return false
}

/** One colour of each run, under the UTF-8 offset where the run ends in the glyphs' source. */
private fun SceneState.runColors(paragraph: SceneNode, color: (SceneNode, Int) -> Int): TreeMap<Int, Int> {
    val ends = TreeMap<Int, Int>()
    var end = 0
    textRuns(paragraph, accessible = false) { run, background ->
        end += run.text.encodeToByteArray().size
        ends[end] = color(run, background)
    }
    return ends
}

/** The backgrounds of the runs, or null when none is painted. */
internal fun SceneState.runBackgrounds(paragraph: SceneNode): TreeMap<Int, Int>? =
    if (paintsRuns(paragraph)) runColors(paragraph) { _, background -> background } else null

/** The text colours of the runs, or null when all have the paragraph's [ink]. */
internal fun SceneState.runInks(paragraph: SceneNode, ink: Int): TreeMap<Int, Int>? {
    if (paragraph.children.isEmpty()) return null
    var differs = false
    textRuns(paragraph, accessible = false) { run, _ -> if (run.paragraphInk(ink) != ink) differs = true }
    return if (differs) runColors(paragraph) { run, _ -> run.paragraphInk(ink) } else null
}

/** Draw a paragraph with the selection of [view], or only lay it out without a [canvas]. */
internal fun CanvasPrimitives.drawParagraph(
    canvas: Canvas?, scene: SceneState, node: SceneNode, width: Float, ink: Int, view: ExactCanvasView? = null,
) {
    val color = node.paragraphInk(ink)
    val layout = obtainLayout(node, width, color) {
        val text = SpannableStringBuilder()
        scene.textRuns(node, accessible = false) { run, background ->
            val letters = run.paragraphInk(color)
            val start = text.length
            if (!INLINE_ATOMS || !appendAtoms(text, node, run, letters, background, width)) {
                val paint = measurer.drawPaintFor(run, letters)
                text.append(node.layoutText(run.text), InlineStyle(paint, background), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            if (LINE_INKS) {
                val lines = scene.lineInksOf(run, color, density) {
                    val paint = measurer.drawPaintFor(it, color)
                    paint.underlinePosition to paint.underlineThickness()
                }
                text.inkLines(lines, start, background, density)
            }
        }
        text
    }
    if (canvas == null) return
    if (INLINE_ATOMS) view?.readyPills(layout)
    if (TEXT_SELECTION && view != null) {
        // The platform draws the background of a run together with its letters, above any highlight.
        if (scene.highlights(view, node) && scene.paintsRuns(node)) {
            return InlineStyle.drawApart(layout, canvas, letters = { layout.drawInked(canvas) }) {
                scene.drawHighlight(view, canvas, node, shaped = false)
            }
        }
        scene.drawHighlight(view, canvas, node, shaped = false)
    }
    layout.drawInked(canvas)
}

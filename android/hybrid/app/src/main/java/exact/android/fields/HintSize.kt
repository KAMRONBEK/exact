package exact.android

import android.graphics.Paint
import android.text.SpannableString
import android.text.Spanned
import android.text.TextPaint
import android.text.style.LineHeightSpan
import android.text.style.MetricAffectingSpan
import kotlin.math.roundToInt

internal const val HINT_SIZE = true

internal open class HintLines : FieldLengthHints() {
    var hintLineHeight = 0f
    var hintChoices = false
}

internal fun hintPitch(line: Float, density: Float): Int =
    if (line > 0f) (line * density).roundToInt().coerceAtLeast(1) else 0

/** TextView adds its own extra spacing between lines but never below the last one. */
internal fun hintAdvance(pitch: Int, extra: Int, last: Boolean): Int =
    if (last) pitch else pitch - extra

internal val SceneNode.hintSize: Int get() = (fieldHints?.traits ?: 0) ushr 25

private class HintSize(
    val pixels: Float,
    private val editor: TextPaint,
    val multiline: Boolean,
    val fixedPitch: Boolean,
    val growingPitch: Int?,
    val editorPitch: Int,
    private val density: Float,
) : MetricAffectingSpan(), LineHeightSpan {
    private val metrics = if (growingPitch != null) Paint.FontMetricsInt() else null

    private var above = 0
    private var extra = 0

    override fun updateDrawState(paint: TextPaint) { paint.textSize = pixels }
    override fun updateMeasureState(paint: TextPaint) {
        paint.textSize = pixels
        if (metrics == null) return
        paint.getFontMetricsInt(metrics)
        above = 0
        extra = 0
        if (FONT_LINES && growingPitch == 0 && paint.hasLineGap) {
            val hint = paint.editorGap(density)
            val field = editor.editorGap(density)
            above = hint.first - field.first
            extra = hint.second - field.second
        }
    }

    override fun chooseHeight(
        text: CharSequence, start: Int, end: Int, spanstartv: Int, v: Int, fm: Paint.FontMetricsInt,
    ) {
        if (growingPitch != null && metrics != null) {
            // StaticLayout includes the editor's metrics even when the span covers the whole line.
            fm.ascent = metrics.ascent - above
            fm.descent = metrics.descent - above
            fm.top = metrics.top - above
            fm.bottom = metrics.bottom - above
            val last = end == text.length
            if (growingPitch > 0) {
                if (growingPitch < fm.descent - fm.ascent) {
                    LineHeightSpan.Standard(growingPitch).chooseHeight(text, start, end, spanstartv, v, fm)
                }
                val spacing = (editorPitch - editor.layoutAdvancePx(editorPitch)).coerceAtLeast(0)
                fm.descent = fm.ascent + hintAdvance(growingPitch, spacing, last)
            } else if (!last) {
                fm.descent += extra
            }
            return
        }
        // Share the editor's baseline unless a wrapped hint needs taller lines.
        if (!multiline || pixels <= editor.textSize) {
            editor.getFontMetricsInt(fm)
        } else if (fixedPitch) {
            // TextView adds the authored spacing relative to the editor's natural height.
            // Keep the hint's first baseline and give each line that same natural height.
            val ascent = fm.ascent
            editor.getFontMetricsInt(fm)
            fm.descent += ascent - fm.ascent
            fm.ascent = ascent
        }
    }
}

// The fixed layout width is current even before Android measures a resized editor.
private fun ExactFieldHost.FieldBinding.fitHint(words: String, pixels: Float): String {
    val width = bounds.width - view.compoundPaddingLeft - view.compoundPaddingRight
    val paint = if (pixels == 0f) view.paint else Paint(view.paint).apply { textSize = pixels }
    var last = ""
    for (word in words.lineSequence()) {
        if (word.isEmpty()) continue
        if (paint.measureText(word) <= width) return word
        last = word
    }
    return last
}

internal fun ExactFieldHost.FieldBinding.syncHintSize(node: SceneNode, density: Float) {
    val size = node.hintSize
    val pixels = size * density
    val multiline = node.isFieldMultiline || node.isVerticalInput
    val fixedPitch = multiline && lineOf(node.lineHeight) > 0f
    val editorPitch = hintPitch(lineOf(node.lineHeight), density)
    val growingPitch = if (node.growsWithContent) hintPitch(lineOf(node.fieldHints?.hintLineHeight ?: 0f), density) else null
    val choices = node.fieldHints?.hintChoices == true
    val next = if (choices) fitHint(node.placeholder, pixels) else node.placeholder
    if (hint == next) {
        // Plain hints sync before traits change. Lists sync after padding and need the installed span.
        if (!choices && size == 0 && fieldHints ushr 25 == 0) return
        val current = (view.hint as? Spanned)?.getSpans(0, 0, HintSize::class.java)?.firstOrNull()
        if (size == 0 && current == null) return
        if (current != null && current.pixels == pixels && current.multiline == multiline &&
            current.fixedPitch == fixedPitch && current.growingPitch == growingPitch && current.editorPitch == editorPitch
        ) return
    }
    hint = next
    view.hint = if (size == 0 || hint.isEmpty()) hint else SpannableString(hint).apply {
        val span = HintSize(pixels, view.paint, multiline, fixedPitch, growingPitch, editorPitch, density)
        setSpan(span, 0, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

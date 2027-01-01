package exact.android

import android.graphics.Paint
import android.text.SpannableString
import android.text.Spanned
import android.text.TextPaint
import android.text.style.LineHeightSpan
import android.text.style.MetricAffectingSpan

internal const val HINT_SIZE = true

private class HintSize(
    val pixels: Float,
    private val editor: TextPaint,
    val multiline: Boolean,
    val fixedPitch: Boolean,
) : MetricAffectingSpan(), LineHeightSpan {
    override fun updateDrawState(paint: TextPaint) { paint.textSize = pixels }
    override fun updateMeasureState(paint: TextPaint) { paint.textSize = pixels }

    override fun chooseHeight(
        text: CharSequence, start: Int, end: Int, spanstartv: Int, v: Int, fm: Paint.FontMetricsInt,
    ) {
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

internal fun ExactFieldHost.FieldBinding.syncHintSize(node: SceneNode, density: Float) {
    val size = (node.fieldHints?.traits ?: 0) ushr 25
    val pixels = size * density
    val multiline = node.isFieldMultiline
    val fixedPitch = multiline && lineOf(node.lineHeight) > 0f
    if (hint == node.placeholder) {
        if (size == 0 && fieldHints ushr 25 == 0) return
        val current = (view.hint as? Spanned)?.getSpans(0, 0, HintSize::class.java)?.firstOrNull()
        if (current != null && current.pixels == pixels && current.multiline == multiline &&
            current.fixedPitch == fixedPitch
        ) return
    }
    hint = node.placeholder
    view.hint = if (size == 0 || hint.isEmpty()) hint else SpannableString(hint).apply {
        setSpan(HintSize(pixels, view.paint, multiline, fixedPitch), 0, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

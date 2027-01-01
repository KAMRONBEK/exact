package exact.android

import android.content.res.AssetManager
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.text.Layout
import android.text.Spannable
import android.text.TextPaint
import android.widget.EditText
import android.widget.TextView

internal const val FONT_LINES = false
typealias LabelPaint = TextPaint
internal fun LabelPaint.normalLine(density: Float): Float = 0f
internal class LineBox(val above: Int, val below: Int)
internal val TextPaint.hasLineGap: Boolean get() = false
internal fun TextPaint.editorGap(density: Float) = 0 to 0
internal fun TextPaint.lineBox(density: Float): LineBox = LineBox(0, 0)
internal class LineBoxes(val baseline: Int, val bottom: Int)
internal fun Layout.placedLines(): LineBoxes? = null
internal inline fun placeLines(text: Spannable, paint: TextPaint, density: Float, end: () -> Int) = false
internal inline val TextView.linePitchPx: Int get() = lineHeight
internal inline fun TextView.lastLineRoom(layout: Layout) = 0
internal inline fun EditText.keepTallLines(change: () -> Unit) = change()
internal inline fun measureEditor(
    text: CharSequence, paint: TextPaint, density: Float, width: Int, gap: Float, out: FloatArray,
) {}
internal fun syncFontLines(node: SceneNode, edit: TextView, density: Float, room: Int): Int {
    if (node.growsWithContent) return 0
    val line = lineOf(node.lineHeight)
    val add = (edit.paint.fixedLineSpacing(line, density) + room).toFloat()
    if (edit.lineSpacingExtra != add) edit.setLineSpacing(add, 1f)
    if (edit.isFallbackLineSpacing != (line == 0f)) edit.isFallbackLineSpacing = line == 0f
    return 0
}

/**
 * Zero-cost stub linked when an Android APK uses no `font-family` or bundled fonts (`P9`).
 */
@Suppress("UNUSED_PARAMETER")
class ExactFontRegistry(assets: AssetManager) {
    fun assetPathForFamily(familyName: String, weight: Int = 400, italic: Boolean = false): String? = null

    fun resolveTypeface(fontFamily: Int, weight: Int, italic: Boolean, size: Int): Typeface {
        val clamped = weight.coerceIn(100, 900)
        val base = when (fontFamily) {
            3, 4 -> Typeface.SERIF
            5, 6 -> Typeface.MONOSPACE
            else -> Typeface.SANS_SERIF
        }
        return Typeface.create(base, clamped, italic)
    }

    fun resolveTypefaceByName(familyName: String, weight: Int, italic: Boolean, size: Int? = null): Typeface? = null

    fun resolveStackKeyTypeface(stackKey: String, weight: Int, italic: Boolean, size: Int): Typeface? = null

    fun resolveApi31Font(faceKey: String): Font? = null
}

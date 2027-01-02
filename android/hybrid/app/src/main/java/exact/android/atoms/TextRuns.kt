package exact.android

import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.style.StrikethroughSpan
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64
import kotlin.math.ceil

internal const val INLINE_ATOMS = true

private const val TAIL_MAGIC = 0x4D4F5441

/** One style of a Markdown text and the number of UTF-16 units that have it. */
internal class TextRun(buf: ByteBuffer) {
    val length = buf.int
    val size = buf.float
    val weight = buf.int
    val family = buf.int
    val italic = buf.int != 0
    val numeric = buf.int
    val decoration = buf.int

    fun paint(node: SceneNode, measurer: TextMeasurer, ink: Int): LabelPaint = measurer.drawPaintFor(
        SceneNode(0).also {
            it.fontSize = size
            it.fontWeight = weight
            it.fontFamily = family
            it.letterSpacing = node.letterSpacing
            it.textFlags = (numeric and 1) or (if (italic) 2 else 0) or (decoration and node.lineInks.plain shl 2)
            if (TEXT_LANGUAGE) it.language = node.language
        },
        ink,
    )

    /** The paint of a text that has no other run, and so no span for the line through it. */
    fun paintAlone(node: SceneNode, measurer: TextMeasurer, ink: Int): LabelPaint {
        val style = paint(node, measurer, ink)
        if (TEXT_DECORATION || decoration and node.lineInks.plain and 2 == 0) return style
        return LabelPaint(0).apply {
            set(style)
            isStrikeThruText = true
        }
    }
}

internal fun textRuns(wire: String): List<TextRun> {
    val bytes = ByteBuffer.wrap(Base64.getDecoder().decode(wire)).order(ByteOrder.LITTLE_ENDIAN)
    return buildList { while (bytes.hasRemaining()) add(TextRun(bytes)) }
}

internal fun SpannableStringBuilder.appendPiece(piece: String, style: LabelPaint, ground: Int = 0) {
    if (piece.isNotEmpty()) append(piece, InlineStyle(style, ground), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}

internal fun SpannableStringBuilder.appendRun(piece: String, run: TextRun, style: LabelPaint, ground: Int = 0) {
    val start = length
    appendPiece(piece, style, ground)
    if (!TEXT_DECORATION && run.decoration and 2 != 0) {
        setSpan(StrikethroughSpan(), start, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

internal fun SceneState.readAtoms(buf: ByteBuffer) {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != TAIL_MAGIC) return
    buf.int
    repeat(buf.int) { nodes[buf.int]?.let { setAtoms(it, null) } }
    repeat(buf.int) {
        val node = nodes[buf.int]
        val dark = buf.get().toInt() != 0
        val wire = readUtf8(buf)
        if (node != null) setAtoms(node, wire, dark)
    }
}

/** The style of a text that has one run and no pills. The text's own style is not that of its run. */
internal fun SceneNode.atomPaint(measurer: TextMeasurer, ink: Int): LabelPaint? = atoms?.paint(this, measurer, ink)

/** Several runs, and lines with the height of their fonts, draw where StaticLayout puts them. */
internal fun CanvasPrimitives.textLeading(node: SceneNode, layout: StaticLayout): Float =
    if (layout.text.styled && (node.atoms != null || lineOf(node.lineHeight) == 0f)) 0f
    else leading(node, layout.paint as LabelPaint)

/** Lay out a text of several styles from [content], which takes the ink and the width in pixels. */
internal inline fun ExactCanvasView.layRuns(
    node: SceneNode, width: Float, content: (Int, Int) -> CharSequence,
): StaticLayout? {
    val wide = ceil(width).toInt().coerceAtLeast(1)
    val ink = if (node.hasTextColor) node.textColor else ink()
    val laid = node.cachedLayout
    if (laid != null && node.cachedLayoutWidthPx == wide && (!HOVER_LOOK || laid.showsInk(ink))) return null
    // The one-line drawing uses the text's own style.
    node.singleLineState = 2
    return primitives.obtainLayout(node, width, ink, scene, ink) {
        if (node.atomPaint(primitives.measurer, ink) != null) node.text else content(ink, wide)
    }
}

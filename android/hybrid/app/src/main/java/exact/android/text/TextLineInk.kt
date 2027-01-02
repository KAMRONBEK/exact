package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextPaint
import android.text.style.CharacterStyle
import java.nio.ByteBuffer
import java.util.TreeMap
import kotlin.math.max
import kotlin.math.roundToInt

internal const val LINE_INKS = true

/**
 * The colours of the lines of a text, and how far the top of the underline is below the baseline, in dp. Zero is a line
 * in the colour of the letters. Their paint draws it, unless [offset] is a number: the paint has no place for one.
 * [again] is set where a text around this one has an underline too, and [around] has those underlines, outermost first.
 * [apart] marks a break in the underline's flow. For a strike, [strikeStart] is 1 for another strike and 2 for a break.
 */
internal data class LineInks(
    val underline: Int, val through: Int, val offset: Float = Float.NaN, val again: Boolean = false,
    val around: List<OuterLine> = emptyList(), val apart: Boolean = false,
    val strikeStart: Int = 0, val strikes: List<OuterLine> = emptyList(),
) {
    // A run without a line of its own draws the nearest owner's line just once, with that owner's font.
    val inherited get() = around.isNotEmpty() && !again
    val inheritedStrike get() = strikes.isNotEmpty() && strikeStart == 0
    val strikeInk get() = if (inheritedStrike) 0 else through
    fun underlineInk(letters: Int) = when {
        inherited -> 0
        underline == 0 && !offset.isNaN() -> letters
        else -> underline
    }
}

/** A line of a text around a run. Its [top] is that far below the baseline, in pixels. */
internal data class OuterLine(val ink: Int, val top: Float, val thickness: Float)

open class LineInkNode : LanguageNode() {
    internal var lineInks: LineInks? = null
}

/** The lines that the paint of the letters draws, as in bits 2 and 3 of the text's flags. */
internal val LineInks?.plain: Int
    get() = this?.let { (if (!it.inherited && it.underlineInk(1) == 0) 1 else 0) or (if (it.through == 0 && !it.inheritedStrike) 2 else 0) } ?: 3

/** Where the underline begins below the baseline, in pixels, when the font puts it at [font]. */
internal fun LineInks?.underlineAt(font: Float, density: Float): Float =
    this?.offset?.takeIf { !it.isNaN() }?.let { it * density } ?: font

/** Read what follows the language of a text. Bit 4 of the alignment announces it, bit 3 is [LineInks.again] and bit 2 [LineInks.apart]. */
internal fun SceneNode.readLineInks(buf: ByteBuffer) {
    lineInks = if (textAlign and 0x10 != 0) {
        val under = buf.int
        val through = buf.int
        val offset = buf.float
        val starts = if (textAlign and 12 == 12) buf.get().toInt() else textAlign and 12
        LineInks(under, through, offset, again = starts and 8 != 0, apart = starts and 4 != 0, strikeStart = starts shr 5)
    } else null
    textAlign = textAlign and 3
}

private val SceneNode.underlined get() = textFlags and 4 != 0 || lineInks?.underlineInk(1).let { it != null && it != 0 }

private val SceneNode.struck get() = textFlags and 8 != 0 || (lineInks?.through ?: 0) != 0

/** The outer lines of a run, with each owner's colour and font metrics. */
internal fun SceneState.lineInksOf(
    run: SceneNode, ink: Int, density: Float, font: (SceneNode, Boolean) -> Pair<Float, Float>,
): LineInks? {
    fun lines(strike: Boolean): List<OuterLine> {
        if (!(if (strike) run.struck else run.underlined)) return emptyList()
        val owner = lineOwner(run, strike)
        var text = if (owner === run) outerLineOf(owner, strike) ?: return emptyList() else owner
        val around = ArrayDeque<OuterLine>()
        while (true) {
            val inks = text.lineInks
            val (place, thickness) = font(text, strike)
            val colour = (if (strike) inks?.through else inks?.underline)?.takeIf { it != 0 } ?: letters(text, ink)
            around.addFirst(OuterLine(colour, if (strike) place else inks.underlineAt(place, density), thickness))
            text = outerLineOf(text, strike) ?: break
        }
        return around
    }
    val under = lines(false)
    val strikes = lines(true)
    if (under.isEmpty() && strikes.isEmpty()) return run.lineInks
    return (run.lineInks ?: LineInks(0, 0)).copy(around = under, strikes = strikes)
}

private fun SceneState.around(text: SceneNode, strike: Boolean): SceneNode? =
    nodes[text.parentId]?.takeIf { if (strike) it.struck else it.underlined }

internal fun SceneState.lineOwner(text: SceneNode, strike: Boolean = false): SceneNode {
    var owner = text
    while (owner.lineInks?.let { if (strike) it.strikeStart != 0 else it.again || it.apart } != true) {
        owner = around(owner, strike) ?: break
    }
    return owner
}

internal fun SceneState.outerLineOf(owner: SceneNode, strike: Boolean = false): SceneNode? {
    val inks = owner.lineInks ?: return null
    val again = if (strike) inks.strikeStart == 1 else inks.again
    return if (again) around(owner, strike)?.let { lineOwner(it, strike) } else null
}

/** The colour of the letters of [text]. */
internal fun SceneState.letters(text: SceneNode, ink: Int): Int =
    generateSequence(text) { nodes[it.parentId] }.find { it.hasTextColor }?.textColor ?: ink

/**
 * Two colours cannot be on one paint, so each line is drawn alone, in a pass that hides the letters.
 * The backgrounds of the runs go below a coloured underline, so they have a pass of their own too.
 */
private enum class Pass { ALL, BACKGROUNDS, UNDERLINE, LETTERS, THROUGH }

private class LineInkSpan(
    private val inks: LineInks?, val onBackground: Boolean, private val density: Float,
) : CharacterStyle() {
    var pass = Pass.ALL

    /** A pass draws each outer line in turn before the run’s own. */
    var level = 0
    fun outer(pass: Pass) = if (pass == Pass.THROUGH) inks?.strikes else inks?.around
    fun levels(pass: Pass) = (outer(pass)?.size ?: 0) + if (ink(pass) != 0) 1 else 0

    /** The colour of the text's own line that a pass draws, or zero, where the letters have the colour [letters]. */
    fun ink(pass: Pass, letters: Int = 1) = when (pass) {
        Pass.UNDERLINE -> inks?.underlineInk(letters) ?: 0
        Pass.THROUGH -> inks?.strikeInk ?: 0
        else -> 0
    }

    override fun updateDrawState(paint: TextPaint) {
        if (inks?.inherited == true) paint.isUnderlineText = false
        if (inks?.inheritedStrike == true) paint.isStrikeThruText = false
        if (pass == Pass.ALL) return
        if (pass != Pass.BACKGROUNDS) paint.bgColor = 0
        if (pass == Pass.LETTERS) return
        val outer = outer(pass)?.getOrNull(level)
        val ink = outer?.ink ?: if (level < levels(pass)) ink(pass, paint.color) else 0
        paint.color = 0
        paint.isUnderlineText = false
        paint.isStrikeThruText = false
        // Hidden letters would still cast a blurred shadow.
        paint.clearShadowLayer()
        paint.underlineColor = ink
        paint.underlineThickness = outer?.thickness ?: paint.underlineThickness()
        // The platform draws a line in a colour of its own at the underline's place from the shifted baseline.
        val font = paint.underlinePosition
        val place = outer?.top
            ?: if (pass == Pass.THROUGH) paint.strikeThruPosition else inks.underlineAt(font, density)
        paint.baselineShift += (place - font).roundToInt()
    }
}

/** Mark the text from [start] with the look of its lines. It stands on [background]. */
internal fun SpannableStringBuilder.inkLines(inks: LineInks?, start: Int, background: Int, density: Float) {
    if (start >= length) return
    setSpan(LineInkSpan(inks, background != 0, density), start, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}

/** The text of a label, marked with the colours of its lines. The runs of a paragraph have marks of their own. */
internal fun CanvasPrimitives.inked(
    text: CharSequence, scene: SceneState?, node: SceneNode, ink: Int,
): CharSequence {
    if (node.children.isNotEmpty()) return text
    val lines = linesFor(scene, node, ink) ?: return text
    return SpannableStringBuilder.valueOf(text).also { it.inkLines(lines, 0, 0, density) }
}

/** Whether a laid out text has more than the marks of [inked], which leave its lines as they are. */
internal val CharSequence.styled: Boolean
    get() = this is Spanned && getSpans(0, length, Any::class.java).any { it !is LineInkSpan }

/** Draw a laid out text over its coloured underlines and below the coloured lines through it. */
internal fun Layout.drawInked(canvas: Canvas) {
    val text = text as? Spanned ?: return draw(canvas)
    val spans = text.getSpans(0, text.length, LineInkSpan::class.java)
    fun draw(pass: Pass, level: Int = 0) {
        for (span in spans) {
            span.pass = pass
            span.level = level
        }
        if (INLINE_ATOMS) text.hidePills(pass != Pass.ALL && pass != Pass.LETTERS)
        draw(canvas)
        for (span in spans) span.pass = Pass.ALL
        if (INLINE_ATOMS) text.hidePills(false)
    }
    val levels = spans.maxOfOrNull { it.levels(Pass.UNDERLINE) } ?: 0
    val apart = levels > 0 && spans.any { it.onBackground }
    if (apart) draw(Pass.BACKGROUNDS)
    for (level in 0 until levels) draw(Pass.UNDERLINE, level)
    draw(if (apart) Pass.LETTERS else Pass.ALL)
    val strikes = spans.maxOfOrNull { it.levels(Pass.THROUGH) } ?: 0
    for (level in 0 until strikes) draw(Pass.THROUGH, level)
}

/** The colours of the lines of each run, under the UTF-8 offset where the run ends in the glyphs' source. */
internal fun SceneState.runLineInks(
    text: SceneNode, ink: Int, density: Float, font: (SceneNode, Boolean) -> Pair<Float, Float>,
): TreeMap<Int, LineInks?>? {
    val inks = TreeMap<Int, LineInks?>()
    var end = 0
    fun add(run: SceneNode) {
        end += run.text.encodeToByteArray().size
        inks[end] = lineInksOf(run, ink, density, font)
    }
    if (text.children.isEmpty()) add(text) else textRuns(text, accessible = false) { run, _ -> add(run) }
    return inks.takeIf { it.values.any { ink -> ink != null } }
}

/** Drop the layouts and recordings that show the lines around [box], after one of them changed or [box] moved. */
internal fun SceneState.invalidateUnderlines(box: SceneNode) {
    if (!box.underlined && !box.struck) return
    box.renderDirty = true
    box.cachedLayout = null
    val pending = ArrayDeque<SceneNode>()
    pending.add(box)
    var remaining = nodes.size
    while (pending.isNotEmpty() && remaining-- > 0) {
        for (child in pending.removeLast().children) {
            val node = nodes[child] ?: continue
            if ((!node.underlined && !node.struck) || node.lineInks?.apart == true || node.lineInks?.strikeStart == 2) continue
            node.renderDirty = true
            node.cachedLayout = null
            if (node.children.isNotEmpty()) pending.add(node)
        }
    }
}

internal fun CanvasPrimitives.linesFor(scene: SceneState?, node: SceneNode, ink: Int): LineInks? =
    scene?.lineInksOf(node, ink, density) { owner, strike ->
        val paint = measurer.drawPaintFor(owner, ink)
        if (strike) paint.strikeThruPosition to max(1f, paint.strikeThruThickness)
        else paint.underlinePosition to paint.underlineThickness()
    } ?: node.lineInks

internal fun LineInks?.forCaption(button: SceneNode): LineInks? {
    if (this == null || !button.isDisabled) return this
    return copy(
        underline = button.captionTint(underline),
        through = button.captionTint(through),
        strikes = strikes.map { it.copy(ink = button.captionTint(it.ink)) },
        around = around.map { it.copy(ink = button.captionTint(it.ink)) },
    )
}

/** Draw the underlines of the boxes around a straight piece of text. */
internal fun Canvas.drawOuterLines(inks: LineInks?, left: Float, right: Float, baseline: Float, paint: Paint) {
    for (line in inks?.around ?: return) drawLine(line.ink, left, baseline + line.top, right, line.thickness, paint)
}

/** Draw the lines of one straight piece of text around its letters, which [draw] draws with [paint]. */
internal inline fun Canvas.drawInkedLines(
    inks: LineInks?, left: Float, right: Float, baseline: Float, underline: Float, through: Float, thickness: Float, paint: Paint,
    draw: () -> Unit,
) {
    if (inks != null) drawLine(inks.underlineInk(paint.color), left, underline, right, thickness, paint)
    draw()
    for (line in inks?.strikes ?: return) drawLine(line.ink, left, baseline + line.top, right, line.thickness, paint)
    drawLine(inks.strikeInk, left, through, right, thickness, paint)
}

/** [paint] also has the shadow of the text, which falls from its lines too. */
internal fun Canvas.drawLine(color: Int, left: Float, top: Float, right: Float, thickness: Float, paint: Paint) {
    if (color == 0) return
    val letters = paint.color
    paint.color = color
    drawRect(left, top, right, top + thickness, paint)
    paint.color = letters
}

/** Draw the coloured lines of a text on one line, where the platform draws those in the colour of the letters. */
internal inline fun Canvas.drawInkedLine(
    inks: LineInks?, x: Float, baseline: Float, width: Float, paint: Paint, density: Float, draw: () -> Unit,
) {
    drawOuterLines(inks, x, x + width, baseline, paint)
    val restore = inks?.inherited == true && paint.isUnderlineText
    val strike = inks?.inheritedStrike == true && paint.isStrikeThruText
    if (strike) paint.isStrikeThruText = false
    if (restore) paint.isUnderlineText = false
    drawInkedLines(
        inks, x, x + width, baseline, baseline + inks.underlineAt(paint.underlinePosition, density),
        baseline + paint.strikeThruPosition, paint.underlineThickness(), paint, draw,
    )
    if (restore) paint.isUnderlineText = true
    if (strike) paint.isStrikeThruText = true
}

internal fun Paint.underlineThickness() = max(1f, underlineThickness)

package exact.android

import android.content.ClipData
import android.content.ClipDescription
import android.content.Intent
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.os.PersistableBundle
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import android.text.style.ReplacementSpan
import android.view.KeyEvent
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.widget.TextView
import exact.android.images.ImageStore
import kotlin.math.ceil
import org.json.JSONArray

internal const val PILL_TRANSFER = true
internal const val ATOM_SOURCE = "application/x-exact-atom-source"

// Android pastes every item. Keep the alternate spelling on the description of one plain item.
internal fun atomClip(label: String, source: String): ClipData {
    val types = arrayOf(ClipDescription.MIMETYPE_TEXT_PLAIN, ATOM_SOURCE)
    return ClipData(null, types, ClipData.Item(label)).apply {
        description.extras = PersistableBundle().apply { putString(ATOM_SOURCE, source) }
    }
}

internal fun View.shareLabels(label: String) {
    val send = Intent(Intent.ACTION_SEND).setType(ClipDescription.MIMETYPE_TEXT_PLAIN)
        .putExtra(Intent.EXTRA_TEXT, label)
    try {
        context.startActivity(Intent.createChooser(send, null))
    } catch (_: RuntimeException) {
        android.util.Log.w("Exact", "Android refused the share sheet. Try sharing less text.")
    }
}

internal fun View.dragLabels(label: String, source: String, state: Any? = null): Boolean {
    val shadow = TextView(context).apply {
        text = label
        maxLines = 1
        measure(View.MeasureSpec.makeMeasureSpec(resources.displayMetrics.widthPixels, View.MeasureSpec.AT_MOST), 0)
        layout(0, 0, measuredWidth, measuredHeight)
    }
    return startDragAndDrop(atomClip(label, source), View.DragShadowBuilder(shadow), state, View.DRAG_FLAG_GLOBAL)
}

internal const val ATOM_PRESS = 62

/** The first of the pills' actions, after the numbers of [CanvasAccessibility]. */
internal const val AX_ATOM = 0x02040000

/** What a pill is in the laid out text. It takes no part in its direction and a line can break beside it. */
internal const val PLACE = '￼'

/** The room beside a pill's label, in dp. An icon of -1 is as tall as the font's capitals. */
internal class AtomRoom(val inset: Float, val icon: Float, val gap: Float, val label: String) {
    companion object {
        /** Reads "inset icon gap label". */
        fun read(text: String): AtomRoom? {
            val parts = text.split(' ', limit = 4)
            // An endless length would not fit the pixels of a picture.
            val room = parts.take(3).mapNotNull { it.toFloatOrNull()?.coerceAtMost(10_000f) }
            return if (parts.size == 4 && room.size == 3) AtomRoom(room[0], room[1], room[2], parts[3]) else null
        }
    }
}

/** A pill of a Markdown text: the place of its label in the text, its paint and its source (LLP 1045.000). */
internal class Atom(
    row: JSONArray, dark: Boolean, val fontSize: Float,
    val room: AtomRoom = checkNotNull(AtomRoom.read(row.getString(2))), val name: String = row.getString(13),
) {
    val start = row.getInt(0)
    val end = start + row.getInt(1)
    val isSymbol = row.getInt(3) == 2
    /** Empty for an icon without a size, which nothing loads or draws. */
    val picture: String = if (room.icon == 0f) "" else row.getString(4)
    val source: String = row.getString(5)
    val border = row.getDouble(6).toFloat()
    val radius = row.getDouble(7).toFloat()
    val ink = colour(row, 8, dark)
    val fill = colour(row, 9, dark) ?: if (dark) 0x3D767680 else 0x1F767680
    val edge = colour(row, 10, dark)
    val underline = row.getInt(11) != 0
    val direction = row.getInt(12)

    /** For a pill that hears a press, the place of its source in the Markdown. */
    private val place = row.optJSONArray(14)?.let { it.getInt(1) to it.getInt(2) }
    val pressable get() = place != null

    /** The size to ask of a picture. It needs no measured font, so that every caller asks for the same. */
    fun pixels(density: Float) = ceil((if (room.icon < 0f) fontSize else room.icon) * density).toInt()

    fun event(metaState: Int): String {
        val (from, to) = checkNotNull(place)
        return event(metaState, from, to, source)
    }

    fun event(metaState: Int, from: Int, to: Int, token: String): String {
        val keys = intArrayOf(KeyEvent.META_SHIFT_ON, KeyEvent.META_CTRL_ON, KeyEvent.META_ALT_ON, KeyEvent.META_META_ON)
            .withIndex().sumOf { (bit, key) -> if (metaState and key != 0) 1 shl bit else 0 }
        return "$from $to $keys\n$token"
    }

    /** A pair of 0xRRGGBBAA colours, for the light and the dark scheme. */
    private fun colour(row: JSONArray, at: Int, dark: Boolean): Int? = row.optJSONArray(at)?.let {
        Integer.rotateRight(it.getLong(if (dark) 1 else 0).toInt(), 8)
    }
}

/** The styled runs of a Markdown text, and its pills in their order. */
internal class AtomText(wire: String, dark: Boolean) {
    private val runs: List<TextRun>
    val pills: List<Atom>

    init {
        runs = textRuns(wire.substringBefore('\n'))
        val sizes = HashMap<Int, Float>()
        runs.fold(0) { start, run ->
            sizes[start] = run.size
            start + run.length
        }
        val rows = wire.substringAfter('\n', "[]").let(::JSONArray)
        pills = List(rows.length()) { at ->
            val row = rows.getJSONArray(at)
            Atom(row, dark, sizes[row.getInt(0)] ?: 0f)
        }
    }

    /** The only style of a text without pills, which needs no spans. */
    fun paint(node: SceneNode, measurer: TextMeasurer, ink: Int): LabelPaint? =
        runs.singleOrNull()?.takeIf { pills.isEmpty() }?.paintAlone(node, measurer, ink)

    /** Append the runs of [text] to [styled], each on the [ground] of the element around it. */
    fun append(
        styled: SpannableStringBuilder, text: String, ground: Int,
        paintOf: (TextRun) -> LabelPaint, pillOf: (LabelPaint, Atom, String) -> AtomSpan,
    ) {
        val pills = pills.associateBy { it.start }
        val base = styled.length
        for (run in runs) {
            val start = styled.length - base
            val piece = text.substring(start, minOf(start + run.length, text.length))
            val style = paintOf(run)
            val pill = pills[start]
            if (pill != null) styled.appendPill(piece.length, pillOf(style, pill, piece))
            else styled.appendRun(piece, run, style, ground)
        }
    }
}

private fun SpannableStringBuilder.appendPill(length: Int, span: AtomSpan) {
    append(PLACE.toString().repeat(length), span, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}

/** Append a run that the engine measures. A pill's run is its place, its room and its label. */
internal fun SpannableStringBuilder.appendMeasured(piece: String, style: LabelPaint, limit: Int, density: Float) {
    val room = if (piece.startsWith(PLACE)) AtomRoom.read(piece.substring(1)) else null
    if (room == null) return appendPiece(piece, style)
    appendPill(room.label.length, AtomSpan(style, room, room.label, limit, density))
}

/** The images and symbols that an icon is drawn from. */
internal class AtomIcons(val images: ImageStore, val symbols: ExactSymbolRenderer)

/** An icon and a label that take one place in a line, no wider than the line of [limit] pixels. */
internal open class AtomSpan(
    private val style: TextPaint, private val room: AtomRoom, private val label: String, limit: Int,
    val density: Float, val atom: Atom? = null, var icons: AtomIcons? = null,
    /** The run of a paragraph that holds the pill, and the background behind it. */
    val run: SceneNode? = null, private val ground: Int = 0,
) : ReplacementSpan() {
    private val capitals = Rect().also { style.getTextBounds("H", 0, 1, it) }.height().toFloat()
    private val side = if (room.icon < 0f) capitals else room.icon * density
    private val width = ceil(style.measureText(label) + (2 * room.inset + room.gap) * density + side).toInt()
        .coerceAtMost(limit).coerceAtLeast(1)

    /** Whether the pill reads from the right. */
    var rtl = false

    /** Where the pill was last drawn in its layout, in pixels. */
    val box = RectF()

    /** Whether a pass draws only the lines of the text around the pill. */
    var hidden = false
    var showsFill = true
    var showsLabel = true

    // The font's own line, which leaves the height of the line as it is without the pill.
    override fun getSize(paint: Paint, text: CharSequence?, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int {
        if (fm != null) style.getFontMetricsInt(fm)
        return width
    }

    override fun draw(
        canvas: Canvas, text: CharSequence?, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint,
    ) {
        val atom = atom?.takeIf { !hidden } ?: return
        box.set(x, y + style.ascent() + density, x + width, y + style.descent())
        val ink = atom.ink ?: style.color
        val corner = if (atom.radius < 0f) style.textSize * 0.3f else atom.radius * density
        val radius = corner.coerceIn(0f, minOf(box.width(), box.height()) / 2)
        if (showsFill && (!BOX_SHADOWS || paint.colorFilter == null)) drawFill(canvas, atom, ink, radius, x, top, bottom)
        if (showsLabel) drawLabel(canvas, atom, ink, y, paint)
    }

    private fun drawFill(canvas: Canvas, atom: Atom, ink: Int, radius: Float, x: Float, top: Int, bottom: Int) {
        val brush = Paint(Paint.ANTI_ALIAS_FLAG)
        if (ground != 0) {
            brush.color = ground
            canvas.drawRect(x, top.toFloat(), x + width, bottom.toFloat(), brush)
        }
        brush.color = atom.fill
        canvas.drawRoundRect(box, radius, radius, brush)
        val border = atom.border * density
        if (border > 0f && box.width() > border && box.height() > border) {
            brush.style = Paint.Style.STROKE
            brush.strokeWidth = border
            brush.color = atom.edge ?: ink
            val line = RectF(box).apply { inset(border / 2, border / 2) }
            val inner = (radius - border / 2).coerceAtLeast(0f)
            canvas.drawRoundRect(line, inner, inner, brush)
        }
    }

    private fun drawLabel(canvas: Canvas, atom: Atom, ink: Int, y: Int, paint: Paint) {
        var left = box.left + room.inset * density
        var right = box.right - room.inset * density
        // A pill cut to its line can have less room than its icon asks for.
        val wide = minOf(side, right - left)
        if (wide > 0f) {
            // An icon as tall as the capitals stands on the baseline. None is taller than the pill.
            val tall = minOf(side, box.height())
            val above = (y - (capitals + tall) / 2).coerceIn(box.top, box.bottom - tall)
            if (!BOX_SHADOWS || paint.colorFilter == null) {
                drawIcon(canvas, atom, ink, if (rtl) right - wide else left, above, wide, tall)
            }
            if (rtl) right -= side + room.gap * density else left += side + room.gap * density
        }
        if (right <= left) return
        val pen = TextPaint(style)
        if (BOX_SHADOWS) {
            pen.colorFilter = paint.colorFilter
            if (paint.shadowLayerRadius > 0f) {
                pen.setShadowLayer(paint.shadowLayerRadius, paint.shadowLayerDx, paint.shadowLayerDy, paint.shadowLayerColor)
            }
        }
        pen.color = ink
        pen.isUnderlineText = atom.underline
        pen.isStrikeThruText = style.isStrikeThruText
        // The rounded width can be a fraction of a pixel less than the label's own.
        val shown = TextUtils.ellipsize(label, pen, right - left + 1f, TextUtils.TruncateAt.END).toString()
        canvas.drawText(shown, if (rtl) right - pen.measureText(shown) else left, y.toFloat(), pen)
    }

    private fun drawIcon(canvas: Canvas, atom: Atom, ink: Int, left: Float, top: Float, wide: Float, tall: Float) {
        val icons = icons ?: return
        if (atom.isSymbol) {
            val saved = canvas.save()
            canvas.translate(left, top)
            icons.symbols.draw(canvas, atom.picture, ink, wide, tall)
            canvas.restoreToCount(saved)
        } else if (atom.picture.isNotEmpty()) {
            val pixels = atom.pixels(density)
            // The pill holds its place while the picture loads. Its arrival draws the text again.
            val picture = icons.images.getOrFetch(atom.picture, pixels, pixels, FIT_CONTAIN) ?: return
            val fit = minOf(wide / picture.width, tall / picture.height)
            val (across, high) = picture.width * fit to picture.height * fit
            val (x, y) = left + (wide - across) / 2 to top + (tall - high) / 2
            canvas.drawBitmap(picture, null, RectF(x, y, x + across, y + high), Paint(Paint.FILTER_BITMAP_FLAG))
        }
    }
}

open class AtomNode : ContextNode() {
    internal var atoms: AtomText? = null
    internal var fieldAtoms: FieldAtoms? = null
}

internal open class AtomHit : ToggleHit() {
    /** The pill that takes the press. */
    var atom: Atom? = null
}

// Field tables start with a JSON array, text runs with Base64.
internal fun SceneState.setAtoms(node: SceneNode, wire: String, dark: Boolean) {
    if (wire.startsWith('[')) setFieldAtoms(node, FieldAtoms(wire, dark)) else setAtoms(node, AtomText(wire, dark))
}

private fun SceneState.setFieldAtoms(node: SceneNode, atoms: FieldAtoms) {
    removeAtoms(node)
    node.fieldAtoms = atoms
    askPictures(node)
}

private fun SceneState.askPictures(node: SceneNode) {
    for (atom in node.pictured()) {
        if (!atom.isSymbol && atom.picture.isNotEmpty()) imageNodesByUrl.getOrPut(atom.picture) { HashSet() }.add(node.id)
    }
}

/** The pills of a text, or every look that a pill of a field can have. */
private fun SceneNode.pictured(): List<Atom> = fieldAtoms?.looks(fieldFontSize) ?: atoms?.pills.orEmpty()

internal fun SceneState.setAtoms(node: SceneNode, atoms: AtomText?) {
    removeAtoms(node)
    node.atoms = atoms
    askPictures(node)
    // A run's pills are in the layout of the paragraph around it.
    var text: SceneNode? = node
    while (text?.kind == KIND_TEXT) {
        text.cachedLayout = null
        text = nodes[text.parentId]
    }
    node.singleLineState = 0
    markEnclosingRowDirty(node.id)
}

internal fun SceneState.removeAtoms(node: SceneNode) {
    for (atom in node.pictured()) {
        val users = imageNodesByUrl[atom.picture] ?: continue
        users.remove(node.id)
        if (users.isEmpty()) imageNodesByUrl.remove(atom.picture)
    }
    node.atoms = null
    node.fieldAtoms = null
}

/** Whether a press can end on one of the pills. A press on the text around them has no target. */
internal val SceneNode.hearsAtoms get() = atoms?.pills?.any { it.pressable } == true

/** The size in pixels of an icon that this text asks for, or 0 for another node. */
internal fun SceneNode.atomPicture(url: String, density: Float): Int =
    pictured().firstOrNull { !it.isSymbol && it.picture == url }?.pixels(density) ?: 0

/** The pills of a text or of the runs of a paragraph, each with the place where its run begins. */
private inline fun SceneState.eachPill(node: SceneNode, crossinline visit: (Int, Atom) -> Unit) {
    var base = 0
    textRuns(node, accessible = false) { run, _ ->
        for (pill in run.atoms?.pills.orEmpty()) visit(base, pill)
        base += run.text.length
    }
}

/** The label that holds [offset] between its ends. */
internal fun SceneState.atomAround(node: SceneNode, offset: Int): IntRange? {
    var around: IntRange? = null
    eachPill(node) { base, pill ->
        if (offset > base + pill.start && offset < base + pill.end) around = base + pill.start..base + pill.end
    }
    return around
}

/** The text of a range, with the Markdown source of each pill in the place of its label. */
internal fun SceneState.atomSource(node: SceneNode, start: Int, end: Int): String = buildString {
    val text = selectableText(node)
    var at = start
    eachPill(node) { base, pill ->
        if (base + pill.start >= start && base + pill.end <= end) {
            append(text, at, base + pill.start).append(pill.source)
            at = base + pill.end
        }
    }
    append(text, at, end)
}

/** Lay out the styled runs of a Markdown text for the drawing that follows. */
internal fun ExactCanvasView.layAtoms(node: SceneNode, width: Float) {
    if (node.atoms == null) return
    val layout = layRuns(node, width) { ink, _ ->
        SpannableStringBuilder().also { primitives.appendAtoms(it, node, node, ink, 0, width) }
    } ?: return
    readyPills(layout)
}

private fun lineLimit(width: Float) = ceil(width).toInt().coerceAtLeast(1)

/** Append the Markdown text [run] to the paragraph [node]. False for a run of another kind. */
internal fun CanvasPrimitives.appendAtoms(
    styled: SpannableStringBuilder, node: SceneNode, run: SceneNode, ink: Int, ground: Int, width: Float,
): Boolean {
    val atoms = run.atoms ?: return false
    val limit = if (node.cutsLine) Int.MAX_VALUE else lineLimit(width)
    atoms.append(styled, node.layoutText(run.text), ground, { it.paint(run, measurer, ink) }) { style, atom, label ->
        AtomSpan(style, atom.room, label, limit, density, atom, run = run, ground = ground)
    }
    return true
}

/** Give the pills of a layout what only the canvas knows. A paragraph can be laid out before it is drawn. */
internal fun ExactCanvasView.readyPills(layout: StaticLayout) {
    val text = layout.text as? Spanned ?: return
    var icons: AtomIcons? = null
    for (span in text.getSpans(0, text.length, AtomSpan::class.java)) {
        if (span.icons != null) return
        span.icons = icons ?: AtomIcons(images, symbols).also { icons = it }
        span.rtl = when (span.atom?.direction) {
            1 -> false
            2 -> true
            else -> layout.getParagraphDirection(layout.getLineForOffset(text.getSpanStart(span))) < 0
        }
    }
}

/** Draw a selected text with its highlight above the fills of its pills. False for another text, or one without pills. */
internal fun ExactCanvasView.drawSelectedPills(canvas: Canvas, node: SceneNode): Boolean {
    val layout = node.cachedLayout?.takeIf { node.hasPills && scene.highlights(this, node) } ?: return false
    InlineStyle.drawApart(layout, canvas, letters = {
        scene.drawInk(node, canvas, layout.paint, density) { layout.drawInked(canvas) }
    }) { scene.drawHighlight(this, canvas, node, shaped = false) }
    return true
}

internal val SceneNode.hasPills get() = !atoms?.pills.isNullOrEmpty()

/** Show the fills of the pills in a layout, their labels, or both. */
internal fun Spanned.showPills(fills: Boolean, labels: Boolean) {
    for (span in getSpans(0, length, AtomSpan::class.java)) {
        span.showsFill = fills
        span.showsLabel = labels
    }
}

internal fun Spanned.hidePills(hidden: Boolean) {
    for (span in getSpans(0, length, AtomSpan::class.java)) span.hidden = hidden
}

/** Whether the point, in dp of the text's box, is on a pill that hears a press. The pill keeps it from the text. */
internal fun CanvasHitResult.pressAtom(node: SceneNode, sx: Float, sy: Float, x: Float, y: Float, height: Float): Boolean {
    if (node.atoms == null && node.children.isEmpty() || node.isDisabled || node.isPointerNone) return false
    val text = node.cachedLayout?.text as? Spanned ?: return false
    val left = node.fieldHints?.left ?: 0f
    val top = node.fieldHints?.top ?: 0f
    val span = text.getSpans(0, text.length, AtomSpan::class.java).firstOrNull {
        it.atom?.pressable == true && it.box.contains((x - left) * it.density, (y - top) * it.density)
    } ?: return false
    val run = span.run ?: node
    if (run.isDisabled || run.inert || run.isPointerNone) return false
    val scale = span.density
    val boxX = span.box.left / scale + left
    val boxY = span.box.top / scale + top
    press(run, sx + boxX, sy + boxY, x - boxX, y - boxY, span.box.height() / scale)
    pressableW = span.box.width() / scale
    pressableBoxX = boxX
    pressableBoxY = boxY
    atom = span.atom
    hitAny = true
    if (run !== node) include(run, x - boxX, y - boxY, pressableH)
    include(node, x, y, height)
    return true
}

internal fun ExactCanvasView.pressAtom(id: Int, atom: Atom, metaState: Int) = commitGesture(id, ATOM_PRESS, atom.event(metaState))

/**
 * The pills that a screen reader reaches at [node], numbered in reading order: those of a text and its runs, or of
 * the texts that name a control. A control inside is a stop of its own.
 */
private fun SceneState.visitPills(node: SceneNode, visit: (Int, SceneNode, Atom) -> Unit) {
    if (node.kind != KIND_TEXT && !node.isPressable) return
    var at = 0
    fun walk(part: SceneNode) {
        for (pill in part.atoms?.pills.orEmpty()) visit(at++, part, pill)
        for (id in if (PAINT_ORDER) part.readingChildren else part.children) {
            val child = nodes[id] ?: continue
            if (child.isPressable || child.isCovered || child.isDialogRoot || child.isEditable || child.inert ||
                child.isAxHidden || child.isDisabled || child.isPointerNone || child.opacity <= 0f) continue
            walk(child)
        }
    }
    walk(node)
}

/** Offer each pill that hears a press as an action, which a screen reader lists by name. */
internal fun SceneState.describeAtoms(info: AccessibilityNodeInfo, node: SceneNode) {
    visitPills(node) { at, run, pill ->
        if (pill.pressable) {
            val name = pill.name.ifEmpty { run.text.substring(pill.start, pill.end) }
            info.addAction(AccessibilityAction(AX_ATOM + at, name))
        }
    }
}

/** A paragraph with the spoken labels of its pill runs, in each run's own language. */
internal fun SceneState.spokenPills(node: SceneNode): CharSequence? {
    if (node.children.isEmpty()) return null
    var spoken = false
    val words = SpannableStringBuilder()
    textRuns(node, accessible = true) { run, _ ->
        val named = run.hasPills && run.label.isNotEmpty()
        spoken = spoken || named
        val piece = if (named) run.label else run.text
        words.append(if (TEXT_LANGUAGE) run.spoken(piece) else piece)
    }
    return if (spoken) words else null
}

/** The pill of an action from [describeAtoms], with the text that holds it. */
internal fun SceneState.atomNamed(node: SceneNode, action: Int): Pair<SceneNode, Atom>? {
    var named: Pair<SceneNode, Atom>? = null
    if (action >= AX_ATOM) visitPills(node) { at, run, pill ->
        if (at == action - AX_ATOM && pill.pressable) named = run to pill
    }
    return named
}

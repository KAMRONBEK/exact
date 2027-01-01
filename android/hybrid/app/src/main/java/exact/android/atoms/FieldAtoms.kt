package exact.android

import android.annotation.TargetApi
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.os.Build
import android.os.LocaleList
import android.text.Editable
import android.text.NoCopySpan
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextDirectionHeuristics
import android.text.TextPaint
import android.text.method.PasswordTransformationMethod
import android.view.DragEvent
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.SurroundingText
import android.widget.EditText
import org.json.JSONArray

internal object AtomNative {
    /** Rows of the start, the end, the look, the label and the name of each atom of a field's text. */
    @JvmStatic external fun tokens(source: String, kinds: String, faces: String, plain: Boolean): String
}

/** What a pill of a field covers: its characters, the index of what draws it, its label and its name. */
internal class Token(row: JSONArray) {
    val range = row.getInt(0) until row.getInt(1)
    val look = row.getInt(2)
    val label: String = row.getString(3)
    val name: String = row.getString(4)
}

/** What a field's atoms look like: a row for each kind, then for each face (LLP 1045.000). */
internal class FieldAtoms(
    wire: String, private val dark: Boolean, private val read: (String, String, String, Boolean) -> String = AtomNative::tokens,
) {
    private val table = JSONArray(wire)
    private val rows: List<JSONArray> = table.getJSONArray(2).let { rows -> List(rows.length(), rows::getJSONArray) }

    val hearsPress = rows.any { it.optJSONArray(14) != null }
    val tables = table.getString(0) to table.getString(1)

    fun tokens(text: String, plain: Boolean): List<Token> {
        val found = JSONArray(read(text, tables.first, tables.second, plain))
        return List(found.length()) { Token(found.getJSONArray(it)) }
    }

    /** A row has the room beside the label in text of size 0 and of size 1. It grows evenly between them. */
    fun atom(look: Int, size: Float, name: String): Atom {
        val row = rows[look]
        val (none, one) = listOf(2, 13).map { checkNotNull(AtomRoom.read(row.getString(it))) }
        fun at(length: (AtomRoom) -> Float) = length(none) + (length(one) - length(none)) * size
        return Atom(row, dark, size, AtomRoom(at { it.inset }, at { it.icon }, at { it.gap }, ""), name)
    }

    fun looks(size: Float): List<Atom> = rows.indices.map { atom(it, size, "") }
}

/** What a pill is drawn from. A pill that is still the same keeps its span, so its line is not laid out again. */
private data class PillStyle(
    val atoms: FieldAtoms, val look: Int, val label: String, val name: String, val rtl: Boolean,
    val size: Float, val font: Typeface?, val spacing: Float, val locales: LocaleList, val ink: Int, val limit: Int, val struck: Boolean,
)

/** Draws a pill over its source, which stays in the editor. */
private class PillSpan(val style: PillStyle, paint: TextPaint, density: Float, atom: Atom, icons: AtomIcons?) :
    AtomSpan(paint, atom.room, style.label, style.limit, density, atom, icons), NoCopySpan {
    init {
        rtl = style.rtl
        if (Build.VERSION.SDK_INT >= 30) contentDescription = style.name
    }
}

/** The pill with [at] between its ends. */
private fun Spanned.pillAround(at: Int): IntRange? =
    pills(at, at).map(::rangeOf).firstOrNull { at > it.first && at <= it.last }

/** Resolve the same source offsets for the toolbar history and the editable. */
internal fun Spanned.pillEditRange(start: Int, end: Int): Pair<Int, Int>? {
    val last = pillAround(end)
    val first = if (start == end) last else pillAround(start)
    if (first == null && last == null) return null
    val right = last?.let { it.last + 1 } ?: end
    val from = if (start == end) right else first?.first ?: start
    return from to right
}

private fun Spanned.pills(start: Int, end: Int): Array<PillSpan> = getSpans(start, end, PillSpan::class.java)

private fun Spanned.rangeOf(pill: PillSpan): IntRange = getSpanStart(pill) until getSpanEnd(pill)

/** An editor that takes each pill as one unit (LLP 1045.000). */
internal open class PillEditText(context: Context) : EditText(context) {
    var sendPill: ((String) -> Boolean)? = null
    private class Touch(val pill: PillSpan, val x: Float, val y: Float, val scroll: Int, var cancelled: Boolean = false)
    private var down: Touch? = null

    private fun targets(): List<PillSpan> {
        val text = text ?: return emptyList()
        if (!isEnabled || sendPill == null || BaseInputConnection.getComposingSpanStart(text) >= 0) return emptyList()
        if (this is ExactFieldHost.ExactEditText && inImeBatchEdit) return emptyList()
        // Reused spans keep their insertion order when a pill is added before them.
        return text.pills(0, text.length).filter { it.atom!!.pressable }.sortedBy(text::getSpanStart)
    }

    private fun hit(event: MotionEvent): PillSpan? {
        if (event.x < compoundPaddingLeft || event.x >= width - compoundPaddingRight ||
            event.y < extendedPaddingTop || event.y >= height - extendedPaddingBottom) return null
        val x = event.x + scrollX - compoundPaddingLeft
        val y = event.y + scrollY - totalPaddingTop
        return targets().firstOrNull { it.box.contains(x, y) }
    }

    private fun press(pill: PillSpan, meta: Int): Boolean {
        val text = text ?: return false
        val range = text.rangeOf(pill)
        return sendPill?.invoke(pill.atom!!.event(meta, range.first, range.last + 1, text.substring(range))) == true
    }

    // The editor must never receive the Down of a pill press. It would focus and open the keyboard.
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            down = hit(event)?.let { Touch(it, event.x, event.y, scrollY) }
            if (down != null && hasSelection()) {
                val held = down
                postDelayed({
                    if (held != null && held === down && !held.cancelled && dragSelection(held.x, held.y)) {
                        held.cancelled = true
                    }
                }, ViewConfiguration.getLongPressTimeout().toLong())
            }
        }
        val touch = down ?: return super.dispatchTouchEvent(event)
        val slop = ViewConfiguration.get(context).scaledTouchSlop
        if (event.pointerCount > 1 || kotlin.math.hypot(event.x - touch.x, event.y - touch.y) > slop) {
            touch.cancelled = true
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_MOVE -> if (touch.cancelled && event.pointerCount == 1) {
                val content = layout ?: return true
                val bottom = content.height - height + totalPaddingTop + totalPaddingBottom
                val y = touch.scroll + (touch.y - event.y).toInt()
                scrollTo(scrollX, y.coerceIn(0, maxOf(0, bottom)))
            }
            MotionEvent.ACTION_CANCEL -> down = null
            MotionEvent.ACTION_UP -> {
                down = null
                if (!touch.cancelled && hit(event) === touch.pill) press(touch.pill, event.metaState)
            }
        }
        return true
    }

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        targets().forEachIndexed { index, pill ->
            info.addAction(AccessibilityNodeInfo.AccessibilityAction(AX_ATOM + index, pill.style.name))
        }
    }

    fun pressNamedPill(action: Int): Boolean {
        if (action < AX_ATOM) return false
        val pill = targets().getOrNull(action - AX_ATOM) ?: return false
        return press(pill, 0)
    }

    /** Undo and Redo write back what was there, which can be part of a token that is a pill now. */
    private var restoring = false
    private var acceptsAtoms = false
    private var before: IntRange? = null
    /** The text, the looks and the style that the pills were last read for. */
    private var pillsFor: List<Any?>? = null

    init {
        setEditableFactory(object : Editable.Factory() {
            override fun newEditable(source: CharSequence): Editable = PillText(source).also { pillsFor = null }
        })
    }

    /** Takes all of each pill that an edit would cut. Text put inside a pill goes after it. */
    private inner class PillText(source: CharSequence) : SpannableStringBuilder(source) {
        override fun replace(start: Int, end: Int, tb: CharSequence, tbstart: Int, tbend: Int): SpannableStringBuilder {
            // The pills go with the text, also when the same text comes back.
            if (start == 0 && end == length) pillsFor = null
            val range = if (restoring) null else pillEditRange(start, end)
            return super.replace(range?.first ?: start, range?.second ?: end, tb, tbstart, tbend)
        }
    }

    private fun transfersPills() = acceptsAtoms && isEnabled &&
        transformationMethod !is PasswordTransformationMethod &&
        imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING == 0

    private fun labels(start: Int, end: Int): String? {
        val text = text ?: return null
        if (start < 0 || start >= end) return null
        val pills = text.pills(start, end)
        if (pills.isEmpty()) return null
        return buildString {
            var at = start
            for (pill in pills.sortedBy(text::getSpanStart)) {
                append(text, at, text.getSpanStart(pill))
                append(pill.style.label)
                at = text.getSpanEnd(pill)
            }
            append(text, at, end)
        }
    }

    private fun dragSelection(x: Float, y: Float): Boolean {
        if (!transfersPills() || !hasSelection()) return false
        val start = minOf(selectionStart, selectionEnd)
        val end = maxOf(selectionStart, selectionEnd)
        val lines = layout ?: return false
        val dx = x + scrollX - totalPaddingLeft
        val dy = y + scrollY - totalPaddingTop
        if (dy < 0 || dy >= lines.height) return false
        val line = lines.getLineForVertical(dy.toInt())
        if (dx < lines.getLineLeft(line) || dx >= lines.getLineRight(line)) return false
        val gap = lines.getOffsetForHorizontal(line, dx)
        // The nearest caret can be the far edge of the pill under the finger.
        val before = gap > lines.getLineStart(line) && (gap >= lines.getLineVisibleEnd(line) ||
            dx < lines.getPrimaryHorizontal(gap) != lines.isRtlCharAt(gap - 1))
        val character = if (before) gap - 1 else gap
        if (character !in start until end) return false
        val label = labels(start, end) ?: return false
        return dragLabels(label, text!!.substring(start, end), Drag(text!!, start, end))
    }

    override fun performLongClick(x: Float, y: Float) = dragSelection(x, y) || super.performLongClick(x, y)

    private class Drag(val from: Editable, val start: Int, val end: Int)

    private fun ClipData.source(): String? =
        if (itemCount == 1 && description.hasMimeType(ATOM_SOURCE)) description.extras?.getString(ATOM_SOURCE) else null

    override fun onDragEvent(event: DragEvent): Boolean {
        if (event.action != DragEvent.ACTION_DROP || !transfersPills() || keyListener == null) {
            return super.onDragEvent(event)
        }
        val source = event.clipData?.source() ?: return super.onDragEvent(event)
        val text = text ?: return false
        val gap = getOffsetForPosition(event.x, event.y)
        if (gap < 0) return false
        val at = text.pillEditRange(gap, gap)?.first ?: gap
        val drag = event.localState as? Drag
        // Replace the intervening text once so Undo reverses the entire move.
        if (drag != null && drag.from === text && drag.end <= text.length &&
            text.substring(drag.start, drag.end) == source) {
            when {
                at < drag.start -> text.replace(at, drag.end, source + text.substring(at, drag.start))
                at > drag.end -> text.replace(drag.start, at, text.substring(drag.end, at) + source)
                else -> return true
            }
            setSelection(if (at < drag.start) at + source.length else at)
        } else {
            setSelection(at)
            text.insert(at, source)
        }
        return true
    }

    private fun transfer(id: Int): Boolean {
        val text = text ?: return false
        val start = minOf(selectionStart, selectionEnd)
        val end = maxOf(selectionStart, selectionEnd)
        if (start < 0) return false
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        if (id == android.R.id.paste) {
            val source = clipboard.primaryClip?.source() ?: return false
            setSelection(end)
            text.replace(start, end, source)
            return true
        }
        val label = labels(start, end) ?: return false
        if (id == android.R.id.shareText) shareLabels(label)
        else {
            clipboard.setPrimaryClip(atomClip(label, text.substring(start, end)))
            if (id == android.R.id.cut) text.delete(start, end)
        }
        setSelection(if (id == android.R.id.cut) start else end)
        return true
    }

    override fun onTextContextMenuItem(id: Int): Boolean {
        if (acceptsAtoms) {
            when (id) {
                android.R.id.cut, android.R.id.copy, android.R.id.shareText -> {
                    if (!transfersPills() || id == android.R.id.cut && keyListener == null) return false
                    if (transfer(id)) return true
                }
                android.R.id.paste -> {
                    if (!isEnabled || keyListener == null) return false
                    if (transfersPills() && transfer(id)) return true
                }
            }
        }
        restoring = id == android.R.id.undo || id == android.R.id.redo
        try {
            return super.onTextContextMenuItem(id)
        } finally {
            restoring = false
        }
    }

    override fun onSelectionChanged(start: Int, end: Int) {
        super.onSelectionChanged(start, end)
        passPills(start, end)
    }

    private fun passPills(start: Int, end: Int) {
        val text = text ?: return
        if (start < 0 || end < 0) return
        val (from, to) = text.whole(start, end, before ?: start..end)
        before = from..to
        if (from != start || to != end) setSelection(from, to)
    }

    /**
     * A caret stops only at a pill's ends, and a selection holds a pill or leaves it out. An end that
     * steps from a pill's edge, while the other end stays, goes to the pill's other edge.
     */
    private fun Spanned.whole(start: Int, end: Int, old: IntRange): Pair<Int, Int> {
        fun land(at: Int, was: Int?, rightward: Boolean): Int {
            val pill = pillAround(at) ?: return at
            val right = pill.last + 1
            return if (was != pill.first && (was == right || !rightward)) pill.first else right
        }
        if (start == end) return land(start, old.first.takeIf { it == old.last }, true).let { it to it }
        val forward = start < end
        return land(start, old.first.takeIf { end == old.last }, !forward) to
            land(end, old.last.takeIf { start == old.first }, forward)
    }

    /** Backspace or Delete beside a pill selects it, so that one key does not delete a whole name. */
    private fun selectBeside(forward: Boolean): Boolean {
        val text = text ?: return false
        val at = selectionStart
        if (at != selectionEnd || keyListener == null || BaseInputConnection.getComposingSpanStart(text) >= 0) return false
        val pill = text.pills(at, at).map { text.rangeOf(it) }.firstOrNull { at == if (forward) it.first else it.last + 1 }
            ?: return false
        setSelection(pill.first, pill.last + 1)
        return true
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val deletes = keyCode == KeyEvent.KEYCODE_DEL || keyCode == KeyEvent.KEYCODE_FORWARD_DEL
        if (deletes && event.hasNoModifiers() && selectBeside(keyCode == KeyEvent.KEYCODE_FORWARD_DEL)) return true
        return super.onKeyDown(keyCode, event)
    }

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val base = super.onCreateInputConnection(outAttrs) ?: return null
        val text = text
        if (Build.VERSION.SDK_INT >= 30 && text != null && text.pills(0, text.length).isNotEmpty()) {
            outAttrs.setInitialSurroundingText(unread(text, 0))
        }
        return PillConnection(base)
    }

    /** Shows the keyboard no word where a pill is, which it could mark, correct or complete. */
    private inner class PillConnection(base: InputConnection) : InputConnectionWrapper(base, true) {
        override fun deleteSurroundingText(before: Int, after: Int) =
            besides(before, after) || super.deleteSurroundingText(before, after)

        override fun deleteSurroundingTextInCodePoints(before: Int, after: Int) =
            besides(before, after) || super.deleteSurroundingTextInCodePoints(before, after)

        private fun besides(before: Int, after: Int) = before + after == 1 && selectBeside(forward = after == 1)

        override fun getTextBeforeCursor(n: Int, flags: Int): CharSequence? =
            super.getTextBeforeCursor(n, flags)?.let { unread(it, minOf(selectionStart, selectionEnd) - it.length) }

        override fun getTextAfterCursor(n: Int, flags: Int): CharSequence? =
            super.getTextAfterCursor(n, flags)?.let { unread(it, maxOf(selectionStart, selectionEnd)) }

        override fun getExtractedText(request: ExtractedTextRequest?, flags: Int): ExtractedText? =
            super.getExtractedText(request, flags)?.also { it.text = unread(it.text ?: return@also, it.startOffset) }

        @TargetApi(31)
        override fun getSurroundingText(before: Int, after: Int, flags: Int): SurroundingText? =
            super.getSurroundingText(before, after, flags)?.let {
                SurroundingText(unread(it.text, it.offset), it.selectionStart, it.selectionEnd, it.offset)
            }
    }

    /** The part of the text from [from], with an object replacement character for each one of a pill's source. */
    private fun unread(part: CharSequence, from: Int): CharSequence {
        val text = text ?: return part
        val pills = text.pills(from, from + part.length)
        if (pills.isEmpty()) return part
        val shown = StringBuilder(part)
        for (pill in pills) for (at in text.rangeOf(pill)) if (at - from in shown.indices) shown[at - from] = PLACE
        return shown
    }

    // Android draws the highlight below the text, where a filled pill hides it.
    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val text = text ?: return
        val from = minOf(selectionStart, selectionEnd)
        val to = maxOf(selectionStart, selectionEnd)
        if (!isFocused || from == to) return
        val brush = Paint().apply { color = highlightColor }
        canvas.save()
        // The text of a scrolled editor stops at its padding.
        canvas.clipRect(
            scrollX + compoundPaddingLeft, scrollY + extendedPaddingTop,
            scrollX + width - compoundPaddingRight, scrollY + height - extendedPaddingBottom,
        )
        for (pill in text.pills(from, to)) {
            val range = text.rangeOf(pill)
            if (range.first < from || range.last >= to || Color.alpha(pill.atom!!.fill) < 255) continue
            val shape = Path().also { layout?.getSelectionPath(range.first, range.last + 1, it) }
            shape.offset(compoundPaddingLeft.toFloat(), extendedPaddingTop.toFloat())
            canvas.drawPath(shape, brush)
        }
        canvas.restore()
    }

    /** Draw again the pills whose picture is in [urls]. Setting a span again makes Android draw its line. */
    internal fun redrawPills(urls: List<String>) {
        val text = text ?: return
        for (pill in text.pills(0, text.length)) {
            if (pill.atom!!.isSymbol || pill.atom.picture !in urls) continue
            text.setSpan(pill, text.getSpanStart(pill), text.getSpanEnd(pill), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
    }

    internal fun setPills(atoms: FieldAtoms?, plain: Boolean, width: Int, size: Float, density: Float, icons: AtomIcons?) {
        val text = text ?: return
        acceptsAtoms = atoms != null
        if (atoms == null && pillsFor == null || BaseInputConnection.getComposingSpanStart(text) >= 0) return
        val limit = (width - compoundPaddingLeft - compoundPaddingRight).coerceAtLeast(1)
        val source = text.toString()
        val wanted = atoms?.let { listOf(source, it, plain, size, typeface, letterSpacing, textLocales, currentTextColor, limit) }
        if (wanted == pillsFor) return
        val moved = pillsFor?.firstOrNull() != source
        pillsFor = wanted
        val old = text.pills(0, source.length).associateBy { text.rangeOf(it) }.toMutableMap()
        // The editor gives its colour to its own paint only when it draws.
        val ink = TextPaint(paint).also { it.color = currentTextColor }
        val new = atoms?.tokens(source, plain).orEmpty().mapNotNull { token ->
            val pen = if (plain) ink else text.pillPaint(token.range, ink)
            val fontSize = if (pen === ink) size else pen.textSize / density
            val atom = atoms!!.atom(token.look, fontSize, token.name)
            val rtl = if (atom.direction == 0) source.isRtlAt(token.range.first) else atom.direction == 2
            val style = PillStyle(
                atoms, token.look, token.label, token.name, rtl,
                fontSize, pen.typeface, letterSpacing, textLocales, pen.color, limit, pen.isStrikeThruText,
            )
            if (old[token.range]?.style == style) {
                // A reused span can move before its new line is drawn.
                val reused = old.remove(token.range)!!
                if (moved) reused.box.setEmpty()
                null
            } else token.range to PillSpan(style, pen, density, atom, icons)
        }
        if (old.isEmpty() && new.isEmpty()) return
        old.values.forEach(text::removeSpan)
        for ((range, pill) in new) text.setSpan(pill, range.first, range.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        // The caret can be in text that was no pill until now.
        passPills(selectionStart, selectionEnd)
        // A keyboard remembers the words around the caret.
        if (isFocused) context.getSystemService(InputMethodManager::class.java)?.restartInput(this)
    }
}

/** Whether the line that holds [at] reads from the right. */
private fun String.isRtlAt(at: Int): Boolean {
    val start = lastIndexOf('\n', at) + 1
    val end = indexOf('\n', at).takeIf { it >= 0 } ?: length
    return TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(this, start, end - start)
}

internal val SceneNode.atomTables get() = fieldAtoms?.tables

/** Find the pills of the text in the editor. A composition keeps those that it has. */
internal fun ExactFieldHost.syncPills(binding: ExactFieldHost.FieldBinding) {
    val node = scene.nodes[binding.id]?.takeIf { it.generation == binding.generation } ?: return
    val density = binding.view.resources.displayMetrics.density
    val icons = canvasView?.let { AtomIcons(it.images, it.symbols) }
    if (node.fieldAtoms?.hearsPress != true) binding.view.sendPill = null
    else if (binding.view.sendPill == null) binding.view.sendPill = { payload ->
        val current = scene.nodes[binding.id]
        val canvas = canvasView
        if (canvas == null || current == null || current.generation != binding.generation ||
            current.inert || current.isDisabled || current.fieldAtoms?.hearsPress != true) false
        else {
            canvas.commitGesture(binding.id, ATOM_PRESS, payload)
            true
        }
    }
    val plain = binding.fieldHints and MARKDOWN_BIT == 0
    binding.view.setPills(node.fieldAtoms, plain, (node.width * density).toInt(), node.fieldFontSize, density, icons)
}

internal fun ExactFieldHost.redrawPills(urls: List<String>) = bindings.values.forEach { it.view.redrawPills(urls) }

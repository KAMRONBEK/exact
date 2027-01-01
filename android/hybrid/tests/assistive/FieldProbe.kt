package exact.android

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.view.View
import android.widget.EditText
import android.widget.FrameLayout
import kotlin.math.abs
import kotlin.math.roundToInt

internal fun checkInputInk(context: Context, errors: MutableList<String>) {
    val density = context.resources.displayMetrics.density
    val root = FrameLayout(context)
    val node = SceneNode(1).apply {
        kind = KIND_FIELD
        text = "Ấn Độ gyp"
        fontSize = 16f
        width = 240f
    }
    val scene = SceneState().apply {
        roots = intArrayOf(node.id)
        nodes[node.id] = node
        editableIds.add(node.id)
    }
    val fonts = ExactFontRegistry(context.assets)
    val host = ExactFieldHost(
        context, context.packageName, root, scene, null, fonts = fonts,
        onDispatchText = { _, _, _, value, _, _ -> node.text = value },
        onDispatchEnd = { _, _, _, _, _, _ -> error("unexpected submit") },
        onDispatchFocus = { _, _, _, _ -> },
    )
    val theme = ExactThemeState()
    host.fieldTheme = theme
    fun exact(dp: Float) = View.MeasureSpec.makeMeasureSpec((dp * density).roundToInt(), View.MeasureSpec.EXACTLY)
    fun layout(hints: FieldHints, height: Float): EditText {
        node.fieldHints = hints
        node.height = height
        host.sync(false)
        root.measure(exact(node.width), exact(node.height))
        root.layout(0, 0, root.measuredWidth, root.measuredHeight)
        return (root.getChildAt(0) as EditText).also { it.onPreDraw() }
    }
    val size = FloatArray(3)
    val measurer = TextMeasurer(density, fonts)
    measurer.measure(node.text, node.fontSize, 400, 0, false, 0f, 0f, false, 120f, 1, size)
    fun checkLine(hints: FieldHints, height: Float = size[1] + hints.top + hints.bottom, hintSize: Int = 0): EditText {
        val edit = layout(hints, height)
        // Leave space beyond the frame so the reference never clips an overhanging accent.
        fun frame() = Bitmap.createBitmap(edit.width, edit.height + 2 * edit.lineHeight, Bitmap.Config.ARGB_8888)
        fun canvas(bitmap: Bitmap) = Canvas(bitmap).apply { translate(0f, edit.lineHeight.toFloat()) }
        val actual = frame()
        root.draw(canvas(actual))
        val expected = frame()
        val reference = canvas(expected)
        edit.background.draw(reference)
        // The editor reports the text baseline even when it draws the placeholder.
        val value = node.text.ifEmpty { node.placeholder }
        val paint = android.graphics.Paint(edit.paint)
        if (node.text.isEmpty() && hintSize > 0) paint.textSize = hintSize * density
        reference.drawText(value, hints.left * density, edit.baseline.toFloat(), paint)
        if (edit.scrollY != 0 || !actual.sameAs(expected)) {
            errors += "Input ink '$value' at density=$density hints=$hints frame=${edit.height} line=${edit.layout.height} scroll=${edit.scrollY}"
        }
        actual.recycle()
        expected.recycle()
        return edit
    }
    val baseline = checkLine(FieldHints(0, 0), 32f).baseline
    checkLine(FieldHints(0, 0, top = 40f, right = 40f, bottom = 40f, left = 40f))
    checkLine(FieldHints(0, 0, bottom = 40f))
    checkLine(FieldHints(0, 0, top = 40f))
    val short = FieldHints(0, 0, top = 8f, right = 8f, bottom = 8f, left = 8f)
    checkLine(short)
    val editor = checkLine(short, 32f)
    if (editor.baseline != baseline) errors += "Short input changed the baseline at density=$density"
    check(editor.requestFocus())
    editor.isCursorVisible = false
    editor.setSelection(editor.length())
    checkLine(short, 32f)
    editor.clearFocus()
    editor.isCursorVisible = true

    fun checkSelection(primary: Int, caret: Int = primary) {
        val drawables = listOf(
            editor.textCursorDrawable, editor.textSelectHandle,
            editor.textSelectHandleLeft, editor.textSelectHandleRight,
        )
        for ((index, drawable) in drawables.withIndex()) {
            checkNotNull(drawable)
            val bounds = drawable.copyBounds()
            val bitmap = Bitmap.createBitmap(40, 40, Bitmap.Config.ARGB_8888)
            drawable.setBounds(0, 0, bitmap.width, bitmap.height)
            drawable.draw(Canvas(bitmap))
            drawable.bounds = bounds
            val pixels = IntArray(bitmap.width * bitmap.height)
            bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
            bitmap.recycle()
            val expected = if (index == 0) caret else primary
            check(if (expected == 0) pixels.all { it == 0 } else expected in pixels) {
                "Editor drawable $index expected ${expected.toUInt().toString(16)}, saw ${pixels.maxBy { Color.alpha(it) }.toUInt().toString(16)}"
            }
        }
        check(editor.highlightColor and 0x00ffffff == primary and 0x00ffffff)
    }
    val dark = 1 shl 21
    val palette = ExactDynamicPalette.baseline()
    val opacity = Color.alpha(editor.highlightColor)
    layout(short.copy(traits = dark), 32f)
    check(editor.requestFocus())
    checkSelection(palette[12])
    check(editor.currentTextColor == 0xFFF8FAFC.toInt())
    editor.setSelection(1, 3)
    val connection = checkNotNull(editor.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
    check(connection.setComposingRegion(1, 3))
    for (bits in listOf(0, dark)) {
        check(layout(short.copy(traits = bits), 32f) === editor && editor.isFocused)
        checkSelection(palette[if (bits == 0) 0 else 12])
        check(Color.alpha(editor.highlightColor) == opacity)
        check(editor.selectionStart == 1 && editor.selectionEnd == 3)
        check(android.view.inputmethod.BaseInputConnection.getComposingSpanStart(editor.text) == 1)
        check(host.bindings.getValue(node.id).deferredInputTypeHints == null)
    }
    check(connection.finishComposingText())
    val scoped = short.copy(traits = dark)
    for (caret in listOf(Color.RED, Color.TRANSPARENT, null)) {
        layout(scoped.copy().also { it.caretColor = caret }, 32f)
        checkSelection(palette[12], caret ?: palette[12])
    }
    theme.initFrom(context)
    layout(scoped, 32f)
    checkSelection(ExactDynamicPalette.read(context)[12])
    editor.clearFocus()

    // Change alignment on the same editor. The hint uses a separate Android layout.
    fun checkAlignment(align: Int, value: String, traits: Int = 0) {
        node.text = value
        node.textAlign = align
        val edit = layout(FieldHints(traits, 0, left = 24f, right = 8f), 64f)
        if (node.isFieldMultiline) check(edit.lineCount == 2)
        val caret = value.isEmpty() && node.placeholder.isEmpty()
        if (caret) {
            check(edit.requestFocus())
            edit.onPreDraw()
        }
        val frame = Bitmap.createBitmap(edit.width, edit.height, Bitmap.Config.ARGB_8888)
        root.draw(Canvas(frame))
        if (caret) edit.clearFocus()
        val background = frame.getPixel(0, 0)
        var first = edit.width
        var last = -1
        for (y in 0 until edit.height) for (x in 0 until edit.width) {
            if (frame.getPixel(x, y) == background) continue
            first = minOf(first, x)
            last = maxOf(last, x)
        }
        frame.recycle()
        val end = edit.width - edit.paddingRight
        val leftGap = first - edit.paddingLeft
        val rightGap = end - last - 1
        val gap = when (align) {
            1 -> leftGap - rightGap
            2 -> rightGap
            else -> leftGap
        }
        if (last < first || abs(gap) > 4 * density) {
            errors += "Input density=$density align=$align value='$value' caret=$caret traits=$traits " +
                "drew at $first..$last inside ${edit.paddingLeft}..$end"
        }
    }
    node.placeholder = "HH"
    checkAlignment(1, "HH")
    checkAlignment(1, "")
    checkAlignment(2, "HH")
    checkAlignment(0, "HH")
    checkAlignment(3, "שלום")
    checkAlignment(2, "שלום")
    node.placeholder = ""
    checkAlignment(1, "")
    checkAlignment(2, "")
    node.flags = FLAG_FIELD_MULTILINE
    checkAlignment(1, "HH\nHH", CONTENT_SIZING_BIT)
    checkAlignment(1, "HH\nHH")
    checkAlignment(2, "HH\nHH")
    checkAlignment(0, "HH\nHH")
    node.flags = 0
    node.textAlign = 0

    node.fontSize = 14f
    node.placeholder = "Hint"
    node.text = ""
    val padded = FieldHints(0, 0, top = 14f, bottom = 14f)
    val unpadded = checkLine(FieldHints(0, 0), 40f).baseline
    if (checkLine(padded, 40f).baseline != unpadded) errors += "Short hint changed the baseline at density=$density"
    checkLine(padded, 48f)
    for (body in listOf(16f, 22f)) {
        node.fontSize = body
        val origin = layout(FieldHints(0, 0), 48f).baseline
        // Chrome with Roboto in a 48px field, without padding or border.
        val baselinePx = if (body == 16f) 30 else 32
        if (density == 1f) check(abs(origin - baselinePx) <= 1) { "Body $body baseline $origin" }
        for (hint in listOf(12, 28, 0)) {
            for (value in listOf("", "H", "")) {
                node.text = value
                val edit = checkLine(FieldHints(hint shl 25, 0), 48f, hint)
                check(edit.baseline == origin && edit.height == (48 * density).roundToInt())
            }
        }
    }
    node.fontSize = 14f
    node.placeholder = ""

    node.radiusTL = 8f
    node.borderTop = 1f
    node.borderColorTop = Color.RED
    measurer.measure("jg", node.fontSize, 400, 0, false, 0f, 0f, false, 120f, 1, size)
    for (value in listOf("jg", "")) {
        node.text = value
        val edit = layout(FieldHints(0, 0, top = 1f, right = 1f, bottom = 1f, left = 1f), size[1] + 2f)
        if (value.isEmpty()) {
            check(edit.requestFocus())
            edit.onPreDraw()
        }
        val actual = Bitmap.createBitmap(edit.width, edit.height, Bitmap.Config.ARGB_8888)
        root.draw(Canvas(actual))
        val background = Bitmap.createBitmap(edit.width, edit.height, Bitmap.Config.ARGB_8888)
        edit.background.draw(Canvas(background))
        var first = edit.width
        var leaks = 0
        for (y in 0 until edit.height) for (x in 0 until edit.width) {
            val base = background.getPixel(x, y)
            if (base == actual.getPixel(x, y)) continue
            first = minOf(first, x)
            if (base == Color.RED || base == Color.TRANSPARENT) leaks++
        }
        check(edit.compoundPaddingLeft == density.roundToInt())
        if (first == edit.width || (value.isEmpty() && first != edit.paddingLeft) || leaks != 0) {
            errors += "Rounded input at density=$density value='$value' ink starts at $first and crosses $leaks border or outside pixels"
        }
        actual.recycle()
        background.recycle()
    }

    node.radiusTL = 0f
    node.borderTop = 0f
    node.placeholder = "Hint"
    node.fontSize = windowFont(context.resources.displayMetrics, null)
    node.flags = FLAG_FIELD_MULTILINE
    val plain = FieldHints(0, 0)
    fun compose(hint: Int) {
        val sized = plain.copy(traits = hint shl 25)
        val edit = layout(plain, 64f)
        check(edit.requestFocus())
        edit.isCursorVisible = false
        fun caret() = listOf(edit.baseline, edit.layout.getLineTop(0), edit.layout.getLineBottom(0),
            edit.layout.getPrimaryHorizontal(0).roundToInt(), edit.height)
        val origin = caret()
        val ime = checkNotNull(edit.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
        fun showHint() = if (hint == 12) checkLine(sized, 64f, hint) else layout(sized, 64f)
        showHint()
        check(caret() == origin)
        check(ime.setComposingText("H", 1))
        layout(sized, 64f)
        check(edit.text.toString() == "H" && caret() == origin)
        check(android.view.inputmethod.BaseInputConnection.getComposingSpanStart(edit.text) == 0)
        check(ime.finishComposingText())
        checkLine(sized, 64f, hint)
        check(ime.deleteSurroundingText(1, 0))
        showHint()
        check(edit.text.isEmpty() && edit.selectionStart == 0 && caret() == origin)
        edit.clearFocus()
        edit.isCursorVisible = true
    }
    compose(12)

    // A wrapped hint must have the same ink and line spacing as a plain hint at that size.
    node.width = 120f
    node.placeholder = "Search by title or author"
    fun frame(font: Float, hints: FieldHints, height: Float = 240f): Bitmap {
        node.fontSize = font
        val field = layout(hints, height)
        return Bitmap.createBitmap(field.width, field.height, Bitmap.Config.ARGB_8888).also {
            root.draw(Canvas(it))
        }
    }
    node.fontSize = 14f
    compose(28)
    val large = plain.copy(traits = 28 shl 25)
    fun compare(expected: Bitmap, actual: Bitmap, label: String) {
        if (!actual.sameAs(expected)) errors += "$label at density=$density family=${node.fontFamily}"
        expected.recycle()
        actual.recycle()
    }
    check(measurer.paintFor(20f, 400, 8, false, false, 0f).hasLineGap)
    for (family in listOf(0, 8)) {
        node.flags = FLAG_FIELD_MULTILINE
        node.fontFamily = family
        node.placeholder = "Search by title or author"
        val growing = plain.copy(traits = CONTENT_SIZING_BIT)
        for (editor in listOf(20f, 30f)) for (hint in listOf(12, 28)) {
            val sized = growing.copy(traits = growing.traits or (hint shl 25))
            for (pitch in listOf(0f, 0.25f, 10f, 24f, 28f, 40f, 0f)) {
                node.lineHeight = pitch
                sized.hintLineHeight = pitch
                compare(frame(hint.toFloat(), growing), frame(editor, sized), "Growing hint $hint at $editor with pitch $pitch")
            }
        }
        for ((editor, hint, line) in listOf(Triple(28f, 16, 36f), Triple(30f, 12, 45f))) {
            val sized = growing.copy(traits = growing.traits or (hint shl 25))
            sized.hintLineHeight = line * hint / editor
            node.lineHeight = sized.hintLineHeight
            val reference = frame(hint.toFloat(), growing)
            node.lineHeight = line
            compare(reference, frame(editor, sized), "Hint $hint at $editor with inherited line height $line")
        }
        node.lineHeight = 0f
        fun measured(value: String, font: Float): Float {
            measurer.measure(value, font, 400, node.fontFamily, false, 0f, 0f, false, node.width, Int.MAX_VALUE, size)
            return size[1]
        }
        for (vertical in listOf(false, true)) for (editor in listOf(20f, 30f)) for (hint in listOf(12, 28)) {
            node.placeholder = if (vertical) "Search by title or author" else "A\nB\nC"
            val sized = growing.copy(traits = growing.traits or (hint shl 25))
            val height = maxOf(measured(node.placeholder, hint.toFloat()), measured("x", editor))
            val label = "Hint $hint at $editor, vertical=$vertical"
            node.flags = FLAG_FIELD_MULTILINE
            val reference = frame(hint.toFloat(), growing, height)
            if (vertical) node.flags = 0
            node.fontSize = editor
            val edit = layout(sized, height)
            check(edit.isVertical == vertical)
            compare(reference, frame(editor, sized, height), "$label at height $height, limit ${edit.maxLines}")
            check(edit.requestFocus())
            edit.isCursorVisible = false
            val before = frame(editor, sized, height)
            val ime = checkNotNull(edit.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
            check(ime.commitText("x", 1))
            check(layout(sized, measured("x", editor)).text.toString() == "x")
            check(ime.deleteSurroundingText(1, 0))
            compare(before, frame(editor, sized, height), "Clear $label")
            edit.clearFocus()
            edit.isCursorVisible = true
        }
    }
    node.fontFamily = 0
    node.flags = FLAG_FIELD_MULTILINE
    node.placeholder = "Search by title or author"
    val expected = frame(28f, plain)
    layout(plain.copy(traits = CONTENT_SIZING_BIT), 240f)
    compare(expected, frame(14f, large), "Wrapped hint after content sizing")
    compare(frame(28f, plain, 48f), frame(14f, large, 48f), "Hint in a short field")
    val resized = frame(32f, large)
    frame(32f, plain).recycle()
    compare(resized, frame(32f, large), "Hint after increasing editor size")
    compare(frame(14f, large), frame(28f, plain), "Hint after decreasing editor size")
    for (height in listOf(20f, 40f)) {
        node.lineHeight = height
        compare(frame(28f, plain), frame(14f, large), "Hint with line height $height")
    }

    node.flags = 0
    node.lineHeight = 0f
    node.width = 140f
    node.fontSize = 28f
    node.label = "Catalog"
    node.text = ""
    var choices = java.nio.ByteBuffer.allocate(24).apply {
        putInt(14 shl 25)
        putInt(0)
        for (edge in listOf(0f, 20f, 0f, 20f)) putFloat(edge)
        flip()
    }.readFieldHints(0x53)
    fun search(words: String, expectedHint: String): EditText {
        node.placeholder = words
        val edit = layout(choices, 48f)
        check(edit.hint.toString() == expectedHint) { "Expected $expectedHint, got ${edit.hint}" }
        val info = edit.createAccessibilityNodeInfo()
        check(info.hintText?.toString().orEmpty() == expectedHint)
        check(edit.contentDescription == "Catalog")
        return edit
    }
    val english = "Find books\nFind"
    val german = "Nach Titel suchen\nSuchen"
    val search = search(english, "Find books")
    check(search.requestFocus())
    val input = checkNotNull(search.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
    check(input.setComposingText("本", 1))
    check(search(german, "Suchen") === search)
    check(search.isFocused && search.selectionStart == 1 && search.selectionEnd == 1)
    check(android.view.inputmethod.BaseInputConnection.getComposingSpanStart(search.text) == 0)
    check(input.finishComposingText() && input.deleteSurroundingText(1, 0))
    check(search(german, "Suchen").text.isEmpty())
    check(search(english, "Find books") === search)
    search("Find", "Find")
    choices = choices.copy(traits = 0).apply { hintChoices = true }
    check(search("Find", "Find").hint !is android.text.Spanned)
    search(english, "Find")
    node.fontSize = 14f
    search(english, "Find books")
    node.width = 80f
    search(english, "Find")
    search("\n", "")
}

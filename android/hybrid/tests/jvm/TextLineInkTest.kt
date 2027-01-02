package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** The lines of a text in colours of their own, on a canvas that records what it draws. */
object TextLineInkTest {
    private const val BLACK = 0xff000000.toInt()
    private const val GREEN = 0xff00ff00.toInt()
    private const val RED = 0xffff0000.toInt()
    private const val BLUE = 0xff0000ff.toInt()

    private val measurer = TextMeasurer(1f)
    private val scene = SceneState()

    /** What a drawing shows, in its order: letters, and lines with their first and last pixel. */
    private class Recorder : Canvas() {
        val shown = mutableListOf<String>()

        private fun colour(paint: Paint): String? {
            if (paint.color ushr 24 == 0) return null
            // A sharp shadow is a filter that gives every colour its own.
            if (paint.colorFilter != null) return "shadow"
            val name = when (paint.color) {
                BLACK -> "black"
                GREEN -> "green"
                RED -> "red"
                BLUE -> "blue"
                else -> paint.color.toUInt().toString(16)
            }
            return if (paint.shadowLayerRadius > 0f) "shadowed $name" else name
        }

        override fun drawText(text: String, x: Float, y: Float, paint: Paint) {
            shown.add("${colour(paint) ?: return} $text at ${y.toInt()}")
        }

        override fun drawRect(left: Float, top: Float, right: Float, bottom: Float, paint: Paint) {
            shown.add("${colour(paint) ?: return} ${left.toInt()}..${right.toInt()} at ${top.toInt()}")
        }
    }

    /** A black text whose own paint draws the lines in [flags]. */
    private fun text(id: Int, words: String, flags: Int, inks: LineInks?) = SceneNode(id).apply {
        kind = KIND_TEXT
        text = words
        textFlags = 16 or flags
        textColor = BLACK
        lineInks = inks
        scene.nodes[id] = this
    }

    private fun drawn(draw: (Canvas) -> Unit) = Recorder().also(draw).shown

    private fun same(expected: Any?, actual: Any?, label: String) {
        if (expected != actual) throw AssertionError("$label: expected <$expected>, got <$actual>")
    }

    private fun primitives() = CanvasPrimitives(
        1f, measurer, unsafe.allocateInstance(ExactVectorRenderer::class.java) as ExactVectorRenderer, ExactThemeState(),
    )

    private fun decoded() {
        fun read(alignment: Int, vararg inks: Int, offset: Float = Float.NaN, starts: Int = 0) = text(9, "", 0, LineInks(1, 1)).also {
            it.textAlign = alignment
            val bytes = ByteBuffer.allocate(inks.size * 4 + 5).order(ByteOrder.LITTLE_ENDIAN)
            for (ink in inks) bytes.putInt(ink)
            bytes.putFloat(offset)
            if (starts != 0) bytes.put(starts.toByte())
            bytes.flip()
            it.readLineInks(bytes)
        }
        val both = read(0x12, GREEN, RED)
        same(LineInks(GREEN, RED) to 2, both.lineInks to both.textAlign, "two colours")
        val apart = read(0x12, 0, 0, offset = 4f).lineInks
        same(LineInks(0, 0, 4f) to 2, apart to apart.plain, "a distance alone takes the underline from the letters")
        val again = read(0x1a, GREEN, 0)
        same(LineInks(GREEN, 0, again = true) to 2, again.lineInks to again.textAlign, "an underline over another")
        val alone = read(0x16, GREEN, 0)
        same(LineInks(GREEN, 0, apart = true) to 2, alone.lineInks to alone.textAlign, "an underline without the others")
        val mixed = read(0x1e, GREEN, RED, starts = 40)
        same(LineInks(GREEN, RED, again = true, strikeStart = 1) to 2, mixed.lineInks to mixed.textAlign, "both lines start")
        val outside = read(0x1e, 0, RED, starts = 64)
        same(LineInks(0, RED, strikeStart = 2), outside.lineInks, "a strike outside the flow")
        same(null, read(2).lineInks, "the colours leave with their declaration")
        same(listOf(3, 0, 2, 1), listOf(null, LineInks(1, 1), LineInks(1, 0), LineInks(0, 1)).map { it.plain }, "other lines")
    }

    private fun paragraph() {
        val paragraph = text(1, "", 0, null)
        // The link has a line of its own, in its own colour, which its paint draws.
        val runs = listOf(
            text(2, "read ", 0, LineInks(GREEN, 0)), text(3, "link", 4, null), text(4, "old", 0, LineInks(GREEN, RED)),
        )
        for (run in runs) run.parentId = 1
        paragraph.children = IntArray(runs.size) { runs[it].id }
        same(
            listOf(
                "green 0..50 at 18", "green 90..120 at 18",
                "black read  at 16", "black link at 16", "black 50..90 at 18", "black old at 16",
                "red 90..120 at 11",
            ),
            drawn { primitives().drawParagraph(it, scene, paragraph, 400f, BLACK) }, "a paragraph",
        )
    }

    /** A run shows the underline of each text around it below its own, where that text has it. */
    private fun nested() {
        val paragraph = text(30, "", 0, LineInks(GREEN, 0, 4f))
        val small = text(32, "", 0, LineInks(BLUE, 0, 9f, again = true))
        val runs = listOf(
            text(31, "on ", 0, LineInks(GREEN, 0, 4f)), small, text(35, "now", 4, LineInks(0, 0, again = true)),
        )
        for (run in runs) run.parentId = 30
        paragraph.children = IntArray(runs.size) { runs[it].id }
        val within = listOf(
            text(33, "sale", 0, LineInks(BLUE, 0, 9f)), text(34, "up", 0, LineInks(RED, 0, -3f, again = true)),
        )
        for (run in within) run.parentId = 32
        small.children = IntArray(within.size) { within[it].id }
        fun shown() = drawn { primitives().drawParagraph(it, scene, paragraph, 400f, BLACK) }
        same(
            listOf(
                "green 0..30 at 20", "green 30..70 at 20", "green 70..90 at 20", "green 90..120 at 20",
                "blue 70..90 at 25", "blue 30..70 at 25", "red 70..90 at 13",
                "black on  at 16", "black sale at 16", "black up at 16", "black now at 16", "black 90..120 at 18",
            ).sorted(),
            shown().sorted(), "each underline around a run",
        )
        val order = shown().filter { "70..90" in it }.map { it.substringBefore(' ') }
        same(listOf("green", "blue", "red"), order, "the outermost is the lowest")
        val apart = text(36, "off", 4, LineInks(0, 0, apart = true))
        apart.parentId = 32
        same(36 to null, scene.lineOwner(apart).id to scene.outerLineOf(apart), "a text out of the flow starts again")
        // Without a colour, an outer line has that of the letters of its own text.
        paragraph.textColor = RED
        paragraph.textFlags = 20
        paragraph.lineInks = null
        paragraph.cachedLayout = null
        same(true, "red 90..120 at 18" in shown(), "an outer line in the colour of its letters")
    }

    /** As the platform does for a line in the colour of the letters. */
    private fun highlighted() {
        val paragraph = text(10, "", 0, null)
        val runs = listOf(text(11, "read ", 0, LineInks(GREEN, 0)), text(12, "this", 0, LineInks(GREEN, 0)))
        runs[1].bgColor = RED
        for (run in runs) run.parentId = 10
        paragraph.children = IntArray(runs.size) { runs[it].id }
        same(
            listOf(
                "red 50..90 at 0", "green 0..50 at 18", "green 50..90 at 18", "black read  at 16", "black this at 16",
            ),
            drawn { primitives().drawParagraph(it, scene, paragraph, 400f, BLACK) }, "an underline over a background",
        )
    }

    private fun strikes() {
        val box = text(51, "", 8, null).apply {
            kind = KIND_BOX
            textColor = GREEN
            fontSize = 48f
        }
        val label = text(52, "sale now", 8, LineInks(BLUE, 0, 4f)).apply {
            parentId = box.id
            fontSize = 20f
        }
        val painter = primitives()
        fun shown(width: Float) = drawn { painter.drawTextFast(it, label, width, BLACK, scene) }
        same(listOf("blue 0..80 at 20", "black sale now at 16", "green 0..80 at 11"), shown(200f), "two owners")
        label.singleLineState = 0
        same(listOf("green 0..40 at 11", "green 0..30 at 31"), shown(50f).filter { it.startsWith("green") }, "wrapped strike")
    }

    private fun boxes() {
        val box = text(41, "", 0, LineInks(GREEN, 0, 4f)).apply { kind = KIND_BOX }
        val label = text(42, "sale now", 0, LineInks(BLUE, 0, 10f, again = true)).apply { parentId = box.id }
        val painter = primitives()
        fun bands(width: Float) = drawn { painter.drawTextFast(it, label, width, BLACK, scene) }.filter { ".." in it }
        same(listOf("green 0..80 at 20", "blue 0..80 at 26"), bands(200f), "a column and a label")
        label.singleLineState = 0
        same(
            listOf("green 0..40 at 20", "green 0..30 at 40", "blue 0..40 at 26", "blue 0..30 at 46"),
            bands(50f), "both lines follow each wrap",
        )
        box.kind = KIND_BUTTON
        box.children = intArrayOf(label.id)
        val caption = drawn { painter.drawButtonCaption(it, scene, box, 100f, 40f, ExactSymbolRenderer(), BLACK) }
        same(listOf("green 10..90 at 30", "blue 10..90 at 36"), caption.filter { ".." in it }, "caption")
        box.flags = FLAG_DISABLED
        val disabled = drawn { painter.drawButtonCaption(it, scene, box, 100f, 40f, ExactSymbolRenderer(), BLACK) }
        same(listOf("6100ff00 10..90 at 30", "610000ff 10..90 at 36"), disabled.filter { ".." in it }, "disabled caption")
        box.flags = 0
        box.lineInks = null
        box.textFlags = 20
        box.textColor = GREEN
        box.fontSize = 48f
        label.lineInks = LineInks(0, 0, again = true)
        label.textFlags = 20
        val lines = scene.lineInksOf(label, BLACK, 1f) { owner, _ -> owner.fontSize / 10 to owner.fontSize / 16 }
        same(listOf(OuterLine(GREEN, 4.8f, 3f)), lines?.around, "the button sets the size of its line")
        label.lineInks = null
        scene.invalidateUnderlines(box)
        same(listOf("green 0..40 at 18", "green 0..30 at 38"), bands(50f), "inherited underline")
        label.lineInks = LineInks(0, 0, apart = true)
        same(emptyList<OuterLine>(), scene.lineInksOf(label, BLACK, 1f) { _, _ -> error("out of flow") }?.around, "absolute text")
    }

    /** A text that moves below another box takes that box's underline, in the text and in the group that holds it. */
    private fun moved() {
        fun apply(node: SceneNode, mask: Int, row: ByteBuffer.() -> Unit) {
            val bytes = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN)
            bytes.putLong(1).putInt(0).put(0)
            repeat(3) { bytes.putInt(0) } // roots, removed, renewed
            bytes.putInt(1).putInt(node.id).put(mask.toByte()).row()
            repeat(4) { bytes.putInt(0) } // gestures, removed gestures, styles, reorders
            scene.applyDelta(bytes.array().copyOf(bytes.position()))
        }
        val boxes = listOf(GREEN, RED).mapIndexed { at, ink ->
            text(51 + at, "", 0, LineInks(ink, 0, 4f)).apply { kind = KIND_BOX; generation = 1 }
        }
        val group = text(53, "", 0, LineInks(0, 0, 4f)).apply { kind = KIND_BOX; generation = 1; parentId = 51 }
        val label = text(54, "on sale", 0, LineInks(BLUE, 0, 10f, again = true)).apply { parentId = 53 }
        boxes[0].children = intArrayOf(53)
        group.children = intArrayOf(54)
        fun bands() = drawn { primitives().drawTextFast(it, label, 50f, BLACK, scene) }
            .filter { ".." in it }.map { it.substringBefore(' ') }.distinct()
        same(listOf("green", "blue"), bands(), "before the move")
        fun move(node: SceneNode, parent: Int) {
            node.renderDirty = false
            apply(node, MASK_GEOM) {
                putInt(1).put(node.kind.toByte()).put(0).putInt(node.flags).putInt(parent)
                repeat(4) { putFloat(0f) }
                put(0)
            }
        }
        move(group, 52)
        same(listOf("red", "blue"), bands(), "the group moves")
        same(true, group.renderDirty, "the recording of the group")
        move(label, 51)
        same(listOf("green", "blue"), bands(), "the text moves")
        move(label, 53)
        same(listOf("red", "blue"), bands(), "the text moves back")
        // The box loses its line, and the group starts one of its own. The row of the text stays as it was.
        group.lineInks = LineInks(BLACK, 0, 4f, again = true)
        label.cachedLayout = null
        same(listOf("red", "black", "blue"), bands(), "three lines")
        label.renderDirty = false
        fun style(node: SceneNode, flags: Int, alignment: Int) = apply(node, MASK_TEXT_STYLE) {
            putInt(BLACK).putFloat(0f).putShort(0).putFloat(0f).put(alignment.toByte()).put(flags.toByte())
            putFloat(1f).put(0).putShort(0)
            if (alignment and 0x10 != 0) putInt(BLACK).putInt(0).putFloat(4f)
        }
        style(boxes[1], 16, 0)
        style(group, 16, 0x10)
        same(listOf("black", "blue"), bands(), "the outermost line leaves")
        same(true, label.renderDirty, "the recording of the text")
    }

    /** The runs of a Markdown text show the line of the box around them once. */
    private fun markdown() {
        val box = text(61, "", 4, LineInks(GREEN, 0, 4f)).apply { kind = KIND_BOX }
        for (styles in listOf(listOf(7), listOf(3, 4))) {
            for (own in listOf(false, true)) {
                val label = text(62, "on sale", 4, if (own) LineInks(0, 0, again = true) else null)
                label.parentId = box.id
                val wire = ByteBuffer.allocate(styles.size * 28).order(ByteOrder.LITTLE_ENDIAN)
                for (length in styles) {
                    wire.putInt(length).putFloat(16f).putInt(400).putInt(0).putInt(0).putInt(0).putInt(1)
                }
                scene.setAtoms(label, java.util.Base64.getEncoder().encodeToString(wire.array()), false)
                val painter = primitives()
                val layout = painter.obtainLayout(label, 200f, BLACK, scene, BLACK) {
                    if (styles.size == 1) label.text
                    else android.text.SpannableStringBuilder().also { painter.appendAtoms(it, label, label, BLACK, 0, 200f) }
                }
                val lines = drawn { layout.drawInked(it) }.filter { ".." in it }
                val expected = styles.scan(0) { at, length -> at + 10 * length }.zipWithNext { a, b -> "$a..$b" }
                same(
                    expected.map { "green $it at 20" } + if (own) expected.map { "black $it at 18" } else emptyList(),
                    lines, "Markdown in ${styles.size} styles, own line $own",
                )
            }
        }
    }

    private fun label() {
        val label = text(5, "sale", 8, LineInks(GREEN, 0))
        val node = drawn { primitives().drawTextFast(it, label, 400f, BLACK, scene) }
        same(listOf("green 0..40 at 18", "black sale at 16"), node, "a label on one line")
        label.lineInks = LineInks(1, RED)
        val struck = drawn { primitives().drawTextFast(it, label, 400f, BLACK, scene) }
        same(listOf("black sale at 16", "red 0..40 at 11"), struck, "a transparent underline")
    }

    private fun wrapped() {
        // The letters' own paint draws the underline, and the strike has a colour.
        val label = text(6, "on sale now", 4, LineInks(0, RED))
        same(
            listOf(
                "black on sale at 16", "black 0..70 at 18", "black now at 36", "black 0..30 at 38",
                "red 0..70 at 11", "red 0..30 at 31",
            ),
            drawn { primitives().drawTextFast(it, label, 80f, BLACK, scene) }, "a label on two lines",
        )
    }

    /** An underline at a distance is in the colour of the letters, unless it has one of its own. */
    private fun apart() {
        val dense = CanvasPrimitives(
            2f, measurer, unsafe.allocateInstance(ExactVectorRenderer::class.java) as ExactVectorRenderer, ExactThemeState(),
        )
        fun label(id: Int, words: String, width: Float, inks: LineInks) =
            drawn { dense.drawTextFast(it, text(id, words, 0, inks), width, BLACK, scene) }
        same(listOf("black 0..40 at 22", "black sale at 16"), label(20, "sale", 400f, LineInks(0, 0, 3f)), "one line")
        same(listOf("green 0..40 at 10", "black sale at 16"), label(21, "sale", 400f, LineInks(GREEN, 0, -3f)), "above the baseline")
        same(
            listOf("black 0..70 at 22", "black 0..30 at 42", "black on sale at 16", "black now at 36"),
            label(22, "on sale now", 80f, LineInks(0, 0, 3f)), "two lines",
        )
    }

    /** The shadow of a text falls from its coloured lines too. */
    private fun shadowed() {
        fun cast(node: SceneNode, blur: Float) {
            val bytes = ByteBuffer.allocate(22).order(ByteOrder.LITTLE_ENDIAN)
            bytes.put(0x82.toByte()).putFloat(3f).putFloat(3f).putFloat(blur).putFloat(0f).putInt(RED).put(0).flip()
            with(scene) { readShadow(node, bytes) }
        }
        val label = text(7, "sale", 0, LineInks(GREEN, 0))
        val lines = listOf("shadow 0..40 at 18", "shadow sale at 16", "green 0..40 at 18", "black sale at 16")
        cast(label, 0f)
        same(lines, drawn { primitives().drawTextFast(it, label, 400f, BLACK, scene) }, "a sharp shadow")
        cast(label, 4f)
        same(
            listOf("shadowed green 0..40 at 18", "shadowed black sale at 16"),
            drawn { primitives().drawTextFast(it, label, 400f, BLACK, scene) }, "a blurred shadow",
        )
        val paragraph = text(8, "on sale", 0, LineInks(GREEN, 0))
        cast(paragraph, 0f)
        same(
            listOf(
                "shadow 0..20 at 18", "shadow 0..40 at 38", "shadow on at 16", "shadow sale at 36",
                "green 0..20 at 18", "green 0..40 at 38", "black on at 16", "black sale at 36",
            ),
            drawn { primitives().drawTextFast(it, paragraph, 40f, BLACK, scene) }, "a sharp shadow on two lines",
        )
    }

    @JvmStatic
    fun main(args: Array<String>) {
        decoded()
        paragraph()
        nested()
        strikes()
        boxes()
        markdown()
        moved()
        highlighted()
        label()
        wrapped()
        apart()
        shadowed()
        println("TextLineInkTest passed")
    }
}

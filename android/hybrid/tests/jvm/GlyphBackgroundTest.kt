package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.fonts.Font
import android.os.Build
import sun.misc.Unsafe

/** A face of the device. With the uniform renderer the others are its own, which only the native library has. */
internal const val DEVICE_FACE = Int.MIN_VALUE

private const val RED = 0xffff0000.toInt()
private const val BLUE = 0xff0000ff.toInt()
private const val WHITE = 0xffffffff.toInt()

internal val unsafe = Unsafe::class.java.getDeclaredField("theUnsafe").apply { isAccessible = true }
    .get(null) as Unsafe

/** The colors that `GlyphTextRenderer.draw` leaves at `y` under a line from x 10 to 10 + `used`, y 5.2 to 25.2. */
private fun glyphBackgrounds(
    runs: List<Pair<String, Int>>, xs: List<Float>, advances: List<Float>, starts: List<Int>, ends: List<Int>,
    used: Float, y: Int = 15, covered: Int = 0,
): IntArray {
    val scene = SceneState()
    val paragraph = SceneNode(1).apply { kind = KIND_TEXT; children = IntArray(runs.size) { it + 2 } }
    runs.forEachIndexed { i, (words, color) ->
        scene.nodes[i + 2] = SceneNode(i + 2).apply {
            kind = KIND_TEXT; text = words; bgColor = color; parentId = 1
            if (id == covered) flags = FLAG_COVERED
        }
    }
    // Without glyph ids, only backgrounds are drawn. The JVM has no Android font.
    val glyphs = ExglWire.GlyphRun(
        DEVICE_FACE, 18f.toBits(), 0, 0, intArrayOf(), xs.flatMap { listOf(it, 0f) }.toFloatArray(),
        advances.toFloatArray(), starts.toIntArray(), ends.toIntArray(),
    )
    val line = ExglWire.DecodedLine(10f, 5.2f, 13f, used, 20f, listOf(glyphs))
    val source = runs.filterIndexed { i, _ -> i + 2 != covered }.joinToString("") { it.first }
    val doc = ExglWire.DecodedDocument(3, listOf(line), source, false)
    val bitmap = Bitmap.createBitmap(80, 30, Bitmap.Config.ARGB_8888)
    val canvas = object : Canvas(bitmap) {
        override fun drawRect(left: Float, top: Float, right: Float, bottom: Float, paint: Paint) {
            check(!paint.isAntiAlias) { "adjacent backgrounds leave no seam" }
            super.drawRect(left, top, right, bottom, paint)
        }
    }
    check(GlyphTextRenderer().draw(canvas, scene, paragraph, doc, emptyMap(), 1f, false))
    return IntArray(80) { bitmap.getPixel(it, y) }
}

/**
 * What `GlyphTextRenderer.draw` paints for the text of `runs`: the first and last glyph of each part with
 * its color, then the rectangles of underlines. `shown` is what a cut line keeps, with a dot for its ellipsis.
 */
private fun glyphInks(
    runs: List<Pair<String, Int>>, paragraphInk: Int, underlined: Boolean = false,
    shown: String = runs.joinToString("") { it.first }, underlines: List<Int> = runs.map { 0 },
): List<Any> {
    val scene = SceneState()
    val paragraph = SceneNode(1).apply {
        kind = KIND_TEXT; children = IntArray(runs.size) { it + 2 }; textFlags = 16; textColor = paragraphInk
    }
    runs.forEachIndexed { i, (words, color) ->
        scene.nodes[i + 2] = SceneNode(i + 2).apply {
            kind = KIND_TEXT; text = words; textFlags = 16; textColor = color; parentId = 1
            if (underlines[i] != 0) lineInks = LineInks(underlines[i], 0)
        }
    }
    return glyphsOf(scene, paragraph, runs.joinToString("") { it.first }, shown, underlined)
}

private fun glyphsOf(
    scene: SceneState, paragraph: SceneNode, source: String, shown: String = source, underlined: Boolean = true,
): List<Any> {
    // An ellipsis has the end of the line before it was cut.
    fun byte(glyph: Int, count: Int) = (if (shown[glyph] == '.') source else shown.take(count).replace(".", ""))
        .encodeToByteArray().size
    val starts = IntArray(shown.length) { byte(it, it) }
    val ends = IntArray(shown.length) { byte(it, it + 1) }
    val glyphs = ExglWire.GlyphRun(
        DEVICE_FACE, 18f.toBits(), 0x000000ff, if (underlined) ExglWire.DECO_UNDERLINE else 0, IntArray(shown.length) { it },
        FloatArray(shown.length * 2) { if (it % 2 == 0) it * 5f else 0f }, FloatArray(shown.length) { 10f }, starts, ends,
    )
    val line = ExglWire.DecodedLine(0f, 0f, 13f, shown.length * 10f, 20f, listOf(glyphs))
    val painted = mutableListOf<Any>()
    val canvas = object : Canvas() {
        override fun drawGlyphs(
            ids: IntArray, from: Int, positions: FloatArray, at: Int, count: Int, font: Font, paint: Paint,
        ) {
            requireHybridEquals(ids[from] * 10f, positions[at], "a part starts at its own glyph")
            painted.add(Triple(ids[from], ids[from + count - 1], paint.color))
        }
        override fun drawRect(left: Float, top: Float, right: Float, bottom: Float, paint: Paint) {
            painted.add(Triple(left, right, paint.color))
        }
    }
    val renderer = GlyphTextRenderer()
    // The JVM has no Android font to resolve.
    val fonts = GlyphTextRenderer::class.java.getDeclaredField("fontCache").apply { isAccessible = true }
    @Suppress("UNCHECKED_CAST")
    (fonts.get(renderer) as MutableMap<String, Font?>)["sans-serif"] = unsafe.allocateInstance(Font::class.java) as Font
    check(renderer.draw(canvas, scene, paragraph, ExglWire.DecodedDocument(3, listOf(line), source, false), emptyMap(), 1f, true))
    return painted
}

/** Glyphs show the underline of the text around a run below the run's own. */
private fun nestedLines() {
    val scene = SceneState()
    val paragraph = SceneNode(1).apply {
        kind = KIND_TEXT; children = intArrayOf(2, 3); textFlags = 16; textColor = WHITE; lineInks = LineInks(RED, 0, 4f)
    }
    scene.nodes[1] = paragraph
    for ((id, inks) in listOf(2 to LineInks(RED, 0, 4f), 3 to LineInks(0, 0, again = true))) {
        scene.nodes[id] = SceneNode(id).apply {
            kind = KIND_TEXT; text = "ab".substring(id - 2, id - 1); parentId = 1; lineInks = inks
            textFlags = 16 or (if (id == 3) 4 else 0); textColor = if (id == 3) BLUE else WHITE
        }
    }
    val painted = glyphsOf(scene, paragraph, "ab")
    requireHybridEquals(
        listOf(
            Triple(0f, 10f, RED), Triple(0, 0, WHITE),
            Triple(10f, 20f, RED), Triple(1, 1, BLUE), Triple(10f, 20f, BLUE),
        ),
        painted, "the outer line is below the run's own",
    )
}

internal fun testGlyphUnits() {
    val shaper = Tier2Shaper()
    fun check(
        text: String, x: FloatArray, units: FloatArray, vararg expected: Int, fonts: Int = 2, rtl: Boolean = false,
    ) {
        requireHybridEquals(text.length, units.size, text)
        val advances = FloatArray(x.size)
        val positions = x.clone()
        val offsets = shaper.glyphUnits("...$text", 3, text.length, fonts, rtl, positions, advances, units.sum()) { units }
        var pen = 0f
        for (i in x.indices) {
            requireHybridEquals(x[i], pen + positions[i], "glyph $i of $text")
            pen += advances[i]
        }
        requireHybridEquals(units.sum(), pen, "width of $text")
        requireHybridEquals(expected.map { it + 3 }, offsets.toList(), text)
    }
    // The ffi ligature takes one glyph. The c still starts at offset 6.
    check(
        "n office", floatArrayOf(0f, 9f, 13f, 22f, 39f, 47f), floatArrayOf(9f, 4f, 9f, 17f, 0f, 0f, 8f, 8f),
        0, 1, 2, 3, 6, 7, fonts = 1,
    )
    // Lam-alef takes one glyph in a right-to-left run.
    check(
        "\u0633\u0644\u0627\u0645", floatArrayOf(0f, 10f, 24f), floatArrayOf(18f, 14f, 0f, 10f),
        3, 1, 0, fonts = 1, rtl = true,
    )
    for ((rtl, order) in listOf(false to listOf(3, 4), true to listOf(4, 3))) {
        val plain = shaper.glyphUnits("🌱 aZé", 3, 2, 1, rtl, floatArrayOf(0f, 9f), FloatArray(2), 18f) {
            error("measured ASCII")
        }
        requireHybridEquals(order, plain.toList(), "rtl $rtl")
    }
    check("A🌱B", floatArrayOf(0f, 46f, 134f), floatArrayOf(46f, 88f, 0f, 44f), 0, 1, 3)
    check("👩‍🔬 X", floatArrayOf(0f, 88f, 106f), floatArrayOf(88f, 0f, 0f, 0f, 0f, 18f, 45f), 0, 5, 6)
    check("fi🌱x", floatArrayOf(0f, 39f, 127f), floatArrayOf(39f, 0f, 88f, 0f, 35f), 0, 2, 4)
    check("दी🌊x", floatArrayOf(0f, 37f, 55f, 143f), floatArrayOf(55f, 0f, 88f, 0f, 35f), 0, 0, 2, 4)
    check("दी क्ष", floatArrayOf(0f, 33f, 50f, 66f), floatArrayOf(50f, 0f, 16f, 46f, 0f, 0f), 0, 0, 2, 3, fonts = 1)
    check(
        "मात्रा है", floatArrayOf(0f, 38f, 55f, 90f, 107f, 123f, 157f),
        floatArrayOf(55f, 0f, 52f, 0f, 0f, 0f, 16f, 34f, 0f), 0, 0, 2, 2, 6, 7, 7,
    )
    // On Android 16 the mark in है and the following space both start at x = 34.
    check("है दी", floatArrayOf(0f, 34f, 34f, 50f, 83f), floatArrayOf(34f, 0f, 16f, 50f, 0f), 0, 0, 2, 3, 3)
    check(
        "x\u0302\u0302y", floatArrayOf(0f, 9.097656f, 9.097656f, 8f), floatArrayOf(8f, 0f, 0f, 8f),
        0, 0, 0, 3, fonts = 1,
    )
    // The shin dot comes before its base and sits on the right arm of the letter.
    for (fonts in 1..2) {
        check(
            "אש\u05C1ב\u05BC", floatArrayOf(0f, 68f, 30f, 83f), floatArrayOf(30f, 53f, 0f, 30f, 0f),
            3, 1, 1, 0, fonts = fonts, rtl = true,
        )
    }
    // The point comes first. Its x must not add 38 px to the preceding letter.
    val positions = floatArrayOf(0f, 68f, 30f, 83f)
    val advances = FloatArray(4)
    shaper.glyphUnits("...אש\u05C1ב\u05BC", 3, 5, 1, true, positions, advances, 113f) {
        floatArrayOf(30f, 53f, 0f, 30f, 0f)
    }
    requireHybridEquals(listOf(30f, 0f, 53f, 30f), advances.toList(), "pointed Hebrew advances")
    requireHybridEquals(listOf(0f, 38f, 0f, 0f), positions.toList(), "pointed Hebrew offsets")
    // A mark can also precede its base and overhang it to the left.
    check("אש\u05C1ב", floatArrayOf(0f, 27f, 30f, 83f), floatArrayOf(30f, 53f, 0f, 30f), 3, 1, 1, 0, rtl = true)
    // Android 16 draws the Tamil conjunct with one glyph and each syllable after it with three.
    check(
        "க்ஷபொபொ", floatArrayOf(0f, 31f, 46f, 59f, 70f, 85f, 98f), floatArrayOf(31f, 0f, 0f, 39f, 0f, 39f, 0f),
        0, 3, 3, 3, 5, 5, 5, fonts = 1,
    )
    check("A🌱B", floatArrayOf(0f, 46.1f, 133.9f), floatArrayOf(46f, 88f, 0f, 44f), 0, 1, 3)
    check("🌱กำ", floatArrayOf(0f, 88f, 132f, 132f), floatArrayOf(88f, 0f, 78f, 0f), 0, 2, 2, 2)
    check("กำ", floatArrayOf(0f, 44f, 44f), floatArrayOf(78f, 0f), 0, 0, 0, fonts = 1)
    check("A🌱\u200Bz", floatArrayOf(0f, 46f, 134f, 134f), floatArrayOf(46f, 88f, 0f, 0f, 35f), 0, 1, 4, 4)
    // The two APIs can round differently. The space must not share the emoji's offset.
    check("A🌱\u200Bz", floatArrayOf(0f, 46.1f, 133.9f, 133.9f), floatArrayOf(46f, 88f, 0f, 0f, 35f), 0, 1, 4, 4)
    // The mark starts to the left of its letter.
    check("🌱x\u0302", floatArrayOf(0f, 88f, 85f), floatArrayOf(88f, 0f, 35f, 0f), 0, 2, 2)
    // Android 15 places the point before its letter and 26 px to its right.
    check(
        "🌱 \u05E9\u05C1\u05B8\u05DC", floatArrayOf(0f, 91f, 134.66f, 109f, 162f),
        floatArrayOf(91f, 0f, 18f, 53f, 0f, 0f, 39f), 0, 2, 3, 3, 6,
    )
    // The emoji glyph already includes its variation selector. The next glyph is the shin's point.
    check(
        "❤\uFE0F\u05E9\u05C1\u05B8\u05DC", floatArrayOf(0f, 113.66f, 88f, 141f),
        floatArrayOf(88f, 0f, 53f, 0f, 0f, 39f), 0, 2, 2, 5,
    )
    check("❤\uFE0F\u200Bz", floatArrayOf(0f, 88f, 88f), floatArrayOf(88f, 0f, 0f, 35f), 0, 3, 3)
    // One glyph can also draw a composed letter, or a bet with its dagesh.
    check("e\u0301\u05E9\u05C1", floatArrayOf(0f, 61f, 35f), floatArrayOf(35f, 0f, 53f, 0f), 0, 2, 2)
    check(
        "🌱\u05D1\u05BC\u05E9\u05C1", floatArrayOf(0f, 88f, 156f, 118f),
        floatArrayOf(88f, 0f, 30f, 0f, 53f, 0f), 0, 2, 4, 4,
    )
    val empty = shaper.glyphUnits("...\u200B", 3, 1, 0, false, floatArrayOf(), floatArrayOf(), 0f) {
        error("measured an empty run")
    }
    requireHybridEquals(0, empty.size, "empty run")
}

internal fun testGlyphBackgrounds() {
    // Android draws glyphs from API 31. The JVM's android.jar reports a lower level.
    val sdk = Build.VERSION::class.java.getField("SDK_INT")
    // Reading it runs the class initializer, which would overwrite the level.
    val jvm = sdk.getInt(null)
    @Suppress("DEPRECATION")
    fun report(level: Int) = unsafe.putInt(unsafe.staticFieldBase(sdk), unsafe.staticFieldOffset(sdk), level)
    val scene = SceneState()
    val paragraph = SceneNode(1).apply { kind = KIND_TEXT; children = intArrayOf(2, 3) }
    scene.nodes[1] = paragraph
    for (i in paragraph.children) {
        scene.nodes[i] = SceneNode(i).apply {
            kind = KIND_TEXT
            parentId = paragraph.id
            text = if (i == 2) "é" else "B"
            flags = FLAG_PRESSABLE or (if (i == 2) FLAG_COVERED else 0)
        }
    }
    for (utf8 in listOf(false, true)) {
        val ranges = mutableListOf<Triple<Int, Int, Int>>()
        scene.inlineRanges(paragraph, utf8) { link, start, end -> ranges.add(Triple(link.id, start, end)) }
        requireHybridEquals(listOf(Triple(3, 0, 1)), ranges, "covered run before link, UTF-8=$utf8")
    }

    try {
        report(30)
        val fallback = Tier2Shaper(density = 1.5f).makePaint("sans-serif", 24f, 400, "")
        check(!fallback.isSubpixelText && !fallback.isLinearText) { "match StaticLayout at display density" }
        report(31)
        val shaper = Tier2Shaper(density = 1.5f)
        val paint = shaper.makePaint("sans-serif", 16f, 400, "")
        check(paint.isSubpixelText && paint.isLinearText) { "a glyph of 9.6 dp takes 9.6 dp" }

        // One collapsed space covers bytes 1 to 3, every letter is followed by 5 of letter spacing
        // that its advance leaves out, and an ellipsis without a source stands for the last run.
        fun spaced(y: Int) = glyphBackgrounds(
            listOf("A " to RED, " B" to BLUE, "CD" to RED), listOf(10f, 25f, 40f, 55f), List(4) { 10f },
            listOf(0, 1, 3, 4), listOf(1, 3, 4, 4), used = 55f, y = y,
        )
        val row = spaced(15)
        for ((x, color) in listOf(9 to 0, 10 to RED, 22 to RED, 30 to RED, 37 to RED, 41 to BLUE, 52 to BLUE, 56 to 0)) {
            requireHybridEquals(color, row[x], "glyph background at $x")
        }
        check((spaced(4) + spaced(26)).all { it == 0 }) { "nothing above or below the line" }

        val glyphs = ExglWire.GlyphRun(
            DEVICE_FACE, 18f.toBits(), 0, 0, intArrayOf(1, 2, 3), floatArrayOf(10f, 0f, 25f, 0f, 40f, 0f),
            FloatArray(3) { 10f }, intArrayOf(0, 1, 3), intArrayOf(1, 3, 4),
        )
        val line = ExglWire.DecodedLine(10f, 5.2f, 13f, 40f, 20f, listOf(glyphs))
        val doc = ExglWire.DecodedDocument(3, listOf(line), "A  B", false)
        val docs = Tier2Host::class.java.getDeclaredField("nodeDocs").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        (docs.get(scene.tier2) as MutableMap<Int, ExglWire.DecodedDocument>)[paragraph.id] = doc
        val link = GlyphTextRenderer.selectionRects(doc, 0, 1).first()
        paragraph.width = link.right
        paragraph.height = link.bottom + 10f
        for (side in listOf(1, 3)) {
            paragraph.motion = CanvasMotion(0, 0, (2f.toBits() shl 1) or (side shl 6) or 4, 0f, 0f, 1f, null)
            val hit = CanvasHitResult()
            check(hit.pressInline(scene, paragraph, 0f, 0f, link.right - 1f, link.bottom - 1f, link.bottom))
            check(hit.hasPan) { "Inline link missed band $side" }
        }
        val second = GlyphTextRenderer.selectionRects(doc, 2, 4)
        requireHybridEquals(40f, second.first().left, "second link cannot claim the red space")

        val overlap = glyphBackgrounds(
            listOf("i" to RED, "W" to 0), listOf(10f, 8f), listOf(3f, 18f),
            listOf(0, 1), listOf(1, 2), used = 11f,
        )
        requireHybridEquals(RED, overlap[11], "spacing wider than the narrow glyph")

        val covered = glyphBackgrounds(
            listOf("H" to RED, "B" to BLUE), listOf(10f), listOf(10f), listOf(0), listOf(1), used = 10f, covered = 2,
        )
        requireHybridEquals(BLUE, covered[15], "a covered run has no place in the glyphs' source")

        // Letter spacing of -2 leaves each letter 8 of its 10, and a mark precedes the blue letter it marks.
        val tight = glyphBackgrounds(
            listOf("A" to RED, "B\u0301" to BLUE), listOf(10f, 15f, 18f), listOf(10f, 0f, 10f),
            listOf(0, 1, 1), listOf(1, 4, 4), used = 16f,
        )
        requireHybridEquals(RED, tight[16], "a mark starts no background")
        requireHybridEquals(BLUE, tight[25], "the last letter's room")
        requireHybridEquals(0, tight[27], "nothing past the measured line")

        // The scene has the colors of the current appearance. The wire joins runs whose light colors are equal.
        requireHybridEquals(
            listOf(Triple(0, 1, WHITE), Triple(2, 3, RED), Triple(4, 4, BLUE), Triple(5, 5, WHITE)),
            glyphInks(listOf("aé" to WHITE, "bc" to RED, "d" to BLUE, "e" to WHITE), WHITE), "each run in its own color",
        )
        requireHybridEquals(
            listOf(Triple(0, 2, WHITE)), glyphInks(listOf("a" to WHITE, "bc" to WHITE), WHITE), "one color, one part",
        )
        val cut = listOf("ab" to RED, "cd" to BLUE)
        requireHybridEquals(listOf(Triple(0, 1, RED)), glyphInks(cut, WHITE, shown = "a."), "an ellipsis after a red word")
        requireHybridEquals(listOf(Triple(0, 1, RED)), glyphInks(cut, WHITE, shown = ".a"), "an ellipsis before it")
        requireHybridEquals(listOf(Triple(0, 0, WHITE)), glyphInks(cut, WHITE, shown = "."), "an ellipsis alone")
        requireHybridEquals(
            listOf(Triple(0, 0, RED), Triple(0f, 10f, RED), Triple(1, 1, BLUE), Triple(10f, 20f, BLUE)),
            glyphInks(listOf("a" to RED, "b" to BLUE), WHITE, underlined = true), "a line under each part",
        )
        requireHybridEquals(
            listOf(Triple(0f, 10f, RED), Triple(0, 0, WHITE), Triple(1, 1, WHITE), Triple(10f, 20f, WHITE)),
            glyphInks(listOf("a" to WHITE, "b" to WHITE), WHITE, underlined = true, underlines = listOf(RED, 0)),
            "a line of another colour under one part",
        )
        nestedLines()
    } finally {
        report(jvm)
    }
}

package exact.android

import android.content.res.AssetManager
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.os.Build
import android.text.Layout
import android.text.Spannable
import android.text.Spanned
import android.text.SpannableString
import android.text.StaticLayout
import android.text.TextPaint
import android.text.style.LineHeightSpan
import android.text.style.UpdateLayout
import android.widget.EditText
import android.widget.TextView
import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.ceil
import kotlin.math.roundToInt

internal const val FONT_LINES = true

class LabelPaint(flags: Int) : TextPaint(flags) {
    private var line = -1f

    // Android leaves a font's line gap out of its lines. Labels in such a font
    // use this height in place of an authored one. Other fonts have no value (0).
    internal fun normalLine(density: Float): Float {
        if (line < 0f) line = if (hasLineGap) lineBox(density).run { above + below }.toFloat() else 0f
        return line
    }
}

/** The dp above and below the baseline that a line needs without a `line-height` (CSS Inline 3 §4.1). */
internal class LineBox(val above: Int, val below: Int)

internal val TextPaint.hasLineGap: Boolean get() = fontMetrics.leading > 0f

/** The rounded ascent and descent, and half of the rounded line gap on each side, the smaller half above. */
internal fun TextPaint.lineBox(density: Float): LineBox {
    val metrics = fontMetrics
    fun dp(px: Float) = (px / density).roundToInt()
    val gap = dp(metrics.leading)
    return LineBox(dp(-metrics.ascent) + gap / 2, dp(metrics.descent) + (gap + 1) / 2)
}

/**
 * Gives each line the box of the fonts on it and of [strut], the text's own, up to the offset
 * [end] of the text that shows. The edges of the lines round to pixels from the start of the text.
 */
internal class LineBoxes(
    private val strut: TextPaint, private val density: Float, private val end: Int,
) : LineHeightSpan {
    private val own = strut.lineBox(density)
    var baseline = 0
        private set
    var bottom = 0
        private set

    override fun chooseHeight(
        text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt,
    ) {
        var (above, below) = own.above to own.below
        // `fm` can still hold the box of the line before, so the fonts themselves say what the glyphs need.
        fun fit(paint: TextPaint, from: Int, to: Int) {
            val glyphs = paint.tallGlyphs(text, from, to) ?: return
            above = maxOf(above, (-glyphs.ascent / density).roundToInt())
            below = maxOf(below, (glyphs.descent / density).roundToInt())
        }
        val shown = minOf(end, this.end)
        val hasRuns = text.visitInlinePaints(start, shown) { paint, from, to ->
            val box = paint.lineBox(density)
            above = maxOf(above, box.above)
            below = maxOf(below, box.below)
            fit(paint, from, to)
        }
        if (!hasRuns) fit(strut, start, shown)
        val top = if (start == 0) 0 else bottom
        if (start == 0) baseline = above
        bottom = top + above + below
        val base = ((top + above) * density).roundToInt()
        fm.ascent = (top * density).roundToInt() - base
        fm.descent = (bottom * density).roundToInt() - base
        fm.top = fm.ascent
        fm.bottom = fm.descent
    }
}

internal fun Layout.placedLines(): LineBoxes? =
    (text as? Spanned)?.getSpans(0, text.length, LineBoxes::class.java)?.firstOrNull()

/** Gives the lines of a text the height of their fonts, if one of these has a line gap. Returns whether it has. */
internal inline fun placeLines(text: Spannable, paint: TextPaint, density: Float, end: () -> Int): Boolean {
    if (!paint.hasLineGap && !text.hasInlineGap()) return false
    text.setSpan(LineBoxes(paint, density, end()), 0, text.length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
    return true
}

/** The px between the baselines of an editor's lines, without the gap that `lineHeight` counts. */
internal val TextView.linePitchPx: Int get() = lineHeight - paint.fontMetricsInt.leading

/**
 * Makes an editor's line higher for a glyph of a taller font. The other lines keep the platform's
 * own height, and with it the caret. [box] is the line of the editor's font, [above] the px that
 * the editor has over its first line, and [room] the px between the box and the platform's line.
 */
internal class TallLines(
    val paint: TextPaint, val box: LineBox, val density: Float, val above: Int, val room: Int,
) : LineHeightSpan, UpdateLayout {
    private var raisedEnd = -1
    private var ascent = 0
    private var descent = 0

    override fun chooseHeight(
        text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt,
    ) {
        // Android hands the metrics of a line on to the next one in the paragraph.
        if (start == raisedEnd && text[start - 1] != '\n') set(fm, ascent, descent)
        raisedEnd = -1
        val glyphs = paint.tallGlyphs(text, start, end) ?: return
        fun px(own: Int, glyph: Int) = (maxOf(own, (glyph / density).roundToInt()) * density).roundToInt()
        raisedEnd = end
        ascent = fm.ascent
        descent = fm.descent
        // Android adds the room after every line but the last.
        val after = if (end == text.length && text[end - 1] != '\n') 0 else room - above
        set(fm, minOf(ascent, above - px(box.above, -glyphs.ascent)), maxOf(descent, px(box.below, glyphs.descent) - after))
    }

    private fun set(fm: Paint.FontMetricsInt, ascent: Int, descent: Int) {
        fm.ascent = ascent
        fm.descent = descent
        fm.top = ascent
        fm.bottom = descent
    }
}

/**
 * The px that a taller glyph adds to the last line of [layout] for the room that Android leaves out there. The lines
 * round one by one and their measured height once, so these can be more than the frame has.
 */
internal fun TextView.lastLineRoom(layout: Layout): Int {
    val text = text as? Spanned ?: return 0
    val lines = text.getSpans(0, text.length, TallLines::class.java).firstOrNull() ?: return 0
    val raised = layout.getLineDescent(layout.lineCount - 1) - paint.fontMetricsInt.descent
    return raised.coerceIn(0, lines.room - lines.above)
}

internal inline fun EditText.keepTallLines(change: () -> Unit) {
    val lines = text?.getSpans(0, length(), TallLines::class.java)?.firstOrNull()
    change()
    if (lines == null) return
    syncTallLines(lines)
    // A content-sized editor decides in its layout whether the higher lines scroll.
    requestLayout()
}

internal fun TextView.syncTallLines(next: TallLines?) {
    val text = text as? Spannable ?: return
    val old = text.getSpans(0, text.length, TallLines::class.java).firstOrNull()
    if (next != null && old != null && old.paint === next.paint && old.density == next.density &&
        old.above == next.above && old.room == next.room && old.box.above == next.box.above &&
        old.box.below == next.box.below && text.getSpanStart(old) == 0 && text.getSpanEnd(old) == text.length
    ) return
    if (old != null) text.removeSpan(old)
    if (next != null) text.setSpan(next, 0, text.length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
}

/**
 * Gives the lines of a multiline editor the normal height of its font, and returns the px to add
 * above them. Room between the lines leaves the caret and the selection the editor's own.
 */
internal fun syncFontLines(node: SceneNode, edit: TextView, density: Float, room: Int): Int {
    val grows = node.growsWithContent
    val line = lineOf(node.lineHeight)
    if (if (grows) line > 0f else !node.isFieldMultiline) {
        edit.syncTallLines(null)
        return 0
    }
    val lines = if (line == 0f && edit.paint.hasLineGap) edit.paint.editorLines(density) else null
    val fallbacks = lines == null && line == 0f
    if (!grows && edit.isFallbackLineSpacing != fallbacks) edit.isFallbackLineSpacing = fallbacks
    val add = (lines?.room ?: edit.paint.fixedLineSpacing(line, density)) + room
    if (edit.lineSpacingExtra != add.toFloat()) edit.setLineSpacing(add.toFloat(), 1f)
    edit.syncTallLines(lines)
    return lines?.above ?: 0
}

internal fun TextPaint.editorGap(density: Float): Pair<Int, Int> =
    editorLines(density).run { above to room }

private fun TextPaint.editorLines(density: Float): TallLines {
    val natural = fontMetricsInt
    val box = lineBox(density)
    val pitch = ((box.above + box.below) * density).roundToInt()
    val room = (pitch - (natural.descent - natural.ascent)).coerceAtLeast(0)
    val above = ((box.above * density).roundToInt() + natural.ascent).coerceIn(0, room)
    return TallLines(this, box, density, above, room)
}

/** DynamicLayout rounds the spacing after each line. Use its span and spacing for the frame too. */
internal fun measureEditor(
    text: CharSequence, paint: TextPaint, density: Float, width: Int, gap: Float, out: FloatArray,
) {
    val lines = paint.editorLines(density)
    val content = SpannableString(text)
    content.setSpan(lines, 0, text.length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
    val layout = StaticLayout.Builder.obtain(content, 0, content.length, paint, width.coerceAtLeast(1))
        .setIncludePad(false)
        .setLineSpacing((lines.room + roomPx(gap, density)).toFloat(), 1f)
        .build()
    var widest = 0f
    for (i in 0 until layout.lineCount) widest = maxOf(widest, layout.getLineWidth(i))
    val normal = (lines.box.above + lines.box.below) * layout.lineCount + gap * (layout.lineCount - 1)
    out[0] = ceil(widest / density)
    out[1] = maxOf(normal, (layout.height + lines.above) / density)
    out[2] = (layout.getLineBaseline(0) + lines.above) / density
}

/**
 * Session-scoped bundled font loader and custom font-stack resolver for Android (`LLP 1019`, `P9`).
 *
 * Scans `app_assets/fonts` (copied from `<app>/assets/fonts`) and optional `font-stacks.json`
 * (generated at build time from `Plan.stacks`) to map stack ordinals (`>= 8`) and family names
 * to `Typeface` (Tier-1 `TextMeasurer` / `ExactCanvasView`) and `android.graphics.fonts.Font`
 * (Tier-2 `GlyphTextRenderer` / `Tier2Shaper`).
 *
 * Compiled ONLY into APKs with bundled fonts or `font-family` declarations (`has_fonts=1`);
 * non-font APKs link `ExactFontRegistryStub.kt` (zero asset I/O and minimal DEX).
 */
class ExactFontRegistry(private val assets: AssetManager) {
    internal class FontAsset(
        val assetPath: String,
        val weight: Int = 400,
        val weightMax: Int = weight,
        val italic: Boolean = false,
        /** The text sizes that the file has drawings for, in CSS pixels. Empty for one drawing for every size. */
        private val optical: IntRange = IntRange.EMPTY,
    ) {
        // Even 400 needs an explicit axis when the file defaults to another weight.
        fun weightAxisFor(requested: Int): String? =
            if (weightMax > weight) "'wght' ${requested.coerceIn(weight, weightMax)}" else null

        /** `font-optical-sizing: auto`. */
        fun opticalAxisFor(size: Int): String? = if (optical.isEmpty()) null else "'opsz' ${size.coerceIn(optical)}"

        fun glyphAxes(requested: Int, shaped: String): String = shaped.ifEmpty {
            weightAxisFor(requested) ?: if (requested != 400) "'wght' $requested" else ""
        }
    }

    private val stacks = HashMap<Int, List<String>>()
    // Normalized declared family name -> face records from `plan.faces`
    private val declaredFaces = HashMap<String, List<FontAsset>>()
    private val scannedFonts = LinkedHashMap<String, FontAsset>()
    private val typefaceCache = ConcurrentHashMap<String, Typeface>()
    private val api31FontCache = ConcurrentHashMap<String, Font>()

    init {
        loadFontStacks()
        scanAssetFonts("app_assets")
    }

    private fun loadFontStacks() {
        val text = try {
            assets.open("font-stacks.json").bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (_: Throwable) {
            return
        }
        try {
            val root = JSONObject(text)
            val stacksObj = root.optJSONObject("stacks") ?: root
            val keys = stacksObj.keys()
            while (keys.hasNext()) {
                val key = keys.next()
                val stackId = key.toIntOrNull() ?: continue
                val arr = stacksObj.optJSONArray(key) ?: continue
                val members = ArrayList<String>(arr.length())
                for (i in 0 until arr.length()) {
                    val m = arr.optString(i, "").trim()
                    if (m.isNotEmpty()) members.add(m)
                }
                if (members.isNotEmpty()) stacks[stackId] = members
            }
            val facesObj = root.optJSONObject("faces")
            if (facesObj != null) {
                val fKeys = facesObj.keys()
                while (fKeys.hasNext()) {
                    val famName = fKeys.next()
                    val arr = facesObj.optJSONArray(famName) ?: continue
                    val list = ArrayList<FontAsset>(arr.length())
                    for (i in 0 until arr.length()) {
                        val f = arr.optJSONObject(i) ?: continue
                        val rawSource = f.optString("source", "").trim()
                        if (rawSource.isEmpty()) continue
                        val assetPath = if (rawSource.startsWith("assets/")) {
                            "app_assets/" + rawSource.removePrefix("assets/")
                        } else {
                            "app_assets/$rawSource"
                        }
                        val w = f.optInt("weight", 400)
                        val wMax = f.optInt("weightMax", w)
                        val it = f.optBoolean("italic", false)
                        val optical = f.optInt("optical", 1)..f.optInt("opticalMax", 0)
                        list.add(FontAsset(assetPath, w, wMax, it, optical))
                    }
                    if (list.isNotEmpty()) {
                        declaredFaces[normalize(famName)] = list
                    }
                }
            }
        } catch (_: Throwable) {
        }
    }

    private fun scanAssetFonts(dir: String) {
        val entries = try {
            assets.list(dir)
        } catch (_: Throwable) {
            null
        } ?: return
        for (name in entries.sorted()) {
            if (name.startsWith(".")) continue
            val path = "$dir/$name"
            val lower = name.lowercase()
            if (lower.endsWith(".ttf") || lower.endsWith(".otf")) {
                val stem = name.substring(0, name.lastIndexOf('.'))
                val asset = FontAsset(path)
                registerAssetPath(stem, asset)
                val base = stem.substringBefore('-')
                if (base != stem) registerAssetPath(base, asset)
            } else {
                scanAssetFonts(path)
            }
        }
    }

    private fun registerAssetPath(name: String, asset: FontAsset) {
        val norm = normalize(name)
        if (norm.isNotEmpty() && !scannedFonts.containsKey(norm)) {
            scannedFonts[norm] = asset
        }
    }

    fun assetPathForFamily(familyName: String, weight: Int = 400, italic: Boolean = false): String? =
        assetForFamily(familyName, weight, italic)?.assetPath

    private fun assetForFamily(familyName: String, weight: Int, italic: Boolean): FontAsset? {
        val norm = normalize(familyName)
        if (norm.isEmpty()) return null
        declaredFaces[norm]?.let { faces ->
            val best = faces.minByOrNull { f ->
                val slantPen = if (f.italic == italic) 0 else 1000
                val dist = when {
                    weight in f.weight..f.weightMax -> 0
                    weight < f.weight -> f.weight - weight
                    else -> weight - f.weightMax
                }
                slantPen + dist
            }
            if (best != null) return best
        }
        scannedFonts[norm]?.let { return it }
        // Prefix fallback only for weight/style suffixes (e.g. `customheavyregular`) in deterministic order.
        for ((k, v) in scannedFonts) {
            if (k.startsWith(norm) && isStyleSuffix(k.substring(norm.length))) {
                return v
            }
        }
        return null
    }

    private fun isStyleSuffix(suffix: String): Boolean {
        return suffix in setOf(
            "regular", "bold", "italic", "bolditalic", "medium", "semibold",
            "heavy", "black", "light", "thin", "extralight", "extrabold", "variable",
        )
    }

    fun resolveTypeface(fontFamily: Int, weight: Int, italic: Boolean, size: Int): Typeface {
        val clamped = weight.coerceIn(100, 900)
        val cacheKey = "$fontFamily:$clamped:$italic:$size"
        typefaceCache[cacheKey]?.let { return it }

        val resolved = when {
            fontFamily >= 8 -> resolveStackTypeface(stacks[fontFamily], clamped, italic, size)
            fontFamily == 3 || fontFamily == 4 -> createSystem(Typeface.SERIF, clamped, italic)
            fontFamily == 5 || fontFamily == 6 -> createSystem(Typeface.MONOSPACE, clamped, italic)
            else -> createSystem(Typeface.SANS_SERIF, clamped, italic)
        }
        typefaceCache[cacheKey] = resolved
        return resolved
    }

    /** Without a size, a font with optical sizes keeps the one that its file defaults to. */
    fun resolveTypefaceByName(familyName: String, weight: Int, italic: Boolean, size: Int? = null): Typeface? {
        val clamped = weight.coerceIn(100, 900)
        val asset = assetForFamily(familyName, clamped, italic)
        if (asset != null) {
            return loadAssetTypeface(asset, clamped, italic, size)
        }
        return resolveInstalledTypeface(familyName, clamped, italic)
    }

    /** Resolve an ordered comma-separated or `|`-separated stack key for Tier-2 shaping. */
    fun resolveStackKeyTypeface(stackKey: String, weight: Int, italic: Boolean, size: Int): Typeface? {
        val rawMembers = stackKey.removePrefix("stack:").substringBefore(':')
        val members = rawMembers.split('|').filter { it.isNotEmpty() }
        if (members.isEmpty()) return null
        return resolveStackTypeface(members, weight.coerceIn(100, 900), italic, size)
    }

    internal fun resolveStackAssetPath(members: List<String>, weight: Int, italic: Boolean): FontAsset? {
        return resolveStackAssetPathWith(
            members = members,
            lookupAsset = { name -> assetForFamily(name, weight, italic) },
            isInstalled = ::isInstalledSystemFont,
        )
    }

    private fun isInstalledSystemFont(name: String): Boolean {
        return try {
            Typeface.create(name, Typeface.NORMAL) != Typeface.DEFAULT
        } catch (_: Throwable) {
            false
        }
    }

    fun resolveApi31Font(faceKey: String): Font? {
        if (Build.VERSION.SDK_INT < 31) return null
        val queryIdx = faceKey.indexOf('?')
        val axesSpec = if (queryIdx > 0) faceKey.substring(queryIdx + 1) else ""
        val beforeQuery = if (queryIdx > 0) faceKey.substring(0, queryIdx) else faceKey
        val hashIdx = beforeQuery.lastIndexOf('#')
        val ttcIndex = if (hashIdx > 0) beforeQuery.substring(hashIdx + 1).toIntOrNull() ?: 0 else 0
        val baseKey = if (hashIdx > 0) beforeQuery.substring(0, hashIdx) else beforeQuery
        val wantWeight = Regex(":w(\\d+)").find(baseKey)?.groupValues?.get(1)?.toIntOrNull()
            ?: if (baseKey.contains(":bold")) 700 else 400
        val wantItalic = baseKey.contains(":italic")
        val asset = when {
            baseKey.startsWith("asset:") -> FontAsset(baseKey.removePrefix("asset:").substringBefore(':'))
            baseKey.startsWith("family:") -> {
                val rawName = baseKey.removePrefix("family:").substringBefore(':')
                assetForFamily(rawName, wantWeight, wantItalic)
            }
            baseKey.startsWith("stack:") -> {
                val members = baseKey.removePrefix("stack:").substringBefore(':').split('|')
                resolveStackAssetPath(members, wantWeight, wantItalic)
            }
            else -> null
        } ?: return null
        val path = asset.assetPath
        val effectiveAxes = asset.glyphAxes(wantWeight, axesSpec)
        val cacheKey = "$path#$ttcIndex?$effectiveAxes:$wantItalic"
        api31FontCache[cacheKey]?.let { return it }
        val built = try {
            val builder = Font.Builder(assets, path).setTtcIndex(ttcIndex)
            if (effectiveAxes.isNotEmpty()) {
                try {
                    builder.setFontVariationSettings(effectiveAxes)
                } catch (_: Throwable) {
                }
            }
            builder.build()
        } catch (_: Throwable) {
            try {
                Font.Builder(assets, path).setTtcIndex(ttcIndex).build()
            } catch (_: Throwable) {
                null
            }
        }
        if (built != null) {
            api31FontCache[cacheKey] = built
        }
        return built
    }

    private fun resolveStackTypeface(members: List<String>?, weight: Int, italic: Boolean, size: Int): Typeface {
        if (members != null) {
            for (member in members) {
                when (member.lowercase()) {
                    "system-ui", "-apple-system", "ui-sans-serif", "sans-serif", "ui-rounded" ->
                        return createSystem(Typeface.SANS_SERIF, weight, italic)
                    "ui-serif", "serif" ->
                        return createSystem(Typeface.SERIF, weight, italic)
                    "ui-monospace", "monospace" ->
                        return createSystem(Typeface.MONOSPACE, weight, italic)
                    else -> {
                        val asset = assetForFamily(member, weight, italic)
                        if (asset != null) {
                            loadAssetTypeface(asset, weight, italic, size)?.let { return it }
                        }
                        resolveInstalledTypeface(member, weight, italic)?.let { return it }
                    }
                }
            }
        }
        return createSystem(Typeface.SANS_SERIF, weight, italic)
    }

    private fun resolveInstalledTypeface(name: String, weight: Int, italic: Boolean): Typeface? {
        val base = Typeface.create(name, Typeface.NORMAL)
        if (base == Typeface.DEFAULT) return null
        return createSystem(base, weight, italic)
    }

    private fun loadAssetTypeface(asset: FontAsset, weight: Int, italic: Boolean, size: Int?): Typeface? {
        val assetPath = asset.assetPath
        val weightAxis = asset.weightAxisFor(weight)
        val axes = listOfNotNull(weightAxis, size?.let(asset::opticalAxisFor)).joinToString(",")
        val base = try {
            typefaceCache.computeIfAbsent("asset:$assetPath?$axes") {
                if (axes.isEmpty()) {
                    Typeface.createFromAsset(assets, assetPath)
                } else {
                    checkNotNull(Typeface.Builder(assets, assetPath).setFontVariationSettings(axes).build())
                }
            }
        } catch (_: Throwable) {
            return null
        }
        if (Build.VERSION.SDK_INT < 28) return base
        // Reapplying the requested weight can add synthetic bold beyond the face's range.
        if (weightAxis != null) return if (italic) Typeface.create(base, base.weight, true) else base
        return if (italic || weight != 400) Typeface.create(base, weight, italic) else base
    }

    private fun createSystem(family: Typeface, weight: Int, italic: Boolean): Typeface {
        return if (Build.VERSION.SDK_INT >= 28) {
            Typeface.create(family, weight, italic)
        } else {
            val bold = weight >= 600
            val style = when {
                bold && italic -> Typeface.BOLD_ITALIC
                bold -> Typeface.BOLD
                italic -> Typeface.ITALIC
                else -> Typeface.NORMAL
            }
            Typeface.create(family, style)
        }
    }

    companion object {
        internal fun resolveStackAssetPathWith(
            members: List<String>,
            lookupAsset: (String) -> FontAsset?,
            isInstalled: (String) -> Boolean,
        ): FontAsset? {
            for (member in members) {
                when (member.lowercase()) {
                    "system-ui", "-apple-system", "ui-sans-serif", "sans-serif", "ui-rounded",
                    "ui-serif", "serif", "ui-monospace", "monospace",
                    -> return null
                    else -> {
                        lookupAsset(member)?.let { return it }
                        if (isInstalled(member)) return null
                    }
                }
            }
            return null
        }

        private fun normalize(s: String): String {
            val sb = StringBuilder(s.length)
            for (ch in s) {
                if (ch.isLetterOrDigit()) sb.append(ch.lowercaseChar())
            }
            return sb.toString()
        }
    }
}

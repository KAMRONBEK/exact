package exact.android

import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.fonts.FontVariationAxis
import android.graphics.text.PositionedGlyphs.NO_OVERRIDE
import android.graphics.text.TextRunShaper
import android.icu.text.BreakIterator
import android.os.Build
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale

/**
 * Session-owned Android Tier-2 shaping bridge called by `exact-text-android` over JNI
 * (`LLP 1186` §5.4, `LLP 1186.003`, `P12`).
 *
 * Each `ExactActivity` session creates its own [Tier2Shaper] bound to that session's
 * [ExactFontRegistry] (`TextMeasurer.tier2Shaper`), eliminating process-wide mutable font state
 * and preventing destroyed Activities' `AssetManager` references from leaking across sessions.
 *
 * Uses Android API 31+ `TextRunShaper.shapeTextRun` (`PositionedGlyphs`) for native Android
 * platform glyph IDs, advances, offsets, and resolved font faces, with a clean pre-API-31
 * `Paint.getTextRunAdvances` fallback, plus Android ICU `BreakIterator.getLineInstance` for
 * SA-script (Thai/Myanmar/Khmer) word breaks.
 */
class Tier2Shaper(private val fontRegistry: ExactFontRegistry? = null) {
    private fun makePaint(faceKey: String, sizePx: Float, weight: Int, langTag: String): Paint {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.textSize = sizePx
        val isBold = weight >= 600 || faceKey.contains(":bold")
        val isItalic = isItalic(faceKey)
        val customTypeface = when {
            faceKey.startsWith("stack:") -> fontRegistry?.resolveStackKeyTypeface(faceKey, weight, isItalic)
            faceKey.startsWith("family:") -> {
                val rawName = faceKey.removePrefix("family:").substringBefore(':')
                fontRegistry?.resolveTypefaceByName(rawName, weight, isItalic)
            }
            else -> null
        }
        if (customTypeface != null) {
            paint.typeface = customTypeface
        } else {
            val baseFamily = when {
                faceKey.startsWith("serif") -> Typeface.SERIF
                faceKey.startsWith("monospace") -> Typeface.MONOSPACE
                else -> Typeface.SANS_SERIF
            }
            paint.typeface = if (Build.VERSION.SDK_INT >= 28) {
                Typeface.create(baseFamily, weight.coerceIn(100, 900), isItalic)
            } else {
                val style = when {
                    isBold && isItalic -> Typeface.BOLD_ITALIC
                    isBold -> Typeface.BOLD
                    isItalic -> Typeface.ITALIC
                    else -> Typeface.NORMAL
                }
                Typeface.create(baseFamily, style)
            }
        }
        if (langTag.isNotEmpty()) {
            paint.textLocale = Locale.forLanguageTag(langTag)
        }
        return paint
    }

    // Wrapped text is shaped again with its resolved key. That key names the slant in its
    // axes, and it already has the suffix that glyphKey adds.
    internal fun isItalic(faceKey: String) = faceKey.contains(":italic") || faceKey.contains("'ital' 1")

    internal fun glyphKey(faceKey: String, path: String?, ttcIndex: Int, axes: String): String {
        val face = path ?: faceKey.substringBefore('#')
        return when {
            axes.isNotEmpty() -> "$face#$ttcIndex?$axes"
            path != null || ttcIndex != 0 -> "$face#$ttcIndex"
            else -> faceKey
        }
    }

    internal fun glyphAxes(axes: Array<FontVariationAxis>?, weight: Float, italic: Float): String {
        if (axes.isNullOrEmpty() && weight == NO_OVERRIDE && italic == NO_OVERRIDE) return ""
        return buildString {
            fun axis(tag: String, value: Float) {
                if (isNotEmpty()) append(',')
                append('\'').append(tag).append("' ").append(value)
            }
            for (base in axes.orEmpty()) {
                if (base.tag == "wght" && weight != NO_OVERRIDE) continue
                if (base.tag == "ital" && italic != NO_OVERRIDE) continue
                axis(base.tag, base.styleValue)
            }
            if (weight != NO_OVERRIDE) axis("wght", weight)
            if (italic != NO_OVERRIDE) axis("ital", italic)
        }
    }

    /**
     * Shapes `context[targetStart .. targetStart + targetLen]` in context and
     * packs the result into the little-endian wire format read by
     * `exact_text_android::decode_packed_run`.
     */
    fun shapeRun(
        context: String,
        targetStart: Int,
        targetLen: Int,
        faceKey: String,
        sizePx: Float,
        weight: Int,
        isRtl: Boolean,
        langTag: String,
    ): ByteArray {
        val safeStart = targetStart.coerceIn(0, context.length)
        val safeLen = targetLen.coerceIn(0, context.length - safeStart)
        val paint = makePaint(faceKey, sizePx, weight, langTag)
        val faces = ArrayList<String>()
        val faceIds = HashMap<String, Int>()
        fun internFace(key: String): Int {
            return faceIds.getOrPut(key) {
                val id = faces.size
                faces.add(key)
                id
            }
        }
        fun measure(advances: FloatArray) = paint.getTextRunAdvances(
            context.toCharArray(), safeStart, safeLen, 0, context.length, isRtl, advances, 0,
        )

        if (Build.VERSION.SDK_INT >= 31 && safeLen > 0) {
            val shaped = TextRunShaper.shapeTextRun(
                context,
                safeStart,
                safeLen,
                0,
                context.length,
                0f,
                0f,
                isRtl,
                paint,
            )
            val count = shaped.glyphCount()
            val gIds = IntArray(count)
            val gFaces = IntArray(count)
            val gAdv = FloatArray(count)
            val gXOff = FloatArray(count)
            val gYOff = FloatArray(count)
            val totalAdvance = shaped.advance
            var pen = 0f
            var lastWeight = NO_OVERRIDE
            var lastItalic = NO_OVERRIDE
            for (i in 0 until count) {
                val font = shaped.getFont(i)
                // Android 15 can share a base Font across glyphs with different drawing axes.
                val wght = if (Build.VERSION.SDK_INT >= 35) shaped.getWeightOverride(i) else NO_OVERRIDE
                val ital = if (Build.VERSION.SDK_INT >= 35) shaped.getItalicOverride(i) else NO_OVERRIDE
                if (i > 0 && font === shaped.getFont(i - 1) && wght == lastWeight && ital == lastItalic) {
                    gFaces[i] = gFaces[i - 1]
                } else {
                    val axes = glyphAxes(font.axes, wght, ital)
                    gFaces[i] = internFace(glyphKey(faceKey, font.file?.absolutePath, font.ttcIndex, axes))
                    lastWeight = wght
                    lastItalic = ital
                }
                gIds[i] = shaped.getGlyphId(i)
                val gx = shaped.getGlyphX(i)
                val gy = shaped.getGlyphY(i)
                // For combining marks / diacritics (e.g. Arabic harakat, Devanagari matras,
                // Thai tone marks), TextRunShaper can report gx[i+1] < gx[i] or equal gx.
                // Advance monotonically along the high-water pen so every glyph's visual x
                // (`pen + xOffset`) reproduces `gx` exactly instead of drifting backward.
                val nextX = if (i + 1 < count) shaped.getGlyphX(i + 1) else totalAdvance
                val adv = if (i + 1 == count) {
                    (totalAdvance - pen).coerceAtLeast(0f)
                } else {
                    (nextX - pen).coerceAtLeast(0f)
                }
                gAdv[i] = adv
                gXOff[i] = gx - pen
                gYOff[i] = -gy
                pen += adv
            }
            // Font fallback shapes left to right. Interpolating across a surrogate
            // pair can put the next face on the same character and erase the first.
            val gUtf16 = if (!isRtl && faces.size > 1) {
                val units = FloatArray(safeLen)
                measure(units)
                mixedFontClusters(safeStart, FloatArray(count) { shaped.getGlyphX(it) }, units)
            } else {
                IntArray(count) { i ->
                    val frac = i * safeLen / count
                    safeStart + if (isRtl) safeLen - 1 - frac else frac
                }
            }
            return packRun(totalAdvance, faces, gIds, gFaces, gAdv, gXOff, gYOff, gUtf16)
        }

        // Pre-API-31 fallback: per-code-unit advances from `Paint.getTextRunAdvances`.
        val fIdx = internFace(faceKey)
        val advances = FloatArray(safeLen)
        val total = if (safeLen > 0) measure(advances) else 0f
        val gIds = IntArray(safeLen)
        val gFaces = IntArray(safeLen) { fIdx }
        val gXOff = FloatArray(safeLen)
        val gYOff = FloatArray(safeLen)
        val gUtf16 = IntArray(safeLen)
        for (i in 0 until safeLen) {
            val u = safeStart + i
            gIds[i] = context[u].code
            gUtf16[i] = u
        }
        return packRun(total, faces, gIds, gFaces, advances, gXOff, gYOff, gUtf16)
    }

    // PositionedGlyphs has no source indices. Paint assigns the cluster's width to
    // its first UTF-16 unit, so the sums of those widths are where the clusters begin.
    // A glyph belongs to the cluster that begins nearest to it. Do not go by advances:
    // a mark can come before its letter and to its right, as in pointed Hebrew, and
    // the glyph before the mark then seems to reach into that letter.
    internal fun mixedFontClusters(start: Int, x: FloatArray, units: FloatArray): IntArray {
        val edges = FloatArray(units.size)
        for (i in 1..units.lastIndex) edges[i] = edges[i - 1] + units[i - 1]
        var unit = 0
        return IntArray(x.size) { i ->
            while (unit > 0 && x[i] - edges[unit - 1] < edges[unit] - x[i]) unit--
            // Units without a width share an edge with the next cluster. Take the last.
            while (unit < edges.lastIndex &&
                (edges[unit + 1] == edges[unit] || edges[unit + 1] - x[i] <= x[i] - edges[unit])
            ) {
                unit++
            }
            start + unit
        }
    }

    private fun packRun(
        totalAdvance: Float,
        faces: List<String>,
        gIds: IntArray,
        gFaces: IntArray,
        gAdv: FloatArray,
        gXOff: FloatArray,
        gYOff: FloatArray,
        gUtf16: IntArray,
    ): ByteArray {
        val out = ByteArrayOutputStream(32 + gIds.size * 22)
        val scratch = ByteBuffer.allocate(24).order(ByteOrder.LITTLE_ENDIAN)
        scratch.putFloat(totalAdvance)
        scratch.putInt(faces.size)
        out.write(scratch.array(), 0, 8)
        for (f in faces) {
            val utf8 = f.toByteArray(Charsets.UTF_8)
            scratch.clear()
            scratch.putShort(utf8.size.toShort())
            out.write(scratch.array(), 0, 2)
            out.write(utf8)
        }
        scratch.clear()
        scratch.putInt(gIds.size)
        out.write(scratch.array(), 0, 4)
        for (i in gIds.indices) {
            scratch.clear()
            scratch.putInt(gIds[i])
            scratch.putShort(gFaces[i].toShort())
            scratch.putFloat(gAdv[i])
            scratch.putFloat(gXOff[i])
            scratch.putFloat(gYOff[i])
            scratch.putInt(gUtf16[i])
            out.write(scratch.array(), 0, 22)
        }
        return out.toByteArray()
    }

    /** Returns `[ascent, descent, leading, xHeight]` in pixels (positive magnitudes). */
    fun fontMetrics(faceKey: String, sizePx: Float, weight: Int): FloatArray {
        val paint = makePaint(faceKey, sizePx, weight, "")
        val fm = paint.fontMetrics
        val ascent = (-fm.ascent).coerceAtLeast(0f)
        val descent = fm.descent.coerceAtLeast(0f)
        val leading = fm.leading.coerceAtLeast(0f)
        val xHeight = ascent * 0.52f
        return floatArrayOf(ascent, descent, leading, xHeight)
    }

    /** Returns sorted UTF-8 byte boundary offsets from Android ICU `BreakIterator`. */
    fun wordBoundaries(text: String, langTag: String): IntArray {
        val locale = if (langTag.isNotEmpty()) Locale.forLanguageTag(langTag) else Locale.getDefault()
        val iter = BreakIterator.getLineInstance(locale)
        iter.setText(text)
        // Precompute UTF-16 index -> UTF-8 byte offset map.
        val u16ToUtf8 = IntArray(text.length + 1)
        var bytePos = 0
        var i = 0
        while (i < text.length) {
            u16ToUtf8[i] = bytePos
            val cp = text.codePointAt(i)
            val uLen = Character.charCount(cp)
            val bLen = when {
                cp <= 0x7F -> 1
                cp <= 0x7FF -> 2
                cp <= 0xFFFF -> 3
                else -> 4
            }
            if (uLen == 2 && i + 1 < text.length) {
                u16ToUtf8[i + 1] = bytePos
            }
            bytePos += bLen
            i += uLen
        }
        u16ToUtf8[text.length] = bytePos

        val out = ArrayList<Int>()
        var boundary = iter.first()
        while (boundary != BreakIterator.DONE) {
            if (boundary in 0..text.length) {
                out.add(u16ToUtf8[boundary])
            }
            boundary = iter.next()
        }
        return out.toIntArray()
    }
}

package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.fonts.Font
import android.graphics.fonts.FontStyle
import android.graphics.fonts.FontVariationAxis
import android.graphics.fonts.SystemFonts
import android.os.Build
import java.io.File
import java.util.TreeMap
import kotlin.math.max
import kotlin.math.min
import kotlin.math.round

/**
 * Android Tier-2 glyph renderer (`LLP 1186` Q6, `LLP 1186.003`, `LLP 1236.000` D2/D4).
 *
 * Paints decoded `EXGL` v1–v3 glyph documents (`ExglWire.DecodedDocument`) natively via
 * Android API 31+ `Canvas.drawGlyphs` with variable-font axis fidelity (`path#ttcIndex?axes`),
 * pre-validating every run's font before painting so any unresolvable font or invalid payload
 * falls back cleanly to `ExactCanvasView.drawTextFast`.
 */
class GlyphTextRenderer {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val decoPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val fontCache = HashMap<String, Font?>()
    private val bundled = HashMap<Long, Font?>()
    private val scaledPos = FloatArray(1024)
    private var fontRegistry: ExactFontRegistry? = null

    fun attachFonts(registry: ExactFontRegistry?) {
        fontRegistry = registry
        fontCache.clear()
    }

    fun clearCaches() {
        fontCache.clear()
    }

    /**
     * Whether [draw] paints `doc`. Every font is resolved before the first draw call, so that a
     * text never mixes glyph-drawn and fallback-drawn runs.
     */
    fun draws(doc: ExglWire.DecodedDocument, faceKeys: Map<Int, String>): Boolean =
        Build.VERSION.SDK_INT >= 31 && doc.lines.isNotEmpty() && doc.lines.all { line ->
            line.runs.all { it.glyphIds.isEmpty() || fontOf(it, faceKeys) != null }
        }

    /**
     * Paints `doc` onto `canvas`. Returns `false` if the document is empty, API < 31 cannot
     * draw native glyphs, or any run's font cannot be resolved (leaving the canvas clean so
     * the caller falls back to `drawTextFast`). The selection of `view` goes above the backgrounds of the runs.
     */
    fun draw(
        canvas: Canvas,
        scene: SceneState,
        node: SceneNode,
        doc: ExglWire.DecodedDocument,
        faceKeys: Map<Int, String>,
        density: Float,
        isDarkMode: Boolean,
        view: ExactCanvasView? = null,
    ): Boolean {
        if (!draws(doc, faceKeys)) return false

        if (INLINE_PARAGRAPHS) scene.runBackgrounds(node)?.let { drawBackgrounds(canvas, doc, it, density) }
        if (TEXT_SELECTION && view != null) scene.drawHighlight(view, canvas, node, shaped = true)

        val fallbackColor = if (isDarkMode) 0xFFF8FAFC.toInt() else 0xFF0F172A.toInt()
        val defaultArgb = if (node.hasTextColor) node.textColor else fallbackColor

        // The wire names only the light color of a run, and joins neighbours that differ in the dark one.
        val inks = if (INLINE_PARAGRAPHS) scene.runInks(node, defaultArgb) else null
        val lineInks = scene.runLineInks(node, defaultArgb, density) { owner, strike ->
            val size = owner.fontSize * density
            (if (strike) -size * 0.30f else underlineTop(size, density)) to lineThickness(size)
        }
        for (line in doc.lines) {
            for (run in line.runs) {
                val count = run.glyphIds.size
                if (count == 0) continue
                val fontSizePx = Float.fromBits(run.sizeBits) * density
                val font = fontOf(run, faceKeys) ?: return false
                paint.textSize = fontSizePx

                val pos = if (count * 2 <= scaledPos.size) scaledPos else FloatArray(count * 2)
                for (i in 0 until count) {
                    pos[i * 2] = run.positions[i * 2] * density
                    pos[i * 2 + 1] = run.positions[i * 2 + 1] * density
                }
                var from = 0
                while (from < count) {
                    val color = run.styleAt(from, inks) ?: defaultArgb
                    val lines = run.styleAt(from, lineInks)
                    var to = from + 1
                    while (to < count && (run.styleAt(to, inks) ?: defaultArgb) == color && run.styleAt(to, lineInks) == lines) to++
                    paint.color = color
                    scene.drawInk(node, canvas, paint, density) {
                        val baseline = (line.originY + line.baseline) * density
                        drawDecorated(canvas, run, from, to, baseline, fontSizePx, density, lines) {
                            canvas.drawGlyphs(run.glyphIds, from, pos, from * 2, to - from, font, paint)
                        }
                    }
                    from = to
                }
            }
        }
        return true
    }

    /** What [runs] says of the run that holds a glyph. */
    private fun <T> ExglWire.GlyphRun.styleAt(glyph: Int, runs: TreeMap<Int, T>?): T? {
        if (runs == null || sourceStarts.size != glyphIds.size) return null
        // An ellipsis stands for no text and takes the style beside it.
        val at = if (sourceStarts[glyph] < sourceEnds[glyph]) glyph else if (glyph > 0) glyph - 1 else 1
        return if (at < sourceStarts.size) runs.higherEntry(sourceStarts[at])?.value else null
    }

    private fun lineThickness(fontSizePx: Float) = max(1f, round(fontSizePx / 16f))

    private fun underlineTop(fontSizePx: Float, density: Float) = max(1.8f * density, fontSizePx * 0.12f)

    private inline fun drawDecorated(
        canvas: Canvas, run: ExglWire.GlyphRun, from: Int, to: Int,
        baseline: Float, fontSizePx: Float, density: Float, inks: LineInks?, glyphs: () -> Unit,
    ) {
        if (run.decorations == 0 || run.advances.size != run.glyphIds.size) return glyphs()
        var minX = Float.POSITIVE_INFINITY
        var maxX = Float.NEGATIVE_INFINITY
        for (i in from until to) {
            val x0 = run.positions[i * 2] * density
            val adv = run.advances[i] * density
            minX = min(minX, min(x0, x0 + adv))
            maxX = max(maxX, max(x0, x0 + adv))
        }
        if (maxX <= minX) return glyphs()
        val thickness = lineThickness(fontSizePx)
        val uy = baseline + inks.underlineAt(underlineTop(fontSizePx, density), density)
        val sy = baseline - fontSizePx * 0.30f
        canvas.drawOuterLines(inks, minX, maxX, baseline, paint)
        canvas.drawInkedLines(inks, minX, maxX, baseline, uy, sy, thickness, paint, glyphs)
        val plain = run.decorations and inks.plain
        if (plain and ExglWire.DECO_UNDERLINE != 0) canvas.drawRect(minX, uy, maxX, uy + thickness, paint)
        if (plain and ExglWire.DECO_LINE_THROUGH != 0) canvas.drawRect(minX, sy, maxX, sy + thickness, paint)
    }

    /**
     * A glyph shows the run that holds its first byte, so a space collapsed across two runs belongs
     * to the first. The room up to the next glyph, such as letter spacing, belongs to the glyph before it.
     * A combining mark has no room of its own and may sit before the letter it marks.
     */
    private fun drawBackgrounds(
        canvas: Canvas, doc: ExglWire.DecodedDocument, runs: TreeMap<Int, Int>, density: Float,
    ) {
        // The surface would show through where two antialiased edges meet between pixels.
        decoPaint.isAntiAlias = false
        for (line in doc.lines) {
            var left = 0f
            var lastX = 0f
            var lastEnd = 0f
            decoPaint.color = 0
            fun fillTo(nextX: Float) {
                // Negative spacing can place the next glyph behind the current one.
                val right = if (nextX <= lastX) lastEnd else nextX
                if (decoPaint.color == 0 || right <= left) return
                canvas.drawRect(
                    left * density, line.originY * density, right * density,
                    (line.originY + line.height) * density, decoPaint,
                )
            }
            for (run in line.runs) {
                for (i in run.sourceStarts.indices) {
                    if (run.advances[i] == 0f) continue
                    val start = run.sourceStarts[i]
                    // An ellipsis has no source.
                    val color = if (start < run.sourceEnds[i]) runs.higherEntry(start)?.value ?: 0 else 0
                    val x = run.positions[i * 2]
                    if (color != decoPaint.color) {
                        fillTo(x)
                        decoPaint.color = color
                        left = x
                    }
                    lastX = x
                    lastEnd = x + run.advances[i]
                }
            }
            fillTo(line.originX + line.used)
        }
        decoPaint.isAntiAlias = true
    }

    /** With the uniform renderer a face is a bundled one, or one of `faceKeys` when it is negative. */
    private fun fontOf(run: ExglWire.GlyphRun, faceKeys: Map<Int, String>): Font? {
        if (!UNIFORM || run.faceIndex < 0) {
            return resolveApi31Font(faceKeys[run.faceIndex and Int.MAX_VALUE] ?: "sans-serif")
        }
        return bundled.getOrPut(run.faceIndex.toLong() shl 32 or run.sizeBits.toLong()) {
            bundledFont(run.faceIndex, Float.fromBits(run.sizeBits))
        }
    }

    internal fun resolveApi31Font(faceKey: String): Font? {
        if (Build.VERSION.SDK_INT < 31) return null
        if (fontCache.containsKey(faceKey)) return fontCache[faceKey]
        val resolved = try {
            if (faceKey.startsWith("stack:") || faceKey.startsWith("family:") || faceKey.startsWith("asset:")) {
                fontRegistry?.resolveApi31Font(faceKey)
            } else if (faceKey.startsWith("/")) {
                val queryIdx = faceKey.indexOf('?')
                val basePart = if (queryIdx > 0) faceKey.substring(0, queryIdx) else faceKey
                val axesSpec = if (queryIdx > 0) faceKey.substring(queryIdx + 1) else ""
                val hash = basePart.lastIndexOf('#')
                val path = if (hash > 0) basePart.substring(0, hash) else basePart
                val ttc = if (hash > 0) basePart.substring(hash + 1).toIntOrNull() ?: 0 else 0
                val file = File(path)
                if (file.canRead()) {
                    if (axesSpec.isNotEmpty()) {
                        try {
                            val builder = Font.Builder(file).setTtcIndex(ttc)
                            val axes = FontVariationAxis.fromFontVariationSettings(axesSpec)
                            if (axes != null && axes.isNotEmpty()) {
                                builder.setFontVariationSettings(axes)
                            }
                            builder.build()
                        } catch (_: Throwable) {
                            Font.Builder(file).setTtcIndex(ttc).build()
                        }
                    } else {
                        Font.Builder(file).setTtcIndex(ttc).build()
                    }
                } else {
                    null
                }
            } else {
                val wantWeight = if (faceKey.contains(":bold")) FontStyle.FONT_WEIGHT_BOLD else FontStyle.FONT_WEIGHT_NORMAL
                val wantSlant = if (faceKey.contains(":italic")) FontStyle.FONT_SLANT_ITALIC else FontStyle.FONT_SLANT_UPRIGHT
                val wantMono = faceKey.startsWith("monospace")
                val wantSerif = faceKey.startsWith("serif")
                val fonts = SystemFonts.getAvailableFonts()
                var best: Font? = null
                var bestScore = Int.MAX_VALUE
                for (f in fonts) {
                    val name = f.file?.name?.lowercase() ?: continue
                    val familyPenalty = when {
                        wantMono && !name.contains("mono") -> 2000
                        wantSerif && !name.contains("serif") -> 2000
                        !wantMono && !wantSerif && (name.contains("mono") || name.contains("serif")) -> 500
                        else -> 0
                    }
                    val st = f.style
                    val score = familyPenalty +
                        kotlin.math.abs(st.weight - wantWeight) +
                        if (st.slant == wantSlant) 0 else 400
                    if (score < bestScore) {
                        bestScore = score
                        best = f
                    }
                }
                best
            }
        } catch (_: Throwable) {
            null
        }
        fontCache[faceKey] = resolved
        return resolved
    }

    companion object {
        /** The glyphs for one part of the source, from their left to their right edge on a line. Several letters can share a glyph. */
        class Cluster(val line: ExglWire.DecodedLine, val start: Int, val end: Int, var left: Float, var right: Float)

        private fun clusters(line: ExglWire.DecodedLine): List<Cluster> {
            val found = ArrayList<Cluster>()
            for (run in line.runs) {
                for (i in run.sourceStarts.indices) {
                    val left = run.positions[i * 2]
                    val right = left + run.advances[i]
                    // A combining mark has no room of its own.
                    if (right <= left) continue
                    val last = found.lastOrNull()
                    if (last != null && last.start == run.sourceStarts[i] && last.end == run.sourceEnds[i]) {
                        last.left = min(last.left, left)
                        last.right = max(last.right, right)
                    } else found.add(Cluster(line, run.sourceStarts[i], run.sourceEnds[i], left, right))
                }
            }
            return found
        }

        /** The glyphs nearest to a point (in dp), on the line nearest to it. */
        fun clusterAt(doc: ExglWire.DecodedDocument, xDp: Float, yDp: Float): Cluster? {
            val line = doc.lines.minByOrNull { max(it.originY - yDp, yDp - it.originY - it.height).coerceAtLeast(0f) } ?: return null
            return clusters(line).minByOrNull { max(it.left - xDp, xDp - it.right).coerceAtLeast(0f) }
        }

        /** The glyphs for the character at [byte], or the last ones before it, or the first ones of the text. */
        fun clusterFor(doc: ExglWire.DecodedDocument, byte: Int): Cluster? {
            val shown = doc.lines.flatMap(::clusters).filter { it.start < it.end }
            return shown.filter { it.start <= byte }.maxByOrNull { it.start } ?: shown.minByOrNull { it.start }
        }

        /**
         * Visual selection highlight rectangles (in dp) covering `[startByte, endByte)`. [edge] gives the place
         * of a byte inside a cluster. Without it, a cluster belongs to the range that holds its first byte.
         */
        fun selectionRects(
            doc: ExglWire.DecodedDocument, startByte: Int, endByte: Int, edge: ((Cluster, Int) -> Float)? = null,
        ): List<RectF> {
            if (startByte >= endByte) return emptyList()
            val rects = ArrayList<RectF>()
            for (line in doc.lines) {
                var open: RectF? = null
                fun add(left: Float, right: Float, selected: Boolean) {
                    if (right <= left) return
                    val rect = open
                    // Letter spacing between two selected glyphs is selected too.
                    if (!selected) open = null
                    else if (rect != null) rect.right = max(rect.right, right)
                    else open = RectF(left, line.originY, right, line.originY + line.height).also { rects.add(it) }
                }
                for (glyphs in clusters(line).sortedBy { it.left }) {
                    val (from, to) = glyphs.start to glyphs.end
                    val cut = edge != null && from < endByte && to > startByte && (from < startByte || to > endByte)
                    if (edge == null || !cut) {
                        add(glyphs.left, glyphs.right, from < to && from in startByte until endByte)
                        continue
                    }
                    val first = edge(glyphs, max(from, startByte))
                    val last = edge(glyphs, min(to, endByte))
                    add(glyphs.left, min(first, last), false)
                    add(min(first, last), max(first, last), true)
                    add(max(first, last), glyphs.right, false)
                }
            }
            return rects
        }
    }
}

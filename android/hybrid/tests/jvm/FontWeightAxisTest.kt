package exact.android

import android.graphics.fonts.FontVariationAxis
import android.graphics.text.PositionedGlyphs.NO_OVERRIDE
import exact.android.ExactFontRegistry.FontAsset

internal object FontWeightAxisTest {
    fun run() {
        val path = "app_assets/fonts/Variable.ttf"
        val full = FontAsset(path, 100, 900)
        val families = mapOf(
            "Full" to full,
            "Limited" to FontAsset(path, 400, 700),
            "Static" to FontAsset("app_assets/fonts/Regular.ttf"),
        )
        fun select(vararg members: String) = ExactFontRegistry.resolveStackAssetPathWith(
            members = members.toList(),
            lookupAsset = families::get,
            isInstalled = { it == "Roboto" },
        )
        requireHybridEquals(null, select("sans-serif", "Full"), "generic before bundled")
        requireHybridEquals(null, select("Roboto", "Full"), "installed before bundled")
        requireHybridEquals(full, select("Missing", "Full", "sans-serif"), "missing family falls through")
        requireHybridEquals(full, select("Full", "sans-serif"), "bundled before generic")

        fun axis(family: String, weight: Int) = checkNotNull(select(family)).weightAxisFor(weight)
        requireHybridEquals("'wght' 900", axis("Full", 900), "full range of a shared file")
        requireHybridEquals("'wght' 700", axis("Limited", 900), "upper limit of the selected family")
        requireHybridEquals("'wght' 400", axis("Limited", 100), "lower limit of the selected family")
        requireHybridEquals("'wght' 525", axis("Limited", 525), "intermediate weight")
        requireHybridEquals("'wght' 400", axis("Full", 400), "the file default can differ from 400")
        requireHybridEquals(null, axis("Static", 700), "a face of one weight has no axis to set")

        val limited = checkNotNull(select("Limited"))
        requireHybridEquals("'wght' 400", full.glyphAxes(400, ""), "regular glyphs use the measured weight")
        requireHybridEquals("'wght' 700", limited.glyphAxes(900, ""), "glyphs use the same upper limit")
        val shaped = "'wght' 525,'opsz' 14"
        requireHybridEquals(shaped, limited.glyphAxes(700, shaped), "preserve the shaper's axes")

        val shaper = Tier2Shaper()
        val width = FontVariationAxis("wdth", 100f)
        val roboto = arrayOf(width)
        requireHybridEquals(
            "'wdth' 100.0,'wght' 700.0,'ital' 1.0", shaper.glyphAxes(roboto, 700f, 1f),
            "bold italic with the same base font as regular",
        )
        val varied = arrayOf(FontVariationAxis("wght", 500f), width, FontVariationAxis("ital", 1f))
        requireHybridEquals(
            "'wdth' 100.0,'wght' 400.0,'ital' 0.0", shaper.glyphAxes(varied, 400f, 0f),
            "replace both axes once, including an explicit upright override",
        )
        requireHybridEquals(
            "'wght' 500.0,'wdth' 100.0,'ital' 0.0", shaper.glyphAxes(varied, NO_OVERRIDE, 0f),
            "leave the fallback font's weight alone",
        )
        requireHybridEquals("'wght' 525.0", shaper.glyphAxes(null, 525f, NO_OVERRIDE), "weight alone")
        requireHybridEquals("'wdth' 100.0", shaper.glyphAxes(roboto, NO_OVERRIDE, NO_OVERRIDE), "original axes")
        requireHybridEquals("", shaper.glyphAxes(null, NO_OVERRIDE, NO_OVERRIDE), "static face")

        // A wrapped line is shaped with the key that its paragraph resolved to.
        val inter = shaper.glyphKey("stack:Inter:w700", null, 0, "'wght' 700.0")
        requireHybridEquals("stack:Inter:w700#0?'wght' 700.0", inter, "app font")
        requireHybridEquals(inter, shaper.glyphKey(inter, null, 0, "'wght' 700.0"), "one suffix on a wrapped line")
        val italic = shaper.glyphKey("sans-serif:italic", "/system/fonts/Roboto-Regular.ttf", 0, "'ital' 1.0")
        requireHybridEquals("/system/fonts/Roboto-Regular.ttf#0?'ital' 1.0", italic, "system font")
        requireHybridEquals(true, shaper.isItalic("sans-serif:italic"), "requested slant")
        requireHybridEquals(true, shaper.isItalic(italic), "slant of a wrapped line")
        requireHybridEquals(false, shaper.isItalic(italic.replace("1.0", "0.0")), "explicit upright axis")
        requireHybridEquals("stack:Inter", shaper.glyphKey("stack:Inter", null, 0, ""), "plain app font")
        requireHybridEquals("/a.ttc#2", shaper.glyphKey("sans-serif", "/a.ttc", 2, ""), "font collection")
    }
}

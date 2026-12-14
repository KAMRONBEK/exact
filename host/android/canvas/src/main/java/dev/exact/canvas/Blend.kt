package dev.exact.canvas

import android.graphics.BlendMode

/** CSS `mix-blend-mode` values in exact2's schema order (op 56); index 0, `normal`, is no blend mode (source-over). */
private val MIX_BLEND_MODES = arrayOf(
    null, BlendMode.MULTIPLY, BlendMode.SCREEN, BlendMode.OVERLAY, BlendMode.DARKEN, BlendMode.LIGHTEN,
    BlendMode.COLOR_DODGE, BlendMode.COLOR_BURN, BlendMode.HARD_LIGHT, BlendMode.SOFT_LIGHT, BlendMode.DIFFERENCE,
    BlendMode.EXCLUSION, BlendMode.HUE, BlendMode.SATURATION, BlendMode.COLOR, BlendMode.LUMINOSITY,
)

/** The paint blend mode for CSS `mix-blend-mode` [mode] (op 56), or null for `normal` and a value it does not know.
 * Skia's separable and non-separable modes are those of Compositing and Blending Level 1 (§5.3, §5.8). */
internal fun mixBlendMode(mode: Int): BlendMode? = MIX_BLEND_MODES.getOrNull(mode)

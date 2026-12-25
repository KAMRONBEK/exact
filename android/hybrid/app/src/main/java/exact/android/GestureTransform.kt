package exact.android

import kotlin.math.abs

internal fun GestureController.TransformState?.heightOr(layoutHeight: Float): Float {
    val sampled = this?.heightOverride ?: return layoutHeight
    return if (sampled.isFinite() && sampled >= 0f) sampled else layoutHeight
}

internal fun GestureController.TransformState?.opacityOr(authored: Float): Float {
    val sampled = this?.opacityOverride ?: return authored
    return if (sampled.isNaN()) authored else sampled
}

/** The opacity that a box with the [authored] one is drawn with. */
internal fun GestureController.TransformState?.drawnOpacity(authored: Float): Float =
    opacityOr(authored) * (this?.opacity ?: 1f)

/**
 * [drawnOpacity] for a native view and the boxes around it. A press or a transition that passes zero
 * keeps a trace that nobody sees, so the view stays mounted and paints the page behind it.
 */
internal fun GestureController.TransformState?.mountedOpacity(authored: Float): Float =
    maxOf(opacityOr(authored), minOf(authored, 0.001f)) * (this?.opacity ?: 1f)

/** This transform without a running fade. */
internal fun GestureController.TransformState.unfaded(): GestureController.TransformState {
    if (opacityOverride.isNaN()) return this
    val from = this
    return GestureController.TransformState().apply {
        tx = from.tx
        ty = from.ty
        scale = from.scale
        rotateDeg = from.rotateDeg
        opacity = from.opacity
        heightOverride = from.heightOverride
    }
}

open class GestureTransform {
    var tx: Float = 0f
    var ty: Float = 0f
    var scale: Float = 1f
    var rotateDeg: Float = 0f
    var opacity: Float = 1f
    var heightOverride: Float = Float.NaN

    /** The drawn opacity in place of the authored one while an opacity transition runs. */
    var opacityOverride: Float = Float.NaN

    internal fun readSample(values: DoubleArray) {
        tx = values[0].toFloat()
        ty = values[1].toFloat()
        scale = values[2].toFloat().coerceAtLeast(0.05f)
        rotateDeg = values[3].toFloat()
        opacity = values[4].toFloat().coerceIn(0f, 1f)
        heightOverride = values[5].toFloat()
    }

    fun hasNonIdentity(): Boolean =
        abs(tx) > 0.01f ||
            abs(ty) > 0.01f ||
            abs(scale - 1f) > 0.0005f ||
            abs(rotateDeg) > 0.01f ||
            abs(opacity - 1f) > 0.002f ||
            !opacityOverride.isNaN()
}

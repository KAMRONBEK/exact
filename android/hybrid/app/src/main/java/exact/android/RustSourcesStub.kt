@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

internal const val RUST_SOURCES = false

internal fun wake(handle: Long, nowMs: Long): Boolean = false

internal inline fun createStandalone(
    plan: ByteArray, kept: ByteArray?, width: Float, height: Float, font: WindowFont,
    top: Float, right: Float, bottom: Float, left: Float, dark: Boolean,
    measurer: TextMeasurer, waker: AuthFenceWaker,
): Long = Native.createWithKept(
    plan, kept, width, height, font, top, right, bottom, left, dark, measurer,
)

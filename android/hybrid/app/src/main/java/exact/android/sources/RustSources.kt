@file:JvmName("RustSources")
package exact.android

internal const val RUST_SOURCES = true

internal external fun wake(handle: Long, nowMs: Long): Boolean

internal external fun createStandalone(
    plan: ByteArray, kept: ByteArray?, width: Float, height: Float, font: WindowFont,
    top: Float, right: Float, bottom: Float, left: Float, dark: Boolean,
    measurer: TextMeasurer, waker: AuthFenceWaker,
): Long

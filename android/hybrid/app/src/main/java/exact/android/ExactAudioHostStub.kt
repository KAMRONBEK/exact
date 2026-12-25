@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import java.nio.ByteBuffer

/** Compiled into APKs without an `audio`. The constant leaves no class, field or call behind. */
internal const val EXACT_AUDIO = false
typealias AudioActivity = HapticActivity

internal inline fun AudioActivity.bindAudio(stories: Any?, address: (String) -> String) {}
internal inline fun AudioActivity.applyAudio(tail: ByteBuffer) {}
internal inline fun AudioActivity.clearAudio() {}

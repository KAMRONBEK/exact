@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")

package exact.android

internal const val WORLD_MODELS = false
internal typealias ModelMount = Any
internal inline fun ModelMount.closeModels() {}
internal inline fun ModelMount.controller(game: Any) = Unit
internal inline fun drainModels(session: Long, root: android.widget.FrameLayout?, find: (Int, Int) -> Unit?) {}

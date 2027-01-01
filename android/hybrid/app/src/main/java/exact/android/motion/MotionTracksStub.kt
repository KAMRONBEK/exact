package exact.android

/** A canvas with no gesture player can still animate a layout change or an exit. */
@Suppress("UNUSED_PARAMETER")
internal fun GestureController.motionTracks(id: Int) = emptyList<String>()

@Suppress("UNUSED_PARAMETER")
internal fun GestureController.animationStart(id: Int): String? = null

package exact.android

private object MotionResultsNative {
    @JvmStatic external fun tracks(handle: Long, node: Long, now: Double, starting: String?): String
}

/** What the player of a canvas plays on a box. [starting] is the row of keyframes that the box has yet to start. */
private fun playerTracks(handle: Long, key: Long, now: Double, starting: String?): List<String> {
    val rows = MotionResultsNative.tracks(handle, key, now, starting).lines()
    if (rows.none { it.startsWith('@') }) return rows.filter { it.isNotEmpty() }
    // CSS pairs equal names from the end, including paused and endless entries.
    val counts = HashMap<String, Int>()
    return rows.asReversed().mapNotNull { row ->
        if (!row.startsWith('@')) return@mapNotNull row.takeIf { it.isNotEmpty() }
        val name = row.substringBefore(' ')
        val rank = counts[name] ?: 0
        counts[name] = rank + 1
        if (row.endsWith(" inactive")) null else "@$rank $row"
    }
}

/** The motions of a box that end by themselves or have ended, whether its own styles or a gesture's play them. */
internal fun GestureController.motionTracks(id: Int): List<String> {
    val h = handle
    if (h == 0L) return emptyList()
    val now = nowSeconds()
    val slot = styles[id]
    val starting = when {
        slot?.pending != true -> null
        // Without system animations they end as they start.
        reducedMotion() -> ""
        else -> slot.style.keyframes.orEmpty().let {
            if (ANIMATION_START && it.startsWith('@')) timedKeyframes(it) else it
        }
    }
    val own = if (slot == null) emptyList() else playerTracks(h, styleKey(id), now, starting)
    val source = if (registrations[id]?.kind == 0) id else photos[id] ?: sheets[id] ?: return own
    return own + playerTracks(h, source.toLong(), now, null).map { "gesture $it" }
}

/** The explicit start of the keyframes on a box, as their row writes it. */
internal fun GestureController.animationStart(id: Int): String? =
    styles[id]?.style?.keyframes?.takeIf { it.startsWith('@') }?.substringBefore(':')

package exact.android

internal const val EXACT_PAGE = true
internal typealias PageSlot = ExactPage

internal fun pageHost(
    owner: OwnerGate,
    handleProvider: () -> Long,
    elapsedMs: () -> Long,
    onChanged: () -> Unit,
): PageSlot = ExactPage(owner, handleProvider, elapsedMs, onChanged)

internal object PageNative {
    @JvmStatic external fun set(handle: Long, nowMs: Long, focused: Boolean, hidden: Boolean): Boolean
}

/**
 * Reports the activity to `exactPage()`: hidden from `onStop` until `onStart`, as a web page is
 * while its tab is in the background, and focused while its window has input focus.
 */
internal class ExactPage(
    private val owner: OwnerGate,
    private val handleProvider: () -> Long,
    private val elapsedMs: () -> Long,
    private val onChanged: () -> Unit,
) {
    private var started = false
    private var focused = false

    fun onStart() {
        started = true
        publish()
    }

    fun onStop() {
        started = false
        publish()
    }

    fun onWindowFocusChanged(hasFocus: Boolean) {
        focused = hasFocus
        publish()
    }

    private fun publish() {
        val hidden = !started
        val hasFocus = focused
        owner.post {
            if (owner.isClosed()) return@post
            val handle = handleProvider()
            if (handle == 0L) return@post
            if (PageNative.set(handle, elapsedMs(), hasFocus, hidden)) onChanged()
        }
    }
}

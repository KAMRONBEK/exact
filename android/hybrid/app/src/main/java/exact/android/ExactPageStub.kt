@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

/**
 * Zero-class, compile-time-inlined page stub compiled into Android APKs whose plan does not read
 * `exactPage()`'s `visibilityState` or `hasFocus` (`P9`). Replaced by `page/ExactPage.kt` when
 * `--has-page == 1` (`--cfg exact_page`).
 */
internal const val EXACT_PAGE = false
internal typealias PageSlot = Any

internal inline fun pageHost(
    owner: OwnerGate,
    handleProvider: () -> Long,
    elapsedMs: () -> Long,
    onChanged: () -> Unit,
): PageSlot? = null

internal inline fun PageSlot.onStart() {}
internal inline fun PageSlot.onStop() {}
internal inline fun PageSlot.onWindowFocusChanged(hasFocus: Boolean) {}

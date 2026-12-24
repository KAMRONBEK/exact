@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.view.inputmethod.InputConnection

internal const val FIELD_COMPOSITION = false
internal typealias CompositionHost = FieldSchemeHost
internal typealias CompositionBinding = FieldSchemeBinding

internal fun ExactFieldHost.bindCompletions(
    post: (Runnable) -> Boolean, session: () -> Long, now: () -> Long,
    settle: (Long, Long, Int, Int, Boolean, FieldSettlement) -> Unit,
) {}
internal fun ExactFieldHost.FieldBinding.sampleComposition() {}
internal fun ExactFieldHost.FieldBinding.resetComposition() {}
internal fun ExactFieldHost.FieldBinding.trimComposition(start: Int, end: Int, length: Int) {}
internal var ExactFieldHost.FieldBinding.submitAfterBatch: Boolean
    get() = false
    set(value) {}
internal val ExactFieldHost.FieldBinding.hasMark: Boolean get() = false
internal fun ExactFieldHost.finishComposition(
    binding: ExactFieldHost.FieldBinding, submit: Boolean = false, flush: String? = null,
) = false
internal fun InputConnection.observeAttributes(changed: () -> Unit) = this

package exact.android

import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.TextAttribute

internal const val FIELD_COMPOSITION = true
private const val COMPLETION_BIT = 1 shl 22

internal object CompositionNative {
    @JvmStatic external fun finish(
        handle: Long, revision: Long, node: Int, generation: Int,
        value: String, data: String, secure: Boolean, nowMs: Long,
    ): Boolean
}

internal class FieldCompletion(val data: String, val end: FieldEnd)

internal open class CompositionHost : FieldSchemeHost() {
    var onCompletion: FieldDispatch<FieldCompletion>? = null
}

internal fun ExactFieldHost.bindCompletions(
    post: (Runnable) -> Boolean, session: () -> Long, now: () -> Long,
    settle: (Long, Long, Int, Int, Boolean, FieldSettlement) -> Unit,
) {
    onCompletion = FieldDispatch { id, rev, gen, completion, secure, onSettled ->
        post(Runnable {
            val h = session()
            val end = completion.end
            val ready = h != 0L &&
                (!end.edit || Native.text(h, rev, id, gen, end.value, secure, now()))
            val completed = ready &&
                CompositionNative.finish(h, rev, id, gen, end.value, completion.data, secure, now()) &&
                (!end.change ||
                    Native.nativeEvent(h, rev, id, gen, changeEvent(secure), end.value, now()))
            val accepted = completed && (!end.submit || Native.submit(h, rev, id, gen, now()))
            settle(h, rev, id, gen, accepted, onSettled)
        })
    }
}

internal open class CompositionBinding : FieldSchemeBinding() {
    var prefix = -1
    var suffix = 0
    var segment: String? = null
    var secureMark = false
    var submitAfterBatch = false
    val hasMark get() = prefix >= 0

    // The keyboard can move the mark before the length filter trims its earlier edit.
    fun trimComposition(start: Int, end: Int, length: Int) {
        prefix -= (minOf(prefix, end) - start).coerceAtLeast(0)
        suffix -= (end - maxOf(length - suffix, start)).coerceAtLeast(0)
    }

    fun resetComposition() {
        prefix = -1
        segment = null
        secureMark = false
        submitAfterBatch = false
    }
}

// Connections share the editable. Remember its surrounding text lengths while
// marked, then keep the committed segment through any later edits in the batch.
internal fun ExactFieldHost.FieldBinding.sampleComposition() {
    if (suppressWatch || fieldHints and COMPLETION_BIT == 0) return
    val text = view.text ?: return
    val start = BaseInputConnection.getComposingSpanStart(text)
    val end = BaseInputConnection.getComposingSpanEnd(text)
    if (start >= 0 && end > start) {
        prefix = start
        suffix = text.length - end
        secureMark = secureMark || isSecure
        segment = null
    } else if (hasMark && segment == null) {
        val last = text.length - suffix
        segment = if (prefix < last) text.substring(prefix, last) else ""
    }
}

internal fun ExactFieldHost.finishComposition(
    binding: ExactFieldHost.FieldBinding, end: FieldEnd? = null,
): Boolean {
    val data = binding.segment ?: return false
    val secure = binding.isSecure || binding.secureMark
    binding.resetComposition()
    val target = scene.nodes[binding.id] ?: return false
    if (target.generation != binding.generation || target.inert || target.isDisabled ||
        target.isReadonlyField || binding.fieldHints and COMPLETION_BIT == 0
    ) return false
    val deliver = onCompletion ?: return false
    val completion = FieldCompletion(data, end ?: FieldEnd(binding.view.text.toString()))
    binding.pendingTextPosts++
    deliver(binding.id, scene.revision, binding.generation, completion, secure, binding)
    return true
}

// Android forwards these overloads directly to the target, bypassing
// the two-argument overrides even when the IME passes a null attribute.
internal fun InputConnection.observeAttributes(changed: () -> Unit): InputConnection =
    object : InputConnectionWrapper(this, false) {
        override fun commitText(text: CharSequence, position: Int, attr: TextAttribute?) =
            super.commitText(text, position, attr).also { changed() }
        override fun setComposingText(text: CharSequence, position: Int, attr: TextAttribute?) =
            super.setComposingText(text, position, attr).also { changed() }
        override fun setComposingRegion(start: Int, end: Int, attr: TextAttribute?) =
            super.setComposingRegion(start, end, attr).also { changed() }
    }

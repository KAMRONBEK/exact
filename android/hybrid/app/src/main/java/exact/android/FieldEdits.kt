package exact.android

/** What Return or leaving a field sends, in this order. A step runs only when the app took the one before it. */
internal class FieldEnd(
    val value: String, val edit: Boolean = false, val change: Boolean = false, val submit: Boolean = false,
)

/** The event for a settled text. The high bit keeps a hidden one out of the app's record. */
internal fun changeEvent(secure: Boolean): Int =
    if (secure) ExactActivity.NATIVE_EVENT_CHANGE or (1 shl 8) else ExactActivity.NATIVE_EVENT_CHANGE

/** Send the `change` that leaving the field completes, after the edits in it. */
internal fun ExactFieldHost.finishChange(id: Int, binding: ExactFieldHost.FieldBinding) {
    if (binding.changeOnlyMode) {
        if (binding.changeDraftDirty) flushChangeDraft(id, binding)
        return
    }
    val target = scene.nodes[id] ?: return
    if (target.generation != binding.generation || target.inert || target.isDisabled || target.isReadonlyField) return
    val live = binding.view.text?.toString() ?: ""
    if (binding.takeChange(live)) dispatchEnd(id, binding, target.generation, FieldEnd(live, change = true))
}

private fun ExactFieldHost.FieldBinding.takeChange(text: String): Boolean {
    val start = changeStart ?: lastDispatchedText
    changeStart = null
    return reportsBoth && start != text
}

private fun ExactFieldHost.dispatchEnd(id: Int, binding: ExactFieldHost.FieldBinding, gen: Int, end: FieldEnd) {
    if (end.edit) binding.pendingTextPosts += 1
    onDispatchEnd(id, scene.revision, gen, end, binding.isSecure) { settledGen, _, queued ->
        if (binding.generation == settledGen) {
            if (end.edit) binding.pendingTextPosts = (binding.pendingTextPosts - 1).coerceAtLeast(0)
            binding.engineEditQueued = queued
            maybeReleaseHeldEngineText(binding)
        }
    }
}

internal fun ExactFieldHost.flushChangeDraft(id: Int, binding: ExactFieldHost.FieldBinding) {
    val target = scene.nodes[id] ?: return
    if (FIELD_LENGTH) binding.view.commitComposition()
    val value = binding.view.text?.toString() ?: ""
    binding.changeDraftDirty = false
    if (value == binding.changeDraftOriginal || target.isDisabled || target.isReadonlyField) {
        return
    }
    val rev = scene.revision
    val gen = target.generation
    val secureAtCapture = binding.isSecure
    binding.changeDraftOriginal = value
    binding.lastDispatchedText = value
    binding.pendingTextPosts += 1
    onDispatchText(id, rev, gen, value, secureAtCapture, binding)
}

internal fun ExactFieldHost.commitAndEnd(id: Int, binding: ExactFieldHost.FieldBinding, target: SceneNode, submit: Boolean) {
    val edit = binding.view
    // The keyboard has not finished the text. The change follows when the focus leaves.
    if (!submit && edit.inImeBatchEdit) return
    if (FIELD_LENGTH) edit.commitComposition() else edit.clearComposingText()
    if (FIELD_COMPOSITION && binding.hasMark) {
        binding.sampleComposition()
        if (edit.inImeBatchEdit) {
            binding.submitAfterBatch = submit
            return
        }
    }
    val live = edit.text?.toString() ?: ""
    val needsFlush = if (binding.changeOnlyMode) {
        binding.changeDraftDirty && live != binding.changeDraftOriginal
    } else {
        live != binding.lastDispatchedText
    }
    val end = FieldEnd(live, needsFlush, binding.takeChange(live), submit)
    if (needsFlush) {
        binding.lastDispatchedText = live
        binding.changeDraftOriginal = live
        binding.changeDraftDirty = false
    }
    if (FIELD_COMPOSITION && binding.hasMark && finishComposition(binding, end)) return
    if (submit || end.edit || end.change) dispatchEnd(id, binding, target.generation, end)
}

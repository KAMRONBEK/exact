package exact.android

import android.view.inputmethod.InputMethodManager
import java.nio.ByteBuffer

internal const val FIELD_COMMANDS = true

// One counter per surface invalidates requests still waiting for window focus.
internal open class FieldCommandHost : MarkdownHost() {
    var focusCommand = 0L
}

internal fun ExactFieldHost.applyFieldCommand(id: Int, blur: Boolean) {
    if (!isSurfaceActive()) return
    val node = scene.nodes[id]
    val binding = if (id == 0) {
        focusCommand++
        bindings.values.firstOrNull { it.view.isFocused }
    } else {
        bindings[id]?.takeIf { it.generation == node?.generation }
    } ?: return
    val edit = binding.view
    if (blur) {
        edit.pendingWindowFocus = null
        if (edit.isFocused) {
            edit.clearFocus()
            edit.context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(edit.windowToken, 0)
        }
        return
    }
    val generation = binding.generation
    // A shown dialog has a view root before its first traversal attaches the editor.
    if (node == null || node.inert || node.isCovered || node.isDisabled ||
        !edit.isShown || !edit.takeFocus()
    ) return
    val command = ++focusCommand
    savedFocusByScope.remove(scene.enclosingEntryVisit(id))
    if (edit.showSoftInputOnFocus) edit.postWithWindowFocus {
        if (command == focusCommand && isSurfaceActive() && bindings[id] === binding &&
            binding.generation == generation && scene.nodes[id]?.generation == generation &&
            edit.isFocused && edit.showSoftInputOnFocus
        ) {
            edit.context.getSystemService(InputMethodManager::class.java)?.showSoftInput(edit, 0)
        }
    }
}

/** `focus("id")` and `blur()`, for a field or for an element of [canvas] that takes keys. */
internal fun ExactFieldHost?.moveFocus(canvas: ExactCanvasView?, id: Int, blur: Boolean, choice: Boolean = false) = inOrder(id) {
    this?.applyFieldCommand(id, blur)
    if (FOCUS_GROUPS && !blur && canvas?.focusGroupButton(id, choice) == true) {
        if (CHOICE_KEYS && choice) canvas.followChoice(id)
        return@inOrder
    }
    if (KEY_SURFACES || SURFACE_KEYBOARD) canvas?.commandKeys(id, blur)
}

/** Select a range of the field that has the focus. Offsets past the text, or inside a character, move back to it. */
internal fun ExactFieldHost.selectRange(id: Int, anchor: Int, edge: Int) {
    val node = scene.nodes[id] ?: return
    val binding = bindings[id]?.takeIf { it.generation == node.generation && it.view.isFocused } ?: return
    if (!isSurfaceActive() || node.inert || node.isCovered || node.isDisabled) return
    // The next word from the keyboard would replace the one it still marks, not the selection.
    binding.endComposition()
    binding.view.restoreSelection(anchor, edge)
}

internal fun ByteBuffer.blursField(surface: Int, top: Int, field: Int): Boolean =
    surface == top && (position() until limit() step 24).any {
        getInt(it + 4) == 4 && (getInt(it) == 0 || getInt(it) == field)
    }

internal fun ByteBuffer.commandsField(row: Int) = getInt(row + 4) in 3 until REVEAL_TICKET

// Pass each run of reveals, including its insets, to the canvas in authored order.
internal inline fun ByteBuffer.applyFieldCommands(
    reveal: (ByteBuffer, Boolean) -> Unit, select: (id: Int, anchor: Int, edge: Int) -> Unit, field: (id: Int, kind: Int) -> Unit,
    format: (id: Int, words: String) -> Unit,
    replace: (Int, String, Int, Int, Int) -> Unit,
) {
    val end = limit()
    var start = position()
    // Only the last move may start a glide, even with field commands in between.
    var last = end - 24
    while (last >= start && !movesScroller(last)) last -= 24
    while (start < end) {
        if (commandsField(start)) {
            val kind = getInt(start + 4)
            if (MARKDOWN_FIELD && kind == 7) {
                format(getInt(start), toolbarText(start))
                start += 24
                continue
            }
            if (FIELD_TOOLBAR && kind in 8..11) {
                replace(getInt(start), toolbarText(start), getInt(start + 16), getInt(start + 20), kind - 8)
                start += 24
                continue
            }
            if (kind != 5) field(getInt(start), kind)
            if (kind == 5 || kind == 6) select(getInt(start), getInt(start + 8), getInt(start + 12))
            start += 24
        } else {
            position(start)
            do {
                start += 24
            } while (start < end && !commandsField(start))
            limit(start)
            reveal(this, start > last)
            limit(end)
        }
    }
    position(end)
}

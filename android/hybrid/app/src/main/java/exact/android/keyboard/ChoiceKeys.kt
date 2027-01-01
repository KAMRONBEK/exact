package exact.android

import android.view.KeyCharacterMap
import android.view.KeyEvent
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream

internal const val CHOICE_KEYS = true

internal object ChoiceNative {
    @JvmStatic external fun choose(group: ByteArray, focused: Int, key: ByteArray, options: Int): Int
}

private const val CONTROL_CHANGE = 20
private const val ROLE_TREE = 87
private const val ROLE_TREEITEM = 89

/** What the engine says of a listbox or a tree: both bits together leave the keys to the app. */
private const val WINDOWED = FLAG_FIELD_READONLY
private const val HORIZONTAL = FLAG_FIELD_BARE
private const val RTL = 1 shl 8

/** The answers and the records of `focus.rs`. */
private const val PRESS = -1
private const val IGNORE = -2
private const val STOP = 1
private const val EXPANDED = 2
private const val COLLAPSED = 4
private const val TREEITEM = 8
private const val GROUP = 16

/** The next letter of a label comes within this time. */
private const val PAUSE_MS = 700L

internal val SceneNode.isChoiceGroup get() = role == ROLE_LISTBOX || role == ROLE_TREE
internal val SceneNode.leavesKeysToApp get() =
    isChoiceGroup && !takesKeys && flags and (HORIZONTAL or RTL) == HORIZONTAL or RTL

/** The role of the items that the keys reach. */
internal val SceneNode.choiceItem get() = if (role == ROLE_TREE) ROLE_TREEITEM else ROLE_OPTION

/** The start of a label, while a person types it without a pause. */
internal open class ChoiceKeys {
    /** The item that the text found, and its generation. Another focus starts again. */
    private var found = 0 to 0
    private var text = ""
    private var time = 0L

    fun typed(item: SceneNode, letter: String, now: Long): String {
        // The same letter again goes to the next item that starts with it.
        val more = found == item.id to item.generation && now - time < PAUSE_MS && text != letter
        text = if (more) text + letter else letter
        time = now
        found = item.id to item.generation
        return text
    }

    fun follow(item: SceneNode) {
        if (found.first != 0) found = item.id to item.generation
    }

    fun endLabel() {
        text = ""
        found = 0 to 0
    }
}

internal fun ExactCanvasView.followChoice(id: Int) {
    scene.nodes[id]?.let { stops.follow(it) }
}

/** The name of an arrow, Home or End, or a letter of a label. */
internal class ChoiceKey(val text: String, val typing: Boolean, val first: Boolean)

internal fun choiceKey(event: KeyEvent): ChoiceKey? {
    if (event.isCtrlPressed || event.isAltPressed || event.isMetaPressed) return null
    val letter = letterOf(event)
    val text = letter ?: arrowOf(event.keyCode)?.takeIf { !event.isShiftPressed } ?: return null
    return ChoiceKey(text, letter != null, event.repeatCount == 0)
}

/** Whether the group uses [key] on its [focused] item. */
internal fun SceneState.choiceTakes(group: SceneNode, stops: List<Int>, focused: SceneNode, key: ChoiceKey) =
    if (key.text == "PageUp" || key.text == "PageDown") windowChoice(group, focused)
    else key.typing || choose(group, stops, focused, key, key.text).first != IGNORE

private fun SceneState.windowChoice(group: SceneNode, focused: SceneNode): Boolean {
    if (!LIST_REVEALS || !FIELD_COMMANDS || !group.isScrollable || group.flags and WINDOWED == 0) return false
    val row = nodes[focused.parentId] ?: return false
    return row.role == ROLE_LISTITEM && row.parentId == group.id
}

/**
 * Presses the focused item, or calls [focus] with the one that gets the focus. Returns false for a key
 * that the group does not use.
 */
internal fun ChoiceKeys.choiceMove(
    canvas: ExactCanvasView, group: SceneNode, stops: List<Int>, focused: SceneNode, key: ChoiceKey, now: Long,
    focus: (Int) -> Boolean,
): Boolean {
    if (!key.typing) endLabel()
    val page = key.text == "PageUp" || key.text == "PageDown"
    if ((key.typing || page || key.text == "Home" || key.text == "End") && canvas.scene.windowChoice(group, focused)) {
        val move = if (key.typing) "type ${typed(focused, key.text, now)}" else key.text
        canvas.commitGesture(focused.id, CONTROL_CHANGE, "choice $move")
        return true
    }
    if (page) return false
    val text = if (key.typing) typed(focused, key.text, now) else key.text
    val (choice, ids) = canvas.scene.choose(group, stops, focused, key, text)
    if (choice == PRESS) {
        // An arrow that stays down opens a branch once.
        if (key.first) canvas.ax.press(focused)
    } else if (choice >= 0 && ids[choice] != focused.id && focus(ids[choice]) && key.typing) {
        canvas.scene.nodes[ids[choice]]?.let(::follow)
    }
    return choice != IGNORE
}

private fun letterOf(event: KeyEvent): String? {
    val character = event.unicodeChar
    if (character == 0 || character and KeyCharacterMap.COMBINING_ACCENT != 0) return null
    if (Character.isWhitespace(character) || Character.isISOControl(character)) return null
    return String(Character.toChars(character)).lowercase()
}

private fun arrowOf(code: Int) = when (code) {
    KeyEvent.KEYCODE_DPAD_UP -> "ArrowUp"
    KeyEvent.KEYCODE_DPAD_DOWN -> "ArrowDown"
    KeyEvent.KEYCODE_DPAD_LEFT -> "ArrowLeft"
    KeyEvent.KEYCODE_DPAD_RIGHT -> "ArrowRight"
    KeyEvent.KEYCODE_PAGE_UP -> "PageUp"
    KeyEvent.KEYCODE_PAGE_DOWN -> "PageDown"
    KeyEvent.KEYCODE_MOVE_HOME -> "Home"
    KeyEvent.KEYCODE_MOVE_END -> "End"
    else -> null
}

/** The engine's answer, and the elements that it counts. */
private fun SceneState.choose(
    group: SceneNode, stops: List<Int>, focused: SceneNode, key: ChoiceKey, text: String,
): Pair<Int, List<Int>> {
    val ids = ArrayList<Int>()
    val bytes = ByteArrayOutputStream()
    val out = DataOutputStream(bytes)
    val reached = stops.toHashSet()
    fun write(node: SceneNode, parent: Int) {
        val at = ids.size
        ids.add(node.id)
        val stop = node.id in reached
        out.writeInt(parent)
        out.writeByte(
            (if (stop) STOP else 0) or (if (node.isAxExpanded) EXPANDED else 0) or
                (if (node.isAxCollapsed) COLLAPSED else 0) or
                (if (node.role == ROLE_TREEITEM) TREEITEM else if (node.role == ROLE_GROUP) GROUP else 0),
        )
        val label = if (stop && key.typing) labelOf(node).toByteArray() else ByteArray(0)
        out.writeInt(label.size)
        out.write(label)
        for (child in if (PAINT_ORDER) node.readingChildren else node.children) nodes[child]?.let { write(it, at) }
    }
    write(group, 0)
    val options = (if (group.role == ROLE_TREE) 1 else 0) or
        (if (group.role == ROLE_LISTBOX && group.flags and (HORIZONTAL or RTL) != 0) 2 else 0) or
        (if (group.flags and RTL != 0) 4 else 0) or (if (key.typing) 8 else 0)
    return ChoiceNative.choose(bytes.toByteArray(), ids.indexOf(focused.id), text.toByteArray(), options) to ids
}

private fun SceneState.labelOf(node: SceneNode) =
    node.label.ifEmpty { StringBuilder().also { descendantText(node, it, name = true) }.toString() }

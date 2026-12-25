package exact.android

import android.app.Activity
import android.graphics.Rect
import android.view.ContextThemeWrapper
import android.view.View
import android.widget.PopupMenu
import java.nio.ByteBuffer

internal const val SELECT_MENUS = true

internal data class Choice(val title: String, val value: String, val enabled: Boolean)

/** A select's options in order, and the index of the one its button names, or -1. */
internal data class Choices(val options: List<Choice>, val selected: Int)

internal class OpenMenu(val live: () -> Boolean) {
    var dismiss: () -> Unit = {}
}

// Only products with a select add this state to the scene.
open class SelectHost : ExactPickerHost() {
    internal val selects = HashMap<Int, Choices>()
    internal var openMenu: OpenMenu? = null

    internal fun dismissMenu() {
        val menu = openMenu ?: return
        openMenu = null
        menu.dismiss()
    }

    internal fun reconcileMenu() {
        if (openMenu?.live?.invoke() == false) dismissMenu()
    }
}

internal fun SceneState.clearSelects(hardReset: Boolean) {
    if (hardReset) dismissMenu()
    selects.clear()
}

internal fun SceneState.removeSelect(id: Int) {
    selects.remove(id)
}

internal fun SceneState.isSelect(id: Int) = id in selects

/** Read the options, which replace the tail that a field would have. */
internal fun SceneState.readSelect(node: SceneNode, buf: ByteBuffer): FieldHints? {
    val selected = buf.int
    selects[node.id] = Choices(List(buf.int) { Choice(readUtf8(buf), readUtf8(buf), buf.get() != 0.toByte()) }, selected)
    if (node.label.isNotEmpty() && node.text.isNotEmpty()) node.label = "${node.label}, ${node.text}"
    return null
}

/** Take over from any open menu, unless the select cannot open one. */
internal fun SceneState.beginMenu(id: Int, generation: Int, root: Int): OpenMenu? {
    val choices = selects[id] ?: return null
    val menu = OpenMenu {
        val node = nodes[id]
        node != null && isCanvasTargetLive(this, id, generation, root) && node.isPressable && !node.isDisabled &&
            !node.isPointerNone && selects[id] == choices
    }
    if (choices.options.none { it.enabled } || !menu.live()) return null
    dismissMenu()
    openMenu = menu
    return menu
}

/** Whether [id] is a select, whose press this handled. */
internal fun SceneState.showMenu(
    activity: Activity,
    id: Int,
    generation: Int,
    dark: Boolean,
    canvas: ExactCanvasView,
    commit: (String) -> Unit,
): Boolean {
    val choices = selects[id] ?: return false
    val shown = (canvas.accessibilityNodeProvider as CanvasAccessibility).shownBounds(id) ?: return true
    val menu = beginMenu(id, generation, canvas.renderRootOverride) ?: return true
    val bounds = Rect(shown)
    val origin = IntArray(2).also(canvas::getLocationOnScreen)
    bounds.offset(-origin[0], -origin[1])
    val anchor = View(canvas.context)
    anchor.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    canvas.addView(anchor)
    anchor.layout(bounds.left, bounds.top, bounds.right, bounds.bottom)
    val theme = if (dark) android.R.style.Theme_DeviceDefault else android.R.style.Theme_DeviceDefault_Light
    val popup = PopupMenu(ContextThemeWrapper(activity, theme), anchor)
    choices.options.forEachIndexed { index, choice ->
        popup.menu.add(0, index, index, choice.title).isEnabled = choice.enabled
    }
    popup.menu.setGroupCheckable(0, true, true)
    if (choices.selected >= 0) popup.menu.getItem(choices.selected).isChecked = true
    popup.setOnMenuItemClickListener { item ->
        if (openMenu === menu && menu.live()) {
            openMenu = null
            val choice = choices.options[item.itemId]
            // The session refuses a choice whose title or value has changed since.
            commit("${choice.title}\u0000${choice.value}")
        }
        true
    }
    menu.dismiss = popup::dismiss
    popup.setOnDismissListener {
        canvas.removeView(anchor)
        if (openMenu === menu) openMenu = null
    }
    popup.show()
    return true
}

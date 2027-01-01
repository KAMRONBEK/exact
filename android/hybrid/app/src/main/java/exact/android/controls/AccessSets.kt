package exact.android

import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.CollectionInfo
import android.view.accessibility.AccessibilityNodeInfo.CollectionItemInfo
import java.nio.ByteBuffer

internal const val ACCESS_SETS = true

private const val ROLE_ARTICLE = 10
private const val ROLE_CELL = 14
private const val ROLE_COLUMNHEADER = 17
private const val ROLE_FEED = 28
private const val ROLE_GRID = 35
private const val ROLE_GRIDCELL = 36
private const val ROLE_RADIOGROUP = 59
private const val ROLE_ROW = 61
private const val ROLE_ROWHEADER = 63
private const val ROLE_TABLE = 79
private const val ROLE_TREE = 87
private const val ROLE_TREEGRID = 88
private const val ROLE_TREEITEM = 89

private const val UNWRITTEN = -2

/**
 * The `aria-` attributes of an element in an app's own list, tree or grid (LLP 1172.015 E2).
 * A place that the author did not write is 0, and a total is [UNWRITTEN]. A total that the author does not know is -1.
 */
internal class AccessSet(
    val position: Int,
    val size: Int,
    val rows: Int,
    val columns: Int,
    val row: Int,
    val column: Int,
    val multiselectable: Int,
    val role: String,
)

open class AccessSetNode : InterestNode() {
    internal var accessSet: AccessSet? = null
}

internal fun SceneState.readAccessSet(node: SceneNode, buf: ByteBuffer) {
    node.accessSet = null
    if (buf.get(buf.position()).toInt() != 0x28) return
    buf.get()
    node.accessSet =
        AccessSet(buf.int, buf.int, buf.int, buf.int, buf.int, buf.int, buf.int, readUtf8(buf))
}

internal fun SceneNode.forgetAccessSet() {
    accessSet = null
}

private fun isGrid(role: Int) = role == ROLE_GRID || role == ROLE_TREEGRID || role == ROLE_TABLE

private fun isCell(role: Int) =
    role == ROLE_CELL || role == ROLE_GRIDCELL || isHeader(role)

private fun isHeader(role: Int) = role == ROLE_COLUMNHEADER || role == ROLE_ROWHEADER

/** The roles whose elements a group counts, or none for a role that is not a group. */
private fun membersOf(group: Int): IntArray? = when (group) {
    ROLE_LIST -> intArrayOf(ROLE_LISTITEM)
    ROLE_FEED -> intArrayOf(ROLE_ARTICLE)
    ROLE_LISTBOX -> intArrayOf(ROLE_OPTION)
    ROLE_TREE -> intArrayOf(ROLE_TREEITEM)
    ROLE_TABLIST -> intArrayOf(ROLE_TAB)
    ROLE_RADIOGROUP -> intArrayOf(ROLE_RADIO)
    ROLE_MENU -> intArrayOf(ROLE_MENUITEM, ROLE_MENUITEM_CHECKBOX, ROLE_MENUITEM_RADIO)
    ROLE_GRID, ROLE_TREEGRID, ROLE_TABLE -> intArrayOf(ROLE_ROW)
    else -> null
}

/** TalkBack finds a collection and an item only among the elements that the canvas exposes. */
internal val SceneNode.inAccessSet: Boolean
    get() = membersOf(role) != null || isCell(role) || role == ROLE_ROW ||
        role == ROLE_ARTICLE || role == ROLE_TREEITEM || !accessSet?.role.isNullOrEmpty()

internal val SceneNode.isListItem: Boolean get() = role == ROLE_LISTITEM

/** The engine's own rows of a virtualized list box, tree or grid are list items too, and no item of it. */
internal fun SceneState.isInPlainList(node: SceneNode): Boolean = node.isListItem && groupOf(node) != null

/** Whether a node without a press takes its name from the text in it, as an option does. */
internal val SceneNode.isNamedByText: Boolean get() = isCell(role) || isTreeItem

/** An item inside another one in a tree has a name of its own. */
internal val SceneNode.isTreeItem: Boolean get() = role == ROLE_TREEITEM

private fun SceneState.groupOf(node: SceneNode): SceneNode? {
    var above = nodes[node.parentId]
    while (above != null) {
        val members = membersOf(above.role)
        if (members != null) {
            return above.takeIf { node.role in members || isGrid(it.role) && isCell(node.role) }
        }
        above = nodes[above.parentId]
    }
    return null
}

/** The elements below `group` that `wanted` accepts, in order, without those of a group inside it. */
private fun SceneState.membersBelow(group: SceneNode, wanted: (Int) -> Boolean): List<SceneNode> {
    val found = ArrayList<SceneNode>()
    fun visit(node: SceneNode) {
        for (id in node.children) {
            val child = nodes[id] ?: continue
            if (child.isAxHidden || child.isCovered || child.isDialogRoot) continue
            if (wanted(child.role)) found.add(child)
            if (membersOf(child.role) == null) visit(child)
        }
    }
    visit(group)
    return found
}

/** The numbers of the virtualized list's own row that holds `member`. */
private fun SceneState.rowAround(member: SceneNode, group: SceneNode): AccessSet? {
    var above = nodes[member.parentId]
    while (above != null && above !== group) {
        val set = above.accessSet
        if (above.role == ROLE_LISTITEM && set != null && set.position > 0) return set
        above = nodes[above.parentId]
    }
    return null
}

/** `aria-posinset` counts within one level of a tree. TalkBack counts all the items of a tree. */
private fun numbersOf(member: SceneNode, group: SceneNode) =
    member.accessSet.takeIf { group.role != ROLE_TREE }

private fun SceneState.indexOf(member: SceneNode, group: SceneNode): Int {
    val written = numbersOf(member, group)?.run { if (isGrid(group.role)) row else position } ?: 0
    if (written > 0) return written - 1
    rowAround(member, group)?.let { return it.position - 1 }
    val members = membersOf(group.role)!!
    return membersBelow(group) { it in members }.indexOf(member)
}

private fun SceneState.countOf(group: SceneNode): Int {
    group.accessSet?.takeIf { isGrid(group.role) && it.rows != UNWRITTEN }?.let { return it.rows }
    val roles = membersOf(group.role)!!
    val members = membersBelow(group) { it in roles }
    val first = members.firstOrNull() ?: return 0
    if (!isGrid(group.role)) {
        members.firstNotNullOfOrNull { numbersOf(it, group)?.takeIf { set -> set.size != UNWRITTEN } }
            ?.let { return it.size }
    }
    return rowAround(first, group)?.size ?: members.size
}

private fun SceneState.columnsOf(grid: SceneNode): Int {
    grid.accessSet?.takeIf { it.columns != UNWRITTEN }?.let { return it.columns }
    return membersBelow(grid) { it == ROLE_ROW }.maxOfOrNull { membersBelow(it, ::isCell).size } ?: 0
}

private fun SceneState.rowOf(cell: SceneNode, grid: SceneNode): SceneNode? {
    var above = nodes[cell.parentId]
    while (above != null && above !== grid) {
        if (above.role == ROLE_ROW) return above
        above = nodes[above.parentId]
    }
    return null
}

private fun selectionModeOf(group: SceneNode): Int = when (group.accessSet?.multiselectable) {
    2 -> CollectionInfo.SELECTION_MODE_MULTIPLE
    1 -> CollectionInfo.SELECTION_MODE_SINGLE
    else -> when (group.role) {
        ROLE_LISTBOX, ROLE_TABLIST, ROLE_RADIOGROUP -> CollectionInfo.SELECTION_MODE_SINGLE
        else -> CollectionInfo.SELECTION_MODE_NONE
    }
}

/** The class that TalkBack knows a group or an item by. Without one, a pressable item is a button to it. */
internal fun SceneState.accessSetClassOf(node: SceneNode): String? = when {
    isGrid(node.role) -> "android.widget.GridView"
    node.role == ROLE_TREE -> "android.widget.ListView"
    node.role != ROLE_OPTION && node.role != ROLE_ROW && !node.isNamedByText -> null
    groupOf(node) == null -> null
    else -> "android.view.View"
}

/** The group and the place in it that TalkBack reads: "3 of 200". */
internal fun SceneState.describeAccessSet(info: AccessibilityNodeInfo, node: SceneNode) {
    node.accessSet?.role?.takeIf { it.isNotEmpty() }?.let {
        // AndroidX AccessibilityNodeInfoCompat.setRoleDescription uses this extras key.
        info.extras.putCharSequence("AccessibilityNodeInfo.roleDescription", it)
    }
    if (membersOf(node.role) != null) {
        val (rows, columns) = when {
            isGrid(node.role) -> countOf(node) to columnsOf(node)
            node.role == ROLE_TABLIST -> 1 to countOf(node)
            else -> countOf(node) to 1
        }
        val tree = node.role == ROLE_TREE || node.role == ROLE_TREEGRID
        @Suppress("DEPRECATION")
        info.collectionInfo = CollectionInfo.obtain(rows, columns, tree, selectionModeOf(node))
    }
    accessSetClassOf(node)?.let { info.className = it }
    val group = groupOf(node) ?: return
    // Without this, TalkBack reads a row of plain texts as one stop.
    if (isCell(node.role) && node.kind == KIND_TEXT) info.isScreenReaderFocusable = true
    var row = 0
    var column = 0
    if (isCell(node.role)) {
        val line = rowOf(node, group) ?: return
        val set = node.accessSet
        row = set?.row?.takeIf { it > 0 }?.minus(1) ?: indexOf(line, group)
        column = set?.column?.takeIf { it > 0 }?.minus(1) ?: membersBelow(line, ::isCell).indexOf(node)
    } else if (group.role == ROLE_TABLIST) {
        column = indexOf(node, group)
    } else {
        row = indexOf(node, group)
    }
    val selected = node.isAxSelected || node.role == ROLE_RADIO && node.isAxChecked
    @Suppress("DEPRECATION")
    info.collectionItemInfo = CollectionItemInfo.obtain(row, 1, column, 1, isHeader(node.role), selected)
}

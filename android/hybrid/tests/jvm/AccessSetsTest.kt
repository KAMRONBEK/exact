package exact.android

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.CollectionInfo
import java.nio.ByteBuffer
import java.nio.ByteOrder

private const val LISTITEM = 41
private const val OPTION = 55
private const val UNWRITTEN = -2
private const val ROW = 61

private fun expectSame(expected: Any?, actual: Any?, what: String) =
    check(expected == actual) { "$what: expected $expected, got $actual" }

/** TalkBack reads the place of an item, and the size of its list, tree or grid, from these records. */
internal fun testAccessSets() {
    val context = Context()
    val view = ExactCanvasView(context).apply { setSizeForTest(400, 400) }
    val scene = SceneState().apply { roots = intArrayOf(1) }
    val ax = CanvasAccessibility(view, scene, GestureController(), { _, _, _ -> }, { _, _ -> })
    fun add(id: Int, parent: Int, role: Int, vararg children: Int, flags: Int = 0) =
        NativeViewHostTest.addNode(
            scene, id, parent, y = 0f, w = 400f, h = 400f, flags = flags, children = children,
        ).apply { this.role = role }
    // As the engine sends it: the position, the size, the row and column counts, the row and column indexes.
    // Null is a number that the author did not write.
    fun write(id: Int, vararg numbers: Int?, several: Int = 0, role: String = "") {
        val words = role.toByteArray()
        val record = ByteBuffer.allocate(34 + words.size).order(ByteOrder.LITTLE_ENDIAN)
        record.put(0x28)
        for (i in 0 until 6) record.putInt(numbers.getOrNull(i) ?: if (i in 1..3) UNWRITTEN else 0)
        record.putInt(several).putInt(words.size).put(words).put(0).flip()
        scene.readAccessSet(scene.nodes[id]!!, record)
        expectSame(1, record.remaining(), "the record ends before the next one")
    }
    fun info(id: Int): AccessibilityNodeInfo = AccessibilityNodeInfo.obtain().also {
        applyAccessibilityNodeRoleAndRange(it, scene.nodes[id]!!)
        scene.describeAccessSet(it, scene.nodes[id]!!)
    }
    fun group(id: Int) = info(id).collectionInfo!!.let { listOf(it.rowCount, it.columnCount, it.selectionMode) }
    fun place(id: Int) = info(id).collectionItemInfo!!.let { listOf(it.rowIndex, it.columnIndex) }

    // Three mounted options of 200.
    add(1, 0, ROLE_NONE, 2)
    add(2, 1, ROLE_LISTBOX, 3, 4, 5)
    for (id in 3..5) add(id, 2, OPTION, flags = FLAG_PRESSABLE or if (id == 5) FLAG_AX_SELECTED else 0)
    val single = CollectionInfo.SELECTION_MODE_SINGLE
    expectSame(listOf(3, 1, single), group(2), "a counted list box")
    expectSame(listOf(2, 0), place(5), "a counted option")
    for (id in 3..5) write(id, id - 2, 200)
    expectSame(listOf(200, 1, single), group(2), "a list box of 200 options")
    expectSame(listOf(2, 0), place(5), "the third of 200 options")
    expectSame(listOf(false, true), listOf(4, 5).map { info(it).collectionItemInfo!!.isSelected }, "selected")
    expectSame("android.view.View", info(5).className, "an option is no button")
    for (id in 3..5) write(id, id + 38, -1)
    write(2, several = 2, role = "day picker")
    expectSame(listOf(-1, 1, CollectionInfo.SELECTION_MODE_MULTIPLE), group(2), "a list box without a total")
    expectSame(listOf(42, 0), place(5), "an option far into it")
    expectSame("day picker", info(2).extras.getCharSequence("AccessibilityNodeInfo.roleDescription"), "the name of its role")

    fun node(id: Int): AccessibilityNodeInfo {
        ax.createAccessibilityNodeInfo(View.NO_ID)
        return checkNotNull(ax.createAccessibilityNodeInfo(id)) { "TalkBack does not find node $id" }
    }
    // TalkBack reads the text of a view that is no button, and then the texts in it.
    add(6, 3, ROLE_NONE).apply { kind = KIND_TEXT; text = "Cherry" }
    scene.nodes[3]!!.children = intArrayOf(6)
    val cherry = node(3)
    expectSame(listOf(null, "Cherry"), listOf(cherry.text, cherry.contentDescription), "an option's name is read once")

    for (id in 3..5) write(id, null, 0)
    expectSame(0, group(2)[0], "a list box of no options that shows some")
    for (id in 3..5) write(id, null, 200)
    expectSame(listOf(200, 2), listOf(group(2)[0], place(5)[0]), "a size without a position")
    scene.nodes[2]!!.reset(2)
    expectSame(null, scene.nodes[2]!!.accessSet, "a recycled node keeps nothing")

    // A virtualized list numbers its own rows, around the elements of the app.
    scene.nodes.clear()
    add(1, 0, ROLE_NONE, 2)
    add(2, 1, ROLE_LISTBOX, 3, 5)
    for ((row, option) in listOf(3 to 4, 5 to 6)) {
        add(row, 2, LISTITEM, option)
        add(option, row, OPTION)
        write(row, row + 98, 5000)
    }
    expectSame(listOf(5000, 1, single), group(2), "a virtualized list box")
    expectSame(listOf(102, 0), place(6), "an option in a virtualized row")
    fun stops(id: Int) = CanvasAccessibility.exposes(scene, scene.nodes[id]!!)
    expectSame(listOf(true, false, true), (2..4).map(::stops), "the row around an option is no stop")
    scene.nodes[2]!!.role = ROLE_LIST
    expectSame(true, stops(3), "a row of a plain list")

    // An item inside another counts among all of them, whatever its place in its own level is.
    scene.nodes.clear()
    val tree = 87
    val item = 89
    add(1, 0, ROLE_NONE, 2)
    add(2, 1, tree, 3, 6)
    add(3, 2, item, 4, 5)
    for (id in 4..5) {
        add(id, 3, item)
        write(id, id - 3, 2)
    }
    add(6, 2, item)
    expectSame(listOf(4, 1, CollectionInfo.SELECTION_MODE_NONE), group(2), "a tree")
    expectSame(true, info(2).collectionInfo!!.isHierarchical, "a tree has levels")
    expectSame(listOf(0, 1, 2, 3), (3..6).map { place(it)[0] }, "the items of a tree")
    fun named(id: Int, parent: Int, name: String) {
        add(id, parent, ROLE_NONE).apply { kind = KIND_TEXT; text = name }
        scene.nodes[parent]!!.children = intArrayOf(id) + scene.nodes[parent]!!.children
    }
    fun name(id: Int) = node(id).let { listOf(it.text, it.contentDescription) }
    named(7, 3, "Fruits")
    named(8, 4, "Apples")
    expectSame(listOf(null, "Fruits"), name(3), "a tree item without the items inside it")
    expectSame(listOf(null, "Apples"), name(4), "a tree item inside another")
    add(9, 3, ROLE_GROUP, 10)
    scene.nodes[3]!!.children = intArrayOf(7, 9, 4, 5)
    named(10, 9, "Two kinds")
    expectSame(listOf(null, "Fruits"), name(3), "a tree item without the words of its group")
    expectSame("Two kinds", node(10).text, "the words of the group are read by themselves")
    fun stopsAlone(id: Int) = node(id).isScreenReaderFocusable
    expectSame(listOf(true, true, false), listOf(3, 4, 6).map(::stopsAlone), "each tree item with a name is a stop")
    scene.nodes[4]!!.flags = FLAG_AX_HIDDEN
    expectSame(3, group(2)[0], "a hidden item does not count")

    // A header row and row 12 of a grid.
    scene.nodes.clear()
    val grid = 35
    val cell = 36
    val header = 17
    add(1, 0, ROLE_NONE, 2)
    add(2, 1, grid, 3, 6)
    add(3, 2, ROW, 4, 5)
    add(4, 3, header)
    add(5, 3, header)
    add(6, 2, ROW, 7, 8)
    add(7, 6, cell)
    add(8, 6, cell)
    expectSame(listOf(2, 2), group(2).take(2), "a counted grid")
    expectSame(listOf(1, 1), place(8), "a counted cell")
    expectSame(true, info(5).collectionItemInfo!!.isHeading, "a column header")
    write(2, null, null, 40, 9)
    write(6, null, null, null, null, 12)
    write(8, null, null, null, null, null, 7)
    expectSame(listOf(40, 9), group(2).take(2), "a grid of 40 rows")
    expectSame(listOf(11, 6), place(8), "a cell of row 12")
    named(9, 8, "4")
    named(10, 4, "Monday")
    expectSame(listOf(null, "4"), name(8), "a cell without a press")
    expectSame(listOf(null, "Monday"), name(4), "a header without a press")
    expectSame(listOf(true, false), listOf(8, 6).map(::stopsAlone), "a cell is a stop, and not its row")
    add(11, 7, ROLE_NONE, 12, flags = FLAG_PRESSABLE)
    named(12, 11, "Delete")
    scene.nodes[7]!!.children = intArrayOf(11)
    expectSame(listOf(null, null), name(7), "a cell with a control")
    expectSame(false, stopsAlone(7), "only the control in a cell is a stop")

    expectSame(null, info(1).collectionInfo, "a plain box")
    expectSame(null, info(1).collectionItemInfo, "a plain box")
    scene.nodes[6]!!.flags = FLAG_AX_SELECTED
    fun found(id: Int) = checkNotNull(ax.createAccessibilityNodeInfo(id)) { "TalkBack does not find node $id" }
    for (id in listOf(2, 8)) found(id)
    val week = found(6).collectionItemInfo!!
    expectSame(listOf(11, true), listOf(week.rowIndex, week.isSelected), "a selected row without a press")
    write(2, null, null, 41, 9)
    expectSame(41, found(2).collectionInfo!!.rowCount, "a count that changed while the grid was shown")
    write(2, null, null, 0, 0)
    expectSame(listOf(0, 0), group(2).take(2), "a grid that says it is empty")

    scene.nodes[8]!!.flags = FLAG_PRESSABLE
    val sent = ArrayList<CharSequence?>()
    object : ViewGroup(context) {
        override fun requestSendAccessibilityEvent(child: View, event: AccessibilityEvent): Boolean =
            sent.add(event.className)
    }.addView(view)
    context.accessibilityManagerForTest.setEnabledForTest(true)
    for (id in listOf(2, 6, 8)) ax.sendVirtual(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)
    expectSame(listOf(2, 6, 8).map { found(it).className }, sent, "an event names the class of its node")

    // A table says the same of its size whether the author counts it or not.
    scene.nodes[2]!!.apply { reset(2); parentId = 1; role = 79; children = intArrayOf(3, 6) }
    for (id in listOf(6, 8)) scene.nodes[id]!!.forgetAccessSet()
    for (id in 7..8) scene.nodes[id]!!.role = 14
    val counted = group(2)
    expectSame(listOf(2, 2), counted.take(2), "a table without numbers")
    expectSame(listOf(1, 1), place(8), "its last cell")
    write(2, null, null, 2, 2)
    expectSame(counted, group(2), "a table with its numbers")
}

package exact.android

import android.view.KeyEvent
import android.view.View
import exact.android.ExactCanvasView.ScrollStepResult
import java.nio.ByteBuffer

internal const val FOCUS_GROUPS = true

internal object FocusNative {
    @JvmStatic external fun order(cells: ByteArray, focused: Int, key: Int = 0, options: Int = 0): IntArray
}

// On non-fields the policy bit marks an authored key listener. A group uses
// the bare-field bit for vertical orientation, a member for a release-only listener.
private const val LISTENER = FLAG_FIELD_POLICY
private const val RELEASE_ONLY = FLAG_FIELD_BARE
private const val VERTICAL = FLAG_FIELD_BARE
private const val GRID = 35
private const val TOOLBAR = 85
private const val ROW = 61
private const val ALERTDIALOG = 8
private const val DIALOG = 24
private const val RADIOGROUP = 59
private const val GRIDCELL = 36
private const val COLUMNHEADER = 17
private const val ROWHEADER = 63

private data class Member(val id: Int, val generation: Int)
private fun SceneNode.member() = Member(id, generation)
private val SceneNode.listens get() = kind != KIND_FIELD && flags and LISTENER != 0
private val SceneNode.group get() = role == GRID || role == TOOLBAR || role == ROLE_TABLIST ||
    CHOICE_KEYS && isChoiceGroup && !leavesKeysToApp
private val SceneNode.boundary get() =
    group || CHOICE_KEYS && isChoiceGroup || role == ROLE_MENU || role == RADIOGROUP || role == DIALOG || role == ALERTDIALOG

/** The identities and cell bounds must outlive a revision that reuses the scene nodes. */
private class Group(
    val owner: Member, val controls: List<Member>, val cells: ByteArray, val index: Int,
    val selected: Member?, val custom: Boolean,
) {
    val stops get() = controls.map { it.id }
}
private class Cell(val row: Int, val id: Int, val left: Float, val right: Float)

internal open class FocusGroups : ChoiceKeys() {
    private class Request(val target: Member, val from: View?)
    private var previous: Group? = null
    private var pending: Request? = null
    private val last = mutableMapOf<Member, Member>()

    fun filterStops(canvas: ExactCanvasView, views: ArrayList<View>, order: List<Int>) {
        val nodes = canvas.scene.nodes
        last.keys.removeAll { nodes[it.id]?.member() != it }
        // A sibling canvas in the window can have the same node ids.
        fun idOf(view: View) = if (view.parent === canvas) view.tag as? Int else null
        val offered = views.mapNotNullTo(HashSet(), ::idOf)
        val skip = HashSet<Int>()
        for (id in order) {
            if (nodes[id]?.group != true) continue
            val group = groupOf(canvas, id, tabEntry = true) ?: continue
            if (group.custom) continue
            val members = group.controls.filter { it.id in offered }
            val current = previous?.takeIf { it.owner == group.owner }
            val selected = group.selected
            // A Material button outside the viewport has no face. Offer its location and
            // scroll only if Android actually chooses this stop.
            if (NATIVE_CONTROLS && current == null && selected != null && selected.id !in offered) {
                val node = nodes.getValue(selected.id)
                val stop = if (!node.takesKeys) canvas.stops.stop(node) else null
                if (stop != null) {
                    views.add(stop)
                    for (member in members) skip.add(member.id)
                    continue
                }
            }
            val entry = current?.let { it.controls[it.index] }?.takeIf { it in members }
                ?: group.selected?.takeIf { it in members }
                ?: last[group.owner]?.takeIf { it in members }
                ?: members.firstOrNull()
            for (member in members) if (member != entry) skip.add(member.id)
        }
        views.removeAll { idOf(it) in skip }
    }

    // The owner captures this default during the press and runs it only if the app allows it.
    var keyDefault: (() -> Unit)? = null
        private set

    fun navigate(canvas: ExactCanvasView, event: KeyEvent): Boolean {
        val group = previous ?: return false
        if (event.action != KeyEvent.ACTION_DOWN || event.isSystem || event.keyCode == KeyEvent.KEYCODE_BACK) return false
        val nodes = canvas.scene.nodes
        val member = group.controls[group.index]
        val source = nodes[member.id] ?: return false
        val code = event.keyCode
        val control = event.isCtrlPressed
        val now = event.eventTime
        val owner = nodes[group.owner.id]
        val ancestor = KEY_SURFACES && generateSequence(nodes[source.parentId]) { nodes[it.parentId] }.any { it.listens }
        val heard = KEY_SURFACES && source.listens || ancestor
        if (CHOICE_KEYS && event.isPlainEnterOrSpace) endLabel()
        val choice = if (CHOICE_KEYS && !group.custom && owner?.isChoiceGroup == true) {
            choiceKey(event)?.takeIf { !heard || canvas.scene.choiceTakes(owner, group.stops, source, it) }
        } else null
        val options = if (group.custom || event.isAltPressed || event.isMetaPressed || event.isShiftPressed) null
            else owner?.options(code, control)
        val moves = options != null || choice != null
        val customKey = group.custom && (code in KeyEvent.KEYCODE_DPAD_UP..KeyEvent.KEYCODE_DPAD_RIGHT ||
            code == KeyEvent.KEYCODE_MOVE_HOME || code == KeyEvent.KEYCODE_MOVE_END)
        if (!moves && source.takesKeys && !customKey) return false
        if (!KEY_SURFACES || !heard) return move(canvas, group, code, options, choice, now)
        val releaseOnly = !ancestor && source.flags and RELEASE_ONLY != 0
        val first = event.repeatCount == 0
        val activate = event.isPlainEnterOrSpace && !(code == KeyEvent.KEYCODE_SPACE && source.role == ROLE_LINK)
        if (!releaseOnly && (moves || activate)) {
            keyDefault = apply@{
                val active = previous ?: return@apply
                if (active.owner != group.owner || active.controls[active.index] != member) return@apply
                if (activate) {
                    val target = nodes[member.id] ?: return@apply
                    if (first && canvas.stops.available(target)) canvas.ax.press(target)
                } else if (!active.custom && (options == null || nodes[group.owner.id]?.options(code, control) == options)) {
                    move(canvas, active, code, options, choice, now)
                }
            }
        }
        try {
            val sent = canvas.scene.pressKey(canvas, source, event, releaseOnly = releaseOnly)
            if (releaseOnly) move(canvas, group, code, options, choice, now)
            return customKey || moves || sent && activate && !releaseOnly
        } finally {
            keyDefault = null
        }
    }

    private fun SceneNode.options(code: Int, control: Boolean): Int? {
        if (CHOICE_KEYS && isChoiceGroup) return null
        val grid = role == GRID
        val vertical = flags and VERTICAL != 0
        when (code) {
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT -> if (control || !grid && vertical) return null
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN -> if (control || !grid && !vertical) return null
            KeyEvent.KEYCODE_MOVE_HOME, KeyEvent.KEYCODE_MOVE_END -> if (control && !grid) return null
            else -> return null
        }
        val axis = if (grid) 2 else if (vertical) 1 else 0
        val rtl = if (flags and FLAG_LAYOUT_RTL != 0) 8 else 0
        return axis or rtl or (if (control) 4 else 0)
    }

    /** Returns whether the group uses the key. */
    private fun move(
        canvas: ExactCanvasView, group: Group, code: Int, options: Int?, choice: ChoiceKey?, now: Long,
    ): Boolean {
        if (CHOICE_KEYS && choice != null) {
            val nodes = canvas.scene.nodes
            val owner = nodes[group.owner.id] ?: return false
            val focused = nodes[group.controls[group.index].id] ?: return false
            return choiceMove(canvas, owner, group.stops, focused, choice, now) { reach(canvas, it) }
        }
        for (i in FocusNative.order(group.cells, group.index, code, options ?: return false)) {
            if (reach(canvas, group.controls[i].id)) break
        }
        return true
    }

    private fun reach(canvas: ExactCanvasView, id: Int): Boolean {
        canvas.revealButton(canvas.scene.nodes[id] ?: return false)
        return focusButton(canvas, id)
    }

    fun revealEntry(canvas: ExactCanvasView, node: SceneNode) {
        if (NATIVE_CONTROLS && !node.takesKeys || groupOf(canvas, node.id, tabEntry = true)?.selected == node.member()) {
            canvas.revealButton(node)
        }
    }

    private fun ExactCanvasView.revealButton(target: SceneNode) {
        var left = 0f
        var node = target
        var moved = false
        while (node.id != renderRootOverride) {
            left += node.shownX + scene.transforms.dx(node) + (scene.columnOf(node.id)?.colX ?: 0f)
            node = scene.nodes[node.parentId] ?: break
            if (!node.isScrollable) continue
            if (node.canScrollX && !node.inert) {
                val spare = (node.width - target.width).coerceAtLeast(0f)
                val x = node.scrollX.coerceIn(left - spare, left).coerceIn(0f, node.maxScrollX)
                if (x != node.scrollX) {
                    applyScrollStep(node, ScrollStepResult(x, node.scrollY), syncOverlays = false)
                    moved = true
                }
            }
            left -= scene.shownScrollX(node)
        }
        if (!revealField(FieldFocus(target.id, target.generation)) && moved) onLocalScroll()
        if (NATIVE_CONTROLS && buttons?.faceFor(target) == null) buttons?.sync()
    }

    fun focusButton(canvas: ExactCanvasView, id: Int, choice: Boolean = false): Boolean {
        val node = canvas.scene.nodes[id]?.takeIf(canvas.stops::available) ?: return false
        if (!NATIVE_CONTROLS || KEY_SURFACES && node.takesKeys) return canvas.stops.takeButton(id)
        if (CHOICE_KEYS && choice) {
            // The reveal can precede the first draw of the new Material button.
            pending = null
            canvas.revealButton(node)
            return canvas.buttons?.faceFor(node)?.requestFocus() == true
        }
        // Material creates a face only for a button in sight. Keep trying the old row otherwise.
        if (id !in canvas.exposedAccessibilityIds()) return false
        pending = null
        canvas.buttons?.faceFor(node)?.let { return it.requestFocus() }

        // Commands arrive before the new button views. Try once when those views match the scene.
        previous = null
        pending = Request(node.member(), canvas.rootView.findFocus())
        return true
    }

    fun requestedButton(canvas: ExactCanvasView): Int {
        val request = pending ?: return 0
        pending = null
        val target = request.target
        if (canvas.rootView.findFocus() !== request.from || canvas.scene.nodes[target.id]?.member() != target) return 0
        return target.id
    }

    fun remember(canvas: ExactCanvasView, id: Int) {
        pending = null
        previous = groupOf(canvas, id)
        previous?.let { last[it.owner] = it.controls[it.index] }
    }

    fun scrolled(canvas: ExactCanvasView, scroller: SceneNode) {
        val old = previous ?: return
        val nodes = canvas.scene.nodes
        if (nodes[old.owner.id]?.role != GRID) return
        // Scrolling the entire grid leaves its columns aligned.
        if (generateSequence(nodes[scroller.parentId]) { nodes[it.parentId] }.none { it.id == old.owner.id }) return
        val next = groupOf(canvas, old.owner.id, old.controls[old.index])
        if (next != null && next.owner == old.owner && next.index >= 0) previous = next
    }

    fun recover(canvas: ExactCanvasView) {
        val old = previous ?: return
        if (!canvas.isAnnouncementSurfaceActive()) return
        val active = old.controls[old.index]
        previous = null
        if (!canvas.hasFocus()) return
        // A hidden button also carries the inert bit. Check its neighbours individually.
        // A covered route makes every member unavailable.
        val node = canvas.scene.nodes[active.id]
        if (node?.generation == active.generation && node.inert && !node.isCovered) return
        // A sibling can become eligible without changing the accessibility tree.
        val next = groupOf(canvas, old.owner.id, active)
        if (next == null || next.owner != old.owner || next.controls.isEmpty()) return
        if (next.index >= 0) {
            previous = next
            return
        }
        val available = next.controls.toHashSet()
        for (index in FocusNative.order(old.cells, old.index)) {
            val candidate = old.controls[index]
            if (candidate in available && focusButton(canvas, candidate.id)) return
        }
    }

    private fun groupOf(
        canvas: ExactCanvasView, id: Int, current: Member? = null, tabEntry: Boolean = false,
    ): Group? {
        val nodes = canvas.scene.nodes
        val start = nodes[id] ?: return null
        val group = generateSequence(start) { nodes[it.parentId] }.firstOrNull { it.boundary } ?: return null
        if (!group.group) return null
        if (generateSequence(group) { nodes[it.parentId] }.any { it.isAxHidden }) return null
        val controls = ArrayList<Member>()
        val cells = ArrayList<Cell>()
        var selected: Member? = null
        var custom = false
        val place = if (group.role == GRID) FieldPlacement(turns = true) else null
        fun visit(node: SceneNode, row: Int, cell: Cell?) {
            if (node.isAxHidden || node !== group && node.boundary) return
            val line = if (node.role == ROW) node.id else row
            val box = when {
                place == null || node.role == ROW -> null
                cell != null -> cell
                line != 0 && (node.role == GRIDCELL || node.role == COLUMNHEADER || node.role == ROWHEADER) -> {
                    if (!place.resolve(canvas.scene, node, canvas.renderRootOverride, canvas.density, canvas::restingTransform)) return
                    val bounds = place.around(0f, 0f, node.shownWidth, node.shownHeight)
                    Cell(line, node.id, bounds.left, bounds.right)
                }
                else -> null
            }
            val member = group.role == TOOLBAR || box != null || group.role == ROLE_TABLIST && node.role == ROLE_TAB ||
                CHOICE_KEYS && group.isChoiceGroup && node.role == group.choiceItem
            if (node.listens && (node === group || !member || !node.isPressable)) custom = true
            if (member && canvas.stops.available(node)) {
                if (selected == null && group.role != TOOLBAR &&
                    (node.isAxSelected || nodes[box?.id]?.isAxSelected == true)) selected = node.member()
                controls.add(node.member())
                if (!tabEntry) cells.add(box ?: Cell(0, node.id, 0f, 0f))
            }
            for (child in if (PAINT_ORDER) node.readingChildren else node.children) {
                nodes[child]?.let { visit(it, line, box) }
            }
        }
        visit(group, 0, null)
        val index = controls.indexOf(current ?: start.member())
        if (tabEntry) return Group(group.member(), controls, ByteArray(0), -1, selected, custom)
        if (index < 0 && current == null) return null
        val data = ByteBuffer.allocate(16 * controls.size)
        for (cell in cells) {
            data.putInt(cell.row).putInt(cell.id).putFloat(cell.left).putFloat(cell.right)
        }
        return Group(group.member(), controls, data.array(), index, selected, custom)
    }
}

internal fun ExactCanvasView.recoverGroup() = stops.recover(this)
internal fun ExactCanvasView.focusGroupButton(id: Int, choice: Boolean = false) = stops.focusButton(this, id, choice)
internal fun ExactCanvasView.revealGroupEntry(node: SceneNode) = stops.revealEntry(this, node)
internal fun ExactCanvasView.rememberGroup(id: Int) = stops.remember(this, id)
internal fun ExactCanvasView.requestedButton() = stops.requestedButton(this)
internal fun ExactCanvasView.groupScrolled(node: SceneNode) = stops.scrolled(this, node)
internal fun ExactCanvasView.groupStops(views: ArrayList<View>, order: List<Int>) = stops.filterStops(this, views, order)
internal fun ExactCanvasView.groupKey(event: KeyEvent) = stops.navigate(this, event)
internal fun ExactCanvasView.groupDefault() = stops.keyDefault

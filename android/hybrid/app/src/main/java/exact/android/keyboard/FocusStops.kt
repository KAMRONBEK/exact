package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View

internal const val FOCUS_STOPS = true

/** On an element that takes keys: a negative `tabindex`. */
private const val FLAG_PASSED_BY = 1 shl 16

/**
 * A canvas whose elements Tab and the arrow keys reach one by one. The canvas has Android's focus for the
 * element that has it, and offers a view without a look for each, which Android's focus search finds.
 */
abstract class StopCanvas(context: Context) : PointerCanvas(context) {
    internal val stops = FocusStops(this)

    override fun addFocusables(views: ArrayList<View>, direction: Int, mode: Int) {
        super.addFocusables(views, direction, mode)
        views.remove(this)
        stops.offer(views, mode, direction)
    }

    /** Adds a view without a layout pass of the window. */
    internal fun holdStop(stop: View) = addViewInLayout(stop, -1, LayoutParams(0, 0), true)

    override fun focusSearch(direction: Int): View? {
        val current = stops.current()
        parent?.focusSearch(current ?: this, direction)?.let { return it }
        // Android has nowhere to move with one candidate. The canvas can still
        // hold focus without a stop, including after the previous stop hid.
        if (!isFocused || current != null || direction != FOCUS_FORWARD && direction != FOCUS_BACKWARD) return null
        return getFocusables(direction).singleOrNull()
    }

    override fun dispatchKeyEvent(event: KeyEvent) =
        FOCUS_GROUPS && (this as ExactCanvasView).groupKey(event) ||
            stops.presses(event) || super.dispatchKeyEvent(event)

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) stops.leave()
        return super.dispatchTouchEvent(event)
    }

    override fun onFocusChanged(gained: Boolean, direction: Int, from: Rect?) {
        super.onFocusChanged(gained, direction, from)
        if (!gained) stops.leave()
    }

    override fun draw(canvas: Canvas) {
        super.draw(canvas)
        stops.draw(canvas)
    }
}

/** Whether an element has a ring, as the keyboard brought the focus to it. */
internal val StopCanvas.showsRing get() = stops.showsRing

/** Puts the stops of the canvas and the views beside it in the order in which a screen reader goes. */
internal abstract class StopLayout(context: Context) : ControlLayout(context) {
    override fun addFocusables(views: ArrayList<View>, direction: Int, mode: Int) {
        val start = views.size
        super.addFocusables(views, direction, mode)
        val canvas = (0 until childCount).firstNotNullOfOrNull { getChildAt(it) as? StopCanvas } ?: return
        val order = canvas.stops.order().withIndex().associate { it.value to it.index }
        fun place(view: View): Int = generateSequence(view) { it.parent as? View }.firstNotNullOfOrNull {
            order[if (it is ExactFieldHost.ExactEditText) it.binding?.id else it.tag]
        } ?: order.size
        views.subList(start, views.size).sortBy(::place)
    }
}

/** The slider, button or element with keys that has the focus of one canvas (LLP 1172.015 §2.2). */
internal class FocusStops(private val view: StopCanvas) : FocusGroups() {
    private val canvas get() = view as ExactCanvasView
    private val scene get() = canvas.scene
    private val views = HashMap<Int, Stop>()
    private val place = FieldPlacement(turns = true)
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    /** The button that has the focus, and the one that Enter or Space went down on. */
    private var button: SceneNode? = null
    private var pressed: SceneNode? = null
    /** Whether the keyboard brought the focus here. A touch shows no ring. */
    private var shown = false
    val showsRing get() = shown && focused() != null

    private inner class Stop(private val id: Int) : View(view.context) {
        init {
            tag = id
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }

        override fun requestFocus(direction: Int, from: Rect?): Boolean {
            if (FOCUS_GROUPS) {
                val node = scene.nodes[id] ?: return false
                if (node.isPressable) {
                    canvas.revealGroupEntry(node)
                    if (NATIVE_CONTROLS && !node.takesKeys) return canvas.focusGroupButton(id)
                }
            }
            return take(id)
        }
        override fun dispatchTouchEvent(event: MotionEvent) = false
        override fun dispatchHoverEvent(event: MotionEvent) = false
    }

    private fun isSlider(node: SceneNode) = SLIDERS && scene.sliderOf(node) != null

    /** The Material controls have a view of their own for each button. */
    private fun isButton(node: SceneNode) = !NATIVE_CONTROLS && buttonTarget(node)

    private fun buttonTarget(node: SceneNode) = node.isPressable && !node.isDisabled &&
        node.kind != KIND_RANGE && !node.isPointerNone && !node.isFieldReadonly &&
        scene.nodes[node.parentId]?.kind != KIND_TEXT && !canvas.primitives.isInvisibleLeaf(node, scene)

    fun available(node: SceneNode) = node.width > 0f && node.height > 0f && buttonTarget(node) &&
        isCanvasTargetLive(scene, node.id, node.generation, canvas.renderRootOverride)

    fun takeButton(id: Int) = take(id, shown || view.hasFocus() && !view.isFocused && !view.isInTouchMode)

    private fun isStop(node: SceneNode) = node.width > 0f && node.height > 0f &&
        (KEY_SURFACES && node.takesKeys || isSlider(node) || isButton(node)) &&
        isCanvasTargetLive(scene, node.id, node.generation, canvas.renderRootOverride)

    private fun focused(): SceneNode? {
        val keys = if (KEY_SURFACES) scene.nodes[canvas.keysNode(left = false)] else null
        val node = keys ?: button ?: if (SLIDERS) scene.keyed else null
        return node?.takeIf { view.isFocused && scene.nodes[it.id] === it && isStop(it) }
    }

    /** The view of the element that has the focus. */
    fun current(): View? = focused()?.let { stop(it) }

    /** The nodes of the canvas, in the order in which a screen reader goes. */
    fun order(): List<Int> = buildList {
        fun visit(id: Int) {
            val node = scene.nodes[id]?.takeIf { !it.isAxHidden } ?: return
            add(id)
            (if (PAINT_ORDER) node.readingChildren else node.children).forEach(::visit)
        }
        val root = canvas.renderRootOverride
        if (root != 0) visit(root) else scene.roots.forEach(::visit)
    }

    /** With touch, a field's Next goes to the next field, not to a button. */
    fun offer(views: ArrayList<View>, mode: Int, direction: Int) {
        val current = focused()
        if (mode and View.FOCUSABLES_TOUCH_MODE != 0 && current == null) return
        val order = order()
        val nodes = order.mapNotNull(scene.nodes::get).filter {
            it === current || isStop(it) && !(KEY_SURFACES && it.takesKeys && it.flags and FLAG_PASSED_BY != 0)
        }
        val gone = this.views.keys - nodes.mapTo(HashSet()) { it.id }
        for (id in gone) view.removeViewInLayout(this.views.remove(id))
        nodes.mapNotNullTo(views, ::stop)
        if (FOCUS_GROUPS && (direction == View.FOCUS_FORWARD || direction == View.FOCUS_BACKWARD)) {
            canvas.groupStops(views, order)
        }
    }

    /** The view for [node], at its place. An arrow key goes to the nearest one. */
    fun stop(node: SceneNode): View? {
        val density = canvas.density
        if (!place.resolve(scene, node, canvas.renderRootOverride, density, canvas::restingTransform)) return null
        val stop = views.getOrPut(node.id) { Stop(node.id).also(view::holdStop) }
        val box = place.around(0f, 0f, node.shownWidth, node.shownHeight)
        stop.layout(
            (box.left * density).toInt(), (box.top * density).toInt(),
            (box.right * density).toInt(), (box.bottom * density).toInt(),
        )
        return stop
    }

    private fun take(id: Int, keyboard: Boolean = true): Boolean {
        val node = scene.nodes[id]?.takeIf(::isStop) ?: return false
        leave()
        if (SLIDERS && isSlider(node)) scene.keySlider(canvas, node)
        if (KEY_SURFACES && node.takesKeys) {
            if (!canvas.focusKeys(id)) return false
        } else {
            if (!view.isFocused && !view.requestFocus()) return false
            if (KEY_SURFACES || SURFACE_KEYBOARD) canvas.commandKeys(0, blur = true)
            if (isButton(node)) button = node
        }
        if (FOCUS_GROUPS && !(KEY_SURFACES && node.takesKeys)) canvas.rememberGroup(id)
        shown = keyboard
        canvas.revealField(FieldFocus(id, node.generation))
        view.invalidate()
        return true
    }

    /** Another element takes the focus, or a touch begins. */
    fun leave() {
        if (shown) view.invalidate()
        if (FOCUS_GROUPS) canvas.rememberGroup(0)
        shown = false
        if (SLIDERS) scene.keySlider(canvas, null)
        button = null
        pressed = null
    }

    /** Enter and Space press a button when they come up, as on a platform view. Space presses no link. */
    fun presses(event: KeyEvent): Boolean {
        val node = button?.takeIf { it === focused() && event.isPlainEnterOrSpace } ?: return false
        if (node.role == ROLE_LINK && event.keyCode == KeyEvent.KEYCODE_SPACE) return false
        if (event.action == KeyEvent.ACTION_DOWN) {
            if (event.repeatCount == 0) pressed = node
        } else {
            if (pressed === node && !event.isCanceled) canvas.ax.press(node)
            pressed = null
        }
        return true
    }

    /** A dark line in a light one shows on any ground. */
    fun draw(target: Canvas) {
        val node = (if (shown) focused() else null) ?: return
        val density = canvas.density
        if (!place.resolve(scene, node, canvas.renderRootOverride, density, canvas::restingTransform)) return
        val save = target.save()
        target.scale(density, density)
        target.translate(place.x, place.y)
        if (place.turn != 0f) target.rotate(place.turn, 0f, 0f)
        target.scale(place.scale, place.scaleY)
        target.clipRect(place.left, place.top, place.right, place.bottom)
        for ((colour, width) in listOf(Color.WHITE to 4f, Color.BLACK to 2f)) {
            paint.color = colour
            paint.strokeWidth = width
            val round = (node.radiusTL - 2f).coerceIn(0f, minOf(node.shownWidth, node.shownHeight) / 2f)
            target.drawRoundRect(2f, 2f, node.shownWidth - 2f, node.shownHeight - 2f, round, round, paint)
        }
        target.restoreToCount(save)
    }
}

internal val KeyEvent.isPlainEnterOrSpace
    get() = hasNoModifiers() && (keyCode == KeyEvent.KEYCODE_ENTER || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER ||
        keyCode == KeyEvent.KEYCODE_SPACE || keyCode == KeyEvent.KEYCODE_DPAD_CENTER)

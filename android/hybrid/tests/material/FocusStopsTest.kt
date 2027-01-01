package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.Looper
import android.os.SystemClock
import android.view.KeyEvent
import android.view.KeyEvent.*
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.annotation.GraphicsMode
import org.robolectric.util.ReflectionHelpers

private const val KEYS = FLAG_FOCUSABLE or (1 shl 14)
private const val PASSED_BY = 1 shl 16

private const val FIRST = 2
private const val SAVE = 3
private const val VOLUME = 4
private const val DELETE = 5
private const val BOX = 6
private const val PASSED = 7
private const val OFF = 8
private const val DRAWING = 9
private const val LAST = 10

/** A page with every kind of element that a keyboard reaches, one below the other. */
@RunWith(RobolectricTestRunner::class)
@Config(shadows = [GroupOrder::class], sdk = [29, 36, 37], manifest = Config.NONE, qualifiers = "mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class FocusStopsTest : FocusStopCases()

abstract class FocusStopCases {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val heard = mutableListOf<String>()
    private var onKey: () -> Unit = { canvas.groupDefault()?.invoke() }
    private val canvas: ExactCanvasView = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, id, _ -> heard += "press $id" }, { _, _ -> },
        { _, id, _, _, value ->
            heard += "$id ${value.substringBefore('\n')}"
            if (!value.endsWith("\nup")) onKey()
        }, {},
    )
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas, onDispatchText = { _, _, _, _, _, _ -> },
        onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    )
    private val image = Bitmap.createBitmap(400, 400, Bitmap.Config.ARGB_8888)
    private val stops = listOf(FIRST, SAVE, VOLUME, DELETE, BOX, DRAWING, LAST)

    init {
        node(1).apply { y = 0f; height = 400f; children = (FIRST..LAST).toList().toIntArray() }
        for (id in listOf(FIRST, LAST)) node(id, KIND_FIELD).also { scene.editableIds.add(id) }
        for (id in listOf(SAVE, DELETE)) node(id, KIND_PRESSABLE, FLAG_PRESSABLE).apply { role = ROLE_BUTTON; bgColor = Color.CYAN }
        val slider = node(VOLUME, KIND_RANGE)
        scene.readSlider(slider, ByteBuffer.allocate(17).putFloat(5f).putFloat(0f).putFloat(10f).putFloat(1f).put(0).apply { flip() })
        for (id in listOf(BOX, DRAWING)) node(id, flags = KEYS)
        node(PASSED, flags = KEYS or PASSED_BY)
        node(OFF, flags = KEYS or FLAG_DISABLED)
        scene.roots = intArrayOf(1)
        page.addView(canvas)
        activity.setContentView(page)
        controller.windowFocusChanged(true)
        fields.sync(darkMode = false)
        val size = View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY)
        page.measure(size, size)
        page.layout(0, 0, 400, 400)
        update()
    }

    @After fun finish() {
        images.shutdown()
        controller.pause().stop().destroy()
    }

    private fun node(id: Int, kind: Int = KIND_BOX, flags: Int = 0) = SceneNode(id).also {
        it.parentId = if (id == 1) 0 else 1
        it.kind = kind
        it.flags = flags
        it.y = (id - FIRST) * 40f
        it.width = 400f
        it.height = 32f
        scene.nodes[id] = it
    }

    /** Give the canvas the scene and draw it. */
    private fun update(topologyChanged: Boolean = true) {
        scene.revision++
        scene.axTopologyChanged = topologyChanged
        canvas.onSceneUpdated()
        image.eraseColor(Color.TRANSPARENT)
        canvas.draw(Canvas(image))
        shadowOf(Looper.getMainLooper()).idle()
    }

    /** The element that has the focus. */
    private fun focused(): Int? = when (val view = page.findFocus()) {
        is ExactFieldHost.ExactEditText -> view.binding?.id
        canvas -> canvas.stops.current()?.tag as Int?
        else -> view?.tag as Int?
    }

    /** What the window does with Tab, once no view has used it. */
    private fun move(direction: Int): Int? {
        assertTrue("$direction from ${focused()}", page.findFocus().focusSearch(direction).requestFocus(direction))
        return focused()
    }

    /** The window and then its views hear a key. */
    private fun press(key: Int, meta: Int = 0) {
        val now = SystemClock.uptimeMillis()
        for (event in listOf(ACTION_DOWN, ACTION_UP).map { KeyEvent(now, now, it, key, 0, meta) }) {
            scene.releaseKey(event)
            page.dispatchKeyEvent(event)
        }
        shadowOf(Looper.getMainLooper()).idle()
    }

    /** The elements with a ring. */
    private fun rings(): List<Int> {
        update()
        return (FIRST..LAST).filter { image.getPixel(200, (it - FIRST) * 40 + 2) == Color.BLACK }
    }

    @Test fun tabStopsOnceAtEachElementInBothDirections() {
        fields.bindings.getValue(FIRST).view.requestFocusFromTouch()
        assertEquals(stops.drop(1) + FIRST, stops.map { move(View.FOCUS_FORWARD) })
        assertEquals(stops.reversed(), stops.map { move(View.FOCUS_BACKWARD) })
        scene.nodes.getValue(VOLUME).flags = FLAG_DISABLED
        scene.nodes.getValue(BOX).flags = KEYS or FLAG_AX_HIDDEN
        update()
        assertEquals(listOf(SAVE, DELETE, DRAWING, LAST), List(4) { move(View.FOCUS_FORWARD) })
    }

    @Test fun oneElementHasTheRingAndTheKeys() {
        fields.bindings.getValue(FIRST).view.requestFocusFromTouch()
        for (id in stops.drop(1)) {
            assertEquals(id, move(View.FOCUS_FORWARD))
            heard.clear()
            press(KEYCODE_DPAD_UP)
            when (id) {
                VOLUME -> assertEquals(listOf("4 6.0", "4 6.0"), heard)
                BOX, DRAWING -> assertEquals(listOf("$id ArrowUp", "$id ArrowUp"), heard)
                else -> assertEquals(emptyList<String>(), heard)
            }
            if (id in listOf(VOLUME, BOX, DRAWING) || !NATIVE_CONTROLS && id in listOf(SAVE, DELETE)) assertEquals(listOf(id), rings())
            else assertEquals("$id has the platform's own look", emptyList<Int>(), rings())
        }
    }

    @Test fun aTouchTakesTheRingAndTabGoesOnFromThere() {
        assertTrue(canvas.requestFocus())
        canvas.focusKeys(BOX)
        assertEquals("focus() shows no ring", emptyList<Int>(), rings())
        assertEquals(DRAWING, move(View.FOCUS_FORWARD))
        assertEquals(listOf(DRAWING), rings())
        val down = MotionEvent.obtain(1, 1, MotionEvent.ACTION_DOWN, 200f, 170f, 0)
        canvas.dispatchTouchEvent(down)
        down.recycle()
        assertEquals(emptyList<Int>(), rings())
        canvas.focusKeys(PASSED)
        assertEquals("the place of an element that Tab passes by", DRAWING, move(View.FOCUS_FORWARD))
        assertEquals(BOX, move(View.FOCUS_BACKWARD))
        scene.nodes.getValue(BOX).flags = KEYS or FLAG_DISABLED
        update()
        assertEquals("a disabled element keeps no focus", null, focused())
    }

    @Test fun theCanvasDrawsAPageOfWholeFramesWhileAnElementHasTheRing() {
        scene.nodes.getValue(1).children = intArrayOf(BOX, DRAWING)
        for (id in listOf(FIRST, LAST)) fields.bindings.getValue(id).view.isFocusable = false
        update()
        assertTrue(canvas.requestFocusFromTouch())
        val screen = UniformScreen(canvas)
        ReflectionHelpers.setField(scene.uniform, "screen", screen)
        ReflectionHelpers.setField(scene.uniform, "page", canvas)
        fun draws() {
            ReflectionHelpers.setField(screen, "shows", true)
            canvas.invalidate()
        }
        // It learns where the fields are.
        draws()
        draws()
        assertTrue("Nothing needs the window", screen.shows)
        for (id in listOf(BOX, DRAWING)) {
            assertEquals(id, move(View.FOCUS_FORWARD))
            assertFalse("The window shows the ring of $id", screen.shows)
            draws()
            assertFalse("It moves with the page", screen.shows)
        }
        canvas.stops.leave()
        draws()
        assertTrue(screen.shows)
    }

    @Test fun tabEntersTheOnlyButtonInEitherDirection() {
        scene.nodes.getValue(1).children = intArrayOf(SAVE)
        for (id in listOf(FIRST, LAST)) fields.bindings.getValue(id).view.isFocusable = false
        update()
        for (direction in listOf(View.FOCUS_FORWARD, View.FOCUS_BACKWARD)) {
            assertTrue(canvas.requestFocusFromTouch())
            canvas.stops.leave()
            assertEquals(null, focused())
            assertEquals(SAVE, move(direction))
            pressSave()
        }
    }

    private fun pressSave() {
        heard.clear()
        press(KEYCODE_ENTER)
        if (NATIVE_CONTROLS) {
            val done = CountDownLatch(1)
            checkNotNull(scene.focus.events).post { done.countDown() }
            assertTrue(done.await(3, TimeUnit.SECONDS))
            shadowOf(Looper.getMainLooper()).idle()
        }
        assertEquals(listOf("press $SAVE"), heard)
    }

    @Test fun tabReachesTheRemainingButtonAfterTheFocusedButtonHides() {
        scene.nodes.getValue(1).children = intArrayOf(SAVE, DELETE)
        for (id in listOf(FIRST, LAST)) fields.bindings.getValue(id).view.isFocusable = false
        assertTrue(canvas.requestFocusFromTouch())
        for (direction in listOf(View.FOCUS_FORWARD, View.FOCUS_BACKWARD)) {
            val button = scene.nodes.getValue(DELETE)
            button.flags = FLAG_PRESSABLE
            button.inert = false
            update()
            assertEquals(DELETE, move(View.FOCUS_BACKWARD))
            button.flags = button.flags or FLAG_COVERED
            button.inert = true
            update()
            assertTrue(canvas.isFocused)
            assertEquals(null, focused())
            assertEquals(SAVE, move(direction))
            pressSave()
        }
    }

    @Test fun tabEntersTheOnlyStopAfterItsNeighbourHides() {
        fields.bindings.getValue(FIRST).view.requestFocusFromTouch()
        assertTrue(canvas.requestFocus())
        for (id in listOf(FIRST, LAST)) fields.bindings.getValue(id).view.isFocusable = false
        scene.nodes.getValue(1).children = intArrayOf(BOX, DRAWING)
        update()
        assertEquals(DRAWING, move(View.FOCUS_BACKWARD))
        scene.nodes.getValue(DRAWING).apply {
            flags = flags or FLAG_COVERED
            inert = true
        }
        update()
        assertEquals(null, focused())
        assertEquals(BOX, move(View.FOCUS_FORWARD))
        heard.clear()
        press(KEYCODE_ENTER)
        assertEquals(listOf("6 Enter", "6 Enter"), heard)
    }

    @Test fun aStopOutOfSightScrollsIntoView() {
        val list = scene.nodes.getValue(1)
        list.kind = KIND_SCROLL
        list.flags = FLAG_SCROLLS
        list.height = 160f
        list.contentHeight = 400f
        update()
        assertTrue(canvas.requestFocus())
        canvas.focusKeys(BOX)
        assertEquals(DRAWING, move(View.FOCUS_FORWARD))
        assertTrue("${list.scrollY}", list.scrollY >= 280f + 32f - 160f)
    }

    @Test fun nextOnATouchScreenGoesToTheNextField() {
        fields.bindings.getValue(FIRST).view.requestFocus()
        val views = ArrayList<View>()
        page.addFocusables(views, View.FOCUS_FORWARD, View.FOCUSABLES_TOUCH_MODE)
        assertEquals(listOf(FIRST, LAST), views.map { (it as ExactFieldHost.ExactEditText).binding?.id })
        assertFalse(canvas in views)
    }

    private fun toolbar() {
        node(11).apply {
            role = 85
            children = intArrayOf(3, 4, 5, 6)
            y = 40f
            height = 160f
        }
        scene.nodes.getValue(1).children = intArrayOf(FIRST, 11, LAST)
        for (id in 3..6) node(id, KIND_PRESSABLE, FLAG_PRESSABLE).apply {
            parentId = 11
            role = ROLE_BUTTON
            bgColor = Color.CYAN
            y -= 40f
        }
        update()
        fields.bindings.getValue(FIRST).view.requestFocusFromTouch()
    }

    @Test fun toolbarHasOneStopAndRemembersTheLastButton() {
        toolbar()
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        val sibling = View(activity).apply { tag = 5 }
        val offered = arrayListOf(sibling)
        canvas.addFocusables(offered, View.FOCUS_FORWARD, View.FOCUSABLES_ALL)
        assertTrue(sibling in offered)
        assertEquals(3, move(View.FOCUS_FORWARD))
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(5, focused())
        assertEquals(LAST, move(View.FOCUS_FORWARD))
        assertEquals(5, move(View.FOCUS_BACKWARD))
        press(KeyEvent.KEYCODE_MOVE_HOME)
        assertEquals(3, focused())
        press(KeyEvent.KEYCODE_DPAD_LEFT)
        assertEquals(6, focused())
        scene.nodes.getValue(11).flags = FLAG_LAYOUT_RTL
        update()
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        assertEquals(5, focused())
    }

    @Test fun selectedTabWinsOnReentryAndTheOuterListenerHearsTheMove() {
        toolbar()
        scene.nodes.getValue(1).flags = FLAG_FIELD_POLICY
        scene.nodes.getValue(11).role = ROLE_TABLIST
        for (id in 3..6) scene.nodes.getValue(id).role = ROLE_TAB
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_AX_SELECTED
        update()
        assertEquals(4, move(View.FOCUS_FORWARD))
        if (!NATIVE_CONTROLS) assertEquals(listOf(4), rings())
        heard.clear()
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(5, focused())
        assertEquals(listOf("4 ArrowRight", "4 ArrowRight"), heard)
        assertEquals(LAST, move(View.FOCUS_FORWARD))
        assertEquals(4, move(View.FOCUS_BACKWARD))
    }

    @Test fun repeatedRightReleasesEachSourceOnce() {
        toolbar()
        scene.nodes.getValue(1).flags = FLAG_FIELD_POLICY
        update()
        move(View.FOCUS_FORWARD)
        heard.clear()
        for (repeat in 0..1) page.dispatchKeyEvent(KeyEvent(0, 0, ACTION_DOWN, KEYCODE_DPAD_RIGHT, repeat))
        val up = KeyEvent(ACTION_UP, KEYCODE_DPAD_RIGHT)
        scene.releaseKey(up)
        page.dispatchKeyEvent(up)
        assertEquals(5, focused())
        assertEquals(listOf("3 ArrowRight", "3 ArrowRight", "4 ArrowRight", "4 ArrowRight"), heard)
    }

    @Test fun aToolbarWithItsOwnListenerKeepsItsStopsAndKeys() {
        toolbar()
        scene.nodes.getValue(11).flags = FLAG_FIELD_POLICY
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        heard.clear()
        assertTrue(page.dispatchKeyEvent(KeyEvent(ACTION_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)))
        scene.releaseKey(KeyEvent(ACTION_UP, KeyEvent.KEYCODE_DPAD_DOWN))
        assertEquals(listOf("3 ArrowDown", "3 ArrowDown"), heard)
        assertEquals(3, focused())
        assertEquals(4, move(View.FOCUS_FORWARD))
    }

    @Test fun crossAxisArrowsPassThrough() {
        toolbar()
        move(View.FOCUS_FORWARD)
        assertFalse(canvas.groupKey(KeyEvent(ACTION_DOWN, KEYCODE_DPAD_DOWN)))
        scene.nodes.getValue(11).flags = FLAG_FIELD_BARE
        update()
        assertFalse(canvas.groupKey(KeyEvent(ACTION_DOWN, KEYCODE_DPAD_RIGHT)))
    }

    @Test fun plainButtonsSendOtherKeysToTheGroupAndItsParent() {
        toolbar()
        move(View.FOCUS_FORWARD)
        for (listener in listOf(11, 1)) {
            scene.nodes.getValue(11).flags = 0
            scene.nodes.getValue(listener).flags = FLAG_FIELD_POLICY
            update()
            heard.clear()
            press(KeyEvent.KEYCODE_A)
            press(KeyEvent.KEYCODE_ESCAPE)
            press(KeyEvent.KEYCODE_PAGE_DOWN)
            assertEquals(listOf("a", "Escape", "PageDown").flatMap { listOf("3 $it", "3 $it") }, heard)
        }
    }

    @Test fun aButtonListenerLeavesOneToolbarStop() {
        toolbar()
        scene.nodes.getValue(3).flags = FLAG_PRESSABLE or KEYS or FLAG_FIELD_POLICY
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        assertEquals(LAST, move(View.FOCUS_FORWARD))
    }

    @Test fun aButtonCanCancelItsArrowBeforeFocusMoves() {
        toolbar()
        scene.nodes.getValue(3).flags = FLAG_PRESSABLE or KEYS or FLAG_FIELD_POLICY
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_FIELD_POLICY
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        var allowed: (() -> Unit)? = null
        onKey = { allowed = canvas.groupDefault() }
        heard.clear()
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(listOf("3 ArrowRight", "3 ArrowRight"), heard)
        assertEquals(3, focused())
        checkNotNull(allowed).invoke()
        assertEquals(4, focused())
        allowed = null
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        checkNotNull(allowed).invoke()
        assertEquals(5, focused())
        heard.clear()
        press(KeyEvent.KEYCODE_DPAD_LEFT)
        assertEquals(4, focused())
        assertTrue(heard.isEmpty())
    }

    @Test fun aReleaseListenerDoesNotDelayAnArrow() {
        toolbar()
        scene.nodes.getValue(3).flags = FLAG_PRESSABLE or FLAG_FIELD_POLICY or FLAG_FIELD_BARE
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        heard.clear()
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        assertEquals(listOf("3 ArrowRight"), heard)
    }

    @Test fun aButtonCanCancelActivationWithoutTabIndex() {
        toolbar()
        scene.nodes.getValue(3).flags = FLAG_PRESSABLE or FLAG_FIELD_POLICY
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        var taken = true
        onKey = { keyDefault(3, "Enter\nEnter\nfalse\nfalse", taken, canvas.groupDefault())?.invoke(canvas.keys) }
        heard.clear()
        press(KeyEvent.KEYCODE_BACK)
        assertTrue(heard.isEmpty())
        press(KeyEvent.KEYCODE_ENTER)
        assertEquals(listOf("3 Enter", "3 Enter"), heard)
        taken = false
        press(KeyEvent.KEYCODE_ENTER)
        assertEquals(1, heard.count { it == "press 3" })
    }

    @Test fun aPressableGroupOwnsItsArrows() {
        toolbar()
        scene.nodes.getValue(11).flags = FLAG_PRESSABLE or FLAG_FIELD_POLICY
        update()
        assertTrue(canvas.focusGroupButton(3))
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(3, focused())
    }

    @Test fun tabRevealsTheSelectedTabOnlyOnEntry() {
        scrollingToolbar()
        scene.nodes.getValue(11).role = ROLE_TABLIST
        for (id in 3..6) scene.nodes.getValue(id).role = ROLE_TAB
        scene.nodes.getValue(6).flags = FLAG_PRESSABLE or FLAG_AX_SELECTED
        update()
        val entry = page.findFocus().focusSearch(View.FOCUS_FORWARD)
        assertFalse(6 in canvas.exposedAccessibilityIds())
        assertTrue(entry.requestFocus(View.FOCUS_FORWARD))
        assertEquals(6, focused())
        assertTrue(6 in canvas.exposedAccessibilityIds())
        assertEquals(LAST, move(View.FOCUS_FORWARD))
    }

    private fun scrollingToolbar() {
        toolbar()
        scene.nodes.getValue(11).apply {
            kind = KIND_SCROLL
            flags = FLAG_SCROLLS
            width = 200f
            contentWidth = 400f
        }
        for (id in 3..6) scene.nodes.getValue(id).apply {
            width = 100f
            x = (id - 3) * width
            y = 0f
        }
    }

    @Test fun revealAccountsForTheInnerScrollOffset() {
        scrollingToolbar()
        val outer = scene.nodes.getValue(11)
        outer.children = intArrayOf(12)
        node(12, KIND_SCROLL, FLAG_SCROLLS).apply {
            parentId = 11
            children = intArrayOf(3, 4, 5, 6)
            y = 0f
            width = 400f
            contentWidth = 400f
            scrollX = 60f
        }
        for (id in 3..6) scene.nodes.getValue(id).parentId = 12
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        press(KEYCODE_MOVE_END)
        assertEquals(6, focused())
        assertEquals(140f, outer.scrollX)
    }

    @Test fun aRevealedChoiceTakesFocusBeforeTheNextDraw() {
        scrollingToolbar()
        scene.nodes.getValue(11).role = ROLE_LISTBOX
        for (id in 3..6) scene.nodes.getValue(id).role = ROLE_OPTION
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        assertFalse(6 in canvas.exposedAccessibilityIds())
        val from = scene.nodes.getValue(3)
        val to = scene.nodes.getValue(6)
        canvas.stops.typed(from, "z", 1L)
        val commands = ByteBuffer.allocate(48)
        for (word in intArrayOf(6, 1, 3, 3, 0, 0, 6, CHOICE_FOCUS, 0, 0, 0, 0)) commands.putInt(word)
        commands.flip()
        commands.applyFieldCommands({ run, last -> canvas.revealRows(run, last) },
            { _, _, _ -> error("selection") },
            { id, kind ->
                assertTrue(id in canvas.exposedAccessibilityIds())
                assertEquals(CHOICE_FOCUS, kind)
                fields.moveFocus(canvas, id, false, choice = true)
            },
            { _, _ -> error("format") }, { _, _, _, _, _ -> error("replacement") })
        assertEquals(6, focused())
        from.flags = FLAG_PRESSABLE or FLAG_DISABLED
        fields.moveFocus(canvas, from.id, false, choice = true)
        assertEquals("ze", canvas.stops.typed(to, "e", 2L))
    }

    @Test fun endRevealsTheLastToolbarButton() {
        scrollingToolbar()
        scene.nodes.getValue(1).flags = FLAG_FIELD_POLICY
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        assertFalse(6 in canvas.exposedAccessibilityIds())
        heard.clear()
        press(KEYCODE_MOVE_END)
        assertEquals(listOf("3 End", "3 End"), heard)
        assertEquals(6, focused())
        assertTrue(6 in canvas.exposedAccessibilityIds())
    }

    @Test fun downRevealsTheSecondGridRow() {
        grid()
        scene.nodes.getValue(11).apply {
            kind = KIND_SCROLL
            flags = FLAG_SCROLLS
            height = 40f
            contentHeight = 80f
        }
        update()
        fields.moveFocus(canvas, 4, false)
        assertFalse(6 in canvas.exposedAccessibilityIds())
        press(KEYCODE_DPAD_DOWN)
        assertEquals(6, focused())
        assertTrue(6 in canvas.exposedAccessibilityIds())
    }

    @Test fun controlHomeAndEndSpanTheGrid() {
        grid(nested = true)
        scene.nodes.getValue(14).flags = FLAG_AX_SELECTED
        update()
        assertEquals(4, move(View.FOCUS_FORWARD))
        press(KEYCODE_MOVE_END, KeyEvent.META_CTRL_ON)
        assertEquals(6, focused())
        press(KEYCODE_MOVE_HOME, KeyEvent.META_CTRL_ON)
        assertEquals(3, focused())
    }

    @Test fun verticalTabsUseDown() {
        toolbar()
        scene.nodes.getValue(11).apply {
            role = ROLE_TABLIST
            flags = FLAG_FIELD_BARE
        }
        for (id in 3..6) scene.nodes.getValue(id).role = ROLE_TAB
        update()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_DOWN)
        assertEquals(4, focused())
    }

    @Test fun aVerticalToolbarUsesDown() {
        toolbar()
        scene.nodes.getValue(11).flags = FLAG_FIELD_BARE
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        press(KEYCODE_DPAD_DOWN)
        assertEquals(4, focused())
    }

    @Test fun removalTriesTheNextButtonThenThePreviousOne() {
        toolbar()
        move(View.FOCUS_FORWARD)
        repeat(2) { press(KEYCODE_DPAD_RIGHT) }
        assertEquals(5, focused())
        shadowOf(activity.getSystemService(AccessibilityManager::class.java)).setEnabled(true)
        update()
        var focusEvents = 0
        page.accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onRequestSendAccessibilityEvent(host: ViewGroup, child: View, event: AccessibilityEvent): Boolean {
                if (event.eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED) focusEvents++
                return super.onRequestSendAccessibilityEvent(host, child, event)
            }
        }
        val nodes = canvas.accessibilityNodeProvider
        assertTrue(nodes.performAction(3, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null))
        assertEquals(1, focusEvents)
        for ((gone, next) in listOf(5 to 6, 6 to 4)) {
            scene.nodes.remove(gone)
            val bar = scene.nodes.getValue(11)
            bar.children = bar.children.filter { it != gone }.toIntArray()
            update()
            assertEquals(next, focused())
            assertEquals(1, focusEvents)
            assertTrue(nodes.createAccessibilityNodeInfo(3)!!.isAccessibilityFocused)
        }
    }

    @Test fun focusWaitsForAReplacementButton() {
        toolbar()
        assertEquals(3, move(View.FOCUS_FORWARD))
        scene.nodes.getValue(6).generation++
        fields.moveFocus(canvas, 6, false)
        update()
        assertEquals(6, focused())
    }

    @Test fun focusWaitsForAButtonThatReplacesAKeyStop() {
        toolbar()
        val target = scene.nodes.getValue(6)
        target.flags = FLAG_PRESSABLE or KEYS
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        target.flags = FLAG_PRESSABLE
        fields.moveFocus(canvas, 6, false)
        update()
        assertEquals(6, focused())
    }

    @Test fun recoveryInAScrolledToolbarReachesAButtonInSight() {
        toolbar()
        scene.nodes.getValue(11).apply {
            kind = KIND_SCROLL
            flags = FLAG_SCROLLS
            height = 80f
            contentHeight = 160f
            scrollY = 40f
        }
        update()
        assertFalse(6 in canvas.exposedAccessibilityIds())
        assertTrue(4 in canvas.exposedAccessibilityIds())
        fields.moveFocus(canvas, 4, false)
        assertEquals(4, focused())
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(5, focused())
        scene.nodes.getValue(5).flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        val target = if (NATIVE_CONTROLS) 4 else 6
        assertEquals(target, focused())
        assertTrue(target in canvas.exposedAccessibilityIds())
    }

    @Test fun returningToTheCanvasFromAFieldDoesNotRestoreTheToolbar() {
        toolbar()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_MOVE_END)
        assertEquals(6, focused())
        assertEquals(LAST, move(View.FOCUS_FORWARD))
        scene.nodes.getValue(6).flags = FLAG_PRESSABLE or FLAG_DISABLED
        assertTrue(canvas.requestFocus())
        update()
        assertEquals(null, focused())
    }

    @Test fun recoveryStopsAtAnAlertDialog() {
        toolbar()
        node(12).apply {
            role = 8
            parentId = 11
            children = intArrayOf(5)
            y = 80f
        }
        scene.nodes.getValue(5).apply {
            parentId = 12
            y = 0f
        }
        scene.nodes.getValue(11).children = intArrayOf(3, 4, 12, 6)
        update()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        assertEquals(6, focused())
    }

    @Test fun hidingTheFocusedButtonMovesFocusToItsNeighbour() {
        toolbar()
        assertEquals(3, move(View.FOCUS_FORWARD))
        fun hide(id: Int) {
            val node = scene.nodes.getValue(id)
            node.flags = node.flags or FLAG_COVERED
            node.inert = true
            update()
        }
        hide(3)
        if (NATIVE_CONTROLS) assertEquals(null, canvas.buttons!!.faceFor(scene.nodes.getValue(3)))
        else assertEquals(listOf(4), rings())
        assertEquals(4, focused())
        hide(11)
        assertEquals(null, focused())
    }

    @Test fun aHiddenButtonUsesThePreviousOrderEvenIfTheOthersMove() {
        toolbar()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_AX_HIDDEN
        scene.nodes.getValue(11).children = intArrayOf(5, 4, 3, 6)
        update()
        assertEquals(5, focused())
    }

    @Test fun anExplicitMoveKeepsTheKeyboardRingButATouchDoesNot() {
        toolbar()
        for (id in 3..6) scene.nodes.getValue(id).flags = FLAG_PRESSABLE or KEYS
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        fields.moveFocus(canvas, 5, false)
        assertEquals(listOf(5), rings())
        val down = MotionEvent.obtain(1, 1, MotionEvent.ACTION_DOWN, 200f, 300f, 0)
        canvas.dispatchTouchEvent(down)
        down.recycle()
        fields.moveFocus(canvas, 4, false)
        assertEquals(4, focused())
        assertEquals(emptyList<Int>(), rings())
    }

    @Test fun aTouchEndsKeyboardRecovery() {
        toolbar()
        assertEquals(3, move(View.FOCUS_FORWARD))
        val down = MotionEvent.obtain(1, 1, MotionEvent.ACTION_DOWN, 200f, 300f, 0)
        canvas.dispatchTouchEvent(down)
        down.recycle()
        scene.nodes.remove(3)
        scene.nodes.getValue(11).children = intArrayOf(4, 5, 6)
        update()
        assertFalse(focused() in listOf(4, 5, 6))
        assertEquals(emptyList<Int>(), rings())
    }

    @Test fun focusReachesAButtonEnabledInTheSameAction() {
        toolbar()
        val target = scene.nodes.getValue(6)
        target.flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_DISABLED
        target.flags = FLAG_PRESSABLE
        fields.moveFocus(canvas, 6, false)
        update()
        assertEquals(6, focused())
    }

    @Test fun aLaterFocusCancelsARequestWaitingForTheButton() {
        toolbar()
        val target = scene.nodes.getValue(6)
        target.flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        target.flags = FLAG_PRESSABLE
        fields.moveFocus(canvas, 6, false)
        fields.moveFocus(canvas, 4, false)
        update()
        assertEquals(4, focused())
    }

    @Test fun enablingASiblingUpdatesTheOrderWithoutAnAccessibilityTreeChange() {
        toolbar()
        scene.enableAccessibilityTracking()
        val next = scene.nodes.getValue(5)
        next.flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        next.flags = FLAG_PRESSABLE
        update(topologyChanged = false)
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_DISABLED
        update(topologyChanged = false)
        assertEquals(5, focused())
    }

    @Test fun aDisabledSiblingLeavesThePreviousOrder() {
        toolbar()
        scene.enableAccessibilityTracking()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        val next = scene.nodes.getValue(5)
        next.flags = FLAG_PRESSABLE or FLAG_DISABLED
        update(topologyChanged = false)
        next.flags = FLAG_PRESSABLE
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_DISABLED
        update(topologyChanged = false)
        assertEquals(6, focused())
    }

    @Test fun recoveryIncludesTogglesAndSkipsEditorsAndSliders() {
        toolbar()
        scene.nodes.getValue(3).kind = KIND_CHECKBOX
        scene.nodes.getValue(5).kind = KIND_SWITCH
        scene.nodes.getValue(4).apply {
            kind = KIND_FIELD
            flags = FLAG_EDITABLE
        }
        scene.nodes.getValue(6).kind = KIND_RANGE
        update()
        assertEquals(3, move(View.FOCUS_FORWARD))
        scene.nodes.getValue(3).flags = FLAG_PRESSABLE or FLAG_DISABLED
        update()
        assertEquals(5, focused())
    }

    @Test fun recoverySkipsHiddenAndReusedButtonsAndYieldsToAnExplicitFocus() {
        toolbar()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        scene.nodes.getValue(4).flags = FLAG_DISABLED
        scene.nodes.getValue(5).flags = FLAG_PRESSABLE or FLAG_AX_HIDDEN
        scene.nodes.getValue(6).generation++
        update()
        assertEquals(3, focused())
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE
        scene.nodes.getValue(5).flags = FLAG_PRESSABLE
        update()
        scene.nodes.getValue(3).flags = FLAG_PRESSABLE or FLAG_AX_HIDDEN
        fields.moveFocus(canvas, 6, false)
        update()
        assertEquals(6, focused())
    }

    @Test fun aRemovedGridRowKeepsTheColumn() = removeRow(0f, 6)

    @Test fun aScrolledRowUsesTheColumnOnScreen() = removeRow(200f, 5)

    @Test fun scrollingBetweenRevisionsChangesTheColumn() = removeRow(160f, 5, local = true)

    @Test fun aNestedCellKeepsTheOuterColumn() = removeRow(0f, 6, nested = true)

    @Test fun gridStopsAtTheRowEdgeAndKeepsTheColumn() {
        grid()
        scene.nodes.getValue(4).flags = FLAG_PRESSABLE or FLAG_AX_SELECTED
        update()
        assertEquals(4, move(View.FOCUS_FORWARD))
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        press(KEYCODE_DPAD_DOWN)
        assertEquals(6, focused())
        press(KEYCODE_MOVE_HOME)
        assertEquals(5, focused())
        assertEquals(LAST, move(View.FOCUS_FORWARD))
        assertEquals(4, move(View.FOCUS_BACKWARD))
    }

    private fun grid(nested: Boolean = false) {
        toolbar()
        scene.nodes.getValue(11).apply {
            role = 35
            children = intArrayOf(12, 13)
        }
        for (row in 12..13) {
            val first = 3 + (row - 12) * 2
            node(row).apply {
                role = 61
                parentId = 11
                children = intArrayOf(first, first + 1)
                y = (row - 12) * 40f
            }
            for (i in 0..1) scene.nodes.getValue(first + i).apply {
                role = 36
                parentId = row
                width = 200f
                x = i * width
                y = 0f
            }
        }
        if (nested) {
            scene.nodes.getValue(12).children = intArrayOf(3, 14)
            scene.nodes.getValue(3).width = 100f
            node(14).apply {
                role = 36
                parentId = 12
                children = intArrayOf(4)
                x = 100f
                y = 0f
                width = 300f
            }
            scene.nodes.getValue(4).apply {
                parentId = 14
                x = 0f
                width = 80f
            }
        }
    }

    private fun removeRow(scroll: Float, expected: Int, local: Boolean = false, nested: Boolean = false) {
        grid(nested)
        update()
        move(View.FOCUS_FORWARD)
        press(KEYCODE_DPAD_RIGHT)
        assertEquals(4, focused())
        if (scroll != 0f) {
            scene.nodes.getValue(12).apply {
                kind = KIND_SCROLL
                flags = FLAG_SCROLLS
                width = 400f - scroll
                contentWidth = 400f
            }
            if (local) {
                update()
                assertEquals("Before scrolling", 4, focused())
            }
            val row = scene.nodes.getValue(12)
            row.scrollX = scroll
            if (local) canvas.scrolledLocally(row) else update()
        }
        scene.nodes.getValue(11).children = intArrayOf(13)
        for (id in listOf(12, 3, 4, 14)) scene.nodes.remove(id)
        update()
        assertEquals(expected, focused())
    }
}

/** The engine's replies for the layouts above. Check what the host sends it. */
@Implements(value = FocusNative::class, isInAndroidSdk = false)
class GroupOrder {
    companion object {
        @JvmStatic @Implementation fun order(cells: ByteArray, focused: Int, key: Int, options: Int): IntArray {
            if (key != 0) {
                val last = cells.size / 16 - 1
                if (options == 2 && focused == 1 && key == KEYCODE_DPAD_RIGHT) return intArrayOf()
                return when (key) {
                    KEYCODE_DPAD_DOWN -> when (options) {
                        1 -> intArrayOf(1)
                        2 -> intArrayOf(3)
                        else -> error("Unexpected axis $options")
                    }
                    KEYCODE_MOVE_HOME -> intArrayOf(if (options == 2) 2 else 0)
                    KEYCODE_MOVE_END -> {
                        if (options and 2 != 0) assertEquals(6, options)
                        intArrayOf(last)
                    }
                    KEYCODE_DPAD_RIGHT -> intArrayOf(if (options and 8 != 0) focused - 1 else focused + 1)
                    KEYCODE_DPAD_LEFT -> intArrayOf(if (focused == 0) last else focused - 1)
                    else -> error("Unexpected key $key")
                }
            }
            val data = ByteBuffer.wrap(cells)
            if (data.getInt(0) == 12) {
                assertEquals(1, focused)
                assertEquals(13, data.getInt(48))
                assertEquals(200f, data.getFloat(56), 0f)
                val center = (data.getFloat(24) + data.getFloat(28)) / 2f
                return if (center <= 200f) intArrayOf(0, 2, 3) else intArrayOf(0, 3, 2)
            }
            return when (cells.size / 16 to focused) {
                4 to 0 -> intArrayOf(1, 2, 3)
                4 to 3 -> intArrayOf(2, 1, 0)
                4 to 2 -> intArrayOf(3, 1, 0)
                2 to 0 -> intArrayOf(1)
                3 to 1 -> intArrayOf(2, 0)
                3 to 2 -> intArrayOf(1, 0)
                4 to 1 -> intArrayOf(2, 3, 0)
                else -> error("Unexpected focus at $focused in ${cells.size / 16} controls")
            }
        }
    }
}

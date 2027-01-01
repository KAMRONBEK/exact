package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.KeyEvent.*
import android.view.View
import exact.android.images.ImageStore
import java.io.File
import org.json.JSONArray
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

private const val WIDTH = 400
private const val HEIGHT = 1600

/** The listboxes and trees of the Linux and Windows windows, in an engine session behind the canvas. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], manifest = Config.NONE, qualifiers = "w400dp-h1600dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ChoiceKeysTest {
    companion object {
        @BeforeClass @JvmStatic fun loadEngine() = System.load(requireNotNull(System.getenv("EXACT_ANDROID_JNI")))
    }

    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val measurer = TextMeasurer(1f)
    private val session = Native.createWithKept(
        File(System.getProperty("exact.choices.plan")!!).readBytes(), null,
        WIDTH.toFloat(), HEIGHT.toFloat(), 16f, 0f, 0f, 0f, 0f, 0, measurer,
    )
    private var choice = ""
    private val canvas: ExactCanvasView = ExactCanvasView(
        activity, scene, measurer, images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        // The activity runs a press on another thread and shows its page later.
        { revision, id, generation ->
            Handler(Looper.getMainLooper()).post {
                assertTrue(Native.press(session, revision, id, generation, SystemClock.uptimeMillis()))
                show()
            }
        }, { _, _ -> }, { _, node, _, kind, key ->
            if (kind == KEY) hear(node, key)
            if (key.startsWith("choice ")) choice = key
        }, {},
    )
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas, onDispatchText = { _, _, _, _, _, _ -> },
        onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    )
    /** Whether the page's `keydown` listener keeps a key from the list. */
    private var keeps: (String) -> Boolean = { false }
    private val image = Bitmap.createBitmap(WIDTH, HEIGHT, Bitmap.Config.ARGB_8888)

    init {
        page.addView(canvas)
        activity.setContentView(page)
        controller.windowFocusChanged(true)
        show()
        assertTrue(canvas.requestFocusFromTouch())
    }

    @After fun finish() {
        Native.destroy(session)
        images.shutdown()
        controller.pause().stop().destroy()
    }

    private fun show() {
        while (true) {
            scene.applyDelta(Native.takeDelta(session) ?: break)
            assertTrue(Native.acknowledgeDelta(session, Native.inFlightSeq(session), scene.revision, scene.generation))
        }
        fields.sync(darkMode = false)
        fun exactly(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)
        page.measure(exactly(WIDTH), exactly(HEIGHT))
        page.layout(0, 0, WIDTH, HEIGHT)
        canvas.onSceneUpdated()
        canvas.draw(Canvas(image))
    }

    /** The activity runs the listener on another thread and the default action later. */
    private fun hear(node: Int, key: String) {
        val after = keyDefault(node, key, keeps(key.substringBefore('\n')), canvas.groupDefault()) ?: return
        Handler(Looper.getMainLooper()).post { canvas.keys.after() }
    }

    private fun listenAroundTheGroups() {
        scene.nodes.getValue(scene.roots.single()).run { flags = flags or FLAG_FIELD_POLICY }
    }

    private fun nameOf(node: SceneNode) =
        node.label.ifEmpty { StringBuilder().also { scene.descendantText(node, it, name = true) }.toString() }

    private fun focused(): String {
        val id = when (val view = page.findFocus()) {
            is ExactFieldHost.ExactEditText -> view.binding?.id
            canvas -> canvas.stops.current()?.tag as Int?
            else -> view?.tag as Int?
        }
        return scene.nodes[id ?: return "nothing"]?.let(::nameOf).orEmpty()
    }

    private fun shows(text: String): Boolean {
        fun within(id: Int): Boolean = scene.nodes.getValue(id).let { node ->
            !node.isCovered && (nameOf(node) == text || node.children.any(::within))
        }
        return scene.roots.any(::within)
    }

    private fun press(name: String) {
        if (name.endsWith("Tab")) {
            val direction = if (name == "Tab") View.FOCUS_FORWARD else View.FOCUS_BACKWARD
            assertTrue(page.findFocus().focusSearch(direction).requestFocus(direction))
        } else {
            val code = when (name) {
                "ArrowUp" -> KEYCODE_DPAD_UP
                "ArrowDown" -> KEYCODE_DPAD_DOWN
                "ArrowLeft" -> KEYCODE_DPAD_LEFT
                "ArrowRight" -> KEYCODE_DPAD_RIGHT
                "Home" -> KEYCODE_MOVE_HOME
                "End" -> KEYCODE_MOVE_END
                "Enter" -> KEYCODE_ENTER
                " " -> KEYCODE_SPACE
                else -> KEYCODE_A + (name.single() - 'a')
            }
            key(code)
        }
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun key(code: Int, repeats: Int = 0, meta: Int = 0) {
        val now = SystemClock.uptimeMillis()
        fun send(action: Int, repeat: Int) {
            page.dispatchKeyEvent(KeyEvent(now, now, action, code, repeat, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0))
            shadowOf(Looper.getMainLooper()).idle()
        }
        for (repeat in 0..repeats) send(ACTION_DOWN, repeat)
        send(ACTION_UP, 0)
    }

    private fun tabTo(name: String) {
        repeat(40) { if (focused() != name) press("Tab") }
        assertEquals(name, focused())
    }

    @Test fun typingFollowsOnlyTheChoiceThatTheKeyFound() {
        fun node(id: Int, parent: Int, role: Int) = SceneNode(id).also {
            it.parentId = parent
            it.role = role
            scene.nodes[id] = it
        }
        val list = node(9000, 0, ROLE_LISTBOX)
        list.flags = FLAG_SCROLLS
        val row = node(9001, list.id, ROLE_LISTITEM)
        val first = node(9002, row.id, ROLE_OPTION)
        val last = node(9004, node(9003, list.id, ROLE_LISTITEM).id, ROLE_OPTION)
        val stops = listOf(first.id, last.id)
        val page = ChoiceKey("PageDown", false, true)
        assertTrue(!scene.choiceTakes(list, stops, first, page))
        list.flags = list.flags or FLAG_FIELD_READONLY
        assertTrue(scene.choiceTakes(list, stops, first, page))
        fun type(item: SceneNode, letter: String, prefix: String) {
            val key = ChoiceKey(letter, true, true)
            assertTrue(canvas.stops.choiceMove(canvas, list, stops, item, key, 1L) { error("local move") })
            assertEquals("choice type $prefix", choice)
        }
        type(first, "z", "z")
        canvas.followChoice(last.id)
        type(last, "e", "ze")
        type(first, "b", "b")
    }

    @Test fun keysMoveInListboxesAndTrees() {
        val steps = JSONArray(File(System.getProperty("exact.choices.steps")!!).readText())
        tabTo("Before")
        for (at in 0 until steps.length()) {
            val step = steps.getJSONArray(at)
            val keys = step.getString(0)
            when {
                keys.startsWith("@") -> tabTo(keys.drop(1))
                keys == " " -> press(keys)
                else -> keys.split(' ').forEach(::press)
            }
            // Android keeps the stop of a button whose `tabindex` is negative.
            if (focused() == "Own") press("Tab")
            assertEquals("$at: $step", step.getString(1), focused())
            step.optString(2).takeIf { it.isNotEmpty() }?.let { assertTrue("$at: $step", shows(it)) }
            step.optString(3).takeIf { it.isNotEmpty() }?.let { assertTrue("$at: $step", !shows(it)) }
        }
    }

    @Test fun aHeldArrowOpensABranchOnce() {
        tabTo("Folder")
        key(KEYCODE_DPAD_RIGHT, repeats = 1)
        assertTrue(shows("Notes"))
        assertEquals("The repeat goes into the open branch.", "Notes", focused())
        key(KEYCODE_DPAD_LEFT)
        assertEquals("Folder", focused())
        key(KEYCODE_DPAD_LEFT, repeats = 2)
        assertTrue(!shows("Notes"))
        assertEquals("Folder", focused())
    }

    @Test fun aCapitalTypesAndChordsDoNot() {
        tabTo("Code")
        key(KEYCODE_B, meta = META_CTRL_ON)
        key(KEYCODE_B, meta = META_ALT_ON)
        key(KEYCODE_MOVE_HOME, meta = META_SHIFT_ON)
        assertEquals("Code", focused())
        key(KEYCODE_B, meta = META_SHIFT_ON)
        assertEquals("Bold", focused())
    }

    @Test fun aKeyThatTheAppKeepsChangesNothing() {
        tabTo("Code")
        listenAroundTheGroups()
        keeps = { it == "z" || it == "ArrowDown" }
        press("z")
        press("b")
        assertEquals("The kept letter starts no label.", "Bold", focused())
        press("Home")
        press("c")
        assertEquals("Code", focused())
        press("ArrowDown")
        assertEquals("Code", focused())
        press("o")
        press("l")
        assertEquals("The kept arrow ends no label.", "Color", focused())
        keeps = { it == " " }
        press(" ")
        assertTrue(!shows("Picked Color"))
        keeps = { false }
        press(" ")
        assertTrue(shows("Picked Color"))
        tabTo("Folder")
        listenAroundTheGroups()
        key(KEYCODE_DPAD_RIGHT, repeats = 1)
        assertEquals("Notes", focused())
    }
}

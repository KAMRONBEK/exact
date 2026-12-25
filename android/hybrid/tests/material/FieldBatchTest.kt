package exact.android

import android.app.Activity
import android.os.SystemClock
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import exact.android.images.ImageStore
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** On Enter a keyboard writes the last word again in one batch, and then sends the key itself. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class FieldBatchTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val sent = ArrayList<String>()
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas,
        onDispatchText = { id, _, _, value, _, _ -> sent += "$id=$value" },
        onDispatchEnd = { id, _, _, end, _, _ -> sent += "$id submits ${end.value.takeIf { _ -> end.edit }}" }, onDispatchFocus = { _, _, _, _ -> },
    )

    private fun field(id: Int, what: Int = 0) {
        scene.nodes[id] = SceneNode(id).apply {
            parentId = 1
            kind = KIND_FIELD
            flags = what
            y = id * 40f
            width = 200f
            height = 40f
        }
        scene.editableIds.add(id)
    }

    private fun edit(id: Int) = fields.bindings.getValue(id).view

    private fun mount(first: Int, second: Int = 0) {
        val box = SceneNode(1)
        box.kind = KIND_BOX
        box.width = 200f
        box.height = 400f
        scene.nodes[1] = box
        scene.roots = intArrayOf(1)
        field(2, first)
        field(3, second)
        field(4)
        box.children = intArrayOf(2, 3, 4)
        page.addView(canvas)
        activity.setContentView(page)
        controller.windowFocusChanged(true)
        fields.sync(darkMode = false)
        // Android looks for the next field by its place on the screen.
        val size = View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY)
        page.measure(size, size)
        page.layout(0, 0, 400, 400)
        assertTrue(edit(2).requestFocus())
    }

    private fun enter(id: Int, action: Int, pressed: Long, repeat: Int = 0) = edit(id).dispatchKeyEvent(
        KeyEvent(pressed, SystemClock.uptimeMillis(), action, KeyEvent.KEYCODE_ENTER, repeat),
    )

    private fun press(id: Int, pressed: Long, repeat: Int = 0) = enter(id, KeyEvent.ACTION_DOWN, pressed, repeat)

    private fun release(id: Int, pressed: Long) = enter(id, KeyEvent.ACTION_UP, pressed)

    @After fun close() {
        images.shutdown()
        controller.pause().stop().destroy()
    }

    @Test fun aBatchThatLosesTheFocusIsUndone() = cutBatch(0)

    @Test fun aTextareaUndoesItToo() = cutBatch(FLAG_FIELD_MULTILINE)

    private fun cutBatch(what: Int) {
        mount(what)
        val keyboard = edit(2).onCreateInputConnection(EditorInfo())!!
        keyboard.commitText("bella", 1)
        assertEquals(listOf("2=bella"), sent)
        keyboard.beginBatchEdit()
        keyboard.deleteSurroundingText(5, 0)
        assertTrue(edit(3).requestFocus())
        keyboard.commitText("Bella", 1)
        keyboard.endBatchEdit()
        keyboard.closeConnection()
        assertEquals("bella", edit(2).text.toString())
        assertEquals("Only whole edits leave the field", listOf("2=bella"), sent)
    }

    @Test fun aReleaseOfEnterLeavesTheFocusToSubmit() {
        mount(FLAG_FIELD_SUBMIT)
        val pressed = SystemClock.uptimeMillis()
        press(2, pressed)
        release(2, pressed)
        assertTrue("The release moved the focus before the submit", edit(2).isFocused)
        assertTrue(edit(3).requestFocus())
        press(3, pressed, repeat = 1)
        release(3, pressed)
        assertTrue("A press in another field moved the focus on", edit(3).isFocused)
        press(3, pressed + 1)
        release(3, pressed + 1)
        assertTrue("Enter goes on from a field without a submit", edit(4).isFocused)
    }

    @Test fun aReleaseBeforeItsPressMovesTheFocusOnceAndSubmitsNothing() {
        mount(0, FLAG_FIELD_SUBMIT)
        val keyboard = edit(2).onCreateInputConnection(EditorInfo())!!
        keyboard.commitText("bella", 1)
        val pressed = SystemClock.uptimeMillis()
        keyboard.beginBatchEdit()
        release(2, pressed)
        keyboard.setComposingRegion(0, 5)
        keyboard.commitText("Bella", 1)
        keyboard.endBatchEdit()
        // The keyboard passes the press on to the field that has the focus.
        press(listOf(2, 3, 4).first { edit(it).isFocused }, pressed)
        assertEquals("One Enter submitted the next field too", listOf("2=bella", "2=Bella"), sent)
        assertTrue("The press did not move the focus", edit(3).isFocused)
        press(3, pressed + 1)
        assertEquals("3 submits null", sent.last())
    }

    @Test fun aKeyboardThatSendsItsOwnEnterMovesTheFocusOnce() {
        mount(0, FLAG_FIELD_SUBMIT)
        val pressed = SystemClock.uptimeMillis()
        release(2, pressed)
        press(2, pressed + 1)
        release(2, pressed + 1)
        assertTrue(edit(3).isFocused)
        release(3, pressed)
        assertTrue(edit(3).isFocused)
        assertEquals(emptyList<String>(), sent)
    }
}

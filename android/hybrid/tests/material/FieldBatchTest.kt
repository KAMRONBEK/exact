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
        onDispatchSubmit = { id, _, _, flush, _, _ -> sent += "$id submits $flush" }, onDispatchFocus = { _, _, _, _ -> },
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

    private fun mount(first: Int) {
        val box = SceneNode(1)
        box.kind = KIND_BOX
        box.width = 200f
        box.height = 400f
        scene.nodes[1] = box
        scene.roots = intArrayOf(1)
        field(2, first)
        field(3)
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

    private fun release(id: Int, pressed: Long) = edit(id).dispatchKeyEvent(
        KeyEvent(pressed, SystemClock.uptimeMillis(), KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER, 0),
    )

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
        SystemClock.setCurrentTimeMillis(pressed + 10)
        release(2, SystemClock.uptimeMillis())
        assertTrue("The release moved the focus before the submit", edit(2).isFocused)
        SystemClock.setCurrentTimeMillis(pressed + 20)
        assertTrue(edit(3).requestFocus())
        release(3, pressed)
        assertTrue("A press in another field moved the focus on", edit(3).isFocused)
        release(3, SystemClock.uptimeMillis())
        assertTrue("Enter goes on from a field without a submit", edit(4).isFocused)
    }
}

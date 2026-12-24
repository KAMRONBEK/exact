package exact.android

import android.app.Activity
import android.view.MotionEvent
import exact.android.images.ImageStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** `opacity` fades a field and what it holds. The field keeps the keyboard, as in CSS. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class FieldOpacityTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas, onDispatchText = { _, _, _, _, _, _ -> },
        onDispatchSubmit = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    )

    private fun node(id: Int, parent: Int, what: Int) = SceneNode(id).apply {
        parentId = parent
        kind = what
        width = 200f
        height = 40f
        scene.nodes[id] = this
    }

    @Test fun aFieldThatOpacityHidesKeepsTheKeyboard() {
        val box = node(1, 0, KIND_BOX)
        val name = node(2, box.id, KIND_FIELD)
        box.children = intArrayOf(name.id)
        scene.roots = intArrayOf(box.id)
        scene.editableIds.add(name.id)
        page.addView(canvas)
        activity.setContentView(page)
        controller.windowFocusChanged(true)
        fun sync() = fields.sync(darkMode = false).let { fields.bindings.getValue(name.id) }

        name.opacity = 0f
        val binding = sync()
        assertEquals(0f, binding.view.alpha, 0f)
        assertTrue(binding.view.requestFocus())
        val tap = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 20f, 20f, 0)
        assertFalse("A tap reaches a field nobody can see", binding.acceptDown(tap))

        // The boxes around a field fade it too.
        name.opacity = 0.5f
        box.opacity = 0.5f
        assertSame(binding, sync())
        assertEquals(0.25f, binding.view.alpha, 0f)
        assertTrue(binding.view.isFocused)
        assertTrue(binding.acceptDown(tap))

        box.opacity = 0f
        assertEquals(0f, sync().view.alpha, 0f)
        assertTrue(binding.view.isFocused)
        images.shutdown()
        controller.pause().stop().destroy()
    }
}

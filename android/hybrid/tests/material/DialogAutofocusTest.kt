package exact.android

import android.os.Looper
import android.view.View
import android.view.inputmethod.InputMethodManager
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowViewRootImpl
import org.robolectric.util.ReflectionHelpers

/** The fields of a dialog mount with the page. Their `autofocus` counts when the dialog opens. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class DialogAutofocusTest {
    private val activity = Robolectric.buildActivity(ExactActivity::class.java).get()
    private var keyboard = false
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val measurer = TextMeasurer(1f)
    private val vectors = ExactVectorRenderer(activity.assets)
    private val theme = ExactThemeState()
    private val page = ExactCanvasView(
        activity, scene, measurer, images, vectors, theme,
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val dialogs = ExactDialogHost(
        activity, scene, measurer, images, vectors, theme, OwnerGate("DialogAutofocusTest"),
        handleProvider = { 0L }, nowMsProvider = { 0L }, onDrainOwner = {}, onPress = { _, _, _ -> },
        onScrollReport = { _, _, _ -> }, onGestureCommit = { _, _, _, _, _, _ -> },
        onCreateSheetFieldHost = { root, canvas, active ->
            ExactFieldHost(
                activity, activity.packageName, root, scene, canvas, isSurfaceActive = active,
                onDispatchText = { _, _, _, _, _, _ -> }, onDispatchEnd = { _, _, _, _, _, _ -> },
                onDispatchFocus = { _, _, _, _ -> },
            )
        },
        onSheetLocalScroll = {}, hostCanvas = { page },
    )

    private fun node(id: Int, parent: Int, what: Int, dialog: Boolean = false, autofocus: Boolean = false) {
        scene.nodes[id] = SceneNode(id).apply {
            parentId = parent
            kind = what
            generation = 1
            if (dialog) flags = FLAG_DIALOG_ROOT
            if (autofocus) scrollFlags = 16
            y = (id % 10) * 40f
            width = 200f
            height = if (dialog) 200f else 40f
        }
        if (what == KIND_FIELD) scene.editableIds.add(id)
    }

    init {
        node(10, 0, KIND_BOX, dialog = true)
        node(11, 10, KIND_FIELD)
        node(12, 10, KIND_FIELD, autofocus = true)
        node(13, 10, KIND_FIELD, autofocus = true)
        scene.nodes.getValue(10).children = intArrayOf(11, 12, 13)
        dialogs.onActivityActiveChanged(true)
        shadowOf(activity.getSystemService(InputMethodManager::class.java))
            .setSoftInputVisibilityHandler { keyboard = it }
    }

    private fun show(kind: Int, open: Int, dark: Boolean = false) {
        val tail = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
        tail.putInt(ExactDialogHost.DIALOG_TAIL_MAGIC).putInt(1).putInt(10).putInt(1)
        tail.put(kind.toByte()).put(1).put(2).put(open.toByte()).put(GRABBER_AUTO.toByte()).putInt(0)
        repeat(3) { tail.putInt(0) }
        tail.putInt(0)
        if (open != 0) tail.putInt(1).putInt(10) else tail.putInt(0)
        tail.flip()
        dialogs.applyTail(tail)
        dialogs.sync(dark, commands = null)
        shadowOf(Looper.getMainLooper()).idle()
        val window = dialogs.topWindow()?.decorView ?: return
        val root = ReflectionHelpers.callInstanceMethod<Any>(View::class.java, window, "getViewRootImpl")
        Shadow.extract<ShadowViewRootImpl>(root).callWindowFocusChanged(true)
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun focused() = dialogs.topFields()?.focusedField()?.nodeId

    @After fun close() {
        show(1, open = 0)
        images.shutdown()
    }

    @Test fun aSheetStartsInItsFirstAutofocusFieldEachTime() = opens(1)

    @Test fun aPopoverDoesToo() = opens(1, open = 2)

    @Test fun anAlertDoesToo() = opens(0)

    private fun opens(kind: Int, open: Int = 1) {
        repeat(2) {
            keyboard = false
            show(kind, open)
            assertEquals(12, focused())
            assertTrue("no keyboard", keyboard)
            // An update of the open dialog leaves the focus where the person put it.
            dialogs.topFields()!!.bindings.getValue(11).view.requestFocus()
            show(kind, open)
            assertEquals(11, focused())
            show(kind, open = 0)
        }
    }

    @Test fun anAlertThatTheThemeBuildsAgainKeepsItsFocus() {
        show(0, open = 1)
        val first = dialogs.topFields()!!
        first.bindings.getValue(13).view.requestFocus()
        show(0, open = 1, dark = true)
        assertNotSame(first, dialogs.topFields())
        assertEquals(13, focused())
    }

    @Test fun aFieldThatTakesNoTextIsPassedBy() {
        for (what in listOf(FLAG_DISABLED, FLAG_FIELD_READONLY)) {
            scene.nodes.getValue(12).flags = what
            show(1, open = 1)
            assertEquals(13, focused())
            show(1, open = 0)
        }
    }
}

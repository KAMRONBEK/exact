package exact.android

import android.app.Activity
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.widget.FrameLayout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A field with an `input` and a `change` handler reports each edit, and one change when the person is done. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class FieldChangeTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val page = FrameLayout(activity)
    private val sent = mutableListOf<String>()
    private val field = SceneNode(1).apply {
        kind = KIND_FIELD
        width = 200f
        height = 40f
    }
    private val scene = SceneState().apply {
        roots = intArrayOf(field.id)
        nodes[field.id] = field
        editableIds.add(field.id)
    }
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, null,
        onDispatchText = { _, _, gen, text, _, settled ->
            sent.add("edit $text")
            settled(gen, true, false)
        },
        onDispatchEnd = { _, _, gen, end, _, settled ->
            sent.add(
                listOfNotNull(
                    "edit".takeIf { end.edit }, "change".takeIf { end.change }, "submit".takeIf { end.submit }, end.value,
                ).joinToString(" "),
            )
            settled(gen, true, false)
        },
        onDispatchFocus = { _, _, _, _ -> },
    )

    private fun sync(vararg readers: Int) = with(field) {
        flags = readers.fold(FLAG_EDITABLE or FLAG_FIELD_POLICY) { all, reader -> all or reader }
        if (page.parent == null) {
            activity.setContentView(page)
            controller.windowFocusChanged(true)
        }
        fields.sync(darkMode = false)
        fields.bindings.getValue(id)
    }

    private fun expect(vararg messages: String) {
        assertEquals(messages.toList(), sent)
        sent.clear()
    }

    @Test fun leavingTheFieldSendsOneChangeForWhatWasTyped() {
        val edit = sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE).view
        assertTrue(edit.requestFocus())
        edit.append("a")
        edit.append("b")
        edit.clearFocus()
        expect("edit a", "edit ab", "change ab")

        assertTrue(edit.requestFocus())
        edit.clearFocus()
        expect()

        // The text is what the last change reported.
        assertTrue(edit.requestFocus())
        edit.append("c")
        edit.text!!.delete(2, 3)
        edit.clearFocus()
        expect("edit abc", "edit ab")
    }

    @Test fun returnSendsTheChangeBeforeTheSubmit() {
        val edit = sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE).view
        assertTrue(edit.requestFocus())
        edit.append("a")
        edit.onEditorAction(EditorInfo.IME_ACTION_DONE)
        edit.clearFocus()
        expect("edit a", "change a")

        sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE, FLAG_FIELD_SUBMIT)
        assertTrue(edit.requestFocus())
        // The keyboard still marks the word when the person presses its action.
        val keyboard = edit.onCreateInputConnection(EditorInfo())!!
        keyboard.setComposingText("bc", 1)
        assertTrue(BaseInputConnection.getComposingSpanStart(edit.text) >= 0)
        edit.onEditorAction(EditorInfo.IME_ACTION_DONE)
        edit.onEditorAction(EditorInfo.IME_ACTION_DONE)
        edit.clearFocus()
        expect("edit change submit abc", "submit abc")
    }

    @Test fun returnInsideABatchLeavesTheChangeToTheBlur() {
        val edit = sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE).view
        assertTrue(edit.requestFocus())
        val keyboard = edit.onCreateInputConnection(EditorInfo())!!
        keyboard.commitText("bella", 1)
        // The keyboard writes the word again around the key.
        keyboard.beginBatchEdit()
        keyboard.deleteSurroundingText(5, 0)
        edit.onEditorAction(EditorInfo.IME_ACTION_NEXT)
        keyboard.commitText("Bella", 1)
        keyboard.endBatchEdit()
        edit.clearFocus()
        expect("edit bella", "edit Bella", "change Bella")
    }

    @Test fun textThatTheAppReplacesIsNotAChange() {
        val edit = sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE).view
        assertTrue(edit.requestFocus())
        edit.append("a")
        field.text = "A"
        sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE)
        edit.clearFocus()
        expect("edit a")
        assertEquals("A", edit.text.toString())

        // The app echoes what was typed.
        assertTrue(edit.requestFocus())
        edit.append("b")
        field.text = "Ab"
        sync(FLAG_FIELD_INPUT, FLAG_FIELD_CHANGE)
        edit.clearFocus()
        expect("edit Ab", "change Ab")
    }

    @Test fun aFieldThatReadsOnlyChangesHearsReturnToo() {
        val edit = sync(FLAG_FIELD_CHANGE).view
        assertTrue(edit.requestFocus())
        edit.append("a")
        edit.onEditorAction(EditorInfo.IME_ACTION_DONE)
        edit.append("b")
        edit.clearFocus()
        expect("edit a", "edit ab")
    }
}

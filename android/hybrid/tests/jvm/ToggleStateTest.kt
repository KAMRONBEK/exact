package exact.android

import android.content.Context
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.widget.FrameLayout

/** A screen reader reads the platform's word for the state, and learns of a new one from the event's type. */
internal fun testToggleState() = SdkLevel.at(30) {
    val context = Context()
    context.getAccessibilityManagerForTest().setEnabledForTest(true)
    val view = ExactCanvasView(context).apply { setSizeForTest(200, 200) }
    val events = mutableListOf<AccessibilityEvent>()
    object : FrameLayout(context) {
        override fun onRequestSendAccessibilityEvent(child: View, event: AccessibilityEvent) = events.add(event)
    }.addView(view)
    val scene = SceneState().apply { roots = intArrayOf(1) }
    NativeViewHostTest.addNode(scene, 1, w = 200f, h = 200f, children = intArrayOf(2, 3))
    val box = NativeViewHostTest.addNode(scene, 2, 1, KIND_CHECKBOX, w = 18f, h = 18f, flags = FLAG_PRESSABLE)
    NativeViewHostTest.addNode(scene, 3, 1, KIND_SWITCH, y = 50f, w = 52f, h = 32f, flags = FLAG_PRESSABLE or FLAG_AX_CHECKED)
    val ax = CanvasAccessibility(view, scene, GestureController(), { _, _, _ -> }, { _, _ -> })
    fun words() = listOf(1, 2, 3).map { ax.createAccessibilityNodeInfo(it)?.stateDescription }
    check(words() == listOf(null, "not checked", "ON")) { "the words for the state: ${words()}" }

    ax.onSceneUpdated()
    events.clear()
    box.flags = box.flags or FLAG_AX_CHECKED
    scene.revision++
    SceneState::class.java.getDeclaredField("_axStateChanged").apply { isAccessible = true }
        .set(scene, hashMapOf(1 to AX_CHANGE_CHECKED, 2 to AX_CHANGE_CHECKED))
    ax.onSceneUpdated()
    val told = events.filter { it.contentChangeTypes and AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION != 0 }
    check(told.map { it.sourceVirtualIdForTest } == listOf(2)) { "the new state: ${told.size}" }
    check(words()[1] == "checked") { "the word for the new state" }
}

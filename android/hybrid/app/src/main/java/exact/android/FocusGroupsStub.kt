@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.view.KeyEvent
import android.view.View

internal fun ExactCanvasView.groupStops(views: ArrayList<View>, order: List<Int>) {}
internal fun ExactCanvasView.groupKey(event: KeyEvent) = false

internal const val FOCUS_GROUPS = false
internal typealias FocusGroups = Any
internal fun ExactCanvasView.recoverGroup() {}
internal fun ExactCanvasView.rememberGroup(id: Int) {}
internal fun ExactCanvasView.focusGroupButton(id: Int, choice: Boolean = false) = false
internal fun ExactCanvasView.revealGroupEntry(node: SceneNode) {}
internal fun ExactCanvasView.requestedButton() = 0
internal fun ExactCanvasView.groupScrolled(node: SceneNode) {}
internal fun ExactCanvasView.groupDefault(): (() -> Unit)? = null

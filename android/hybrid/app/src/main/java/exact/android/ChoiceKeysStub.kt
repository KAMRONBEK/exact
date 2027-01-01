@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.view.KeyEvent

internal const val CHOICE_KEYS = false
internal typealias ChoiceKeys = Any

internal inline val SceneNode.isChoiceGroup get() = false
internal inline val SceneNode.leavesKeysToApp get() = false
internal inline val SceneNode.choiceItem get() = 0
internal typealias ChoiceKey = Unit
internal fun ChoiceKeys.endLabel() {}
internal fun ExactCanvasView.followChoice(id: Int) {}
internal fun choiceKey(event: KeyEvent): ChoiceKey? = null
internal fun SceneState.choiceTakes(group: SceneNode, stops: List<Int>, focused: SceneNode, key: ChoiceKey) = false
internal fun ChoiceKeys.choiceMove(
    canvas: ExactCanvasView, group: SceneNode, stops: List<Int>, focused: SceneNode, key: ChoiceKey, now: Long,
    focus: (Int) -> Boolean,
) = false

@file:Suppress("UNUSED_PARAMETER")
package exact.android

import java.nio.ByteBuffer

// PRESS_FEEDBACK guards each call.
internal const val PRESS_FEEDBACK = false
typealias PressHost = HitSlopHost
internal typealias PressFeedback = Unit

internal fun SceneState.removePress(node: SceneNode) {}
internal fun SceneState.readPress(node: SceneNode, buf: ByteBuffer) {}

internal fun pressFeedback(view: ExactCanvasView, scene: SceneState, moved: () -> Unit) = Unit
internal fun PressFeedback.press(node: SceneNode, hits: CanvasHitResult) = false
internal fun PressFeedback.release() {}
internal fun PressFeedback.cancel() {}
internal fun PressFeedback.clear() {}
internal fun PressFeedback.sceneUpdated() {}
internal fun PressFeedback.beginDraw() {}
internal fun PressFeedback.endDraw() {}
internal fun PressFeedback.repaints(node: SceneNode) = false
internal fun PressFeedback.visual(id: Int, base: GestureController.TransformState?) = base

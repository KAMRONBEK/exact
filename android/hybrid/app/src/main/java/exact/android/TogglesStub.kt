@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint

internal const val TOGGLES = false
internal typealias ToggleOwner = ProgressOwner
internal typealias ToggleHit = CanvasHitState

internal val SceneNode.isToggle get() = false
internal val SceneNode.isToggleLabel get() = false
internal fun CanvasHitResult.meet(node: SceneNode) {}

internal fun SceneNode.stateWords(context: Context): CharSequence? = null
internal fun SceneState.trackToggle(node: SceneNode) {}
internal fun SceneState.forgetToggle(node: SceneNode) {}
internal fun SceneState.turnToggles(nowMs: Long, animated: Boolean) = false
internal fun Canvas.drawToggle(scene: SceneState, node: SceneNode, w: Float, h: Float, paint: Paint) {}
internal fun CanvasHitResult.pressToggle(
    scene: SceneState,
    root: Int,
    x: Float,
    y: Float,
    transformFor: (Int) -> GestureController.TransformState?,
) {}
internal fun CanvasHitResult.rippleToggle(scene: SceneState, node: SceneNode, density: Float, corners: FloatArray) {}

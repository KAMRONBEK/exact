@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.view.MotionEvent

internal const val CANVAS_SCROLL = false

internal inline fun SceneState.dispatchWheel(
    view: ExactCanvasView, event: MotionEvent, density: Float, blocked: Boolean, nativeFirst: Boolean,
    move: (SceneNode, CanvasHitResult, Int, Float) -> Unit,
): Boolean = false

internal fun SceneState.holdForWheel(node: SceneNode, axis: Int, hit: CanvasHitResult) {}

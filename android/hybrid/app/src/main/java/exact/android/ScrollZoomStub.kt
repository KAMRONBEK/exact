@file:Suppress("UNUSED_PARAMETER", "NOTHING_TO_INLINE")
package exact.android

import android.graphics.Bitmap
import android.view.MotionEvent
import android.view.accessibility.AccessibilityNodeInfo
import java.nio.ByteBuffer
import kotlin.math.ceil

internal const val SCROLL_ZOOM = false
typealias ZoomNode = ScrollClipNode
typealias ScrollZoomHost = PullRefreshHost

internal inline val SceneNode.extentX: Float get() = contentWidth
internal inline val SceneNode.extentY: Float get() = contentHeight
internal inline val SceneNode.zooms: Boolean get() = false

internal fun ExactCanvasView.reportPan(node: SceneNode?) {}
internal fun SceneNode.rememberZoomOffset() {}
internal fun SceneNode.forgetZoom() {}
internal fun SceneState.readZoom(node: SceneNode, buf: ByteBuffer) {}
internal fun SceneState.placeZooms(canvas: ExactCanvasView) {}
internal fun SceneState.anyZoomed() = false
internal inline fun SceneState.zoomed(id: Int, base: GestureController.TransformState?) = base
internal fun SceneState.holdZoom(canvas: ExactCanvasView, hit: CanvasHitResult, event: MotionEvent) {}
internal fun SceneState.touchZoom(canvas: ExactCanvasView, event: MotionEvent) = false
internal fun SceneState.cancelZoomTouch(canvas: ExactCanvasView) {}
internal fun SceneState.offerZoom(info: AccessibilityNodeInfo, node: SceneNode) {}
internal fun SceneState.zoomByAction(canvas: ExactCanvasView, node: SceneNode, action: Int) = false
internal inline fun SceneState.pictureFor(node: SceneNode, w: Float, h: Float, fetch: (Int, Int) -> Bitmap?): Bitmap? =
    fetch(ceil(w).toInt(), ceil(h).toInt())

@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import java.nio.ByteBuffer

/** An app without `sharedElement` pays for no flight. */
internal const val SHARED_ELEMENTS = false
internal typealias SharedOwner = ElementActionOwner

internal val SceneState.shared get() = SharedElementsStub

internal object SharedElementsStub {
    var view: ExactCanvasView? = null
    val flying get() = false
    fun moves(scene: SceneState) = false
    fun read(scene: SceneState, node: SceneNode, buf: ByteBuffer) {}
    fun leave(scene: SceneState, ids: IntArray) {}
    fun commit(scene: SceneState, whole: Boolean) {}
    fun settle(scene: SceneState) {}
    fun prune(scene: SceneState) {}
    fun follow(canvas: ExactCanvasView, renewed: Boolean) {}
    fun flies(scene: SceneState, above: Int, beneath: Int) = false
    fun without(scene: SceneState, above: Int, beneath: Int, picture: () -> Unit) = picture()
    fun hides(node: SceneNode) = false
    fun forEachHidden(scene: SceneState, visit: (Int) -> Unit) {}
    fun opacity(id: Int) = 1f
    fun faded(id: Int, transform: GestureController.TransformState?) = transform
    fun drawPicture(canvas: Canvas, node: SceneNode, picture: Bitmap, w: Float, h: Float, density: Float) = false
    fun picture(node: SceneNode, ready: Bitmap?) = ready
    fun paint(scene: SceneState, canvas: Canvas, view: ExactCanvasView) {}
    fun clear() {}
}

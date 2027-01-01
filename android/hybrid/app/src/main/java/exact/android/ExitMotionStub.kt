@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.graphics.Canvas
import java.nio.ByteBuffer

/** In an app without `-exact-exit-animation`, a removed element goes at once. */
internal const val EXIT_MOTION = false
internal typealias ExitOwner = SharedOwner

internal val SceneState.exits get() = ExitMotionStub

internal object ExitMotionStub {
    var view: ExactCanvasView? = null
    var sheet: ((SceneNode) -> ExactCanvasView?)? = null
    val resuming get() = false
    val running get() = false
    val recording get() = false
    fun plays(id: Int) = false
    fun arrive(scene: SceneState, node: SceneNode, program: String?, buf: ByteBuffer) {}
    fun visual(id: Int): GestureController.TransformState? = null
    fun forEachReturning(visit: (Int) -> Unit) {}
    fun read(scene: SceneState, buf: ByteBuffer) {}
    fun commit(scene: SceneState, whole: Boolean) = false
    fun step(scene: SceneState, canvas: ExactCanvasView) = false
    fun paint(canvas: ExactCanvasView) {}
    fun records(node: SceneNode) = false
    fun drawField(fields: ExactFieldHost?, canvas: Canvas, node: SceneNode) {}
    fun holds(parent: Int) = false
    fun cuts(node: SceneNode) = false
    fun forEachParent(visit: (Int) -> Unit) {}
    fun draw(
        scene: SceneState, canvas: Canvas, parent: Int, primitives: CanvasPrimitives,
        dx: Float = 0f, dy: Float = 0f,
    ) {}
    fun drawOver(view: ExactCanvasView, canvas: Canvas) {}
    fun detach(canvas: ExactCanvasView) {}
    fun clear() {}
}

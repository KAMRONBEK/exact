package exact.android

import android.app.Activity
import android.view.KeyEvent
import android.view.MotionEvent
import android.widget.FrameLayout

/**
 * Zero-cost world host stub linked into apps without embedded worlds (P9).
 */
internal class ExactWorldHost {
    fun answerMotion(session: Long): Boolean = false

    companion object {
        const val POST_ACCEPTED: Int = 0
        const val POST_FULL: Int = 1
        const val POST_OVERSIZED: Int = 2
        const val POST_CLOSED: Int = 3
    }

    fun attach(
        activity: Activity,
        rootLayout: FrameLayout,
        canvasView: ExactCanvasView,
        onRecord: (String, String) -> Unit,
        onWake: () -> Unit = {},
    ) {}

    fun postMessage(target: String, text: String): Int = POST_ACCEPTED
    fun onStart() {}
    fun onStop() {}
    fun onPause() {}
    fun onResume() {}
    fun onDestroy() {}
    fun onWindowFocusChanged(hasFocus: Boolean) {}
    fun onTrimMemory(level: Int) {}
    fun dispatchKeyEvent(event: KeyEvent): Boolean = false
    fun dispatchGenericMotionEvent(event: MotionEvent): Boolean = false
}

internal class ExactWorldPostQueue {
    fun isNotEmpty() = false
    fun clearRetryScheduled() {}
    fun drainOnOwner(sessionHandle: Long, worldHost: ExactWorldHost, scheduleRetry: () -> Unit) {
        while (takeWorldPost(sessionHandle) != null) {
            // A shared page can send a post on a host without a world.
        }
    }
}

internal const val APP_SURFACES = false
internal const val SURFACE_KEYBOARD = false
internal fun SurfaceCanvas.blurSurface(id: Int) {}
internal typealias CanvasOwner = MotionOwner
internal fun SceneState.isSurface(node: SceneNode) = false
typealias SurfaceCanvas = KeyCanvas
internal fun SurfaceCanvas.cancelSurfaces() {}
internal fun SurfaceCanvas.recheckSurfaces() {}
internal fun SurfaceCanvas.hasSurface(node: SceneNode) = false
internal fun SurfaceCanvas.hasCanvas() = false
internal fun SurfaceCanvas.describeSurface(node: SceneNode, info: android.view.accessibility.AccessibilityNodeInfo) {}
internal fun SurfaceCanvas.hasSurfaceDescendant(id: Int) = false
internal fun SurfaceCanvas.drawSurface(node: SceneNode, canvas: android.graphics.Canvas, width: Float, height: Float, corners: android.graphics.Path?) {}

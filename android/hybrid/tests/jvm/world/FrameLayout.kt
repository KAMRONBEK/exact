package android.widget

import android.app.Activity
import android.view.SurfaceView
import android.view.ViewTreeObserver

class FrameLayout(val context: Activity) {
    val views = mutableListOf<SurfaceView>()
    val viewTreeObserver = ViewTreeObserver()
    fun post(block: () -> Unit) = block()
    fun removeView(view: SurfaceView) = views.remove(view)
}

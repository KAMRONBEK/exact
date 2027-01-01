package android.view

import dev.exact.shell.ExactWorldSurface

class KeyEvent
class MotionEvent(val actionMasked: Int = ACTION_DOWN) {
    companion object { const val ACTION_DOWN = 0 }
}
object View {
    const val VISIBLE = 0
    const val INVISIBLE = 4
}
class ViewTreeObserver {
    fun interface OnPreDrawListener { fun onPreDraw(): Boolean }
    val listeners = mutableSetOf<OnPreDrawListener>()
    fun addOnPreDrawListener(listener: OnPreDrawListener) = listeners.add(listener)
    fun removeOnPreDrawListener(listener: OnPreDrawListener) = listeners.remove(listener)
    fun draw() = listeners.single().onPreDraw()
}
class SurfaceView(val game: ExactWorldSurface) {
    class Params(var width: Int = -1, var height: Int = -1)
    var layouts = 0
    var layoutParams = Params()
        set(value) {
            field = value
            layouts++
        }
    var visibility = 0
    var x = 0f
    var y = 0f
    var z = 0f
    var clipBounds: android.graphics.Rect? = null
    fun requestApplyInsets() {}
}

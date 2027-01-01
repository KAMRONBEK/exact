@file:Suppress("UNUSED_PARAMETER")

package dev.exact.shell

import android.app.Activity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceView
import android.widget.FrameLayout

class ExactWorldSurface(activity: Activity, game: String, val canvas: String, val listener: Listener) {
    var request = ""
    var reply: ModelDownloads.ClipsReply? = null
    var full = false
    val events = mutableListOf<String>()
    var sensor: Boolean? = if (canvas == "world") false else null
    var refused = false
    fun accelerometerAvailable(): Boolean? = sensor

    interface Listener {
        fun onReady()
        fun onFailure(message: String)
        fun onRecord(json: String)
        fun onTouch(event: MotionEvent)
    }
    companion object {
        const val POST_ACCEPTED = 0
        const val POST_FULL = 1
        const val POST_OVERSIZED = 2
        const val POST_CLOSED = 3
    }
    fun failed() = refused
    fun attachTo(layout: FrameLayout, width: Int, height: Int): SurfaceView {
        check(width == 0 && height == 0)
        return SurfaceView(this).also { layout.views.add(it) }
    }
    fun postMessage(text: String): Int = if (full) POST_FULL else {
        events.add(text)
        POST_ACCEPTED
    }
    fun onStart() { events.add("Start") }
    fun onStop() { events.add("Stop") }
    fun onPause() { events.add("Pause") }
    fun onResume() { events.add("Resume") }
    fun onDestroy() { events.add("Destroy") }
    fun onWindowFocusChanged(focused: Boolean) {}
    fun onTrimMemory(level: Int) {}
    fun dispatchKeyEvent(event: KeyEvent) = events.add("key")
    fun dispatchGenericMotionEvent(event: MotionEvent) = events.add("motion")
}

class ModelDownloads(private val game: ExactWorldSurface) {
    companion object {
        const val CLOSED = "closed preview"
        const val NOT_READY = "not ready"
    }
    fun interface ClipsReply { fun finish(clips: String?, error: String?) }
    fun sendWithClips(place: String, url: java.net.URL?, reply: ClipsReply) {
        check(game.reply == null)
        game.request = "$place $url"
        game.reply = ClipsReply { clips, error ->
            game.reply = null
            reply.finish(clips, error)
        }
    }
    fun close() { game.reply?.finish(null, CLOSED) }
}

package android.media.session

import android.content.Context
import android.media.MediaMetadata

class MediaSession(context: Context, tag: String) {
    class Token(val session: MediaSession)
    abstract class Callback {
        abstract fun onPlay()
        abstract fun onPause()
        abstract fun onStop()
    }
    val sessionToken = Token(this)
    var isActive = false
    lateinit var commands: Callback
    var observer: MediaController.Callback? = null
    var state: PlaybackState? = null
    var info: MediaMetadata? = null
    var released = false
    fun setCallback(value: Callback) { commands = value }
    fun setPlaybackState(value: PlaybackState) {
        state = value
        observer?.onPlaybackStateChanged(value)
    }
    fun setMetadata(value: MediaMetadata) {
        info = value
        observer?.onMetadataChanged(value)
    }
    fun release() {
        released = true
        observer?.onSessionDestroyed()
    }
}

class MediaController(context: Context, val sessionToken: MediaSession.Token) {
    abstract class Callback {
        abstract fun onSessionDestroyed()
        abstract fun onPlaybackStateChanged(state: PlaybackState?)
        abstract fun onMetadataChanged(metadata: MediaMetadata?)
    }
    private val session = sessionToken.session
    val playbackState get() = session.state
    val metadata get() = session.info
    fun registerCallback(observer: Callback) { session.observer = observer }
    fun unregisterCallback(observer: Callback) { session.observer = null }
    val transportControls = Controls()
    inner class Controls {
        fun play() = session.commands.onPlay()
        fun pause() = session.commands.onPause()
        fun stop() = session.commands.onStop()
    }
}

class PlaybackState(val state: Int, val position: Long) {
    companion object {
        const val STATE_PLAYING = 3
        const val STATE_PAUSED = 2
        const val ACTION_PLAY = 4L
        const val ACTION_PAUSE = 2L
        const val ACTION_PLAY_PAUSE = 512L
    }
    class Builder {
        private var state = 0
        private var position = 0L
        fun setActions(actions: Long) = this
        fun setState(value: Int, position: Long, rate: Float) = apply {
            state = value
            this.position = position
        }
        fun build() = PlaybackState(state, position)
    }
}

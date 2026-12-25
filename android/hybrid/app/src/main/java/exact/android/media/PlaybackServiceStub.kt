package exact.android

import android.content.Context
import android.media.MediaPlayer

internal const val BACKGROUND_PLAYBACK = false

internal open class StoryHost {
    fun owns(player: MediaPlayer?) = false
    val playing get() = false
    fun follow(idle: Runnable, system: (play: Boolean) -> Unit) {}
    fun claim(
        context: Context, player: MediaPlayer, pauses: Boolean = true, transport: (Boolean) -> Unit,
    ) = false
    fun publish(context: Context, player: MediaPlayer, payload: String, rate: Float, playing: Boolean) {}
    fun releaseStory(player: MediaPlayer?) {}
}

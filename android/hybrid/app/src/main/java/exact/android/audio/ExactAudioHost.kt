package exact.android

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.util.Log
import java.nio.ByteBuffer

internal const val EXACT_AUDIO = true

/** Holds the sounds of the scene, so an activity without an `audio` has no field for them. */
open class AudioActivity : HapticActivity() {
    private var audio: ExactAudioHost? = null

    /** `stories` is the transport of the scene's videos, if the app has any. */
    internal fun bindAudio(stories: StoryHost?, address: (String) -> String) {
        audio = ExactAudioHost(this, stories ?: StoryHost(), address)
    }

    internal fun applyAudio(tail: ByteBuffer) {
        audio?.applyTail(tail)
    }

    internal fun clearAudio() {
        audio?.clear()
    }

    override fun onStart() {
        super.onStart()
        audio?.setOnScreen(true)
    }

    override fun onStop() {
        audio?.setOnScreen(false)
        super.onStop()
    }

    override fun onDestroy() {
        clearAudio()
        super.onDestroy()
    }
}

/**
 * Plays the scene's `audio` elements. They draw nothing, so each is a `MediaPlayer` that lives as
 * long as its node keeps the same source. A sound plays while the page and the dialog that hold it
 * and the app are on screen, and then goes on from where it stopped. The sound that has the
 * system controls plays on when the app leaves the screen.
 */
internal class ExactAudioHost(
    private val context: Context,
    private val stories: StoryHost,
    private val address: (String) -> String,
) {
    private class Sound(val node: Int, val generation: Int, val src: String) {
        var player: MediaPlayer? = null
        var prepared = false
        var started = false
        var ended = false
        var flags = PAUSED
        var volume = 1f
        var rate = 1f
        var appliedRate = 1f
        /** The source, and after it the title, artist and album that the app set. */
        var payload = src
        /** What the system controls asked for, until the app changes `paused`. */
        var userPaused: Boolean? = null

        fun has(flag: Int): Boolean = flags and flag != 0
        val audible get() = volume > 0f && !has(MUTED)
        val wanted get() = !(userPaused ?: has(PAUSED))
        val stopped get() = ended || has(COVERED) || !wanted
    }

    private val sounds = HashMap<Int, Sound>(4)
    private var onScreen = false

    init {
        if (BACKGROUND_PLAYBACK) stories.follow(::lead, ::system)
    }

    /** Reads the optional `EXAU` list of `android/hybrid/src/audio.rs`. It names every `audio`. */
    fun applyTail(buf: ByteBuffer) {
        val start = buf.position()
        if (buf.remaining() < 4 || buf.int != AUDIO_TAIL_MAGIC) {
            buf.position(start)
            return
        }
        val size = if (buf.remaining() < 4) -1 else buf.int
        check(size in 0..buf.remaining()) { "invalid EXAU list size $size" }
        val end = buf.position() + size
        val gone = HashSet(sounds.keys)
        while (buf.position() < end) {
            check(end - buf.position() >= 24) { "truncated EXAU row" }
            val node = buf.int
            val generation = buf.int
            val flags = buf.int
            val volume = buf.float
            val rate = buf.float
            val length = buf.int
            check(length in 0..end - buf.position()) { "invalid EXAU src length $length" }
            val payload = String(ByteArray(length).also(buf::get), Charsets.UTF_8)
            val src = if (BACKGROUND_PLAYBACK) payload.substringBefore('\u0000') else payload
            val old = sounds[node]
            val sound = if (old?.generation == generation && old.src == src) old else Sound(node, generation, src)
            // Playing again starts a sound that ended over, and opens one that failed.
            val plays = sound.has(PAUSED) && flags and PAUSED == 0
            if (plays) sound.ended = false
            if ((sound.flags xor flags) and PAUSED != 0) sound.userPaused = null
            sound.payload = payload
            sound.flags = flags
            sound.volume = volume
            sound.rate = rate
            if (sound !== old) {
                old?.let(::release)
                sounds[node] = sound
                open(sound)
            } else if (plays && sound.player == null) {
                open(sound)
            }
            sync(sound)
            gone.remove(node)
        }
        for (node in gone) sounds.remove(node)?.let(::release)
    }

    fun setOnScreen(value: Boolean) {
        onScreen = value
        for (sound in sounds.values) sync(sound)
    }

    /** Lets go of every sound. The next list opens its sounds again. */
    fun clear() {
        for (sound in sounds.values) release(sound)
        sounds.clear()
    }

    private fun open(sound: Sound) {
        if (sound.src.isEmpty()) return
        // Only an `audio` plays a bundled file by its `app:` address.
        val bundled = sound.has(BUNDLED) || sound.src.startsWith("app:/assets/")
        val src = if (bundled) sound.src.removePrefix("app:") else sound.src
        val player = MediaPlayer()
        sound.player = player
        player.setOnPreparedListener {
            if (sound.player === it) {
                sound.prepared = true
                sync(sound)
            }
        }
        player.setOnCompletionListener {
            if (sound.player === it) {
                sound.started = false
                sound.ended = true
                stories.releaseStory(it)
            }
        }
        player.setOnErrorListener { failed, what, extra ->
            if (sound.player === failed) fail(sound, "stopped what=$what extra=$extra")
            true
        }
        try {
            player.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            if (player.open(context, src, bundled, TYPES, address)) {
                player.prepareAsync()
            } else {
                fail(sound, "has a source that it may not open")
            }
        } catch (e: Exception) {
            fail(sound, "did not open ${e.javaClass.simpleName}")
        }
    }

    /** Brings the player to its row. `MediaPlayer` takes no setting while it prepares. */
    private fun sync(sound: Sound) {
        val player = sound.player?.takeIf { sound.prepared } ?: return
        try {
            val volume = if (sound.has(MUTED)) 0f else sound.volume
            player.setVolume(volume, volume)
            player.isLooping = sound.has(LOOP)
            if (!sound.audible || sound.ended || sound.has(COVERED)) stories.releaseStory(player)
            if (sound.stopped || !(onScreen || stories.owns(player)) || !take(sound, player)) {
                if (sound.started) player.pause()
                sound.started = false
            } else {
                if (!sound.started) player.start()
                sound.started = true
                // A player that is not playing would start when it gets a speed.
                if (sound.appliedRate != sound.rate) {
                    player.playbackParams = player.playbackParams.setSpeed(sound.rate)
                    sound.appliedRate = sound.rate
                }
            }
            publish(sound, player)
        } catch (e: RuntimeException) {
            fail(sound, "refused ${e.javaClass.simpleName}")
        }
    }

    /** Android may refuse the service while the app leaves the screen. The sound then waits for the return. */
    private fun publish(sound: Sound, player: MediaPlayer) {
        try {
            stories.publish(context, player, sound.payload, sound.rate, sound.started)
        } catch (e: IllegalStateException) {
            Log.w("Exact", "audio node=${sound.node} has no service ${e.javaClass.simpleName}")
            stories.releaseStory(player)
            player.pause()
            sound.started = false
        }
    }

    /** Asks for the system controls and the audio focus, unless a player that plays has them. */
    private fun take(sound: Sound, player: MediaPlayer): Boolean {
        if (!BACKGROUND_PLAYBACK || !sound.audible || stories.playing) return true
        val claimed = stories.claim(context, player, pauses = false) { play ->
            sound.userPaused = !play
            sync(sound)
        }
        if (claimed) return true
        sound.userPaused = true
        return false
    }

    /** Gives controls that no player uses to a sound that is heard. It then plays on off screen. */
    private fun lead() {
        if (stories.playing) return
        sounds.values.firstOrNull { it.started && it.audible }?.let(::sync)
    }

    /** System Pause and a loss of focus silence every sound. Play brings those sounds back. */
    private fun system(play: Boolean) {
        for (sound in sounds.values) if (if (play) sound.userPaused == true else sound.wanted) {
            sound.userPaused = if (play) null else true
            sync(sound)
        }
    }

    /** An address can hold a token, so the log only names the node. */
    private fun fail(sound: Sound, reason: String) {
        Log.w("Exact", "audio node=${sound.node} $reason")
        release(sound)
    }

    private fun release(sound: Sound) {
        stories.releaseStory(sound.player)
        sound.player?.release()
        sound.player = null
        sound.prepared = false
        sound.started = false
        sound.appliedRate = 1f
    }

    private companion object {
        const val AUDIO_TAIL_MAGIC = 0x45584155
        const val PAUSED = 1
        const val LOOP = 1 shl 1
        const val MUTED = 1 shl 2
        const val BUNDLED = 1 shl 4
        const val COVERED = 1 shl 6
        const val TYPES = ".mp3 .m4a .aac .wav .flac .ogg"
    }
}

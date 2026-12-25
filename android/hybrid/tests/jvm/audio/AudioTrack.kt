package android.media

import android.os.Handler

class AudioAttributes {
    companion object {
        const val USAGE_MEDIA = 1
        const val CONTENT_TYPE_MUSIC = 2
    }
    class Builder {
        fun setUsage(usage: Int) = apply { check(usage == USAGE_MEDIA) }
        fun setContentType(type: Int) = apply { check(type == CONTENT_TYPE_MUSIC) }
        fun build() = AudioAttributes()
    }
}

class AudioFormat {
    companion object {
        const val CHANNEL_OUT_MONO = 4
        const val ENCODING_PCM_FLOAT = 4
    }
    class Builder {
        fun setSampleRate(rate: Int) = apply { check(rate == 48000) }
        fun setChannelMask(mask: Int) = apply { check(mask == CHANNEL_OUT_MONO) }
        fun setEncoding(format: Int) = apply { check(format == ENCODING_PCM_FLOAT) }
        fun build() = AudioFormat()
    }
}

class AudioTimestamp {
    @JvmField var framePosition = 0L
    @JvmField var nanoTime = 0L
}

class AudioTrack {
    companion object {
        const val MODE_STATIC = 0
        const val WRITE_BLOCKING = 0
        const val SUCCESS = 0
        lateinit var latest: AudioTrack
        var onWrite: () -> Unit = {}
        var failPlay = false
    }
    class Builder {
        private var attributes: AudioAttributes? = null
        fun setAudioAttributes(value: AudioAttributes) = apply { attributes = value }
        fun setAudioFormat(format: AudioFormat) = this
        fun setTransferMode(mode: Int) = apply { check(mode == MODE_STATIC) }
        fun setBufferSizeInBytes(bytes: Int) = apply { check(bytes == 4800 * 4) }
        fun build() = AudioTrack().also {
            checkNotNull(attributes) { "Expected media playback attributes" }
            latest = it
        }
    }
    interface OnPlaybackPositionUpdateListener {
        fun onMarkerReached(track: AudioTrack)
        fun onPeriodicNotification(track: AudioTrack)
    }

    lateinit var listener: OnPlaybackPositionUpdateListener
    var playbackHeadPosition = 0
    var playing = false
    var released = false
    /** The device clock in nanoseconds, and the frame at the output then. */
    var output: Pair<Long, Long>? = null
    fun getTimestamp(stamp: AudioTimestamp): Boolean {
        check(!released)
        val (time, frame) = output ?: return false
        stamp.nanoTime = time
        stamp.framePosition = frame
        return true
    }
    fun setPlaybackPositionUpdateListener(value: OnPlaybackPositionUpdateListener, handler: Handler) {
        listener = value
    }
    fun setNotificationMarkerPosition(frames: Int) = if (frames == 4800) SUCCESS else -1
    fun write(data: FloatArray, offset: Int, size: Int, mode: Int): Int {
        check(offset == 0 && size == 4800 && mode == WRITE_BLOCKING)
        check(data[0] == 0f && data[1] == 0.119027704f)
        check(data[59] == 0f && data[60] == 0.75f && data[61] == -0.75f)
        val action = onWrite
        onWrite = {}
        action()
        return size
    }
    fun play() {
        check(!failPlay && !released)
        playing = true
    }
    fun release() {
        check(!released)
        released = true
    }
}

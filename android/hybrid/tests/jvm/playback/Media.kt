package android.media

import android.graphics.Bitmap

class AudioManager {
    companion object {
        const val AUDIOFOCUS_GAIN = 1
        const val AUDIOFOCUS_REQUEST_GRANTED = 1
        const val AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK = -3
    }

    var granted = true
    var focus: AudioFocusRequest? = null

    fun requestAudioFocus(request: AudioFocusRequest): Int {
        if (!granted) return 0
        check(focus == null)
        focus = request
        return AUDIOFOCUS_REQUEST_GRANTED
    }

    fun abandonAudioFocusRequest(request: AudioFocusRequest) {
        check(focus === request)
        focus = null
    }
}

class AudioFocusRequest(val change: (Int) -> Unit) {
    class Builder(gain: Int) {
        private lateinit var listener: (Int) -> Unit
        fun setAudioAttributes(attributes: AudioAttributes) = this
        fun setOnAudioFocusChangeListener(value: (Int) -> Unit) = apply { listener = value }
        fun build() = AudioFocusRequest(listener)
    }
}

class MediaMetadata(private val fields: Map<String, Any?>) {
    companion object {
        const val METADATA_KEY_TITLE = "title"
        const val METADATA_KEY_ARTIST = "artist"
        const val METADATA_KEY_ALBUM = "album"
        const val METADATA_KEY_DURATION = "duration"
        const val METADATA_KEY_ALBUM_ART = "art"
    }
    fun getString(key: String) = fields[key] as String?
    fun getBitmap(key: String) = fields[key] as Bitmap?
    class Builder {
        private val fields = mutableMapOf<String, Any?>()
        fun putBitmap(key: String, value: Bitmap?) = apply { fields[key] = value }
        fun putString(key: String, value: String?) = apply { fields[key] = value }
        fun putLong(key: String, value: Long) = this
        fun build() = MediaMetadata(fields)
    }
}

package android.speech.tts

import android.content.Context
import android.os.Looper
import java.util.Locale

abstract class UtteranceProgressListener {
    abstract fun onStart(id: String)
    abstract fun onRangeStart(id: String, start: Int, end: Int, frame: Int)
    abstract fun onDone(id: String)
    abstract fun onError(id: String)
    abstract fun onStop(id: String, interrupted: Boolean)
}

class TextToSpeech(context: Context, val ready: (Int) -> Unit) {
    companion object {
        const val SUCCESS = 0
        const val ERROR = -1
        const val QUEUE_FLUSH = 0
        lateinit var current: TextToSpeech
    }
    init {
        check(Looper.myLooper() != null)
        current = this
    }
    lateinit var listener: UtteranceProgressListener
    var closed = false
    var id = ""

    fun setOnUtteranceProgressListener(value: UtteranceProgressListener): Int {
        listener = value
        return SUCCESS
    }

    fun setLanguage(language: Locale) = if (language.toLanguageTag() == "ja-JP") SUCCESS else ERROR

    fun speak(text: String, queue: Int, params: Any?, id: String): Int {
        check(!closed && queue == QUEUE_FLUSH)
        this.id = id
        listener.onRangeStart(id, 2, 3, 0)
        return SUCCESS
    }

    fun stop() = listener.onStop(id, true)

    fun shutdown() {
        check(!closed && Looper.myLooper() != null)
        closed = true
    }
}

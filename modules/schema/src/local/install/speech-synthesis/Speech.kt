package exact.local.speech_synthesis

import android.os.Handler
import android.os.Looper
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import exact.android.ExactModuleContext
import java.util.Locale
import java.util.UUID
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

private fun ExactModuleContext.reader() = service(Reader::class.java) { Reader() }

suspend fun speak(context: ExactModuleContext, text: String, lang: String): SpeechUtteranceInfo {
    val reader = context.reader()
    return suspendCoroutine { reply ->
        reader.main.post { suspend { reader.speak(context, text, lang) }.startCoroutine(reply) }
    }
}

suspend fun cancelSpeech(context: ExactModuleContext) {
    val reader = context.reader()
    suspendCoroutine<Unit> { reply ->
        reader.main.post { reply.resumeWith(runCatching { reader.stop() }) }
    }
}

suspend fun speechSynthesisState(
    context: ExactModuleContext, emit: suspend (SpeechSynthesisState) -> Unit
): SpeechSynthesisState {
    val reader = context.reader()
    val subscription = Subscription()
    context.onStop { reader.main.post { reader.remove(subscription) } }
    var last: SpeechSynthesisState? = null
    while (true) {
        val previous = last
        last = suspendCoroutine<SpeechSynthesisState?> { next ->
            reader.main.post { reader.read(subscription, previous, next) }
        } ?: return last ?: reader.idle
        emit(last)
    }
}

private class Subscription {
    var closed = false
    var waiting: Continuation<SpeechSynthesisState?>? = null
}

// Serialize engine callbacks, subscription changes and foreground requests on the main looper.
private class Reader : UtteranceProgressListener(), AutoCloseable {
    val main = Handler(Looper.getMainLooper())
    val idle = SpeechSynthesisState(utterance = "", charIndex = 0.0, charLength = 0.0)
    private var engine: TextToSpeech? = null
    private var initializing: Continuation<Int>? = null
    private var closed = false
    private var text = ""
    private val readers = mutableSetOf<Subscription>()
    private var state = idle
        set(value) {
            if (field == value) return
            field = value
            for (sub in readers) {
                val next = sub.waiting ?: continue
                sub.waiting = null
                next.resume(value)
            }
        }

    fun read(sub: Subscription, last: SpeechSynthesisState?, next: Continuation<SpeechSynthesisState?>) {
        if (closed || sub.closed) return next.resume(null)
        readers.add(sub)
        if (last === state) sub.waiting = next else next.resume(state)
    }

    fun remove(sub: Subscription) {
        readers.remove(sub)
        sub.closed = true
        sub.waiting?.resume(null)
        sub.waiting = null
    }

    private fun onMain(action: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) action() else main.post(action)
    }

    suspend fun speak(context: ExactModuleContext, input: String, lang: String): SpeechUtteranceInfo {
        check(!closed)
        val app = checkNotNull(context.androidContext).applicationContext
        require(input.isNotEmpty() && lang.isNotEmpty())
        stop()
        if (engine == null) {
            val status = suspendCoroutine<Int> { reply ->
                engine = TextToSpeech(app) { result ->
                    main.post {
                        if (initializing === reply) {
                            initializing = null
                            reply.resume(result)
                        }
                    }
                }
                initializing = reply
                context.onStop { onMain { if (initializing === reply) stop() } }
            }
            if (status != TextToSpeech.SUCCESS || context.androidContext == null) {
                engine?.shutdown()
                engine = null
                error("Speech engine unavailable")
            }
        }
        val voice = checkNotNull(engine)
        check(voice.setOnUtteranceProgressListener(this) == TextToSpeech.SUCCESS)
        check(voice.setLanguage(Locale.forLanguageTag(lang)) >= 0) { "Speech language unavailable" }
        val id = UUID.randomUUID().toString()
        checkNotNull(context.androidContext) { "Speech request retired" }
        check(voice.speak(input, TextToSpeech.QUEUE_FLUSH, null, id) == TextToSpeech.SUCCESS)
        text = input
        state = idle.copy(utterance = id)
        return SpeechUtteranceInfo(id)
    }

    override fun onRangeStart(id: String, start: Int, end: Int, frame: Int) {
        main.post {
            if (id == state.utterance && start >= 0 && end > start && end <= text.length &&
                !text[start].isLowSurrogate() && (end == text.length || !text[end].isLowSurrogate())) {
                state = SpeechSynthesisState(utterance = id, charIndex = start.toDouble(), charLength = (end - start).toDouble())
            }
        }
    }

    override fun onStart(id: String) {}
    override fun onError(id: String) = onDone(id)
    override fun onStop(id: String, interrupted: Boolean) = onDone(id)
    override fun onDone(id: String) {
        main.post { if (state.utterance == id) clear() }
    }

    private fun clear() {
        text = ""
        state = idle
    }

    fun stop() {
        val pending = initializing
        if (pending != null) {
            initializing = null
            engine?.shutdown()
            engine = null
            pending.resume(TextToSpeech.ERROR)
        } else if (state !== idle) {
            clear()
            engine?.stop()
        }
    }

    override fun close() = onMain {
        closed = true
        readers.toList().forEach(::remove)
        stop()
        engine?.shutdown()
        engine = null
    }
}

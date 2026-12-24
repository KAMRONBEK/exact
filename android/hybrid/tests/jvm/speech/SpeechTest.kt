package exact.local.speech_synthesis

import android.content.Context
import android.os.Handler
import android.speech.tts.TextToSpeech
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

data class SpeechSynthesisState(val charIndex: Double, val charLength: Double, val utterance: String)
data class SpeechUtteranceInfo(val id: String)

fun main() {
    val session = ExactModuleContext()
    fun call() = ExactModuleContext(androidContext = Context(), session = session)
    val marks = mutableListOf<SpeechSynthesisState>()
    val replies = mutableListOf<Result<SpeechUtteranceInfo>>()
    fun readTea(lease: ExactModuleContext = call(), lang: String = "ja-JP") {
        val request = suspend { speak(lease, "🍵を飲む", lang) }
        request.startCoroutine(Continuation(EmptyCoroutineContext) { replies.add(it) })
        Handler.drain()
    }
    fun expect(id: String = "", start: Int = 0, length: Int = 0) {
        Handler.drain()
        check(marks.last() == SpeechSynthesisState(start.toDouble(), length.toDouble(), id))
    }
    var ended = false
    val stream = call()
    val read = suspend { speechSynthesisState(stream) { marks.add(it) } }
    read.startCoroutine(Continuation(EmptyCoroutineContext) { it.getOrThrow(); ended = true })
    expect()

    val retired = call()
    readTea(retired)
    val late = TextToSpeech.current
    late.ready(0)
    retired.close()
    Handler.drain()
    check(late.closed && replies.single().isFailure) { "retired lookup still active" }
    val queued = call()
    readTea(queued)
    val ready = TextToSpeech.current
    ready.ready(0)
    kotlin.concurrent.thread { queued.retire() }.join()
    expect()
    check(ready.id.isEmpty() && ready.closed && replies.last().isFailure)
    readTea()
    val replaced = TextToSpeech.current
    readTea()
    val voice = TextToSpeech.current
    check(replaced.closed && replies.last().isFailure)
    replaced.ready(0)
    voice.ready(0)
    Handler.drain()
    val first = replies.last().getOrThrow().id
    val events = voice.listener
    events.onRangeStart(first, 0, 1, 0)
    events.onRangeStart(first, 1, 3, 0)
    events.onRangeStart(first, 4, 6, 0)
    expect(first, 2, 1)
    readTea()
    val next = replies.last().getOrThrow().id
    check(next != first)
    events.onRangeStart(next, 4, 5, 0)
    events.onRangeStart(first, 0, 2, 0)
    events.onDone(first)
    events.onError(first)
    expect(next, 4, 1)
    events.onDone(next)
    events.onRangeStart(next, 2, 3, 0)
    expect()
    readTea()
    val failed = replies.last().getOrThrow().id
    expect(failed, 2, 1)
    events.onError(failed)
    events.onRangeStart(failed, 2, 3, 0)
    expect()
    readTea()
    val previous = voice.id
    readTea(lang = "und")
    check(replies.last().isFailure && voice.id == previous)
    expect()
    readTea()
    val stop = suspend { cancelSpeech(call()) }
    stop.startCoroutine(Continuation(EmptyCoroutineContext) { it.getOrThrow() })
    events.onRangeStart(voice.id, 2, 3, 0)
    expect()
    val closer = Thread { session.close() }
    closer.start()
    closer.join()
    Handler.drain()
    check(voice.closed) { "engine survived session close" }
    check(ended) { "stream survived session close" }
    stream.close()
    Handler.drain()
    println("SpeechTest passed")
}

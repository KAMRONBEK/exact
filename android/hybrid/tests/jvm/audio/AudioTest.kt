package exact.local.audio

import android.content.Context
import android.media.AudioTrack
import android.os.Handler
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

data class SoundCue(val sample: Long, val atMs: Double, val gain: Double)
data class TransportPosition(val take: Double, val timeMs: Double, val startClockMs: Double?)

private fun <T> call(body: suspend () -> T): Result<T> {
    var reply: Result<T>? = null
    body.startCoroutine(Continuation(EmptyCoroutineContext) { reply = it })
    return checkNotNull(reply)
}

fun main() {
    val timers = ArrayList<Runnable>()
    Handler.onTimer = { event, delay ->
        check(delay == 50L)
        timers.add(event)
    }
    val session = ExactModuleContext()
    fun lease() = ExactModuleContext(androidContext = Context(), session = session)
    fun start(at: Double = 1.25, sample: Long = 0, gain: Double = 0.5) = call {
        val cue = SoundCue(sample, at, gain)
        val half = SoundCue(1, 1.0 / 96, 0.2)
        scheduleSounds(lease(), 100, listOf("AEAAwA==", "yTI="),
            listOf(cue, cue.copy(gain = 1.0), half, half.copy(gain = 0.1)))
    }
    fun expect(take: Double, ms: Double, start: Double? = null) {
        val position = call { transportTime(lease()) }.getOrThrow()
        check(position == TransportPosition(take, ms, start)) { "Expected $take at $ms, got $position" }
    }

    // Interleave a rejected replacement with a valid take still being prepared.
    AudioTrack.onWrite = { check(start(99.999).exceptionOrNull() is IllegalArgumentException) }
    val take = start().getOrThrow()
    val first = AudioTrack.latest
    check(first.playing)
    first.playbackHeadPosition = -1
    expect(take, 0.0)
    first.playbackHeadPosition = 3000
    check(start(sample = Long.MAX_VALUE).exceptionOrNull() is IllegalArgumentException)
    check(start(Double.NaN).exceptionOrNull() is IllegalArgumentException)
    check(start(gain = Double.NaN).exceptionOrNull() is IllegalArgumentException)
    expect(take, 62.5)
    // Frame 2,400 reached the output 50 ms after frame 0.
    first.output = 7_050_000_000L to 2400L
    expect(take, 62.5, 7000.0)
    // Playback stalls for 200 ms.
    first.output = 7_250_000_000L to 2400L
    expect(take, 62.5, 7200.0)
    val next = start().getOrThrow()
    val second = AudioTrack.latest
    check(first.released && next > take)
    first.listener.onMarkerReached(first)
    expect(next, 0.0)
    // The app does not ask during this take. The provider looks once, half-way.
    second.output = 9_050_000_000L to 2400L
    timers.forEach(Runnable::run)
    second.output = 9_600_000_000L to 4800L
    second.listener.onMarkerReached(second)
    expect(next, 100.0, 9000.0)
    check(second.released)

    val current = start().getOrThrow()
    val old = AudioTrack.latest
    old.playbackHeadPosition = 3000
    AudioTrack.failPlay = true
    check(start().isFailure && AudioTrack.latest.released)
    expect(current, 62.5)
    check(!old.released)
    AudioTrack.failPlay = false

    AudioTrack.onWrite = { call { stopTransport(lease()) }.getOrThrow() }
    check(start().isFailure && AudioTrack.latest.released && !AudioTrack.latest.playing)
    check(old.released)
    start().getOrThrow()
    val active = AudioTrack.latest
    AudioTrack.onWrite = { session.close() }
    check(start().isFailure && active.released && AudioTrack.latest.released)
    println("AudioTest passed")
}

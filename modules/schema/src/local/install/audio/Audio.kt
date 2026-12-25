package exact.local.audio

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTimestamp
import android.media.AudioTrack
import android.os.Handler
import android.os.Looper
import exact.android.ExactModuleContext
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64
import kotlin.math.roundToInt

private fun ExactModuleContext.transport() = service(Transport::class.java) { Transport() }

suspend fun transportTime(context: ExactModuleContext) = context.transport().position()

suspend fun stopTransport(context: ExactModuleContext) = context.transport().stop()

suspend fun scheduleSounds(
    context: ExactModuleContext, durationMs: Long, samples: List<String>, cues: List<SoundCue>
): Double {
    val player = context.transport()
    val ticket = player.reserve()
    val frames = mix(durationMs, samples, cues)
    val track = AudioTrack.Builder()
        .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
        .setAudioFormat(AudioFormat.Builder().setSampleRate(48000)
            .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
            .setEncoding(AudioFormat.ENCODING_PCM_FLOAT).build())
        .setTransferMode(AudioTrack.MODE_STATIC)
        .setBufferSizeInBytes(frames.size * 4).build()
    try {
        check(track.write(frames, 0, frames.size, AudioTrack.WRITE_BLOCKING) == frames.size)
        checkNotNull(context.androidContext)
        return player.start(ticket, track, frames.size)
    } catch (error: Throwable) {
        track.release()
        throw error
    }
}

private fun mix(duration: Long, samples: List<String>, cues: List<SoundCue>): FloatArray {
    require(duration in 1..10000 && samples.size in 1..16 && cues.size in 1..128)
    require(samples.sumOf { it.length.toLong() } <= 128000)
    val bank = samples.map {
        val bytes = Base64.getDecoder().decode(it)
        require(bytes.isNotEmpty() && bytes.size % 2 == 0 && Base64.getEncoder().encodeToString(bytes) == it)
        ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
    }
    val mix = FloatArray(duration.toInt() * 48)
    for (cue in cues) {
        require(cue.sample in 0L until bank.size && cue.gain in 0.0..1.0)
        require(cue.atMs >= 0 && cue.atMs < duration)
        val sound = bank[cue.sample.toInt()]
        val start = (cue.atMs * 48).roundToInt()
        require(start + sound.limit() <= mix.size)
        val gain = cue.gain.toFloat()
        for (i in 0 until sound.limit()) mix[start + i] += (sound[i] / 32768f) * gain
    }
    for (i in mix.indices) mix[i] = mix[i].coerceIn(-1f, 1f)
    return mix
}

private class Transport : AutoCloseable, AudioTrack.OnPlaybackPositionUpdateListener {
    private var issued = 0L
    private var retiredThrough = 0L
    private var closed = false
    private var active: AudioTrack? = null
    private var take = 0.0
    private var duration = 0.0
    private var startClockMs: Double? = null

    @Synchronized fun reserve() = ++issued

    @Synchronized fun start(ticket: Long, track: AudioTrack, frames: Int): Double {
        check(!closed && ticket > retiredThrough)
        val main = Handler(Looper.getMainLooper())
        track.setPlaybackPositionUpdateListener(this, main)
        check(track.setNotificationMarkerPosition(frames) == AudioTrack.SUCCESS)
        track.play()
        retiredThrough = ticket
        active?.release()
        active = track
        take = ticket.toDouble()
        duration = frames / 48.0
        startClockMs = null
        // Look once during the take, for an app that first asks after its end.
        main.postDelayed({ measureStart(track) }, frames / 96L)
        return take
    }

    /** When the first frame reached the output, on the clock of System.nanoTime(). */
    @Synchronized private fun measureStart(track: AudioTrack) {
        if (active !== track) return
        val stamp = AudioTimestamp()
        // After the last frame the position stays where it is and the time runs on.
        if (track.getTimestamp(stamp) && stamp.framePosition < duration * 48)
            startClockMs = stamp.nanoTime / 1e6 - stamp.framePosition / 48.0
    }

    @Synchronized fun position(): TransportPosition {
        val ms = active?.let {
            measureStart(it)
            (it.playbackHeadPosition / 48.0).coerceIn(0.0, duration)
        }
        return TransportPosition(take = take, timeMs = ms ?: duration, startClockMs = startClockMs)
    }

    override fun onPeriodicNotification(track: AudioTrack) {}

    @Synchronized override fun onMarkerReached(track: AudioTrack) {
        if (active === track) {
            measureStart(track)
            active = null
            track.release()
        }
    }

    @Synchronized fun stop() {
        retiredThrough = issued
        active?.release()
        active = null
        take = 0.0
        duration = 0.0
        startClockMs = null
    }

    @Synchronized override fun close() {
        closed = true
        stop()
    }
}

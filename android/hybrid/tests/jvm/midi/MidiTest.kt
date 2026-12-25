package exact.local.midi

import android.content.Context
import android.media.midi.MidiDeviceInfo
import android.media.midi.MidiDeviceInfo.PortInfo
import android.media.midi.MidiManager
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

data class MidiInput(val id: String, val name: String, val connected: Boolean)
data class MidiNote(val input: String, val channel: Long, val note: Long, val velocity: Long,
    val down: Boolean, val clockMs: Double)
data class MidiRead(val inputs: List<MidiInput>, val notes: List<MidiNote>, val missed: Long)

private fun <T> call(body: suspend () -> T): T {
    var reply: Result<T>? = null
    body.startCoroutine(Continuation(EmptyCoroutineContext) { reply = it })
    return checkNotNull(reply).getOrThrow()
}

private class App(val android: Context) {
    val session = ExactModuleContext()
    fun lease() = ExactModuleContext(androidContext = android, session = session)
    fun open() = call { openMidi(lease()) }
    fun connect(id: String) = call { connectInput(lease(), id) }
    fun disconnect(id: String) = call { disconnectInput(lease(), id) }
    fun read() = call { readMidi(lease()) }
    fun close() = call { closeMidi(lease()) }
}

private fun ended(note: MidiNote, input: String, key: Long, before: Long) =
    note.copy(clockMs = 0.0) == MidiNote(input, 1, key, 0, false, 0.0) && note.clockMs >= before / 1e6

fun main() {
    check(App(Context(MidiManager(), featured = false)).open() == "unavailable")
    check(App(Context(null)).open() == "unavailable")

    val midi = MidiManager()
    // A virtual device may name its product alone.
    val piano = MidiDeviceInfo(4, "Piano", PortInfo(PortInfo.TYPE_INPUT, 0, "In"),
        PortInfo(PortInfo.TYPE_OUTPUT, 0, ""), PortInfo(PortInfo.TYPE_OUTPUT, 1, "Pads"),
        property = MidiDeviceInfo.PROPERTY_PRODUCT)
    val organ = MidiDeviceInfo(44, "Organ", PortInfo(PortInfo.TYPE_OUTPUT, 0, "Organ"))
    midi.devices = arrayOf(piano)
    val app = App(Context(midi))
    val other = App(Context(midi))
    check(app.read() == MidiRead(emptyList(), emptyList(), 0))
    check(app.open() == "granted" && app.open() == "granted" && other.open() == "granted")
    midi.devices = arrayOf(piano, organ)
    check(app.read().inputs == listOf(MidiInput("4:0", "Piano", false),
        MidiInput("4:1", "Piano Pads", false), MidiInput("44:0", "Organ", false)))
    check(app.connect("4:0") && app.connect("44:0") && app.connect("4:0") && !app.connect("5:0"))

    val keys = midi.ports["4:0"]!!
    val organKeys = midi.ports["44:0"]!!
    // A clock tick inside a note, then a second note without its status, in three deliveries.
    keys.send(1_000_250_000L, 0x95, 60)
    organKeys.send(900_000_000L, 0x90, 60, 0)
    keys.send(1_000_250_000L, 0xf8, 64, 62)
    keys.send(1_125_500_000L, 65)
    // System exclusive data, a program change and a controller hold no notes and end the status.
    keys.send(1L, 0xf0, 60, 64, 0xf7, 60, 64, 0xc5, 7, 8, 0xb5, 64, 127, 0x85, 60, 17)
    check(app.read().notes == listOf(
        MidiNote("44:0", 1, 60, 0, false, 900.0),
        MidiNote("4:0", 6, 60, 64, true, 1000.25),
        MidiNote("4:0", 6, 62, 65, true, 1125.5),
        MidiNote("4:0", 6, 60, 17, false, 1e-6)))
    check(app.read().notes.isEmpty() && other.read().notes.isEmpty())
    check(other.read().inputs.none { it.connected })

    // The app disconnects during a held note. Later messages are not heard.
    var before = System.nanoTime()
    organKeys.send(0L, 0x90, 64, 1)
    app.disconnect("44:0")
    organKeys.send(0L, 0x90, 65, 1)
    val (struck, released) = app.read().notes
    check(struck.down && struck.note == 64L && struck.clockMs >= before / 1e6)
    check(ended(released, "44:0", 64, before) && organKeys.closed)

    // An app that stops reading keeps the first 512 and learns how many it missed.
    keys.send(1L, 0x85, 62, 0)
    app.read()
    repeat(600) { keys.send(it + 1L, 0x90, 60, 64 * (it and 1 xor 1)) }
    val flood = app.read()
    check(flood.notes.map { it.clockMs } == (1..512).map { it / 1e6 })
    check(flood.missed == 88L && app.read().missed == 0L)

    // One of two keyboards goes away during a held chord.
    check(app.connect("44:0"))
    before = System.nanoTime()
    keys.send(0L, 0x90, 72, 64, 76, 64)
    midi.ports["44:0"]!!.send(0L, 0x90, 73, 64)
    app.read()
    midi.devices = arrayOf(organ)
    val gone = app.read()
    check(gone.notes.size == 2 && ended(gone.notes[0], "4:0", 72, before) && ended(gone.notes[1], "4:0", 76, before))
    check(gone.inputs == listOf(MidiInput("44:0", "Organ", true)) && keys.closed)

    // A device can refuse to open. The app can disconnect it, or close MIDI and open it again, meanwhile.
    app.disconnect("44:0")
    midi.busy = true
    check(!app.connect("44:0"))
    midi.busy = false
    for (leave in listOf({ app.disconnect("44:0") }, { app.close(); check(app.open() == "granted") })) {
        midi.onOpen = leave
        check(!app.connect("44:0") && midi.opened.last().closed)
    }
    midi.onOpen = {
        midi.onOpen = {}
        app.disconnect("44:0")
        check(app.connect("44:0"))
    }
    check(!app.connect("44:0") && midi.opened.last().closed && app.connect("44:0"))
    app.disconnect("44:0")
    // A keyboard that is gone when its connection arrives stays disconnected.
    midi.onOpen = {
        midi.onOpen = {}
        midi.devices = emptyArray()
        check(app.read().inputs.isEmpty())
        midi.devices = arrayOf(organ)
    }
    check(!app.connect("44:0") && midi.opened.last().closed && app.connect("44:0"))
    app.disconnect("44:0")
    midi.onOpen = {
        midi.onOpen = {}
        check(app.connect("44:0"))
    }
    check(app.connect("44:0") && midi.opened.last().closed && !midi.opened[midi.opened.size - 2].closed)
    // The app cancels a call while the keyboard opens. A second call for it can have come meanwhile.
    for (second in listOf(false, true)) {
        app.disconnect("44:0")
        midi.ports.clear()
        val cancelled = app.lease()
        midi.onOpen = {
            midi.onOpen = {}
            if (second) check(app.connect("44:0"))
            cancelled.retire()
        }
        check(!call { connectInput(cancelled, "44:0") } && midi.opened.last().closed)
        midi.ports["44:0"]?.send(0L, 0x90, 60, 64)
        val heard = app.read()
        check(heard.inputs.single().connected == second && heard.notes.size == if (second) 1 else 0)
    }
    app.close()
    check(app.read() == MidiRead(emptyList(), emptyList(), 0))
    app.open()
    app.connect("44:0")
    app.session.close()
    other.session.close()
    check(midi.opened.all { it.closed })
    println("MidiTest passed")
}

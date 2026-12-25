package exact.local.midi

import android.content.Context
import android.content.pm.PackageManager
import android.media.midi.MidiDevice
import android.media.midi.MidiDeviceInfo
import android.media.midi.MidiManager
import android.media.midi.MidiOutputPort
import android.media.midi.MidiReceiver
import android.os.Build
import android.os.Handler
import android.os.Looper
import exact.android.ExactModuleContext
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

private fun ExactModuleContext.keyboards() = service(Keyboards::class.java) { Keyboards() }

suspend fun openMidi(context: ExactModuleContext) =
    context.keyboards().open(checkNotNull(context.androidContext))

suspend fun connectInput(context: ExactModuleContext, id: String) = context.keyboards().connect(context, id)

suspend fun disconnectInput(context: ExactModuleContext, id: String) = context.keyboards().disconnect(id)

suspend fun readMidi(context: ExactModuleContext) = context.keyboards().read()

suspend fun closeMidi(context: ExactModuleContext) = context.keyboards().close()

private class Keyboards : AutoCloseable {
    private var manager: MidiManager? = null
    private val connected = HashMap<String, Input>()
    /** The inputs the app wants, also while they open. */
    private val wanted = HashMap<String, Any>()
    private var notes = ArrayList<MidiNote>()
    private var missed = 0L

    @Synchronized fun open(context: Context): String {
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_MIDI)) return "unavailable"
        manager = context.getSystemService(MidiManager::class.java) ?: return "unavailable"
        return "granted"
    }

    /** The app's inputs are the ports on which a device sends. */
    private fun sources(): Map<String, Pair<MidiDeviceInfo, MidiDeviceInfo.PortInfo>> {
        val found = manager ?: return emptyMap()
        val devices = if (Build.VERSION.SDK_INT >= 33)
            found.getDevicesForTransport(MidiManager.TRANSPORT_MIDI_BYTE_STREAM)
        else found.devices.asList()
        return devices.flatMap { device ->
            device.ports.filter { it.type == MidiDeviceInfo.PortInfo.TYPE_OUTPUT }
                .map { "${device.id}:${it.portNumber}" to (device to it) }
        }.toMap()
    }

    suspend fun connect(call: ExactModuleContext, id: String): Boolean {
        val (opener, source, ticket) = synchronized(this) {
            val source = sources()[id] ?: return false
            if (id in connected) return true
            Triple(manager!!, source, wanted.getOrPut(id) { Any() })
        }
        val device = suspendCoroutine<MidiDevice?> { reply ->
            opener.openDevice(source.first, { reply.resume(it) }, Handler(Looper.getMainLooper()))
        } ?: return false
        return attach(call, id, device, source.second.portNumber, ticket)
    }

    @Synchronized private fun attach(call: ExactModuleContext, id: String, device: MidiDevice, number: Int,
        ticket: Any): Boolean {
        // A disconnect or a close may have come first. A cancelled call has no context any more.
        val current = wanted[id] === ticket && call.androidContext != null
        val port = if (!current || id in connected) null else device.openOutputPort(number)
        if (port == null) device.close()
        else connected[id] = Input(id, device, port).also(port::connect)
        return current && id in connected
    }

    @Synchronized fun disconnect(id: String) {
        wanted.remove(id)
        val input = connected.remove(id) ?: return
        input.port.disconnect(input)
        input.port.close()
        input.device.close()
        val now = System.nanoTime()
        for (key in input.held) add(input, key, 0, false, now)
    }

    @Synchronized fun read(): MidiRead {
        val sources = sources()
        // A keyboard may have gone since the last read.
        (wanted.keys - sources.keys).forEach(::disconnect)
        val inputs = sources.map { (id, source) ->
            val (device, port) = source
            val name = device.properties.getString(MidiDeviceInfo.PROPERTY_NAME)
                ?: device.properties.getString(MidiDeviceInfo.PROPERTY_PRODUCT)
            MidiInput(id = id, name = listOf(name, port.name).filterNot(String?::isNullOrEmpty)
                .distinct().joinToString(" "), connected = id in connected)
        }
        val read = MidiRead(inputs = inputs, notes = notes, missed = missed)
        notes = ArrayList()
        missed = 0
        return read
    }

    @Synchronized override fun close() {
        wanted.keys.toList().forEach(::disconnect)
        manager = null
        notes = ArrayList()
        missed = 0
    }

    private fun add(input: Input, key: Int, velocity: Int, down: Boolean, nanos: Long) {
        if (notes.size < 512) notes.add(MidiNote(input = input.id, channel = (key shr 7) + 1L,
            note = (key and 127).toLong(), velocity = velocity.toLong(), down = down, clockMs = nanos / 1e6))
        else missed++
    }

    /** Android hands over bytes. A message can span two calls or leave out a repeated status. */
    private inner class Input(val id: String, val device: MidiDevice, val port: MidiOutputPort) : MidiReceiver() {
        val held = LinkedHashSet<Int>()
        private var status = 0
        private var first = -1

        override fun onSend(msg: ByteArray, offset: Int, count: Int, timestamp: Long) {
            // A source may leave the time out, which means now.
            val now = if (timestamp == 0L) System.nanoTime() else timestamp
            synchronized(this@Keyboards) {
                if (connected[id] === this) for (i in offset until offset + count) hear(msg[i].toInt() and 255, now)
            }
        }

        private fun hear(byte: Int, now: Long) {
            if (byte >= 0xf8) return // The clock can tick inside a message.
            if (byte >= 0x80) {
                status = if (byte < 0xf0) byte else 0
                first = -1
            } else if (status in 0x80..0x9f) {
                if (first < 0) {
                    first = byte
                    return
                }
                val key = (status and 15 shl 7) or first
                val down = status >= 0x90 && byte > 0
                if (down) held.add(key) else held.remove(key)
                add(this, key, byte, down, now)
                first = -1
            }
        }
    }
}

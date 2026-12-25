package android.media.midi

import android.os.Bundle
import android.os.Handler
import java.util.concurrent.Executor

abstract class MidiReceiver {
    abstract fun onSend(msg: ByteArray, offset: Int, count: Int, timestamp: Long)
}

class MidiDeviceInfo(val id: Int, name: String, vararg val ports: PortInfo, property: String = PROPERTY_NAME) {
    companion object {
        const val PROPERTY_NAME = "name"
        const val PROPERTY_PRODUCT = "product"
    }
    class PortInfo(val type: Int, val portNumber: Int, val name: String) {
        companion object {
            const val TYPE_INPUT = 1
            const val TYPE_OUTPUT = 2
        }
    }
    val properties = Bundle(property, name)
}

class MidiOutputPort(private val device: MidiDevice, val number: Int) {
    private var receiver: MidiReceiver? = null
    var closed = false
    fun connect(value: MidiReceiver) {
        receiver = value
        device.manager.ports["${device.info.id}:$number"] = this
    }
    fun disconnect(value: MidiReceiver) = check(receiver === value)
    fun close() { closed = true }
    /** Sends from the middle of a longer buffer, as the platform does. */
    fun send(nanos: Long, vararg bytes: Int) {
        val buffer = ByteArray(bytes.size + 5) { if (it in 3 until bytes.size + 3) bytes[it - 3].toByte() else -1 }
        receiver!!.onSend(buffer, 3, bytes.size, nanos)
    }
}

class MidiDevice(val manager: MidiManager, val info: MidiDeviceInfo) {
    var closed = false
    fun openOutputPort(number: Int): MidiOutputPort? {
        check(!closed && info.ports.any { it.portNumber == number && it.type == MidiDeviceInfo.PortInfo.TYPE_OUTPUT })
        return MidiOutputPort(this, number)
    }
    fun close() { closed = true }
}

class MidiManager {
    companion object {
        const val TRANSPORT_MIDI_BYTE_STREAM = 1
    }
    fun interface OnDeviceOpenedListener {
        fun onDeviceOpened(device: MidiDevice?)
    }
    var devices = emptyArray<MidiDeviceInfo>()
    val ports = HashMap<String, MidiOutputPort>()
    val opened = ArrayList<MidiDevice>()
    var busy = false
    var onOpen: () -> Unit = {}
    fun getDevicesForTransport(transport: Int): Set<MidiDeviceInfo> = error("Reached on API 33 and later")
    fun openDevice(info: MidiDeviceInfo, listener: OnDeviceOpenedListener, handler: Handler) {
        onOpen()
        listener.onDeviceOpened(if (busy) null else MidiDevice(this, info).also(opened::add))
    }
}

package exact.android

import android.content.Context
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkCapabilities.Companion.TRANSPORT_CELLULAR
import android.net.NetworkCapabilities.Companion.TRANSPORT_WIFI
import android.os.Handler
import android.view.Choreographer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import kotlin.coroutines.*

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Unit>>

internal interface OwnerGate {
    fun post(block: Runnable): Boolean
}

private data class Network4(val connection: String, val reachable: Boolean?, val saveData: Boolean, val revision: Long)

private fun network(bytes: ByteArray) = Arguments(bytes).run {
    record(4) {
        val connection = text()
        val reachable = option { boolean() }
        val revision = integer()
        Network4(connection, reachable, boolean(), revision)
    }.also { end() }
}

/** One call. Its samples wait for the frame that the test draws. */
private class Reader(private val calls: GeneratedLocalCalls, android: Context) {
    private val frames = mutableListOf<Choreographer.FrameCallback>()
    private val samples = mutableListOf<Network4>()
    var answer: Result<ByteArray>? = null
    val context = ExactModuleContext(
        androidContext = android,
        scheduleFrameHook = { frames.add(it) },
        cancelFrameHook = { frames.remove(it) },
        publish = { samples.add(network(it)) },
    )

    fun call(name: String) = apply {
        val invoke = suspend {
            calls.invoke(context, "local/@exact/device", name, byteArrayOf(6, 0, 0, 0, 0)) { _, _, _, _ -> error("view") }
        }
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) { answer = it })
    }

    /** The next frame's one sample, or null if none is waiting. */
    fun frame(): Network4? {
        if (frames.isEmpty()) return null
        frames.removeAt(0).doFrame(1)
        return samples.single().also { samples.clear() }
    }
}

fun main() {
    val android = Context()
    val manager = android.connectivity
    val calls = GeneratedLocalCalls()
    val wifi = Network()
    val onWifi = NetworkCapabilities(TRANSPORT_WIFI)
    fun wifi(revision: Long) = Network4("wifi", true, false, revision)
    fun expect(expected: Network4?, actual: Network4?) = check(expected == actual) { "expected $expected, got $actual" }

    check(calls.presentation("local/@exact/device", "networkChanges") == null)
    val info = Reader(calls, android).call("getInfo")
    Arguments(info.answer!!.getOrThrow()).run { record(3) { check(text() == "arm64-v8a" && integer() > 0 && text() == "android") } }
    check(manager.callbacks.isEmpty()) { "reading the device watched the network" }

    val first = Reader(calls, android).call("networkChanges")
    val platform = manager.callbacks.single()
    expect(null, first.frame())
    platform.onCapabilitiesChanged(wifi, onWifi)
    expect(wifi(1), first.frame())

    platform.onCapabilitiesChanged(wifi, onWifi)
    expect(null, first.frame())
    platform.onLost(wifi)
    platform.onCapabilitiesChanged(wifi, onWifi)
    expect(wifi(3), first.frame())

    // The loss of a replaced network arrives after its replacement.
    val cellular = Network()
    platform.onCapabilitiesChanged(cellular, NetworkCapabilities(TRANSPORT_CELLULAR))
    platform.onLost(wifi)
    expect(Network4("cellular", true, false, 4), first.frame())

    val second = Reader(calls, android).call("networkChanges")
    check(manager.callbacks.size == 1) { "each reader watched the network" }
    expect(Network4("cellular", true, false, 4), second.frame())
    first.context.close()
    platform.onCapabilitiesChanged(Network(), onWifi)
    expect(null, first.frame())
    expect(wifi(5), second.frame())

    second.context.close()
    check(manager.callbacks.isEmpty() && Handler.timers.isEmpty()) { "the last reader left the monitor on" }
    platform.onLost(wifi)
    platform.onCapabilitiesChanged(wifi, onWifi)
    expect(null, second.frame())

    // A new reader cannot tell what it missed, so its first value is a new one.
    val third = Reader(calls, android).call("networkChanges")
    manager.callbacks.single().onCapabilitiesChanged(wifi, onWifi)
    expect(wifi(6), third.frame())
    third.context.close()

    // Android never calls back while there is no default network.
    val offline = Reader(calls, android).call("getNetwork")
    check(offline.answer == null)
    Handler.timers.single().second.run()
    expect(Network4("none", false, false, 7), network(offline.answer!!.getOrThrow()))
    check(manager.callbacks.isEmpty()) { "a finished read left the monitor on" }

    val open = Reader(calls, android).call("getNetwork")
    calls.close()
    check(open.answer!!.isFailure && manager.callbacks.isEmpty() && Handler.timers.isEmpty())
}

package exact.android

import android.app.Activity
import android.content.pm.PackageManager
import android.location.Location
import android.os.Build
import android.os.Handler
import android.os.SystemClock
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import kotlin.coroutines.*

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Unit>>

internal interface OwnerGate {
    fun post(block: Runnable): Boolean
}

private const val ID = "local/@exact/location"

private class Reading(permission: (suspend (String) -> Boolean)? = null, val android: Activity = Activity()) {
    val context = ExactModuleContext(androidContext = android).also { it.permission = permission }
    var answer: ByteArray? = null

    fun call(name: String) = apply {
        val invoke = suspend {
            GeneratedLocalCalls().invoke(context, ID, name, byteArrayOf(6, 0, 0, 0, 0)) { _, _, _, _ -> error("view") }
        }
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) { answer = it.getOrThrow() })
    }

    /** The status, then the position in name order. */
    fun result(): Pair<String, List<Double>?> {
        val value = Arguments(checkNotNull(answer) { "no answer" })
        return value.record(2) {
            val place = value.option { value.record(3) { List(3) { value.number() } } }
            value.text() to place
        }.also { value.end() }
    }

    fun finished(expected: String) {
        val (status, place) = result()
        check(status == expected && place == null) { "expected $expected, got $status $place" }
        check(android.location.updates.isEmpty() && android.watchers.isEmpty() && Handler.timers.isEmpty()) { "work left behind" }
    }
}

private fun granted() = Activity().also { it.granted = true }

/** Waiting for a position must not refuse a button that opens another screen. */
private fun answeredPromptFreesTheScreen() {
    val android = Activity()
    val calls = LocalCalls(android)
    calls.resumeCalls()
    fun host(name: String) = LocalCalls::class.java.declaredMethods.single { it.name == name }.apply { isAccessible = true }
    val leases = LocalCalls::class.java.getDeclaredField("leases").apply { isAccessible = true }
    fun lease(id: Long) = ExactModuleContext(androidContext = android, postMainHook = { it() }).also {
        @Suppress("UNCHECKED_CAST") (leases.get(calls) as MutableMap<Long, ExactModuleContext>)[id] = it
    }
    val names = setOf("android.permission.ACCESS_COARSE_LOCATION")

    val first = lease(1)
    host("permit").invoke(calls, 1L, 1L, 0L, first, names)
    val waiting = Reading(first.permission, android).call("getCurrentPosition")
    val busy = runCatching { host("authorize").invoke(calls, 2L, 2L, 0L, lease(2), emptySet<String>()) }
    check(busy.isFailure) { "two dialogs shared the screen" }
    check(calls.permissionResult(android.asked.single(), names.toTypedArray(), intArrayOf(PackageManager.PERMISSION_GRANTED)))
    check(waiting.answer == null && android.location.updates.isNotEmpty())
    host("authorize").invoke(calls, 3L, 3L, 0L, lease(3), emptySet<String>())
    waiting.context.close()
    waiting.finished("unavailable")
}

fun main() {
    fun permission(context: Activity) = Arguments(Reading(android = context).call("geolocationPermission").answer!!)
        .run { record(1) { text() } }
    check(permission(Activity()) == "prompt" && permission(granted()) == "granted")

    // The host refuses a prompt that no press started.
    Reading({ error("Cannot present without a foreground activation") }).call("getCurrentPosition").finished("prompt")
    Reading({ false }).call("getCurrentPosition").finished("denied")

    val waiting = Reading({ it == "android.permission.ACCESS_COARSE_LOCATION" }).call("getCurrentPosition")
    check(waiting.answer == null && waiting.android.location.updates.map { it.first } == listOf("network"))
    val listener = waiting.android.location.updates.single().second
    listener.onLocationChanged(Location(37.5, -122.25, 80f, SystemClock.nanos))
    val found = "located" to listOf(80.0, 37.5, -122.25)
    check(waiting.result() == found) { "got ${waiting.result()}" }
    check(waiting.android.location.updates.isEmpty() && Handler.timers.isEmpty())
    listener.onLocationChanged(Location(1.0, 1.0, 1f, SystemClock.nanos))
    check(waiting.result() == found) { "a second fix replied" }

    fun recent(ageSeconds: Long) = Reading(android = granted().also {
        it.location.recent = Location(37.5, -122.25, 80f, SystemClock.nanos - ageSeconds * 1_000_000_000)
    }).call("getCurrentPosition")
    check(recent(5).result() == found)
    val stale = recent(61)
    check(stale.answer == null) { "an old position was reused" }
    Handler.timers.single().second.run()
    stale.finished("timeout")

    val stopped = Reading(android = granted()).call("getCurrentPosition")
    stopped.context.close()
    stopped.finished("unavailable")
    Reading(android = granted().also { it.location.enabled = listOf("gps", "passive") })
        .call("getCurrentPosition").finished("unavailable")

    val hidden = Reading(android = granted()).call("getCurrentPosition")
    hidden.android.watchers.single().onActivityPaused(hidden.android)
    check(hidden.answer == null) { "a dialog over the app ended the request" }
    hidden.android.watchers.single().onActivityStopped(hidden.android)
    hidden.finished("unavailable")

    answeredPromptFreesTheScreen()

    Build.VERSION.SDK_INT = 31
    val satellites = Reading(android = granted()).call("getCurrentPosition").android.location.updates
    check(satellites.map { it.first } == listOf("gps", "network"))
}

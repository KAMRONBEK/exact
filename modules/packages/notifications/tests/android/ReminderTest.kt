package exact.android

import android.app.Activity
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import exact.android.app.Answer
import exact.android.app.GeneratedLocalCalls
import exact.modules.exact_notifications.ReminderChannel
import exact.modules.exact_notifications.ReminderProvider
import java.util.zip.ZipFile
import kotlin.coroutines.*

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Any?>>

internal interface OwnerGate {
    fun post(block: Runnable): Boolean
}

private const val ID = "local/@exact/notifications"

private val waits = IllegalStateException("The call waits")

private class Session(val android: Activity = Activity()) {
    val calls = GeneratedLocalCalls()
    val manager = android.notifications
    val asked = mutableListOf<String>()

    /** What the person answers, or null where no press allows the dialog. */
    var answer: Boolean? = null

    val leases = mutableListOf<ExactModuleContext>()

    /** Holds the dialog open until the test resumes it. */
    var dialog: ((Continuation<Unit>) -> Unit)? = null

    fun send(
        id: String, title: String = "Police", body: String? = null, tapUrl: String? = null, ask: Boolean? = null,
        channel: String? = null, group: String? = null, summary: Boolean? = null,
        at: Double? = null, button: String? = null,
    ): Result<ByteArray> {
        val context = ExactModuleContext(androidContext = android).also(leases::add)
        context.permissions = { names ->
            val name = names.single()
            asked.add(name)
            dialog?.let { suspendCoroutine(it) }
            manager.enabled = checkNotNull(answer) { "Cannot present without a foreground activation" }
            mapOf(name to manager.enabled)
        }
        val arguments = Answer().apply {
            list(listOf(Unit), 1) {
                record(if (button == null) 10 else 11) {
                    if (button != null) option(button) { action ->
                        list(listOf(action), 4) {
                            record(4) {
                                text(action)
                                option(null, ::text)
                                option(null, ::text)
                                text("Open")
                            }
                        }
                    }
                    option(at, ::number)
                    option(body, ::text)
                    option(channel, ::text)
                    option(null, ::text)
                    option(group, ::text)
                    option(summary, ::boolean)
                    text(id)
                    option(ask, ::boolean)
                    option(tapUrl, ::text)
                    text(title)
                }
            }
        }.finish()
        return call(context, "scheduleLocal", arguments)
    }

    fun remove(id: String): Result<ByteArray> {
        val arguments = Answer().apply { list(listOf(Unit), 1) { record(1) { text(id) } } }.finish()
        return call(ExactModuleContext(androidContext = android), "cancelLocal", arguments)
    }

    fun call(context: ExactModuleContext, operation: String, arguments: ByteArray): Result<ByteArray> {
        val invoke = suspend {
            calls.invoke(context, ID, operation, arguments) { _, _, _, _ -> error("view") }
        }
        var result: Result<ByteArray>? = null
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) { result = it })
        return result ?: Result.failure(waits)
    }

    fun post(id: String): Notification = manager.shown.getValue("exact.reminder.$id")
}

private fun Result<*>.denied() = exceptionOrNull() is ExactPermissionDenied

internal fun Notification.opens(path: String?) {
    val open = tap.intent
    check(open.data?.text == path?.let { "https://localhost$it" }) { "opens ${open.data}" }
    check(open.action == if (path == null) Intent.ACTION_MAIN else Intent.ACTION_VIEW)
    check(open.activity == "exact.android.ExactActivity") { "a tap needs a launcher entry" }
    check(open.flags == Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP) { "a tap opens a second page" }
    check(tap.flags and PendingIntent.FLAG_IMMUTABLE != 0 && leavesOnTap)
}

fun main() {
    val open = Session()
    open.send("a", body = "House 12", tapUrl = "/alarms/12?from=post", ask = true).getOrThrow()
    val first = open.post("a")
    first.opens("/alarms/12?from=post")
    check(first.title == "Police" && first.body == "House 12" && first.large == "House 12" && first.icon == android.R.drawable.ic_popup_reminder)
    check(open.asked.isEmpty()) { "asked for a permission that the app has" }
    check(open.post("a").channel == "default" && open.manager.channels.getValue("default").name == "Ring")
    open.send("loud", channel = "alarms").getOrThrow()
    check(open.post("loud").channel == "alarms")
    val alarms = open.manager.channels.getValue("alarms")
    check(alarms.name == "Alarms" && alarms.importance == 4)
    // The build names the sound after the channel's id.
    check(alarms.sound?.text == "android.resource://dev.exact.ring/raw/exact_sound_423c13f0ca66593d") { "sounds ${alarms.sound}" }
    val packed = ZipFile("ring/sounds.zip").use { zip -> zip.entries().toList().map { it.name } }
    check(packed == listOf("raw_exact_sound_423c13f0ca66593d.wav.flat")) { "packed $packed" }
    open.manager.shown.remove("exact.reminder.loud")
    open.send("b", tapUrl = "/alarms/12?from=post").getOrThrow()
    check(open.post("b").tap.intent.identifier != first.tap.intent.identifier) { "two reminders share one tap" }
    open.send("b", title = "Fire").getOrThrow()
    check(open.manager.shown.size == 2 && open.post("b").title == "Fire") { "one id shows twice" }
    open.post("b").opens(null)
    check(open.send(" ").isFailure && open.send("c", tapUrl = "https://example.org").isFailure)
    check(open.send("timed", at = 1e12).isFailure) { "a set time showed at once" }

    val trip = Session()
    trip.send("fern", group = "trip").getOrThrow()
    trip.send("trip", tapUrl = "/", group = "trip", summary = true).getOrThrow()
    trip.post("fern").run { check(group == "trip" && !isSummary && alerts == Notification.GROUP_ALERT_ALL) }
    trip.post("trip").run { check(group == "trip" && isSummary) }
    check(trip.post("trip").alerts == Notification.GROUP_ALERT_CHILDREN) { "a summary sounds beside its reminder" }
    check(trip.post("fern").group != null && open.post("a").group == null)
    check(trip.send("lone", summary = true).isFailure && trip.send("blank", group = " ").isFailure) { "a summary of no group" }
    trip.remove("fern").getOrThrow()
    trip.remove("unknown").getOrThrow()
    check(trip.manager.shown.keys.single() == "exact.reminder.trip") { "left ${trip.manager.shown.keys}" }

    fun off(answer: Boolean?) = Session().also {
        it.manager.enabled = false
        it.answer = answer
    }
    val allowed = off(true)
    allowed.send("a", ask = true).getOrThrow()
    check(allowed.asked == listOf("android.permission.POST_NOTIFICATIONS") && allowed.manager.shown.size == 1)
    for (answer in listOf(false, null)) {
        val refused = off(answer)
        check(refused.send("a", ask = true).denied()) { "a dropped reminder was reported as sent" }
        check(refused.asked.size == 1)
    }
    val lost = off(true)
    check(lost.send("a", ask = true, channel = "alarm").isFailure && lost.asked.isEmpty()) { "asked for a post that cannot show" }
    val quiet = off(true)
    check(quiet.send("a").denied() && quiet.asked.isEmpty()) { "asked without requestPermission" }
    val muted = Session()
    muted.send("a").getOrThrow()
    muted.manager.channels.getValue("default").importance = NotificationManager.IMPORTANCE_NONE
    check(muted.send("b").denied()) { "a reminder on a blocked channel was reported as sent" }
    muted.send("c", channel = "alarms").getOrThrow()

    val own = Session()
    val provider = ReminderProvider(listOf(ReminderChannel("default", "Notes", 2)))
    suspend { provider.scheduleLocal(ExactModuleContext(androidContext = own.android), "a", "Read", null, null, null, null, null, null, null, null) }
        .startCoroutine(Continuation(EmptyCoroutineContext) { it.getOrThrow() })
    val notes = own.manager.channels.getValue("default")
    check(notes.name == "Notes" && notes.importance == 2 && notes.sound == null) { "the app's own default channel lost" }

    // One press posts a group. Each call waits for the one dialog, and the newest call for an id counts.
    for (answer in listOf(true, false)) {
        val press = off(answer)
        var held: Continuation<Unit>? = null
        press.dialog = { held = it }
        val sent = listOf(
            press.send("fern", ask = true, group = "trip"),
            press.send("moss", ask = true, group = "trip"),
            press.send("trip", group = "trip", summary = true),
            press.send("gone", ask = true),
            press.send("fern", title = "Oak", group = "trip"),
        )
        press.remove("gone").getOrThrow()
        check(sent.all { it.exceptionOrNull() === waits } && press.manager.shown.isEmpty()) { "posted before the answer" }
        checkNotNull(held).resume(Unit)
        val shown = press.manager.shown.keys.map { it.removePrefix("exact.reminder.") }.toSet()
        check(press.asked.size == 1 && shown == if (answer) setOf("fern", "moss", "trip") else emptySet<String>()) { "shows $shown" }
        check(!answer || press.post("fern").title == "Oak") { "an older call replaced a newer one" }
    }

    // A press asks for itself when the call before it gets no answer: no press started that one, or it retired.
    for (retires in listOf(true, false)) {
        val press = off(null)
        var held: Continuation<Unit>? = null
        press.dialog = { held = it }
        press.send("timer", ask = true)
        press.send("press", ask = true, group = "trip")
        press.send("trip", group = "trip", summary = true)
        if (retires) press.leases[0].close() else checkNotNull(held).resume(Unit)
        check(press.asked.size == 2) { "a press waits for a request that is over" }
        press.answer = true
        checkNotNull(held).resume(Unit)
        val shown = press.manager.shown.keys.map { it.removePrefix("exact.reminder.") }.toSet()
        check(shown == setOf("press", "trip")) { "shows $shown" }
    }

    fun Session.reads(status: String, alerts: String) {
        val answer = call(ExactModuleContext(androidContext = android), "notificationSettings", Answer().apply { list(emptyList<Unit>(), 1) {} }.finish())
        val text = String(answer.getOrThrow(), Charsets.ISO_8859_1)
        check(status in text && alerts in text) { "reads $text" }
    }
    fun Session.permission(ask: Boolean): String {
        val context = ExactModuleContext(androidContext = android)
        context.permissions = { names ->
            check(ask)
            asked.add(names.single())
            manager.enabled = answer ?: throw SecurityException("Permission request interrupted")
            mapOf(names.single() to manager.enabled)
        }
        val bytes = Answer().apply { list(emptyList<Unit>(), 1) {} }.finish()
        val operation = if (ask) "requestNotificationPermission" else "notificationStatus"
        return String(call(context, operation, bytes).getOrThrow(), Charsets.ISO_8859_1)
    }
    val required = open.calls.presentation(ID, "requestNotificationPermission")
    check(required == setOf("android.permission.POST_NOTIFICATIONS")) { "a request bypasses foreground activation" }
    check(open.calls.presentation(ID, "notificationStatus") == null)
    val interrupted = off(null)
    val refused = runCatching { interrupted.permission(true) }
    check(refused.denied()) { "reported a choice for an interrupted dialog" }
    check("prompt" in interrupted.permission(false))
    for (grant in listOf(true, false)) {
        off(grant).run {
            check("prompt" in permission(false) && asked.isEmpty())
            val expected = if (grant) "granted" else "denied"
            check(expected in permission(true) && expected in permission(false))
            manager.enabled = true
            check("granted" in permission(false) && asked.size == 1 && manager.shown.isEmpty())
        }
    }
    val settings = off(false)
    settings.reads("undetermined", "disabled")
    check(settings.asked.isEmpty()) { "a read asked for the permission" }
    off(null).run {
        send("a", ask = true)
        reads("undetermined", "disabled")
    }
    settings.send("a", ask = true)
    settings.reads("denied", "disabled")
    settings.manager.enabled = true
    settings.reads("authorized", "enabled")
    settings.send("a").getOrThrow()
    settings.manager.channels.values.forEach { it.importance = NotificationManager.IMPORTANCE_NONE }
    settings.reads("authorized", "disabled")

    // Android 12 has no permission to ask for.
    Build.VERSION.SDK_INT = 32
    val earlier = off(true)
    check("denied" in earlier.permission(true) && earlier.asked.isEmpty())
    check(earlier.send("a", ask = true).denied() && earlier.asked.isEmpty())

    // A later run of the app removes what an earlier one posted. It needs no permission for that.
    val later = off(null)
    later.manager.shown["exact.reminder.old"] = open.post("a")
    later.remove("old").getOrThrow()
    check(later.manager.shown.isEmpty() && later.asked.isEmpty())

    fun leave(finishing: Boolean) = Session().run {
        send("stays", tapUrl = "/").getOrThrow()
        send("goes").getOrThrow()
        send("directed").getOrThrow()
        send("directed", tapUrl = "/").getOrThrow()
        android.isFinishing = finishing
        (calls as AutoCloseable).close()
        check(send("late").isFailure) { "a reminder outlived its session" }
        manager.shown.keys.map { it.removePrefix("exact.reminder.") }
    }
    fun Session.close() = manager.shown.keys.also {
        android.isFinishing = true
        (calls as AutoCloseable).close()
    }
    val kept = Session()
    kept.send("fern", tapUrl = "/", group = "trip").getOrThrow()
    kept.send("trip", group = "trip", summary = true).getOrThrow()
    check(kept.close().size == 2) { "a summary took a reminder that has a destination" }
    val bare = Session()
    bare.send("fern", group = "trip").getOrThrow()
    bare.send("trip", group = "trip", summary = true).getOrThrow()
    check(bare.close().isEmpty())
    check(leave(true) == listOf("stays", "directed")) { leave(true) }
    check(leave(false) == listOf("stays", "goes", "directed")) { leave(false) }
}

object ReminderClicksTest {
    @JvmStatic fun main(args: Array<String>) {
        val app = Session()
        app.send("gate", "Visitor", body = "Outside").getOrThrow()
        app.send("route", tapUrl = "/imports/42").getOrThrow()
        app.android.isFinishing = true
        (app.calls as AutoCloseable).close()
        val open = app.post("gate").tap
        check(open.flags and PendingIntent.FLAG_IMMUTABLE != 0)
        check(open.intent.activity == "exact.android.ReminderTap")
        check(open.intent.getStringArrayExtra("reminder")?.toList() == listOf("gate", "Visitor", "Outside"))
        val route = app.post("route")
        route.opens("/imports/42")
        check(route.tap.intent.getStringArrayExtra("reminder") == null)
    }
}

object CompiledReminderTest {
    @JvmStatic fun main(args: Array<String>) {
        val app = Session()
        app.send("gate", "Visitor", tapUrl = "/visit", at = 1.0, button = "open").getOrThrow()
        val post = app.manager.shown.getValue("exact.reminder.gate 1")
        post.opens("/visit")
        val action = post.actions.single()
        check(action.title == "Open")
        check(action.press.intent.identifier != post.tap.intent.identifier)
        check(action.press.intent.getStringArrayExtra("reminder")?.last() == "open")
    }
}

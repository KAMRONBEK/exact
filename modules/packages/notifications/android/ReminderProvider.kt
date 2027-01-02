package exact.modules.exact_notifications

import android.Manifest.permission.POST_NOTIFICATIONS
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import exact.android.ExactModuleContext
import exact.android.ExactPermissionDenied
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

private const val REMINDER_CLICKS = false

/** The channel of a post that names none. */
internal const val CHANNEL = "default"

/** The preference that is set once the person has answered the permission request. */
private const val ASKED = "asked"

/** A channel in the app's `host.android.notificationChannels`. `sound` names a raw resource. */
internal class ReminderChannel(val id: String, val name: String, val importance: Int, val sound: String? = null)

internal fun label(context: Context): CharSequence = context.applicationInfo.loadLabel(context.packageManager)

/** Android keeps the importance and the sound of a channel that exists. */
internal fun NotificationManager.prepare(context: Context, declared: List<ReminderChannel>, standard: Boolean = true) {
    createNotificationChannels(declared.map { it.build(context) })
    if (standard && declared.none { it.id == CHANNEL }) {
        createNotificationChannel(NotificationChannel(CHANNEL, label(context), NotificationManager.IMPORTANCE_DEFAULT))
    }
}

private fun ReminderChannel.build(context: Context) = NotificationChannel(id, name, importance).also {
    if (sound != null) {
        it.setSound(Uri.parse("android.resource://${context.packageName}/raw/$sound"), Notification.AUDIO_ATTRIBUTES_DEFAULT)
    }
}

/** A post that its tap removes. */
internal fun note(context: Context, channel: String, tag: String, title: CharSequence, body: String?, path: String?, reminder: Reminder? = null) =
    Notification.Builder(context, channel)
        .setSmallIcon(icon(context))
        .setContentTitle(title)
        .setContentText(body)
        .setStyle(Notification.BigTextStyle().bigText(body))
        .setContentIntent(tap(context, tag, path, reminder))
        .setAutoCancel(true)

/** A tap opens the running app or starts it. A path arrives as a link does. */
internal fun tap(context: Context, tag: String, path: String?, reminder: Reminder? = null, action: String? = null): PendingIntent {
    // The launcher entry can be an alias that a later choice of icon disables.
    val open = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        .setClassName(context, "exact.android.ExactActivity").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (path != null) open.setAction(Intent.ACTION_VIEW).setData(Uri.parse("https://localhost$path"))
    if (REMINDER_CLICKS && path == null && reminder != null) {
        val fields = arrayOf(tag.removePrefix("exact.reminder."), reminder.title, reminder.body.orEmpty())
        open.setClassName(context, "exact.android.ReminderTap")
            .putExtra("reminder", if (action == null) fields else fields + action)
    }
    // Reach the open activity instead of starting a second one above it.
    open.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
    // Two posts with one path keep their own pending intents.
    open.setIdentifier(if (action == null) tag else "action.${tag.length}.$tag.$action")
    return PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
}

internal class NotificationStatus(val available: Boolean, val state: String)

internal class NotificationSettings(val authorizationStatus: String, val alertSetting: String, val badgeSetting: String)

internal class ReminderAction(
    val action: String, val title: String, val placeholder: String? = null, val textInputButtonTitle: String? = null,
)

/** What a reminder shows, and where. */
internal class Reminder(
    val tag: String, val title: String, val body: String?, val path: String?,
    val channel: String, val group: String?, val summary: Boolean,
    val actions: List<ReminderAction> = emptyList(),
) {
    fun post(context: Context, id: Int = 0) {
        val post = note(context, channel, tag, title, body, path, this)
            .setGroup(group)
            .setGroupSummary(summary)
            // An app posts the summary beside a new reminder. Only the reminder makes a sound.
            .setGroupAlertBehavior(if (summary) Notification.GROUP_ALERT_CHILDREN else Notification.GROUP_ALERT_ALL)
        for (button in actions) {
            val press = tap(context, tag, null, this, button.action)
            post.addAction(Notification.Action.Builder(null, button.title, press).build())
        }
        context.getSystemService(NotificationManager::class.java).notify(tag, id, post.build())
    }
}

/** Keeps the reminders that have a time. The build links one for an app that passes `at` or `daily`. */
internal interface ReminderClock {
    /** When the reminder is due next, in epoch milliseconds. Refuses a time that no clock shows. */
    fun due(at: Double?, daily: String?): Long
    /** Posts the reminder when it is due, which can be now. Replaces the one with its tag. */
    fun keep(context: Context, reminder: Reminder, due: Long, daily: String?)
    /** Removes the reminder that waits or shows. */
    fun drop(context: Context, tag: String)
}

/** Posts the reminders of one session. A reminder with a time belongs to the app and outlives the session. */
internal class ReminderProvider(
    private val declared: List<ReminderChannel> = emptyList(),
    private val clock: ReminderClock? = null,
) : AutoCloseable {
    // Reminders without a destination leave the screen with the activity that posted them. The value
    // is the group that a summary stands for.
    private val undirected = HashMap<String, String?>()

    // The newest call for each reminder. An older one that waited for the permission posts nothing.
    private val newest = HashMap<String, Any>()

    // The calls that wait while the permission dialog is open.
    private var waiting: ArrayList<Continuation<Boolean>>? = null
    private var owner: Activity? = null
    private var closed = false

    suspend fun scheduleLocal(
        context: ExactModuleContext,
        id: String,
        title: String,
        body: String?,
        tapUrl: String?,
        channelId: String?,
        group: String?,
        groupSummary: Boolean?,
        requestPermission: Boolean?,
        at: Double?,
        daily: String?,
        actions: List<ReminderAction>? = null,
    ) {
        if (!actions.isNullOrEmpty()) {
            require(REMINDER_CLICKS) { "Bind notificationclick to receive reminder buttons" }
            require(actions.map { it.action }.toSet().size == actions.size) { "Use distinct action identifiers" }
            for (button in actions) {
                require(button.action.isNotBlank() && button.title.isNotBlank()) { "Give each button an action and title" }
                require(button.placeholder == null && button.textInputButtonTitle == null) {
                    "Open a page for text input. A reminder button opens the activity through an immutable intent."
                }
            }
        }
        val due = if (at == null && daily == null) null else checkNotNull(clock) { "This build has no clock for reminders" }.due(at, daily)
        require(id.isNotBlank()) { "Use a reminder id that is not blank" }
        require(tapUrl?.startsWith("/") != false) { "Use a path of the app for tapUrl" }
        require(group?.isNotBlank() != false) { "Use a group that is not blank" }
        require(group != null || groupSummary == null) { "Pass the group of this summary" }
        val channel = channelId ?: CHANNEL
        require(channel == CHANNEL || declared.any { it.id == channel }) { "Declare the channel $channel in app.json" }
        val activity = checkNotNull(context.androidContext) as Activity
        val manager = activity.getSystemService(NotificationManager::class.java)
        val tag = tag(id)
        val turn = Any()
        synchronized(undirected) { newest[tag] = turn }
        if (Build.VERSION.SDK_INT >= 33 && !manager.areNotificationsEnabled()) permit(context, requestPermission == true)
        manager.prepare(activity, declared, standard = channel == CHANNEL)
        // Android drops a post that the person turned off, without an error.
        if (!manager.areNotificationsEnabled()) throw ExactPermissionDenied("Allow notifications for this app in Settings")
        if (manager.getNotificationChannel(channel).importance == NotificationManager.IMPORTANCE_NONE) {
            throw ExactPermissionDenied("Allow the channel $channel of this app in Settings")
        }
        val reminder = Reminder(tag, title, body, tapUrl, channel, group, groupSummary == true, actions.orEmpty())
        synchronized(undirected) {
            check(!closed) { "The session has closed" }
            if (!newest.remove(tag, turn)) return
            owner = activity
            if (due != null) {
                undirected.remove(tag)
                manager.cancel(tag, 0)
                checkNotNull(clock).keep(activity, reminder, due, daily)
                return
            }
            clock?.drop(activity, tag)
            if (!REMINDER_CLICKS && tapUrl == null) undirected[tag] = group.takeIf { groupSummary == true } else undirected.remove(tag)
            reminder.post(activity)
        }
    }

    /** One dialog answers every call that is made while it is open, such as those for a group. */
    suspend fun permit(context: ExactModuleContext, ask: Boolean) {
        val calls = ArrayList<Continuation<Boolean>>()
        val open = synchronized(undirected) { waiting.also { if (it == null && ask) waiting = calls } }
        if (open != null) {
            val answered = suspendCoroutine { call ->
                if (!synchronized(undirected) { waiting === open && open.add(call) }) call.resume(false)
            }
            if (!answered) permit(context, ask)
        } else if (ask) {
            fun release(answered: Boolean) {
                val held = synchronized(undirected) {
                    if (waiting === calls) waiting = null
                    calls.toList().also { calls.clear() }
                }
                for (call in held) call.resume(answered)
            }
            // A call that retires can lose its request.
            context.onStop { release(false) }
            // The host refuses a request that no press started.
            val answered = runCatching { context.requestPermission(POST_NOTIFICATIONS) }.isSuccess
            if (answered) asked(checkNotNull(context.androidContext)).edit().putString(ASKED, "yes").apply()
            release(answered)
            if (!answered) throw ExactPermissionDenied("Request notification permission again from a foreground press")
        }
    }

    /** Reads the current choices of the person. Android itself reports the time before the first request as a refusal. */
    suspend fun notificationSettings(context: ExactModuleContext): NotificationSettings {
        val activity = checkNotNull(context.androidContext) as Activity
        val manager = activity.getSystemService(NotificationManager::class.java)
        val allowed = manager.areNotificationsEnabled()
        val waits = Build.VERSION.SDK_INT >= 33 && ASKED !in asked(activity).all
        val channels = manager.notificationChannels
        val shows = allowed && (channels.isEmpty() || channels.any { it.importance != NotificationManager.IMPORTANCE_NONE })
        return NotificationSettings(
            authorizationStatus = if (allowed) "authorized" else if (waits) "undetermined" else "denied",
            alertSetting = if (shows) "enabled" else "disabled",
            badgeSetting = "notSupported",
        )
    }

    suspend fun notificationStatus(context: ExactModuleContext): NotificationStatus {
        val state = when (notificationSettings(context).authorizationStatus) {
            "authorized" -> "granted"
            "undetermined" -> "prompt"
            else -> "denied"
        }
        return NotificationStatus(true, state)
    }

    suspend fun requestNotificationPermission(context: ExactModuleContext): NotificationStatus {
        val before = notificationStatus(context)
        if (before.state != "prompt") return before
        permit(context, true)
        return notificationStatus(context)
    }

    private fun asked(context: Context) = context.getSharedPreferences("exact.notifications", Context.MODE_PRIVATE)

    /** Removes a reminder that waits or shows, also one of an earlier run of the app. */
    suspend fun cancelLocal(context: ExactModuleContext, id: String) {
        val activity = checkNotNull(context.androidContext) as Activity
        synchronized(undirected) {
            newest.remove(tag(id))
            undirected.remove(tag(id))
            clock?.drop(activity, tag(id))
            activity.getSystemService(NotificationManager::class.java).cancel(tag(id), 0)
        }
    }

    private fun tag(id: String) = "exact.reminder.$id"

    override fun close() {
        synchronized(undirected) {
            closed = true
            // The system can recreate an activity that has not finished.
            val activity = owner?.takeIf { it.isFinishing } ?: return
            val manager = activity.getSystemService(NotificationManager::class.java)
            val shown = manager.activeNotifications
            for ((tag, group) in undirected) {
                // Android removes the whole group with its summary, also a reminder that has a destination or a time.
                val stays = group != null && shown.any { it.notification.group == group && (it.id != 0 || it.tag !in undirected) }
                if (!stays) manager.cancel(tag, 0)
            }
        }
    }
}

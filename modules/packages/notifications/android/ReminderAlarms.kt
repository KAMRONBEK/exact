package exact.modules.exact_notifications

import android.app.AlarmManager
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import java.time.Instant
import java.time.LocalTime
import java.time.ZoneId
import kotlin.math.abs
import kotlin.math.ceil
import org.json.JSONArray
import org.json.JSONObject

/** The notification id of a reminder that had a time. A session that closes removes only posts with id 0. */
private const val TIMED = 1

/**
 * Keeps the reminders that have a time in the app's preferences, and one alarm for the first that is due. Android
 * gives the whole process one object for a preference file, so its lock orders a call and the receiver.
 */
internal class ReminderAlarms(private val now: () -> Long = System::currentTimeMillis) : ReminderClock {
    override fun due(at: Double?, daily: String?): Long {
        require(at == null || daily == null) { "Pass at or daily, not both" }
        if (daily != null) {
            require(DAILY.matches(daily)) { "Use a time from 00:00 to 23:59 for daily" }
            return next(daily, now())
        }
        // The range of a JavaScript Date.
        require(at != null && abs(at) <= 8.64e15) { "Use epoch milliseconds for at" }
        return ceil(at).toLong()
    }

    override fun keep(context: Context, reminder: Reminder, due: Long, daily: String?) = change(context) {
        hide(context, reminder.tag)
        val row = JSONObject()
            .put("title", reminder.title).put("body", reminder.body).put("path", reminder.path)
            .put("channel", reminder.channel).put("group", reminder.group).put("summary", reminder.summary)
            .put("due", due).put("daily", daily)
        if (reminder.actions.isNotEmpty()) {
            val buttons = JSONArray()
            for (button in reminder.actions) {
                buttons.put(JSONObject().put("action", button.action).put("title", button.title))
            }
            row.put("actions", buttons)
        }
        put(reminder.tag, row)
    }

    override fun drop(context: Context, tag: String) = change(context) {
        hide(context, tag)
        remove(tag)
    }

    private fun hide(context: Context, tag: String) =
        context.getSystemService(NotificationManager::class.java).cancel(tag, TIMED)

    /** Posts what is due and waits for the next. The time zone or the clock can have changed since the last time. */
    fun wake(context: Context) = change(context) {}

    private fun change(context: Context, edit: MutableMap<String, JSONObject>.() -> Unit) {
        val kept = context.getSharedPreferences("exact.reminders", Context.MODE_PRIVATE)
        synchronized(kept) {
            val rows = kept.all.mapValuesTo(HashMap()) { JSONObject(it.value as String) }.apply(edit)
            val now = now()
            for ((tag, row) in rows.toMap()) {
                val daily = row.opt("daily") as String?
                val due = row.getLong("due") <= now
                if (due) row.reminder(tag).post(context, TIMED)
                if (daily != null) row.put("due", next(daily, now)) else if (due) rows.remove(tag)
            }
            val save = kept.edit().clear()
            for ((tag, row) in rows) save.putString(tag, row.toString())
            save.apply()
            arm(context, rows.values.minOfOrNull { it.getLong("due") })
        }
    }

    private fun arm(context: Context, due: Long?) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        val wake = PendingIntent.getBroadcast(context, 0, Intent(context, ReminderReceiver::class.java), flags)
        when {
            due == null -> alarms.cancel(wake)
            // Later versions keep exact alarms for alarm clocks and calendars.
            Build.VERSION.SDK_INT < 31 || alarms.canScheduleExactAlarms() ->
                alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, due, wake)
            else -> alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, due, wake)
        }
    }

    private fun JSONObject.reminder(tag: String) = Reminder(
        tag, getString("title"), opt("body") as String?, opt("path") as String?,
        getString("channel"), opt("group") as String?, optBoolean("summary"),
        optJSONArray("actions")?.let { rows ->
            List(rows.length()) { i ->
                val row = rows.getJSONObject(i)
                ReminderAction(row.getString("action"), row.getString("title"))
            }
        }.orEmpty(),
    )
}

private val DAILY = Regex("([01][0-9]|2[0-3]):[0-5][0-9]")

/** The next time that the clock of the device shows [daily]. A day without that time has the first one after it. */
private fun next(daily: String, now: Long): Long {
    val zone = ZoneId.systemDefault()
    val time = LocalTime.parse(daily)
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    return (0L..2L).map { today.plusDays(it).atTime(time).atZone(zone).toInstant().toEpochMilli() }.first { it > now }
}

/** Android starts it for the alarm, after a restart, and when the clock or the time zone changes. */
class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = ReminderAlarms().wake(context)
}

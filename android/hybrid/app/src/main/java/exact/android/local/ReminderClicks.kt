@file:JvmName("ReminderClicks")

package exact.android

import android.app.Activity
import android.app.Application.ActivityLifecycleCallbacks
import android.content.Intent
import android.os.Bundle
import org.json.JSONObject

internal const val REMINDER_CLICKS = true

internal fun takeReminder(intent: Intent, restored: Boolean): String? {
    if (intent.component?.className != "exact.android.ReminderTap") return null
    val fields = intent.getStringArrayExtra("reminder") ?: return null
    intent.removeExtra("reminder")
    if (restored || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
    if (fields.size !in 3..4) return null
    val (id, title, body) = fields
    return JSONObject()
        .put("id", id).put("title", title).put("body", body)
        .put("action", fields.getOrNull(3).orEmpty()).put("reply", "").put("data", "{}").toString()
}

internal fun ExactActivity.queueReminder(intent: Intent, restored: Boolean): Boolean {
    val event = takeReminder(intent, restored) ?: return false
    if (activityResumed) deliverReminder(event)
    else registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
        // super.onResume runs before the host opens its presentation gate.
        override fun onActivityPostResumed(activity: Activity) {
            unregisterActivityLifecycleCallbacks(this)
            deliverReminder(event)
        }

        override fun onActivityCreated(activity: Activity, state: Bundle?) {}
        override fun onActivityStarted(activity: Activity) {}
        override fun onActivityResumed(activity: Activity) {}
        override fun onActivityPaused(activity: Activity) {}
        override fun onActivityStopped(activity: Activity) {}
        override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
        override fun onActivityDestroyed(activity: Activity) {}
    })
    return true
}

private fun ExactActivity.deliverReminder(event: String) {
    owner.execute {
        val h = sessionHandle
        if (h != 0L) {
            if (!activate(h, event, nowMs())) android.util.Log.w("Exact", "Refused notificationclick")
            drainOwner()
        }
    }
}

private external fun activate(handle: Long, event: String, now: Long): Boolean

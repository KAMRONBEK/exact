package exact.android

import android.app.Application
import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Bundle
import java.io.File

internal const val KEPT_MUTATIONS = true

/** Call on the boot worker before publishing the shared app handle. */
fun Context.bindKeptMutations(handle: Long) {
    val folder = try {
        if (Application.getProcessName() == packageName) {
            File(noBackupFilesDir, if (KEPT_DEVELOPMENT) "operations-development" else "operations").path
        } else null
    } catch (_: Exception) {
        null
    }
    KeptMutationsNative.bind(handle, folder)
}

internal fun releaseKeptMutations(handle: Long) = KeptMutationsNative.release(handle)

/** Handler delays use uptime, which stops while the device sleeps. */
internal fun ExactActivity.watchKeptTime() {
    val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == Intent.ACTION_SCREEN_ON) syncAuthFenceAsync()
        }
    }
    registerReceiver(receiver, IntentFilter(Intent.ACTION_SCREEN_ON))
    application.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
        override fun onActivityDestroyed(activity: Activity) {
            if (activity === this@watchKeptTime) {
                unregisterReceiver(receiver)
                application.unregisterActivityLifecycleCallbacks(this)
            }
        }
        override fun onActivityCreated(activity: Activity, state: Bundle?) {}
        override fun onActivityStarted(activity: Activity) {}
        override fun onActivityResumed(activity: Activity) {}
        override fun onActivityPaused(activity: Activity) {}
        override fun onActivityStopped(activity: Activity) {}
        override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
    })
}

internal object KeptMutationsNative {
    @JvmStatic external fun bind(app: Long, folder: String?)
    @JvmStatic external fun release(app: Long)
}

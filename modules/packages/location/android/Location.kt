package exact.modules.exact_location

import android.Manifest.permission.ACCESS_COARSE_LOCATION
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import exact.android.ExactModuleContext
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

private const val TIMEOUT_MS = 15_000L
private const val MAXIMUM_AGE_NS = 60_000_000_000L

private fun granted(context: ExactModuleContext) =
    checkNotNull(context.androidContext).checkSelfPermission(ACCESS_COARSE_LOCATION) == PackageManager.PERMISSION_GRANTED

// Android reports a refusal and a first visit the same way.
internal suspend fun geolocationPermission(context: ExactModuleContext) =
    GeolocationPermission(state = if (granted(context)) "granted" else "prompt")

@SuppressLint("MissingPermission")
internal suspend fun getCurrentPosition(context: ExactModuleContext): GeolocationResult {
    if (!granted(context)) {
        // The host refuses a request that no press started.
        val answer = runCatching { context.requestPermission(ACCESS_COARSE_LOCATION) }.getOrNull()
        if (answer != true) return GeolocationResult(coords = null, status = if (answer == null) "prompt" else "denied")
    }
    val manager = checkNotNull(context.androidContext).getSystemService(LocationManager::class.java)
    // Before Android 12, GPS needs the precise permission.
    val providers = manager.getProviders(true).filter {
        it != LocationManager.GPS_PROVIDER || Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    }
    val recent = providers.mapNotNull(manager::getLastKnownLocation).maxByOrNull { it.elapsedRealtimeNanos }
    if (recent != null && SystemClock.elapsedRealtimeNanos() - recent.elapsedRealtimeNanos < MAXIMUM_AGE_NS) {
        return located(recent)
    }
    val active = providers - LocationManager.PASSIVE_PROVIDER
    if (active.isEmpty()) return GeolocationResult(coords = null, status = "unavailable")
    return suspendCoroutine { reply -> FirstFix(context, manager, reply::resume).start(active) }
}

private fun located(place: Location) = GeolocationResult(
    coords = GeolocationCoordinates(
        accuracy = place.accuracy.toDouble(), latitude = place.latitude, longitude = place.longitude,
    ),
    status = "located",
)

/** Everything here runs on the main thread, so a call gets one reply. */
private class FirstFix(
    private val context: ExactModuleContext,
    private val manager: LocationManager,
    private var reply: ((GeolocationResult) -> Unit)?,
) : LocationListener, Application.ActivityLifecycleCallbacks {
    private val main = Handler(Looper.getMainLooper())
    private val activity = context.androidContext as Activity

    @SuppressLint("MissingPermission")
    fun start(providers: List<String>) {
        main.post {
            context.onStop { finish(GeolocationResult(coords = null, status = "unavailable")) }
            // A call retired before this ran has its reply already.
            if (reply == null) return@post
            activity.registerActivityLifecycleCallbacks(this)
            main.postDelayed({ finish(GeolocationResult(coords = null, status = "timeout")) }, TIMEOUT_MS)
            for (name in providers) manager.requestLocationUpdates(name, 0L, 0f, this, Looper.getMainLooper())
        }
    }

    private fun finish(result: GeolocationResult) {
        val answer = reply ?: return
        reply = null
        manager.removeUpdates(this)
        activity.unregisterActivityLifecycleCallbacks(this)
        main.removeCallbacksAndMessages(null)
        answer(result)
    }

    override fun onLocationChanged(location: Location) = finish(located(location))

    // The person left the screen that asked.
    override fun onActivityStopped(activity: Activity) =
        finish(GeolocationResult(coords = null, status = "unavailable"))
    override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
    override fun onActivityStarted(activity: Activity) = Unit
    override fun onActivityResumed(activity: Activity) = Unit
    override fun onActivityPaused(activity: Activity) = Unit
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
    override fun onActivityDestroyed(activity: Activity) = Unit

    // Android 10 has no default implementation of these.
    override fun onProviderEnabled(provider: String) = Unit
    override fun onProviderDisabled(provider: String) = Unit
    @Deprecated("Android 10 calls it")
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit
}

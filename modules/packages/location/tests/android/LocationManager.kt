package android.location

import android.os.Build
import android.os.Bundle
import android.os.Looper

class Location(val latitude: Double, val longitude: Double, val accuracy: Float, val elapsedRealtimeNanos: Long)

interface LocationListener {
    fun onLocationChanged(location: Location)
    fun onProviderEnabled(provider: String)
    fun onProviderDisabled(provider: String)
    fun onStatusChanged(provider: String?, status: Int, extras: Bundle?)
}

class LocationManager {
    companion object {
        const val GPS_PROVIDER = "gps"
        const val PASSIVE_PROVIDER = "passive"
    }

    var enabled = listOf("gps", "network", "passive")
    var recent: Location? = null
    val updates = mutableListOf<Pair<String, LocationListener>>()

    fun getProviders(enabledOnly: Boolean) = enabled.also { check(enabledOnly) }
    private fun allowed(provider: String) = check(provider != GPS_PROVIDER || Build.VERSION.SDK_INT >= 31)
    fun getLastKnownLocation(provider: String) = recent.also { allowed(provider) }
    fun requestLocationUpdates(provider: String, ms: Long, metres: Float, listener: LocationListener, looper: Looper) {
        allowed(provider)
        updates.add(provider to listener)
    }
    fun removeUpdates(listener: LocationListener) { updates.removeAll { it.second === listener } }
}

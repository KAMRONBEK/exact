package android.content

import android.content.pm.PackageManager
import android.location.LocationManager

open class Context {
    var granted = false
    val location = LocationManager()
    fun checkSelfPermission(name: String): Int {
        check(name == "android.permission.ACCESS_COARSE_LOCATION")
        return if (granted) PackageManager.PERMISSION_GRANTED else PackageManager.PERMISSION_DENIED
    }
    @Suppress("UNCHECKED_CAST")
    fun <T> getSystemService(type: Class<T>): T = location.also { check(type.isInstance(it)) } as T
}

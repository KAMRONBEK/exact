package android.content

import android.content.pm.PackageManager

class Context(private val midi: Any?, featured: Boolean = true) {
    val applicationContext get() = this
    val packageManager = PackageManager(featured)
    @Suppress("UNCHECKED_CAST")
    fun <T> getSystemService(type: Class<T>): T? = midi as T?
}

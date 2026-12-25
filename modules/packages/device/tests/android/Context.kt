package android.content

import android.net.ConnectivityManager

class Context {
    companion object { const val CONNECTIVITY_SERVICE = "connectivity" }

    val applicationContext = this
    val connectivity = ConnectivityManager()
    fun getSystemService(name: String): Any = connectivity.also { check(name == CONNECTIVITY_SERVICE) }
}

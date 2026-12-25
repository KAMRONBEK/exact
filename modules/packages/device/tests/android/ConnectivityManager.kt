package android.net

import android.os.Handler

class Network

class NetworkCapabilities(private val transport: Int, private val validated: Boolean = true) {
    companion object {
        const val TRANSPORT_CELLULAR = 0
        const val TRANSPORT_WIFI = 1
        const val TRANSPORT_ETHERNET = 3
        const val NET_CAPABILITY_INTERNET = 12
        const val NET_CAPABILITY_VALIDATED = 16
    }

    fun hasTransport(type: Int) = type == transport
    fun hasCapability(name: Int) = name == NET_CAPABILITY_INTERNET || validated
}

/** The test makes the platform's calls itself, through [callbacks]. */
class ConnectivityManager {
    companion object { const val RESTRICT_BACKGROUND_STATUS_ENABLED = 3 }

    open class NetworkCallback {
        open fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) = Unit
        open fun onLost(network: Network) = Unit
    }

    val callbacks = mutableListOf<NetworkCallback>()
    var activeNetwork: Network? = null
    val restrictBackgroundStatus = 1

    fun getNetworkCapabilities(network: Network): NetworkCapabilities? = null
    fun registerDefaultNetworkCallback(callback: NetworkCallback, handler: Handler) { callbacks.add(callback) }
    fun unregisterNetworkCallback(callback: NetworkCallback) = check(callbacks.remove(callback))
}

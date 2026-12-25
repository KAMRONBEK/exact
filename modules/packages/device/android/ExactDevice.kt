// Native Android session adapter for `@exact/device`
// (LLP 1172.008 E2/E3/E7/E12, LLP 1209.003 D1).
// Implements the generated `ExactDeviceCoreSlice`; session-scoped with zero process-wide
// mutable state (P12) and deterministic `destroy()`. Network reads follow the shared settle
// rule: the first observation settles the session; before it a read waits up to 500 ms, then
// answers offline if Android has no default network and `unknown` with reachability `null`
// otherwise; once settled, a reachable network of unknown transport (a VPN or Bluetooth
// link) stays online. `saveData` is Data Saver (`restrictBackgroundStatus`) everywhere it
// is read.
package exact.modules.exact_device

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import exact.runtime.CallContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.coroutines.suspendCoroutine

/**
 * Session-scoped Android native adapter for `@exact/device`. Every network report arrives on
 * the main thread. `revision` continues from the last one an earlier session gave.
 */
class ExactDeviceSession(context: Context, revision: Long = 0L) : ExactDeviceCoreSlice, AutoCloseable {
    companion object {
        const val PACKAGE_ID: String = "@exact/device"
        const val SLICE_NAME: String = "core"
        const val NETWORK_SETTLE_BOUND_MS: Long = 500L

        fun info(): DeviceInfo {
            val arch = Build.SUPPORTED_ABIS.firstOrNull().orEmpty().ifEmpty { "unknown" }
            val cpus = Runtime.getRuntime().availableProcessors().coerceAtLeast(1).toLong()
            return DeviceInfo(os = "android", arch = arch, logicalCpus = cpus)
        }
    }

    private val lock = Any()
    private var destroyed = false

    /** Set by the first observation, whatever transport it reports, or by the bound. */
    private var settled = false
    private var current = NetworkState(
        connection = ConnectionKind.UNKNOWN,
        isInternetReachable = null,
        saveData = false,
        revision = revision,
    )
    private var defaultNetwork: Network? = null
    private val listeners = mutableListOf<(NetworkState) -> Unit>()
    private val waiters = mutableListOf<Continuation<NetworkState>>()

    /** This session's own queue; [destroy] clears only its callbacks. */
    private val main = Handler(Looper.getMainLooper())
    private val connectivityManager =
        context.applicationContext.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager

    private val networkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            report(network, classify(capabilities))
        }

        override fun onLost(network: Network) {
            // The loss of a replaced network can arrive after its replacement.
            val replaced = synchronized(lock) { defaultNetwork.let { it != null && it != network } }
            if (!replaced) report(null, offline())
        }
    }

    init {
        connectivityManager?.let { cm ->
            // Only a default network with readable capabilities is an observation now. No
            // network, or capabilities not yet readable, may be a moment of startup, so the
            // session stays unsettled until the first callback or the bound.
            val active = cm.activeNetwork
            active?.let(cm::getNetworkCapabilities)?.let { report(active, classify(it)) }
            cm.registerDefaultNetworkCallback(networkCallback, main)
        }
        if (!settled) main.postDelayed(::settle, NETWORK_SETTLE_BOUND_MS)
    }

    val revision: Long get() = synchronized(lock) { current.revision }

    override suspend fun getInfo(context: CallContext, args: ExactDevice_GetInfoArgs): DeviceInfo {
        synchronized(lock) { ensureAlive() }
        return info()
    }

    /** Answers the settled network, or waits for the first observation up to the bound. */
    override suspend fun getNetwork(
        context: CallContext,
        args: ExactDevice_GetNetworkArgs,
    ): NetworkState = suspendCoroutine { reply ->
        val answer = synchronized(lock) {
            ensureAlive()
            current.takeIf { settled }.also { if (it == null) waiters.add(reply) }
        }
        if (answer != null) reply.resume(answer)
    }

    /**
     * Calls [listener] with the settled network and with every change after it. Call this and
     * the function it returns, which ends the subscription, on the main thread.
     */
    fun subscribeNetworkChanges(listener: (NetworkState) -> Unit): () -> Unit {
        val first = synchronized(lock) {
            ensureAlive()
            listeners.add(listener)
            current.takeIf { settled }
        }
        first?.let(listener)
        return { synchronized(lock) { listeners.remove(listener) } }
    }

    override fun destroy(sessionId: Long) {
        val waiting = synchronized(lock) {
            if (destroyed) return
            destroyed = true
            listeners.clear()
            waiters.toList().also { waiters.clear() }
        }
        connectivityManager?.unregisterNetworkCallback(networkCallback)
        main.removeCallbacksAndMessages(null)
        for (reply in waiting) {
            reply.resumeWithException(IllegalStateException("$PACKAGE_ID session is destroyed"))
        }
    }

    override fun close() = destroy(0L)

    /** Android calls back about a default network only once there is one. */
    private fun settle() {
        if (synchronized(lock) { settled }) return
        val offline = connectivityManager != null && connectivityManager.activeNetwork == null
        report(null, if (offline) offline() else null)
    }

    /** One observation, or none by the bound: [state] is then null and nothing has changed. */
    private fun report(network: Network?, state: NetworkState?) {
        val answered: List<Continuation<NetworkState>>
        val heard: List<(NetworkState) -> Unit>
        val now: NetworkState
        synchronized(lock) {
            if (destroyed) return
            if (state != null) {
                // Android also calls back for signal strength and bandwidth.
                val same = network == defaultNetwork && state.copy(revision = current.revision) == current
                if (settled && same) return
                defaultNetwork = network
                current = state.copy(revision = current.revision + 1)
            }
            settled = true
            now = current
            answered = waiters.toList().also { waiters.clear() }
            heard = listeners.toList()
        }
        for (reply in answered) reply.resume(now)
        for (listener in heard) listener(now)
    }

    /** Data Saver, the one `saveData` reading every network state uses. */
    private fun saveData(): Boolean =
        connectivityManager?.restrictBackgroundStatus ==
            ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED

    private fun offline() = state(ConnectionKind.NONE, reachable = false)

    /** [report] numbers it. */
    private fun state(connection: ConnectionKind, reachable: Boolean) = NetworkState(
        connection = connection,
        isInternetReachable = reachable,
        saveData = saveData(),
        revision = 0L,
    )

    private fun classify(caps: NetworkCapabilities): NetworkState {
        val kind = when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> ConnectionKind.WIFI
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> ConnectionKind.CELLULAR
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> ConnectionKind.ETHERNET
            else -> ConnectionKind.UNKNOWN
        }
        val reachable = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
        return state(kind, reachable)
    }

    private fun ensureAlive() {
        check(!destroyed) { "$PACKAGE_ID session is destroyed" }
    }
}

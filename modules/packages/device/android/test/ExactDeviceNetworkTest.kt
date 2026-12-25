// JVM unit test for the Android `@exact/device` adapter: a session that starts with no
// default network, or with one whose capabilities are not yet readable, is unsettled. A
// read waits, never answering offline early, and is answered by the first callback or at
// the 500 ms bound: offline if there is still no default network, and unknown otherwise. `ConnectivityManager` is an Android framework class, so the test runs
// under Robolectric.
package exact.modules.exact_device

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Looper
import exact.runtime.CallContext
import exact.runtime.CallOrigin
import java.time.Duration
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowNetwork
import org.robolectric.shadows.ShadowNetworkCapabilities

@RunWith(RobolectricTestRunner::class)
class ExactDeviceNetworkTest {
    private val context: Context = RuntimeEnvironment.getApplication()
    private val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val call = CallContext(
        sessionId = 1,
        generation = 1,
        owner = 1,
        requestId = 1,
        origin = CallOrigin.APP,
        userActivation = false,
        foreground = true,
    )
    private val unsettled = NetworkState(ConnectionKind.UNKNOWN, isInternetReachable = null, saveData = false, revision = 0)

    private val offline = NetworkState(ConnectionKind.NONE, isInternetReachable = false, saveData = false, revision = 1)

    /** A startup with no default network at all. */
    private fun noDefaultNetwork() {
        shadowOf(cm).setActiveNetworkInfo(null)
        assertNull(cm.activeNetwork)
    }

    /** A startup whose default network's capabilities are not yet readable. */
    private fun unreadableCapabilities() {
        val network = cm.activeNetwork
        assertNotNull(network)
        shadowOf(cm).setNetworkCapabilities(network, null)
        assertNull(cm.getNetworkCapabilities(network))
    }

    /** Starts `getNetwork`; its answer once given, null while it waits. */
    private fun readLater(session: ExactDeviceSession): () -> NetworkState? {
        var result: Result<NetworkState>? = null
        val read: suspend () -> NetworkState = { session.getNetwork(call, ExactDevice_GetNetworkArgs) }
        read.startCoroutine(Continuation(EmptyCoroutineContext) { result = it })
        return { result?.getOrThrow() }
    }

    private fun wifi(): NetworkCapabilities = ShadowNetworkCapabilities.newInstance().also {
        shadowOf(it).addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
        shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        shadowOf(it).addCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
    }

    private fun idleFor(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))

    /** The check: a read waits through 499 ms, then the first callback answers it. */
    private fun answeredByTheFirstCallback(startup: () -> Unit) {
        startup()
        val session = ExactDeviceSession(context)
        val answer = readLater(session)
        idleFor(499)
        assertNull("a read answered before any observation", answer())
        val callback = shadowOf(cm).networkCallbacks.single()
        callback.onCapabilitiesChanged(ShadowNetwork.newInstance(7), wifi())
        assertEquals(NetworkState(ConnectionKind.WIFI, isInternetReachable = true, saveData = false, revision = 1), answer())
        session.destroy(1)
    }

    /** The check: with no callback, a read waits through 499 ms and is answered [expected] at 500. */
    private fun answeredAtTheBound(expected: NetworkState, startup: () -> Unit) {
        startup()
        val session = ExactDeviceSession(context)
        val answer = readLater(session)
        idleFor(499)
        assertNull("a read answered before the bound", answer())
        idleFor(1)
        assertEquals(expected, answer())
        session.destroy(1)
    }

    @Test
    fun noDefaultNetworkWaitsForTheFirstCallback() = answeredByTheFirstCallback(::noDefaultNetwork)

    @Test
    fun noDefaultNetworkIsAnsweredOfflineAtTheBound() = answeredAtTheBound(offline, ::noDefaultNetwork)

    @Test
    fun unreadableCapabilitiesWaitForTheFirstCallback() = answeredByTheFirstCallback(::unreadableCapabilities)

    @Test
    fun unreadableCapabilitiesAreAnsweredUnknownAtTheBound() = answeredAtTheBound(unsettled, ::unreadableCapabilities)

    @Test
    fun aFirstLossIsAnsweredOffline() {
        noDefaultNetwork()
        val session = ExactDeviceSession(context)
        val answer = readLater(session)
        assertNull(answer())
        shadowOf(cm).networkCallbacks.single().onLost(ShadowNetwork.newInstance(7))
        assertEquals(offline, answer())
        session.destroy(1)
    }
}

package exact.modules.exact_device

import android.os.Handler
import android.os.Looper
import exact.android.ExactModuleContext
import exact.runtime.CallContext
import exact.runtime.CallOrigin
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

/** Answers an app's calls. Android reports the network only while one of them needs it. */
internal class DeviceProvider : AutoCloseable {
    // Only the main thread uses these.
    private var session: ExactDeviceSession? = null
    private var users = 0
    private var revision = 0L
    private var closed = false

    suspend fun getInfo(context: ExactModuleContext): DeviceInfo = ExactDeviceSession.info()

    suspend fun getNetwork(context: ExactModuleContext): NetworkState = watching(context) {
        val call = CallContext(
            sessionId = 0L, generation = 0L, owner = 0L, requestId = 0L,
            origin = CallOrigin.APP, userActivation = false, foreground = true,
        )
        it.getNetwork(call, ExactDevice_GetNetworkArgs)
    }

    suspend fun networkChanges(
        context: ExactModuleContext,
        emit: suspend (NetworkState) -> Unit,
    ): NetworkState = watching(context) { session ->
        var latest: NetworkState? = null
        var sent: NetworkState? = null
        var open = true
        var waiting: Continuation<Unit>? = null
        fun wake() {
            val reader = waiting
            waiting = null
            reader?.resume(Unit)
        }
        val stop = session.subscribeNetworkChanges {
            latest = it
            wake()
        }
        try {
            context.onStop {
                open = false
                wake()
            }
            while (open) {
                val next = latest
                if (next === sent) {
                    suspendCoroutine { waiting = it }
                } else {
                    sent = next
                    emit(checkNotNull(next))
                }
            }
        } finally {
            stop()
        }
        checkNotNull(latest) { "Subscription retired" }
    }

    private suspend fun <T> watching(
        context: ExactModuleContext,
        read: suspend (ExactDeviceSession) -> T,
    ): T {
        suspendCoroutine { ready -> Handler(Looper.getMainLooper()).post { ready.resume(Unit) } }
        check(!closed) { "The app closed" }
        val active = session
            ?: ExactDeviceSession(checkNotNull(context.androidContext), revision).also { session = it }
        users++
        try {
            return read(active)
        } finally {
            if (--users == 0) {
                // A later reader may have missed a change, and its first value is a new one.
                revision = active.revision
                active.close()
                session = null
            }
        }
    }

    override fun close() {
        closed = true
        session?.close()
    }
}

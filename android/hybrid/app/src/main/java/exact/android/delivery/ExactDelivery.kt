package exact.android

import android.content.Context
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Callable
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

internal object DeliveryNative {
    init {
        System.loadLibrary("exact_delivery")
    }

    @JvmStatic external fun open(bootstrap: ByteArray, embedded: ByteArray, root: String, prior: Long, crashed: Long): Long
    @JvmStatic external fun boot(handle: Long): Long
    @JvmStatic external fun files(handle: Long, names: String): Array<ByteArray?>?
    @JvmStatic external fun refuse(handle: Long)
    @JvmStatic external fun shown(handle: Long)
    @JvmStatic external fun healthy(handle: Long)
    @JvmStatic external fun crashed(handle: Long): Boolean
    @JvmStatic external fun stage(handle: Long, metadata: ByteArray): ByteArray
    @JvmStatic external fun blob(handle: Long, digest: String, file: String)
    @JvmStatic external fun activate(handle: Long)
    @JvmStatic external fun status(handle: Long): ByteArray
}

/** The application of an APK with `delivery.json`. One release serves all its windows. */
class ExactDeliveryApplication : ExactApplication() {
    /** Opened by the first activity, so a process started for anything else records no launch. */
    internal val delivery by lazy { ExactDelivery(this) }

    override fun sharedAppHandle(planBytes: ByteArray): Long = delivery.appHandle(planBytes)
}

internal class ExactDelivery(private val app: ExactDeliveryApplication) : RefusedUpdates() {
    // Every call that can wait for the disk runs here, apart from the download's.
    private val work = ScheduledThreadPoolExecutor(1) { Thread(it, "ExactDelivery") }.apply {
        setKeepAliveTime(1, TimeUnit.SECONDS)
        allowCoreThreadTimeOut(true)
    }
    @Volatile private var session = 0L
    /** Names the launch of the update that runs. 0 for the embedded release. */
    private var boot = 0L
    /** Identifies this APK (`embedded_bundle_id`). */
    private var apk = ""
    private val shown = AtomicBoolean()
    private var appHandle = 0L

    val files = ReleaseFiles(app.assets).apply { update = work.submit(Callable { launch() }) }
    val windows = ReleaseWindows(files, ::drop)

    /** Opens the store and selects a release. Any failure runs the embedded one. */
    private fun launch(): Map<String, ByteArray?>? = try {
        val root = File(app.noBackupFilesDir, "exact-delivery")
        val bootstrap = asset("delivery.json")
        apk = JSONObject(String(bootstrap)).getString("embedded_bundle_id")
        val prior = PriorExit.read(app, apk)
        session = DeliveryNative.open(
            bootstrap, asset("delivery-assets.json"), root.path, prior.boot, prior.crashed,
        )
        val next = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, failure ->
            DeliveryNative.crashed(session)
            next?.uncaughtException(thread, failure)
        }
        selected()
    } catch (failure: Throwable) {
        embedded(failure)
    }

    private fun asset(name: String) = app.assets.open(name).use { it.readBytes() }

    /** Every file of the selected update, or null for the embedded release. */
    private fun selected(): Map<String, ByteArray?>? {
        boot = DeliveryNative.boot(session)
        // Named before its files are read, so that a kill in between has a report.
        PriorExit.name(app, apk, boot)
        val names = if (COLLECTION) PLAN_FILES + COLLECTION_FILE else PLAN_FILES
        val files = DeliveryNative.files(session, names.joinToString("\n")) ?: return null
        return names.zip(files).toMap()
    }

    /**
     * Runs the embedded release after a [failure]. A selected update that did not open reports
     * neither a first frame nor how the launch ended, so the launch counts against it.
     */
    private fun embedded(failure: Throwable): Map<String, ByteArray?>? {
        Log.w(TAG, "Running the embedded release: ${failure.message}")
        boot = 0L
        runCatching { PriorExit.name(app, apk, boot) }
        return null
    }

    /** Drops an update that could not open a window, and selects the last healthy release. */
    @Synchronized
    private fun drop(refusal: Exception?) {
        Log.w(TAG, "The app refused the update: ${refusal?.message}")
        // Another window can hold the refused app, so its native object stays.
        if (KEPT_MUTATIONS && appHandle != 0L) releaseKeptMutations(appHandle)
        appHandle = 0L
        files.update = work.submit(Callable {
            try {
                DeliveryNative.refuse(session)
                selected()
            } catch (failure: Throwable) {
                embedded(failure)
            }
        })
    }

    private external fun bindRelease(handle: Long, sequence: Long)

    @Synchronized
    fun appHandle(plan: ByteArray): Long {
        if (appHandle == 0L) {
            Native.ensureLoaded()
            // A failed read can leave an update selected in the store while the APK runs.
            val sequence = if (files.update.get() == null) 0L else
                JSONObject(String(DeliveryNative.status(session))).getLong("sequence")
            val handle = if (ROOT_SETTINGS) {
                createApp(plan, app.getSharedPreferences("exact.state", Context.MODE_PRIVATE))
            } else {
                Native.appCreate(plan)
            }
            if (KEPT_MUTATIONS && handle != 0L) app.bindKeptMutations(handle)
            if (handle != 0L && sequence != 0L) bindRelease(handle, sequence)
            publishRefusal(session) { handle }
            appHandle = handle
        }
        return appHandle
    }

    /**
     * The first frame: starts the health window and the launch's one check for an update.
     * It runs on the UI thread, so it takes no lock.
     */
    fun shown() {
        if (!shown.compareAndSet(false, true)) return
        work.execute {
            if (session == 0L) return@execute
            if (boot != 0L) {
                attempt { DeliveryNative.shown(session) }
                work.schedule({ attempt { DeliveryNative.healthy(session) } }, 30, TimeUnit.SECONDS)
            }
            attempt {
                Thread({
                    android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND)
                    attempt { UpdateDownload(app, session).run() }
                    publishRefusal(session) { synchronized(this) { appHandle } }
                }, "ExactUpdate").start()
            }
        }
    }

    internal companion object {
        const val TAG = "ExactDelivery"
    }
}

internal val Context.delivery get() = (applicationContext as ExactDeliveryApplication).delivery

internal fun Context.releaseFiles(): ReleaseFiles = delivery.files

internal fun ExactActivity.releaseShown() = delivery.shown()

internal inline fun ExactActivity.openRelease(open: (ByteArray, String?) -> Long): Long {
    followRefusals()
    if (COLLECTION) return openRecords {
        delivery.windows.open { files, start -> open(files.open("app.plan").use { it.readBytes() }, start) }
    }
    return delivery.windows.open { files, start -> open(files.open("app.plan").use { it.readBytes() }, start) }
}

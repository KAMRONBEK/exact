// Headless Android JobService waking compiled app-code background handlers with no Activity
// and no JS engine (`LLP 1279 step 5`, `P12`).
package exact.android

import android.app.job.JobParameters
import android.app.job.JobService
import android.util.Log
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

internal class BgCancelHandle(private var raw: Long) {
    fun pointer(): Long = raw

    @Synchronized
    fun trigger() {
        if (raw != 0L) {
            LibraryServicesNative.bgCancelTrigger(raw)
        }
    }

    fun close() {
        val ptr: Long
        synchronized(this) {
            ptr = raw
            raw = 0L
        }
        if (ptr != 0L) {
            LibraryServicesNative.bgCancelFree(ptr)
        }
    }
}

class LibraryBackgroundService : JobService() {
    private val activeCancels = ConcurrentHashMap<Int, BgCancelHandle>()
    private val executor = Executors.newCachedThreadPool { r ->
        Thread(r, "ExactLibBg").apply { isDaemon = true }
    }

    override fun onStartJob(params: JobParameters): Boolean {
        val source = params.extras.getString("source")
        if (source.isNullOrEmpty()) {
            jobFinished(params, false)
            return false
        }
        Native.ensureLoaded()
        val cancel = BgCancelHandle(LibraryServicesNative.bgCancelNew())
        val jobId = params.jobId
        activeCancels.put(jobId, cancel)?.trigger()
        try {
            executor.execute {
                bindKotlinAndroidContext(applicationContext)
                val host = LibraryServicesHost(applicationContext, activity = null)
                var needsReschedule = false
                try {
                    val rc = LibraryServicesNative.runBackground(
                        source,
                        classLoader,
                        540_000L,
                        cancel.pointer(),
                        host,
                        host.files.dataDir(),
                        host.files.cachesDir(),
                        host.files.tempDir(),
                        createLibraryHttpFactory(applicationContext),
                        createLibrarySocketsFactory(),
                    )
                    Log.i("ExactLibBg", "ExactBg: completed source=$source jobId=$jobId rc=$rc")
                    needsReschedule = rc != 0
                } catch (t: Throwable) {
                    Log.w("ExactLibBg", "ExactBg: failed source=$source jobId=$jobId: ${t.message}")
                    needsReschedule = true
                } finally {
                    host.close()
                    activeCancels.remove(jobId, cancel)
                    cancel.close()
                    jobFinished(params, needsReschedule)
                }
            }
        } catch (_: RejectedExecutionException) {
            activeCancels.remove(jobId, cancel)
            cancel.close()
            jobFinished(params, true)
            return false
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        activeCancels[params.jobId]?.trigger()
        return true
    }

    override fun onDestroy() {
        for (cancel in activeCancels.values) {
            cancel.trigger()
        }
        executor.shutdownNow()
        super.onDestroy()
    }
}

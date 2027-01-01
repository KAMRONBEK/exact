package exact.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.net.ConnectivityManager
import android.os.Build
import android.os.PersistableBundle
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.URL
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

internal typealias TransferUpdateCb = (mgrCtx: Long, payload: ByteArray) -> Unit

private const val TRANSFER_TTL_MS = 7L * 24L * 60L * 60L * 1000L
private const val TRANSFER_MAX_FINISHED = 256
private const val TRANSFER_MAX_REPLY_BODY = 4 * 1024 * 1024
private const val TRANSFER_MAX_REDIRECTS = 10
private const val TRANSFER_JOB_ID_BASE = 0x5452_0001
private const val TRANSFER_JOB_ID_MAX = 0x545F_FFFF
private const val TRANSFER_CHANNEL_ID = "exact_bg_transfers"
private const val TRANSFER_PROGRESS_BYTES = 256L * 1024L
private const val TRANSFER_PROGRESS_NS = 100_000_000L

/** The part of [LibraryHttpFactory] that opens background transfers. */
internal open class LibraryTransferOpener(protected val appContext: Context) {
    fun openTransfers(mgrCtx: Long, grants: String): LibraryTransferManager {
        val dir = File(appContext.filesDir, "exact-transfers")
        return LibraryTransferManager(dir, appContext, mgrCtx, grants = grants)
    }
}

/**
 * Persisted background HTTP transfer manager backed by Android `JobScheduler` /
 * `LibraryTransferService` (using API 34+ User-Initiated Data Transfers when `userInitiated` is
 * requested, `Range`/`If-Range` download resume on `onStopJob` reschedule, monotonic persisted job
 * IDs, atomic publication without delete-first, manual grant-checked redirects, upload reply
 * persistence, and 7-day / 256-record pruning) and direct background threads in JVM unit tests
 * (LLP 1279 step 5b).
 */
internal class LibraryTransferManager(
    private val storeDir: File,
    private val appContext: Context? = null,
    private val mgrCtx: Long = 0L,
    private val onUpdate: TransferUpdateCb = LibraryHttpNative::transferUpdate,
    private val onRelease: LibraryHttpRelease = LibraryHttpNative::releaseTransfers,
    private val grants: String = "",
) {
    data class Record(
        val id: String,
        val direction: String,
        val method: String,
        val url: String,
        var headers: List<Pair<String, String>>,
        val filePath: String,
        var state: String,
        var bytesDone: Long,
        var bytesTotal: Long?,
        var status: Int?,
        var error: String?,
        var jobId: Int = 0,
        var updatedAtMs: Long = System.currentTimeMillis(),
        var etag: String? = null,
        var lastModified: String? = null,
        var responseHeaders: List<Pair<String, String>> = emptyList(),
        var responseBodyBase64: String? = null,
        var grants: String = "",
        var notifTitle: String? = null,
        var notifBody: String? = null,
    )

    /** One run of a transfer, by its job or by the app itself. */
    internal class RunningTask(val id: String, val byJob: Boolean = false) {
        /** Whether a job can go on where this run stops. */
        @Volatile var hasJob = byJob
        val ended = CountDownLatch(1)
        val cancelled = AtomicBoolean(false)
        val stopped = AtomicBoolean(false)
        @Volatile var conn: HttpURLConnection? = null
        @Volatile var future: Future<*>? = null
    }

    private val refs = AtomicInteger(1)
    private val closed = AtomicBoolean(false)
    private val storeFile = File(storeDir, "exact-bg-transfers.json")
    private val lock = lockOf(storeFile.absolutePath)
    private val records = LinkedHashMap<String, Record>()
    private val running = ConcurrentHashMap<String, RunningTask>()
    private var nextJobId: Int = TRANSFER_JOB_ID_BASE
    private val executor: ExecutorService = Executors.newCachedThreadPool { r ->
        Thread(r, "ExactLibTransfer").apply { isDaemon = true }
    }

    private fun acquireRef(): Boolean {
        while (true) {
            val cur = refs.get()
            if (cur <= 0 || closed.get()) return false
            if (refs.compareAndSet(cur, cur + 1)) return true
        }
    }

    private fun releaseRef() {
        if (refs.decrementAndGet() == 0 && mgrCtx != 0L) {
            onRelease(mgrCtx)
        }
    }

    init {
        storeDir.mkdirs()
        synchronized(lock) {
            loadPersistedLocked()
            val reconciled = reconcileOrphansLocked()
            val pruned = pruneTerminalLocked(System.currentTimeMillis())
            if (reconciled || pruned) persistLocked()
        }
        if (mgrCtx != 0L) {
            registerActiveManager(storeFile.absolutePath, this)
        }
    }

    fun start(specBuf: ByteBuffer): ByteArray {
        if (closed.get()) {
            return encodeResult(false, "transfer manager is closed")
        }
        val parsed = decodeSpec(specBuf)
            ?: return encodeResult(false, "E_INVALID:malformed transfer spec")
        var total: Long? = null
        if (parsed.direction == "upload") {
            val f = File(parsed.filePath)
            if (!f.isFile) {
                return encodeResult(false, "E_INVALID:upload file does not exist: ${parsed.filePath}")
            }
            total = f.length()
        }
        val now = System.currentTimeMillis()
        val rec: Record
        val task = RunningTask(parsed.id)
        synchronized(lock) {
            if (closed.get()) {
                return encodeResult(false, "transfer manager is closed")
            }
            loadPersistedLocked()
            val existing = records[parsed.id]
            if (existing != null && isActiveState(existing.state)) {
                return encodeResult(
                    false,
                    "E_ALREADY_RUNNING:transfer `${parsed.id}` is already ${existing.state}",
                )
            }
            val jobId = allocateJobIdLocked()
            rec = Record(
                id = parsed.id,
                direction = parsed.direction,
                method = parsed.method,
                url = parsed.url,
                headers = parsed.headers,
                filePath = parsed.filePath,
                state = "running",
                bytesDone = 0L,
                bytesTotal = total,
                status = null,
                error = null,
                jobId = jobId,
                updatedAtMs = now,
                grants = grants,
                notifTitle = parsed.notifTitle,
                notifBody = parsed.notifBody,
            )
            // Fresh transfer with an ID previously terminal removes any leftover partial file.
            if (parsed.direction == "download") {
                partFileFor(parsed.id, parsed.filePath).delete()
            }
            records[parsed.id] = rec
            running[parsed.id] = task
            pruneTerminalLocked(now)
            persistLocked()
        }
        // The scheduler can hold a job back for minutes, so the transfer starts here at once. The job
        // waits for this run and goes on with the transfer when the process ends first.
        runDirect(rec, task)
        return encodeResult(true, encodeRecordJson(rec))
    }

    fun list(): ByteArray {
        val snapshot = synchronized(lock) {
            loadPersistedLocked()
            if (pruneTerminalLocked(System.currentTimeMillis())) persistLocked()
            records.values.sortedBy { it.id }
        }
        val sb = StringBuilder("[")
        snapshot.forEachIndexed { idx, rec ->
            if (idx > 0) sb.append(',')
            sb.append(encodeRecordJson(rec))
        }
        sb.append(']')
        return sb.toString().toByteArray(StandardCharsets.UTF_8)
    }

    fun status(id: String): ByteArray {
        val rec = synchronized(lock) {
            loadPersistedLocked()
            records[id]
        } ?: return ByteArray(0)
        return encodeRecordJson(rec).toByteArray(StandardCharsets.UTF_8)
    }

    fun cancel(id: String): Boolean {
        val rec: Record
        val jobId: Int
        synchronized(lock) {
            loadPersistedLocked()
            val r = records[id] ?: return false
            if (!isActiveState(r.state)) return false
            r.state = "cancelled"
            r.updatedAtMs = System.currentTimeMillis()
            r.headers = emptyList()
            r.grants = ""
            jobId = r.jobId
            rec = r.copy()
            persistLocked()
        }
        for (mgr in activeManagersFor(storeFile.absolutePath) + this) {
            val task = mgr.running[id] ?: continue
            task.cancelled.set(true)
            runCatching { task.conn?.disconnect() }
            task.future?.cancel(true)
            mgr.endRun(task)
        }
        if (rec.direction == "download") {
            runCatching { partFileFor(rec.id, rec.filePath).delete() }
        }
        cancelJobScheduler(jobId)
        emitUpdate(id, "cancelled", rec.bytesDone, rec.bytesTotal, null, null, emptyList(), null)
        return true
    }

    fun forget(id: String): Boolean {
        val removed: Record
        synchronized(lock) {
            loadPersistedLocked()
            val r = records[id] ?: return false
            if (isActiveState(r.state)) return false
            removed = records.remove(id) ?: return false
            persistLocked()
        }
        if (removed.direction == "download") {
            runCatching { partFileFor(removed.id, removed.filePath).delete() }
        }
        return true
    }

    fun close() {
        if (!closed.compareAndSet(false, true)) return
        // A manager with running transfers stays known, so that their jobs find them.
        if (running.isEmpty()) unregisterActiveManager(storeFile.absolutePath, this)
        executor.shutdown()
        releaseRef()
    }

    /** Stops a run so that a job goes on with the transfer later: it keeps `.part` and has not failed. */
    internal fun stopForReschedule(id: String, run: RunningTask? = running[id]) {
        val task = run ?: return
        task.stopped.set(true)
        val c = task.conn
        if (c != null) {
            val t = Thread({ runCatching { c.disconnect() } }, "ExactTxStop")
            t.isDaemon = true
            t.start()
        }
    }

    internal fun allocateNextJobIdForTest(): Int = synchronized(lock) {
        val id = allocateJobIdLocked()
        persistLocked()
        id
    }

    private fun allocateJobIdLocked(): Int {
        val activeJobIds = HashSet<Int>()
        for (r in records.values) {
            if (isActiveState(r.state) && r.jobId != 0) activeJobIds.add(r.jobId)
        }
        var candidate = nextJobId
        var attempts = 0
        while (candidate in activeJobIds && attempts < 10_000) {
            candidate = if (candidate >= TRANSFER_JOB_ID_MAX) TRANSFER_JOB_ID_BASE else candidate + 1
            attempts += 1
        }
        nextJobId = if (candidate >= TRANSFER_JOB_ID_MAX) TRANSFER_JOB_ID_BASE else candidate + 1
        return candidate
    }

    private fun scheduleViaJobScheduler(rec: Record): Boolean {
        val ctx = appContext ?: return false
        return try {
            val scheduler = ctx.getSystemService(JobScheduler::class.java) ?: return false
            val extras = PersistableBundle().apply {
                putString("store_dir", storeDir.absolutePath)
                putString("transfer_id", rec.id)
                rec.notifTitle?.let { putString("notif_title", it) }
                rec.notifBody?.let { putString("notif_body", it) }
            }
            val builder = JobInfo.Builder(
                rec.jobId,
                ComponentName(ctx, LibraryTransferService::class.java),
            )
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setExtras(extras)
            if (rec.notifTitle != null && Build.VERSION.SDK_INT >= 34) {
                builder.setUserInitiated(true)
                val estUl = if (rec.direction == "upload") {
                    rec.bytesTotal ?: JobInfo.NETWORK_BYTES_UNKNOWN.toLong()
                } else {
                    JobInfo.NETWORK_BYTES_UNKNOWN.toLong()
                }
                val estDl = if (rec.direction == "download") {
                    rec.bytesTotal ?: JobInfo.NETWORK_BYTES_UNKNOWN.toLong()
                } else {
                    JobInfo.NETWORK_BYTES_UNKNOWN.toLong()
                }
                builder.setEstimatedNetworkBytes(estDl, estUl)
                if (scheduler.schedule(builder.build()) == JobScheduler.RESULT_SUCCESS) {
                    return true
                }
            }
            if (Build.VERSION.SDK_INT >= 31) {
                val exp = JobInfo.Builder(
                    rec.jobId,
                    ComponentName(ctx, LibraryTransferService::class.java),
                )
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .setExtras(extras)
                    .setExpedited(true)
                if (runCatching { scheduler.schedule(exp.build()) == JobScheduler.RESULT_SUCCESS }.getOrDefault(false)) {
                    return true
                }
            }
            val regular = JobInfo.Builder(
                rec.jobId,
                ComponentName(ctx, LibraryTransferService::class.java),
            )
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setExtras(extras)
            scheduler.schedule(regular.build()) == JobScheduler.RESULT_SUCCESS
        } catch (_: Throwable) {
            false
        }
    }

    private fun cancelJobScheduler(jobId: Int) {
        val ctx = appContext ?: return
        if (jobId == 0) return
        runCatching {
            ctx.getSystemService(JobScheduler::class.java)?.cancel(jobId)
        }
    }

    /** Runs a transfer for its job. Returns `true` when the job has to run again. */
    internal fun executeTransferSync(id: String, externalTask: RunningTask? = null): Boolean {
        val task = externalTask ?: RunningTask(id, byJob = true)
        running.putIfAbsent(id, task)?.ended?.await()
        val rec = synchronized(lock) {
            loadPersistedLocked()
            records[id]?.copy()
        }
        if (rec == null || !isActiveState(rec.state)) {
            endRun(task)
            return false
        }
        running[id] = task
        return runTransferBody(rec, task)
    }

    private fun runDirect(rec: Record, task: RunningTask) {
        task.hasJob = scheduleViaJobScheduler(rec)
        try {
            task.future = executor.submit {
                val again = runTransferBody(rec, task)
                if (task.hasJob && !again) cancelJobScheduler(rec.jobId)
            }
        } catch (t: Throwable) {
            endRun(task)
            if (!task.hasJob) failTransfer(rec.id, null, t.message ?: "transfer worker unavailable")
        }
    }

    private fun endRun(task: RunningTask) {
        running.remove(task.id, task)
        task.ended.countDown()
        if (closed.get() && running.isEmpty()) unregisterActiveManager(storeFile.absolutePath, this)
    }

    private fun partFileFor(id: String, filePath: String): File {
        val dest = File(filePath)
        val parent = dest.parentFile ?: storeDir
        val digest = MessageDigest.getInstance("SHA-256").digest(id.toByteArray(StandardCharsets.UTF_8))
        val hex = StringBuilder(24)
        for (i in 0 until 12) {
            val b = digest[i].toInt() and 0xFF
            hex.append("0123456789abcdef"[b ushr 4])
            hex.append("0123456789abcdef"[b and 0x0F])
        }
        return File(parent, ".exact-part-$hex")
    }

    private fun parseContentRangeTotal(conn: HttpURLConnection): Long? {
        val cr = conn.getHeaderField("Content-Range") ?: return null
        val slash = cr.lastIndexOf('/')
        if (slash < 0 || slash + 1 >= cr.length) return null
        val tail = cr.substring(slash + 1).trim()
        return if (tail == "*") null else tail.toLongOrNull()
    }

    private fun collectResponseHeaders(conn: HttpURLConnection): List<Pair<String, String>> {
        val out = ArrayList<Pair<String, String>>()
        val fields = conn.headerFields ?: return out
        for ((k, vals) in fields) {
            if (k == null || k.startsWith("X-Android-") || vals == null) continue
            for (v in vals) {
                if (v != null) out.add(k to v)
            }
        }
        return out
    }

    private fun readCappedBody(stream: InputStream?, cap: Int): ByteArray {
        if (stream == null) return ByteArray(0)
        val out = ByteArrayOutputStream()
        val buf = ByteArray(16 * 1024)
        stream.use { input ->
            while (out.size() < cap) {
                val want = minOf(buf.size, cap - out.size())
                val n = input.read(buf, 0, want)
                if (n < 0) break
                if (n > 0) out.write(buf, 0, n)
            }
        }
        return out.toByteArray()
    }

    private fun offline(): Boolean = runCatching {
        appContext!!.getSystemService(ConnectivityManager::class.java).activeNetwork == null
    }.getOrDefault(false)

    /** Returns `true` when a job has to go on with the transfer, which keeps its `.part`. */
    private fun runTransferBody(rec: Record, task: RunningTask): Boolean {
        val initialOrigin = originKeyOf(rec.url)
        val initialHost = runCatching { URL(rec.url).host.lowercase() }.getOrDefault("")
        val policy = TransferGrantPolicy.parse(rec.grants, initialHost)
        var currentUrl = rec.url
        var currentMethod = rec.method
        var currentHeaders = rec.headers
        var retryFreshWithoutRange = false

        try {
            var hop = 0
            while (true) {
                if (task.cancelled.get()) return false
                if (task.stopped.get()) return true

                val partFile = if (rec.direction == "download") partFileFor(rec.id, rec.filePath) else null
                var resumeOffset = 0L
                if (partFile != null && !retryFreshWithoutRange && partFile.isFile) {
                    val existingLen = partFile.length()
                    if (existingLen > 0L) resumeOffset = existingLen
                }

                val conn = URL(currentUrl).openConnection() as HttpURLConnection
                task.conn = conn
                conn.requestMethod = currentMethod
                conn.instanceFollowRedirects = false
                conn.useCaches = false
                conn.connectTimeout = 60_000
                conn.readTimeout = 60_000
                for ((k, v) in currentHeaders) {
                    conn.addRequestProperty(k, v)
                }
                if (rec.direction == "download" && resumeOffset > 0L) {
                    conn.setRequestProperty("Range", "bytes=$resumeOffset-")
                    val validator = rec.etag ?: rec.lastModified
                    if (!validator.isNullOrEmpty()) {
                        conn.setRequestProperty("If-Range", validator)
                    }
                }

                var uploadSent = 0L
                var uploadTotal = 0L
                if (rec.direction == "upload" && currentMethod !in setOf("GET", "HEAD")) {
                    val src = File(rec.filePath)
                    uploadTotal = src.length()
                    conn.doOutput = true
                    conn.setFixedLengthStreamingMode(uploadTotal)
                    var lastReported = 0L
                    var lastReportNs = System.nanoTime()
                    val buf = ByteArray(256 * 1024)
                    FileInputStream(src).use { input ->
                        conn.outputStream.use { out ->
                            while (uploadSent < uploadTotal && !task.cancelled.get() && !task.stopped.get()) {
                                val want = minOf(buf.size.toLong(), uploadTotal - uploadSent).toInt()
                                val n = input.read(buf, 0, want)
                                if (n < 0) throw IOException("unexpected EOF reading upload file")
                                if (n > 0) {
                                    out.write(buf, 0, n)
                                    uploadSent += n.toLong()
                                    val now = System.nanoTime()
                                    if (uploadSent - lastReported >= TRANSFER_PROGRESS_BYTES ||
                                        now - lastReportNs >= TRANSFER_PROGRESS_NS
                                    ) {
                                        lastReported = uploadSent
                                        lastReportNs = now
                                        updateProgress(rec.id, uploadSent, uploadTotal)
                                    }
                                }
                            }
                        }
                    }
                    if (task.cancelled.get()) return false
                    if (task.stopped.get()) return true
                }

                val status = conn.responseCode
                val respHeaders = collectResponseHeaders(conn)

                // Manual redirect loop enforcing grants, SSRF blocking, and cross-origin credential stripping.
                if (status in intArrayOf(301, 302, 303, 307, 308)) {
                    val loc = conn.getHeaderField("Location")
                    runCatching { (if (status in 200..399) conn.inputStream else conn.errorStream)?.close() }
                    if (loc.isNullOrBlank()) {
                        failTransfer(rec.id, status, "redirect missing Location header")
                        return false
                    }
                    if (hop >= TRANSFER_MAX_REDIRECTS) {
                        failTransfer(rec.id, status, "too many redirects")
                        return false
                    }
                    val nextUrl = URL(URL(currentUrl), loc).toString()
                    val denied = policy.checkRedirectUrl(nextUrl)
                    if (denied != null) {
                        failTransfer(rec.id, null, denied)
                        return false
                    }
                    if (originKeyOf(nextUrl) != originKeyOf(currentUrl) ||
                        originKeyOf(nextUrl) != initialOrigin
                    ) {
                        currentHeaders = currentHeaders.filterNot { (k, _) ->
                            k.equals("authorization", ignoreCase = true) ||
                                k.equals("cookie", ignoreCase = true) ||
                                k.equals("proxy-authorization", ignoreCase = true)
                        }
                    }
                    if (status == 303 || ((status == 301 || status == 302) && currentMethod == "POST")) {
                        if (rec.direction == "upload") {
                            failTransfer(rec.id, status, "upload redirect changed method to GET")
                            return false
                        }
                        currentMethod = "GET"
                    }
                    currentUrl = nextUrl
                    hop += 1
                    continue
                }

                if (rec.direction == "upload") {
                    val bodyStream = if (status in 200..399) conn.inputStream else conn.errorStream
                    val bodyBytes = runCatching { readCappedBody(bodyStream, TRANSFER_MAX_REPLY_BODY) }
                        .getOrDefault(ByteArray(0))
                    if (task.cancelled.get()) return false
                    if (task.stopped.get()) return true
                    val b64 = Base64.getEncoder().encodeToString(bodyBytes)
                    completeTransfer(rec.id, status, uploadSent, uploadTotal, respHeaders, b64)
                    return false
                }

                // Download path.
                if (status == 416 && resumeOffset > 0L && !retryFreshWithoutRange) {
                    runCatching { conn.errorStream?.close() }
                    partFile?.delete()
                    retryFreshWithoutRange = true
                    continue
                }

                if (status !in 200..299) {
                    runCatching { conn.errorStream?.close() }
                    partFile?.delete()
                    failTransfer(rec.id, status, "HTTP $status")
                    return false
                }

                val isResume = status == 206 && resumeOffset > 0L
                val contentLen = conn.contentLengthLong.takeIf { it >= 0L }
                val expectedTotal: Long? = if (isResume) {
                    parseContentRangeTotal(conn) ?: contentLen?.let { it + resumeOffset }
                } else {
                    contentLen
                }
                val etag = conn.getHeaderField("ETag")
                val lastMod = conn.getHeaderField("Last-Modified")
                if (etag != null || lastMod != null) {
                    rec.etag = etag
                    rec.lastModified = lastMod
                    synchronized(lock) {
                        loadPersistedLocked()
                        records[rec.id]?.let {
                            it.etag = etag
                            it.lastModified = lastMod
                            persistLocked()
                        }
                    }
                }

                val dest = File(rec.filePath)
                dest.parentFile?.mkdirs()
                val part = partFile!!
                var received = if (isResume) resumeOffset else 0L
                var lastReported = received
                var lastReportNs = System.nanoTime()
                val buf = ByteArray(64 * 1024)
                conn.inputStream.use { input ->
                    FileOutputStream(part, isResume).use { out ->
                        while (!task.cancelled.get() && !task.stopped.get()) {
                            val n = input.read(buf)
                            if (n < 0) break
                            if (n > 0) {
                                out.write(buf, 0, n)
                                received += n.toLong()
                                val now = System.nanoTime()
                                if (received - lastReported >= TRANSFER_PROGRESS_BYTES ||
                                    now - lastReportNs >= TRANSFER_PROGRESS_NS
                                ) {
                                    lastReported = received
                                    lastReportNs = now
                                    updateProgress(rec.id, received, expectedTotal)
                                }
                            }
                        }
                        out.flush()
                        runCatching { out.fd.sync() }
                    }
                }
                if (task.cancelled.get()) {
                    part.delete()
                    return false
                }
                if (task.stopped.get()) {
                    updateProgress(rec.id, received, expectedTotal, persist = true)
                    return true
                }
                if (expectedTotal != null && received != expectedTotal) {
                    throw IOException("truncated download: expected $expectedTotal bytes, got $received")
                }
                atomicMoveFile(part, dest)
                completeTransfer(rec.id, status, received, expectedTotal ?: received, respHeaders, null)
                return false
            }
        } catch (t: Throwable) {
            if (task.cancelled.get()) {
                if (rec.direction == "download") partFileFor(rec.id, rec.filePath).delete()
                return false
            }
            val saved = if (rec.direction == "download") partFileFor(rec.id, rec.filePath).length() else 0L
            // The system can freeze the app, and with it a run that no job holds open. The job then goes
            // on from the saved bytes, as it does when the network comes back.
            if (task.stopped.get() || task.hasJob && (offline() || !task.byJob && saved > 0L)) {
                if (saved > 0L) updateProgress(rec.id, saved, rec.bytesTotal, persist = true)
                return true
            }
            if (rec.direction == "download") partFileFor(rec.id, rec.filePath).delete()
            failTransfer(rec.id, null, t.message ?: t.javaClass.simpleName)
            return false
        } finally {
            task.conn = null
            endRun(task)
        }
    }

    private fun updateProgress(id: String, done: Long, total: Long?, persist: Boolean = false) {
        synchronized(lock) {
            if (persist) loadPersistedLocked()
            val rec = records[id] ?: return
            if (!isActiveState(rec.state)) return
            rec.bytesDone = done
            rec.bytesTotal = total
            rec.updatedAtMs = System.currentTimeMillis()
            if (persist) persistLocked()
        }
        emitUpdate(id, "progress", done, total, null, null, emptyList(), null)
    }

    private fun completeTransfer(
        id: String,
        status: Int,
        done: Long,
        total: Long?,
        responseHeaders: List<Pair<String, String>>,
        responseBodyBase64: String?,
    ) {
        synchronized(lock) {
            loadPersistedLocked()
            val rec = records[id] ?: return
            if (rec.state == "cancelled") return
            val now = System.currentTimeMillis()
            rec.state = "completed"
            rec.status = status
            rec.bytesDone = done
            rec.bytesTotal = total
            rec.updatedAtMs = now
            rec.headers = emptyList()
            rec.grants = ""
            rec.responseHeaders = responseHeaders
            rec.responseBodyBase64 = responseBodyBase64
            pruneTerminalLocked(now)
            persistLocked()
        }
        emitUpdate(id, "completed", done, total, status, null, responseHeaders, responseBodyBase64)
    }

    private fun failTransfer(id: String, status: Int?, message: String) {
        synchronized(lock) {
            loadPersistedLocked()
            val rec = records[id] ?: return
            if (rec.state == "cancelled") return
            val now = System.currentTimeMillis()
            rec.state = "failed"
            rec.status = status
            rec.error = message
            rec.updatedAtMs = now
            rec.headers = emptyList()
            rec.grants = ""
            pruneTerminalLocked(now)
            persistLocked()
        }
        emitUpdate(id, "failed", 0L, null, status, message, emptyList(), null)
    }

    private fun emitUpdateToSelf(payload: ByteArray) {
        if (mgrCtx == 0L || !acquireRef()) return
        try {
            onUpdate(mgrCtx, payload)
        } finally {
            releaseRef()
        }
    }

    private fun emitUpdate(
        id: String,
        kind: String,
        bytesDone: Long,
        bytesTotal: Long?,
        status: Int?,
        error: String?,
        responseHeaders: List<Pair<String, String>>,
        responseBodyBase64: String?,
    ) {
        val live = activeManagersFor(storeFile.absolutePath)
        if (live.isEmpty() && mgrCtx == 0L) return
        val sb = StringBuilder("{")
        sb.append("\"id\":").append(jsonStr(id))
        sb.append(",\"kind\":").append(jsonStr(kind))
        sb.append(",\"bytesDone\":").append(bytesDone)
        if (bytesTotal != null) sb.append(",\"bytesTotal\":").append(bytesTotal)
        if (status != null) sb.append(",\"status\":").append(status)
        if (error != null) sb.append(",\"error\":").append(jsonStr(error))
        if (responseHeaders.isNotEmpty()) {
            sb.append(",\"responseHeaders\":").append(encodeHeadersJson(responseHeaders))
        }
        if (responseBodyBase64 != null) {
            sb.append(",\"responseBodyBase64\":").append(jsonStr(responseBodyBase64))
        }
        sb.append('}')
        val payload = sb.toString().toByteArray(StandardCharsets.UTF_8)
        var deliveredSelf = false
        for (mgr in live) {
            if (mgr === this) deliveredSelf = true
            mgr.emitUpdateToSelf(payload)
        }
        if (!deliveredSelf && mgrCtx != 0L) {
            emitUpdateToSelf(payload)
        }
    }

    private fun isActiveState(state: String): Boolean = state == "queued" || state == "running"

    private fun reconcileOrphansLocked(): Boolean {
        val liveManagers = activeManagersFor(storeFile.absolutePath)
        val scheduler = runCatching { appContext?.getSystemService(JobScheduler::class.java) }.getOrNull()
        var changed = false
        val now = System.currentTimeMillis()
        for (rec in records.values) {
            if (!isActiveState(rec.state)) continue
            if (running.containsKey(rec.id)) continue
            if (liveManagers.any { it !== this && it.running.containsKey(rec.id) }) continue
            val pendingInScheduler = if (scheduler != null && rec.jobId != 0) {
                runCatching { scheduler.getPendingJob(rec.jobId) != null }.getOrDefault(false)
            } else {
                false
            }
            if (!pendingInScheduler) {
                rec.state = "failed"
                rec.error = "transfer interrupted before completion"
                rec.headers = emptyList()
                rec.grants = ""
                rec.updatedAtMs = now
                changed = true
            }
        }
        return changed
    }

    internal fun pruneTerminalLocked(nowMs: Long): Boolean {
        var changed = false
        val iter = records.entries.iterator()
        val terminal = ArrayList<Record>()
        while (iter.hasNext()) {
            val rec = iter.next().value
            if (!isActiveState(rec.state)) {
                if (nowMs - rec.updatedAtMs > TRANSFER_TTL_MS) {
                    iter.remove()
                    changed = true
                } else {
                    terminal.add(rec)
                }
            }
        }
        if (terminal.size > TRANSFER_MAX_FINISHED) {
            terminal.sortBy { it.updatedAtMs }
            val excess = terminal.size - TRANSFER_MAX_FINISHED
            for (i in 0 until excess) {
                if (records.remove(terminal[i].id) != null) changed = true
            }
        }
        return changed
    }

    /** Reads what the other managers of this store saved. A run of this manager knows its progress best. */
    private fun loadPersistedLocked() {
        if (!storeFile.isFile) return
        val text = runCatching { storeFile.readText(StandardCharsets.UTF_8) }.getOrNull() ?: return
        val mine = records.filterKeys(running::containsKey)
        records.clear()
        for (line in text.lineSequence()) {
            val trimmed = line.trimEnd('\r', '\n')
            if (trimmed.isEmpty()) continue
            if (trimmed.startsWith("#NEXT_JOB_ID=")) {
                val n = trimmed.substringAfter('=').toIntOrNull()
                if (n != null && n in TRANSFER_JOB_ID_BASE..TRANSFER_JOB_ID_MAX && n > nextJobId) {
                    nextJobId = n
                }
                continue
            }
            parseLineRecord(trimmed)?.let { rec ->
                records[rec.id] = mine[rec.id]?.takeIf { isActiveState(rec.state) } ?: rec
            }
        }
    }

    private fun persistLocked() {
        val tmp = File(storeDir, "exact-bg-transfers.json.tmp-${System.nanoTime()}-${Thread.currentThread().id}")
        val sb = StringBuilder()
        sb.append("#NEXT_JOB_ID=").append(nextJobId).append('\n')
        for (rec in records.values) {
            sb.append(encodeLineRecord(rec)).append('\n')
        }
        runCatching {
            FileOutputStream(tmp).use { out ->
                out.write(sb.toString().toByteArray(StandardCharsets.UTF_8))
                out.flush()
                runCatching { out.fd.sync() }
            }
            atomicMoveFile(tmp, storeFile)
        }.onFailure {
            tmp.delete()
        }
    }

    private fun encodeLineRecord(r: Record): String {
        val b64 = Base64.getEncoder()
        fun enc(s: String) = b64.encodeToString(s.toByteArray(StandardCharsets.UTF_8))
        fun encPairs(pairs: List<Pair<String, String>>) =
            pairs.joinToString(",") { "${enc(it.first)}:${enc(it.second)}" }
        val activeHdrs = if (isActiveState(r.state)) encPairs(r.headers) else ""
        val activeGrants = if (isActiveState(r.state) && r.grants.isNotEmpty()) enc(r.grants) else ""
        return listOf(
            enc(r.id),
            enc(r.direction),
            enc(r.method),
            enc(r.url),
            enc(r.filePath),
            enc(r.state),
            r.bytesDone.toString(),
            r.bytesTotal?.toString() ?: "",
            r.status?.toString() ?: "",
            r.error?.let(::enc) ?: "",
            activeHdrs,
            r.jobId.toString(),
            r.updatedAtMs.toString(),
            r.etag?.let(::enc) ?: "",
            r.lastModified?.let(::enc) ?: "",
            encPairs(r.responseHeaders),
            r.responseBodyBase64 ?: "",
            activeGrants,
            r.notifTitle?.let(::enc) ?: "",
            r.notifBody?.let(::enc) ?: "",
        ).joinToString("\t")
    }

    private fun parseLineRecord(line: String): Record? {
        val parts = line.split('\t')
        if (parts.size < 10) return null
        val dec = Base64.getDecoder()
        fun s(i: Int) = String(dec.decode(parts[i]), StandardCharsets.UTF_8)
        fun optStr(i: Int): String? =
            parts.getOrNull(i)?.takeIf { it.isNotEmpty() }?.let { String(dec.decode(it), StandardCharsets.UTF_8) }
        fun decPairs(raw: String): List<Pair<String, String>> {
            if (raw.isEmpty()) return emptyList()
            val out = ArrayList<Pair<String, String>>()
            for (pair in raw.split(',')) {
                val sep = pair.indexOf(':')
                if (sep > 0) {
                    out.add(
                        String(dec.decode(pair.substring(0, sep)), StandardCharsets.UTF_8) to
                            String(dec.decode(pair.substring(sep + 1)), StandardCharsets.UTF_8),
                    )
                }
            }
            return out
        }
        return runCatching {
            Record(
                id = s(0),
                direction = s(1),
                method = s(2),
                url = s(3),
                filePath = s(4),
                state = s(5),
                bytesDone = parts[6].toLongOrNull() ?: 0L,
                bytesTotal = parts[7].toLongOrNull(),
                status = parts[8].toIntOrNull(),
                error = optStr(9),
                headers = decPairs(parts.getOrNull(10).orEmpty()),
                jobId = parts.getOrNull(11)?.toIntOrNull() ?: 0,
                updatedAtMs = parts.getOrNull(12)?.toLongOrNull() ?: System.currentTimeMillis(),
                etag = optStr(13),
                lastModified = optStr(14),
                responseHeaders = decPairs(parts.getOrNull(15).orEmpty()),
                responseBodyBase64 = parts.getOrNull(16)?.takeIf { it.isNotEmpty() },
                grants = optStr(17).orEmpty(),
                notifTitle = optStr(18),
                notifBody = optStr(19),
            )
        }.getOrNull()
    }

    private fun encodeHeadersJson(headers: List<Pair<String, String>>): String {
        val sb = StringBuilder("[")
        headers.forEachIndexed { idx, (k, v) ->
            if (idx > 0) sb.append(',')
            sb.append('[').append(jsonStr(k)).append(',').append(jsonStr(v)).append(']')
        }
        sb.append(']')
        return sb.toString()
    }

    private fun encodeRecordJson(r: Record): String {
        val sb = StringBuilder("{")
        sb.append("\"id\":").append(jsonStr(r.id))
        sb.append(",\"direction\":").append(jsonStr(r.direction))
        sb.append(",\"url\":").append(jsonStr(r.url))
        sb.append(",\"filePath\":").append(jsonStr(r.filePath))
        sb.append(",\"state\":").append(jsonStr(r.state))
        sb.append(",\"bytesDone\":").append(r.bytesDone)
        if (r.bytesTotal != null) sb.append(",\"bytesTotal\":").append(r.bytesTotal)
        if (r.status != null) sb.append(",\"status\":").append(r.status)
        if (r.error != null) sb.append(",\"error\":").append(jsonStr(r.error!!))
        if (r.responseHeaders.isNotEmpty()) {
            sb.append(",\"responseHeaders\":").append(encodeHeadersJson(r.responseHeaders))
        }
        if (r.responseBodyBase64 != null) {
            sb.append(",\"responseBodyBase64\":").append(jsonStr(r.responseBodyBase64!!))
        }
        sb.append('}')
        return sb.toString()
    }

    private fun jsonStr(s: String): String {
        val sb = StringBuilder(s.length + 2).append('"')
        for (ch in s) {
            when (ch) {
                '"' -> sb.append("\\\"")
                '\\' -> sb.append("\\\\")
                '\n' -> sb.append("\\n")
                '\r' -> sb.append("\\r")
                '\t' -> sb.append("\\t")
                '\b' -> sb.append("\\b")
                '\u000C' -> sb.append("\\f")
                else -> if (ch.code < 0x20) sb.append(String.format("\\u%04x", ch.code)) else sb.append(ch)
            }
        }
        return sb.append('"').toString()
    }

    private fun encodeResult(ok: Boolean, text: String): ByteArray {
        val bytes = text.toByteArray(StandardCharsets.UTF_8)
        val out = ByteArray(1 + bytes.size)
        out[0] = if (ok) 1 else 0
        System.arraycopy(bytes, 0, out, 1, bytes.size)
        return out
    }

    private data class DecodedSpec(
        val id: String,
        val direction: String,
        val method: String,
        val url: String,
        val filePath: String,
        val headers: List<Pair<String, String>>,
        val notifTitle: String?,
        val notifBody: String?,
    )

    private fun decodeSpec(buf: ByteBuffer): DecodedSpec? {
        val slice = buf.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        fun readInt(): Int? = if (slice.remaining() >= 4) slice.int else null
        fun readStr(): String? {
            val len = readInt() ?: return null
            if (len < 0 || len > slice.remaining()) return null
            val b = ByteArray(len)
            slice.get(b)
            return String(b, StandardCharsets.UTF_8)
        }
        val id = readStr() ?: return null
        val direction = readStr() ?: return null
        val method = readStr() ?: return null
        val url = readStr() ?: return null
        val filePath = readStr() ?: return null
        val count = readInt() ?: return null
        val maxCount = slice.remaining() / 8
        if (count < 0 || count > maxCount) return null
        val headers = ArrayList<Pair<String, String>>(count)
        for (i in 0 until count) {
            val k = readStr() ?: return null
            val v = readStr() ?: return null
            headers.add(k to v)
        }
        var notifTitle: String? = null
        var notifBody: String? = null
        if (slice.remaining() > 0) {
            val flag = slice.get().toInt() and 0xFF
            if (flag == 1) {
                notifTitle = readStr() ?: return null
                notifBody = readStr()?.takeIf { it.isNotEmpty() }
            } else if (flag != 0) {
                return null
            }
        }
        return if (slice.remaining() == 0) {
            DecodedSpec(id, direction, method, url, filePath, headers, notifTitle, notifBody)
        } else {
            null
        }
    }

    companion object {
        private val activeManagers = ConcurrentHashMap<String, MutableSet<LibraryTransferManager>>()

        /** Every library of an app has a manager, and all of them write one file. */
        private val locks = ConcurrentHashMap<String, Any>()

        private fun lockOf(storePath: String): Any = locks.computeIfAbsent(storePath) { Any() }

        internal fun registerActiveManager(storePath: String, mgr: LibraryTransferManager) {
            activeManagers.compute(storePath) { _, existing ->
                val set = existing ?: ConcurrentHashMap.newKeySet()
                set.add(mgr)
                set
            }
        }

        internal fun unregisterActiveManager(storePath: String, mgr: LibraryTransferManager) {
            activeManagers.compute(storePath) { _, existing ->
                if (existing == null) return@compute null
                existing.remove(mgr)
                if (existing.isEmpty()) null else existing
            }
        }

        internal fun activeManagersFor(storePath: String): List<LibraryTransferManager> =
            activeManagers[storePath]?.toList().orEmpty()

        /** The manager that runs the transfer, or else any open one. */
        internal fun managerFor(storePath: String, id: String): LibraryTransferManager? =
            activeManagersFor(storePath).run {
                firstOrNull { it.running.containsKey(id) } ?: firstOrNull { !it.closed.get() }
            }
    }
}

internal class TransferGrantPolicy private constructor(
    private val hasExplicitGrants: Boolean,
    private val allowLocalNetwork: Boolean,
    private val rules: List<OriginRule>,
    private val initialLoopbackHost: String?,
) {
    private data class OriginRule(
        val scheme: String,
        val host: String,
        val wildcardSubdomain: Boolean,
        val port: Int,
        val pathPrefix: String,
    ) {
        fun matches(url: URL): Boolean {
            if (!url.protocol.equals(scheme, ignoreCase = true)) return false
            val uPort = if (url.port > 0) url.port else url.defaultPort
            if (port > 0 && uPort != port) return false
            val uHost = url.host.lowercase()
            val hostOk = if (wildcardSubdomain) {
                uHost.endsWith(".$host")
            } else {
                uHost == host
            }
            if (!hostOk) return false
            if (pathPrefix.isNotEmpty()) {
                val p = url.path.ifEmpty { "/" }
                if (!p.startsWith(pathPrefix)) return false
            }
            return true
        }
    }

    fun checkRedirectUrl(urlText: String): String? {
        val url = runCatching { URL(urlText) }.getOrNull()
            ?: return "invalid redirect URL: $urlText"
        val scheme = url.protocol.lowercase()
        if (scheme != "http" && scheme != "https") {
            return "redirect scheme `$scheme` is not allowed"
        }
        val host = url.host.lowercase()
        if (hasExplicitGrants) {
            if (rules.none { it.matches(url) }) {
                return "$urlText is outside net.fetch grants"
            }
        }
        val addrs = runCatching { InetAddress.getAllByName(host) }.getOrNull()
            ?: return "could not resolve redirect host `$host`"
        for (addr in addrs) {
            if (isCloudMetadataAddress(addr)) {
                return "redirect target $host resolves to blocked metadata address"
            }
            if (isLocalOrPrivateAddress(addr)) {
                val literalLocalAllowed = allowLocalNetwork ||
                    (initialLoopbackHost != null && host == initialLoopbackHost && addr.isLoopbackAddress) ||
                    (hasExplicitGrants && rules.any { !it.wildcardSubdomain && it.host == host && it.matches(url) })
                if (!literalLocalAllowed) {
                    return "redirect target $host resolves to private/local address without local-network grant"
                }
            }
        }
        return null
    }

    companion object {
        fun parse(grants: String, initialHost: String): TransferGrantPolicy {
            val rules = ArrayList<OriginRule>()
            var allowLocal = false
            var sawFetch = false
            for (raw in grants.lineSequence()) {
                val line = raw.trim()
                if (!line.startsWith("net.fetch")) continue
                val rest = line.removePrefix("net.fetch").trim()
                if (rest.isEmpty()) continue
                sawFetch = true
                if (rest == "local-network") {
                    allowLocal = true
                    continue
                }
                val token = rest.split(Regex("\\s+")).first()
                parseRule(token)?.let(rules::add)
            }
            val initialLoopback = if (initialHost == "127.0.0.1" || initialHost == "localhost" || initialHost == "::1" || initialHost == "[::1]") {
                initialHost
            } else {
                null
            }
            return TransferGrantPolicy(sawFetch, allowLocal, rules, initialLoopback)
        }

        private fun parseRule(pattern: String): OriginRule? {
            val schemeEnd = pattern.indexOf("://")
            if (schemeEnd <= 0) return null
            val scheme = pattern.substring(0, schemeEnd).lowercase()
            val after = pattern.substring(schemeEnd + 3)
            val slash = after.indexOf('/')
            val authority = if (slash >= 0) after.substring(0, slash) else after
            val rawPath = if (slash >= 0) after.substring(slash) else ""
            val pathPrefix = rawPath.removeSuffix("*")
            val wildcard = authority.startsWith("*.")
            val hostPort = if (wildcard) authority.substring(2) else authority
            val (host, port) = if (hostPort.startsWith("[")) {
                val end = hostPort.indexOf(']')
                if (end < 0) return null
                val h = hostPort.substring(0, end + 1).lowercase()
                val p = hostPort.substring(end + 1).removePrefix(":").toIntOrNull()
                    ?: if (scheme == "https") 443 else 80
                h to p
            } else {
                val colon = hostPort.lastIndexOf(':')
                if (colon > 0) {
                    hostPort.substring(0, colon).lowercase() to
                        (hostPort.substring(colon + 1).toIntOrNull() ?: return null)
                } else {
                    hostPort.lowercase() to (if (scheme == "https") 443 else 80)
                }
            }
            return OriginRule(scheme, host, wildcard, port, pathPrefix)
        }

        internal fun isCloudMetadataAddress(addr: InetAddress): Boolean {
            val b = addr.address
            if (addr is Inet4Address && b.size == 4) {
                val a0 = b[0].toInt() and 0xFF
                val a1 = b[1].toInt() and 0xFF
                val a2 = b[2].toInt() and 0xFF
                val a3 = b[3].toInt() and 0xFF
                if (a0 == 169 && a1 == 254 && ((a2 == 169 && a3 == 254) || (a2 == 170 && a3 == 2))) return true
                if (a0 == 100 && a1 == 100 && a2 == 100 && a3 == 200) return true
            } else if (addr is Inet6Address && b.size == 16) {
                // fd00:ec2::254 (AWS IMDSv2 IPv6)
                if ((b[0].toInt() and 0xFF) == 0xFD && b[1].toInt() == 0 &&
                    (b[2].toInt() and 0xFF) == 0x0E && (b[3].toInt() and 0xFF) == 0xC2 &&
                    (b[15].toInt() and 0xFF) == 0x54 && (b[14].toInt() and 0xFF) == 0x02
                ) return true
            }
            return false
        }

        internal fun isLocalOrPrivateAddress(addr: InetAddress): Boolean {
            if (addr.isAnyLocalAddress || addr.isLoopbackAddress || addr.isLinkLocalAddress ||
                addr.isSiteLocalAddress || addr.isMulticastAddress
            ) return true
            val b = addr.address
            if (addr is Inet4Address && b.size == 4) {
                val a0 = b[0].toInt() and 0xFF
                val a1 = b[1].toInt() and 0xFF
                if (a0 == 0 || a0 == 10 || a0 == 127) return true
                if (a0 == 100 && a1 in 64..127) return true
                if (a0 == 169 && a1 == 254) return true
                if (a0 == 172 && a1 in 16..31) return true
                if (a0 == 192 && a1 == 168) return true
            } else if (addr is Inet6Address && b.size == 16) {
                val a0 = b[0].toInt() and 0xFF
                if ((a0 and 0xFE) == 0xFC) return true // fc00::/7 ULA
                if (a0 == 0xFE && (b[1].toInt() and 0xC0) == 0x80) return true // fe80::/10
            }
            return false
        }
    }
}

/** Android `JobService` running persisted background HTTP transfers across app suspension. */
class LibraryTransferService : JobService() {
    private class ActiveJob(
        val id: String,
        val mgr: LibraryTransferManager,
        val task: LibraryTransferManager.RunningTask,
        val thread: Thread,
    )

    private val jobs = ConcurrentHashMap<Int, ActiveJob>()

    private fun attachUidtNotification(params: JobParameters, title: String, body: String?) {
        if (Build.VERSION.SDK_INT < 34) return
        runCatching {
            val nm = getSystemService(NotificationManager::class.java)
            if (nm != null && nm.getNotificationChannel(TRANSFER_CHANNEL_ID) == null) {
                nm.createNotificationChannel(
                    NotificationChannel(
                        TRANSFER_CHANNEL_ID,
                        "Transfers",
                        NotificationManager.IMPORTANCE_LOW,
                    ),
                )
            }
            val builder = Notification.Builder(this, TRANSFER_CHANNEL_ID)
                .setContentTitle(title)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setOngoing(true)
            if (!body.isNullOrEmpty()) builder.setContentText(body)
            setNotification(
                params,
                params.jobId,
                builder.build(),
                JOB_END_NOTIFICATION_POLICY_REMOVE,
            )
        }
    }

    override fun onStartJob(params: JobParameters): Boolean {
        val storePath = params.extras.getString("store_dir") ?: return false
        val id = params.extras.getString("transfer_id") ?: return false
        val notifTitle = params.extras.getString("notif_title")
        val notifBody = params.extras.getString("notif_body")
        if (notifTitle != null) {
            attachUidtNotification(params, notifTitle, notifBody)
        }
        val storeDir = File(storePath)
        val existingMgr =
            LibraryTransferManager.managerFor(File(storeDir, "exact-bg-transfers.json").absolutePath, id)
        val createdHeadless = existingMgr == null
        val mgr = existingMgr ?: LibraryTransferManager(storeDir, applicationContext)
        val task = LibraryTransferManager.RunningTask(id, byJob = true)
        val t = Thread({
            var needsReschedule = false
            try {
                needsReschedule = mgr.executeTransferSync(id, task)
            } finally {
                jobs.remove(params.jobId)
                if (createdHeadless) mgr.close()
                jobFinished(params, needsReschedule)
            }
        }, "ExactTransferJob-$id").apply { isDaemon = true }
        jobs[params.jobId] = ActiveJob(id, mgr, task, t)
        t.start()
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        val active = jobs.remove(params.jobId) ?: return false
        active.task.stopped.set(true)
        active.mgr.stopForReschedule(active.id, active.task)
        return true
    }

    override fun onDestroy() {
        for ((_, active) in jobs.entries.toList()) {
            active.task.stopped.set(true)
            active.mgr.stopForReschedule(active.id, active.task)
        }
        jobs.clear()
        super.onDestroy()
    }
}

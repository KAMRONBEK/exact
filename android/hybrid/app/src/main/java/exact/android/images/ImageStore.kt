package exact.android.images

import android.content.ComponentCallbacks2
import android.content.Context
import android.content.res.AssetFileDescriptor
import android.content.res.AssetManager
import android.graphics.Bitmap
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.os.Build
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.util.LruCache
import android.util.Size
import exact.android.*
import java.io.IOException
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.PriorityBlockingQueue
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.abs

/** How many pictures a start decodes before a scene names them. */
private const val MOST_EXPECTED = 16

/** An image is decoded for at most this many pixels of its box on a side. */

data class ImageCacheKey(
    val url: String,
    val bucketW: Int,
    val bucketH: Int,
    /** As [imageFit] returns it. */
    val fit: Int,
)

data class ImageDemandSpec(
    val url: String,
    val widthPx: Int,
    val heightPx: Int,
    val fit: Int,
    var priority: Int,
) : ImageSizeTarget() {
    /** How far from the screen its nearest box is, in CSS pixels. */
    var away = 0f
    /** Whether a scroll can soon show it. */
    var isNear = true
    /** Whether it is decoded. The store only downloads what is far away, and what its cache has no room for. */
    internal var decodes = true
}

/**
 * Prioritized, decoupled Android image pipeline with size-bucketed RAM LRU, `onTrimMemory`
 * eviction, scene-commit prefetch, per-URL cancellation, persistent `ImageDiskCache`, and
 * safe `ImageDecoder` (`ALLOCATOR_SOFTWARE` + `MEMORY_SIZE_POLICY_LOW_RAM`) (`LLP 1240.003` D3).
 */
class ImageStore(
    context: Context,
    private val assets: AssetManager,
    private val transport: HttpTransport,
    private val address: (String) -> String,
    private val onBatchReady: () -> Unit,
) : ImageSizeHost() {
    // The uniform renderer needs room for more: [isUnscaled] keeps more pixels, and each takes 4 bytes, not 2.
    private val maxRamBytes = (if (UNIFORM) 2 else 1) * (Runtime.getRuntime().maxMemory() / 8L)
        .coerceIn(12L * 1024L * 1024L, 32L * 1024L * 1024L)
        .toInt()
    // The canvas draws from the LRU. A no-store image or a key too large to retain
    // belongs only to its live scene.
    private val liveKeys = HashSet<ImageCacheKey>()
    /** The revision of the scene whose pictures are all here, or only downloaded where that is enough, or -1. */
    @Volatile private var complete = -1L
    /** Where the scene was scrolled to when some of its pictures had no room, or null if all had. */
    private var chosenAt: Float? = null
    /** How many bytes the pixels take of each picture of the scene that was downloaded, or 0 if that is not known. */
    private val loaded = ConcurrentHashMap<String, Int>()
    /** Those of the scene that [follow] can take, or null if the whole scene has to be looked at. */
    internal var boxes: PictureBoxes? = null
    /** What the cache dropped. Where the host draws the page, nothing takes it from here, so this does not keep it. */
    private val dropped = ConcurrentLinkedQueue<Pair<String, WeakReference<Bitmap>>>()
    /** What [getUnlessGiven] finds, during [looking]. */
    private var seen: Map<ImageCacheKey, Decoded> = emptyMap()
    private val cache = object : LruCache<ImageCacheKey, Decoded>(maxRamBytes) {
        override fun sizeOf(key: ImageCacheKey, value: Decoded): Int {
            val pixels = value.bitmap.allocationByteCount
            // Of the decoded sources, only data URLs can start with a space, d or D.
            if (IMAGE_DATA && key.url[0] in " dD" && key !in liveKeys) {
                return pixels + key.url.length
            }
            return pixels
        }
        override fun entryRemoved(evicted: Boolean, key: ImageCacheKey, oldValue: Decoded, newValue: Decoded?) {
            if (newValue == null) complete = -1L
            if (evicted) liveKeys.remove(key)
            if (UNIFORM && newValue == null && !oldValue.isGiven) dropped.add(key.url to WeakReference(oldValue.bitmap))
            appImages.forget(key, oldValue)
        }
    }
    internal var pictures: SourcePictures? = null
    private val decoder = pictureDecoder()
    private val diskCache = ImageDiskCache(context.cacheDir)
    private val appImages = AppImages<ImageCacheKey, Decoded>(
        AppFiles.forApp(context.filesDir, context.cacheDir),
    ) { it.url }
    private val deliveredInSession = ConcurrentHashMap.newKeySet<String>()
    /** Those of them that can be another picture when they are decoded again. */
    private val changing = ConcurrentHashMap.newKeySet<String>()
    private val failures = FailureHistory()
    private val pendingUrls = ConcurrentLinkedQueue<String>()
    private val notifyScheduled = AtomicBoolean(false)
    private val seqGen = AtomicLong(0L)
    private val shutdown = AtomicBoolean(false)
    private val poolLock = Any()
    /** What [expect] asked for, until a scene says what it needs. */
    @Volatile private var expected: ArrayList<ImageCacheKey>? = null
    private val expecting = Any()
    /** The pictures of the first scene that are on the screen, until they are kept for the next start. */
    private var first: List<ImageCacheKey>? = null

    internal class Flight(
        val url: String,
        val demands: LinkedHashMap<ImageCacheKey, Int> = LinkedHashMap(),
        @Volatile var handle: HttpCallHandle? = null,
        @Volatile var cancelled: Boolean = false,
        var completed: Boolean = false,
        private var isExpected: Boolean = false,
    ) : FlightTargets() {
        private val headers = HashSet<ImageCacheKey>()
        private var handleHop = 0

        /** Takes the demands for no more than what the header of the file says. */
        fun takeHeaders(): List<ImageCacheKey> = synchronized(this) {
            headers.toList().also { headers.clear() }
        }

        /** Ends this flight if only [expect] asked for it, which downloads nothing. Returns whether it did. */
        fun endExpected(): Boolean = synchronized(this) {
            if (isExpected) cancelled = true
            isExpected
        }

        /** Attach a demand if this flight is still open; returns false once cancelled or completed. */
        fun addDemand(
            key: ImageCacheKey,
            priority: Int,
            spec: ImageDemandSpec? = null,
            expects: Boolean = false,
        ): Boolean = synchronized(this) {
            if (cancelled || completed) return false
            if (!expects) isExpected = false
            if (IMAGE_EVENTS) listen(spec)
            if (spec?.decodes == false) {
                headers.add(key)
                return true
            }
            val prev = demands[key]
            demands[key] = if (prev != null) maxOf(prev, priority) else priority
            true
        }

        /** Claim the next pending demand not yet in [processed], or mark the flight completed when drained. */
        fun nextUnprocessedOrComplete(processed: Set<ImageCacheKey>): ImageCacheKey? = synchronized(this) {
            if (cancelled) {
                completed = true
                return null
            }
            for (k in demands.keys) {
                if (!processed.contains(k)) return k
            }
            completed = true
            null
        }

        /** Install network handle atomically; cancels it immediately if flight was already cancelled. */
        fun installHandle(newHandle: HttpCallHandle, hop: Int = 0): Boolean {
            val cancelNow = synchronized(this) {
                if (cancelled || completed) {
                    true
                } else {
                    // A redirect can be followed before the first request has returned its handle.
                    if (hop >= handleHop) {
                        handle = newHandle
                        handleHop = hop
                    }
                    false
                }
            }
            if (cancelNow) {
                try {
                    newHandle.cancel()
                } catch (_: Throwable) {
                }
                return false
            }
            return true
        }

        /** Cancel flight and return any installed handle to cancel outside the lock. */
        fun cancel(): HttpCallHandle? = synchronized(this) {
            cancelled = true
            val h = handle
            handle = null
            h
        }
    }

    private val flights = ConcurrentHashMap<String, Flight>()
    private val revalidations = ConcurrentHashMap<Long, HttpCallHandle>()

    private class DecodeTask(
        val priority: Int,
        val seq: Long,
        val block: () -> Unit,
    ) : Runnable, Comparable<DecodeTask> {
        override fun run() = block()
        override fun compareTo(other: DecodeTask): Int {
            val p = other.priority.compareTo(priority)
            return if (p != 0) p else other.seq.compareTo(seq) // LIFO within equal priority
        }
    }

    private val decodeWorkers = (Runtime.getRuntime().availableProcessors() / 2).coerceIn(2, 4)
    private val decodePool = ThreadPoolExecutor(
        decodeWorkers,
        decodeWorkers,
        30L,
        TimeUnit.SECONDS,
        PriorityBlockingQueue(),
    ) { r ->
        Thread(r, "ExactImageDecode").apply { isDaemon = true }
    }.apply {
        allowCoreThreadTimeOut(true)
    }
    private val lookupPool = ThreadPoolExecutor(
        4,
        4,
        15L,
        TimeUnit.SECONDS,
        PriorityBlockingQueue(),
    ) { r ->
        Thread(r, "ExactImgLookup").apply { isDaemon = true }
    }.apply {
        allowCoreThreadTimeOut(true)
    }

    private val acceptHeader: String = if (Build.VERSION.SDK_INT >= 31) {
        "image/avif,image/webp,image/png,image/jpeg,*/*;q=0.8"
    } else {
        "image/webp,image/png,image/jpeg,*/*;q=0.8"
    }

    /**
     * Decodes the pictures that the last start had on the screen first, while the engine makes the page of this one, which
     * most often shows them too. It takes only what is stored and needs no question to the server.
     */
    fun expect() {
        expected = ArrayList()
        enqueueLookup(HTTP_PRIORITY_HIGH) {
            for (key in diskCache.first()) synchronized(expecting) {
                (expected ?: return@enqueueLookup).add(key)
                requestIfNeeded(key, HTTP_PRIORITY_HIGH, null, expects = true)
            }
        }
    }

    /** Lets go of what was expected and is not in the first scene, and notes what the next start can expect. */
    private fun begin(specs: List<ImageDemandSpec>) {
        if (expected == null) return
        val before = synchronized(expecting) { expected.also { expected = null } }.orEmpty()
        // The scene finds those that are here.
        pendingUrls.clear()
        val wanted = if (before.isEmpty()) emptySet() else specs.mapTo(HashSet(), ::keyOf)
        for (key in before) if (key !in wanted) {
            flights.remove(key.url)?.cancel()?.cancel()
            cache.remove(key)
            // No scene has shown it, so its age still counts.
            deliveredInSession.remove(key.url)
        }
        // By their boxes one as large as the screen has room, and two have not.
        var left = maxRamBytes / 2
        first = specs.filter { it.away == 0f && it.widthPx > 0 && it.heightPx > 0 && it.fit and FIT_MASK != FIT_NONE }
            .filter { it.url.startsWith("http") || bundledAssetPath(it.url) != null }
            .distinctBy(::keyOf)
            .take(MOST_EXPECTED)
            .takeWhile {
                left -= room(it)
                left >= 0
            }
            .map(::keyOf)
    }

    /** Keeps the pictures of the first scene for the next start. By now they are most likely stored. */
    private fun keepFirst() {
        first?.let(diskCache::keepFirst)
        first = null
    }

    fun drainReadyUrls(out: MutableList<String>) {
        notifyScheduled.set(false)
        while (true) {
            val url = pendingUrls.poll() ?: break
            out.add(url)
        }
        if (IMAGE_SIZES && !shutdown.get()) sizes?.flush()
        if (IMAGE_EVENTS && !shutdown.get()) flushTargets()
    }

    private fun scheduleBatch() {
        // There is no scene yet to show it.
        if (expected != null) return
        if (notifyScheduled.compareAndSet(false, true)) onBatchReady()
    }

    fun onTrimMemory(level: Int) = synchronized(cache) {
        if (level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) keepFirst()
        when {
            level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN ||
                level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL ->
                if (UNIFORM) cache.snapshot().forEach { (key, it) -> if (!it.isGiven) cache.remove(key) } else cache.evictAll()
            level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW -> cache.trimToSize(maxRamBytes / 2)
            else -> Unit
        }
    }

    /**
     * Whether [syncSceneNodes] would find each picture of this revision here again. [scrolled] is how far all is
     * scrolled, in steps after which other pictures can be the nearest.
     */
    fun hasAll(revision: Long, scrolled: Float) =
        complete == revision && chosenAt.let { it == null || abs(scrolled - it) < 1f }

    /**
     * Trigger prefetch/fetches directly from committed scene delta nodes and cancel retired URLs. [revision] is the
     * scene's if [liveSpecs] has every image that it can show, or else -1. Returns whether those far away are all downloaded.
     */
    fun syncSceneNodes(liveSpecs: List<ImageDemandSpec>, revision: Long, scrolled: Float = 0f): Boolean {
        if (shutdown.get()) return false
        begin(liveSpecs)
        complete = revision
        val specs = farthestFirst(liveSpecs)
        chosenAt = if (choose(specs)) null else scrolled
        if (IMAGE_EVENTS && beginTargets()) scheduleBatch()
        val liveUrls = liveSpecs.mapTo(HashSet(liveSpecs.size)) { it.url }
        val it = flights.entries.iterator()
        while (it.hasNext()) {
            val (url, flight) = it.next()
            if (!liveUrls.contains(url)) {
                it.remove()
                flight.cancel()?.cancel()
            }
        }
        synchronized(cache) {
            liveKeys.removeAll { key ->
                if (key.url in liveUrls) return@removeAll false
                cache.remove(key)
                true
            }
        }
        // A file missing on the previous mount may be present for this one.
        appImages.sync(liveUrls)
        loaded.keys.retainAll(liveUrls)
        if (IMAGE_DATA) failures.pruneInline(liveUrls)
        if (IMAGE_SIZES) sizes?.beginScene(liveUrls)
        var isKnown = true
        for (spec in specs) {
            if (spec.url.isEmpty()) continue
            val key = if (spec.url.startsWith("exact-vec:")) {
                null
            } else {
                keyOf(spec)
            }
            if (IMAGE_EVENTS && demandTarget(spec, key)) scheduleBatch()
            if (key == null) {
                if (IMAGE_EVENTS && reportCached(spec, true)) scheduleBatch()
                continue
            }
            if (IMAGE_SIZES && spec.measureId != 0) sizes?.demand(spec.measureId, key)
            if (!request(spec, key) && !spec.isNear) isKnown = false
        }
        if (IMAGE_SIZES && sizes?.endScene() == true) scheduleBatch()
        if (notifyScheduled.get()) complete = -1L
        return isKnown
    }

    /** Does what is left to do after a scroll, if [syncSceneNodes] returned true for these [specs]: only near ones can lack something. */
    fun follow(specs: List<ImageDemandSpec>, revision: Long, scrolled: Float) {
        if (shutdown.get()) return
        complete = revision
        val near = farthestFirst(specs.filter { it.isNear && !it.url.startsWith("exact-vec:") })
        choose(near)
        chosenAt = scrolled
        for (spec in near) request(spec, keyOf(spec))
        if (notifyScheduled.get()) complete = -1L
    }

    /** Of equal priority the last one asked for is first, and the cache drops first what was asked for first. */
    private fun farthestFirst(specs: List<ImageDemandSpec>) = specs.sortedWith { a, b -> b.away.compareTo(a.away) }

    private fun request(spec: ImageDemandSpec, key: ImageCacheKey): Boolean {
        val isHere = requestIfNeeded(key, if (spec.decodes) spec.priority else HTTP_PRIORITY_LOW, spec)
        if (!isHere) complete = -1L
        return isHere
    }

    /**
     * Chooses the near pictures that the cache has room for, the nearest first, and returns whether these and those that are
     * decoded already are all. Without this each decoded picture of a long page drops another one of it, which is then
     * decoded again, without end.
     */
    private fun choose(specs: List<ImageDemandSpec>): Boolean {
        // What is on the screen needs its pixels at the same time.
        val shown = specs.sumOf { if (it.away == 0f) room(it).toLong() else 0L }.coerceIn(maxRamBytes.toLong(), Int.MAX_VALUE.toLong())
        if (shown > maxRamBytes || cache.maxSize() > maxRamBytes) cache.resize(shown.toInt())
        var left = shown
        for (spec in specs.asReversed()) {
            val room = room(spec)
            spec.decodes = room <= left && (spec.isNear || room == 0 || cache.get(keyOf(spec)) != null)
            if (spec.decodes) left -= room
        }
        return specs.all { it.decodes }
    }

    /** How many bytes the pixels of a picture take, as far as that is known. */
    private fun room(spec: ImageDemandSpec): Int = when {
        // The scene holds these itself.
        spec.url.startsWith("app:/") || spec.url.startsWith("exact-vec:") -> 0
        spec.widthPx <= 0 || spec.heightPx <= 0 -> 0
        else -> loaded[spec.url]?.takeIf { it > 0 } ?: (bucket(spec.widthPx) * bucket(spec.heightPx) * 4 * if (UNIFORM) 2 else 1)
    }

    /** Names each picture that the cache had no room for, and drops its pixels if [free] says that nothing reads them. */
    fun evicted(free: (String) -> Boolean) {
        while (true) {
            val (url, bitmap) = dropped.poll() ?: return
            // The garbage collector would wait, as it does not count the memory of the pixels.
            if (free(url)) bitmap.get()?.let { letGo(url, it) }
        }
    }

    private fun letGo(url: String, bitmap: Bitmap) {
        // The scene can still have a file of the app.
        if (UNIFORM && !url.startsWith("app:/")) decoder.takeBack(bitmap) else bitmap.recycle()
    }

    /** Lets go of memory that only the next pictures could use. */
    fun rest() {
        if (UNIFORM) decoder.rest()
    }

    /** Drops the pixels of the pictures of [url], which the uniform renderer has, if they can be decoded again. */
    fun give(url: String): Unit = synchronized(cache) {
        if (!UNIFORM || url !in deliveredInSession && bundledAssetPath(url) == null) return
        for ((key, image) in cache.snapshot()) {
            if (key.url != url || key in liveKeys || image.isGiven) continue
            cache.put(key, image.given())
            // The garbage collector does not count the memory of the pixels.
            letGo(url, image.bitmap)
        }
    }

    /** Whether [url] is the same picture when the scene names it again. A file of the app can be another by then. */
    fun stays(url: String) = url in deliveredInSession && url !in changing || bundledAssetPath(url) != null

    /** Drops every size of [url], which no scene shows again. */
    fun forget(url: String) {
        // A decode publishes under the flight's lock, so nothing arrives after this.
        flights.remove(url)?.cancel()
        deliveredInSession.remove(url)
        synchronized(cache) {
            for (key in cache.snapshot().keys) if (key.url == url) cache.remove(key)
        }
    }

    /** Has [url] decoded again when it is next asked for. */
    fun takeBack(url: String) = synchronized(cache) {
        for ((key, image) in cache.snapshot()) if (key.url == url && image.isGiven) cache.remove(key)
    }

    /** Non-blocking draw-time lookup (falls back to triggering a load only on dynamic size changes). */
    fun getOrFetch(url: String, reqWidthPx: Int, reqHeightPx: Int, fit: Int = 0): Bitmap? {
        val key = cacheKey(url, reqWidthPx, reqHeightPx, fit)
        if (UNIFORM && cache.get(key)?.isGiven == true) cache.remove(key)
        return find(key).also { if (UNIFORM && it != null) decoder.draws(it) }
    }

    /** Runs [block], in which [getUnlessGiven] leaves the order in which the cache drops pictures as it is. */
    fun looking(block: () -> Unit) {
        seen = cache.snapshot()
        block()
        seen = emptyMap()
    }

    /** The picture if it is here and the uniform renderer does not have its pixels. [asks] requests one that is not here. */
    fun getUnlessGiven(url: String, reqWidthPx: Int, reqHeightPx: Int, fit: Int, asks: Boolean): Bitmap? {
        val key = cacheKey(url, reqWidthPx, reqHeightPx, fit)
        val here = if (url.startsWith("app:/")) appImages[key] else seen[key]
        return if (here == null && asks) find(key) else here?.takeIf { !it.isGiven }?.bitmap
    }

    private fun find(key: ImageCacheKey): Bitmap? {
        val appFile = key.url.startsWith("app:/")
        (if (appFile) appImages[key] else cache.get(key))?.let { return it.bitmap }
        requestIfNeeded(key, HTTP_PRIORITY_HIGH, null)
        return if (appFile) appImages[key]?.bitmap else null
    }

    /** Returns whether the picture is here. */
    private fun requestIfNeeded(
        key: ImageCacheKey,
        priority: Int,
        spec: ImageDemandSpec?,
        expects: Boolean = false,
    ): Boolean {
        val url = key.url
        val isHttp = url.startsWith("http://") || url.startsWith("https://")
        val appFile = url.startsWith("app:/")
        val assetPath: String?
        // The answer of a source is in memory only, and the disk cache never sees it.
        val answered: ByteArray?
        val flight: Flight
        while (true) {
            if (shutdown.get()) return false
            // Only the UI starts flights, and [expect] before it. Observe the flight before reading its results
            // so a worker finishing during this lookup forces a fresh check below.
            val existing = flights[url]
            if (spec?.decodes == false && loaded.containsKey(url)) {
                if (IMAGE_SIZES) sizes?.again(key)
                if (IMAGE_EVENTS && reportCached(spec, true)) scheduleBatch()
                return true
            }
            if (appFile && appImages.wanted(key)) {
                cache.get(key)?.let { if (!appImages.back(key, it)) cache.remove(key) }
            }
            if (appFile && !appImages.wanted(key)) {
                val hit = appImages[key]
                if (IMAGE_SIZES && hit != null) sizes?.decoded(key, hit)
                if (IMAGE_EVENTS && reportCached(spec, hit != null)) scheduleBatch()
                return hit != null
            }
            val hit = if (appFile) null else cache.get(key)
            if (IMAGE_SIZES && hit != null) sizes?.decoded(key, hit)
            val path = if (hit != null || isHttp || appFile) null else bundledAssetPath(url)
            val file = if (SOURCE_PICTURES && hit == null) pictures?.bytes(url) else null
            val failed = !appFile && hit == null &&
                ((!isHttp && path == null && file == null && (!IMAGE_DATA || imageDataHeader(url) == null)) ||
                    failures.suppressed(key, SystemClock.uptimeMillis()))
            if (hit != null || failed) {
                if (IMAGE_EVENTS && reportCached(spec, hit != null)) scheduleBatch()
                return hit != null
            }
            if (existing != null) {
                if (existing.addDemand(key, priority, spec, expects)) return false
                flights.remove(url, existing)
                continue
            }
            val candidate = Flight(url, isExpected = expects)
            candidate.addDemand(key, priority, spec, expects)
            if (flights.putIfAbsent(url, candidate) == null) {
                assetPath = path
                answered = file
                flight = candidate
                break
            }
        }

        if (!isHttp) {
            if (!enqueueDecode(priority) {
                    try {
                        if (appFile) {
                            loadAppImages(flight)
                        } else if (!flight.cancelled && !shutdown.get()) {
                            decodeAndDeliverAll(flight, Encoded(answered, assetPath), null, null)
                        }
                    } finally {
                        flight.cancel()
                        flights.remove(url, flight)
                    }
                }
            ) {
                flight.cancel()
                flights.remove(url, flight)
            }
            return false
        }

        // Check persistent encoded disk cache on a dedicated lookup pool so CPU image decodes
        // never head-of-line block dispatching network fetches for cache misses!
        if (!enqueueLookup(priority) {
                if (flight.cancelled || shutdown.get()) {
                    flight.cancel()
                    flights.remove(url, flight)
                    return@enqueueLookup
                }
                val diskEntry = diskCache.get(url)
                if (diskEntry != null) {
                    val now = System.currentTimeMillis()
                    val state = diskCache.freshness(diskEntry.meta, now, deliveredInSession.contains(url))
                    when (state) {
                        ImageDiskCache.Freshness.FRESH -> {
                            decodeStored(flight, priority, diskEntry)
                            return@enqueueLookup
                        }
                        ImageDiskCache.Freshness.STALE_WHILE_REVALIDATE -> {
                            if (flight.endExpected()) {
                                flights.remove(url, flight)
                                return@enqueueLookup
                            }
                            decodeStored(flight, priority, diskEntry)
                            revalidateBackground(url, diskEntry)
                            return@enqueueLookup
                        }
                        ImageDiskCache.Freshness.REVALIDATE -> {
                            startNetworkFetch(flight, priority, diskEntry)
                            return@enqueueLookup
                        }
                        ImageDiskCache.Freshness.EXPIRED -> {}
                    }
                }
                startNetworkFetch(flight, priority, null)
            }
        ) {
            flight.cancel()
            flights.remove(url, flight)
        }
        return false
    }

    private fun decodeStored(flight: Flight, priority: Int, stored: ImageDiskCache.CachedEntry) {
        if (enqueueDecode(priority) {
                // The cache can have dropped the file while the picture waited for its turn.
                if (!stored.isKept) {
                    startNetworkFetch(flight, priority, null)
                    return@enqueueDecode
                }
                try {
                    if (!flight.cancelled && !shutdown.get()) decodeAndDeliverAll(flight, Encoded(kept = stored), null, null)
                } finally {
                    flight.cancel()
                    flights.remove(flight.url, flight)
                }
            }
        ) return
        flight.cancel()
        flights.remove(flight.url, flight)
    }

    private fun failFetch(flight: Flight, status: Int) {
        val notify = synchronized(flight) {
            if (flight.cancelled || shutdown.get() || flights[flight.url] !== flight) return
            failures.transport(flight.url, status, SystemClock.uptimeMillis())
            val completed = IMAGE_EVENTS && finishFlight(flight)
            flight.cancel()
            completed
        }
        flights.remove(flight.url, flight)
        if (notify) scheduleBatch()
    }

    /**
     * Fetches again from [next] when it is an `https` address and [hop], from 1, is at most 5
     * (LLP 1240.003 D1). Such a picture is not stored, as [Flight.url] can lead to another next time.
     */
    private fun follow(flight: Flight, priority: Int, next: String?, hop: Int): Boolean {
        if (hop > 5 || next == null || !isPictureDestination(next)) return false
        val target = address(next)
        if (target != next && !isPictureDestination(target)) return false
        startNetworkFetch(flight, priority, null, target, hop)
        return true
    }

    private fun isPictureDestination(url: String) =
        url.startsWith("https://", ignoreCase = true) && isValidHttpRequestUrl(url)

    private fun startNetworkFetch(
        flight: Flight,
        priority: Int,
        revalidating: ImageDiskCache.CachedEntry?,
        next: String? = null,
        hop: Int = 0,
    ) {
        if (flight.endExpected() || flight.cancelled || shutdown.get()) {
            flight.cancel()
            flights.remove(flight.url, flight)
            return
        }
        val headers = ArrayList<Pair<String, String>>(3)
        headers.add("Accept" to acceptHeader)
        if (revalidating != null) {
            revalidating.meta.etag?.let { headers.add("If-None-Match" to it) }
            revalidating.meta.lastModified?.let { headers.add("If-Modified-Since" to it) }
        }
        val handle = try {
            transport.execute(
                id = 0L,
                method = "GET",
                url = next ?: address(flight.url),
                headers = headers,
                body = ByteArray(0),
                maxBytes = IMAGE_BODY_CEILING_BYTES,
                priority = priority,
            ) { reply ->
                if (flight.cancelled || shutdown.get()) {
                    flight.cancel()
                    flights.remove(flight.url, flight)
                    return@execute
                }
                if (reply.status == 304 && revalidating != null) {
                    // These headers can forbid to keep the file.
                    val bytes = revalidating.read(unchanged = true)
                        ?: return@execute startNetworkFetch(flight, priority, null)
                    diskCache.refreshMetadataAsync(flight.url, revalidating, reply.headers)
                    if (!enqueueDecode(priority) {
                            try {
                                if (!flight.cancelled && !shutdown.get()) {
                                    decodeAndDeliverAll(flight, Encoded(bytes), reply.headers, Fetch.REVALIDATED)
                                }
                            } finally {
                                flight.cancel()
                                flights.remove(flight.url, flight)
                            }
                        }
                    ) {
                        flight.cancel()
                        flights.remove(flight.url, flight)
                    }
                    return@execute
                }
                if (follow(flight, priority, reply.redirect, hop + 1)) return@execute
                val bytes = reply.body
                if (!reply.ok || bytes == null || bytes.isEmpty() || reply.status !in 200..299) {
                    failFetch(flight, reply.status)
                    return@execute
                }
                if (!enqueueDecode(priority) {
                        try {
                            if (!flight.cancelled && !shutdown.get()) {
                                val fetch = if (next == null) Fetch.DIRECT else Fetch.REDIRECTED
                                decodeAndDeliverAll(flight, Encoded(bytes), reply.headers, fetch)
                            }
                        } finally {
                            flight.cancel()
                            flights.remove(flight.url, flight)
                        }
                    }
                ) {
                    flight.cancel()
                    flights.remove(flight.url, flight)
                }
            }
        } catch (_: Throwable) {
            failFetch(flight, 0)
            return
        }
        if (!flight.installHandle(handle, hop)) {
            flights.remove(flight.url, flight)
        }
    }

    private fun revalidateBackground(url: String, existing: ImageDiskCache.CachedEntry) {
        if (shutdown.get()) return
        val headers = ArrayList<Pair<String, String>>(3)
        headers.add("Accept" to acceptHeader)
        existing.meta.etag?.let { headers.add("If-None-Match" to it) }
        existing.meta.lastModified?.let { headers.add("If-Modified-Since" to it) }
        val revalId = seqGen.incrementAndGet()
        val done = AtomicBoolean(false)
        val handle = try {
            transport.execute(
                id = 0L,
                method = "GET",
                url = address(url),
                headers = headers,
                body = ByteArray(0),
                maxBytes = IMAGE_BODY_CEILING_BYTES,
                priority = HTTP_PRIORITY_LOW,
            ) { reply ->
                done.set(true)
                revalidations.remove(revalId)
                if (shutdown.get()) return@execute
                if (reply.status == 304) {
                    diskCache.refreshMetadataAsync(url, existing, reply.headers)
                } else if (reply.ok && reply.status in 200..299 && reply.body != null && reply.body.isNotEmpty()) {
                    enqueueDecode(HTTP_PRIORITY_LOW) {
                        if (shutdown.get()) return@enqueueDecode
                        val probe = decodeBitmap(Encoded(reply.body), 64, 64, 0)
                        if (probe != null && !shutdown.get()) {
                            changing.add(url)
                            diskCache.storeAsync(url, reply.headers, reply.body)
                        }
                    }
                }
            }
        } catch (_: Throwable) {
            return
        }
        if (shutdown.get()) {
            try {
                handle.cancel()
            } catch (_: Throwable) {
            }
            return
        }
        if (!done.get()) {
            revalidations[revalId] = handle
            if (shutdown.get() || done.get()) {
                revalidations.remove(revalId, handle)
                if (shutdown.get()) {
                    try {
                        handle.cancel()
                    } catch (_: Throwable) {
                    }
                }
            }
        }
    }

    /** Reads an app file afresh for each demanded size. */
    private fun loadAppImages(flight: Flight) {
        val processed = HashSet<ImageCacheKey>(4)
        var loaded = false
        while (true) {
            val key = flight.nextUnprocessedOrComplete(processed) ?: break
            processed.add(key)
            if (flight.cancelled || shutdown.get()) return
            val decoded = appImages.load(
                key,
                IMAGE_BODY_CEILING_BYTES,
                current = { !flight.cancelled },
                keep = { cache.put(key, it) },
            ) { bytes ->
                decodeBitmap(Encoded(bytes), key.bucketW, key.bucketH, key.fit)?.also(::prepare)
            }
            if (decoded) {
                if (IMAGE_SIZES) appImages[key]?.let { sizes?.decoded(key, it) }
                if (IMAGE_EVENTS) flight.decoded(key)
                loaded = true
            }
        }
        if (flight.cancelled || shutdown.get()) return
        deliverResults(flight, loaded)
    }

    private enum class Fetch { DIRECT, REVALIDATED, REDIRECTED }

    private fun decodeAndDeliverAll(
        flight: Flight,
        encoded: Encoded,
        headers: List<Pair<String, String>>?,
        fetch: Fetch?,
    ) {
        val processed = HashSet<ImageCacheKey>(4)
        val dataHeader = if (IMAGE_DATA && encoded.isEmpty) imageDataHeader(flight.url) else null
        val body = if (IMAGE_DATA && dataHeader != null) Encoded(imageDataBytes(flight.url, IMAGE_BODY_CEILING_BYTES)) else encoded
        val noStore = headers != null && ImageDiskCache.noStore(headers)
        var anyDecoded = false
        var isPicture = readHeaders(flight, body, dataHeader)
        while (true) {
            val key = flight.nextUnprocessedOrComplete(processed) ?: break
            processed.add(key)
            if (flight.cancelled || shutdown.get()) return
            val hit = cache.get(key)
            val bmp = hit ?: decodeBitmap(body, key.bucketW, key.bucketH, key.fit, dataHeader)
                ?.also(::prepare)
            // Publish each outcome before the flight can close, including misses
            // when another size in this download succeeds.
            synchronized(flight) {
                if (flight.cancelled || shutdown.get() || flights[flight.url] !== flight) return
                failures.decoded(key, bmp != null, body.asset != null || dataHeader != null, SystemClock.uptimeMillis())
                if (bmp != null) {
                    if (hit == null) synchronized(cache) {
                        val liveOnly = noStore || (IMAGE_DATA && dataHeader != null &&
                            key.url.length > cache.maxSize() - bmp.bitmap.allocationByteCount)
                        if (liveOnly) liveKeys.add(key) else liveKeys.remove(key)
                        cache.put(key, bmp)
                    }
                    loaded.merge(flight.url, bmp.bitmap.allocationByteCount, ::maxOf)
                    if (IMAGE_SIZES) sizes?.decoded(key, bmp)
                    if (IMAGE_EVENTS) flight.decoded(key)
                    anyDecoded = true
                }
            }
        }
        if (flight.cancelled || shutdown.get()) return
        // Some can have joined since.
        if (readHeaders(flight, body, dataHeader) || anyDecoded) isPicture = true
        if (isPicture && dataHeader == null) {
            if (fetch == Fetch.REDIRECTED) {
                deliveredInSession.remove(flight.url)
            } else if (!noStore && deliveredInSession.size < 1024) {
                // Not after [begin] has let go of it.
                synchronized(flight) { if (!flight.cancelled) deliveredInSession.add(flight.url) }
            }
            val changes = if (headers == null) encoded.changes else fetch != Fetch.DIRECT || ImageDiskCache.asksAgain(headers)
            if (changes) changing.add(flight.url) else changing.remove(flight.url)
            if (fetch == Fetch.DIRECT && !noStore && encoded.bytes != null && headers != null) {
                diskCache.storeAsync(flight.url, headers, encoded.bytes)
            }
        }
        deliverResults(flight, anyDecoded)
    }

    /** Does for the demands of [flight] that need no pixels what the header of the file is enough for, as for a `load`. */
    private fun readHeaders(flight: Flight, encoded: Encoded, dataHeader: String?): Boolean {
        val keys = flight.takeHeaders()
        if (keys.isEmpty()) return false
        if (!IMAGE_EVENTS && !IMAGE_SIZES && encoded.isStored) {
            // Nothing asks for its size, and it was found to be a picture before it was stored.
            loaded.putIfAbsent(flight.url, 0)
            return true
        }
        val header = encoded.source()?.let { header(it, dataHeader) }
        val natural = header?.size
        for (key in keys) synchronized(flight) {
            if (flight.cancelled || shutdown.get() || flights[flight.url] !== flight) return false
            failures.decoded(key, natural != null, encoded.asset != null || dataHeader != null, SystemClock.uptimeMillis())
            if (natural == null) return@synchronized
            val (w, h) = keptSize(natural.width, natural.height, key.bucketW, key.bucketH)?.let { (w, h) ->
                if (!isUnscaled(key.fit)) return@let w to h
                shrunkSide(header.type, natural.width, w) to shrunkSide(header.type, natural.height, h)
            } ?: (natural.width to natural.height)
            loaded.merge(flight.url, w * h * 4, ::maxOf)
            if (IMAGE_SIZES) sizes?.found(key, natural)
            if (IMAGE_EVENTS) flight.decoded(key)
        }
        return natural != null
    }

    /** The bytes of an image as they came: in memory, an asset of the app, or a file of the disk cache. */
    private inner class Encoded(
        val bytes: ByteArray? = null,
        val asset: String? = null,
        private val kept: ImageDiskCache.CachedEntry? = null,
    ) {
        val isEmpty get() = bytes == null && asset == null && kept == null
        val isStored get() = kept != null
        val changes get() = kept?.meta?.let { it.noCache || it.mustRevalidate } == true

        fun decode(boxW: Int, boxH: Int, fit: Int): Decoded? {
            val file = kept?.open()
            return file.use { decoder.decode(bytes, it?.fd, boxW, boxH, fit, maxRamBytes / 16) }
        }

        fun source(): ImageDecoder.Source? = when {
            asset != null -> ImageDecoder.createSource(assets, asset)
            bytes != null -> ImageDecoder.createSource(ByteBuffer.wrap(bytes))
            // The decoder reads the file itself. An array for each would fill the heap while a long page is scrolled.
            kept != null -> ImageDecoder.createSource {
                val file = kept.open() ?: throw IOException("dropped from the disk cache")
                file.use { AssetFileDescriptor(ParcelFileDescriptor.dup(it.fd), it.filePointer, it.length() - it.filePointer) }
            }
            else -> null
        }
    }

    /** The size and type that the header of a picture says. */
    private class Header(val size: Size, val type: String)

    /** The header of a picture, or null if this is none. */
    private fun header(source: ImageDecoder.Source, dataHeader: String?): Header? {
        var header: Header? = null
        try {
            ImageDecoder.decodeBitmap(source) { _, info, _ ->
                if (!IMAGE_DATA || dataHeader == null || dataHeader == "data:${info.mimeType};base64,") {
                    header = Header(info.size, info.mimeType)
                }
                // The decoder says the size before it decodes, and has no other way to stop then.
                throw HeaderRead()
            }
        } catch (_: Exception) {
        }
        return header
    }

    /** Whether a picture keeps up to twice the width and height of its box, as the uniform renderer scales it itself. */
    private fun isUnscaled(fit: Int) = UNIFORM && (!IMAGE_BLUR || fit <= FIT_MASK)

    private class HeaderRead : RuntimeException(null, null, false, false)

    private fun deliverResults(flight: Flight, anyDecoded: Boolean) {
        if (anyDecoded) pendingUrls.add(flight.url)
        val completed = IMAGE_EVENTS && finishFlight(flight)
        if (anyDecoded || completed) scheduleBatch()
    }

    private fun decodeBitmap(
        encoded: Encoded,
        bucketW: Int,
        bucketH: Int,
        fit: Int,
        dataHeader: String? = null,
    ): Decoded? {
        return try {
            val isPlain = dataHeader == null && (!IMAGE_BLUR || fit <= FIT_MASK)
            if (UNIFORM && isPlain) encoded.decode(bucketW, bucketH, fit)?.let { return it }
            val src = encoded.source() ?: return null
            var width = 0
            var height = 0
            val image = decodeImage(src) { decoder, info, _ ->
                if (IMAGE_DATA && dataHeader != null) require(dataHeader == "data:${info.mimeType};base64,")
                // Software allocator keeps GestureController software-canvas rendering safe (LLP 1240.003 D3).
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                if (UNIFORM) {
                    // The renderer reads the pixels as sRGB, and shows all the colours that they have.
                    decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
                } else {
                    decoder.memorySizePolicy = ImageDecoder.MEMORY_POLICY_LOW_RAM
                }
                val nw = info.size.width
                val nh = info.size.height
                if (fit and FIT_MASK != FIT_NONE && bucketW > 0 && bucketH > 0 && nw > 0 && nh > 0) {
                    keptSize(nw, nh, bucketW, bucketH)?.let {
                        width = it.first
                        height = it.second
                        // Four workers together hold at most one cache of pixels that they still have to average.
                        decoder.shrinkTo(info, width, height, maxRamBytes / 16)
                    }
                }
            }
            val sized = if (width == 0) image else image.with(image.bitmap.shrunk(width, height, !isUnscaled(fit)))
            if (IMAGE_BLUR && fit > FIT_MASK) sized.with(sized.bitmap.blurred(bucketW, bucketH, fit)) else sized
        } catch (_: Exception) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }
    }

    /** Has the GPU take the pixels before they are drawn. The uniform renderer gives it its own. */
    private fun prepare(image: Decoded) {
        if (!UNIFORM) image.bitmap.prepareToDraw()
    }

    private fun enqueueLookup(priority: Int, block: () -> Unit): Boolean {
        synchronized(poolLock) {
            if (shutdown.get() || lookupPool.isShutdown) return false
            return try {
                lookupPool.execute(DecodeTask(priority, seqGen.incrementAndGet(), block))
                true
            } catch (_: RejectedExecutionException) {
                false
            }
        }
    }

    private fun enqueueDecode(priority: Int, block: () -> Unit): Boolean {
        synchronized(poolLock) {
            if (shutdown.get() || decodePool.isShutdown) return false
            return try {
                decodePool.execute(DecodeTask(priority, seqGen.incrementAndGet(), block))
                true
            } catch (_: RejectedExecutionException) {
                false
            }
        }
    }

    private fun keyOf(spec: ImageDemandSpec) = cacheKey(spec.url, spec.widthPx, spec.heightPx, spec.fit)

    private fun cacheKey(url: String, reqWidthPx: Int, reqHeightPx: Int, fit: Int): ImageCacheKey {
        if (fit and FIT_MASK == FIT_NONE) {
            return ImageCacheKey(url, 0, 0, fit)
        }
        // The strength of a blur follows from the exact size of the box. A box without a size measures the image.
        if (IMAGE_BLUR && fit > FIT_MASK && reqWidthPx > 0 && reqHeightPx > 0) {
            return ImageCacheKey(url, reqWidthPx, reqHeightPx, fit)
        }
        val key = ImageCacheKey(url, bucket(reqWidthPx), bucket(reqHeightPx), fit)
        if (IMAGE_SIZES) return sizes?.reuse(key, reqWidthPx, reqHeightPx, cache, appImages) ?: key
        return key
    }

    private fun bundledAssetPath(url: String): String? {
        var path = url
        while (path.startsWith("./")) {
            path = path.removePrefix("./")
        }
        val stripped = path.removePrefix("assets/")
        if (stripped == path || stripped.isEmpty() || stripped.startsWith("/") || stripped.contains('\\')) {
            return null
        }
        val parts = stripped.split('/')
        if (parts.any { it.isEmpty() || it == "." || it == ".." || it.startsWith('.') }) return null
        if (stripped.endsWith(".svg", ignoreCase = true)) return "ExactImages/$stripped.png"
        return "app_assets/$stripped"
    }

    fun shutdown() {
        synchronized(poolLock) {
            if (!shutdown.compareAndSet(false, true)) return
            lookupPool.shutdownNow()
            decodePool.shutdownNow()
        }
        val entries = flights.entries.toList()
        for ((url, f) in entries) {
            flights.remove(url, f)
            f.cancel()?.cancel()
        }
        val revals = revalidations.entries.toList()
        for ((id, handle) in revals) {
            revalidations.remove(id, handle)
            try {
                handle.cancel()
            } catch (_: Throwable) {
            }
        }
        // An activity that is finished is not told that it is hidden.
        keepFirst()
        diskCache.shutdown()
        synchronized(cache) { cache.evictAll() }
        failures.clear()
        deliveredInSession.clear()
    }

    internal class FailureHistory {
        private class Backoff(val attempts: Int, val retryAt: Long)

        private class Recent<K> : LinkedHashMap<K, Backoff>(16, 0.75f, true) {
            override fun removeEldestEntry(eldest: MutableMap.MutableEntry<K, Backoff>?) = size > 1024
        }

        private val sources = Recent<String>()
        private val bitmaps = Recent<ImageCacheKey>()
        private var hasInlineFailures = false

        // Failed keys hold the entire payload. Release it when its last view leaves.
        @Synchronized
        fun pruneInline(liveUrls: Set<String>) {
            if (!IMAGE_DATA || !hasInlineFailures) return
            hasInlineFailures = false
            val keys = bitmaps.keys.iterator()
            while (keys.hasNext()) {
                val url = keys.next().url
                if (imageDataHeader(url) == null) continue
                if (url in liveUrls) hasInlineFailures = true else keys.remove()
            }
        }

        @Synchronized
        fun suppressed(key: ImageCacheKey, now: Long): Boolean =
            (sources[key.url]?.retryAt ?: 0L) > now || (bitmaps[key]?.retryAt ?: 0L) > now

        @Synchronized
        fun transport(url: String, status: Int, now: Long) {
            val permanent = status in 400..499 && status != 408 && status != 422 && status != 429
            sources[url] = backoff(sources[url], permanent, now)
        }

        @Synchronized
        fun decoded(key: ImageCacheKey, loaded: Boolean, asset: Boolean, now: Long) {
            sources.remove(key.url)
            if (loaded) {
                bitmaps.remove(key)
            } else {
                if (IMAGE_DATA && asset && imageDataHeader(key.url) != null) hasInlineFailures = true
                bitmaps[key] = backoff(bitmaps[key], asset, now)
            }
        }

        private fun backoff(previous: Backoff?, permanent: Boolean, now: Long): Backoff {
            if (permanent) return Backoff(1, Long.MAX_VALUE)
            val attempts = ((previous?.attempts ?: 0) + 1).coerceAtMost(5)
            val delay = (5_000L shl (attempts - 1)).coerceAtMost(60_000L)
            return Backoff(attempts, now + delay)
        }

        @Synchronized
        fun clear() {
            sources.clear()
            bitmaps.clear()
            if (IMAGE_DATA) hasInlineFailures = false
        }
    }
}

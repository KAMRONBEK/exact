package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.view.Gravity
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.widget.FrameLayout
import java.nio.ByteBuffer
import java.nio.charset.StandardCharsets
import kotlin.math.max
import kotlin.math.roundToInt

internal const val EXACT_VIDEO_ENABLED = true
internal const val EXACT_VIDEO_CONTROLS_ENABLED = ExactVideoControls.ENABLED

/**
 * Native Android `<video>` host (`TextureView` + `MediaPlayer`) placed behind a hardware-layered
 * transparent-punch-hole `ExactCanvasView` so overlays, scrims, and HUD controls composite cleanly
 * on top while vertical scrolling, clipping, gesture transforms, and rounded corners stay
 * synchronized (`LLP 1042`, `P9`, `P12`).
 */
internal class ExactVideoHost(
    private val context: Context,
    private val rootLayout: FrameLayout,
    private val scene: SceneState,
    private val canvasView: ExactCanvasView,
    private val address: (String) -> String,
) : StoryHost() {

    /** The sounds of the scene use the same transport. */
    val stories: StoryHost get() = this

    internal data class VideoSpec(
        val flags: Int,
        val fit: Int,
        val payload: String,
        val volume: Float = 1f,
        val rate: Float = 1f,
        /** The second to seek to, or -1 without a `currentTime`. */
        val position: Float = -1f,
    ) {
        val src get() = if (BACKGROUND_PLAYBACK && flags and 128 != 0 ||
            VIDEO_CUTS && flags and FLAG_CUTS != 0
        ) payload.substringBefore('\u0000') else payload
        val positionMs: Int? get() = if (position >= 0f) (position * 1000.0).roundToInt() else null
        val paused: Boolean get() = (flags and (1 shl 0)) != 0
        val loop: Boolean get() = (flags and (1 shl 1)) != 0
        val muted: Boolean get() = (flags and (1 shl 2)) != 0
        val bundled: Boolean get() = (flags and (1 shl 4)) != 0
        val background: Boolean get() = BACKGROUND_PLAYBACK && flags and 64 != 0
        val controls: Boolean get() = (flags and FLAG_CONTROLS) != 0
        /** `disablepictureinpicture` keeps the video on its page. */
        val stays: Boolean get() = (flags and (1 shl 8)) != 0
        val stacked: Boolean get() = VIDEO_ALPHA && (flags and (1 shl 9)) != 0
        val automatic: Boolean get() = (flags and VIDEO_AUTOMATIC) != 0

        /** A pause in the floating window lasts until Play or a new source. */
        fun keepPause(value: PlaybackOverride?, previousPaused: Boolean = paused): PlaybackOverride? = when {
            VIDEO_PICTURE && value == PlaybackOverride.WINDOW_PAUSE -> value
            previousPaused != paused -> null
            background || controls || VIDEO_PICTURE && value == PlaybackOverride.WINDOW_PLAY -> value
            else -> null
        }
    }

    private val specs = HashMap<Int, VideoSpec>(4)
    private val bindings = VideoBindings<VideoBinding>(4)
    private val savedPositions = VideoPositionStore()
    /** Where `fastSeek` moves videos of this scene. They go there after a bound `currentTime`. */
    private val seeks = if (MEDIA_SEEK) HashMap<Int, Int>(2) else null
    private val parts = if (VIDEO_PART) HashMap<Int, VideoPart>(2) else null
    private val ancestors = HashSet<Int>(16)
    private var visibleAncestors: HashSet<Int>? = null
    private val paintOrder = ArrayList<Int>(4)
    private var pausedByLifecycle = false
    /** The video in the small window or on its way. It plays on while the activity is paused. */
    private var floating: VideoBinding? = null
    /** The surface of the small window. */
    private var stage: Surface? = null
    /** Hears of a new size of the floating video, or null when the app removes it or keeps it on the page. */
    var onFilm: ((Film?) -> Unit)? = null
    private var destroyed = false
    private var hardwareLayerInstalled = false

    init {
        canvasView.videoPaint = VideoPaint(::drawInRow, ::endFrame, if (VIDEO_ALPHA) ::drawStacked else null) { bindings[it]?.place }
        // The bar of the controls lies above the canvas. A world under the canvas keeps a video beside it in sight.
        canvasView.edges.behind += { scroller ->
            bindings.values.any {
                (it.controls != null || canvasView.passThroughUnclaimedTouches && !it.spec.stacked) &&
                    scene.isWithin(it.nodeId, scroller)
            }
        }
        if (EXACT_VIDEO_CONTROLS_ENABLED) {
            scene.videoControls = { id -> bindings[id]?.controls }
        }
        if (VIDEO_POSTER) canvasView.filmShows = { id -> bindings[id]?.run { framed && begun } == true }
    }

    fun clear() {
        val hadSpecs = specs.isNotEmpty()
        for (aid in ancestors) {
            scene.nodes[aid]?.renderDirty = true
        }
        if (EXACT_NATIVE_VIEWS_ENABLED) {
            visibleAncestors?.let { vis ->
                for (aid in vis) {
                    scene.nodes[aid]?.renderDirty = true
                }
                vis.clear()
            }
        }
        specs.clear()
        ancestors.clear()
        if (EXACT_NATIVE_VIEWS_ENABLED && hadSpecs && scene.trackNativeViews) {
            scene.nativeViewLayoutSeq++
        }
    }

    /** Full reset used on decode failure before requesting a fresh snapshot. */
    fun resetAll() {
        if (BACKGROUND_PLAYBACK) bindings.values.filter { owns(it.player) }.forEach { releasePlayer(it) }
        if (VIDEO_PART) parts?.let {
            for (id in it.keys) bindings.remove(id)?.let { binding -> retireBinding(binding, savePosition = false) }
            it.clear()
        }
        clear()
        savedPositions.clear()
        if (MEDIA_SEEK) seeks?.clear()
    }

    fun isVideoAncestor(nodeId: Int): Boolean =
        if (EXACT_NATIVE_VIEWS_ENABLED) visibleAncestors?.contains(nodeId) == true else ancestors.contains(nodeId)

    fun isAnyVideoSpecAncestor(nodeId: Int): Boolean =
        specs.containsKey(nodeId) || ancestors.contains(nodeId)

    fun hasLiveVideoSpec(nodeId: Int): Boolean = specs.containsKey(nodeId)

    fun isVideoVisible(nodeId: Int): Boolean = bindings[nodeId]?.covered == false

    fun punchVideoDescendants(
        canvas: Canvas,
        container: SceneNode,
        wPx: Float,
        hPx: Float,
        density: Float,
        viewHeightPx: Float,
        hiddenReorderRowId: Int,
        transformFor: (Int) -> GestureController.TransformState?,
        punchLeaf: (Canvas, SceneNode, Float, Float) -> Unit,
    ) {
        punchMediaDescendants(
            canvas = canvas,
            scene = scene,
            container = container,
            wPx = wPx,
            hPx = hPx,
            density = density,
            viewHeightPx = viewHeightPx,
            hiddenReorderRowId = hiddenReorderRowId,
            transformFor = transformFor,
            ancestorCheck = ::isVideoAncestor,
            punchLeaf = punchLeaf,
        )
    }

    /** Parse optional trailing `EXVD` video delta block emitted by `android/hybrid/src/video.rs`. */
    fun applyTail(buf: ByteBuffer) {
        if (buf.remaining() < 4) {
            rebuildAncestors()
            return
        }
        val pos = buf.position()
        val magic = buf.int
        if (magic != VIDEO_TAIL_MAGIC) {
            buf.position(pos)
            rebuildAncestors()
            return
        }
        check(buf.remaining() >= 9) { "truncated EXVD video tail header" }
        val whole = buf.get().toInt() != 0
        var membershipChanged = false
        if (whole) {
            if (specs.isNotEmpty()) membershipChanged = true
            clear()
        }
        val remCount = buf.int
        check(remCount >= 0 && remCount.toLong() * 4L <= buf.remaining().toLong()) {
            "invalid EXVD removal count $remCount"
        }
        for (i in 0 until remCount) {
            val removedId = buf.int
            if (specs.remove(removedId) != null) membershipChanged = true
            savedPositions.remove(removedId)
            if (PLAYER_REPORTS) reports?.drop(removedId)
        }
        check(buf.remaining() >= 4) { "truncated EXVD upsert count" }
        val upsertCount = buf.int
        check(upsertCount >= 0) { "invalid EXVD upsert count $upsertCount" }
        for (i in 0 until upsertCount) {
            check(buf.remaining() >= 25) { "truncated EXVD video row header" }
            val nodeId = buf.int
            val flags = buf.int
            val fit = buf.get().toInt() and 0xFF
            val volume = buf.float
            val rate = buf.float
            val position = buf.float
            val slen = buf.int
            check(slen >= 0 && slen <= buf.remaining()) { "invalid EXVD src length $slen" }
            val raw = ByteArray(slen)
            buf.get(raw)
            val payload = String(raw, StandardCharsets.UTF_8)
            val src = cutPart(nodeId, flags, payload)
            val nextSpec = VideoSpec(flags, fit, src, volume, rate, position)
            val prevSpec = specs.put(nodeId, nextSpec)
            if (prevSpec == null) membershipChanged = true
            savedPositions.reconcileSpec(nodeId, nextSpec)
            val binding = bindings[nodeId]
            val ready = binding?.prepared == true && binding.shows(nextSpec)
            if (!ready) nextSpec.positionMs?.let { holdRequestedTime(nodeId, nextSpec, it) }
        }
        if (EXACT_NATIVE_VIEWS_ENABLED && membershipChanged && scene.trackNativeViews) {
            scene.nativeViewLayoutSeq++
        }
        rebuildAncestors()
    }

    private fun cutPart(id: Int, flags: Int, payload: String): String {
        if (!VIDEO_PART) return payload
        if (flags and FLAG_PART != 0) {
            return parts!!.getOrPut(id) { videoPart { bindings[id]?.let(::watchEnd) } }.take(payload)
        }
        parts!![id]?.take(null)
        return payload
    }

    private fun partOf(binding: VideoBinding): VideoPart? =
        if (VIDEO_PART) parts!![binding.nodeId]?.takeUnless { it.whole } else null

    private fun fileOf(binding: VideoBinding) = Triple(binding.generation, binding.spec.src, binding.spec.bundled)

    /** Where playback stops: at the end of the part or of the file. */
    private fun endOf(binding: VideoBinding, length: Int): Int =
        if (VIDEO_CUTS && binding.spec.flags and FLAG_CUTS != 0) binding.player?.cutEnd(length) ?: length
        else if (VIDEO_PART) partOf(binding)?.end(length) ?: length else length

    private fun VideoBinding.shows(next: VideoSpec) = spec.src == next.src && spec.bundled == next.bundled

    /** Until a player is ready, [savedPositions] has the requested time, also when the app clears it. */
    private fun holdRequestedTime(nodeId: Int, spec: VideoSpec, requestedMs: Int) {
        val node = scene.nodes[nodeId] ?: return
        if (savedPositions.peek(nodeId, node.generation, spec.src, spec.bundled) != null) return
        savedPositions.save(
            nodeId = nodeId,
            generation = node.generation,
            src = spec.src,
            bundled = spec.bundled,
            positionMs = requestedMs,
            completed = false,
            authoredPaused = spec.paused,
            authoredMuted = spec.muted,
            authoredPosition = spec.position,
        )
    }

    /** Moves the video at the end of the next [sync], and does not start it. */
    fun seek(nodeId: Int, ms: Int) {
        if (specs.containsKey(nodeId)) seeks?.put(nodeId, ms)
    }

    private fun move(nodeId: Int, ms: Int) {
        val binding = bindings[nodeId]
        val mp = binding?.player
        if (mp != null && binding.prepared) {
            try {
                seek(binding, mp, ms)
                binding.controls?.syncState()
            } catch (_: Throwable) {
            }
            return
        }
        holdRequestedTime(nodeId, specs[nodeId] ?: return, ms)
        savedPositions.at(nodeId)?.move(ms)
    }

    private fun leavePoster(binding: VideoBinding) {
        if (VIDEO_POSTER && !binding.begun) {
            binding.begun = true
            canvasView.invalidate()
        }
    }

    private fun seek(binding: VideoBinding, mp: MediaPlayer, ms: Int, mode: Int = MediaPlayer.SEEK_CLOSEST) {
        val part = partOf(binding)
        val to = if (VIDEO_PART && part != null) part.within(ms, mp.duration) else ms
        if (VIDEO_PART && part?.whole == true) mp.isLooping = binding.spec.loop
        binding.completed = !binding.started && atEnd(ms, endOf(binding, mp.duration))
        go(binding, mp, to, mode)
        leavePoster(binding)
    }

    /** `back` is a way to the time that the app knows already. */
    private fun go(
        binding: VideoBinding, mp: MediaPlayer, ms: Int, mode: Int = MediaPlayer.SEEK_CLOSEST,
        back: Boolean = false, wait: Boolean = false,
    ) {
        val moves = binding.moves ?: PlayerMoves().also {
            binding.moves = it
            mp.setOnSeekCompleteListener { player ->
                if (BACKGROUND_PLAYBACK && owns(player)) syncStory(binding, player)
                withPreparedPlayer(binding, Unit) { if (it === player) arrive(binding, it) }
            }
        }
        val length = mp.duration
        moves.go(if (length > 0) minOf(ms, length) else ms)
        if (wait) moves.waitToStart = true
        if (PLAYER_REPORTS) reports?.moves(binding.nodeId, ms, back)
        mp.seekTo(ms.toLong(), mode)
    }

    /** Play at the end starts the video over. A player that starts before it has left the end stops there again. */
    private fun rewind(binding: VideoBinding, mp: MediaPlayer) {
        if (binding.completed) begin(binding, mp)
    }

    private fun begin(binding: VideoBinding, mp: MediaPlayer) {
        binding.completed = false
        val start = if (VIDEO_PART) partOf(binding)?.start ?: 0 else 0
        go(binding, mp, start, if (start == 0) MediaPlayer.SEEK_PREVIOUS_SYNC else MediaPlayer.SEEK_CLOSEST, wait = true)
    }

    /** The app set another part. */
    private fun changePart(binding: VideoBinding, mp: MediaPlayer, part: VideoPart, explicitResume: Boolean) {
        if (!VIDEO_PART || !part.changed) return
        part.validate(mp.duration)
        part.joins(fileOf(binding))
        if (!part.changed) return
        val plays = binding.started || held(binding) && !binding.ended && !explicitResume
        val now = part.turns(plays && !effectivePaused(binding))
        mp.isLooping = part.whole && binding.spec.loop
        if (now) {
            // Playback does not touch a player that goes back, so this one stops before that.
            if (binding.started) pause(binding)
            binding.ended = false
            begin(binding, mp)
            leavePoster(binding)
            applyPlayState(binding, explicitResume = false)
        }
        watchEnd(binding)
    }

    /** Ends the part in time, or looks again when that can be near. */
    private fun watchEnd(binding: VideoBinding) {
        if (!VIDEO_PART) return
        val part = partOf(binding) ?: return
        part.rest()
        val mp = binding.player ?: return
        if (!binding.started || binding.moves?.underWay == true) return
        val left = part.left(mp.currentPosition, mp.duration, binding.spec.rate) ?: return
        if (left > 0) part.lookIn(left) else endPart(binding, mp, part)
    }

    private fun endPart(binding: VideoBinding, mp: MediaPlayer, part: VideoPart, stopped: Boolean = false) {
        if (!VIDEO_PART) return
        val end = part.end(mp.duration)
        val joined = part.advance()
        if (part.whole) mp.isLooping = binding.spec.loop
        if (joined != null && PLAYER_REPORTS) reports?.ends(binding.nodeId, end, goesOn = true)
        if (joined == true && !stopped) return watchEnd(binding)
        if (!stopped) mp.pause()
        if (joined != null || binding.spec.loop) begin(binding, mp) else finish(binding, mp, end)
    }

    private fun finish(binding: VideoBinding, mp: MediaPlayer, end: Int) {
        if (BACKGROUND_PLAYBACK) releaseStory(mp)
        binding.completed = true
        binding.ended = true
        binding.started = false
        binding.userPausedOverride = null
        if (PLAYER_REPORTS) reports?.ends(binding.nodeId, end)
        binding.controls?.onPlaybackCompleted()
        if (VIDEO_PICTURE) playbackChanged(binding)
    }

    private fun arrive(binding: VideoBinding, mp: MediaPlayer) {
        val moves = binding.moves ?: return
        moves.arrive()
        if (PLAYER_REPORTS) reports?.arrives(binding.nodeId)
        if (moves.underWay) return
        if (binding.rewinds) {
            moves.waitToStart = false
            if (binding.started) {
                mp.start()
                applyRate(binding, mp)
            }
        }
        watchEnd(binding)
    }

    private fun rebuildAncestors() {
        val next = computeVideoAncestors(scene, specs.keys)
        // Invalidate RenderNode caches on any ancestor entering or leaving the video ancestor set
        // so previously cached display lists never paint stale frames or skip punch-holes.
        for (aid in ancestors) {
            if (!next.contains(aid)) {
                scene.nodes[aid]?.renderDirty = true
            }
        }
        for (aid in next) {
            if (!ancestors.contains(aid)) {
                scene.nodes[aid]?.renderDirty = true
            }
        }
        ancestors.clear()
        ancestors.addAll(next)
    }

    fun automaticFilm(): Int? = paintOrder.lastOrNull { id ->
        val b = bindings[id]
        b != null && b.started && b.spec.automatic &&
            scene.nodes[id]?.inert == false && film(id) != null
    }

    val filmPlaying get() = floating?.started == true

    fun playFilm(play: Boolean) {
        val b = floating ?: return
        if (b.started == play) return
        handleControlTogglePlayPause(b, window = true)
        b.controls?.syncState()
    }

    private fun playbackChanged(binding: VideoBinding) {
        if (binding === floating) filmOf(binding)?.let { onFilm?.invoke(it) }
    }

    fun film(nodeId: Int): Film? =
        bindings[nodeId]?.takeIf { it.prepared && !it.spec.stays && !it.spec.stacked }?.let(::filmOf)

    private fun filmOf(b: VideoBinding): Film? {
        if (b.videoWidth <= 0 || b.videoHeight <= 0) return null
        val place = picturePlace(b.view, b.widthPx, b.heightPx, b.clipRect, b.spec.fit, b.videoWidth, b.videoHeight)
        return Film(b.videoWidth, b.videoHeight, place.takeIf { b.scale == 1f && b.scaleY == 1f && b.rotation == 0f })
    }

    fun float(nodeId: Int) {
        val last = floating
        floating = bindings[nodeId]
        if (last !== floating) last?.let(::show)
        // It takes the surface of the small window after the last video has left it.
        if (last != null || stage != null) floating?.let(::show)
    }

    private fun show(binding: VideoBinding) {
        attachSurface(binding)
        applyPlayState(binding, explicitResume = false)
    }

    /** Shows the floating video on [surface], or on its page when that is null. */
    fun present(surface: Surface?) {
        stage = surface
        floating?.let(::attachSurface)
    }

    /** The video belongs to the page again. One whose window was [closed] waits there without a player. */
    fun land(closed: Boolean) {
        val binding = floating ?: return
        floating = null
        if (closed) {
            capturePlaybackPosition(binding)
            releasePlayer(binding)
            binding.closed = true
        }
        // A video whose page is under another one leaves, and keeps its place.
        sync()
    }

    private fun surfaceOf(binding: VideoBinding): Surface? =
        stage?.takeIf { VIDEO_PICTURE && binding === floating } ?: binding.surface

    private fun attachSurface(binding: VideoBinding) {
        val mp = binding.player ?: return rebuildPlayer(binding)
        val surface = surfaceOf(binding)
        try {
            mp.setSurface(surface)
            // A paused player draws nothing on a new surface until it moves.
            if (VIDEO_PICTURE && binding === floating && surface != null && binding.prepared && !binding.started) {
                go(binding, mp, mp.currentPosition, back = true)
            }
        } catch (_: IllegalStateException) {
        }
    }

    /** Whether the pause of the activity stops this video. */
    private fun held(binding: VideoBinding): Boolean = pausedByLifecycle &&
        !(BACKGROUND_PLAYBACK && owns(binding.player)) && !(VIDEO_PICTURE && binding === floating)

    fun sync() {
        if (destroyed) return
        if (specs.isEmpty() && bindings.isEmpty()) return
        val density = context.resources.displayMetrics.density
        val viewHeightDp = if (density > 0f) canvasView.height / density else 0f
        val live = HashSet<Int>(specs.size)

        val hiddenReorderRowId = if (EXACT_NATIVE_VIEWS_ENABLED) canvasView.hiddenReorderRowId() else 0
        var visibilityChanged = false
        paintOrder.clear()
        if (specs.isNotEmpty()) {
            collectVideoPaintOrder(scene, specs.keys, ancestors, paintOrder, hiddenReorderRowId)
        }

        for (id in paintOrder) {
            val spec = specs[id] ?: continue
            val node = scene.nodes[id] ?: continue
            val projection = projectVideoGeometry(
                scene = scene,
                node = node,
                hiddenReorderRowId = hiddenReorderRowId,
                density = density,
                transformFor = canvasView::gestureTransform,
            ) ?: continue

            val covered = scene.coveredByLaterSibling(
                id,
                projection.visLeft,
                projection.visTop,
                projection.visRight,
                projection.visBottom,
                canvasView::gestureTransform,
                viewHeightDp,
                strictOpaqueUnrounded = EXACT_NATIVE_VIEWS_ENABLED,
                hiddenReorderRowId = hiddenReorderRowId,
                density = density,
            )
            // A video plays on under a box, as in HTML: an app can keep the box until `playing`.
            // A paused one leaves its decoder to the other videos of the page.
            if (covered && staysPaused(node, spec)) continue

            live.add(id)
            if (!spec.stacked) ensureHardwareLayer()
            val existing = bindings[id]
            val isNew: Boolean
            val binding = if (existing != null && existing.generation == node.generation && existing.spec.stacked == spec.stacked) {
                isNew = false
                existing
            } else {
                if (existing != null) {
                    savedPositions.remove(id)
                    retireBinding(existing, savePosition = false)
                    bindings.remove(id)
                }
                isNew = true
                visibilityChanged = true
                createBinding(id, node.generation, spec.stacked).also { bindings[id] = it }
            }
            syncGeometry(
                binding = binding,
                projection = projection,
                node = node,
                density = density,
            )
            if (binding.covered != covered) {
                binding.covered = covered
                visibilityChanged = true
                if (EXACT_VIDEO_CONTROLS_ENABLED) syncControlsAttachment(binding, spec)
            }
            watchPlayback(binding, spec, forceRebuild = isNew)
            if (EXACT_VIDEO_CONTROLS_ENABLED) binding.controls?.setInteractive(isControlsInteractive(node))
        }

        val it = bindings.entries.iterator()
        while (it.hasNext()) {
            val entry = it.next()
            if (!live.contains(entry.key)) {
                val binding = entry.value
                val liveSpec = specs[entry.key]
                val liveNode = scene.nodes[entry.key]
                val retainPosition = liveSpec != null &&
                    liveNode != null &&
                    liveNode.generation == binding.generation &&
                    liveSpec.src == binding.spec.src &&
                    liveSpec.bundled == binding.spec.bundled
                if (VIDEO_PICTURE && binding === floating && liveSpec != null && liveNode?.generation == binding.generation) {
                    // Its page can be under another one.
                    watchPlayback(binding, liveSpec, forceRebuild = false)
                    continue
                }
                retireBinding(binding, savePosition = retainPosition)
                visibilityChanged = true
                it.remove()
            }
        }
        parts?.keys?.retainAll(specs.keys)
        savedPositions.retainWhere { nodeId, saved ->
            val liveSpec = specs[nodeId]
            val liveNode = scene.nodes[nodeId]
            liveSpec != null &&
                liveNode != null &&
                liveNode.generation == saved.generation &&
                liveSpec.src == saved.src &&
                liveSpec.bundled == saved.bundled
        }
        if (MEDIA_SEEK) seeks?.run {
            for ((id, ms) in this) move(id, ms)
            clear()
        }
        if (PLAYER_REPORTS) for (id in specs.keys) reportState(id)
        syncStackOrder(live)
        if (EXACT_NATIVE_VIEWS_ENABLED) {
            val nextVisibleAnc = computeVideoAncestors(scene, bindings.keys.filterTo(HashSet(), ::isVideoVisible))
            val prevVisibleAnc = visibleAncestors
            if (prevVisibleAnc == null || nextVisibleAnc != prevVisibleAnc) {
                if (prevVisibleAnc != null) {
                    for (aid in prevVisibleAnc) {
                        if (!nextVisibleAnc.contains(aid)) scene.nodes[aid]?.renderDirty = true
                    }
                }
                for (aid in nextVisibleAnc) {
                    if (prevVisibleAnc == null || !prevVisibleAnc.contains(aid)) {
                        scene.nodes[aid]?.renderDirty = true
                    }
                }
                visibleAncestors = nextVisibleAnc
            }
        }
        if (if (VIDEO_ALPHA) bindings.values.all { it.spec.stacked } else bindings.isEmpty()) releaseHardwareLayerIfHeld()
        if (visibilityChanged) canvasView.invalidate()
        if (VIDEO_PICTURE) floating?.let {
            val gone = bindings[it.nodeId] !== it
            if (gone) floating = null
            if (gone || it.spec.stays) onFilm?.invoke(null)
        }
    }

    /** The bars of the controls lie above the canvas. Each comes into view as the old page over it goes. */
    fun syncBars() {
        for (binding in bindings.values) binding.controls?.syncGeometry(binding.view, binding.clipRect)
    }

    private fun watchPlayback(binding: VideoBinding, spec: VideoSpec, forceRebuild: Boolean) {
        if (PLAYER_REPORTS && binding.spec !== spec) {
            reports?.watch(binding.nodeId, binding.generation, spec.src, spec.flags) { playhead(binding.nodeId) }
        }
        syncPlayback(binding, spec, forceRebuild)
    }

    private fun syncStackOrder(live: Set<Int>) {
        if (bindings.isEmpty()) return
        val desiredOrder = ArrayList<Int>(bindings.size)
        for (id in paintOrder) {
            if (live.contains(id) && bindings.containsKey(id)) {
                desiredOrder.add(id)
            }
        }
        if (desiredOrder.isEmpty()) return
        val zPlan = if (EXACT_NATIVE_VIEWS_ENABLED && scene.trackNativeViews) {
            scene.rootUnderlayStackZ()
        } else {
            computeVideoStackZ(desiredOrder)
        }
        for (id in desiredOrder) {
            val binding = bindings[id] ?: continue
            val view = binding.view
            val z = zPlan[id] ?: continue
            if (view.z != z) {
                view.z = z
            }
            if (EXACT_VIDEO_CONTROLS_ENABLED) binding.controls?.syncGeometry(view, binding.clipRect)
        }
    }

    fun onPause() {
        pausedByLifecycle = true
        for (b in bindings.values) {
            b.appliedLifecyclePaused = true
            try {
                if (b.started && held(b)) pause(b)
            } catch (_: Throwable) {
            }
            b.controls?.onLifecyclePause()
        }
    }

    fun onResume() {
        pausedByLifecycle = false
        for (b in bindings.values) {
            if (VIDEO_PICTURE && b.closed) {
                b.closed = false
                // A TextureView keeps its surface while the activity is stopped, so no callback opens the player.
                attachSurface(b)
            }
            if (b.appliedLifecyclePaused != pausedByLifecycle) {
                b.appliedLifecyclePaused = false
                applyPlayState(b, explicitResume = false)
            }
            b.controls?.onLifecycleResume()
        }
    }

    fun onDestroy() {
        destroyed = true
        if (EXACT_VIDEO_CONTROLS_ENABLED) scene.videoControls = null
        for (b in bindings.values) {
            retireBinding(b, savePosition = false)
        }
        bindings.clear()
        parts?.clear()
        specs.clear()
        ancestors.clear()
        if (EXACT_NATIVE_VIEWS_ENABLED) {
            visibleAncestors?.clear()
        }
        savedPositions.clear()
        releaseHardwareLayerIfHeld()
    }

    private fun drawStacked(node: SceneNode, canvas: Canvas?, wPx: Float, hPx: Float): Boolean {
        if (VIDEO_ALPHA) {
            val binding = bindings[node.id]
            // Without a size there is no frame to show, but a TextureView makes its surface when it is first drawn.
            if (binding != null && (binding.videoHeight > 0 || !binding.surfaceReady)) {
                canvas?.drawStackedVideo(binding.view, binding.videoHeight * 0.5f, wPx, hPx, binding.fitX, binding.fitY)
            }
        }
        return specs[node.id]?.stacked == true
    }

    private var hasStretchedVideo = false

    /** The caller clips the recording and restores its save count. */
    private fun drawInRow(node: SceneNode, canvas: Canvas, wPx: Float, hPx: Float) {
        val binding = bindings[node.id] ?: return
        val view = binding.view
        val opacity = scene.mediaOpacity(node, canvasView.gestureTransform(node.id))
        if (view.width == 0 || view.height == 0 || opacity <= 0f) return
        hasStretchedVideo = true
        binding.recorded = true
        if (opacity < 0.999f) canvas.saveLayerAlpha(0f, 0f, wPx, hPx, (opacity * 255f).roundToInt())
        view.draw(canvas)
    }

    /** A preview can skip the video altogether on the frame after a stretch. */
    private fun endFrame() {
        if (!hasStretchedVideo) return
        hasStretchedVideo = false
        for (binding in bindings.values) {
            binding.inRow = binding.recorded
            if (binding.recorded) hasStretchedVideo = true
            binding.recorded = false
        }
    }

    private fun releaseHardwareLayerIfHeld() {
        if (hardwareLayerInstalled) {
            hardwareLayerInstalled = false
            canvasView.releaseHardwareLayer()
        }
    }

    private fun ensureHardwareLayer() {
        if (!hardwareLayerInstalled) {
            hardwareLayerInstalled = true
            // Hardware offscreen layer (LAYER_TYPE_HARDWARE) allows PorterDuff.Mode.CLEAR punch-holes
            // on KIND_VIDEO so overlays painted after the video composite cleanly on top of TextureView.
            canvasView.acquireHardwareLayer()
        }
    }

    private fun createBinding(id: Int, generation: Int, stacked: Boolean): VideoBinding {
        val tv = TextureView(context).apply {
            isClickable = false
            isFocusable = false
            isOpaque = false
        }
        val binding = VideoBinding(id, tv, generation)
        tv.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(st: SurfaceTexture, width: Int, height: Int) {
                binding.surfaceReady = true
                binding.surface?.release()
                binding.surface = Surface(st)
                if (!destroyed && bindings[id] === binding) {
                    if ((BACKGROUND_PLAYBACK || VIDEO_PICTURE) && binding.player != null) {
                        attachSurface(binding)
                        updateTransform(binding, width, height)
                    } else {
                        rebuildPlayer(binding)
                    }
                }
            }

            override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, width: Int, height: Int) {
                updateTransform(binding, width, height)
            }

            override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                binding.surfaceReady = false
                if (VIDEO_POSTER) binding.framed = false
                val liveSpec = specs[id]
                val liveNode = scene.nodes[id]
                val retain = !destroyed &&
                    liveSpec != null &&
                    liveNode != null &&
                    liveNode.generation == binding.generation &&
                    liveSpec.src == binding.spec.src &&
                    liveSpec.bundled == binding.spec.bundled
                if (VIDEO_PICTURE && binding === floating) {
                    if (stage == null) binding.player?.setSurface(null)
                } else if (BACKGROUND_PLAYBACK && retain && owns(binding.player)) {
                    binding.player?.setSurface(null)
                } else {
                    if (retain) capturePlaybackPosition(binding)
                    releasePlayer(binding)
                }
                binding.surface?.release()
                binding.surface = null
                return true
            }

            override fun onSurfaceTextureUpdated(st: SurfaceTexture) {
                // Before the player is ready, this is a late frame of the last file.
                if (VIDEO_POSTER && binding.prepared && !binding.framed) {
                    binding.framed = true
                    canvasView.postInvalidateOnAnimation()
                }
            }
        }
        // Insert behind canvasView so canvas overlays render above the playing video.
        val canvasIndex = rootLayout.indexOfChild(canvasView).coerceAtLeast(0)
        rootLayout.addView(if (VIDEO_ALPHA && stacked) stackedVideoHolder(tv, canvasView) else tv, canvasIndex)
        return binding
    }

    private fun syncGeometry(
        binding: VideoBinding,
        projection: VideoProjection,
        node: SceneNode,
        density: Float,
    ) {
        val place = projection.place(density)
        val was = binding.place
        binding.place = place
        val resized = was == null || was.width != place.width || was.height != place.height
        if (resized || was?.left != place.left || was.top != place.top) {
            val lp = FrameLayout.LayoutParams(place.width, place.height)
            lp.gravity = Gravity.LEFT or Gravity.TOP
            lp.leftMargin = place.left
            lp.topMargin = place.top
            binding.view.layoutParams = lp
            if (resized) updateTransform(binding)
        }

        // Clip TextureView in its own local coordinates so it never bleeds past enclosing
        // scroll/clip containers even while an ancestor applies scale or rotation.
        if (was?.clip != place.clip) binding.view.clipBounds = place.clip

        val radiusPx = node.videoRadius(density)
        if (binding.radiusPx != radiusPx) {
            binding.radiusPx = radiusPx
            binding.view.applyVideoOutline(radiusPx)
        }

        if (binding.alpha != projection.alpha) {
            binding.alpha = projection.alpha
            binding.applyAlpha()
        }
        if (binding.scale != projection.scale || binding.scaleY != projection.scaleY) {
            binding.scale = projection.scale
            binding.scaleY = projection.scaleY
            binding.view.scaleX = projection.scale
            binding.view.scaleY = projection.scaleY
        }
        if (binding.rotation != projection.rotationDeg) {
            binding.rotation = projection.rotationDeg
            binding.view.rotation = projection.rotationDeg
        }
    }

    private fun effectivePaused(binding: VideoBinding): Boolean =
        binding.userPausedOverride?.paused ?: binding.spec.paused

    /** [effectivePaused] for the next [spec] of a video, which can have no player now. */
    private fun staysPaused(node: SceneNode, spec: VideoSpec): Boolean {
        val binding = bindings[node.id]?.takeIf { it.generation == node.generation && it.shows(spec) }
        val choice = if (binding != null) spec.keepPause(binding.userPausedOverride, binding.spec.paused)
        else savedPositions.peek(node.id, node.generation, spec.src, spec.bundled)?.userPausedOverride
        return choice?.paused ?: spec.paused
    }

    private fun effectiveMuted(binding: VideoBinding): Boolean =
        binding.userMutedOverride ?: binding.spec.muted

    private inline fun <T> withPreparedPlayer(binding: VideoBinding, fallback: T, read: (MediaPlayer) -> T): T {
        val mp = binding.player ?: return fallback
        if (!binding.prepared) return fallback
        return try {
            read(mp)
        } catch (_: Throwable) {
            fallback
        }
    }

    private fun handleControlTogglePlayPause(binding: VideoBinding, window: Boolean = false) {
        if (destroyed || bindings[binding.nodeId] !== binding) return
        val mp = binding.player
        if (mp == null || !binding.prepared) return
        try {
            if (binding.started) {
                binding.userPausedOverride = if (window) PlaybackOverride.WINDOW_PAUSE else PlaybackOverride.PAUSE
                pause(binding)
            } else {
                binding.userPausedOverride = if (window) PlaybackOverride.WINDOW_PLAY else PlaybackOverride.PLAY
                binding.ended = false
                rewind(binding, mp)
                if (!held(binding)) start(binding, mp)
            }
        } catch (_: Throwable) {
        }
    }

    private fun handleControlSeekTo(binding: VideoBinding, targetMs: Int) {
        if (destroyed || bindings[binding.nodeId] !== binding) return
        withPreparedPlayer(binding, Unit) { mp ->
            val dur = mp.duration
            val clamped = if (dur > 0) targetMs.coerceIn(0, dur) else targetMs.coerceAtLeast(0)
            // The frame before that place from which a player can start may lie before the part.
            val exact = VIDEO_PART && partOf(binding) != null
            seek(binding, mp, clamped, if (exact) MediaPlayer.SEEK_CLOSEST else MediaPlayer.SEEK_PREVIOUS_SYNC)
        }
    }

    private fun handleControlToggleMute(binding: VideoBinding) {
        if (destroyed || bindings[binding.nodeId] !== binding) return
        val nextMuted = !effectiveMuted(binding)
        binding.userMutedOverride = nextMuted
        withPreparedPlayer(binding, Unit) { mp ->
            applyVolume(binding, mp)
            if (BACKGROUND_PLAYBACK) syncStory(binding, mp)
        }
    }

    private fun applyVolume(binding: VideoBinding, mp: MediaPlayer) {
        val volume = if (effectiveMuted(binding)) 0f else binding.spec.volume
        mp.setVolume(volume, volume)
    }

    /** MediaPlayer starts a stopped video when it gets a speed, so such a video waits for [start]. */
    private fun applyRate(binding: VideoBinding, mp: MediaPlayer) {
        val rate = binding.spec.rate
        if (!binding.started || binding.rewinds || binding.appliedRate == rate) return
        mp.playbackParams = mp.playbackParams.setSpeed(rate)
        binding.appliedRate = rate
        watchEnd(binding)
    }

    private fun syncStory(b: VideoBinding, mp: MediaPlayer) {
        if (!b.spec.background || effectiveMuted(b) || b.spec.volume <= 0f) {
            releaseStory(mp)
            if (held(b) && b.started) pause(b)
            return
        }
        if (!b.started && !owns(mp)) return
        if (b.started && !owns(mp) && !claimStory(b, mp)) return
        try {
            val story = if (VIDEO_CUTS && b.spec.flags and FLAG_CUTS != 0) b.spec.src else b.spec.payload
            publish(context, mp, story, b.spec.rate, b.started)
        } catch (error: RuntimeException) {
            releaseStory(mp)
            b.userPausedOverride = PlaybackOverride.PAUSE
            pause(b)
            android.util.Log.w("Exact", "Cannot start video service: ${error.javaClass.simpleName}")
        }
    }

    private fun claimStory(b: VideoBinding, mp: MediaPlayer): Boolean {
        if (claim(context, mp) { play ->
            if (b.player === mp && play != b.started && !b.ended) {
                handleControlTogglePlayPause(b)
                b.controls?.syncState()
            }
        }) return true
        b.userPausedOverride = PlaybackOverride.PAUSE
        if (b.started) pause(b)
        return false
    }

    private fun start(binding: VideoBinding, mp: MediaPlayer) {
        if (BACKGROUND_PLAYBACK && binding.spec.background && !effectiveMuted(binding) &&
            binding.spec.volume > 0f && !claimStory(binding, mp)) {
            if (PLAYER_REPORTS) reports?.refuses(binding.nodeId)
            return
        }
        if (!binding.rewinds) mp.start()
        binding.started = true
        binding.ended = false
        leavePoster(binding)
        if (PLAYER_REPORTS) reportState(binding.nodeId)
        applyRate(binding, mp)
        watchEnd(binding)
        if (BACKGROUND_PLAYBACK) syncStory(binding, mp)
        if (VIDEO_PICTURE) playbackChanged(binding)
    }

    private fun pause(binding: VideoBinding) {
        binding.started = false
        val player = binding.player ?: return
        if (!binding.rewinds) player.pause()
        if (PLAYER_REPORTS) reportState(binding.nodeId)
        if (BACKGROUND_PLAYBACK && owns(player)) syncStory(binding, player)
        if (VIDEO_PICTURE) playbackChanged(binding)
    }

    private fun reportState(id: Int) {
        val spec = specs[id] ?: return
        val binding = bindings[id]
        val saved = savedPositions.at(id)
        if (saved?.moved == true) reports?.moves(id, saved.positionMs)
        val override = if (binding != null) binding.userPausedOverride else saved?.userPausedOverride
        reports?.follow(id, runs = binding?.started == true, paused = override?.paused ?: spec.paused)
    }

    private fun playhead(id: Int): Int? {
        val binding = bindings[id] ?: return savedPositions.at(id)?.positionMs
        val mp = binding.player?.takeIf { binding.prepared } ?: return null
        if (VIDEO_CUTS && binding.spec.flags and FLAG_CUTS != 0) return mp.cutPosition()
        if (!VIDEO_PART) return mp.currentPosition
        val part = partOf(binding) ?: return mp.currentPosition
        val end = part.end(mp.duration)
        // The clock can run past the end before the host hears of it.
        return maxOf(part.start, if (end > 0) minOf(mp.currentPosition, end) else mp.currentPosition)
    }

    private fun syncControlsAttachment(binding: VideoBinding, spec: VideoSpec) {
        // The bar lies above the canvas, so it would show over the box that covers the video.
        if (spec.controls && !binding.covered) {
            if (binding.controls == null) {
                binding.controls = ExactVideoControls(
                    context = context,
                    rootLayout = rootLayout,
                    scene = scene,
                    nodeId = binding.nodeId,
                    canvasView = canvasView,
                    onTogglePlayPause = { handleControlTogglePlayPause(binding) },
                    onSeekTo = { targetMs -> handleControlSeekTo(binding, targetMs) },
                    onToggleMute = { handleControlToggleMute(binding) },
                    readPlaying = { withPreparedPlayer<Boolean?>(binding, null) { binding.started } },
                    readMuted = { effectiveMuted(binding) },
                    readCompleted = { binding.completed },
                    readPositionMs = { withPreparedPlayer(binding, 0) { it.currentPosition.coerceAtLeast(0) } },
                    readDurationMs = { withPreparedPlayer(binding, 0) { it.duration.coerceAtLeast(0) } },
                )
            }
        } else {
            binding.controls?.detach()
            binding.controls = null
        }
        if (!spec.controls && binding.userMutedOverride != null) {
            binding.hasAppliedPlayback = false
            binding.userMutedOverride = null
        }
    }

    private fun syncPlayback(binding: VideoBinding, spec: VideoSpec, forceRebuild: Boolean) {
        val prev = binding.spec
        // A new binding has an empty source even when the same video is returning from offscreen.
        val srcChanged = !forceRebuild && prev !== spec && !binding.shows(spec)
        val explicitResume = prev.paused && !spec.paused
        val seekToMs = spec.positionMs?.takeIf { prev.position != spec.position }
        val edited = VIDEO_CUTS && !srcChanged && (prev.flags or spec.flags) and FLAG_CUTS != 0 &&
            (prev.payload != spec.payload || (prev.flags xor spec.flags) and FLAG_CUTS != 0)
        val resize = edited || VIDEO_START && !srcChanged && needsNewMaster(binding, spec.fit)
        // Saving the previous spec lets the store apply a simultaneous Play or seek.
        if (resize) capturePlaybackPosition(binding)
        binding.spec = spec
        if (forceRebuild) spec.positionMs?.let { holdRequestedTime(binding.nodeId, spec, it) }
        if ((BACKGROUND_PLAYBACK || EXACT_VIDEO_CONTROLS_ENABLED || VIDEO_PICTURE) && prev !== spec) {
            if (forceRebuild) {
                val saved = savedPositions.peek(binding.nodeId, binding.generation, spec.src, spec.bundled)
                binding.userPausedOverride = spec.keepPause(saved?.userPausedOverride)
                binding.userMutedOverride = saved?.userMutedOverride
            } else {
                val next = if (srcChanged) null else spec.keepPause(binding.userPausedOverride, prev.paused)
                if (prev.paused == spec.paused && next != binding.userPausedOverride) binding.hasAppliedPlayback = false
                binding.userPausedOverride = next
                if (srcChanged || prev.muted != spec.muted) binding.userMutedOverride = null
            }
            if (srcChanged) {
                binding.controls?.detach()
                binding.controls = null
            }
            if (EXACT_VIDEO_CONTROLS_ENABLED) syncControlsAttachment(binding, spec)
        }
        if (prev.fit != spec.fit) updateTransform(binding)
        if (forceRebuild || srcChanged || resize) {
            if (surfaceOf(binding) != null) {
                rebuildPlayer(binding)
            } else if ((BACKGROUND_PLAYBACK || VIDEO_PICTURE) && (srcChanged || edited)) {
                releasePlayer(binding)
            }
            return
        }
        // Do not call MediaPlayer setters while prepareAsync() is in flight (illegal in Preparing).
        if (!binding.prepared) {
            if (EXACT_VIDEO_CONTROLS_ENABLED && prev.muted != spec.muted) binding.controls?.syncState()
            return
        }
        val mp = binding.player ?: return
        if (VIDEO_PART) try {
            parts!![binding.nodeId]?.let { changePart(binding, mp, it, explicitResume) }
        } catch (_: IllegalStateException) {
        }
        val part = partOf(binding)
        val loopChanged = !binding.hasAppliedPlayback || binding.appliedLoop != spec.loop
        val volumeChanged = !binding.hasAppliedPlayback || binding.appliedMuted != spec.muted ||
            prev.volume != spec.volume
        val pausedChanged = !binding.hasAppliedPlayback ||
            binding.appliedPaused != spec.paused ||
            binding.appliedLifecyclePaused != pausedByLifecycle
        if (!loopChanged && !volumeChanged && !pausedChanged && seekToMs == null && prev.rate == spec.rate &&
            !(BACKGROUND_PLAYBACK && (prev.flags != spec.flags || prev.payload != spec.payload))) return

        try {
            if (loopChanged) {
                mp.isLooping = spec.loop && part == null
                binding.appliedLoop = spec.loop
                if (spec.loop) {
                    // The end of a part is no end to the player, which would go on from there.
                    if (part == null) binding.completed = false else if (!effectivePaused(binding)) rewind(binding, mp)
                    binding.ended = false
                }
            }
            if (volumeChanged) {
                applyVolume(binding, mp)
                binding.appliedMuted = spec.muted
            }
            if (seekToMs != null) seek(binding, mp, seekToMs)
            if (pausedChanged || (loopChanged && spec.loop)) {
                binding.appliedPaused = spec.paused
                binding.appliedLifecyclePaused = pausedByLifecycle
                applyPlayState(binding, explicitResume = explicitResume)
            }
            binding.hasAppliedPlayback = true
            binding.controls?.syncState()
            applyRate(binding, mp)
            if (BACKGROUND_PLAYBACK) syncStory(binding, mp)
        } catch (_: Throwable) {
        }
    }

    private fun applyPlayState(binding: VideoBinding, explicitResume: Boolean) {
        val mp = binding.player ?: return
        if (!binding.prepared) return
        try {
            // A Play that arrives in the background counts when the app returns.
            if (explicitResume) {
                binding.ended = false
                rewind(binding, mp)
            }
            if (held(binding) || effectivePaused(binding)) {
                if (binding.started) pause(binding)
            } else if (!binding.ended && !binding.started) {
                start(binding, mp)
            }
        } catch (_: Throwable) {
        }
    }

    private fun capturePlaybackPosition(binding: VideoBinding) {
        val spec = binding.spec
        if (spec.src.isEmpty()) return
        val pause = spec.keepPause(binding.userPausedOverride)
        val mp = binding.player
        val posMs: Int
        val completed: Boolean
        var ended = binding.ended
        val durationMs: Int
        if (mp != null && binding.prepared) {
            posMs = try {
                durationMs = endOf(binding, mp.duration)
                if (binding.completed && durationMs > 0) durationMs else mp.currentPosition
            } catch (_: Throwable) {
                return
            }
            completed = binding.completed
        } else if (pause != null || binding.userMutedOverride != null) {
            val existing = savedPositions.peek(binding.nodeId, binding.generation, spec.src, spec.bundled)
            posMs = existing?.positionMs ?: 0
            completed = existing?.completed ?: binding.completed
            ended = existing?.ended ?: ended
            durationMs = existing?.durationMs ?: 0
        } else {
            return
        }
        savedPositions.save(
            nodeId = binding.nodeId,
            generation = binding.generation,
            src = spec.src,
            bundled = spec.bundled,
            positionMs = posMs,
            completed = completed,
            ended = ended,
            durationMs = durationMs,
            controls = spec.controls,
            userPausedOverride = pause,
            userMutedOverride = binding.userMutedOverride,
            authoredPaused = spec.paused,
            authoredMuted = spec.muted,
            authoredPosition = spec.position,
            current = specs[binding.nodeId],
        )
    }

    private fun consumeSavedPosition(binding: VideoBinding): SavedPlaybackPosition? {
        val spec = binding.spec
        return savedPositions.consume(binding.nodeId, binding.generation, spec.src, spec.bundled)
    }

    private fun needsNewMaster(binding: VideoBinding, fit: Int): Boolean =
        VIDEO_START && binding.player?.changedBox(binding.widthPx, binding.heightPx, fit) == true && surfaceOf(binding) != null

    private fun rebuildPlayer(binding: VideoBinding) {
        releasePlayer(binding)
        val spec = binding.spec
        val surface = surfaceOf(binding) ?: return
        if (spec.src.isEmpty()) return

        val best = VIDEO_START && spec.flags and VIDEO_BEST != 0 && !spec.bundled && !spec.src.startsWith("app:/")
        val preview = VIDEO_CUTS && spec.flags and FLAG_CUTS != 0
        val mp = when {
            VIDEO_CUTS && preview -> cutPlayer()
            VIDEO_START && best -> startPlayer(bindings)
            else -> MediaPlayer()
        }
        try {
            mp.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                    .build(),
            )
            if (!preview && !best && !mp.open(context, spec.src, spec.bundled, ".mp4 .m4v", address)) {
                mp.release()
                if (PLAYER_REPORTS) reports?.fails(binding.nodeId)
                return
            }
            mp.setSurface(surface)
            mp.setOnVideoSizeChangedListener { _, w, h ->
                binding.videoWidth = w
                binding.videoHeight = h
                updateTransform(binding)
            }
            if (PLAYER_REPORTS) mp.setOnMediaTimeDiscontinuityListener { player, at ->
                if (binding.player === player && at.mediaClockRate > 0f) reports?.starts(binding.nodeId)
            }
            mp.setOnCompletionListener { player ->
                // The word of an end can come after the video has left it.
                if (binding.player !== player || destroyed || binding.rewinds) return@setOnCompletionListener
                val part = partOf(binding)
                if (VIDEO_PART && part != null) {
                    if (binding.started) endPart(binding, player, part, stopped = true)
                } else if (!binding.spec.loop) {
                    if (VIDEO_CUTS && preview) player.finishCuts()
                    finish(binding, player, endOf(binding, player.duration))
                }
            }
            mp.setOnPreparedListener { player ->
                if (binding.player !== player || destroyed) return@setOnPreparedListener
                if (VIDEO_START) player.preparedStart()
                binding.prepared = true
                binding.completed = false
                binding.videoWidth = player.videoWidth
                binding.videoHeight = player.videoHeight
                updateTransform(binding)
                try {
                    val cur = binding.spec
                    val saved = consumeSavedPosition(binding)
                    val durationMs = try {
                        player.duration
                    } catch (_: Throwable) {
                        -1
                    }
                    if (PLAYER_REPORTS) reports?.loads(binding.nodeId, durationMs)
                    var turned = false
                    if (VIDEO_PART) parts!![binding.nodeId]?.let { part ->
                        part.validate(durationMs)
                        // Only a video that had a player knows the duration.
                        if (saved != null && saved.durationMs > 0) part.joins(fileOf(binding))
                        part.enter(fileOf(binding))
                        // The app can set another part while the video is off screen.
                        turned = part.changed && part.turns(plays = saved?.ended == false && !effectivePaused(binding))
                    }
                    val part = partOf(binding)
                    val paused = held(binding) || effectivePaused(binding)
                    val length = if (VIDEO_CUTS && preview) endOf(binding, durationMs) else durationMs
                    if (VIDEO_CUTS && preview) saved?.preparePreview(length, effectivePaused(binding))
                    val from = saved?.positionMs?.takeIf { !turned }
                    val past = VIDEO_CUTS && preview && saved?.completed == true
                    val plan = planPreparedPlayback(
                        paused = paused,
                        loop = cur.loop,
                        savedPositionMs = if (!VIDEO_PART || part == null) from else from?.let { part.within(it, durationMs) } ?: part.start,
                        savedCompleted = past || saved?.ended == true && !turned,
                        durationMs = length,
                    )
                    player.isLooping = cur.loop && partOf(binding) == null
                    applyVolume(binding, player)
                    binding.appliedLoop = cur.loop
                    binding.appliedMuted = cur.muted
                    binding.appliedPaused = cur.paused
                    binding.appliedLifecyclePaused = pausedByLifecycle
                    binding.hasAppliedPlayback = true
                    binding.ended = plan.completed
                    binding.completed = !plan.shouldStart &&
                        (saved?.completed == true && !turned || atEnd(from ?: 0, endOf(binding, durationMs)))
                    if (plan.seekToMs != null) {
                        // Frames from before the part must not show.
                        go(binding, player, plan.seekToMs, back = !turned, wait = preview || VIDEO_PART && part != null)
                        if (plan.seekToMs > 0) leavePoster(binding)
                    }
                    if (plan.shouldStart) start(binding, player)
                    else if (VIDEO_CUTS && past && !effectivePaused(binding) && !saved.ended) {
                        player.finishAfterSeek { finish(binding, player, length) }
                    }
                    binding.controls?.syncState()
                } catch (_: Throwable) {
                }
            }
            mp.setOnErrorListener { player, what, extra ->
                android.util.Log.w("Exact", formatVideoErrorLog(binding.nodeId, what, extra, spec.bundled))
                if (binding.player === player) {
                    releasePlayer(binding)
                    if (PLAYER_REPORTS) reports?.fails(binding.nodeId)
                }
                true
            }
            binding.player = mp
            if (VIDEO_CUTS && preview) {
                mp.prepareCuts(context, spec.src, spec.bundled, spec.payload.substringAfter('\u0000'), { end ->
                    if (PLAYER_REPORTS && binding.player === mp) reports?.ends(binding.nodeId, end, goesOn = true)
                }) {
                    if (binding.player !== mp || destroyed) return@prepareCuts
                    releasePlayer(binding)
                    if (PLAYER_REPORTS) reports?.fails(binding.nodeId)
                }
            } else if (VIDEO_START && best) {
                mp.startVideo(context, address(spec.src).trim(), binding.widthPx, binding.heightPx, spec.fit) { url ->
                    if (binding.player !== mp || destroyed) return@startVideo
                    if (needsNewMaster(binding, binding.spec.fit)) return@startVideo rebuildPlayer(binding)
                    try {
                        mp.setDataSource(context, requireNotNull(webMediaUri(url)))
                        mp.prepareAsync()
                    } catch (_: Exception) {
                        releasePlayer(binding)
                        if (PLAYER_REPORTS) reports?.fails(binding.nodeId)
                    }
                }
            } else {
                mp.prepareAsync()
            }
        } catch (e: Throwable) {
            android.util.Log.w("Exact", formatVideoSetupErrorLog(binding.nodeId, spec.bundled, e))
            if (binding.player === mp) {
                releasePlayer(binding)
            } else {
                try {
                    mp.release()
                } catch (_: Throwable) {
                }
            }
            if (PLAYER_REPORTS) reports?.fails(binding.nodeId)
        }
    }

    private fun updateTransform(binding: VideoBinding, measuredW: Int = 0, measuredH: Int = 0) {
        val vw = binding.videoWidth.toFloat()
        val stacked = VIDEO_ALPHA && binding.spec.stacked
        val vh = if (stacked) binding.videoHeight * 0.5f else binding.videoHeight.toFloat()
        val tw = (if (measuredW > 0) measuredW else binding.view.width.takeIf { it > 0 } ?: binding.widthPx).toFloat()
        val th = (if (measuredH > 0) measuredH else binding.view.height.takeIf { it > 0 } ?: binding.heightPx).toFloat()
        if (vw <= 0f || vh <= 0f || tw <= 0f || th <= 0f) return

        val (sx, sy) = fitScale(binding.spec.fit, vw, vh, tw, th)
        if (stacked) {
            binding.fitX = sx
            binding.fitY = sy
            canvasView.invalidate()
        } else {
            binding.view.setTransform(Matrix().apply { setScale(sx, sy, tw * 0.5f, th * 0.5f) })
        }
        if (VIDEO_PICTURE) playbackChanged(binding)
    }

    private fun releasePlayer(binding: VideoBinding) {
        binding.prepared = false
        binding.completed = false
        binding.ended = false
        binding.hasAppliedPlayback = false
        binding.appliedRate = 1f
        if (binding.started) {
            binding.started = false
            if (VIDEO_PICTURE) playbackChanged(binding)
        }
        binding.moves = null
        if (VIDEO_PART) partOf(binding)?.rest()
        if (VIDEO_POSTER) {
            binding.framed = false
            binding.begun = false
            canvasView.invalidate()
        }
        if (VIDEO_ALPHA && binding.spec.stacked) {
            // The view keeps the last frame of this player, and the next file can have another size.
            binding.videoHeight = 0
            canvasView.invalidate()
        }
        if (PLAYER_REPORTS) reports?.follow(binding.nodeId, runs = false, paused = false)
        val mp = binding.player ?: return
        if (BACKGROUND_PLAYBACK) releaseStory(mp)
        binding.player = null
        try {
            mp.setOnPreparedListener(null)
            mp.setOnVideoSizeChangedListener(null)
            mp.setOnCompletionListener(null)
            mp.setOnErrorListener(null)
            mp.setSurface(null)
            mp.release()
        } catch (_: Throwable) {
        }
        binding.controls?.syncState()
    }

    private fun retireBinding(binding: VideoBinding, savePosition: Boolean) {
        if (savePosition) {
            capturePlaybackPosition(binding)
        }
        binding.controls?.detach()
        binding.controls = null
        releasePlayer(binding)
        binding.view.surfaceTextureListener = null
        binding.surface?.release()
        binding.surface = null
        val parent = binding.view.parent
        rootLayout.removeView(if (VIDEO_ALPHA && parent !== rootLayout) parent as? View else binding.view)
    }

    internal data class PreparedPlaybackPlan(
        val seekToMs: Int?,
        val shouldStart: Boolean,
        val completed: Boolean,
    )

    internal companion object {
        const val VIDEO_TAIL_MAGIC: Int = 0x45585644
        const val FLAG_CONTROLS: Int = 1 shl 5
        const val FLAG_CUTS = 1 shl 14
        /** The payload ends with the times of a part. */
        private const val FLAG_PART: Int = 1 shl 10

        fun isControlsInteractive(node: SceneNode): Boolean =
            !node.inert && !node.isDisabled && !node.isPointerNone

        /** Privacy-safe log formatter for playback errors: omits raw URLs and query tokens. */
        fun formatVideoErrorLog(nodeId: Int, what: Int, extra: Int, bundled: Boolean): String {
            val sourceKind = if (bundled) "bundled" else "remote"
            return "video playback error node=$nodeId source=$sourceKind what=$what extra=$extra"
        }

        /** Privacy-safe log formatter for player setup failures: omits raw URLs and exception messages. */
        fun formatVideoSetupErrorLog(nodeId: Int, bundled: Boolean, err: Throwable): String {
            val sourceKind = if (bundled) "bundled" else "remote"
            val kind = err.javaClass.simpleName.ifEmpty { "Throwable" }
            return "video setup failed node=$nodeId source=$sourceKind error=$kind"
        }

        fun projectVideoGeometry(
            scene: SceneState,
            node: SceneNode,
            hiddenReorderRowId: Int = 0,
            density: Float = 0f,
            transformFor: (Int) -> GestureController.TransformState? = { null },
        ): VideoProjection? {
            if (node.kind != KIND_VIDEO) return null
            return projectMediaGeometry(scene, node, hiddenReorderRowId, density, transformFor)
        }

        fun planPreparedPlayback(
            paused: Boolean,
            loop: Boolean,
            savedPositionMs: Int?,
            savedCompleted: Boolean,
            durationMs: Int,
        ) = preparedPosition(paused, loop, savedPositionMs, savedCompleted, durationMs)
    }
}

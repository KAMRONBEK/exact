package exact.android

import java.nio.ByteBuffer
import java.nio.ByteOrder

// Decoding a scene delta: truncated tails are refused and a whole delta keeps the scroll offset.

internal fun emptyScene(): ByteBuffer {
    val buf = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN)
    buf.putLong(1L) // revision
    buf.putInt(1) // generation
    buf.put(1.toByte()) // whole
    // Counts for roots, removals, renewals, nodes, gestures, removed gestures, styles and reorders.
    repeat(8) { buf.putInt(0) }
    return buf
}

internal fun ByteBuffer.bytes() = array().copyOf(position())

internal fun testTruncatedEntriesTailThrowsFailClosed() {
    // Construct a delta whose ENTR tail claims count=2 entries (72 bytes) but provides only 36 bytes.
    val buf = emptyScene()
    buf.putInt(ENTRIES_TAIL_MAGIC)
    buf.putInt(2) // count = 2
    // Write only 1 entry (36 bytes), truncating entry 2.
    buf.putLong(10L) // visit
    buf.putInt(1) // nodeId
    buf.putInt(0) // outlet
    buf.putFloat(0f) // colX
    buf.putFloat(0f) // colW
    buf.putInt(0) // order
    buf.putInt(0) // modalGroup
    buf.put(0.toByte()) // column
    buf.put(0.toByte()) // presentation
    buf.put(1.toByte()) // flags
    buf.put(0.toByte()) // pad
    requireThrows("truncated ENTR tail") {
        SceneState().applyDelta(buf.bytes())
    }
    requireThrows("ENTR magic with missing count") {
        SceneState().applyDelta(emptyScene().putInt(ENTRIES_TAIL_MAGIC).bytes())
    }
}

internal fun testTruncatedExglTailThrowsWithoutMutatingTier2Host() {
    val scene = SceneState()
    val node = SceneNode(42)
    scene.nodes[42] = node
    val host = Tier2Host()

    // First apply a valid EXGL tail so host holds an entry for node 42.
    val good = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
    good.putInt(ExglWire.TAIL_MAGIC)
    good.putInt(1) // 1 face
    good.putInt(0)
    val fBytes = "sans-serif".toByteArray(Charsets.UTF_8)
    good.putInt(fBytes.size)
    good.put(fBytes)
    good.putInt(1) // 1 update
    good.putInt(42)
    val wBytes = "valid-wire".toByteArray(Charsets.UTF_8)
    good.putInt(wBytes.size)
    good.put(wBytes)
    good.putInt(0) // 0 removed
    good.flip()
    var dirtyCount = 0
    host.applyTail(good, scene) { dirtyCount++ }
    requireHybridEquals(1, dirtyCount, "valid EXGL tail marks node dirty")

    // Now feed a truncated EXGL tail (claims 1 update + 1 removal, truncated before removal id).
    val bad = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
    bad.putInt(ExglWire.TAIL_MAGIC)
    bad.putInt(0) // 0 faces
    bad.putInt(1) // 1 update
    bad.putInt(42)
    val w2 = "corrupt-overwrite".toByteArray(Charsets.UTF_8)
    bad.putInt(w2.size)
    bad.put(w2)
    bad.putInt(1) // claims 1 removed id, but 0 bytes follow!
    bad.flip()
    var badDirty = 0
    requireThrows("truncated EXGL tail") {
        host.applyTail(bad, scene) { badDirty++ }
    }
    requireHybridEquals(0, badDirty, "truncated EXGL tail must not mutate node state before failing")

    // Negative faceCount must also throw rather than returning silently.
    val neg = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN)
    neg.putInt(ExglWire.TAIL_MAGIC)
    neg.putInt(-1)
    neg.flip()
    requireThrows("negative EXGL face count") {
        host.applyTail(neg, scene) {}
    }
}

internal fun testTruncatedRun() {
    // The ellipsis is drawn at byte 2 but has no source bytes of its own.
    val run = ExglWire.GlyphRun(
        0, 18f.toBits(), 0, 0, intArrayOf(1, 2),
        floatArrayOf(0f, 0f, 10f, 0f), floatArrayOf(10f, 8f), intArrayOf(0, 2), intArrayOf(2, 2),
    )
    val line = ExglWire.DecodedLine(0f, 0f, 13f, 18f, 20f, listOf(run))
    val doc = ExglWire.DecodedDocument(3, listOf(line), "read", false)
    val visible = GlyphTextRenderer.selectionRects(doc, 0, 4).single()
    requireHybridEquals(10f, visible.right, "the control ends before the ellipsis")
    check(GlyphTextRenderer.selectionRects(doc, 2, 4).isEmpty())
}

internal fun testWholeDeltaPreservesScrollAcrossSameGenAndDropsOnRenewal() {
    fun singleScrollNodeDelta(
        revision: Long,
        nodeGen: Int,
        renewed: Boolean,
        textColor: Int,
        hasTextColor: Boolean,
    ): ByteArray {
        val buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(revision)
        buf.putInt(1) // scene generation
        buf.put(1.toByte()) // whole = true
        buf.putInt(1); buf.putInt(7) // roots = [7]
        buf.putInt(0) // removed
        if (renewed) { buf.putInt(1); buf.putInt(7) } else { buf.putInt(0) } // renewed
        buf.putInt(1) // 1 node
        buf.putInt(7) // id
        buf.put((MASK_GEOM or MASK_TEXT_STYLE or MASK_SCROLL).toByte())
        // MASK_GEOM
        buf.putInt(nodeGen)
        buf.put(KIND_BOX.toByte())
        buf.put(0.toByte()) // role
        buf.putInt(FLAG_SCROLLS)
        buf.putInt(0) // parent
        buf.putFloat(0f); buf.putFloat(0f); buf.putFloat(300f); buf.putFloat(600f)
        buf.put(0.toByte()) // inert
        // MASK_TEXT_STYLE
        buf.putInt(textColor)
        buf.putFloat(16f)
        buf.putShort(400.toShort())
        buf.putFloat(0f)
        buf.put(0.toByte())
        buf.put((if (hasTextColor) 28 else 12).toByte())
        buf.putFloat(1f)
        buf.put(0.toByte())
        buf.putShort(0.toShort())
        // MASK_SCROLL
        buf.putFloat(500f); buf.putFloat(1200f)
        buf.putFloat(Float.POSITIVE_INFINITY); buf.putFloat(Float.POSITIVE_INFINITY)
        // gestures, removed gestures, styles, reorders
        repeat(4) { buf.putInt(0) }
        return buf.bytes()
    }

    val scene = SceneState()
    scene.applyDelta(singleScrollNodeDelta(1L, nodeGen = 3, renewed = false, textColor = 0, hasTextColor = true))
    val first = scene.nodes[7]!!
    requireHybridTrue(first.hasTextColor) { "transparent black must preserve hasTextColor=true" }
    requireHybridEquals(3, (first.textFlags shr 2) and 3, "colour presence preserves underline and strike")
    requireHybridEquals(0, first.textColor, "transparent black ARGB")
    first.scrollX = 12f
    first.scrollY = 240f

    // Same generation, non-renewed whole refresh (e.g. live theme/palette change) preserves scroll.
    scene.applyDelta(singleScrollNodeDelta(2L, nodeGen = 3, renewed = false, textColor = 0, hasTextColor = false))
    val refreshed = scene.nodes[7]!!
    requireHybridEquals(12f, refreshed.scrollX, "whole theme refresh preserves scrollX")
    requireHybridEquals(240f, refreshed.scrollY, "whole theme refresh preserves scrollY")
    requireHybridTrue(!refreshed.hasTextColor) { "omitted colour clears hasTextColor" }

    // Renewed node ID drops saved scroll even when generation matches.
    scene.applyDelta(singleScrollNodeDelta(3L, nodeGen = 3, renewed = true, textColor = 0, hasTextColor = false))
    val renewedNode = scene.nodes[7]!!
    requireHybridEquals(0f, renewedNode.scrollX, "renewed node drops saved scrollX")
    requireHybridEquals(0f, renewedNode.scrollY, "renewed node drops saved scrollY")

    // New generation also drops saved scroll.
    renewedNode.scrollY = 180f
    scene.applyDelta(singleScrollNodeDelta(4L, nodeGen = 4, renewed = false, textColor = 0, hasTextColor = false))
    val nextGen = scene.nodes[7]!!
    requireHybridEquals(0f, nextGen.scrollY, "generation bump drops saved scrollY")
}

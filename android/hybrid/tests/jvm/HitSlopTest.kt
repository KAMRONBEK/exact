package exact.android

import android.view.View
import java.nio.ByteBuffer
import java.nio.ByteOrder

private class SlopBox(
    val id: Int,
    val parent: Int,
    val frame: List<Float>,
    val children: List<Int> = emptyList(),
    val slop: List<Float>? = null,
    val clip: Boolean = false,
    val scrolls: Boolean = false,
    val press: Boolean = children.isEmpty(),
)

private fun SceneState.publishSlop(revision: Long, whole: Boolean, boxes: List<SlopBox>) {
    val buf = ByteBuffer.allocate(4096).order(ByteOrder.LITTLE_ENDIAN)
    fun zeros(bytes: Int) = repeat(bytes) { buf.put(0) }
    buf.putLong(revision).putInt(1).put(if (whole) 1 else 0).putInt(1).putInt(1).putInt(0).putInt(0)
    buf.putInt(boxes.size)
    for (box in boxes) {
        buf.putInt(box.id).put(0xFF.toByte()).putInt(1)
        buf.put((if (box.scrolls) KIND_SCROLL else KIND_BOX).toByte()).put(ROLE_NONE.toByte())
        buf.putInt((if (box.scrolls) FLAG_SCROLLS else 0) or (if (box.press) FLAG_PRESSABLE else 0))
        buf.putInt(box.parent)
        for (edge in box.frame) buf.putFloat(edge)
        zeros(1 + 52 + 16)
        buf.putFloat(1f) // opacity
        zeros(3)
        buf.put(if (box.clip) 1 else 0).putFloat(0f).putFloat(0f).putFloat(box.frame[2]).putFloat(box.frame[3])
        zeros(16)
        buf.putInt(box.children.size)
        for (child in box.children) buf.putInt(child)
        zeros(5 * 4)
        if (box.slop != null) {
            buf.put(0x20)
            for (edge in box.slop) buf.putFloat(edge)
        }
        zeros(1)
    }
    zeros(16)
    applyDelta(buf.array().copyOf(buf.position()))
}

internal fun testHitSlop() {
    fun scene(vararg boxes: SlopBox) = SceneState().apply { publishSlop(1, true, boxes.asList()) }
    fun SceneState.expect(id: Int, x: Float, y: Float, name: String) =
        requireHybridEquals(id, hitTestScene(this, 0, { null }, x, y).pressableId, name)
    val page = listOf(0f, 0f, 300f, 300f)
    val even = List(4) { 14f }

    // The button leaves its header at the bottom, so the header's box cannot end the search.
    val header = scene(
        SlopBox(1, 0, page, listOf(2)),
        SlopBox(2, 1, listOf(0f, 0f, 300f, 40f), listOf(3)),
        SlopBox(3, 2, listOf(40f, 10f, 20f, 20f), slop = listOf(2f, 4f, 16f, 8f)),
    )
    for ((point, hit) in listOf(
        (50f to 20f) to 3, (50f to 8f) to 3, (50f to 7f) to 0, (64f to 20f) to 3, (65f to 20f) to 0,
        (32f to 20f) to 3, (31f to 20f) to 0, (50f to 46f) to 3, (50f to 47f) to 0,
    )) header.expect(hit, point.first, point.second, "asymmetric slop at $point")
    val hit = hitTestScene(header, 0, { null }, 33f, 45f)
    requireHybridEquals(
        listOf(40f, 10f, 20f, 20f), hit.run { listOf(pressableX, pressableY, pressableW, pressableH) },
        "the press keeps the box",
    )
    requireHybridEquals(View.NO_ID, CanvasAccessibility.hitVirtualAt(header, 50f, 45f, 300f, 300f), "TalkBack ignores slop")

    header.publishSlop(2, false, listOf(SlopBox(3, 2, listOf(40f, 10f, 20f, 20f))))
    header.expect(0, 50f, 45f, "a full record without slop")
    header.expect(3, 50f, 20f, "the box without slop")
    header.publishSlop(3, false, listOf(SlopBox(3, 2, listOf(40f, 10f, 20f, 20f), slop = even)))
    header.expect(3, 50f, 43f, "slop that a later record adds")

    for (front in listOf(3, 2)) {
        val overlap = scene(
            SlopBox(1, 0, page, if (front == 3) listOf(2, 3) else listOf(3, 2)),
            SlopBox(2, 1, listOf(100f, 100f, 40f, 40f)),
            SlopBox(3, 1, listOf(150f, 100f, 20f, 40f), slop = listOf(0f, 20f, 0f, 20f)),
        )
        overlap.expect(front, 135f, 120f, "$front is in front")
        overlap.expect(2, 125f, 120f, "past the slop")
        overlap.expect(3, 145f, 120f, "between the boxes")
    }

    for (cut in listOf("clip", "scroll", "none")) {
        val held = scene(
            SlopBox(1, 0, page, listOf(2)),
            SlopBox(2, 1, listOf(0f, 0f, 100f, 100f), listOf(3), clip = cut == "clip", scrolls = cut == "scroll"),
            SlopBox(3, 2, listOf(40f, 80f, 20f, 20f), slop = even),
        )
        held.expect(3, 50f, 70f, "slop inside its $cut parent")
        held.expect(if (cut == "none") 3 else 0, 50f, 110f, "slop past its $cut parent")
    }
    val clipped = scene(
        SlopBox(1, 0, page, listOf(2)),
        SlopBox(2, 1, listOf(40f, 40f, 20f, 20f), slop = even, clip = true),
    )
    clipped.expect(0, 50f, 65f, "a box that clips has no slop")
    clipped.expect(2, 50f, 50f, "its box still takes the pointer")

    // An authored zero-height wrapper, and a pressable row around a pressable button.
    val nested = scene(
        SlopBox(1, 0, page, listOf(2, 4)),
        SlopBox(2, 1, listOf(0f, 0f, 100f, 0f), listOf(3)),
        SlopBox(3, 2, listOf(10f, 0f, 20f, 20f), slop = even),
        SlopBox(4, 1, listOf(0f, 100f, 200f, 60f), listOf(5), press = true),
        SlopBox(5, 4, listOf(20f, 20f, 20f, 20f), slop = listOf(10f, 10f, 10f, 10f)),
    )
    nested.expect(3, 20f, 30f, "slop under a zero-height wrapper")
    nested.expect(5, 45f, 130f, "the button in the row")
    nested.expect(4, 60f, 130f, "the row past the slop")
}

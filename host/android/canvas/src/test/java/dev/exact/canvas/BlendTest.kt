package dev.exact.canvas

import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.HardwareRenderer
import android.graphics.RenderNode
import java.nio.IntBuffer
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Op 56: a picture blended onto what is drawn below it by CSS `mix-blend-mode`. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class BlendTest {
    private fun f(value: Int) = value.toFloat().toRawBits()
    private val identity = intArrayOf(1, f(1), 0, 0, f(1), 0, 0)
    private val teal = 0xff34f1ec.toInt()
    private val pink = 0xfffd2f7c.toInt()
    /** `#fd2f7c` multiplied onto `#34f1ec`, as Chrome draws svg-overprint. */
    private val multiplied = Color.rgb(52, 44, 115)

    private fun backdrop(x: Int, w: Int) = intArrayOf(2, teal, f(x), 0, f(w), f(10)) + IntArray(8)
    private fun picture(x: Int) = intArrayOf(8, 1, f(x), 0, f(10), f(10))
    private fun player(width: Int) = Player(emptyMap()).apply {
        this.width = width; height = 10
        val ink = Bitmap.createBitmap(10, 10, Bitmap.Config.ARGB_8888).apply { eraseColor(pink) }
        image = { if (it == 1) ink else null }
    }

    private fun assertColor(expected: Int, actual: Int) {
        for (shift in intArrayOf(0, 8, 16, 24)) {
            val (e, a) = (expected ushr shift and 0xff) to (actual ushr shift and 0xff)
            assertTrue("${Integer.toHexString(actual)} is not ${Integer.toHexString(expected)}", Math.abs(e - a) <= 1)
        }
    }

    @Test fun eachCssModeHasItsPaintMode() {
        assertNull(mixBlendMode(0))
        assertEquals(BlendMode.MULTIPLY, mixBlendMode(1))
        assertEquals(BlendMode.SOFT_LIGHT, mixBlendMode(9))
        assertEquals(BlendMode.LUMINOSITY, mixBlendMode(15))
        assertNull(mixBlendMode(16))
    }

    /** The blend reads what the stream drew below the picture, and only the next picture takes it. */
    @Test fun aBlendedPictureMultipliesItsBackdropAndTheNextDrawsNormally() {
        val ops = identity + backdrop(0, 30) + intArrayOf(56, 1) + picture(0) + picture(10) + picture(20)
        val bitmap = Bitmap.createBitmap(30, 10, Bitmap.Config.ARGB_8888)
        player(30).replay(Canvas(bitmap), IntBuffer.wrap(ops), 0, ops.size)
        assertColor(multiplied, bitmap.getPixel(5, 5))
        assertColor(pink, bitmap.getPixel(15, 5))
        assertColor(pink, bitmap.getPixel(25, 5))
    }

    /** An opacity group (op 7) is an isolation group: its blended picture sees the group's own transparent
     * backdrop, not the teal under the group. */
    @Test fun aGroupIsolatesItsBlend() {
        val ops = identity + backdrop(0, 20) + intArrayOf(56, 1) + picture(0) +
            intArrayOf(7, 1f.toRawBits(), 56, 1) + picture(10) + intArrayOf(6)
        val bitmap = Bitmap.createBitmap(20, 10, Bitmap.Config.ARGB_8888)
        player(20).replay(Canvas(bitmap), IntBuffer.wrap(ops), 0, ops.size)
        assertColor(multiplied, bitmap.getPixel(5, 5))
        assertColor(pink, bitmap.getPixel(15, 5))
    }

    /** A scroller's row is its own RenderNode, drawn into the page's: HWUI draws the row into the page's target, so
     * its blended picture reads the page's backdrop. */
    @Test fun aBlendReachesThroughARowNode() {
        val row = RenderNode("row").apply { setPosition(0, 0, 20, 10) }
        val inRow = identity + intArrayOf(56, 1) + picture(0) + picture(10)
        val player = player(20)
        player.replay(row.beginRecording(), IntBuffer.wrap(inRow), 0, inRow.size, into = row)
        row.endRecording()
        val page = RenderNode("page").apply { setPosition(0, 0, 20, 10) }
        val canvas = page.beginRecording()
        val under = identity + backdrop(0, 20)
        player.replay(canvas, IntBuffer.wrap(under), 0, under.size)
        canvas.drawRenderNode(row)
        page.endRecording()
        val hardware = HardwareRenderer::class.java.getDeclaredMethod("createHardwareBitmap", RenderNode::class.java,
            Int::class.javaPrimitiveType, Int::class.javaPrimitiveType).invoke(null, page, 20, 10) as Bitmap
        val pixels = hardware.copy(Bitmap.Config.ARGB_8888, false)
        try {
            assertColor(multiplied, pixels.getPixel(5, 5))
            assertColor(pink, pixels.getPixel(15, 5))
        } finally { pixels.recycle(); hardware.recycle() }
    }
}

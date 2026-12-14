package dev.exact.canvas

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.nio.IntBuffer

/** An SVG pattern's `SHADER` (kind 3, `canvas/gradient.rs`): its tile, a picture, repeated under the op's matrix. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], manifest = Config.NONE)
class ShadersTest {
    /** `[43, 15, 3, 1, picture, 0×5, m×6, 0]`, as the recorder writes it. */
    private fun pattern(picture: Int, m: FloatArray): IntBuffer {
        val words = intArrayOf(43, 15, Shaders.PATTERN, 1, picture, 0, 0, 0, 0, 0) +
            IntArray(6) { java.lang.Float.floatToIntBits(m[it]) } + intArrayOf(0)
        return IntBuffer.wrap(words)
    }

    /** A 2×2 tile: red on the left column, blue on the right. */
    private val tile = Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888).apply {
        setPixel(0, 0, RED); setPixel(0, 1, RED); setPixel(1, 0, BLUE); setPixel(1, 1, BLUE)
    }

    @Test fun aPatternRepeatsItsTileUnderTheOpsMatrix() {
        // The tile's pixels drawn at four device pixels each, from x = 1.
        val shader = Shaders.read(pattern(9, floatArrayOf(4f, 0f, 0f, 4f, 1f, 0f)), 0, image = { if (it == 9) tile else null })
        assertTrue(shader is BitmapShader)
        val local = Matrix()
        shader!!.getLocalMatrix(local)
        val values = FloatArray(9).also { local.getValues(it) }
        assertEquals(4f, values[Matrix.MSCALE_X]); assertEquals(1f, values[Matrix.MTRANS_X])

        val out = Bitmap.createBitmap(20, 4, Bitmap.Config.ARGB_8888)
        Canvas(out).drawRect(0f, 0f, 20f, 4f, Paint().apply { this.shader = shader })
        // From x = 1: the red column for 4 pixels, the blue for 4, then the tile again. Skia filters the tile, so each
        // pixel is read by which colour it mostly is.
        assertEquals("rbrb", listOf(2, 6, 10, 14).joinToString("") { x -> mostly(out.getPixel(x, 1)) })
        // Left of the origin the tile repeats too: x = 0 is the previous tile's blue column.
        assertEquals("b", mostly(out.getPixel(0, 1)))
    }

    private fun mostly(pixel: Int) = if (android.graphics.Color.red(pixel) > android.graphics.Color.blue(pixel)) "r" else "b"

    @Test fun aPatternWhosePictureIsGoneDrawsNothing() {
        assertNull(Shaders.read(pattern(9, floatArrayOf(1f, 0f, 0f, 1f, 0f, 0f)), 0, image = { null }))
    }

    private companion object {
        const val RED = 0xFFFF0000.toInt()
        const val BLUE = 0xFF0000FF.toInt()
    }
}

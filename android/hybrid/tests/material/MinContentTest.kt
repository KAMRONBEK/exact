package exact.android

import android.graphics.Typeface
import android.text.Layout
import android.text.SpannableString
import android.text.Spanned
import android.text.TextPaint
import android.text.style.StyleSpan
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.ceil
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class MinContentTest {
    private val measurer = PlanTextMeasurer(2f, null, null)
    private val out = FloatArray(3)

    private fun measure(text: String, offer: Float, spacing: Float = 0f, runs: ByteArray? = null): Pair<Float, Float> {
        measurer.measureRuns(text, 16f, 400, 0, false, 20f, spacing, false, offer, 0, out, runs)
        return out[0] to out[1]
    }

    private fun width(text: CharSequence, spacing: Float = 0f): Float {
        val paint = TextPaint(TextPaint.ANTI_ALIAS_FLAG).apply { textSize = 32f; letterSpacing = spacing / 16f }
        return ceil(ceil(Layout.getDesiredWidth(text, paint)) / 2f)
    }

    /** The words where Android's line breaker allows a break between them. */
    @Test
    fun minContentIsTheLongestWord() {
        val family = "\uD83D\uDC68\u200D\uD83D\uDC69\u200D\uD83D\uDC67"
        for (words in listOf(
            listOf("Several ", "words"),
            listOf("unbreakable"),
            // Without hyphenation StaticLayout breaks at no hyphen, soft or hard.
            listOf("a ", "well-known ", "fact"),
            listOf("extra\u00ADordinary ", "care"),
            listOf("日", "本、", "語"),
            listOf("x", family, family, "y"),
            // After other text StaticLayout moves a whole URL to the next line, and forgets the breaks before that.
            listOf("See ", "https://example.com"),
            listOf("Write ", "to ", "someone@example.com"),
            listOf("no\u00A0break\u00A0here ", "a"),
            listOf("three\n", "forced\n", "lines"),
            listOf("ภาษา", "ไทย"),
            listOf("שלום ", "עולם"),
        )) for (spacing in listOf(0f, 3f)) {
            val text = words.joinToString("")
            val (width, height) = measure(text, -0f, spacing)
            assertEquals(text, words.maxOf { width(it.trimEnd(' ', '\n'), spacing) }, width, 0f)
            // The box laid out at that width has the same lines.
            assertEquals(text, width to height, measure(text, width, spacing).let { minOf(it.first, width) to it.second })
            assertTrue(text, height <= 20f * words.size)
        }
    }

    @Test
    fun aWordOfSeveralRunsStaysWhole() {
        val text = "unbelievable stuff"
        val runs = ByteBuffer.allocate(3 * 18).order(ByteOrder.LITTLE_ENDIAN)
        for ((end, weight) in listOf(2 to 400, 8 to 700, text.length to 400)) {
            runs.putInt(end).putFloat(16f).putShort(weight.toShort()).putShort(0).put(0).put(0).putFloat(0f)
        }
        val word = SpannableString("unbelievable").apply {
            setSpan(StyleSpan(Typeface.BOLD), 2, 8, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        val (width, height) = measure(text, -0f, runs = runs.array())
        assertEquals(width(word), width, 0f)
        assertEquals(40f, height, 0f)
    }

    /** The host offers no width for `white-space: pre`, whose lines end only at a forced break. */
    @Test
    fun withoutAWidthTheLongestLineIsTheAnswer() {
        assertEquals(width("the longer line"), measure("a line\nthe longer line", Float.POSITIVE_INFINITY).first, 0f)
    }

    @Test
    fun aZeroOfferStillBreaksInsideAWord() {
        assertTrue(measure("words", 0f).first < width("words") / 2)
    }
}

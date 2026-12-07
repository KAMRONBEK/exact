package dev.exact.canvas

import android.content.Context
import android.view.View
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.nio.IntBuffer

/**
 * A native view's props come in every paint stream (op 28). A map's markers make them hundreds of KB, and decoding
 * then parsing them on the main thread each paint cost a sheet drag or a tab switch 10-30 ms a frame. Props of
 * [CACHED_PROPS] or more are decoded and parsed again only when their words change; shorter ones are not kept.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PropsDecodedTest {
    private val cache = PropsDecoded()

    /** `{"markers":"xxxx…"}` of [size] bytes: [fill] repeated, so two of one size differ only where a test says. */
    private fun props(size: Int, fill: Char = 'a', tail: String = ""): String {
        val head = """{"markers":""""
        val rest = "\"}"
        return head + fill.toString().repeat(size - head.length - rest.length - tail.length) + tail + rest
    }

    /** The words an op 28 carries: the text's UTF-8 bytes, four to a word, low byte first, after [lead] other words. */
    private fun words(text: String, lead: Int = 3): Pair<IntBuffer, Int> {
        val bytes = text.toByteArray()
        val ints = IntArray(lead + (bytes.size + 3) / 4) { -1 }
        for (k in bytes.indices) {
            val w = lead + k / 4
            ints[w] = (if (k % 4 == 0) 0 else ints[w]) or ((bytes[k].toInt() and 255) shl (8 * (k % 4)))
        }
        return IntBuffer.wrap(ints) to bytes.size
    }

    private fun decode(id: Int, text: String, lead: Int = 3): String {
        val (b, len) = words(text, lead)
        return cache.decode(id, b, lead, len)
    }

    @Test fun largePropsThatDoNotChangeAreDecodedOnceAndGiveTheSameString() {
        val text = props(330_000)
        val first = decode(1, text)
        assertEquals(text, first)
        repeat(5) { assertSame(first, decode(1, text)) }
        assertEquals(1, cache.decodes)
    }

    @Test fun largePropsThatDoNotChangeAreParsedOnce() {
        val text = props(330_000)
        val json = cache.parse(1, decode(1, text))
        repeat(5) { assertSame(json, cache.parse(1, decode(1, text))) }
        assertEquals(1, cache.parses)
        assertEquals(text.length, json.toString().length)
    }

    @Test fun largePropsThatChangeAreDecodedAndParsedAgain() {
        val a = props(10_000)
        val b = props(10_000, 'b')
        val first = cache.parse(1, decode(1, a))
        val second = cache.parse(1, decode(1, b))
        assertEquals(a, first.toString())
        assertEquals(b, second.toString())
        assertNotSame(first, second)
        assertEquals(2, cache.decodes)
        assertEquals(2, cache.parses)
        // Back to the first: it was replaced, so it is decoded again and not served from before.
        assertEquals(a, cache.parse(1, decode(1, a)).toString())
        assertEquals(3, cache.parses)
    }

    @Test fun oneByteChangedAtTheSameLengthIsNotTakenForTheSameProps() {
        val a = props(CACHED_PROPS + 1, 'a')
        // Last byte before the closing quote and brace, and a byte in a word that is not the last.
        for (at in listOf(0, 7, 100, 3000)) {
            val flipped = StringBuilder(a).also { it.setCharAt(14 + at, 'b') }.toString()
            assertEquals(a.length, flipped.length)
            val c = PropsDecoded()
            val (wa, la) = words(a); val (wb, lb) = words(flipped)
            assertEquals(a, c.decode(1, wa, 3, la))
            assertEquals(flipped, c.decode(1, wb, 3, lb))
            assertEquals(2, c.decodes)
            assertEquals(flipped, c.parse(1, flipped).toString())
        }
    }

    @Test fun propsOfADifferentLengthWithTheSameStartAreDecodedAgain() {
        val a = props(5000)
        decode(1, a)
        assertEquals(a + " ", decode(1, a + " "))
        assertEquals(2, cache.decodes)
    }

    @Test fun aLengthThatChangesWithinTheSameWordIsNotTakenForTheSameProps() {
        // 4097 and 4098 bytes are both 1025 words, and the extra byte is a 0 the last word already held as padding.
        val a = props(4097)
        assertEquals(a, decode(1, a))
        val longer = a + "\u0000"
        assertEquals(4098, longer.toByteArray().size)
        assertEquals(longer, decode(1, longer))
        assertEquals(2, cache.decodes)
        // And back to the shorter, which is decoded again and not served as the longer.
        assertEquals(a, decode(1, a))
        assertEquals(3, cache.decodes)
    }

    @Test fun paddingPastTheLengthInTheLastWordIsNotPartOfTheProps() {
        val a = props(4097)
        val (b1, len) = words(a)
        val (b2, _) = words(a)
        // The stream may leave anything in the last word's bytes past the props' end.
        val last = 3 + (len + 3) / 4 - 1
        b2.put(last, b2.get(last) or (0x5A shl 8) or (0x7E shl 16) or (0x33 shl 24))
        val first = cache.decode(1, b1, 3, len)
        assertSame(first, cache.decode(1, b2, 3, len))
        assertEquals(1, cache.decodes)
    }

    @Test fun theViewThatWasUsedLeastRecentlyIsTheOneDropped() {
        val texts = (0 until 9).map { props(5000, 'a' + it) }
        for (id in 0 until 8) decode(id, texts[id])
        assertEquals(8, cache.decodes)
        // View 0 is the oldest; a hit makes it the newest.
        assertSame(decode(0, texts[0]), decode(0, texts[0]))
        assertEquals(8, cache.decodes)
        // A ninth view drops view 1, not the hot view 0.
        decode(8, texts[8])
        assertEquals(9, cache.decodes)
        decode(0, texts[0])
        assertEquals(9, cache.decodes)
        decode(1, texts[1])
        assertEquals(10, cache.decodes)
    }

    @Test fun clearForgetsEveryView() {
        val text = props(5000)
        val json = cache.parse(1, decode(1, text))
        cache.clear()
        decode(1, text)
        assertEquals(2, cache.decodes)
        assertNotSame(json, cache.parse(1, decode(1, text)))
        assertEquals(2, cache.parses)
    }

    @Test fun smallPropsAreDecodedAndParsedEveryTimeAndKeepNothing() {
        val text = props(CACHED_PROPS - 1)
        val first = cache.parse(1, decode(1, text))
        val second = cache.parse(1, decode(1, text))
        assertEquals(text, first.toString())
        assertNotSame(first, second)
        assertEquals(2, cache.decodes)
        assertEquals(2, cache.parses)
    }

    @Test fun propsOfExactlyTheLimitAreKept() {
        val text = props(CACHED_PROPS)
        decode(1, text); decode(1, text)
        assertEquals(1, cache.decodes)
    }

    @Test fun aViewIdUsedForAnotherNodeNeverGetsTheOldViewsProps() {
        val old = props(20_000, 'a')
        val other = props(20_000, 'b')
        val oldJson = cache.parse(7, decode(7, old))
        // The same id now draws other props, as when its node is removed and another takes the id.
        val next = cache.parse(7, decode(7, other))
        assertNotSame(oldJson, next)
        assertEquals(other, next.toString())
        // And the old props coming back to it are not served from before either.
        assertEquals(old, cache.parse(7, decode(7, old)).toString())
    }

    @Test fun twoViewsWithTheSamePropsKeepTheirOwnAndBothAreCorrect() {
        val text = props(20_000)
        val a = cache.parse(1, decode(1, text))
        val b = cache.parse(2, decode(2, text))
        assertNotSame(a, b)
        assertEquals(text, a.toString()); assertEquals(text, b.toString())
        assertSame(a, cache.parse(1, decode(1, text)))
        assertSame(b, cache.parse(2, decode(2, text)))
        assertEquals(2, cache.decodes)
        assertEquals(2, cache.parses)
    }

    @Test fun aViewThatDropsToSmallPropsAndBackIsDecodedAgain() {
        val big = props(20_000)
        decode(1, big)
        decode(1, props(100))
        assertEquals(big, decode(1, big))
        assertEquals(3, cache.decodes)
    }

    @Test fun aParseOfTextThatIsNotTheViewsLastPropsIsNotKept() {
        val text = props(20_000)
        decode(1, text)
        val other = props(20_000, 'b')
        val parsed = cache.parse(1, other)
        assertEquals(other, parsed.toString())
        // The text kept for view 1 is still its own, with no parse made for it.
        assertEquals(text, cache.parse(1, text).toString())
        assertEquals(2, cache.parses)
    }

    @Test fun moreViewsThanAreKeptStillAnswerEachRightAndTheOldestStartAgain() {
        val texts = (0 until 12).map { props(10_000, 'a' + it) }
        repeat(2) { for ((id, t) in texts.withIndex()) assertEquals(t, cache.parse(id, decode(id, t)).toString()) }
        // Round one: 12 decodes. Round two: view 0..3 were dropped for 8..11 and each drops the next, so all 12 again.
        assertEquals(24, cache.decodes)
        // A view kept at the end is served from the cache.
        val before = cache.decodes
        assertEquals(texts[11], decode(11, texts[11]))
        assertEquals(before, cache.decodes)
    }

    @Test fun textWithMultiByteCharactersAndAnyLengthRoundTripsFromAnyOffset() {
        for (extra in 0..3) {
            val text = props(6000 + extra, 'ж', tail = "Ташкент")
            for (lead in listOf(0, 3, 16)) assertEquals(text, decode(extra * 10 + lead, text, lead))
        }
        val small = """{"name":"Ташкент","n":1}"""
        assertEquals(small, decode(99, small))
    }

    @Test fun anEmptyPropsStringIsDecoded() {
        assertEquals("", decode(1, ""))
    }

    @Test fun ensureParsesModuleViewsWithTheFunctionItIsGiven() {
        val made = ArrayList<String>()
        val holder = object : NativeModule {
            override fun create(context: Context, props: JSONObject): View = View(context).also { made += "create" }
            override fun update(view: View, props: JSONObject) { made += "update" }
        }
        val natives = Natives(RuntimeEnvironment.getApplication(), { File(".") }, mapOf("x-holder" to holder))
        val parses = ArrayList<String>()
        val text = """{"module":"x-holder","pad":"${"p".repeat(CACHED_PROPS)}"}"""
        repeat(3) { natives.ensure(5, 2, 100, 100, text, 0, parse = { parses += it; JSONObject(it) }) }
        assertEquals(listOf(text, text, text), parses)
        assertEquals(1, made.count { it == "create" })
        // A kind that has no props to read does not parse at all.
        parses.clear()
        natives.ensure(6, 5, 100, 100, """{"gen":1}""", 0, parse = { parses += it; JSONObject(it) })
        assertTrue(parses.isEmpty())
    }
}

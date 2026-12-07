package dev.exact.canvas

import org.json.JSONObject
import java.nio.IntBuffer

/** Props at least this long (a map's markers) are kept per view and compared before they are decoded again. */
internal const val CACHED_PROPS = 4096

/** Views whose large props are kept at once; one more starts by dropping the oldest. */
private const val KEPT_VIEWS = 8

/**
 * Op 28's props, decoded and parsed again only when they change. Every stream that paints carries each native view's
 * props, and a map's markers make them hundreds of KB: decoding them a byte at a time and parsing them with org.json on
 * the main thread, whether or not they had changed, cost each frame of a sheet's drag or a tab switch 10-30 ms on a
 * phone.
 *
 * A view's props of [CACHED_PROPS] or more are kept as the stream's own words, and a stream whose words are the same
 * gets the same [String] and its parse back. The key is the words themselves (compared one by one), not the view's id
 * or the buffer's identity, so a view recycled for another node, one removed and made again, and props that change
 * by one byte, at the same length or the same word count, all decode afresh when they differ and share nothing when
 * they do not. Shorter props take the plain path and keep nothing.
 *
 * The [JSONObject] handed back is shared between streams: it is only read. Used on the main thread, where a stream is
 * ingested, and not safe elsewhere.
 */
internal class PropsDecoded {
    private class Kept(val len: Int, val words: IntArray, val text: String) { var json: JSONObject? = null }

    /** Least recently used first: a hit moves a view to the end, and one more than [KEPT_VIEWS] drops the first. */
    private val kept = LinkedHashMap<Int, Kept>(16, 0.75f, true)

    /** Forgets every view's props, as a view leaving the window should. */
    fun clear() = kept.clear()

    /** How many times props were decoded to text, and how many times text was parsed, for the tests. */
    var decodes = 0
        private set
    var parses = 0
        private set

    /** The [len] bytes of view [id]'s props, packed four to a word of [b] from [at] (op 28's tail). */
    fun decode(id: Int, b: IntBuffer, at: Int, len: Int): String {
        val words = (len + 3) / 4
        if (len < CACHED_PROPS) {
            if (kept.isNotEmpty()) kept.remove(id)
            decodes++
            return text(len) { b.get(at + it) }
        }
        // The last word's bytes past [len] are padding, whatever the stream left there: not part of the props.
        val last = words - 1
        val mask = if (len % 4 == 0) -1 else (1 shl 8 * (len % 4)) - 1
        val was = kept[id]
        if (was != null && was.len == len) {
            var same = true
            for (k in 0 until words) {
                val w = if (k == last) b.get(at + k) and mask else b.get(at + k)
                if (w != was.words[k]) { same = false; break }
            }
            if (same) return was.text
        }
        val raw = IntArray(words) { if (it == last) b.get(at + it) and mask else b.get(at + it) }
        decodes++
        val now = Kept(len, raw, text(len) { raw[it] })
        if (was == null && kept.size >= KEPT_VIEWS) kept.remove(kept.keys.first())
        kept.remove(id)
        kept[id] = now
        return now.text
    }

    /** [props], view [id]'s text from [decode], parsed; the parse a large one had last stream, when it is the same text. */
    fun parse(id: Int, props: String): JSONObject {
        val was = kept[id]?.takeIf { it.text == props }
        was?.json?.let { return it }
        parses++
        return JSONObject(props).also { was?.json = it }
    }

    private inline fun text(len: Int, word: (Int) -> Int): String {
        val bytes = ByteArray(len)
        for (k in 0 until len) bytes[k] = (word(k / 4) ushr (8 * (k % 4))).toByte()
        return String(bytes, Charsets.UTF_8)
    }
}

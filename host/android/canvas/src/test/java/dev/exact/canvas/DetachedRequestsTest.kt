package dev.exact.canvas

import java.lang.reflect.Modifier
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements

/**
 * With no activity to act on a request ([Requests.detached]), exact2 still hears back about every kind it waits on:
 * nothing else settles a share, a picker or a drag it asked for then. [asked] has a row for each kind the reader
 * knows, so a new kind is given its answer here or is said to have none.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE, shadows = [DetachedRequestsTest.Host::class])
class DetachedRequestsTest {
    /** exact2, as the reader reaches it with no owner: each call that settles something it waits on, with all that
     * names what it settles. */
    @Implements(Native::class, isInAndroidSdk = false)
    class Host {
        companion object {
            val heard = ArrayList<String>()
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun answer(id: Int, answer: String?) { heard += if (answer == null) "cancel $id" else "answer $id: $answer" }
            @JvmStatic @Implementation fun refuseModule(id: Int, error: String, message: String?) { heard += "refused $id: $error" }
            @JvmStatic @Implementation fun presence(answer: String) { heard += "presence ${JSONObject(answer).getLong("call")}" }
            /** A send's answer carries its ticket; the list that follows it answers nothing. */
            @JvmStatic @Implementation fun activities(report: String) {
                val answer = JSONObject(report)
                if (answer.has("ticket")) heard += "activity ${answer.getLong("ticket")}: ${answer.getInt("status")}"
            }
            @JvmStatic @Implementation fun media(id: Int, slot: Int, generation: Int, session: Long, event: String, payload: String, state: String) {
                heard += "media $id, slot $slot, generation $generation, session $session: $event: $payload"
            }
            @JvmStatic @Implementation fun journal(line: String) { heard += "journal: $line" }
            @JvmStatic @Implementation fun liftEnded(lift: Int, taken: Boolean) { heard += "lift $lift ended, taken $taken" }
        }
    }

    private val owner = Exact.owner
    private val application = Activities.application

    @Before fun begin() {
        Exact.owner = null
        Activities.application = RuntimeEnvironment.getApplication()
    }

    @After fun end() {
        Exact.owner = owner
        Activities.application = application
    }

    /** A string as a request carries it ([Requests.string]). */
    private fun string(text: String): IntArray {
        val bytes = text.toByteArray(Charsets.UTF_8)
        val words = IntArray((bytes.size + 3) / 4)
        bytes.forEachIndexed { i, b -> words[i / 4] = words[i / 4] or ((b.toInt() and 255) shl (8 * (i % 4))) }
        return intArrayOf(bytes.size) + words
    }

    private class Ask(val words: IntArray, vararg val heard: String)

    /** Each kind by its constant in [Requests]: its words as exact2 writes them (`presenter::requests::encode`) in
     * request [ID], and what exact2 hears of it with no activity: nothing for a kind it waits on nothing for. */
    private val asked = mapOf(
        "OPEN" to Ask(string("https://example.com/"), "answer $ID: failed"),
        "SHARE" to Ask(intArrayOf(0b010) + string("") + string("A note") + string(""), "answer $ID: activity unavailable"),
        "SHOW_FILE" to Ask(string("app:/data/report.pdf") + string("Report"), "answer $ID: activity unavailable"),
        // A picker is cancelled when it is dismissed: any text would be the control's new value.
        "PICK" to Ask(intArrayOf(7) + string("date") + string("2026-12-04") + string("") + string("") + string("") + intArrayOf(0, 0), "cancel $ID"),
        "FILES" to Ask(intArrayOf(7, 0, 0), "answer $ID: file picker: activity unavailable"),
        "AUTH" to Ask(string("https://example.com/authorize") + string("https://example.com/callback") + string("state") + intArrayOf(0), "answer $ID: cancelled"),
        // The extensions outlive the activity and answer for themselves: here, that no module takes the call.
        "MODULE" to Ask(string("""{"op":"ping"}"""), "refused $ID: NotSupportedError"),
        // A check that is no person's act is refused before any authenticator is asked.
        "PRESENCE" to Ask(string("""{"call":5}"""), "presence 5"),
        "ACTIVITY" to Ask(string("""{"ticket":6,"command":"unknown","args":[]}"""), "activity 6: 400"),
        // Node 7's allocation, slot 1 of generation 2, in the session whose low word is 3 and high word 4.
        "VIDEO_PICTURE" to Ask(intArrayOf(7, 1, 2, 3, 4),
            "media 7, slot 1, generation 2, session ${3L or (4L shl 32)}: pictureinpictureerror: activity unavailable"),
        // Node 7's box and finger, no service, its text, no URL, file, formatted text or picture, and lift 8.
        "DRAG" to Ask(intArrayOf(7, 10, 20, 30, 40, 15, 25, 0) + string("A note") + string("") + intArrayOf(0) + string("") + intArrayOf(0, 8),
            "journal: drag: not begun: activity unavailable", "lift 8 ended, taken false"),
        // These end a wait of the reader's own.
        "AUTH_END" to Ask(intArrayOf(40)),
        "CANCEL_PICTURE" to Ask(intArrayOf(40)),
        // The rest are told: exact2 waits on nothing for them.
        "HAPTIC" to Ask(intArrayOf(1)),
        "COPY" to Ask(string("A note")),
        "BACK" to Ask(intArrayOf(1)),
        "KEYBOARD" to Ask(intArrayOf(1, 0)),
        "SURFACE" to Ask(intArrayOf(1, 0)),
        "KEEP_SCREEN_ON" to Ask(intArrayOf(1)),
        "HATCH" to Ask(intArrayOf(6, 1)),
        "ORIENTATION" to Ask(intArrayOf(0)),
        "PAD_INPUT" to Ask(intArrayOf(1)),
        "SURFACE_HAPTIC" to Ask(intArrayOf(7) + string("{}")),
        "SOUND" to Ask(string("""{"ops":[]}""")),
        "ASSETS" to Ask(string("")),
        "WINDOW_TITLE" to Ask(string("Inbox")),
    )

    @Test fun everyKindExact2WaitsOnIsAnsweredWithNoActivity() {
        // The kinds are the reader's `Int` constants.
        val kinds = Requests::class.java.declaredFields
            .filter { Modifier.isStatic(it.modifiers) && it.type == Int::class.javaPrimitiveType }
            .associate { it.name to it.getInt(null) }
        assertEquals("every kind has a row in `asked`", kinds.keys.sorted(), asked.keys.sorted())
        val heard = asked.mapValues { (name, ask) ->
            Host.heard.clear()
            Requests.detached(intArrayOf(kinds.getValue(name), ID, ask.words.size) + ask.words, null)
            Host.heard.toList()
        }
        assertEquals(asked.mapValues { it.value.heard.toList() }, heard)
    }

    private companion object {
        const val ID = 41
    }
}

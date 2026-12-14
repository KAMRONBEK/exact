package exact.searchindex

import dev.exact.canvas.ExtensionContext
import dev.exact.canvas.Native
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], manifest = Config.NONE, shadows = [SearchIndexTest.Session::class])
class SearchIndexTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class Session {
        companion object {
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun changed(topic: String) {}
        }
    }

    private val module = SearchIndexModule(ExtensionContext(RuntimeEnvironment.getApplication(), "search-index"))

    private fun call(name: String, args: JSONObject): JSONObject {
        var answer: JSONObject? = null
        module.later(name, args) { answer = it }
        return answer!!
    }

    private fun entry(kind: String, id: String, title: String) =
        JSONObject().put("kind", kind).put("id", id).put("title", title).put("url", "/$id")

    private fun entries(): List<String> {
        val all = call("contentIndexEntries", JSONObject()).getJSONArray("exact:answer")
        return (0 until all.length()).map { all.getJSONObject(it).let { e -> "${e.getString("kind")}|${e.getString("id")}|${e.getString("title")}" } }
    }

    /** A kind or an id may hold the separator a joined key would use: `(env:prod, 7)` and `(env, prod:7)` are two. */
    @Test fun anEntryIsItsKindAndIdNotTheirJoinedText() {
        call("setContentIndex", JSONObject().put("kind", "env:prod").put("entries", JSONArray().put(entry("", "7", "Seven"))))
        call("addContentIndexEntry", JSONObject().put("description", entry("env", "prod:7", "Prod seven")))
        assertEquals(listOf("env:prod|7|Seven", "env|prod:7|Prod seven"), entries())
        // Adding an entry again replaces only the one of its own kind and id.
        call("addContentIndexEntry", JSONObject().put("description", entry("env", "prod:7", "Renamed")))
        assertEquals(listOf("env:prod|7|Seven", "env|prod:7|Renamed"), entries())
    }
}

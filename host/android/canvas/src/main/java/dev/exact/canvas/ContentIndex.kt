package dev.exact.canvas

import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * The app's content index mirror on Android (LLP 1133.023 D4, D9, §9): the entries `@exact/search-index` sets, kept in
 * the app's files, where they answer `contentIndexEntries` and resolve the tool door's entity parameters ([Tools]).
 * Android documents no system search that a third-party app's content reaches (AppSearch's platform storage names no
 * surface), so the mirror is all there is. The file and its limits are the Apple host's (`ContentIndex.swift`): an
 * entry's identity is its kind and id, at most 5,000 entries, and at most 1,024 bytes of title, description and URL
 * each; a change past them refuses whole, answering the DOM exception's name.
 */
class ContentIndex(filesDir: File) {
    private companion object {
        const val MOST = 5_000
        const val TEXT_BYTES = 1_024
    }

    private val file = File(filesDir, "exact-content-index.json")

    /** Every entry, in the app's order. */
    fun entries(): List<JSONObject> = try {
        val entries = JSONObject(file.readText()).getJSONArray("entries")
        (0 until entries.length()).map { entries.getJSONObject(it) }
    } catch (_: Exception) { emptyList() }

    /** The entry of [kind] with [id], or null. */
    fun entry(kind: String, id: String): JSONObject? = entries().firstOrNull { it.optString("kind") == kind && it.optString("id") == id }

    /** The entries of [kind] replaced by [entries], in their order, and the other kinds kept; or the refusal. */
    fun set(kind: String?, entries: JSONArray, within: Any?): String? {
        val copies = (0 until entries.length()).map { i -> JSONObject(entries.getJSONObject(i).toString()).also { if (kind != null) it.put("kind", kind) } }
        val tagged = placed(copies, within) ?: return "TypeError"
        val all = entries().filter { it.optString("kind") != (kind ?: "") } + tagged
        return refusal(all) ?: run { save(all); null }
    }

    /** [description] added, replacing the entry of its kind and id; or the refusal. */
    fun add(description: JSONObject, within: Any?): String? {
        val entry = JSONObject(description.toString())
        if (within != null && within != JSONObject.NULL) entry.put("within", within)
        val all = entries().filter { key(it) != key(entry) } + entry
        return refusal(all) ?: run { save(all); null }
    }

    /** Every entry with [id] removed. */
    fun delete(id: String) {
        val was = entries()
        val now = was.filter { it.optString("id") != id }
        if (now.size != was.size) save(now)
    }

    private fun key(e: JSONObject) = e.optString("kind") + ":" + e.optString("id")

    private fun save(entries: List<JSONObject>) {
        val next = File(file.path + ".new")
        next.writeText(JSONObject().put("entries", JSONArray(entries)).toString())
        next.renameTo(file)
    }

    private fun refusal(entries: List<JSONObject>): String? {
        if (entries.size > MOST) return "QuotaExceededError"
        for (e in entries) {
            val url = e.optString("url")
            if (e.optString("id").isEmpty() || e.optString("title").isEmpty() || !url.startsWith("/") || url.startsWith("//")) return "TypeError"
            if (e.has("within") && !e.isNull("within")) {
                val parents = e.optJSONArray("within") ?: return "TypeError"
                if ((0 until parents.length()).any { parents.optString(it).isEmpty() || parents.get(it) !is String }) return "TypeError"
            }
            val text = listOf("title", "description", "url").joinToString("") { e.optString(it) }
            if (text.toByteArray(Charsets.UTF_8).size > TEXT_BYTES) return "QuotaExceededError"
        }
        return null
    }

    private fun placed(entries: List<JSONObject>, within: Any?): List<JSONObject>? {
        if (within == null || within == JSONObject.NULL) return entries
        val rows = within as? JSONArray ?: return null
        for (i in 0 until rows.length()) {
            val row = rows.optJSONObject(i) ?: return null
            val parents = row.optJSONArray("within") ?: return null
            if ((0 until parents.length()).any { parents.optString(it).isEmpty() || parents.get(it) !is String }) return null
            val entry = entries.firstOrNull { it.optString("id") == row.optString("id") } ?: return null
            entry.put("within", parents)
        }
        return entries
    }
}

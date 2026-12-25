package exact.android

import java.net.URLDecoder
import java.util.Base64

internal data class FrameDocument(val source: String, private val flags: Int) {
    val scripts = flags and 1 != 0
    val inline = source.startsWith("data:text/html", ignoreCase = true)
    val address = if (inline) source else source.trim { it <= ' ' }
    val canLoad = inline || address.startsWith("https://", ignoreCase = true)
    private var asked = false
    private var committed = false
    private var ended = false
    private var failure: String? = null
    private var failed = ""
    private var unreachable = false
    var loading = false
        private set
    var gone = false
        private set

    fun inlineHtml(): ByteArray {
        // A data URL preserves plus signs and percent signs outside an escape.
        val raw = source.substringAfter(',').replace("+", "%2B").replace(Regex("%(?![0-9a-fA-F]{2})"), "%25")
        val body = URLDecoder.decode(raw, "UTF-8")
        val bytes = if (source.substringBefore(',').endsWith(";base64", true)) {
            Base64.getDecoder().decode(body)
        } else body.toByteArray()
        if (!scripts) return bytes
        // Keep the doctype first so the browser retains the page's layout mode.
        val html = bytes.decodeToString()
        val end = Regex("""(?i)^\uFEFF?\s*<!doctype\s[^>]*>""").find(html)?.value?.length ?: 0
        return StringBuilder(html).insert(end, "<script>$LINK_POLICY</script>").toString().toByteArray()
    }

    fun listens(event: Int) = flags and (2 shl event) != 0

    private fun settle() {
        asked = false
        loading = false
        ended = false
        failure = null
    }

    // A navigation leaves the shown document. Its unfinished load reports nothing more.
    fun ask() {
        settle()
        asked = !gone
    }

    fun start() {
        committed = false
        loading = !gone
        if (failure == null) unreachable = false
    }

    fun fail(url: String, reason: String, answered: Boolean) {
        if (gone) return
        unreachable = !answered
        failed = url.substringBefore('#')
        failure = reason
    }

    // An HTTP error comes before its page starts, and a network error ends before its page is
    // shown. The failure is due once the page has both ended and been shown.
    private fun due() = failure.takeIf { ended && committed }?.also { settle() }

    fun commit(): String? {
        asked = false
        committed = true
        return due()
    }

    /** The outcome that is due: an error, or an empty string for a document that has loaded. */
    fun finish(url: String, shown: String?): String? {
        if (failure != null && url.substringBefore('#') == failed) {
            loading = false
            ended = true
            return due()
        }
        if (!loading || url != shown) return null
        settle()
        return ""
    }

    fun stop(): Boolean {
        val stopped = loading || asked || failure != null
        settle()
        return stopped
    }

    // WebView titles an untitled page with its address, and its own error page with a message.
    fun title(title: String?, url: String): String {
        val bare = url.substringAfter("://").trimEnd('/')
        return if (title == null || unreachable || title.trimEnd('/') == bare) "" else title.replace('\n', ' ')
    }

    fun rendererGone(dispose: () -> Unit): Boolean {
        gone = true
        stop()
        dispose()
        return true
    }

    companion object {
        // The rows of FRAME_EVENTS.
        const val LOAD = 0
        const val NAVIGATE = 1
        const val CHANGED = 2
        const val SUCCEEDED = 3
        const val FAILED = 4

        fun link(scheme: String?) = scheme.equals("http", true) || scheme.equals("https", true)
    }
}

// WebView runs javascript: links locally, outside the navigation delegate.
internal const val BLOCKED = "Blocked iframe link scheme"
internal const val LINK_POLICY = """
    addEventListener("click", event => {
      const script = item => item.protocol === "javascript:" ||
        (item instanceof SVGAElement && /^\s*javascript:/i.test(item.href.baseVal.replace(/[\t\n\r]/g, "")));
      if (event.composedPath().some(script)) {
        event.preventDefault();
        console.warn("$BLOCKED");
      }
    }, true)
"""

package exact.android

import java.net.URLDecoder
import java.util.Base64

internal data class FrameDocument(val source: String, private val flags: Int) {
    val scripts = flags and 1 != 0
    val listens = flags and 2 != 0
    val inline = source.startsWith("data:text/html", ignoreCase = true)
    val address = if (inline) source else source.trim { it <= ' ' }
    val canLoad = inline || address.startsWith("https://", ignoreCase = true)
    private var pending = false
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

    fun start() {
        pending = !gone
    }

    fun finish(): Boolean {
        if (!pending) return false
        pending = false
        return true
    }

    fun rendererGone(dispose: () -> Unit): Boolean {
        gone = true
        pending = false
        dispose()
        return true
    }

    companion object {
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

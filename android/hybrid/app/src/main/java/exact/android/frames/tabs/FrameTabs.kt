package exact.android

import android.net.Uri
import android.os.Message
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.ProfileStore
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature

/**
 * Gives the page its own storage and lets the origins that the app trusts send messages.
 * Returns why this device cannot, and then the page must not load: it would share the app's
 * storage, or wait for an answer that never comes.
 */
internal fun prepareTab(
    web: WebView, page: FrameDocument, hear: (String, String, (String) -> Unit) -> Unit,
): String? {
    if (page.partition == "?") return "A partition is `persist:` and 1 to 64 of A-Z a-z 0-9 . _ -"
    val needs = buildList {
        if (page.partition.isNotEmpty()) add(WebViewFeature.MULTI_PROFILE)
        if (page.origins.isNotEmpty()) {
            add(WebViewFeature.WEB_MESSAGE_LISTENER)
            add(WebViewFeature.DOCUMENT_START_SCRIPT)
        }
    }
    needs.find { !WebViewFeature.isFeatureSupported(it) }?.let {
        return "Android System WebView on this device lacks $it. Update it."
    }
    if (page.partition.isNotEmpty()) {
        val profile = ProfileStore.getInstance().getOrCreateProfile(page.profile)
        WebViewCompat.setProfile(web, profile.name)
    }
    if (page.origins.isNotEmpty()) {
        val origins = page.origins.trim().split(Regex("\\s+")).toSet()
        WebViewCompat.addWebMessageListener(web, "exactPage", origins) {
            _: WebView, message: WebMessageCompat, origin: Uri, main: Boolean, reply: JavaScriptReplyProxy ->
            val text = if (main && message.type == WebMessageCompat.TYPE_STRING) message.data else null
            if (text != null) hear(text, origin.toString(), reply::postMessage)
        }
        WebViewCompat.addDocumentStartJavaScript(web, TAB_MESSAGES, origins)
    }
    return null
}

/** WebView writes cookies about every 30 seconds, and the app can end before that. */
internal fun saveTab(page: FrameDocument) {
    if (page.partition.isNotEmpty()) ProfileStore.getInstance().getProfile(page.profile)?.cookieManager?.flush()
}

/**
 * A view for the window that a tab asks for. It loads nothing, and only learns the address for
 * [open], which gets null for an address that is not http or https.
 */
internal fun windowOf(tab: WebView, page: FrameDocument, asked: Message, open: (String?) -> Unit): WebView? {
    val window = WebView(tab.context)
    // A window has the profile of the tab that asks for it.
    WebViewCompat.setProfile(window, page.profile)
    window.settings.blockNetworkLoads = true
    window.webViewClient = object : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            // A page can open `about:blank` and give the window its address later.
            if (request.url.scheme != "about") open(request.url.toString().takeIf { FrameDocument.link(request.url.scheme) })
            return true
        }
    }
    (asked.obj as WebView.WebViewTransport).webView = window
    asked.sendToTarget()
    return window
}

/** Empties the storage that the pages of this partition share, and then runs [done]. */
internal fun clearTab(page: FrameDocument, done: () -> Unit) {
    val profile = ProfileStore.getInstance().getOrCreateProfile(page.profile)
    profile.webStorage.deleteAllData()
    profile.cookieManager.removeAllCookies {
        profile.cookieManager.flush()
        done()
    }
}

private val FrameDocument.profile get() = "exact.$partition"

// The page writes `parent.postMessage(text, "*")` and listens for `message`, as a document of the
// app does. In a top-level page `parent` is its own window.
internal const val TAB_MESSAGES = """
    if (top === window) {
      const app = exactPage;
      addEventListener("message", ({ isTrusted, source, data }) => {
        if (isTrusted && source === window && typeof data === "string") app.postMessage(data);
      });
      app.addEventListener("message", ({ data }) => dispatchEvent(new MessageEvent("message", { data })));
    }
"""

package exact.modules.exact_in_app_browser

import android.app.Activity
import exact.android.ExactModuleContext
import exact.android.LocalCalls
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

data class BrowserResult(val dismissed: Boolean)

private class Press(val url: String = "https://example.org/") : Continuation<BrowserResult> {
    val activity = Activity()
    val manager = activity.packageManager
    val calls = LocalCalls(activity)
    private val main = ArrayDeque<() -> Unit>()
    private val lease = ExactModuleContext(activity, postMainHook = main::add)
    override val context = EmptyCoroutineContext
    var reply: Result<BrowserResult>? = null
    override fun resumeWith(result: Result<BrowserResult>) {
        check(reply == null)
        reply = result
    }

    // Supply the worker's lease without a native session. Use the real main-thread callbacks.
    fun press() {
        calls.resumeCalls()
        val host = calls.javaClass
        @Suppress("UNCHECKED_CAST")
        val leases = host.getDeclaredField("leases").apply { isAccessible = true }
            .get(calls) as MutableMap<Long, ExactModuleContext>
        leases[1] = lease
        host.declaredMethods.single { it.name == "authorize" }.apply { isAccessible = true }
            .invoke(calls, 1L, 1L, 0L, lease, emptySet<String>())
        suspend { openBrowser(lease, url) }.startCoroutine(this)
    }

    fun drain() {
        while (main.isNotEmpty()) main.removeFirst()()
    }

    fun cancel() {
        calls.javaClass.declaredMethods.single { it.name == "retire" }.apply { isAccessible = true }
            .invoke(calls, 1L, lease)
        drain()
    }
}

fun main() {
    for (url in listOf("https://example.org:abc/", "http://:80/", "https://example.org:-1",
            "https://example.org:80:443/", "https://example.org:99999999999/", "https://[::1]:99999999999/",
            "https://example.org:65536", "https://[::gg]/", "file:///private", "http://a b",
            "https://example.org:+1", "https://[::1]:65536/", "https://@/", "http://bad|host/")) {
        with(Press(url)) {
            press()
            drain()
            val error = reply?.exceptionOrNull()
            check(error is IllegalArgumentException && error !is NumberFormatException) { "$url: $reply" }
            check(activity.started.isEmpty()) { url }
        }
    }
    for (url in listOf("https://[::1]/", "https://例え.test:0/article", "https://a_b.example.org/",
            "https://example.org:/path", "https://example.org:00000000000000/", "https://[::1]:65535/",
            "https://[::1]:/", "https://example.org:00000000000065535/",
            "https://example.org/a[1]?q={x}^\"#a|b", "http://example.org?q=x|y",
            "https://user@example.org:65535#x|y")) {
        with(Press(url)) {
            press()
            drain()
            check(reply == null) { "$url: $reply" }
            check(activity.started.single().first.data.toString() == url)
            cancel()
        }
    }
    for (browser in listOf("preferred", "fallback", "android", "unsupported")) {
        with(Press("HTTP://example.org/page")) {
            manager.preferred = browser
            press()
            drain()
            check(reply == null) { "$browser: $reply" }
            val (tab, code) = activity.started.single()
            val expected = if (browser == "preferred") browser else "fallback"
            check(tab.target == expected) { "Expected $expected, launched ${tab.target}" }
            check(tab.data.toString() == "http://example.org/page" && tab.extras?.session == true)
            check(reply == null && calls.activityResult(code, 0, null))
            check(reply?.getOrThrow()?.dismissed == true)
            cancel()
            check(activity.finished.isEmpty())
        }
    }
    with(Press()) {
        manager.services = listOf("serviceOnly")
        press()
        drain()
        check(reply?.isFailure == true && activity.started.isEmpty())
    }
    with(Press()) {
        press()
        cancel()
        check(activity.started.isEmpty() && activity.finished.isEmpty())
    }
    with(Press()) {
        activity.refuse = true
        press()
        drain()
        check(reply?.isFailure == true && activity.finished.isEmpty())
    }
    with(Press()) {
        press()
        drain()
        val code = activity.started.single().second
        cancel()
        check(activity.finished == listOf(code) && reply?.isFailure == true)
        check(!calls.activityResult(code, 0, null))
    }
}

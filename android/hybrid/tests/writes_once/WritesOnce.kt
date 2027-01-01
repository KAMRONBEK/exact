package exact.android

import android.content.Context
import android.content.ContextWrapper
import android.os.Build
import android.os.Looper
import java.io.BufferedInputStream
import java.io.Closeable
import java.net.InetAddress
import java.net.ServerSocket
import java.net.SocketException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/** Answers `/warm`. It hangs up when it has taken the first request for any other path. */
private class Server : Closeable {
    private val socket = ServerSocket(0, 16, InetAddress.getByName("127.0.0.1"))
    val port get() = socket.localPort
    val taken = AtomicInteger()
    val reused = AtomicBoolean(false)

    init {
        thread(isDaemon = true) {
            while (true) {
                val connection = try { socket.accept() } catch (_: SocketException) { break }
                thread(isDaemon = true) { connection.use { serve(BufferedInputStream(it.getInputStream()), it::getOutputStream) } }
            }
        }
    }

    override fun close() = socket.close()

    private fun serve(input: BufferedInputStream, output: () -> java.io.OutputStream) {
        var warmed = false
        fun until(end: String): String? {
            val text = StringBuilder()
            while (!text.endsWith(end)) text.append(input.read().also { if (it < 0) return null }.toChar())
            return text.toString()
        }
        while (true) {
            val head = until("\r\n\r\n") ?: return
            val length = Regex("content-length: *(\\d+)", RegexOption.IGNORE_CASE).find(head)
            // Only an empty body comes in chunks here.
            if (length == null && head.contains("chunked", ignoreCase = true)) check(until("0\r\n\r\n") != null)
            val size = length?.groupValues?.get(1)?.toInt() ?: 0
            repeat(size) { check(input.read() >= 0) }
            if (" /warm " in head) {
                warmed = true
            } else if (taken.incrementAndGet() == 1) {
                reused.set(warmed)
                return
            }
            output().write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".toByteArray())
        }
    }
}

internal fun writeFailedOnce(taken: Int, reply: HttpReply): Boolean =
    taken == 1 && reply.status == 0 && reply.failureKind == HTTP_FAIL_NETWORK

/** Sends [method] after a warm request. Says what went wrong, or null. */
private fun fault(backend: HttpBackend, method: String, body: String, writes: Boolean, reuse: Boolean? = true): String? {
    val server = Server()
    try {
        fun send(method: String, path: String, body: String, writes: Boolean): HttpReply {
            val reply = CompletableFuture<HttpReply>()
            val url = "http://127.0.0.1:${server.port}$path"
            backend.executeWithin(0, method, url, emptyList(), body.toByteArray(), writes, 1024, HTTP_PRIORITY_HIGH, { false }) {
                reply.complete(it)
            }
            return reply.get(20, TimeUnit.SECONDS)
        }
        check(send("GET", "/warm", "", false).status == 200)
        val reply = send(method, "/order", body, writes)
        val seen = server.taken.get() to reply.status
        if (reuse != null && server.reused.get() != reuse) return "wrong connection reuse"
        // A read arrives again and gets its answer.
        val ok = if (writes) writeFailedOnce(seen.first, reply) else seen == 2 to 200
        return if (ok) null else "the server took it ${seen.first}x, status ${seen.second}, kind ${reply.failureKind}"
    } finally {
        server.close()
    }
}

fun main() {
    try {
        proveWrites()
    } catch (error: Throwable) {
        error.printStackTrace(System.out)
        System.exit(1)
    }
}

private fun proveWrites() {
    @Suppress("DEPRECATION")
    Looper.prepareMainLooper()
    val activityThread = Class.forName("android.app.ActivityThread")
    val main = activityThread.getMethod("systemMain").invoke(null)
    val system = activityThread.getMethod("getSystemContext").invoke(main) as Context
    val context = object : ContextWrapper(system) {
        override fun getApplicationContext(): Context = this
    }
    val writes = listOf("POST", "PUT", "PATCH", "DELETE")
        .flatMap { method -> listOf(method to "a ticket", method to "") }
    var faults = 0
    val engine = Build.VERSION.SDK_INT >= 34
    for (backend in listOfNotNull(if (engine) PlatformHttpEngineBackend(context) else null, PooledUrlConnectionBackend())) {
        try {
            val cases = writes.map { Triple(it.first, it.second, true) } + Triple("GET", "", false)
            // `HttpURLConnection` repeats no body, so there a read that is a POST fails too.
            val reads = if (backend is PlatformHttpEngineBackend) listOf(Triple("POST", "a query", false)) else emptyList()
            for ((method, body, write) in cases + reads) {
                val fault = fault(backend, method, body, write) ?: continue
                faults++
                println("${backend.javaClass.simpleName} ${if (write) "write" else "read"} $method ${body.length} bytes: $fault")
            }
        } finally {
            backend.shutdown()
        }
    }
    val bodies = listOf(
        Triple("bytes", LIB_HTTP_BODY_BYTES, "a ticket"),
        Triple("empty", LIB_HTTP_BODY_BYTES, ""),
        Triple("stream", LIB_HTTP_BODY_STREAM, ""),
        Triple("file", LIB_HTTP_BODY_FILE, ""),
        Triple("none", LIB_HTTP_BODY_NONE, ""),
    )
    for (native in listOf(true, false).filter { engine || !it }) for ((kind, mode, body) in bodies) {
        val backend = LibraryFailureBackend(if (native) context else null, mode)
        try {
            for (method in listOf("POST", "PUT", "PATCH", "DELETE")) {
                val reuse = mode !in listOf(LIB_HTTP_BODY_STREAM, LIB_HTTP_BODY_FILE) &&
                    (native || method != "DELETE" || body.isNotEmpty())
                val fault = fault(backend, method, body, true, reuse) ?: continue
                faults++
                println("${if (native) "Library" else "LibraryUrl"} write $method $kind: $fault")
            }
        } finally {
            backend.shutdown()
        }
    }
    otherClients(true)
    println(if (faults == 0) "each write was sent once" else "$faults faults")
    System.exit(0)
}

internal fun otherClients(device: Boolean) {
    for (backend in listOf(LibraryFailureBackend(), AppFailureBackend())) {
        try {
            val methods = listOf("POST", "PUT", "DELETE") + if (device) listOf("PATCH") else emptyList()
            for (method in methods) for (body in listOf("a ticket", "")) {
                val wrong = fault(backend, method, body, true, null)
                check(wrong == null) {
                    "other clients ${backend.javaClass.simpleName} $method ${body.length}: $wrong"
                }
            }
        } finally { backend.shutdown() }
    }
}

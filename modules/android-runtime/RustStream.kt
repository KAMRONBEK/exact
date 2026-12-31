package exact.android.app

import exact.android.ExactModuleContext
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.resume
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

/** What `rust_stream.rs` looks for before the line and the arguments of a stream. */
private const val STREAM = 0xff.toByte()

/**
 * One open stream of a provider in Rust, `rust_stream.rs`. A thread of its own waits for the values,
 * so no thread of the provider calls Java, and the provider's own answers other calls meanwhile.
 */
internal abstract class RustStream(private val capacity: Int, private val lossless: Boolean) {
    private var line = 0L
    @Volatile private var refusal: Throwable? = null

    /** The provider has answered the call that starts the stream, or the page no longer waits for it. */
    private val answered = CountDownLatch(1)

    // The call that starts the stream and the page each hold the line, and so does a wait for a
    // value. The last to let go frees it. A session that closes can leave a value without a reply,
    // so do not leave this to the end of `read`.
    private val holders = AtomicInteger(2)
    private val stopped = AtomicBoolean()
    private val reader = Executors.newSingleThreadExecutor { Thread(it, "module stream") }

    protected abstract fun open(capacity: Int, lossless: Boolean): Long

    /** Null once the stream has ended or closed, and empty for a value that has no encoding. */
    protected abstract fun next(line: Long, beside: Boolean): ByteArray?
    protected abstract fun close(line: Long)
    protected abstract fun free(line: Long)

    /** Emit each value until the last sender is gone, and answer with the last one. */
    suspend fun read(
        module: RustModule, context: ExactModuleContext, operation: String, arguments: ByteArray,
        emit: suspend (ByteArray) -> Unit,
    ): ByteArray {
        val beside = arguments.firstOrNull() == 0xfe.toByte()
        line = open(capacity, lossless)
        context.onStop(::stop)
        val start = suspend {
            check(!stopped.get()) { "Subscription retired" }
            val call = ByteBuffer.allocate(9 + arguments.size).order(ByteOrder.LITTLE_ENDIAN)
            call.put(STREAM).putLong(line).put(arguments)
            module.call(context, operation, call.array())
        }
        start.startCoroutine(Continuation(EmptyCoroutineContext) { answer ->
            answer.onFailure { refusal = it; close(line) }
            answered.countDown()
            release()
        })
        try {
            var last: ByteArray? = null
            while (true) {
                val value = suspendCoroutine<ByteArray?> { taken ->
                    try {
                        reader.execute { taken.resumeWith(runCatching { take(beside) }) }
                    } catch (_: RejectedExecutionException) {
                        // The page left after it took the last value.
                        taken.resume(null)
                    }
                } ?: break
                check(value.isNotEmpty()) { "A number is infinite or NaN" }
                emit(value)
                last = value
            }
            refusal?.let { throw it }
            return last ?: throw exact.android.ExactOperationEntry.EmptyStream()
        } finally {
            stop()
        }
    }

    private fun take(beside: Boolean): ByteArray? {
        if (holders.getAndUpdate { if (it == 0) 0 else it + 1 } == 0) return null
        try {
            // A provider that refuses can have sent values, and its refusal arrives after the end.
            return next(line, beside) ?: null.also { answered.await() }
        } finally {
            release()
        }
    }

    private fun stop() {
        if (stopped.getAndSet(true)) return
        reader.shutdown()
        answered.countDown()
        // This can be the app's main thread, and a provider's `on_close` can take long.
        thread(name = "module stream") {
            close(line)
            release()
        }
    }

    private fun release() {
        if (holders.decrementAndGet() == 0) free(line)
    }
}

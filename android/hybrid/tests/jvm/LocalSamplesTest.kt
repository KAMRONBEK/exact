package exact.android.app

import android.app.Activity
import android.os.Handler
import android.os.TransactionTooLargeException
import android.util.Log
import exact.android.CommandTargets
import exact.android.ExactCallFailure
import exact.android.ExactCommand
import exact.android.ExactModuleContext
import exact.android.ExactOperationEntry
import exact.android.ExactPermissionDenied
import exact.android.ExactPromptSlot
import exact.android.LocalCalls
import exact.android.OwnerGate
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

class GeneratedLocalCalls : ExactOperationEntry {
    override fun presentation(packageId: String, operation: String) = if (operation in listOf("end", "seq", "bar", "wait", "now", "ink.undo", "raw", "sys", "off", "own", "nul", "cam")) null else emptySet<String>()

    override fun prompts(packageId: String, operation: String, slot: ExactPromptSlot) = slot.allow(emptySet())

    override suspend fun invoke(
        context: ExactModuleContext,
        packageId: String,
        operation: String,
        arguments: ByteArray,
        command: ExactCommand,
    ): ByteArray {
        if (operation == "end") throw ExactOperationEntry.EmptyStream()
        if (operation == "bar") return byteArrayOf(0)
        if (operation == "wait") {
            waiting.add(Thread.currentThread())
            try {
                CountDownLatch(1).await(20, TimeUnit.SECONDS)
                interrupted.add(false)
            } catch (_: InterruptedException) {
                interrupted.add(true)
            }
            return byteArrayOf(0)
        }
        if (operation == "seq") {
            var sent = 0
            try {
                repeat(3) {
                    sent++
                    emitSample(context, byteArrayOf(sent.toByte()), false)
                }
                return byteArrayOf(3)
            } catch (error: IllegalStateException) {
                val late = runCatching { emitSample(context, byteArrayOf(4), false) }
                refusals.add(late.exceptionOrNull()?.message ?: "sent")
                throw error
            } finally {
                finishes.add(sent)
            }
        }
        if (operation == "now") return ByteArray(4) {
            if (runCatching { emitSample(context, byteArrayOf(1), false) }.isSuccess) 1 else 0
        }
        if (operation == "raw") throw TransactionTooLargeException()
        if (operation == "sys") throw RuntimeException(TransactionTooLargeException())
        if (operation == "off") throw ExactPermissionDenied("Allow notifications in Settings")
        if (operation == "own") throw ExactCallFailure("Unavailable", "The caf\u00e9 is closed")
        if (operation == "nul") throw Exception()
        if (operation == "cam") return byteArrayOf(if (context.requestPermission("android.permission.CAMERA")) 1 else 0)
        if (operation == "ink.undo") return byteArrayOf((command("ink", "a", "undo", emptyMap()) as Int).toByte())
        // A prompt over the screen, until the person answers or the call ends.
        return suspendCoroutine { reply ->
            var open = true
            fun close(answer: Byte) {
                if (open) reply.resume(byteArrayOf(answer))
                open = false
            }
            context.onStop { close(0) }
            prompts.add { close(1) }
        }
    }
}

private val prompts = CopyOnWriteArrayList<() -> Unit>()

private val finishes = LinkedBlockingQueue<Int>()
private val refusals = LinkedBlockingQueue<String>()
private val waiting = LinkedBlockingQueue<Thread>()
private val interrupted = LinkedBlockingQueue<Boolean>()

fun main() {
    val reader = exact.android.ScriptReader { _, _ -> }
    var cancelled = 0
    reader.hold(kotlin.coroutines.Continuation(kotlin.coroutines.EmptyCoroutineContext) {
        check(it.isFailure)
        cancelled++
    })
    val stopped = java.util.concurrent.Executor { throw java.util.concurrent.RejectedExecutionException() }
    reader.release(stopped, true)
    reader.release(stopped, false)
    check(cancelled == 1)
    for (end in End.entries) reader(end)
    yieldWaitsForPage()
    samples()
    commands()
    for (answered in listOf(false, true)) presents(answered)
    fails()
    undeclared()
}

/** A request for a permission that the module does not declare fails its call, and the log says where to declare it. */
private fun undeclared() {
    val posts = LinkedBlockingQueue<() -> Unit>()
    var failed: Int? = null
    var sent = false
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray? = if (sent) null else {
            sent = true
            ByteBuffer.allocate(36).order(ByteOrder.LITTLE_ENDIAN).putInt(32).putLong(3).putLong(1)
                .putInt(5).put("guard".toByteArray()).putInt(3).put("cam".toByteArray()).array()
        }

        override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean {
            check(reply == null)
            failed = failure
            return true
        }
    }
    try {
        calls.resumeCalls()
        calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {}
        val deadline = System.nanoTime() + 20_000_000_000
        while (failed == null) {
            check(System.nanoTime() < deadline) { "no reply" }
            Handler.drain()
            posts.poll(10, TimeUnit.MILLISECONDS)?.invoke()
        }
        check(failed == 0) { "code $failed" }
        val line = Log.lines.last()
        for (part in listOf("android.permission.CAMERA", "android/AndroidManifest.xml", "app.json android.permissions")) {
            check(part in line) { line }
        }
    } finally {
        calls.closeCalls()
    }
}

/** A prompt ends with the screen that asked, even if its answer is already on the way. */
private fun presents(answered: Boolean) {
    prompts.clear()
    val posts = LinkedBlockingQueue<() -> Unit>()
    val replies = mutableListOf<ByteArray?>()
    fun words(vararg values: Long) = ByteBuffer.allocate(values.size * 8)
        .order(ByteOrder.LITTLE_ENDIAN).also { values.forEach(it::putLong) }.array()
    fun frame(bytes: ByteArray) = ByteBuffer.allocate(4 + bytes.size)
        .order(ByteOrder.LITTLE_ENDIAN).putInt(bytes.size).put(bytes).array()
    val text = byteArrayOf(5, 0, 0, 0) + "guard".toByteArray() + byteArrayOf(3, 0, 0, 0) + "ask".toByteArray()
    val frames = ArrayDeque(listOf(frame(words(7, 1) + text), frame(words(-7, 1)), frame(words(8, 2) + text)))
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray? = frames.removeFirstOrNull()
        override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long) = replies.add(reply)
    }
    fun drain() = calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {}
    fun land() = checkNotNull(posts.poll(20, TimeUnit.SECONDS)) { "no reply" }.invoke()
    fun awaitPrompts(count: Int) {
        val deadline = System.nanoTime() + 20_000_000_000
        while (prompts.size < count) {
            check(System.nanoTime() < deadline) { "no prompt" }
            Handler.drain()
        }
    }
    try {
        calls.resumeCalls()
        drain()
        awaitPrompts(1)
        if (answered) prompts[0]()
        drain()
        land()
        check(replies.single()!!.isEmpty()) { "an answer reached a screen that had gone" }
        drain()
        awaitPrompts(2)
        prompts[1]()
        while (replies.size < 2) land()
        check(replies[1].contentEquals(byteArrayOf(1))) { "the next prompt did not answer" }
    } finally {
        calls.closeCalls()
    }
}

/**
 * The app reads `TooLarge` for a transaction that the module or the system refuses, `PermissionDenied` for a refused
 * permission, and what an `ExactCallFailure` names. Each failure completes its call once, also without a message.
 */
private fun fails() {
    val posts = LinkedBlockingQueue<() -> Unit>()
    val codes = mutableListOf<Int>()
    val replies = mutableListOf<String?>()
    val names = ArrayDeque(listOf("raw", "sys", "off", "own", "nul", "end", "ask"))
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray? = names.removeFirstOrNull()?.let { name ->
            ByteBuffer.allocate(36).order(ByteOrder.LITTLE_ENDIAN)
                .putInt(32).putLong(3L + names.size).putLong(if (name == "end" || name == "nul") -1L else 0L)
                .putInt(5).put("large".toByteArray()).putInt(3).put(name.toByteArray()).array()
        }

        override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean {
            replies.add(reply?.decodeToString())
            return codes.add(failure)
        }
    }
    try {
        // No press started the last call, which shows a prompt.
        repeat(names.size) { count ->
            calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {}
            val deadline = System.nanoTime() + 20_000_000_000
            while (codes.size <= count) {
                check(System.nanoTime() < deadline) { "no reply" }
                Handler.drain()
                posts.poll(10, TimeUnit.MILLISECONDS)?.invoke()
            }
        }
        check(codes == listOf(2, 2, 3, 4, 0, 0, 5)) { "codes $codes" }
        check(replies == listOf(null, null, null, "Unavailable The caf\u00e9 is closed", null, "", null)) { "replies $replies" }
        check(Log.lines.last() == "ask: Presentation needs a foreground user action") { "logged ${Log.lines}" }
        for (code in listOf("", "two words", "caf\u00e9", "x".repeat(65))) {
            check(runCatching { ExactCallFailure(code, "") }.isFailure) { "took the code $code" }
        }
    } finally {
        calls.closeCalls()
    }
}

/** The caller of a command gets the answer of its view, or hears that the view has gone. */
private fun commands() {
    val key = "ink" to "a"
    val mounted = Any()
    fun view(token: Any, answer: Any?): CommandTargets = mapOf(key to Pair(token, { _, _ -> answer }))
    val cases = listOf(
        Triple(view(mounted, 0), view(mounted, 3), 3 to 0),
        Triple(emptyMap(), view(mounted, 4), 4 to 0),
        Triple(view(mounted, 0), view(mounted, "three"), null to 0),
        Triple(view(mounted, 0), view(Any(), 5), null to 1),
        Triple(view(mounted, 0), emptyMap(), null to 1),
    )
    for ((before, after, expected) in cases) {
        val posts = LinkedBlockingQueue<() -> Unit>()
        var answer: Pair<Int?, Int>? = null
        val calls = object : LocalCalls(Activity()) {
            private var taken = false
            override fun take(handle: Long): ByteArray? {
                if (taken) return null
                taken = true
                return ByteBuffer.allocate(39).order(ByteOrder.LITTLE_ENDIAN)
                    .putInt(35).putLong(9).putLong(0)
                    .putInt(3).put("ink".toByteArray()).putInt(8).put("ink.undo".toByteArray()).array()
            }
            override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean {
                answer = reply?.single()?.toInt() to failure
                return true
            }
        }
        try {
            calls.publishTargets(before)
            calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, true) {}
            calls.publishTargets(after)
            val deadline = System.nanoTime() + 20_000_000_000
            while (answer == null) {
                check(System.nanoTime() < deadline) { "no answer" }
                Handler.drain()
                posts.poll(5, TimeUnit.MILLISECONDS)?.invoke()
            }
            check(answer == expected) { "$answer instead of $expected" }
        } finally {
            calls.closeCalls()
        }
    }
    val gone = "ink.undo: View command target is gone"
    check(Log.lines == listOf(gone, gone)) { "logged ${Log.lines}" }
}

private fun samples() {
    val posts = LinkedBlockingQueue<() -> Unit>()
    val sequences = mutableListOf<Long>()
    val drains = mutableListOf<Int>()
    var answer: ByteArray? = null
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray = ByteBuffer.allocate(36)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(32).putLong(42).putLong(0)
            .putInt(5).put("scale".toByteArray()).putInt(3).put("now".toByteArray()).array()

        override fun sample(handle: Long, id: Long, sequence: Long, bytes: ByteArray, now: Long): Int {
            sequences.add(sequence)
            return when (sequences.size) {
                2 -> 0
                3 -> -1
                else -> 1
            }
        }

        override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean {
            answer = reply
            return true
        }
    }
    try {
        calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {
            if (answer == null) drains.add(sequences.size)
        }
        // Each sample crosses the owner queue before the provider can send the next.
        repeat(5) { checkNotNull(posts.poll(20, TimeUnit.SECONDS)).invoke() }
        check(answer.contentEquals(byteArrayOf(1, 0, 0, 1)))
        check(sequences == listOf(1L, 2L, 2L, 2L)) { "Sample sequences $sequences" }
        check(drains == listOf(1, 3, 4)) { "Drained after attempts $drains" }
    } finally {
        calls.closeCalls()
    }
}

private enum class End { COMPLETE, RETIRE, CLOSE, QUEUED_PULL, QUEUED_RETIRE }

private fun reader(end: End) {
    val cancel = end != End.COMPLETE
    var closed = false
    val posts = LinkedBlockingQueue<() -> Unit>()
    val seen = mutableListOf<Int>()
    var ended = false
    var frame = ByteBuffer.allocate(36).order(ByteOrder.LITTLE_ENDIAN)
        .putInt(32).putLong(42).putLong(-1)
        .putInt(5).put("scale".toByteArray()).putInt(3).put("seq".toByteArray()).array()
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long) = frame
        override fun sample(handle: Long, id: Long, sequence: Long, bytes: ByteArray, now: Long): Int {
            check(sequence == seen.size + 1L)
            seen.add(bytes.single().toInt())
            return 1
        }
        override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean {
            if (id == 43L) return true
            check(!cancel && !ended && reply != null)
            ended = true
            return true
        }
    }
    fun send() = calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {}
    fun receive() = checkNotNull(posts.poll(20, TimeUnit.SECONDS)).invoke()
    try {
        send()
        repeat(if (cancel) 1 else 3) { index ->
            receive()
            check(seen == (1..index + 1).toList())
            // A second operation on the same worker fences all earlier resumes.
            frame = ByteBuffer.allocate(36).order(ByteOrder.LITTLE_ENDIAN)
                .putInt(32).putLong(43).putLong(0)
                .putInt(5).put("scale".toByteArray()).putInt(3).put("bar".toByteArray()).array()
            send()
            receive()
            check(!ended && seen.size == index + 1) { "a value arrived before the next read" }
            val retire = ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN).putInt(8).putLong(-42).array()
            val pull = ByteBuffer.allocate(20).order(ByteOrder.LITTLE_ENDIAN).putInt(16).putLong(-42).putLong(2).array()
            if (end == End.QUEUED_PULL || end == End.QUEUED_RETIRE) {
                // Keep the worker busy until teardown interrupts it and discards the queue.
                frame = ByteBuffer.allocate(37).order(ByteOrder.LITTLE_ENDIAN)
                    .putInt(33).putLong(44).putLong(0)
                    .putInt(5).put("scale".toByteArray()).putInt(4).put("wait".toByteArray()).array()
                send()
                val thread = checkNotNull(waiting.poll(20, TimeUnit.SECONDS))
                frame = if (end == End.QUEUED_PULL) pull else retire
                send()
                calls.closeCalls()
                closed = true
                thread.join(30_000)
                check(!thread.isAlive && interrupted.remove()) { "active call survived teardown" }
            } else if (end == End.CLOSE) {
                calls.closeCalls()
                closed = true
            } else {
                frame = if (cancel) retire else pull
                send()
            }
        }
        receive()
        check(ended == !cancel)
        check(finishes.poll(20, TimeUnit.SECONDS) == (if (cancel) 1 else 3))
        check(finishes.isEmpty())
        if (cancel) {
            val late = refusals.remove()
            check(late == "Subscription retired") { late }
        }
    } finally {
        if (!closed) calls.closeCalls()
    }
}

private fun yieldWaitsForPage() {
    val posts = LinkedBlockingQueue<() -> Unit>()
    var pulls = 0
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long) = ByteBuffer.allocate(12).order(ByteOrder.LITTLE_ENDIAN)
            .putInt(8).putLong(7).array()
        override fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean {
            check(id == 7L && reply!!.isEmpty())
            pulls++
            return true
        }
    }
    try {
        calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, true) {}
        check(posts.isEmpty() && pulls == 0)
        calls.publishTargets(emptyMap())
        posts.remove().invoke()
        check(pulls == 1 && posts.isEmpty())
    } finally {
        calls.closeCalls()
    }
}

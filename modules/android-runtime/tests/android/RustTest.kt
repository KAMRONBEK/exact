package exact.android

import android.content.Context
import android.view.Choreographer
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import java.io.File
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.coroutines.*

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Any?>>

internal interface OwnerGate {
    fun post(block: Runnable): Boolean
}

private class Call(val lease: ExactModuleContext, private val answer: CompletableFuture<ByteArray>) {
    fun bytes(): ByteArray = answer.get(20, TimeUnit.SECONDS)
    fun number() = Arguments(bytes()).run { number().also { end() } }
    fun declined() = runCatching { bytes() }.exceptionOrNull() is ExecutionException
}

/** The page of one stream. It holds each value until the test takes it, or takes each at once. */
private class Page(private val holds: Boolean = true) {
    private val values = LinkedBlockingQueue<Pair<ByteArray, Continuation<Unit>>>()
    val main = LinkedBlockingQueue<() -> Unit>()

    suspend fun publish(bytes: ByteArray) {
        if (holds) suspendCoroutine { values.put(bytes to it) }
    }

    /** The next value, and what lets the stream send another. */
    fun hold() = checkNotNull(values.poll(20, TimeUnit.SECONDS)) { "no value" }

    fun <T> take(read: Arguments.() -> T): T {
        val (bytes, taken) = hold()
        taken.resume(Unit)
        return Arguments(bytes).run { read().also { end() } }
    }

    /** Run the main thread and its frames until a value arrives. */
    fun frame(): Double {
        while (values.isEmpty()) checkNotNull(main.poll(20, TimeUnit.SECONDS)) { "no frame" }()
        return take { number() }
    }

    fun quiet() = values.isEmpty()
}

private fun Arguments.message() = record(2) { number().also { check(option { text() } == "é😀") } }

/** One session of the app. The host gives each call a lease of its own. */
private class Session(name: String) {
    private val files = File(name).absoluteFile
    private val folder = File(files, "modules/my-notes")
    private val calls = GeneratedLocalCalls()
    private val context = ExactModuleContext(androidContext = Context(files))
    private val leases = mutableListOf<ExactModuleContext>()

    fun call(
        operation: String,
        module: String = "my-notes",
        page: Page? = null,
        left: Boolean = false,
        beside: Boolean = false,
        arguments: Answer.() -> Unit = { list(emptyList<Unit>(), 0) {} },
    ): Call {
        val lease = ExactModuleContext(
            androidContext = Context(files),
            postMainHook = page?.main?.let { main -> { work -> main.put(work) } },
            scheduleFrameHook = page?.main?.let { main ->
                { frame: Choreographer.FrameCallback -> main.put { frame.doFrame(1) } }
            },
            cancelFrameHook = {},
            session = context,
            publish = page?.let { it::publish },
        ).also(leases::add)
        if (left) lease.close()
        val answer = CompletableFuture<ByteArray>()
        val bytes = Answer(beside).apply(arguments).finish()
        val invoke = suspend {
            calls.invoke(lease, "local/$module", operation, bytes) { _, _, _, _ -> error("view") }
        }
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) {
            it.fold(answer::complete, answer::completeExceptionally)
        })
        return Call(lease, answer)
    }

    fun fail(how: String) = call("fail") { list(listOf(how), 1) { record(1) { text(it) } } }

    fun open(stream: String, page: Page, how: String, count: Int = 6, left: Boolean = false, beside: Boolean = false) =
        call(stream, "feed", page, left, beside) {
            list(listOf(how), 1) {
                record(2) {
                    number(count.toDouble())
                    text(it)
                }
            }
        }

    fun go() = check(call("go", "feed").bytes().contentEquals(byteArrayOf(3)))

    /** Wait until the provider has sent `values`, been refused `refused` times and heard `closed` hooks. */
    fun sent(values: Int, refused: Int = 0, closed: Int = 0) {
        val expected = listOf(closed, refused, values).map { it.toDouble() }
        var sent = emptyList<Double>()
        repeat(400) {
            sent = Arguments(call("sent", "feed").bytes()).run { record(3) { List(3) { number() } } }
            if (sent == expected) return else Thread.sleep(50)
        }
        error("closed, refused, sent: $sent and not $expected")
    }

    /** What a provider's thread saw after its session closed. */
    fun ended(): String {
        val file = File(files, "modules/feed/ended")
        repeat(400) { if (file.exists() && file.length() > 0) return file.readText() else Thread.sleep(50) }
        error("the stream did not close")
    }

    /** The host closes the session's services before its calls. */
    fun close(between: () -> Unit = {}) {
        context.close()
        between()
        leases.forEach { it.close() }
    }

    /** Return when the provider has begun a call that ends only if it is cancelled. */
    fun waits() {
        repeat(2_000) { if (File(folder, "waits").exists()) return else Thread.sleep(10) }
        error("the provider did not start")
    }

    /** Wait until the closed session has dropped a module's provider. */
    fun dropped(module: String) {
        Thread.getAllStackTraces().keys.filter { it.name == module }.forEach { it.join(20_000) }
    }

    /** The calls that the provider had counted when the closed session dropped it. */
    fun counted(): String {
        dropped("my-notes")
        return File(folder, "closed").readText()
    }

    /** What the hook of a stream wrote each time it ran. */
    fun heard() = File(files, "modules/feed/heard").readText()
}

private fun readers() = Thread.getAllStackTraces().keys.filter { it.name == "module stream" }

/** Wait until no stream has a thread but those `but`. */
private fun streamsLeave(but: Collection<Thread> = emptyList()) = (readers() - but.toSet()).forEach {
    it.join(20_000)
    check(!it.isAlive) { "a thread waits for a closed stream:\n${it.stackTrace.joinToString("\n")}" }
}

/** A value of each kind goes to Rust and comes back. */
private fun Session.keep() {
    val note = Arguments(call("keep") {
        list(listOf("Heron \"é😀\""), 1) { title ->
            record(3) {
                boolean(true)
                number(5.0)
                text(title)
            }
        }
    }.bytes())
    note.record(5) {
        check(note.option { note.text() } == null && !note.boolean() && note.number() == 2.5)
        check(note.list(9) { note.text() } == listOf("bird", "é😀") && note.text() == "Heron \"é😀\"")
    }
    note.end()
}

private fun aProviderKeepsItsStateForOneSession() {
    val one = Session("one")
    val other = Session("other")
    one.keep()
    other.keep()
    check((1..3).map { one.call("count") }.map { it.number() } == listOf(1.0, 2.0, 3.0))
    check(other.call("count").number() == 1.0)
    check(one.call("now", module = "clock").number() == 21.0)

    check(one.fail("refuse").declined() && one.fail("infinite").declined())
    check(one.call("count") { list(listOf(1.0), 1) { number(it) } }.declined()) { "count takes no argument" }
    check(one.call("count").number() == 4.0) { "a refusal ended the provider" }
    one.close()
    other.close()
    check(one.counted() == "4" && other.counted() == "1")
}

private fun aCancelledCallLeavesTheThreadToTheNext() {
    val session = Session("busy")
    // The first call starts the thread, so all the calls after it wait.
    val running = session.call("wait")
    session.waits()
    val waiting = (1..100).map { session.call("count") }
    running.lease.close()
    check(running.bytes().contentEquals(byteArrayOf(3)))
    check(waiting.map { it.number() } == (1..100).map { it.toDouble() })

    val last = session.call("wait")
    val behind = session.call("count")
    session.close {
        last.lease.close()
        check(behind.declined()) { "a waiting call ran after its session closed" }
    }
    check(session.counted() == "100") { "the provider outlived its session" }
    check(session.call("count").declined()) { "a closed session answered" }
}

private fun aPanicEndsTheProvider() {
    val session = Session("panic")
    session.keep()
    check(session.call("count").number() == 1.0)
    check(session.fail("panic").declined() && session.call("count").declined())
    session.close()
    check(session.counted() == "1")
}

/** That can take long, and the thread that closes a session is the app's own. */
private fun aProviderEndsOnItsOwnThread() = repeat(300) {
    val session = Session("thread$it")
    session.keep()
    session.close()
    check(session.counted() == "0") { session.counted() }
}

/** A record's bytes hold its fields by name, and its constructor takes them as declared. */
private fun aRecordKeepsItsDeclaredOrder() {
    val session = Session("order")
    val later = Arguments(session.call("after", module = "clock") {
        list(listOf("UTC"), 1) { zone ->
            record(1) {
                record(3) {
                    number(21.0)
                    boolean(true)
                    text(zone)
                }
            }
        }
    }.bytes())
    later.record(3) { check(later.number() == 22.0 && !later.boolean() && later.text() == "UTC") }
    later.end()
    session.close()
}

/** The provider has a type for each kind of ID. The wire has the string. */
private fun anIdCrossesAsItsString() {
    val session = Session("ids")
    val moved = Arguments(session.call("move", module = "clock") {
        list(listOf("01"), 1) { card ->
            record(2) {
                text(card)
                text("d1")
            }
        }
    }.bytes())
    moved.record(4) {
        check(moved.text() == "01" && moved.text() == "d1" && moved.option { moved.text() } == null)
        check(moved.list(9) { moved.text() } == listOf("01", "010"))
    }
    moved.end()
    session.close()
}

/** The wire has bytes as base64 text, which must be the only text for them. */
private fun bytesCrossInEachPlace() {
    val session = Session("bytes")
    fun blank(photo: Answer.() -> Unit) = session.call("blank") { list(listOf(photo), 1) { record(1) { it() } } }
    val all = ByteArray(256) { it.toByte() }
    for ((photo, masked) in listOf(all to true, all to false, byteArrayOf() to true)) {
        val scan = Arguments(session.call("scan") {
            list(listOf(photo), 1) {
                record(2) {
                    boolean(masked)
                    bytes(it)
                }
            }
        }.bytes())
        scan.record(3) {
            val mask = scan.option { scan.bytes() }
            check(mask.contentEquals(if (masked) ByteArray(photo.size) { photo[it].toInt().inv().toByte() } else null))
            val pages = scan.list(9) {
                scan.record(2) { scan.number() to scan.list(2) { scan.bytes().toList() } }
            }
            check(pages == photo.toList().chunked(100).mapIndexed { i, strip -> i + 1.0 to listOf(strip, emptyList()) })
            check(scan.bytes().contentEquals(photo))
        }
        scan.end()
        val blank = Arguments(blank { bytes(photo) }.bytes())
        check(blank.bytes().contentEquals(ByteArray(photo.size)))
        blank.end()
    }
    for (text in listOf("AB==", "AAB=", "AA", "A===", "AA=A", "-_-_", "AAA\n")) {
        check(blank { text(text) }.declined()) { text }
    }
    check(blank { number(1.0) }.declined())
    session.close()
}

/** The app's text can look like the place of an array. */
private fun bytesCrossBesideTheValue() {
    val session = Session("beside")
    val large = ByteArray(3 shl 20) { (it * 31 + (it shr 8)).toByte() }
    for ((photo, mask) in listOf(large to null, byteArrayOf() to byteArrayOf(7), large to byteArrayOf())) {
        for (module in listOf("clock", "my-notes")) for (beside in listOf(true, false)) {
            val reply = session.call("copy", module, beside = beside) {
                list(listOf(photo), 1) {
                    record(if (module == "clock") 3 else 2) {
                        if (module == "clock") option(mask) { bytes(it) }
                        bytes(it)
                        text("@0")
                    }
                }
            }.bytes()
            check((reply[0] == 0xfe.toByte()) == beside) { "$module answers in the other encoding" }
            Arguments(reply).run {
                record(3) {
                    check(option { bytes() }.contentEquals(mask.takeIf { module == "clock" }))
                    check(bytes().contentEquals(photo) && text() == "@0") { "$module changed the bytes" }
                }
                end()
            }
        }
    }
    check(session.call("blank", beside = true) { list(listOf(1), 1) { record(1) { text("@1") } } }.declined()) { "a place without an array" }
    session.close()
}

private fun binaryFramesFollowTheReadersEncoding() {
    val empty = Session("empty")
    val result = runCatching { empty.open("frames", Page(), "at once", count = 0).bytes() }
    check(result.exceptionOrNull()?.cause is ExactOperationEntry.EmptyStream)
    empty.close()
    for (beside in listOf(false, true)) {
        val session = Session("frames-$beside")
        val page = Page()
        val stream = session.open("frames", page, "run", count = 13, beside = beside)
        for (index in 1..13) {
            val (frame, taken) = page.hold()
            if (index == 1) session.sent(3)
            val expected = Answer(beside).apply {
                record(2) {
                    bytes(byteArrayOf(-1, 0, index.toByte()))
                    text("notes")
                }
            }.finish()
            check(frame.contentEquals(expected)) { "wrong encoding for frame $index with beside=$beside" }
            taken.resume(Unit)
            if (index == 13) check(stream.bytes().contentEquals(frame))
        }
        session.close()
    }
}

private fun aLosslessStreamWaitsForThePage() {
    val session = Session("lossless")
    val page = Page()
    val stream = session.open("messages", page, "run")
    val (first, taken) = page.hold()
    check(Arguments(first).message() == 1.0)
    // The page has one value and two more wait, so the fourth `send` does. Other calls still run.
    session.sent(3)
    check(page.quiet()) { "the page got a value before it took the last" }
    taken.resume(Unit)
    check((2..6).map { page.take { message() } } == (2..6).map { it.toDouble() })
    check(Arguments(stream.bytes()).message() == 6.0)
    session.sent(6)

    // The provider's own thread can send more than waits, because another one takes the values.
    val direct = session.open("messages", page, "at once")
    check((1..6).map { page.take { message() } } == (1..6).map { it.toDouble() })
    check(Arguments(direct.bytes()).message() == 6.0)
    session.close()
}

private fun theOtherStreamsLetTheOldestValueGiveWay() {
    val session = Session("tolerant")
    val page = Page()
    val stream = session.open("recent", page, "hold")
    val (_, taken) = page.hold()
    session.go()
    session.sent(6)
    taken.resume(Unit)
    check(List(2) { page.take { number() } } == listOf(5.0, 6.0))
    check(stream.number() == 6.0)

    val newest = Page()
    val frames = session.open("newest", newest, "stay")
    session.sent(12)
    var last = 0.0
    while (last < 6) last = newest.frame().also { check(it > last) }
    check(newest.quiet())
    frames.lease.close()
    session.sent(12, closed = 1)
    session.close()
}

private fun aClosedPageFreesAWaitingSender() {
    val session = Session("leave")
    val page = Page()
    val stream = session.open("messages", page, "run")
    val (_, taken) = page.hold()
    session.sent(3)
    stream.lease.close()
    session.sent(3, refused = 1, closed = 1)
    taken.resumeWithException(IllegalStateException("Subscription retired"))
    check(stream.declined())
    // The page comes back, and leaves before its first value.
    check(session.open("messages", page, "run").let { page.take { message() } } == 1.0)
    session.open("recent", page, "stay").lease.close()
    session.close()
}

/** The host no longer answers a value that it holds when the session closes. */
private fun aSessionClosesItsStreams() {
    val session = Session("ended")
    val page = Page()
    session.open("recent", page, "stay", count = 1)
    page.hold()
    session.sent(1)
    session.close()
    check(session.ended() == "true") { "a sender outlived its session" }
    streamsLeave()
}

private fun aPageCanLeaveBetweenTwoValues() {
    val session = Session("between")
    val page = Page()
    val stream = session.open("messages", page, "run")
    val (_, taken) = page.hold()
    stream.lease.close()
    taken.resume(Unit)
    check(Arguments(stream.bytes()).message() == 1.0) { "the stream did not end with its last value" }
    session.sent(3, refused = 1, closed = 1)

    // A page that left before its stream began does not reach the provider.
    check(session.open("messages", page, "run", left = true).declined())
    session.sent(3, refused = 1, closed = 1)
    session.close()
}

/** The provider's thread can be busy for long, and a stream that waits for it can be left. */
private fun aStreamThatWaitsForTheProviderCanClose() {
    streamsLeave()
    val session = Session("queued")
    val page = Page()
    val first = session.open("messages", page, "at once")
    page.hold()
    val own = readers()
    session.open("messages", Page(), "run").lease.close()
    streamsLeave(but = own)
    first.lease.close()
    // The provider does not hear of the second stream at all.
    session.sent(3, refused = 1, closed = 1)
    session.close()
}

/** The thread that closes a page is the app's own. */
private fun aLongHookDoesNotHoldThePage() {
    val session = Session("hook")
    val page = Page()
    val stream = session.open("recent", page, "late", count = 1)
    page.hold()
    CompletableFuture.runAsync { stream.lease.close() }.get(20, TimeUnit.SECONDS)
    session.go()
    session.sent(1, closed = 1)
    streamsLeave()
    session.close()
}

/** The provider can go before the host closes the calls, and its last sender with it. */
private fun aProviderThatKeepsItsSenderHearsTheEnd() {
    val session = Session("keeps")
    val page = Page()
    // A page that has left hears once, and the end of the session does not repeat it.
    val left = session.open("recent", page, "keep", count = 1)
    page.hold()
    left.lease.close()
    streamsLeave()
    check(session.heard() == "closed;") { "a page that left: ${session.heard()}" }

    session.open("recent", page, "keep", count = 1)
    page.hold()
    session.close { session.dropped("feed") }
    check(session.heard() == "closed;") { "the end of the session: ${session.heard()}" }
}

private fun aStreamThatFailsSaysSo() {
    val session = Session("failed")
    val page = Page()
    val panicked = session.open("recent", page, "panic", count = 1)
    check(page.take { number() } == 1.0 && panicked.number() == 1.0)
    check(session.open("recent", page, "panic", count = 0).declined()) { "ended without a value" }
    check(session.open("recent", page, "infinite").declined())
    // Of four values at most two wait, so the page has taken some when the provider refuses. The
    // values can end before the refusal arrives.
    repeat(300) { check(session.open("messages", Page(holds = false), "refuse", count = 4).declined()) }
    session.sent(1201)
    session.close()
}

private fun aStreamCanCloseAtAnyMoment() = repeat(300) {
    val session = Session("moment$it")
    val page = Page()
    val stream = session.open("messages", page, if (it % 2 == 0) "run" else "at once")
    if (it % 3 == 0) page.take { message() }
    if (it % 5 == 0) stream.lease.close()
    session.close()
}

fun main() {
    // A failed check must also end the program while a provider's thread runs.
    Thread.setDefaultUncaughtExceptionHandler { _, failure ->
        failure.printStackTrace()
        Runtime.getRuntime().halt(1)
    }
    aRecordKeepsItsDeclaredOrder()
    anIdCrossesAsItsString()
    bytesCrossInEachPlace()
    bytesCrossBesideTheValue()
    aProviderKeepsItsStateForOneSession()
    aCancelledCallLeavesTheThreadToTheNext()
    aPanicEndsTheProvider()
    aProviderEndsOnItsOwnThread()
    binaryFramesFollowTheReadersEncoding()
    aLosslessStreamWaitsForThePage()
    theOtherStreamsLetTheOldestValueGiveWay()
    aClosedPageFreesAWaitingSender()
    aSessionClosesItsStreams()
    aPageCanLeaveBetweenTwoValues()
    aStreamThatWaitsForTheProviderCanClose()
    aLongHookDoesNotHoldThePage()
    aProviderThatKeepsItsSenderHearsTheEnd()
    aStreamThatFailsSaysSo()
    aStreamCanCloseAtAnyMoment()
}

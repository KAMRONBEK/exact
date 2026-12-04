package dev.exact.canvas

import android.os.Looper
import dev.exact.canvas.OwnerReplies.Handed
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE, shadows = [OwnerRepliesTest.Host::class])
class OwnerRepliesTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class Host {
        companion object {
            /** What reached exact2 by a posted turn rather than an agent wait's. */
            internal val posted = java.util.Collections.synchronizedList(ArrayList<Handed>())
            @Volatile internal var inAgentTurn = false
            internal val invoked = java.util.Collections.synchronizedList(ArrayList<String>())
            @Volatile internal var nextChrome: IntArray? = null
            @Volatile internal var nextRequests: IntArray? = null
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun answer(id: Int, answer: String?) { posted += Handed.Answer(id, answer) }
            @JvmStatic @Implementation fun pictureChanged(source: String, revoked: Boolean) { posted += Handed.Picture(source, revoked) }
            @JvmStatic @Implementation fun journal(line: String) { posted += Handed.Journal(line) }
            @JvmStatic @Implementation fun presence(answer: String) { posted += Handed.Changed("presence $answer") }
            @JvmStatic @Implementation fun background(busy: Boolean) = -1.0
            @JvmStatic @Implementation fun chrome(): IntArray? = nextChrome.also { nextChrome = null }
            @JvmStatic @Implementation fun requests(): IntArray? = nextRequests.also { nextRequests = null }
            @JvmStatic @Implementation fun animating(): Boolean = false
            @JvmStatic @Implementation fun animating(vsyncOnly: Boolean): Boolean = false
            @JvmStatic @Implementation fun nextDue(): Double = -1.0
            @JvmStatic @Implementation fun owed(): Boolean = false
            @JvmStatic @Implementation fun timerHeld(): Int = 0
            @JvmStatic @Implementation fun timerObservation(scrolling: Boolean, sampling: Boolean, applying: Boolean, draw: Boolean) = false
            @JvmStatic @Implementation fun invoke(body: String): Int {
                assertFalse("Native.invoke must not re-enter borrowed agentTurn", inAgentTurn)
                invoked += body
                return 37
            }
        }
    }

    @Test fun anOrdinaryReplyDoesNotOvertakeAnEarlierInput() {
        val handler = ArrayDeque<() -> Unit>()
        var price = 0
        var selectedPrice = 0
        val replies = OwnerReplies({ handler.addLast(it) }) { price = (it as Handed.Answer).value!!.toInt() }
        replies.hand(Handed.Answer(1, "10"))
        handler.addLast { selectedPrice = price }
        replies.hand(Handed.Answer(2, "20"))

        while (handler.isNotEmpty()) handler.removeFirst().invoke()

        assertEquals(10, selectedPrice)
        assertEquals(20, price)
        assertTrue(replies.take().isEmpty())
    }

    @Test fun anAgentWaitTakesOnlyWhatTheReaderHandedTheOwnerBeforeItsHandlerCanRun() {
        val owner = Executors.newSingleThreadExecutor()
        val handler = LinkedBlockingQueue<() -> Unit>()
        val waiting = CountDownLatch(1)
        val delivered = CountDownLatch(1)
        val applied = ArrayList<Handed>()
        var ownerThread: Thread? = null
        var unrelated = false
        val replies = OwnerReplies({ handler.add(it) }) {
            assertSame(ownerThread, Thread.currentThread())
            applied.add(it)
        }
        // What an extension did before its answer is taken before that answer, in the order it did it.
        val handed = listOf(
            Handed.Answer(1, "first"), Handed.Picture("photos:agent-1", true), Handed.Journal("photos: revoked"),
            Handed.Changed("photos.photoAssets"), Handed.Answer(2, null),
        )
        try {
            val clock = owner.submit {
                ownerThread = Thread.currentThread()
                waiting.countDown()
                assertTrue(delivered.await(10, TimeUnit.SECONDS))
                assertTrue(applied.isEmpty())
                for (h in replies.take()) replies.deliver(h)
                assertEquals(handed, applied)
                assertFalse("a clock wait must not dispatch input or a frame", unrelated)
            }
            assertTrue(waiting.await(10, TimeUnit.SECONDS))
            handler.add { unrelated = true }
            handed.forEach(replies::hand)
            delivered.countDown()
            clock.get(10, TimeUnit.SECONDS)
            owner.submit {
                while (true) (handler.poll() ?: break).invoke()
                assertTrue(unrelated)
                assertEquals("the queued wake must not deliver anything twice", handed.size, applied.size)
                replies.hand(Handed.Answer(3, "idle"))
                handler.remove().invoke()
                assertEquals(handed + Handed.Answer(3, "idle"), applied)
                assertTrue(replies.take().isEmpty())
            }.get(10, TimeUnit.SECONDS)
        } finally {
            delivered.countDown()
            owner.shutdownNow()
        }
    }

    /** A module call ([Requests.MODULE]) or presence check ([Requests.PRESENCE]) as exact2 writes it. */
    private fun request(kind: Int, id: Int, body: String): IntArray {
        val bytes = body.toByteArray(Charsets.UTF_8)
        val words = IntArray((bytes.size + 3) / 4) { w -> (0 until 4).sumOf { k -> ((bytes.getOrNull(w * 4 + k)?.toInt() ?: 0) and 255) shl (8 * k) } }
        return intArrayOf(kind, id, 1 + words.size, bytes.size) + words
    }

    /** With no activity the reader still answers: a tell, a source's read and a presence check each go to the
     * extensions, which answer by the owner's queue, after the picture and the journal line handed before them. An
     * unanswered call would hold every later `clock settle` for its whole bound. */
    @Test fun aDetachedReaderAnswersByTheOwnersQueueAfterWhatWasHandedBeforeIt() {
        Host.posted.clear()
        exact.app.ExactExtensions.process(mapOf("probe" to { ctx -> object : ExactExtension(ctx) {
            override fun later(name: String, args: org.json.JSONObject, reply: (org.json.JSONObject) -> Unit) {
                if (name == "readText") return reply(org.json.JSONObject().put("exact:answer", "Paste \"this\"\n🍋"))
                if (name == "broken") error("reader failed")
                if (name == "status") {
                    android.os.Handler(Looper.getMainLooper()).post { reply(org.json.JSONObject().put("state", "granted")) }
                    return
                }
                reply(org.json.JSONObject().put("error", "a value"))
            }
            override fun picture(source: String, width: Int, height: Int, fit: String, owned: Boolean,
                                 cancel: PictureCancellation, reply: (android.graphics.Bitmap?, String?) -> Unit) {
                error("failed to decode ${width}x$height")
            }
        } }))
        Extensions.bind(RuntimeEnvironment.getApplication())
        val owner = Owner(false, false, 0) { "0" }
        val thread = Owner::class.java.getDeclaredField("thread").apply { isAccessible = true }
            .get(owner) as LooperThread
        val agent = Executors.newSingleThreadExecutor()
        Exact.owner = owner
        try {
            val requested = CountDownLatch(1)
            val handed = CountDownLatch(1)
            // An agent operation holds the owner: the requests go to main, and its next turn takes what came back.
            val turn = agent.submit<String> {
                owner.ask {
                    assertEquals("[]", owner.agentTurn(
                        request(Requests.MODULE, 5, """{"extension":"photos","preferred":{}}""") +
                            request(Requests.MODULE, 6, """{"extension":"photos","source":"photoAssets","args":{}}""") +
                            request(Requests.MODULE, 8, """{"op":"ping"}""") +
                            request(Requests.MODULE, 9, """{"extension":"probe","op":"ping"}""") +
                            request(Requests.MODULE, 10, """{"extension":"probe","send":"ping"}""") +
                            request(Requests.MODULE, 11, """{"extension":"probe","send":"ask","admit":{"status":"permission","field":"state"}}""") +
                            request(Requests.MODULE, 12, """{"extension":"probe","dispose":false}""") +
                            request(Requests.MODULE, 13, """{"extension":"probe","dispose":[42]}""") +
                            request(Requests.MODULE, 14, """{"extension":"probe","dispose":[]}""") +
                            request(Requests.MODULE, 15, """{"extension":"probe","source":false}""") +
                            request(Requests.MODULE, 16, """{"extension":"probe","view":"unused"}""") +
                            request(Requests.MODULE, 17, """{"extension":"probe","send":"broken"}""") +
                            request(Requests.MODULE, 18, """{"extension":"probe","source":"","send":"ping"}""") +
                            request(Requests.MODULE, 19, """{"extension":"probe","source":false,"preferred":{}}""") +
                            request(Requests.MODULE, 20, """{"extension":"probe","cancel":4294967297}""") +
                            request(Requests.MODULE, 21, """{"extension":"probe","source":null,"send":"ping"}""") +
                            request(Requests.MODULE, 22, """{"extension":"probe","picture":"p","width":"1080","height":1920.0}""") +
                            request(Requests.MODULE, 23, """{"extension":"probe","send":"broken","admit":{"status":"status","field":"state"}}""") +
                            request(Requests.MODULE, 24, """{"extension":"probe","send":"readText"}""") +
                            request(Requests.PRESENCE, 7, """{"call":1,"origin":"app"}""")))
                    requested.countDown()
                    assertTrue(handed.await(10, TimeUnit.SECONDS))
                    owner.agentTurn(null)
                }
            }
            assertTrue(requested.await(10, TimeUnit.SECONDS))
            Exact.pictureChanged("photos:agent-1", true)
            Exact.journal("photos: revoked photos:agent-1")
            shadowOf(Looper.getMainLooper()).idle()
            handed.countDown()
            fun unsupported(id: Int) = org.json.JSONObject().put("id", id).put("error", "NotSupportedError")
            fun failed(id: Int, message: String) = org.json.JSONObject().put("id", id).put("error", "Error").put("message", message)
            assertEquals(
                org.json.JSONArray()
                    .put(org.json.JSONObject().put("picture", "photos:agent-1").put("revoked", true))
                    .put(org.json.JSONObject().put("journal", "photos: revoked photos:agent-1"))
                    .put(unsupported(5)).put(unsupported(6)).put(unsupported(8)).put(unsupported(9))
                    .put(org.json.JSONArray().put(10).put("""{"error":"a value"}"""))
                    .put(org.json.JSONArray().put(11).put("""{"error":"NotAllowedError","message":"person-required"}"""))
                    .put(unsupported(12)).put(unsupported(13)).put(org.json.JSONArray().put(14).put("{}")).put(unsupported(15))
                    .put(org.json.JSONArray().put(16).put("{}")).put(failed(17, "reader failed"))
                    .put(org.json.JSONArray().put(18).put("""{"error":"a value"}""")).put(unsupported(19)).put(unsupported(20))
                    .put(org.json.JSONArray().put(21).put("""{"error":"a value"}""")).put(failed(22, "failed to decode 1080x1920"))
                    .put(org.json.JSONArray().put(24).put(org.json.JSONObject.quote("Paste \"this\"\n🍋")))
                    .put(failed(23, "reader failed"))
                    .toString(),
                turn.get(10, TimeUnit.SECONDS),
            )
            owner.ask {}
            // The presence check answers by its own door, posted; the rest were the agent's, delivered once.
            assertEquals(1, Host.posted.size)
            assertTrue(Host.posted.single().toString(), (Host.posted.single() as Handed.Changed).topic.contains("NotSupportedError"))
        } finally {
            Exact.owner = null
            agent.shutdownNow()
            thread.quitSafely(); thread.join(5000)
        }
    }

    @Test fun cancellingInFlightPictureDuringAgentTurnDoesNotReenterHost() {
        Host.posted.clear()
        Host.invoked.clear()
        Host.inAgentTurn = false
        val listenerInvoked = CountDownLatch(1)
        var invokeResult = -1
        var liveCancel: PictureCancellation? = null
        var livePlatformSignal: android.os.CancellationSignal? = null
        val probe = object : ExactExtension(ExtensionContext(RuntimeEnvironment.getApplication(), "agent-cancel-photos")) {
            override fun later(name: String, args: org.json.JSONObject, reply: (org.json.JSONObject) -> Unit) = reply(org.json.JSONObject())
            override fun picture(source: String, width: Int, height: Int, fit: String, owned: Boolean,
                                 cancel: PictureCancellation, reply: (android.graphics.Bitmap?, String?) -> Unit) {
                liveCancel = cancel
                livePlatformSignal = cancel.acquireSignal()!!.signal
                cancel.onCancel {
                    invokeResult = Exact.invoke("""{"event":"cancelled"}""")
                    listenerInvoked.countDown()
                }
            }
        }
        Extensions.clearPictureStateForTests()
        Extensions.installForTests("agent-cancel-photos", probe)
        val owner = Owner(false, false, 0) { "0" }
        val thread = Owner::class.java.getDeclaredField("thread").apply { isAccessible = true }
            .get(owner) as LooperThread
        Exact.owner = owner
        try {
            val askBody = """{"extension":"agent-cancel-photos","picture":"photos:live","width":40,"height":30,"fit":"cover","owned":false}"""
            owner.ask { owner.agentTurn(request(Requests.MODULE, 91, askBody)) }
            shadowOf(Looper.getMainLooper()).idle()
            assertNotNull("picture request started on main", liveCancel)
            assertFalse(liveCancel!!.isCanceled)
            assertFalse(livePlatformSignal!!.isCanceled)

            // Cancel while `agentTurn` holds the host borrow on the owner thread.
            owner.ask {
                Host.inAgentTurn = true
                try {
                    owner.agentTurn(intArrayOf(Requests.CANCEL_PICTURE, 92, 1, 91))
                } finally {
                    Host.inAgentTurn = false
                }
            }
            assertTrue("cancellation listener delivered off owner thread and invoked handler", listenerInvoked.await(5, TimeUnit.SECONDS))
            Extensions.flushPictureCancelsForTests()
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(liveCancel.isCanceled)
            assertTrue(livePlatformSignal.isCanceled)
            assertEquals(37, invokeResult)
            assertEquals(listOf("""{"event":"cancelled"}"""), Host.invoked.toList())
        } finally {
            Exact.owner = null
            Extensions.installForTests("agent-cancel-photos", null)
            Extensions.clearPictureStateForTests()
            Host.inAgentTurn = false
            Host.invoked.clear()
            thread.quitSafely(); thread.join(5000)
        }
    }

    @Test fun coldDispatchCancellationPreservesOrderBehindQueuedOrdinaryAsk() {
        var started = 0
        val probe = object : ExactExtension(ExtensionContext(RuntimeEnvironment.getApplication(), "cold-order-photos")) {
            override fun later(name: String, args: org.json.JSONObject, reply: (org.json.JSONObject) -> Unit) = reply(org.json.JSONObject())
            override fun picture(source: String, width: Int, height: Int, fit: String, owned: Boolean,
                                 cancel: PictureCancellation, reply: (android.graphics.Bitmap?, String?) -> Unit) {
                started++
            }
        }
        Extensions.clearPictureStateForTests()
        Extensions.installForTests("cold-order-photos", probe)
        val owner = Owner(false, false, 0) { "0" }
        val thread = Owner::class.java.getDeclaredField("thread").apply { isAccessible = true }
            .get(owner) as LooperThread
        val mainNow = Owner::class.java.getDeclaredField("mainNow").apply { isAccessible = true }
            .get(owner) as android.os.Handler
        val runHandoff = Owner::class.java.getDeclaredMethod("runHandoff").apply { isAccessible = true }
        Exact.owner = owner
        try {
            val askBody = """{"extension":"cold-order-photos","picture":"photos:cold","width":40,"height":30,"fit":"cover","owned":false}"""
            // 1. Older ask queued on ordinary `main` handler (not drained yet).
            owner.ask { owner.agentTurn(request(Requests.MODULE, 101, askBody)) }
            // 2. Newer cancellation queued through the cold `mainNow` handoff, which runs ahead of ordinary `main`.
            owner.ask { owner.postRequests(intArrayOf(Requests.CANCEL_PICTURE, 102, 1, 101), mainNow) }
            // 3. Cold handoff runs BEFORE ordinary `main` messages.
            runHandoff.invoke(owner)
            // 4. Ordinary `main` messages then drain.
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals("retired ask queued on ordinary main must never start after cold handoff cancellation", 0, started)
        } finally {
            Exact.owner = null
            Extensions.installForTests("cold-order-photos", null)
            Extensions.clearPictureStateForTests()
            thread.quitSafely(); thread.join(5000)
        }
    }

    @Test fun laterTurnAlertRunsAfterItsInterveningChromeCallback() {
        val owner = Owner(false, false, 0) { "0" }
        val thread = Owner::class.java.getDeclaredField("thread").apply { isAccessible = true }
            .get(owner) as LooperThread
        val main = Owner::class.java.getDeclaredField("main").apply { isAccessible = true }
            .get(owner) as android.os.Handler
        val mainNow = Owner::class.java.getDeclaredField("mainNow").apply { isAccessible = true }
            .get(owner) as android.os.Handler
        val produced = Owner::class.java.getDeclaredMethod("produced").apply { isAccessible = true }
        val runHandoff = Owner::class.java.getDeclaredMethod("runHandoff").apply { isAccessible = true }
        val events = ArrayList<String>()
        owner.chrome = { c -> events += "chrome:${c[0]}" }
        owner.asked = { words, _ -> events += "req:${words[0]}:${words[1]}" }
        Exact.owner = owner
        try {
            // Turn 1 posts an older request while main dispatch is held; Turn 2 updates system bar
            // chrome and then opens an alert. Turn 1's drain must not run Turn 2's alert before Turn 2's chrome.
            owner.ask {
                Host.nextChrome = null
                Host.nextRequests = request(Requests.MODULE, 301, """{"op":"ping"}""")
                produced.invoke(owner)
                Host.nextChrome = intArrayOf(7)
                Host.nextRequests = request(Requests.SURFACE, 302, """{"kind":"alert","title":"Alert"}""")
                produced.invoke(owner)
            }
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(
                listOf("req:${Requests.MODULE}:301", "chrome:7", "req:${Requests.SURFACE}:302"),
                events,
            )

            // A stale earlier main runnable already drained by a cold handoff must likewise leave
            // a later turn's chrome ahead of that turn's alert.
            events.clear()
            owner.ask {
                owner.postRequests(request(Requests.MODULE, 303, """{"op":"ask"}"""), main)
                owner.postRequests(intArrayOf(Requests.CANCEL_PICTURE, 304, 1, 303), mainNow)
            }
            runHandoff.invoke(owner)
            owner.ask {
                Host.nextChrome = intArrayOf(9)
                Host.nextRequests = request(Requests.SURFACE, 305, """{"kind":"alert","title":"Later"}""")
                produced.invoke(owner)
            }
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(
                listOf(
                    "req:${Requests.MODULE}:303",
                    "req:${Requests.CANCEL_PICTURE}:304",
                    "chrome:9",
                    "req:${Requests.SURFACE}:305",
                ),
                events,
            )
        } finally {
            Host.nextChrome = null
            Host.nextRequests = null
            Exact.owner = null
            thread.quitSafely(); thread.join(5000)
        }
    }

    @Test fun localPlatformSignalCancellationDeliversNullAnswerThroughAgentTurn() {
        Host.posted.clear()
        val probe = object : ExactExtension(ExtensionContext(RuntimeEnvironment.getApplication(), "local-cancel-photos")) {
            override fun later(name: String, args: org.json.JSONObject, reply: (org.json.JSONObject) -> Unit) = reply(org.json.JSONObject())
            override fun picture(source: String, width: Int, height: Int, fit: String, owned: Boolean,
                                 cancel: PictureCancellation, reply: (android.graphics.Bitmap?, String?) -> Unit) {
                cancel.acquireSignal()!!.use { lease ->
                    val signal = lease.signal
                    signal.cancel()
                    assertTrue(signal.isCanceled)
                    assertFalse(cancel.isCanceled)
                    reply(null, null)
                }
            }
        }
        Extensions.clearPictureStateForTests()
        Extensions.installForTests("local-cancel-photos", probe)
        val owner = Owner(false, false, 0) { "0" }
        val thread = Owner::class.java.getDeclaredField("thread").apply { isAccessible = true }
            .get(owner) as LooperThread
        val agent = Executors.newSingleThreadExecutor()
        Exact.owner = owner
        try {
            val requested = CountDownLatch(1)
            val replied = CountDownLatch(1)
            val turn = agent.submit<String> {
                owner.ask {
                    val askBody = """{"extension":"local-cancel-photos","picture":"photos:retryable","width":40,"height":30,"fit":"cover","owned":false}"""
                    assertEquals("[]", owner.agentTurn(request(Requests.MODULE, 401, askBody)))
                    requested.countDown()
                    assertTrue(replied.await(5, TimeUnit.SECONDS))
                    owner.agentTurn(null)
                }
            }
            assertTrue(requested.await(5, TimeUnit.SECONDS))
            shadowOf(Looper.getMainLooper()).idle()
            replied.countDown()
            assertEquals(
                org.json.JSONArray().put(org.json.JSONArray().put(401).put(org.json.JSONObject.NULL)).toString(),
                turn.get(5, TimeUnit.SECONDS),
            )
            assertFalse(Extensions.hasInFlightPictureForTests(401))
        } finally {
            Exact.owner = null
            Extensions.installForTests("local-cancel-photos", null)
            Extensions.clearPictureStateForTests()
            agent.shutdownNow()
            thread.quitSafely(); thread.join(5000)
        }
    }

    @Test fun ownerSurvivesPlatformCancelThreadCreationFailureAndPostsBatch() {
        var handle: PictureCancellation? = null
        val signalCancelled = CountDownLatch(1)
        val probe = object : ExactExtension(ExtensionContext(RuntimeEnvironment.getApplication(), "owner-oom-photos")) {
            override fun later(name: String, args: org.json.JSONObject, reply: (org.json.JSONObject) -> Unit) = reply(org.json.JSONObject())
            override fun picture(source: String, width: Int, height: Int, fit: String, owned: Boolean,
                                 cancel: PictureCancellation, reply: (android.graphics.Bitmap?, String?) -> Unit) {
                handle = cancel
                cancel.acquireSignal()!!.signal.setOnCancelListener { signalCancelled.countDown() }
            }
        }
        Extensions.clearPictureStateForTests()
        Extensions.installForTests("owner-oom-photos", probe)
        val owner = Owner(false, false, 0) { "0" }
        val thread = Owner::class.java.getDeclaredField("thread").apply { isAccessible = true }
            .get(owner) as LooperThread
        val main = Owner::class.java.getDeclaredField("main").apply { isAccessible = true }
            .get(owner) as android.os.Handler
        val delivered = ArrayList<Int>()
        owner.asked = { words, _ ->
            delivered += words[1]
            Requests.detached(words, null)
        }
        val failedOnce = java.util.concurrent.atomic.AtomicBoolean(false)
        Exact.owner = owner
        try {
            val askBody = """{"extension":"owner-oom-photos","picture":"photos:oom","width":40,"height":30,"fit":"cover","owned":false}"""
            owner.ask { owner.postRequests(request(Requests.MODULE, 501, askBody), main) }
            shadowOf(Looper.getMainLooper()).idle()
            assertNotNull(handle)
            PictureCancels.platformCancelExecutor = java.util.concurrent.Executor { task ->
                if (failedOnce.compareAndSet(false, true)) throw OutOfMemoryError("pthread_create failed")
                PictureCancels.delegatePlatformCancelForTests(task)
            }
            // Submitting the cancellation on the owner thread must not throw or terminate the owner session.
            owner.ask { owner.postRequests(intArrayOf(Requests.CANCEL_PICTURE, 502, 1, 501), main) }
            // Off-UI background retry delivers the original signal even BEFORE main dispatch drains!
            assertTrue("original signal fires via off-UI retry while main is held", signalCancelled.await(5, TimeUnit.SECONDS))
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("owner thread remains alive after cancellation submit failure", thread.isAlive)
            assertEquals("cancellation batch still posted and delivered to main", listOf(501, 502), delivered)
            assertTrue("handle retired immediately", handle!!.isCanceled)
            assertFalse("request unregistered", Extensions.hasInFlightPictureForTests(501))
            Extensions.flushPictureCancelsForTests()
        } finally {
            var drainError: Throwable? = null
            try {
                PictureCancels.resetExecutorsForTests()
                Extensions.flushPictureCancelsForTests()
            } catch (e: Throwable) {
                drainError = e
            } finally {
                Exact.owner = null
                Extensions.installForTests("owner-oom-photos", null)
                Extensions.clearPictureStateForTests()
                thread.quitSafely(); thread.join(5000)
            }
            if (drainError != null) throw drainError
        }
    }
}

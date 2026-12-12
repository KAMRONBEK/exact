package exact.clipboard

import android.app.Activity
import android.app.KeyguardManager
import android.companion.virtual.VirtualDevice
import android.companion.virtual.VirtualDeviceManager
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.os.Looper
import dev.exact.canvas.Cause
import dev.exact.canvas.ExtensionContext
import dev.exact.canvas.ExtensionInvokeTest.Host
import dev.exact.canvas.Extensions
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowViewRootImpl
import org.robolectric.util.ReflectionHelpers
import java.time.Duration

@Implements(VirtualDeviceManager::class)
internal class SpyVirtualDeviceManager {
    companion object {
        var devices: List<VirtualDevice> = emptyList()
        var failure: RuntimeException? = null
        fun reset() {
            devices = emptyList()
            failure = null
        }
    }

    @Implementation
    fun getVirtualDevices(): List<VirtualDevice> {
        failure?.let { throw it }
        return devices
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], manifest = Config.NONE, shadows = [Host::class, SpyClipboardManager::class, SpyVirtualDeviceManager::class])
class AndroidProbeEntryTest {
    private class DeviceActivity : Activity() {
        var assignedDeviceId: Int = Context.DEVICE_ID_DEFAULT
        override fun getDeviceId(): Int = assignedDeviceId
    }

    private val window = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = window.get()
    private val board = activity.getSystemService(ClipboardManager::class.java)

    @Before fun enter() {
        SpyClipboardManager.reset()
        SpyVirtualDeviceManager.reset()
        Extensions.front = { activity }
        Extensions.started()
        Extensions.resumed()
        window.windowFocusChanged(true)
        Extensions.windowFocusChanged(true)
        shadowOf(activity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
    }

    @After fun leave() {
        SpyClipboardManager.reset()
        SpyVirtualDeviceManager.reset()
        Extensions.paused()
        Extensions.stopped(false)
        Extensions.front = { null }
    }

    private fun probe(module: ClipboardModule, name: String, args: JSONObject = JSONObject()): JSONObject {
        lateinit var result: JSONObject
        module.later(name, args) { result = it }
        shadowOf(Looper.getMainLooper()).idle()
        return result
    }

    private fun deliverFocus(target: Activity, hasFocus: Boolean) {
        val root = target.window.decorView.parent
        Shadow.extract<ShadowViewRootImpl>(root).callWindowFocusChanged(hasFocus)
        ReflectionHelpers.callInstanceMethod<Unit>(root, "handleWindowFocusChanged")
        Extensions.windowFocusChanged(hasFocus)
    }

    @Test fun foregroundEntryHoldsProbesUntilResumeAndWindowFocusAndCancelsOnStopOrDetach() {
        val extContext = ExtensionContext(activity.applicationContext, "clipboard")
        val scoped = ClipboardModule(extContext)
        try {
            SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "text/plain") }
            val initialToken = probe(scoped, "changeCount").getString("exact:answer")

            // Leave app: onPause -> focus loss -> onStop (foreground false).
            Extensions.paused()
            scoped.paused()
            deliverFocus(activity, false)
            Extensions.stopped(false)
            extContext.foreground = false
            scoped.foreground(false)

            // Another app copies a screenshot while we are away.
            SpyClipboardManager.descriptionOverride = { StampedDescription(2000L, "image/png") }

            // ExactActivity.onStart() sets STARTING and publishes hidden = false (foreground true) before onResume/focus.
            Extensions.started()
            extContext.foreground = true
            scoped.foreground(true)
            val readsBeforeEntry = SpyClipboardManager.descriptionReads
            val startImg = mutableListOf<JSONObject>()
            val startCnt = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 1), startImg::add)
            scoped.later("changeCount", JSONObject(), null, Cause("app", request = 2), startCnt::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("probe during onStart waits for focus", startImg.isEmpty())
            assertTrue("changeCount during onStart waits for focus", startCnt.isEmpty())
            assertEquals(readsBeforeEntry, SpyClipboardManager.descriptionReads)

            // onResume runs before WindowManagerService delivers onWindowFocusChanged(true).
            Extensions.resumed()
            scoped.resumed()
            val resumeImg = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 3), resumeImg::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(startImg.isEmpty())
            assertTrue(startCnt.isEmpty())
            assertTrue(resumeImg.isEmpty())
            assertEquals(readsBeforeEntry, SpyClipboardManager.descriptionReads)

            // Window focus arrives: held probes settle with the screenshot and new token.
            deliverFocus(activity, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, startImg.size)
            assertTrue(startImg[0].getBoolean("exact:answer"))
            assertEquals(1, resumeImg.size)
            assertTrue(resumeImg[0].getBoolean("exact:answer"))
            assertEquals(1, startCnt.size)
            assertNotEquals(initialToken, startCnt[0].getString("exact:answer"))

            // Stop before focus arrives denies held probes without reading the clipboard.
            val stopCtrl = Robolectric.buildActivity(Activity::class.java).create().start()
            val stopAct = stopCtrl.get()
            shadowOf(stopAct.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
            try {
                Extensions.paused()
                scoped.paused()
                deliverFocus(activity, false)
                Extensions.stopped(false)
                extContext.foreground = false
                scoped.foreground(false)
                Extensions.front = { stopAct }
                Extensions.started()
                extContext.foreground = true
                scoped.foreground(true)
                val readsAtStopStart = SpyClipboardManager.descriptionReads
                val stopReplies = mutableListOf<JSONObject>()
                scoped.later("has", JSONObject().put("type", "image/png"), stopReplies::add)
                assertTrue(stopReplies.isEmpty())
                stopCtrl.stop()
                assertEquals(1, stopReplies.size)
                assertEquals("NotAllowedError", stopReplies[0].getString("error"))
                assertEquals(readsAtStopStart, SpyClipboardManager.descriptionReads)
            } finally {
                stopCtrl.destroy()
                Extensions.front = { activity }
            }

            // Detaching the decor view before focus arrives also denies held probes.
            val detachCtrl = Robolectric.buildActivity(Activity::class.java).setup()
            val detachAct = detachCtrl.get()
            shadowOf(detachAct.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
            try {
                deliverFocus(detachAct, false)
                Extensions.paused()
                scoped.paused()
                Extensions.stopped(false)
                extContext.foreground = false
                scoped.foreground(false)
                Extensions.front = { detachAct }
                Extensions.started()
                extContext.foreground = true
                scoped.foreground(true)
                val detachReplies = mutableListOf<JSONObject>()
                scoped.later("has", JSONObject().put("type", "image/png"), detachReplies::add)
                assertTrue(detachReplies.isEmpty())
                ReflectionHelpers.callInstanceMethod<Unit>(detachAct.window.decorView, "dispatchDetachedFromWindow")
                assertEquals(1, detachReplies.size)
                assertEquals("NotAllowedError", detachReplies[0].getString("error"))
            } finally {
                detachCtrl.destroy()
                Extensions.front = { activity }
            }

            // Focus never arriving (e.g. unfocused split-screen pane) settles within the bounded timeout.
            Extensions.paused()
            scoped.paused()
            deliverFocus(activity, false)
            Extensions.stopped(false)
            extContext.foreground = false
            scoped.foreground(false)
            Extensions.started()
            extContext.foreground = true
            scoped.foreground(true)
            Extensions.resumed()
            scoped.resumed()
            val timedOut = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "image/png"), timedOut::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(timedOut.isEmpty())
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(1500))
            assertEquals(1, timedOut.size)
            assertEquals("NotAllowedError", timedOut[0].getString("error"))

            // Cold start (fresh module created during onStart before onResume and focus),
            // request cancellation, queue overflow, and destroy during foreground entry.
            val coldCtrl = Robolectric.buildActivity(Activity::class.java).setup()
            val coldAct = coldCtrl.get()
            shadowOf(coldAct.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
            deliverFocus(coldAct, false)
            Extensions.front = { coldAct }
            Extensions.started()
            val coldCtx = ExtensionContext(coldAct.applicationContext, "clipboard")
            val cold = ClipboardModule(coldCtx)
            try {
                SpyClipboardManager.descriptionOverride = { StampedDescription(3000L, "image/png") }
                val coldReplies = mutableListOf<JSONObject>()
                val canceledReply = mutableListOf<JSONObject>()
                cold.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 500), canceledReply::add)
                for (i in 1..64) {
                    if (i == 1) cold.cancel(500)
                    cold.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 500 + i), coldReplies::add)
                }
                val entryOverflow = mutableListOf<JSONObject>()
                cold.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 600), entryOverflow::add)
                assertEquals(1, entryOverflow.size)
                assertEquals("NotReadableError", entryOverflow[0].getString("error"))
                assertTrue(coldReplies.isEmpty())
                assertTrue(canceledReply.isEmpty())

                Extensions.resumed()
                cold.resumed()
                deliverFocus(coldAct, true)
                shadowOf(Looper.getMainLooper()).idle()
                assertTrue(canceledReply.isEmpty())
                assertEquals(64, coldReplies.size)
                assertTrue(coldReplies.all { it.getBoolean("exact:answer") })

                // Destroy during foreground entry drops held probes without replying.
                Extensions.paused()
                cold.paused()
                deliverFocus(coldAct, false)
                Extensions.stopped(false)
                coldCtx.foreground = false
                cold.foreground(false)
                Extensions.started()
                coldCtx.foreground = true
                cold.foreground(true)
                val afterDestroy = mutableListOf<JSONObject>()
                cold.later("has", JSONObject().put("type", "image/png"), afterDestroy::add)
                cold.destroy {}
                shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(1500))
                assertTrue(afterDestroy.isEmpty())
            } finally {
                cold.destroy {}
                coldCtrl.destroy()
                Extensions.front = { activity }
            }
            assertEquals(0, SpyClipboardManager.registrations)
        } finally {
            scoped.destroy {}
            Extensions.started()
            Extensions.resumed()
            Extensions.front = { activity }
        }
    }

    @Test fun lazyModuleHonorsHostActivityPhaseAndReservesFocusWaitForStartOrResume() {
        SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "image/png") }

        // 1. Paused under a translucent activity (onPause without onStop/foreground(false)):
        //    a lazily created module must reject immediately, not queue until the overlay closes.
        Extensions.paused()
        deliverFocus(activity, false)
        val pausedCtx = ExtensionContext(activity.applicationContext, "clipboard")
        val pausedModule = ClipboardModule(pausedCtx)
        try {
            val readsBefore = SpyClipboardManager.descriptionReads
            val pausedHas = mutableListOf<JSONObject>()
            val pausedCount = mutableListOf<JSONObject>()
            pausedModule.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 701), pausedHas::add)
            pausedModule.later("changeCount", JSONObject(), null, Cause("app", request = 702), pausedCount::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, pausedHas.size)
            assertEquals("NotAllowedError", pausedHas[0].getString("error"))
            assertEquals(1, pausedCount.size)
            assertEquals("NotAllowedError", pausedCount[0].getString("error"))
            assertEquals(readsBefore, SpyClipboardManager.descriptionReads)

            // Dismissing the overlay within 1 s does not answer the already-rejected probes;
            // only new probes issued after onResume wait for focus and succeed.
            Extensions.resumed()
            pausedModule.resumed()
            val afterResumeHas = mutableListOf<JSONObject>()
            pausedModule.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 703), afterResumeHas::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(afterResumeHas.isEmpty())

            deliverFocus(activity, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, pausedHas.size)
            assertEquals(1, pausedCount.size)
            assertEquals(1, afterResumeHas.size)
            assertTrue(afterResumeHas[0].getBoolean("exact:answer"))
        } finally {
            pausedModule.destroy {}
        }

        // 2. Stopped activity: a lazily created module must reject immediately even if context.foreground is true.
        Extensions.paused()
        deliverFocus(activity, false)
        Extensions.stopped(false)
        val stoppedModule = ClipboardModule(ExtensionContext(activity.applicationContext, "clipboard"))
        try {
            val readsBefore = SpyClipboardManager.descriptionReads
            val stoppedReply = mutableListOf<JSONObject>()
            stoppedModule.later("has", JSONObject().put("type", "image/png"), stoppedReply::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, stoppedReply.size)
            assertEquals("NotAllowedError", stoppedReply[0].getString("error"))
            assertEquals(readsBefore, SpyClipboardManager.descriptionReads)
        } finally {
            stoppedModule.destroy {}
        }

        // 3. Already-focused resumed activity that lost focus without onPause (e.g. notification shade):
        //    a lazily created module must reject immediately rather than waiting 1 s.
        Extensions.started()
        Extensions.resumed()
        deliverFocus(activity, true)
        deliverFocus(activity, false)
        val blurredModule = ClipboardModule(ExtensionContext(activity.applicationContext, "clipboard"))
        try {
            val readsBefore = SpyClipboardManager.descriptionReads
            val blurredReply = mutableListOf<JSONObject>()
            blurredModule.later("has", JSONObject().put("type", "image/png"), blurredReply::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, blurredReply.size)
            assertEquals("NotAllowedError", blurredReply[0].getString("error"))
            assertEquals(readsBefore, SpyClipboardManager.descriptionReads)
        } finally {
            blurredModule.destroy {}
        }

        // 4. Freshly resumed activity before its initial onWindowFocusChanged(true):
        //    a lazily created module holds the probe until focus arrives and then succeeds.
        Extensions.paused()
        Extensions.resumed()
        val resumingModule = ClipboardModule(ExtensionContext(activity.applicationContext, "clipboard"))
        try {
            val resumingReply = mutableListOf<JSONObject>()
            resumingModule.later("has", JSONObject().put("type", "image/png"), resumingReply::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("probe right after onResume before initial focus waits", resumingReply.isEmpty())
            deliverFocus(activity, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, resumingReply.size)
            assertTrue(resumingReply[0].getBoolean("exact:answer"))
        } finally {
            resumingModule.destroy {}
        }
    }

    @Test fun pauseResumeWithoutStopStartHoldsProbesUntilWindowFocusReturns() {
        val extContext = ExtensionContext(activity.applicationContext, "clipboard")
        val scoped = ClipboardModule(extContext)
        try {
            SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "text/plain") }
            val initialToken = probe(scoped, "changeCount").getString("exact:answer")

            // A translucent activity pauses Exact and takes focus without triggering onStop/foreground(false).
            Extensions.paused()
            scoped.paused()
            deliverFocus(activity, false)
            SpyClipboardManager.descriptionOverride = { StampedDescription(2000L, "image/png") }

            // While paused, probes still reject immediately without reading the clipboard.
            val readsWhilePaused = SpyClipboardManager.descriptionReads
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals(readsWhilePaused, SpyClipboardManager.descriptionReads)

            // Dismissing the translucent activity calls onResume without another onStart/foreground(true);
            // window focus arrives a frame later.
            Extensions.resumed()
            scoped.resumed()
            val heldHas = mutableListOf<JSONObject>()
            val heldCount = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 11), heldHas::add)
            scoped.later("changeCount", JSONObject(), null, Cause("app", request = 12), heldCount::add)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("has() between onResume and focus waits for focus", heldHas.isEmpty())
            assertTrue("changeCount() between onResume and focus waits for focus", heldCount.isEmpty())
            assertEquals(readsWhilePaused, SpyClipboardManager.descriptionReads)

            // Window focus arrives: held probes resolve with the updated screenshot and token.
            deliverFocus(activity, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, heldHas.size)
            assertTrue(heldHas[0].getBoolean("exact:answer"))
            assertEquals(1, heldCount.size)
            assertNotEquals(initialToken, heldCount[0].getString("exact:answer"))

            // Pausing again before focus returns cancels the resumed focus wait with NotAllowedError.
            Extensions.paused()
            scoped.paused()
            deliverFocus(activity, false)
            Extensions.resumed()
            scoped.resumed()
            val aborted = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 13), aborted::add)
            assertTrue(aborted.isEmpty())
            Extensions.paused()
            scoped.paused()
            assertEquals(1, aborted.size)
            assertEquals("NotAllowedError", aborted[0].getString("error"))
        } finally {
            scoped.destroy {}
            Extensions.resumed()
        }
    }

    @Test fun concurrentEmptyBoardProbesCoalesceNextTurnConfirmationAndBoundPendingReplies() {
        val scoped = ClipboardModule(ExtensionContext(activity.applicationContext, "clipboard"))
        try {
            board.clearPrimaryClip()
            val replies = mutableListOf<JSONObject>()
            for (i in 1..64) {
                if (i == 1) scoped.later("changeCount", JSONObject(), null, Cause("app", request = i), replies::add)
                else scoped.later("has", JSONObject().put("type", if (i % 2 == 0) "text/plain" else "image/png"), null, Cause("app", request = i), replies::add)
            }
            assertTrue("all 64 deferred", replies.isEmpty())

            // The 65th concurrent empty probe hits the bound and settles immediately with NotReadableError.
            val overflow = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "text/plain"), null, Cause("app", request = 65), overflow::add)
            assertEquals(1, overflow.size)
            assertEquals("NotReadableError", overflow[0].getString("error"))

            // Next looper turn confirms the empty clipboard ONCE for all 64 waiters.
            val readsBeforeFlush = SpyClipboardManager.descriptionReads
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, SpyClipboardManager.descriptionReads - readsBeforeFlush)
            assertEquals(64, replies.size)
            assertTrue(replies[0].getString("exact:answer").isNotEmpty())
            for (i in 1 until 64) assertFalse(replies[i].getBoolean("exact:answer"))

            // Cancelling one waiter skips only it; cancelling all waiters skips the confirmation read.
            val kept = mutableListOf<JSONObject>()
            val dropped = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "text/plain"), null, Cause("app", request = 101), kept::add)
            scoped.later("has", JSONObject().put("type", "image/png"), null, Cause("app", request = 102), dropped::add)
            scoped.cancel(102)
            val readsBeforePartial = SpyClipboardManager.descriptionReads
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, SpyClipboardManager.descriptionReads - readsBeforePartial)
            assertEquals(1, kept.size)
            assertTrue(dropped.isEmpty())

            val allCanceled = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "text/plain"), null, Cause("app", request = 103), allCanceled::add)
            scoped.cancel(103)
            val readsBeforeNone = SpyClipboardManager.descriptionReads
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(0, SpyClipboardManager.descriptionReads - readsBeforeNone)
            assertTrue(allCanceled.isEmpty())
            assertEquals(0, SpyClipboardManager.registrations)
        } finally {
            scoped.destroy {}
        }
    }

    @Test fun api34VirtualDeviceAndActiveVirtualDevicesRefuseNullDescriptionAndPreserveToken() {
        val phoneState = SpyClipboardManager.BoardState()
        val virtualState = SpyClipboardManager.BoardState()
        val phoneBoard = Shadow.newInstanceOf(ClipboardManager::class.java)
        val virtualBoard = Shadow.newInstanceOf(ClipboardManager::class.java)
        SpyClipboardManager.routed[phoneBoard] = { phoneState }
        SpyClipboardManager.routed[virtualBoard] = { virtualState }

        val appContext = object : ContextWrapper(activity.applicationContext) {
            override fun createDeviceContext(deviceId: Int): Context {
                val target = if (deviceId == 2) virtualBoard else phoneBoard
                return object : ContextWrapper(baseContext) {
                    override fun getDeviceId(): Int = deviceId
                    override fun getSystemService(name: String): Any? =
                        if (name == Context.CLIPBOARD_SERVICE) target else super.getSystemService(name)
                }
            }
        }
        val scoped = ClipboardModule(ExtensionContext(appContext, "clipboard"))
        val vdWindow = Robolectric.buildActivity(DeviceActivity::class.java).setup()
        val vdActivity = vdWindow.get().apply { assignedDeviceId = 2 }
        try {
            phoneState.description = StampedDescription(1000L, "image/png")
            val phoneToken = probe(scoped, "changeCount").getString("exact:answer")
            assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))

            // Focused virtual-device activity with null description fails closed and preserves token.
            window.windowFocusChanged(false)
            Extensions.front = { vdActivity }
            vdWindow.windowFocusChanged(true)
            shadowOf(vdActivity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
            virtualState.description = null
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            // A non-null description succeeds on the virtual device and keeps the token for identical metadata.
            virtualState.description = StampedDescription(1000L, "image/png")
            assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            assertEquals(phoneToken, probe(scoped, "changeCount").getString("exact:answer"))

            // On default device, null description also fails closed when VirtualDeviceManager reports
            // active virtual devices or throws, preserving the token.
            vdWindow.windowFocusChanged(false)
            Extensions.front = { activity }
            window.windowFocusChanged(true)
            SpyVirtualDeviceManager.devices = listOf(Shadow.newInstanceOf(VirtualDevice::class.java))
            phoneState.description = null
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            SpyVirtualDeviceManager.devices = emptyList()
            SpyVirtualDeviceManager.failure = SecurityException("vdm unavailable")
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            // With no virtual devices active, preserved token stands and a genuine clear advances it.
            SpyVirtualDeviceManager.failure = null
            phoneState.description = StampedDescription(1000L, "image/png")
            assertEquals(phoneToken, probe(scoped, "changeCount").getString("exact:answer"))
            phoneState.description = null
            assertFalse(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            assertNotEquals(phoneToken, probe(scoped, "changeCount").getString("exact:answer"))
            assertEquals(0, SpyClipboardManager.registrations)
        } finally {
            scoped.destroy {}
            vdWindow.destroy()
            Extensions.front = { activity }
        }
    }
}

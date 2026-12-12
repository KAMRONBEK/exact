package exact.clipboard

import android.app.Activity
import android.app.AppOpsManager
import android.app.KeyguardManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Looper
import android.os.Process
import android.view.Display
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
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowDisplayManager
import org.robolectric.shadows.ShadowViewRootImpl
import org.robolectric.util.ReflectionHelpers

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], manifest = Config.NONE, shadows = [Host::class, SpyClipboardManager::class])
class AndroidProbeDeviceTest {
    private class DeviceActivity : Activity() {
        var assignedDeviceId: Int = Context.DEVICE_ID_DEFAULT
        var assignedBoard: ClipboardManager? = null
        var boardLookups: Int = 0
        var appOpsOverride: (() -> Any?)? = null
        var keyguardOverride: (() -> Any?)? = null
        var assignedDisplay: Display? = null
        override fun getDeviceId(): Int = assignedDeviceId
        override fun getDisplay(): Display? = assignedDisplay ?: super.getDisplay()
        override fun getSystemService(name: String): Any? {
            if (name == Context.APP_OPS_SERVICE && appOpsOverride != null) return appOpsOverride!!.invoke()
            if (name == Context.KEYGUARD_SERVICE && keyguardOverride != null) return keyguardOverride!!.invoke()
            if (name == Context.CLIPBOARD_SERVICE) {
                boardLookups++
                if (assignedBoard != null) return assignedBoard
            }
            return super.getSystemService(name)
        }
    }

    private val window = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = window.get()
    private val board = activity.getSystemService(ClipboardManager::class.java)

    @Before fun enter() {
        SpyClipboardManager.reset()
        Extensions.front = { activity }
        Extensions.started()
        Extensions.resumed()
        window.windowFocusChanged(true)
        Extensions.windowFocusChanged(true)
        shadowOf(activity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
    }

    @After fun leave() {
        SpyClipboardManager.reset()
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
    }

    @Test fun probesUseDeviceScopedApplicationContextAcrossActivityRecreationAndVirtualDevices() {
        val phoneState = SpyClipboardManager.BoardState()
        val virtualState = SpyClipboardManager.BoardState()
        val phoneBoard = Shadow.newInstanceOf(ClipboardManager::class.java)
        val virtualBoard = Shadow.newInstanceOf(ClipboardManager::class.java)
        SpyClipboardManager.routed[phoneBoard] = { phoneState }
        SpyClipboardManager.routed[virtualBoard] = { virtualState }

        var directAppBoardLookups = 0
        val createdFor = mutableListOf<Int>()
        val appContext = object : ContextWrapper(activity.applicationContext) {
            override fun getSystemService(name: String): Any? {
                if (name == Context.CLIPBOARD_SERVICE) directAppBoardLookups++
                return super.getSystemService(name)
            }
            override fun createDeviceContext(deviceId: Int): Context {
                createdFor.add(deviceId)
                val target = when (deviceId) {
                    Context.DEVICE_ID_DEFAULT -> phoneBoard
                    2 -> virtualBoard
                    else -> throw IllegalArgumentException("unavailable device $deviceId")
                }
                return object : ContextWrapper(baseContext) {
                    override fun getDeviceId(): Int = deviceId
                    override fun getSystemService(name: String): Any? =
                        if (name == Context.CLIPBOARD_SERVICE) target else super.getSystemService(name)
                }
            }
        }

        val scoped = ClipboardModule(ExtensionContext(appContext, "clipboard"))
        val vdWindow = Robolectric.buildActivity(DeviceActivity::class.java).setup()
        val vdActivity = vdWindow.get().apply { assignedDeviceId = 2; assignedBoard = virtualBoard }
        val badWindow = Robolectric.buildActivity(DeviceActivity::class.java).setup()
        val badActivity = badWindow.get().apply { assignedDeviceId = 99 }
        try {
            // Lazy: no createDeviceContext call until the first probe.
            assertTrue(createdFor.isEmpty())

            phoneState.description = StampedDescription(1000L, "text/plain")
            assertTrue(probe(scoped, "has", JSONObject().put("type", "text/plain")).getBoolean("exact:answer"))
            val phoneToken = probe(scoped, "changeCount").getString("exact:answer")
            assertEquals(0, directAppBoardLookups)
            assertEquals(0, SpyClipboardManager.registrations)
            assertTrue(Context.DEVICE_ID_DEFAULT in createdFor)

            // Recreating the Activity on the same device keeps tracking cleanly.
            window.destroy()
            val window2 = Robolectric.buildActivity(Activity::class.java).setup()
            val activity2 = window2.get()
            try {
                Extensions.front = { activity2 }
                window2.windowFocusChanged(true)
                shadowOf(activity2.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
                assertEquals(phoneToken, probe(scoped, "changeCount").getString("exact:answer"))
                phoneState.description = StampedDescription(1500L, "text/plain")
                val phoneToken2 = probe(scoped, "changeCount").getString("exact:answer")
                assertNotEquals(phoneToken, phoneToken2)

                // Move to virtual device 2: null description refuses on API 34+ without overwriting token.
                window2.windowFocusChanged(false)
                Extensions.front = { vdActivity }
                vdWindow.windowFocusChanged(true)
                shadowOf(vdActivity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
                vdActivity.boardLookups = 0
                assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))
                assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "text/plain")).getString("error"))
                assertEquals(0, vdActivity.boardLookups)

                // A non-null virtual device clip advances cleanly without reading phone board.
                virtualState.description = StampedDescription(2000L, "image/png")
                assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
                val vdToken = probe(scoped, "changeCount").getString("exact:answer")
                assertNotEquals(phoneToken2, vdToken)
                assertEquals(0, vdActivity.boardLookups)

                // Unavailable virtual device refuses with NotReadableError and never falls back to Activity.
                vdWindow.windowFocusChanged(false)
                Extensions.front = { badActivity }
                badWindow.windowFocusChanged(true)
                shadowOf(badActivity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
                badActivity.boardLookups = 0
                assertEquals("NotReadableError", probe(scoped, "has", JSONObject().put("type", "text/plain")).getString("error"))
                assertEquals("NotReadableError", probe(scoped, "changeCount").getString("error"))
                assertEquals(0, badActivity.boardLookups)
            } finally {
                window2.destroy()
            }
            assertEquals(0, SpyClipboardManager.registrations)
            assertEquals(0, SpyClipboardManager.activeListeners)
        } finally {
            scoped.destroy {}
            vdWindow.destroy()
            badWindow.destroy()
            Extensions.front = { activity }
        }
    }

    @Test fun sharedVirtualDeviceClipboardKeepsTokenAndManyDevicesNeedNoListenerTable() {
        val sharedState = SpyClipboardManager.BoardState()
        val boards = (0..12).associateWith {
            Shadow.newInstanceOf(ClipboardManager::class.java).also { m ->
                SpyClipboardManager.routed[m] = { sharedState }
            }
        }
        val appContext = object : ContextWrapper(activity.applicationContext) {
            override fun createDeviceContext(deviceId: Int): Context {
                val target = boards[deviceId] ?: throw IllegalArgumentException("unknown device $deviceId")
                return object : ContextWrapper(baseContext) {
                    override fun getDeviceId(): Int = deviceId
                    override fun getSystemService(name: String): Any? =
                        if (name == Context.CLIPBOARD_SERVICE) target else super.getSystemService(name)
                }
            }
        }
        val windows = (2..12).associateWith { id ->
            Robolectric.buildActivity(DeviceActivity::class.java).setup().also { w ->
                w.get().assignedDeviceId = id
                shadowOf(w.get().getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
            }
        }
        val scoped = ClipboardModule(ExtensionContext(appContext, "clipboard"))
        try {
            sharedState.description = StampedDescription(1000L, "image/png")
            val shot1 = probe(scoped, "changeCount").getString("exact:answer")

            // Visiting 11 virtual devices sharing the same clip keeps the token with zero listener limit.
            for (id in 2..12) {
                Extensions.front = { windows[id]!!.get() }
                windows[id]!!.windowFocusChanged(true)
                assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
                assertEquals(shot1, probe(scoped, "changeCount").getString("exact:answer"))
                windows[id]!!.windowFocusChanged(false)
            }

            // A new screenshot advances cleanly.
            sharedState.description = StampedDescription(2000L, "image/png")
            Extensions.front = { activity }
            window.windowFocusChanged(true)
            assertNotEquals(shot1, probe(scoped, "changeCount").getString("exact:answer"))
            assertEquals(0, SpyClipboardManager.registrations)
            assertEquals(0, SpyClipboardManager.activeListeners)
        } finally {
            scoped.destroy {}
            windows.values.forEach { it.destroy() }
            Extensions.front = { activity }
        }
    }

    @Test fun foregroundFalseAndPausedRefuseDirectAndDeferredProbesWhileWindowReportsFocus() {
        val extContext = ExtensionContext(activity.applicationContext, "clipboard")
        val scoped = ClipboardModule(extContext)
        try {
            board.clearPrimaryClip()
            val seedToken = probe(scoped, "changeCount").getString("exact:answer")

            val deferredReplies = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "text/plain"), deferredReplies::add)
            scoped.later("changeCount", JSONObject(), deferredReplies::add)
            assertTrue(deferredReplies.isEmpty())
            val readsBeforeBackground = SpyClipboardManager.descriptionReads

            // Deliver foreground(false) while decorView still reports window focus.
            assertTrue(activity.window.decorView.hasWindowFocus())
            extContext.foreground = false
            scoped.foreground(false)
            shadowOf(Looper.getMainLooper()).idle()

            assertEquals(2, deferredReplies.size)
            assertEquals("NotAllowedError", deferredReplies[0].getString("error"))
            assertEquals("NotAllowedError", deferredReplies[1].getString("error"))
            assertEquals(readsBeforeBackground, SpyClipboardManager.descriptionReads)

            // Probes while backgrounded must not read the clipboard.
            board.setPrimaryClip(ClipData.newPlainText(null, "copied-in-bg"))
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "text/plain")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))
            assertEquals(readsBeforeBackground, SpyClipboardManager.descriptionReads)

            // Returning to the foreground resumes probing and observes the new clip.
            extContext.foreground = true
            scoped.foreground(true)
            assertTrue(probe(scoped, "has", JSONObject().put("type", "text/plain")).getBoolean("exact:answer"))
            val afterBg = probe(scoped, "changeCount").getString("exact:answer")
            assertNotEquals(seedToken, afterBg)

            // Leaving and re-entering foreground before a deferred empty probe runs still refuses it.
            board.clearPrimaryClip()
            val afterClear = probe(scoped, "changeCount").getString("exact:answer")
            val toggleReplies = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "text/plain"), toggleReplies::add)
            extContext.foreground = false
            scoped.foreground(false)
            extContext.foreground = true
            scoped.foreground(true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, toggleReplies.size)
            assertEquals("NotAllowedError", toggleReplies[0].getString("error"))
            assertEquals(afterClear, probe(scoped, "changeCount").getString("exact:answer"))

            // Paused activity refuses probes even while window still reports focus.
            Extensions.paused()
            scoped.paused()
            val readsWhilePaused = SpyClipboardManager.descriptionReads
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "text/plain")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))
            assertEquals(readsWhilePaused, SpyClipboardManager.descriptionReads)

            // Also reject when only context.resumed is false (without direct module.paused()).
            Extensions.resumed()
            scoped.resumed()
            Extensions.paused()
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            Extensions.resumed()
            scoped.resumed()
            SpyClipboardManager.descriptionOverride = { StampedDescription(5000L, "text/plain") }
            assertNotEquals(afterClear, probe(scoped, "changeCount").getString("exact:answer"))
            assertEquals(0, SpyClipboardManager.registrations)
        } finally {
            Extensions.resumed()
            scoped.destroy {}
        }
    }

    @Test fun deferredProbesInvalidateOnWindowFocusLossAndDetach() {
        val scoped = ClipboardModule(ExtensionContext(activity.applicationContext, "clipboard"))
        try {
            board.clearPrimaryClip()
            val hasReplies = mutableListOf<JSONObject>()
            scoped.later("has", JSONObject().put("type", "text/plain"), hasReplies::add)
            assertTrue(hasReplies.isEmpty())
            val readsBeforeBlur = SpyClipboardManager.descriptionReads

            deliverFocus(activity, false)
            board.setPrimaryClip(ClipData.newPlainText(null, "copied-unfocused"))
            deliverFocus(activity, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, hasReplies.size)
            assertEquals("NotAllowedError", hasReplies[0].getString("error"))
            assertEquals(readsBeforeBlur, SpyClipboardManager.descriptionReads)
            assertTrue(probe(scoped, "has", JSONObject().put("type", "text/plain")).getBoolean("exact:answer"))

            board.clearPrimaryClip()
            val emptyToken = probe(scoped, "changeCount").getString("exact:answer")
            val countReplies = mutableListOf<JSONObject>()
            scoped.later("changeCount", JSONObject(), countReplies::add)
            deliverFocus(activity, false)
            board.setPrimaryClip(ClipData.newPlainText(null, "copied-during-count"))
            deliverFocus(activity, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, countReplies.size)
            assertEquals("NotAllowedError", countReplies[0].getString("error"))
            assertNotEquals(emptyToken, probe(scoped, "changeCount").getString("exact:answer"))

            // View detach (even if re-attached before flush) also invalidates deferred probes.
            val fresh = ClipboardModule(ExtensionContext(activity.applicationContext, "clipboard"))
            val detachWindow = Robolectric.buildActivity(Activity::class.java).setup()
            val detachActivity = detachWindow.get()
            try {
                Extensions.front = { detachActivity }
                detachWindow.windowFocusChanged(true)
                shadowOf(detachActivity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
                board.clearPrimaryClip()
                val detachReplies = mutableListOf<JSONObject>()
                fresh.later("has", JSONObject().put("type", "text/plain"), detachReplies::add)
                val readsBeforeDetach = SpyClipboardManager.descriptionReads
                val decor = detachActivity.window.decorView
                val attachInfo = ReflectionHelpers.getField<Any>(decor, "mAttachInfo")
                ReflectionHelpers.callInstanceMethod<Unit>(decor, "dispatchDetachedFromWindow")
                board.setPrimaryClip(ClipData.newPlainText(null, "after-detach"))
                ReflectionHelpers.callInstanceMethod<Unit>(
                    decor,
                    "dispatchAttachedToWindow",
                    ReflectionHelpers.ClassParameter.from(attachInfo.javaClass, attachInfo),
                    ReflectionHelpers.ClassParameter.from(Int::class.javaPrimitiveType, android.view.View.VISIBLE),
                )
                shadowOf(Looper.getMainLooper()).idle()
                assertEquals(1, detachReplies.size)
                assertEquals("NotAllowedError", detachReplies[0].getString("error"))
                assertEquals(readsBeforeDetach, SpyClipboardManager.descriptionReads)
            } finally {
                fresh.destroy {}
                detachWindow.destroy()
                Extensions.front = { activity }
            }
        } finally {
            scoped.destroy {}
        }
    }

    @Test fun appOpsAndKeyguardDeniedMissingOrThrowingRejectProbesAndPreserveLastObservation() {
        val devWindow = Robolectric.buildActivity(DeviceActivity::class.java).setup()
        val devActivity = devWindow.get()
        val scoped = ClipboardModule(ExtensionContext(devActivity.applicationContext, "clipboard"))
        val appOps = devActivity.getSystemService(AppOpsManager::class.java)
        try {
            Extensions.front = { devActivity }
            devWindow.windowFocusChanged(true)
            shadowOf(devActivity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)
            SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "image/png") }
            assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            val before = probe(scoped, "changeCount").getString("exact:answer")

            // READ_CLIPBOARD MODE_IGNORED rejects direct and deferred probes without altering observation.
            shadowOf(appOps).setMode("android:read_clipboard", Process.myUid(), devActivity.opPackageName, AppOpsManager.MODE_IGNORED)
            SpyClipboardManager.descriptionOverride = { null }
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "text/html")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            shadowOf(appOps).setMode("android:read_clipboard", Process.myUid(), devActivity.opPackageName, AppOpsManager.MODE_ALLOWED)
            val deferredAppOp = mutableListOf<JSONObject>()
            scoped.later("changeCount", JSONObject(), deferredAppOp::add)
            shadowOf(appOps).setMode("android:read_clipboard", Process.myUid(), devActivity.opPackageName, AppOpsManager.MODE_IGNORED)
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals(1, deferredAppOp.size)
            assertEquals("NotAllowedError", deferredAppOp[0].getString("error"))
            shadowOf(appOps).setMode("android:read_clipboard", Process.myUid(), devActivity.opPackageName, AppOpsManager.MODE_ALLOWED)

            // Missing or throwing AppOpsManager rejects direct and deferred probes.
            for (override in listOf<() -> Any?>({ null }, { throw IllegalStateException("appops unavailable") })) {
                devActivity.appOpsOverride = override
                assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
                assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))
            }
            devActivity.appOpsOverride = null
            val deferredAppOpThrow = mutableListOf<JSONObject>()
            scoped.later("changeCount", JSONObject(), deferredAppOpThrow::add)
            devActivity.appOpsOverride = { throw IllegalStateException("appops lost") }
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals("NotAllowedError", deferredAppOpThrow.single().getString("error"))
            devActivity.appOpsOverride = null

            // Missing or throwing KeyguardManager rejects direct and deferred probes without reading clipboard.
            for (override in listOf<() -> Any?>({ null }, { throw IllegalStateException("keyguard unavailable") })) {
                devActivity.keyguardOverride = override
                val readsBefore = SpyClipboardManager.descriptionReads
                assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
                assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))
                assertEquals(readsBefore, SpyClipboardManager.descriptionReads)
            }
            devActivity.keyguardOverride = null
            val deferredKg = mutableListOf<JSONObject>()
            scoped.later("changeCount", JSONObject(), deferredKg::add)
            devActivity.keyguardOverride = { null }
            shadowOf(Looper.getMainLooper()).idle()
            assertEquals("NotAllowedError", deferredKg.single().getString("error"))
            devActivity.keyguardOverride = null

            // Original observation and token remain completely preserved.
            SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "image/png") }
            assertEquals(before, probe(scoped, "changeCount").getString("exact:answer"))
            assertEquals(0, SpyClipboardManager.registrations)
        } finally {
            devActivity.appOpsOverride = null
            devActivity.keyguardOverride = null
            shadowOf(appOps).setMode("android:read_clipboard", Process.myUid(), devActivity.opPackageName, AppOpsManager.MODE_ALLOWED)
            scoped.destroy {}
            devWindow.destroy()
            Extensions.front = { activity }
        }
    }

    @Test @Config(sdk = [33]) fun api33VirtualDeviceNullDescriptionRefusesProbeAndPreservesToken() {
        val hostWindow = Robolectric.buildActivity(DeviceActivity::class.java).setup()
        val hostActivity = hostWindow.get()
        val scoped = ClipboardModule(ExtensionContext(hostActivity.applicationContext, "clipboard"))
        val dm = hostActivity.getSystemService(DisplayManager::class.java)!!
        var virtualDisplayId: Int? = null
        try {
            Extensions.front = { hostActivity }
            hostWindow.windowFocusChanged(true)
            shadowOf(hostActivity.getSystemService(KeyguardManager::class.java)).setIsDeviceLocked(false)

            // Normal single-display Android 13 accepts an empty clipboard and observes an image.
            SpyClipboardManager.descriptionOverride = { null }
            assertFalse(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            val emptyToken = probe(scoped, "changeCount").getString("exact:answer")

            SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "image/png") }
            assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            val imageToken = probe(scoped, "changeCount").getString("exact:answer")
            assertNotEquals(emptyToken, imageToken)

            // With a virtual display on API 33, ClipboardService can return null despite focus and AppOp.
            val vdId = ShadowDisplayManager.addDisplay("+w1080dp-h1920dp")
            virtualDisplayId = vdId
            val virtualDisplay = dm.getDisplay(vdId)!!
            hostActivity.assignedDisplay = virtualDisplay
            SpyClipboardManager.descriptionOverride = { null }
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            // Even on DEFAULT_DISPLAY while a secondary display exists, null stays ambiguous.
            hostActivity.assignedDisplay = null
            assertEquals("NotAllowedError", probe(scoped, "has", JSONObject().put("type", "image/png")).getString("error"))
            assertEquals("NotAllowedError", probe(scoped, "changeCount").getString("error"))

            // A non-null description proves ClipboardService granted access even with a secondary display.
            hostActivity.assignedDisplay = virtualDisplay
            SpyClipboardManager.descriptionOverride = { StampedDescription(1000L, "image/png") }
            assertTrue(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            assertEquals(imageToken, probe(scoped, "changeCount").getString("exact:answer"))

            // Once back on DEFAULT_DISPLAY alone, preserved token stands and a real clear advances it.
            hostActivity.assignedDisplay = null
            ShadowDisplayManager.removeDisplay(vdId)
            virtualDisplayId = null
            assertEquals(imageToken, probe(scoped, "changeCount").getString("exact:answer"))
            SpyClipboardManager.descriptionOverride = { null }
            assertFalse(probe(scoped, "has", JSONObject().put("type", "image/png")).getBoolean("exact:answer"))
            assertNotEquals(imageToken, probe(scoped, "changeCount").getString("exact:answer"))
            assertEquals(0, SpyClipboardManager.registrations)
        } finally {
            hostActivity.assignedDisplay = null
            virtualDisplayId?.let { ShadowDisplayManager.removeDisplay(it) }
            scoped.destroy {}
            hostWindow.destroy()
            Extensions.front = { activity }
        }
    }
}

package exact.alarms

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Looper
import android.provider.Settings
import dev.exact.canvas.ExtensionContext
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowAlarmManager

/** The system's alarm manager once the app holds its 500 alarms: every `setAlarmClock` is refused with [refusal]. */
@Implements(AlarmManager::class)
class Full : ShadowAlarmManager() {
    @Implementation
    override fun setAlarmClock(info: AlarmManager.AlarmClockInfo, operation: PendingIntent) {
        throw refusal()
    }

    companion object {
        /** AOSP's refusal. */
        val platform = { IllegalStateException("Maximum limit of concurrent alarms 500 reached for uid: u0a99") }
        var refusal: () -> RuntimeException = platform
    }
}

/**
 * A schedule the system refuses at its limit answers QuotaExceededError, as on Apple, and leaves the tag as it was: no
 * record for a new tag, and a replaced tag's paused countdown or ring untouched.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE, shadows = [Full::class])
class LimitTest {
    private val app get() = RuntimeEnvironment.getApplication()

    // One module, telling no session of changes: Robolectric has no native side, and a second context fails to load it,
    // so the sends below share one test.
    private val module by lazy { AlarmsModule(ExtensionContext(app, "alarms")).also { AlarmsModule.live = null } }

    @Before fun setUp() {
        ShadowAlarmManager.setCanScheduleExactAlarms(true)
        Settings.Global.putInt(app.contentResolver, Settings.Global.BOOT_COUNT, 1)
    }

    @After fun tearDown() {
        Full.refusal = Full.platform
        app.createDeviceProtectedStorageContext().getSharedPreferences("exact.alarms", Context.MODE_PRIVATE).edit().clear().commit()
    }

    private fun send(name: String, args: JSONObject): JSONObject? {
        var answer: JSONObject? = null
        val thrown = runCatching { module.later(name, args) { answer = it } }.exceptionOrNull()
        assertNull("$name threw: $thrown", thrown)
        return answer
    }

    private fun schedule(tag: String) = send("scheduleAlarm",
        JSONObject().put("tag", tag).put("title", "New").put("at", System.currentTimeMillis() + 3_600_000.0))

    @Test fun sendsAtTheLimitAnswerQuotaExceededAndLeaveTheTag() {
        aNewTagGetsNoRecord()
        aResumeStaysPaused()
        replacingAPausedCountdownKeepsIt()
        replacingARingingTagKeepsTheRing()
    }

    private fun aNewTagGetsNoRecord() {
        assertEquals("QuotaExceededError", schedule("pill")?.optString("error"))
        assertNull("no record that never rings", AlarmRecords.get(app, "pill")?.json())
    }

    private fun aResumeStaysPaused() {
        AlarmRecords.put(app, AlarmRecord("timer", "Timer", null, 60_000.0, null, 30_000.0, "paused"))
        assertEquals("QuotaExceededError", send("resumeAlarm", JSONObject().put("tag", "timer"))?.optString("error"))
        val r = AlarmRecords.get(app, "timer")
        assertEquals("the countdown stays paused: ${r?.json()}", "paused", r?.state)
        assertEquals(30_000.0, r?.remaining)
    }

    private fun replacingAPausedCountdownKeepsIt() {
        AlarmRecords.put(app, AlarmRecord("oven", "Oven", null, 60_000.0, null, 30_000.0, "paused", code = 7))
        assertEquals("QuotaExceededError", schedule("oven")?.optString("error"))
        val r = AlarmRecords.get(app, "oven")
        assertEquals("the paused countdown stays: ${r?.json()}", "paused", r?.state)
        assertEquals("Oven", r?.title)
        assertEquals(30_000.0, r?.remaining)
        assertEquals(7, r?.code)
    }

    private fun replacingARingingTagKeepsTheRing() {
        val r = AlarmRecord("tea", "Tea", System.currentTimeMillis().toDouble(), null, null, null, "alerting", code = 9)
        AlarmRecords.put(app, r)
        val service = Robolectric.buildService(AlarmService::class.java).create()
        try {
            service.get().onStartCommand(Intent(app, AlarmService::class.java).putExtra("tag", "tea"), 0, 1)
            assertEquals("QuotaExceededError", schedule("tea")?.optString("error"))
            shadowOf(Looper.getMainLooper()).idle()
            assertFalse("the ring goes on", shadowOf(service.get()).isStoppedBySelf)
            val kept = AlarmRecords.get(app, "tea")
            assertEquals("the ringing record stays: ${kept?.json()}", "alerting", kept?.state)
            assertEquals("Tea", kept?.title)
        } finally {
            service.destroy()
        }
    }

    @Test fun aSamsungRefusalAtTheLimitIsAQuotaToo() {
        Full.refusal = { SecurityException("!@Too many alarms (500) registered from uid 10099") }
        val r = AlarmRecord("pill", "Pill", System.currentTimeMillis() + 3_600_000.0, null, null, null, "scheduled")
        assertFalse("refused", AlarmRing.set(app, r))
        assertNull(AlarmRecords.get(app, "pill")?.json()?.toString(), AlarmRecords.get(app, "pill"))
    }

    @Test fun aSnoozeAtTheLimitIsAStop() {
        val r = AlarmRecord("tea", "Tea", System.currentTimeMillis().toDouble(), null, 60_000.0, null, "alerting")
        AlarmRecords.put(app, r)
        AlarmRing.snooze(app, "tea")
        assertNull(AlarmRecords.get(app, "tea")?.json()?.toString(), AlarmRecords.get(app, "tea"))
    }
}

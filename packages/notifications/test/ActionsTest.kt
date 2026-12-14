package exact.notifications

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Looper
import dev.exact.canvas.ActionReceiver
import dev.exact.canvas.Activations
import dev.exact.canvas.BackgroundActions
import dev.exact.canvas.ExtensionContext
import dev.exact.canvas.Extensions
import dev.exact.canvas.Native
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.util.ReflectionHelpers
import java.time.Duration

/** A notification's background action on Android: its button's broadcast, and the host running it where the app is. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], manifest = Config.NONE, shadows = [ActionsTest.Session::class])
class ActionsTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class Session {
        companion object {
            val topics = mutableListOf<String>()
            val activated = mutableListOf<Pair<String, String?>>()
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun changed(topic: String) { topics.add(topic) }
            @JvmStatic @Implementation fun activate(extension: String, event: String, args: String, action: String?) { activated.add(args to action) }
            @JvmStatic @Implementation fun journal(line: String) {}
        }
    }

    private val app: Context = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)
    private val snooze = JSONObject().put("action", "snooze").put("title", "Snooze").put("foreground", false)
        .put("destructive", false).put("authenticationRequired", false).put("placeholder", "Until when?")
    private val open = JSONObject().put("action", "open").put("title", "Open").put("foreground", true)
        .put("destructive", false).put("authenticationRequired", false).put("placeholder", JSONObject.NULL)

    @Before fun bind() {
        manager.createNotificationChannel(NotificationChannel("lab", "Lab", NotificationManager.IMPORTANCE_DEFAULT))
        Extensions.installForTests("notifications", NotificationsModule(ExtensionContext(app, "notifications")))
        Session.topics.clear()
        Session.activated.clear()
    }

    @After fun unbind() {
        Extensions.installForTests("notifications", null)
        manager.cancelAll()
    }

    private fun post(): Notification {
        val record = JSONObject().put("identifier", "kiln").put("tag", "kiln").put("channel", "lab").put("title", "Kiln at 1200°")
            .put("data", "/kiln").put("actions", JSONArray().put(snooze).put(open))
        NotificationsModule.post(app, record)
        return manager.activeNotifications.single { it.tag == "kiln" }.notification
    }

    /** The intent the button's `PendingIntent` sends, with what the person typed, as SystemUI fills it in. */
    private fun chose(action: Notification.Action, typed: String?): Intent {
        val intent = Intent(shadowOf(action.actionIntent).savedIntent)
        if (typed != null) {
            RemoteInput.addResultsToIntent(action.remoteInputs, intent, Bundle().apply { putCharSequence(ExtensionContext.REPLY, typed) })
        }
        return intent
    }

    private val ready = { _: Context, _: () -> Boolean, ready: (Boolean) -> Unit -> ready(true) }

    @Test fun aBackgroundActionIsABroadcastToTheHostsReceiverAndAForegroundOneStartsTheApp() {
        val (background, foreground) = post().actions.toList()
        assertTrue(shadowOf(background.actionIntent).isBroadcastIntent)
        assertEquals(ActionReceiver::class.java.name, shadowOf(background.actionIntent).savedIntent.component?.className)
        assertEquals("Until when?", background.remoteInputs.single().label)
        assertTrue(shadowOf(foreground.actionIntent).isActivityIntent)
        assertEquals("dev.exact.app.Notify", shadowOf(foreground.actionIntent).savedIntent.component?.className)
    }

    @Test fun aChosenBackgroundActionIsRaisedWithItsReplyAndHeldUntilItEnds() {
        val intent = chose(post().actions[0], "tomorrow")
        var outcome: String? = null
        BackgroundActions.run(app, intent, ready) { outcome = it }
        assertTrue("the notification closes at once", manager.activeNotifications.isEmpty())
        val raised = JSONObject(Session.topics.single().removePrefix("exact-action:"))
        assertEquals("notifications", raised.getString("extension"))
        assertEquals("notificationclick", raised.getString("event"))
        assertEquals("snooze", raised.getJSONObject("action").getString("action"))
        val event = raised.getJSONArray("args").getJSONObject(1)
        assertEquals("kiln", event.getString("tag"))
        assertEquals("/kiln", event.getString("data"))
        assertEquals("snooze", event.getString("action"))
        assertEquals("tomorrow", event.getString("reply"))
        assertNull("held until the runner says it ended", outcome)
        // The runner's end, as a told wake's `woke` reaches the module.
        val context = Extensions.contextForTests("notifications")!!
        context.ended.remove(raised.getString("id"))!!.invoke("completed")
        assertEquals("completed", outcome)
        // Past its budget nothing more happens.
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(30))
        assertEquals(1, Session.topics.size)
    }

    @Test fun anActionWhoseTimeRunsOutExpiresInTheRunnerAndLetsTheBroadcastGo() {
        val intent = chose(post().actions[0], null)
        var outcome: String? = null
        var late: ((Boolean) -> Unit)? = null
        var active: (() -> Boolean)? = null
        BackgroundActions.run(app, intent, { _, a, r -> active = a; late = r }) { outcome = it }
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(BackgroundActions.budget(intent) - 1))
        assertNull(outcome)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(1))
        assertEquals("expired", outcome)
        assertTrue(Session.topics.single().startsWith("exact-wake-expired:"))
        // A session that comes too late raises nothing.
        assertFalse(active!!())
        late!!(true)
        assertEquals(1, Session.topics.size)
    }

    @Test fun aForegroundActionReachesTheActivityWithItsNameAndClosesTheNotification() {
        val intent = chose(post().actions[1], null).setClassName(app, Activations.ALIAS)
        val wasReady = ReflectionHelpers.getStaticField<Boolean>(Activations::class.java, "ready")
        ReflectionHelpers.setStaticField(Activations::class.java, "ready", true)
        try {
            assertTrue(Activations.receive(app, intent))
        } finally {
            ReflectionHelpers.setStaticField(Activations::class.java, "ready", wasReady)
        }
        assertTrue(manager.activeNotifications.isEmpty())
        val (args, action) = Session.activated.single()
        assertEquals("open", JSONObject(action!!).getString("action"))
        val event = JSONArray(args).getJSONObject(1)
        assertEquals("open", event.getString("action"))
        assertTrue(event.isNull("reply"))
        assertTrue("the activity path raises no background action", Session.topics.isEmpty())
    }

    @Test fun anIntentThatDidNotComeFromTheAppsOwnButtonRaisesNothing() {
        val intent = chose(post().actions[0], "now").setClassName(app, "dev.exact.app.Notify")
        var outcome: String? = null
        BackgroundActions.run(app, intent, ready) { outcome = it }
        assertEquals("refused", outcome)
        assertTrue(Session.topics.isEmpty())
        // No session: the action ends `expired` rather than wait for its budget.
        BackgroundActions.run(app, chose(post().actions[0], "now"), { _, _, r -> r(false) }) { outcome = it }
        assertEquals("expired", outcome)
        assertTrue(Session.topics.isEmpty())
    }
}

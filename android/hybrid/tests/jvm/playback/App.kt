package android.app

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.session.MediaSession

abstract class Service : Context() {
    companion object { const val START_NOT_STICKY = 2 }
    private val manager = NotificationManager()
    init { services[NotificationManager::class.java] = manager }
    var stopped = false
    val notification get() = manager.notification
    val updates get() = manager.updates
    var promotions = 0
    fun startForeground(id: Int, value: Notification) {
        promotions++
        manager.notify(id, value)
    }
    /** The last start that the app asked for. */
    var requested = 0
    fun stopSelf(id: Int) { if (id >= requested) stopped = true }
    abstract fun onBind(intent: Intent?): Any?
    abstract fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int
    open fun onDestroy() {}
}

class NotificationChannel(id: String, label: String, importance: Int)
class NotificationManager {
    companion object { const val IMPORTANCE_LOW = 2 }
    lateinit var notification: Notification
    var updates = 0
    fun notify(id: Int, value: Notification) {
        updates++
        notification = value
    }
    fun createNotificationChannel(value: NotificationChannel) {}
}

class PendingIntent(val intent: Intent) {
    companion object {
        const val FLAG_IMMUTABLE = 1
        const val FLAG_UPDATE_CURRENT = 2
        fun getService(context: Context, request: Int, intent: Intent, flags: Int) = PendingIntent(intent)
    }
}

class Notification(val title: String?, val picture: Bitmap?, val action: Action) {
    class MediaStyle {
        fun setMediaSession(token: MediaSession.Token) = this
        fun setShowActionsInCompactView(index: Int) = this
    }
    class Action(val label: String, val press: PendingIntent) {
        class Builder(icon: Int, val label: String, val press: PendingIntent) {
            fun build() = Action(label, press)
        }
    }
    class Builder(context: Context, channel: String) {
        private var title: String? = null
        private var picture: Bitmap? = null
        private lateinit var action: Action
        fun setSmallIcon(icon: Int) = this
        fun setContentTitle(value: String?) = apply { title = value }
        fun setContentText(value: String?) = this
        fun setLargeIcon(value: Bitmap?) = apply { picture = value }
        fun setStyle(style: MediaStyle) = this
        fun setOnlyAlertOnce(value: Boolean) = this
        fun addAction(value: Action) = apply { action = value }
        fun build() = Notification(title, picture, action)
    }
}

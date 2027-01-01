package exact.android

import android.app.Activity
import android.app.Application
import android.hardware.display.DisplayManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Display

internal const val SCREEN_TURN = true

internal object ScreenTurnNative {
    /** The next resize of the session carries [turn]. */
    @JvmStatic external fun set(handle: Long, turn: Int)
}

// Added to `Display.getRotation` for a display that is naturally landscape.
private const val WIDE = 4
private const val LARGE_TEXT = 8

// Android gives a turned window its new size well within this time.
private const val SETTLE_MS = 1000L

internal data class WindowSample(
    val width: Float, val height: Float, val font: WindowFont, val top: Float, val right: Float,
    val bottom: Float, val left: Float, val keyboard: Float,
    val turn: Int = 0,
)

// The low bit carries the colour scheme on every launch path.
typealias WindowPreferences = Int
internal fun WindowSample.preferences(dark: Boolean): WindowPreferences = (turn shl 1) or if (dark) 1 else 0
internal fun WindowSample.sendTurn(handle: Long) = ScreenTurnNative.set(handle, turn)

@Suppress("DEPRECATION")
private fun Activity.screen(): Display? = windowManager.defaultDisplay

private fun isLandscape(turn: Int) = (turn % 2 == 1) != (turn >= WIDE)

internal open class TurnInsets : CornerInsets() {
    var watch: TurnWatch? = null

    fun readTurn(activity: Activity, width: Float, height: Float, last: WindowSample?): Int {
        val large = READ_LARGE_TEXT && activity.resources.configuration.fontScale >= 1.3f
        val rotation = if (READ_ROTATION) rotation(activity, width, height, last) else 0
        return rotation or if (large) LARGE_TEXT else 0
    }

    private fun rotation(activity: Activity, width: Float, height: Float, last: WindowSample?): Int {
        val previous = (last?.turn ?: 0) and LARGE_TEXT.inv()
        val screen = activity.screen() ?: return previous
        val mode = screen.mode
        val now = screen.rotation + if (mode.physicalWidth > mode.physicalHeight) WIDE else 0
        // Android can turn the display before layout gives the window its new size.
        if (last == null) return now
        val waits = width == last.width && height == last.height &&
            isLandscape(now) != isLandscape(previous)
        return if (watch?.waitForSize(now, waits) ?: waits) previous else now
    }
}

internal fun ExactWindowInsets.watchTurn(activity: Activity) {
    if (READ_ROTATION) activity.registerActivityLifecycleCallbacks(TurnWatch(this, activity))
}

// A half turn changes the display and sends no configuration change.
internal class TurnWatch(private val window: ExactWindowInsets, private val activity: Activity) :
    Application.ActivityLifecycleCallbacks, DisplayManager.DisplayListener, Runnable {
    private val displays = activity.getSystemService(DisplayManager::class.java)
    private val handler = Handler(Looper.getMainLooper())
    private var pending = -1
    private var settling = -1

    override fun onActivityStarted(activity: Activity) {
        window.watch = this
        displays.registerDisplayListener(this, handler)
        window.resample()
    }

    override fun onActivityStopped(activity: Activity) {
        displays.unregisterDisplayListener(this)
        window.watch = null
        handler.removeCallbacks(this)
        pending = -1
    }

    override fun onDisplayChanged(id: Int) {
        if (activity.screen()?.displayId == id) window.resample()
    }

    fun waitForSize(turn: Int, waits: Boolean): Boolean {
        val next = if (waits && turn != settling) turn else -1
        if (pending != next) {
            if (pending != -1) handler.removeCallbacks(this)
            pending = next
            if (pending != -1) handler.postDelayed(this, SETTLE_MS)
        }
        return pending != -1
    }

    /** A floating window can keep its size through a quarter turn. */
    override fun run() {
        settling = pending
        pending = -1
        window.resample()
        settling = -1
    }

    override fun onActivityDestroyed(activity: Activity) {
        activity.unregisterActivityLifecycleCallbacks(this)
    }

    override fun onDisplayAdded(id: Int) {}
    override fun onDisplayRemoved(id: Int) {}
    override fun onActivityCreated(activity: Activity, state: Bundle?) {}
    override fun onActivityResumed(activity: Activity) {}
    override fun onActivityPaused(activity: Activity) {}
    override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
}

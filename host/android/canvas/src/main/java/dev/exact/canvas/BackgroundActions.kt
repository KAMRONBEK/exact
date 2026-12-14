package dev.exact.canvas

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import java.util.UUID

/**
 * A notification's background action (LLP 1133.004 stage 2, an action with `foreground: false`): its button sends a
 * broadcast to [ActionReceiver], which is unexported, so only the app's own `PendingIntent` reaches it. The action runs
 * where it is, in the process's host or one [Headless] boots with no view, and the app is not brought forward. The
 * runner raises it only while the plan declares the record the post carried, as the person's act for that one action,
 * which owns its work (`exact-action:`, `runner/src/runner/wakes.rs`). The receiver holds its broadcast
 * ([BroadcastReceiver.goAsync]), which keeps the process, until the runner says the action ended or [budget] runs out;
 * then the action expires and the broadcast is let go. Main thread.
 */
internal object BackgroundActions {
    private val main = Handler(Looper.getMainLooper())

    /** How long a broadcast is held: under the time Android gives a receiver before it counts an ANR, 10 s for a
     * foreground broadcast and 60 s for a background one, and under the runner's 30 s for an action. */
    fun budget(intent: Intent): Long = if (intent.flags and Intent.FLAG_RECEIVER_FOREGROUND != 0) 8_000 else 25_000

    /** Run the action [intent] carries; [done] hears its outcome once: the runner's, `expired` when [budget] ran out
     * or no session could be had, `refused` for an intent that carried no action of the app's. */
    fun run(context: Context, intent: Intent, session: (Context, () -> Boolean, (Boolean) -> Unit) -> Unit = Headless::session,
            done: (String) -> Unit) {
        val app = context.applicationContext
        val chosen = Activations.chosen(app, intent, ActionReceiver::class.java.name) ?: return done("refused")
        val id = UUID.randomUUID().toString()
        val cold = !Exact.live
        var over = false
        fun finish(outcome: String) {
            if (over) return
            over = true
            main.removeCallbacksAndMessages(id)
            done(outcome)
        }
        main.postAtTime({
            if (over) return@postAtTime
            Extensions.expireAction(chosen.extension, id)
            finish("expired")
        }, id, SystemClock.uptimeMillis() + budget(intent))
        session(app, { !over }) { ok ->
            when {
                over -> {}
                !ok -> finish("expired")
                !Extensions.raiseAction(chosen, id, cold, ::finish) -> finish("refused")
            }
        }
    }
}

/** The broadcast of a notification's background action ([BackgroundActions]). */
class ActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val held = goAsync()
        val at = SystemClock.elapsedRealtime()
        BackgroundActions.run(context, intent) { outcome ->
            Log.i("exact", "notification action: $outcome after ${SystemClock.elapsedRealtime() - at} ms")
            held.finish()
        }
    }
}

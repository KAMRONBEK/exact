package android.app

import android.content.Context
import android.content.Intent

class Activity : Context() {
    val isDestroyed = false
    val isFinishing = false
    val started = mutableListOf<Pair<Intent, Int>>()
    val finished = mutableListOf<Int>()
    var refuse = false

    fun requestPermissions(names: Array<String>, code: Int): Unit = error("Unexpected permission")
    fun startActivityForResult(intent: Intent, code: Int) {
        check(!refuse)
        started.add(intent to code)
    }
    fun finishActivity(code: Int) { finished.add(code) }
}

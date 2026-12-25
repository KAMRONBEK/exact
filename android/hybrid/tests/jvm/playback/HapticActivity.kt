package exact.android

import android.content.Context

/** The base of `AudioActivity`, with callbacks that a test may call. */
open class HapticActivity : Context() {
    open fun onStart() {}
    open fun onStop() {}
    open fun onDestroy() {}
}

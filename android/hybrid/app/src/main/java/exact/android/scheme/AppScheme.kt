package exact.android

/**
 * The app calls `setScheme`, so the session decides what a window shows and hands it over with
 * the scene. A call in one window also wakes the others.
 */
internal const val APP_SCHEME = true

internal object SchemeNative {
    /** The scheme the app draws in (`0` light, `1` dark), or `-1` when it has not changed. */
    @JvmStatic external fun take(handle: Long): Int
}

internal fun takeScheme(handle: Long): Boolean? =
    SchemeNative.take(handle).takeIf { it >= 0 }?.let { it == 1 }

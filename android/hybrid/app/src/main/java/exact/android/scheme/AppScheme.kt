package exact.android

internal const val APP_SCHEME = true

internal object SchemeNative {
    /** The scheme the app draws in (`0` light, `1` dark), or `-1` when it has not changed. */
    @JvmStatic external fun take(handle: Long): Int
}

internal inline fun takeScheme(handle: Long, show: (dark: Boolean) -> Unit) {
    val scheme = SchemeNative.take(handle)
    if (scheme >= 0) show(scheme == 1)
}

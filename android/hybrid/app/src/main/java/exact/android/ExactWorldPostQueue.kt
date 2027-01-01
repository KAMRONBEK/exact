package exact.android

internal fun takeWorldPost(sessionHandle: Long): Array<String>? = try {
    Native.takeSurfaceMessage(sessionHandle)
} catch (_: UnsatisfiedLinkError) {
    null
}

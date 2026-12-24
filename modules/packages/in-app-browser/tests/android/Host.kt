package exact.android

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Unit>>
internal class OwnerGate {
    fun post(body: () -> Unit): Boolean = error("Unexpected JNI delivery")
}

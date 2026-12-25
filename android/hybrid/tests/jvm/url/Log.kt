package android.util

object Log {
    val lines = mutableListOf<String>()

    fun w(tag: String, message: String) {
        check(tag == "Exact")
        check("org.exact.settings" !in message && "example.com" !in message && "private" !in message)
        lines += message
    }
}

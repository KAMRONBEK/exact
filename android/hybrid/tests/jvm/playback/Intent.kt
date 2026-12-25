package android.content

class Intent(context: Context, type: Class<*>) {
    var action: String? = null
        private set
    private val extras = mutableMapOf<String, Any>()
    fun setAction(value: String) = apply { action = value }
    fun putExtra(key: String, value: Any) = apply { extras[key] = value }
    @Suppress("UNCHECKED_CAST")
    fun <T> getParcelableExtra(key: String): T? = extras[key] as T?
}

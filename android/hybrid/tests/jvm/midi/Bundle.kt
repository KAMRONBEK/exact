package android.os

class Bundle(private val key: String, private val value: String) {
    fun getString(key: String): String? = value.takeIf { key == this.key }
}

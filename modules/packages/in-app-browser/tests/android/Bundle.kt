package android.os

class Bundle {
    var session = false
    fun putBinder(name: String, value: Any?) {
        check(name == "android.support.customtabs.extra.SESSION" && value == null)
        session = true
    }
    fun getInt(name: String) = 0
    fun putInt(name: String, value: Int) {}
}

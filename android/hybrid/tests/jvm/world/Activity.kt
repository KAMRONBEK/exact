package android.app

class Activity(val name: String? = "game") {
    val assets get() = this
    fun open(path: String) = (name ?: throw java.io.FileNotFoundException(path)).byteInputStream()
}

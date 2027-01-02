package android.content

open class Context(open val cacheDir: java.io.File) {
    val applicationContext get() = this
}

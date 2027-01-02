package exact.local.image_cache

import exact.android.ExactModuleContext
import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption
import kotlin.concurrent.thread
import kotlin.coroutines.suspendCoroutine

/**
 * Removes the pictures that the app keeps on disk, and returns their size in bytes. A picture on
 * the screen stays there.
 */
suspend fun clearImageCache(context: ExactModuleContext): Double {
    val android = context.androidContext ?: return 0.0
    return suspendCoroutine { reply ->
        thread(name = "Clear image cache") {
            reply.resumeWith(runCatching { clear(android.cacheDir) })
        }
    }
}

/** Exact keeps each picture in a file of its own, in one folder for each account. */
private fun clear(caches: File): Double =
    File(caches, "exact-image-cache").walk()
        .onEnter { !Files.isSymbolicLink(it.toPath()) }
        .filter { it.extension == "exic" && Files.isRegularFile(it.toPath(), LinkOption.NOFOLLOW_LINKS) }
        .sumOf { file ->
            val size = file.length()
            if (file.delete()) size.toDouble() else 0.0
        }

package android.graphics

import android.content.res.AssetManager
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.LinkedBlockingQueue

class Size(val width: Int, val height: Int)
class Bitmap(val width: Int, val height: Int)

/** Every picture has 4000 by 2000 pixels. */
class ImageDecoder {
    class Source(val name: String)
    class ImageInfo(val size: Size)
    var allocator = 0
    private var size = Size(4000, 2000)
    fun setTargetSize(width: Int, height: Int) { size = Size(width, height) }

    companion object {
        const val ALLOCATOR_SOFTWARE = 1
        /** What was asked for. A decode waits until the test sends an answer. */
        val asked = LinkedBlockingQueue<String>()
        val answers = LinkedBlockingQueue<Boolean>()

        fun createSource(assets: AssetManager, name: String) = Source(name)
        fun createSource(file: File) = Source(file.name)
        fun createSource(bytes: ByteBuffer) = Source("bytes")
        fun decodeBitmap(source: Source, head: (ImageDecoder, ImageInfo, Source) -> Unit): Bitmap {
            asked.put(source.name)
            check(answers.take()) { "not a picture" }
            val decoder = ImageDecoder()
            head(decoder, ImageInfo(decoder.size), source)
            check(decoder.allocator == ALLOCATOR_SOFTWARE)
            return Bitmap(decoder.size.width, decoder.size.height)
        }
    }
}

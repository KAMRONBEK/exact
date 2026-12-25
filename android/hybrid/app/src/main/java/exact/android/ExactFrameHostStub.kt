package exact.android

import android.widget.FrameLayout
import java.nio.ByteBuffer

internal const val WEB_FRAMES = false
internal val SceneState.frames: ExactFrameHost? get() = null

@Suppress("UNUSED_PARAMETER")
internal class ExactFrameHost(
    root: FrameLayout, scene: SceneState, canvas: ExactCanvasView,
    report: (Long, Int, Int, Int, String) -> Unit,
) : (ByteBuffer) -> Unit {
    override fun invoke(buf: ByteBuffer) {}
    fun clear(hard: Boolean) {}
    fun pause(paused: Boolean) {}
    fun hasFrameIn(id: Int) = false
    fun visible(id: Int) = false
    fun sync() {}
}

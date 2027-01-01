package exact.android

import android.widget.FrameLayout
import dev.exact.shell.ExactWorldSurface
import dev.exact.shell.ModelDownloads
import java.net.MalformedURLException
import java.net.URL

internal const val WORLD_MODELS = true

private object WorldModelNative {
    @JvmStatic external fun take(session: Long): Array<String>?
    @JvmStatic external fun answer(session: Long, id: Long, shown: Boolean, error: String?)
}

internal open class ModelMount {
    private var downloads: ModelDownloads? = null

    fun controller(game: ExactWorldSurface): ModelDownloads =
        downloads ?: ModelDownloads(game).also { downloads = it }

    fun closeModels() {
        downloads?.close()
        downloads = null
    }
}

/** Take capabilities on the owner, look up views on main and return replies on the owner. */
internal fun drainModels(session: Long, root: FrameLayout?, find: (Int, Int) -> ModelDownloads?) {
    val activity = root?.context as? ExactActivity ?: return
    while (true) {
        val fields = WorldModelNative.take(session) ?: break
        val id = fields[0].toLong()
        val reply = ModelDownloads.Reply { shown, error ->
            activity.owner.execute {
                if (activity.sessionHandle == session) {
                    val failure = when (error) {
                        ModelDownloads.CLOSED -> "the canvas left the page"
                        ModelDownloads.NOT_READY -> "the game is not ready"
                        else -> error
                    }
                    WorldModelNative.answer(session, id, shown, failure)
                    activity.drainOwner()
                }
            }
        }
        if (fields.size < 4) {
            // The engine supplies the failure for a missing or expired target.
            reply.finish(false, null)
            continue
        }
        // The owner drains sends before it posts the scene that can reveal their canvas.
        val waiting = activity.ownerSettleWaiters
            ?: ArrayList<OwnerSettleWaiter>(2).also { activity.ownerSettleWaiters = it }
        waiting.add(OwnerSettleWaiter(activity.lastIssuedFlightSeq, followUpAllowed = false) {
            val controller = find(fields[1].toInt(), fields[2].toInt())
            if (controller == null) {
                reply.finish(false, "Show the game canvas before loading or clearing a model.")
                return@OwnerSettleWaiter
            }
            val url = try {
                fields.getOrNull(4)?.let { URL(it) }
            } catch (_: MalformedURLException) {
                reply.finish(false, "Supply an HTTPS model URL.")
                return@OwnerSettleWaiter
            }
            controller.send(fields[3], url, reply)
        })
    }
}

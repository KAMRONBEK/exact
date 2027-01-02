import exact.app.*
import exact.types.*

class Score {
    suspend fun points(args: points__options, out: EveryStream<Double>) {
        for (n in 0 until args.n.toInt()) {
            if (out.trySend(2.0 * n) != StreamTrySendResult.SENT) return
        }
        out.send(2.0 * args.n)
    }
}

val exactApp = exactExport(::Score, "points")

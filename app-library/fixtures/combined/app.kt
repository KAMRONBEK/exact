import exact.app.*
import exact.packages.Device

class Score {
    suspend fun badge(step: Double): String {
        val info = Device.getInfo()
        return "kotlin:${info.os}:${step.toInt()}"
    }
}

fun scale(value: Double): Double = value * 10.0

val exactApp = exactExport(::Score, "badge", direct = listOf("scale"))

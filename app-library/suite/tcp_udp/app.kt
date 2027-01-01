import exact.app.*

class NetApp {
    suspend fun netOp(op: String): String = when (op) {
        "tcp" -> runTcp()
        "udp" -> runUdp()
        "life" -> when (Life.state()) {
            LifeState.FOREGROUND -> "foreground"
            LifeState.BACKGROUND -> "background"
        }
        else -> throw ExactError.code("E_BAD_OP", op)
    }
}

val exactApp = exactExport(::NetApp, "netOp")

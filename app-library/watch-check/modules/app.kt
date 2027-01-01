import exact.app.*
import platform.WatchKit.WKApplication
import platform.WatchKit.WKInterfaceDevice

class Readout {
    suspend fun greeting(): String = Platform.mainThread { handles ->
        when {
            handles.application != WKApplication.sharedApplication() -> "Wrong Watch application"
            handles.device != WKInterfaceDevice.currentDevice() -> "Wrong Watch device"
            else -> "Pulse"
        }
    }
}

val exactApp = exactExport(::Readout, "greeting")

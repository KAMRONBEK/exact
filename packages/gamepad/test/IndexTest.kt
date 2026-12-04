package exact.gamepad

import android.os.Looper
import dev.exact.canvas.ExtensionContext
import dev.exact.canvas.PadDevice
import dev.exact.canvas.Pads
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.util.ReflectionHelpers

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE, shadows = [DisconnectTest.Host::class])
class IndexTest {
    /** A send's index names the pad in its slot and nothing else: 0.5 or -0.4 is not pad 0, as on macOS and the web. */
    @Test fun anIndexNamesOnlyItsOwnSlot() {
        val app = RuntimeEnvironment.getApplication()
        Pads.attach(app)
        val id = -1000
        val slots = ReflectionHelpers.getStaticField<IntArray>(Pads::class.java, "slots")
        val injected = ReflectionHelpers.getStaticField<HashMap<Int, PadDevice>>(Pads::class.java, "injected")
        injected[id] = PadDevice(id, "Test pad", 0x045E, 0x02EA, "test-0", true)
        slots[0] = id
        try {
            val module = GamepadModule(ExtensionContext(app, "gamepad"))
            fun reset(index: Any): JSONObject {
                var answer = JSONObject()
                module.later("resetEffects", JSONObject().put("index", index)) { answer = it }
                shadowOf(Looper.getMainLooper()).idle()
                return answer
            }
            assertEquals("complete", reset(0).optString("result"))
            assertEquals("complete", reset(-0.0).optString("result"))
            for (index in listOf(0.5, -0.4, 1e10, 1)) {
                assertEquals("index $index", "NotFoundError", reset(index).optString("error"))
            }
        } finally {
            slots[0] = -1
            injected.remove(id)
        }
    }
}

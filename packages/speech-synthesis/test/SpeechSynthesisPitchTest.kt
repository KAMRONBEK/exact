package exact.speechsynthesis

import android.os.Bundle
import android.os.Looper
import android.speech.tts.TextToSpeech
import dev.exact.canvas.AudioFocus
import dev.exact.canvas.ExtensionContext
import dev.exact.canvas.Native
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowTextToSpeech
import org.robolectric.util.ReflectionHelpers

/** Each utterance is spoken with its own rate and pitch: `TextToSpeech` keeps the last value it accepted, so one it
 * refuses (zero or below, or a pitch under 0.01) must not leave the previous utterance's in force. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], manifest = Config.NONE, shadows = [
    SpeechSynthesisPitchTest.Host::class,
    SpeechSynthesisPitchTest.ReadyTts::class,
])
class SpeechSynthesisPitchTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class Host {
        companion object {
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun underAgent(name: String) = false
            @JvmStatic @Implementation fun changed(topic: String) {}
            @JvmStatic @Implementation fun now(): Double = 0.0
        }
    }

    /** Ready at once; `setPitch` and `setSpeechRate` are the platform's own, which keep what they accept in `mParams`. */
    @Implements(TextToSpeech::class)
    class ReadyTts : ShadowTextToSpeech() {
        companion object {
            /** The pitch and rate (percent, as `TextToSpeech` keeps them) each utterance was spoken with. */
            val spoken = ArrayList<Pair<Int, Int>>()
            var engine: TextToSpeech? = null
        }

        @Implementation override fun __constructor__(
            context: android.content.Context,
            listener: TextToSpeech.OnInitListener?,
            engine: String?,
            packageName: String?,
            useFallback: Boolean,
        ) {
            super.__constructor__(context, listener, engine, packageName, useFallback)
            listener?.onInit(TextToSpeech.SUCCESS)
        }

        @Implementation override fun speak(text: CharSequence, queueMode: Int, params: Bundle?, utteranceId: String?): Int {
            val kept = ReflectionHelpers.getField<Bundle>(engine!!, "mParams")
            // `Engine.KEY_PARAM_PITCH` and `KEY_PARAM_RATE`, which the SDK hides.
            spoken += kept.getInt("pitch", 100) to kept.getInt("rate", 100)
            return TextToSpeech.SUCCESS
        }

        @Implementation override fun stop(): Int = TextToSpeech.SUCCESS
        @Implementation override fun shutdown() {}
    }

    private lateinit var module: SpeechSynthesisModule

    @Before fun setUp() {
        ReadyTts.spoken.clear()
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app.getSystemService(android.media.AudioManager::class.java))
            .setNextFocusRequestResponse(android.media.AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
        AudioFocus.application = app
        module = SpeechSynthesisModule(ExtensionContext(app, "speech-synthesis"))
    }

    @After fun tearDown() {
        module.destroy {}
        shadowOf(Looper.getMainLooper()).idle()
    }

    /** [args] spoken, then cancelled, so the next utterance is given to the engine at once. */
    private fun speakAndFinish(args: JSONObject) {
        module.later("speak", args) {}
        shadowOf(Looper.getMainLooper()).idle()
        module.later("cancelSpeech", JSONObject()) {}
        shadowOf(Looper.getMainLooper()).idle()
    }

    @Test fun aRefusedPitchOrRateDoesNotKeepThePreviousUtterances() {
        module.later("speechSynthesisState", JSONObject()) {}
        shadowOf(Looper.getMainLooper()).idle()
        ReadyTts.engine = ReflectionHelpers.getField(module, "tts")

        speakAndFinish(JSONObject().put("text", "high and fast").put("pitch", 2.0).put("rate", 2.0))
        speakAndFinish(JSONObject().put("text", "lowest").put("pitch", 0.0).put("rate", 0.0))

        assertEquals(200 to 200, ReadyTts.spoken[0])
        // Pitch 0 is the web's lowest and Apple's (clamped to 0.5); rate 0 is below the web's 0.1. Neither may be the
        // first utterance's 2.
        val (pitch, rate) = ReadyTts.spoken[1]
        assertEquals("pitch $pitch", true, pitch < 100)
        assertEquals("rate $rate", true, rate < 100)
    }
}

package android.content.pm

class PackageManager(private val midi: Boolean) {
    companion object {
        const val FEATURE_MIDI = "android.software.midi"
    }
    fun hasSystemFeature(name: String) = midi && name == FEATURE_MIDI
}

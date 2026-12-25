package android.content

import android.net.Uri

class ActivityNotFoundException(message: String) : RuntimeException(message)

class Intent(val action: String, val data: Uri = Uri("")) {
    private var type = ""
    private val extras = mutableMapOf<String, String>()

    fun setType(type: String) = apply { this.type = type }
    fun putExtra(name: String, value: String) = apply { extras[name] = value }

    companion object {
        const val ACTION_VIEW = "android.intent.action.VIEW"
        const val ACTION_SEND = "android.intent.action.SEND"
        const val ACTION_CHOOSER = "android.intent.action.CHOOSER"
        const val EXTRA_TEXT = "TEXT"
        const val EXTRA_SUBJECT = "SUBJECT"
        const val EXTRA_TITLE = "TITLE"

        fun createChooser(target: Intent, title: CharSequence?): Intent {
            check(title == null)
            return Intent(ACTION_CHOOSER, Uri("${target.action} ${target.type} ${target.extras}"))
        }
    }
}

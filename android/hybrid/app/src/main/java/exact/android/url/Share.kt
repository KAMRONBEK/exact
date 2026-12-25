package exact.android

import android.content.Intent
import android.util.Log

internal const val SHARE_COMMANDS = true

/** Opens the system share sheet for NUL, the title, NUL and the text. */
internal fun ExactActivity.share(entry: String) {
    val (title, text) = entry.substring(1).split('\u0000', limit = 2)
    if (text.isEmpty()) {
        Log.w("Exact", "Share refused. Pass text or a whole URL. Android cannot share pictures or files yet.")
        return
    }
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    if (title.isNotEmpty()) {
        // The first is an email's subject, the second the heading of the sheet.
        send.putExtra(Intent.EXTRA_SUBJECT, title).putExtra(Intent.EXTRA_TITLE, title)
    }
    try {
        startActivity(Intent.createChooser(send, null))
    } catch (_: RuntimeException) {
        Log.w("Exact", "Android refused the share sheet. Share less text.")
    }
}

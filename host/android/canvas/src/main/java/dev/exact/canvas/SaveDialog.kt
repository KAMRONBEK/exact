package dev.exact.canvas

import android.app.Activity
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.FileNotFoundException

/**
 * `saveFile`'s dialog (request kind 21, LLP 1069.010 D3): the Storage Access Framework's create-document picker
 * ([Intent.ACTION_CREATE_DOCUMENT]). The person names the document and where it goes; the provider creates it. The
 * reader opens it for writing and hands exact2 the writing end of a pipe (`fd:<descriptor>:<name>`); exact2 writes the
 * export into it off its own thread, as it writes into a path a desktop dialog chose, and a thread here copies the
 * pipe into the document. The document's own descriptor stays here and is closed only once the export has ended: a
 * provider learns of a finished write from that close (the media store measures the file then, a cloud provider
 * uploads it), and a descriptor handed off with `detachFd` tells it at once, before anything is written. Nothing is
 * staged in the app's storage, and the document's grant is the result's alone: no persistable permission is taken.
 *
 * `startIn` is not applied: [android.provider.DocumentsContract.EXTRA_INITIAL_URI] takes a document URI, and a
 * `saveFile` holds none. The picker opens where it last saved.
 */
internal object SaveDialog {
    /** The kind word exact2 writes before a save dialog's summary (`Request::FileDialog`). */
    const val SAVE = 2

    fun show(context: Context, suggestedName: String, answer: (String?) -> Unit) {
        val app = context.applicationContext
        val main = Handler(Looper.getMainLooper())
        Extensions.start(intent(suggestedName), failed = { reason ->
            answer(if (reason == "NotFoundError") "no app creates documents" else reason)
        }) { code, data ->
            val uri = data?.data
            if (code != Activity.RESULT_OK || uri == null) answer(null)
            else Thread({
                // A provider may reach the network to open its document: off the main thread.
                val opened = try { open(app.contentResolver, uri, suggestedName) } catch (e: Exception) {
                    e.message ?: e.javaClass.simpleName
                }
                main.post { answer(opened) }
            }, "exact-save-dialog").start()
        }
    }

    /** The picker, typed by the suggested name's extension so the provider names and files it as that type. */
    fun intent(suggestedName: String): Intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
        .addCategory(Intent.CATEGORY_OPENABLE)
        .setType(type(suggestedName))
        .putExtra(Intent.EXTRA_TITLE, suggestedName)

    fun type(name: String): String {
        val extension = name.substringAfterLast('.', "").lowercase(java.util.Locale.ROOT)
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
    }

    /**
     * The answer exact2 reads: the writing end of a pipe, detached for exact2 to own and close, and the name the
     * provider gave the document. What exact2 writes is copied into the document, which is closed when exact2 closes
     * its end; a document that fails to take it is closed with the error, so the provider keeps no half of it, and
     * the rest of the pipe is drained, so exact2's writes never meet a closed pipe.
     */
    fun open(resolver: ContentResolver, uri: Uri, suggestedName: String): String {
        val (file, name) = opened(resolver, uri, suggestedName)
        val (from, to) = try { ParcelFileDescriptor.createPipe() } catch (e: java.io.IOException) {
            file.closeWithError(e.message); throw e
        }
        Thread({ copy(from, file) }, "exact-save-copy").start()
        return "fd:${to.detachFd()}:$name"
    }

    fun copy(from: ParcelFileDescriptor, document: ParcelFileDescriptor) {
        ParcelFileDescriptor.AutoCloseInputStream(from).use { input ->
            try {
                // Not closed itself: the document's close is what tells the provider.
                java.io.FileOutputStream(document.fileDescriptor).let { input.copyTo(it); it.flush() }
                document.close()
            } catch (e: java.io.IOException) {
                android.util.Log.w("exact", "saveFile: the document did not take the export", e)
                runCatching { document.closeWithError(e.message) }
                val skip = ByteArray(8192)
                while (input.read(skip) >= 0) {}
            }
        }
    }

    /**
     * The created document opened for writing, and its name, which may differ from the suggestion (`notes (1).txt`
     * beside an existing `notes.txt`). `wt` truncates; a provider that does not take it is asked for `w`, which on a
     * document it has just created writes into an empty one.
     */
    fun opened(resolver: ContentResolver, uri: Uri, suggestedName: String): Pair<ParcelFileDescriptor, String> {
        val file = try { resolver.openFileDescriptor(uri, "wt") } catch (_: IllegalArgumentException) { null }
            ?: try { resolver.openFileDescriptor(uri, "w") } catch (_: IllegalArgumentException) { null }
            ?: throw FileNotFoundException("the provider did not open the document for writing")
        val name = try {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            }
        } catch (_: Exception) { null }
        return file to (name?.substringAfterLast('/')?.takeIf { it.isNotBlank() } ?: suggestedName)
    }
}

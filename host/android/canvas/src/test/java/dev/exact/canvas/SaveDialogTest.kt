package dev.exact.canvas

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.os.ParcelFileDescriptor
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import java.io.File
import java.lang.ref.WeakReference
import java.util.concurrent.TimeUnit

/** `saveFile`'s dialog (request kind 21): the create-document picker, and the descriptor exact2 is answered with. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], manifest = Config.NONE, shadows = [SaveDialogTest.Host::class])
class SaveDialogTest {
    @Implements(Native::class, isInAndroidSdk = false)
    class Host {
        companion object {
            val answers = ArrayList<String?>()
            @Volatile var answered = false
            @JvmStatic @Implementation fun __staticInitializer__() {}
            @JvmStatic @Implementation fun answer(id: Int, value: String?) {
                answers.add(value)
                answered = true
            }
        }
    }

    /** A provider holding one document, created empty, as a create-document picker leaves it. */
    class Documents : android.content.ContentProvider() {
        override fun onCreate() = true
        override fun getType(uri: Uri) = "text/plain"
        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
            modes += mode
            return ParcelFileDescriptor.open(document, ParcelFileDescriptor.parseMode(mode))
        }
        override fun query(uri: Uri, projection: Array<out String>?, selection: String?, args: Array<out String>?, sort: String?) =
            android.database.MatrixCursor(arrayOf(android.provider.OpenableColumns.DISPLAY_NAME)).apply { addRow(arrayOf("notes (1).txt")) }
        override fun insert(uri: Uri, values: android.content.ContentValues?) = null
        override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
        override fun update(uri: Uri, values: android.content.ContentValues?, selection: String?, args: Array<out String>?) = 0

        companion object {
            lateinit var document: File
            val modes = ArrayList<String>()
        }
    }

    private lateinit var activity: ExactActivity

    @Before fun begin() {
        Extensions.started()
        Host.answers.clear()
        Host.answered = false
        Documents.modes.clear()
        Documents.document = File.createTempFile("document", ".txt").apply { writeText("an older document's bytes") }
        Robolectric.setupContentProvider(Documents::class.java, "documents")
        activity = Robolectric.buildActivity(ExactActivity::class.java).get()
        Exact.reader = WeakReference(activity)
        Extensions.resumed()
    }

    @After fun leave() {
        Exact.reader = null
        Extensions.paused(); Extensions.stopped(false); Extensions.front = { Exact.reader?.get() }
        Documents.document.delete()
    }

    /** A string as a request carries it ([Requests.string]). */
    private fun string(text: String): IntArray {
        val bytes = text.toByteArray(Charsets.UTF_8)
        val words = IntArray((bytes.size + 3) / 4)
        bytes.forEachIndexed { i, b -> words[i / 4] = words[i / 4] or ((b.toInt() and 255) shl (8 * (i % 4))) }
        return intArrayOf(bytes.size) + words
    }

    /** The request code of the picker the last request started. */
    private var lastCode = 0

    /** The picker's result as the activity hears it, and what exact2 is answered once the reader has opened it. */
    private fun result(code: Int, data: Intent?): String? {
        Extensions.activityResult(lastCode, code, data)
        val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(10)
        while (!Host.answered && System.nanoTime() < until) {
            shadowOf(Looper.getMainLooper()).idle()
            if (!Host.answered) Thread.sleep(10)
        }
        assertTrue("the dialog was not answered", Host.answered)
        return Host.answers.single()
    }

    @Test fun aSaveAsksTheCreateDocumentPickerTypedByItsName() {
        val body = intArrayOf(SaveDialog.SAVE) + string("""{"id":"result","suggestedName":"Report.CSV"}""")
        Requests(activity).perform(intArrayOf(Requests.FILE_DIALOG, 7, body.size) + body)
        val intent = shadowOf(activity).nextStartedActivityForResult.intent
        assertEquals(Intent.ACTION_CREATE_DOCUMENT, intent.action)
        assertTrue(intent.hasCategory(Intent.CATEGORY_OPENABLE))
        assertEquals("text/comma-separated-values", intent.type)
        assertEquals("Report.CSV", intent.getStringExtra(Intent.EXTRA_TITLE))
        assertEquals("application/octet-stream", SaveDialog.type("notes"))
    }

    /** Robolectric's JVM cannot detach a descriptor (`FileDescriptor.getOwnerId$`), so [SaveDialog.open]'s last step,
     * `detachFd`, is the emulator's to show; what it detaches is checked here. */
    @Test fun theChosenDocumentIsOpenedTruncatedUnderTheProvidersName() {
        val (file, name) = SaveDialog.opened(activity.contentResolver, Uri.parse("content://documents/notes"), "notes.txt")
        assertEquals("the provider's name, not the suggestion", "notes (1).txt", name)
        assertEquals("truncated, never appended to", listOf("wt"), Documents.modes)
        ParcelFileDescriptor.AutoCloseOutputStream(file).use { it.write("saved".toByteArray()) }
        assertEquals("saved", Documents.document.readText())
    }

    @Test fun aDismissedPickerCancels() {
        val body = intArrayOf(SaveDialog.SAVE) + string("""{"id":"result","suggestedName":"notes.txt"}""")
        Requests(activity).perform(intArrayOf(Requests.FILE_DIALOG, 7, body.size) + body)
        lastCode = shadowOf(activity).nextStartedActivityForResult.requestCode
        assertNull(result(Activity.RESULT_CANCELED, null))
    }

    @Test fun aDocumentPickerIsNotCarriedYet() {
        val body = intArrayOf(0) + string("""{"id":"result","multiple":false}""")
        Requests(activity).perform(intArrayOf(Requests.FILE_DIALOG, 7, body.size) + body)
        assertNull(shadowOf(activity).nextStartedActivityForResult)
        assertEquals(listOf<String?>("the channel does not carry this picker yet"), Host.answers)
    }
}

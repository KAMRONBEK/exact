import android.os.Handler
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Log
import android.view.Choreographer
import java.io.DataInputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.Socket
import java.net.URL
import java.security.KeyStore
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.concurrent.thread
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

private fun report(task: String, start: Long, count: Int): String {
    val ms = (System.nanoTime() - start) / 1e6
    Log.i("ChatTiming", "PHONE platform $task ms=$ms count=$count")
    return "$task %.2f ms".format(ms)
}

private fun openTable(folder: String): String {
    val stamp = System.currentTimeMillis()
    val start = System.nanoTime()
    val data = File(folder, "table").readBytes()
    check(data.size == 100_000 * 64)
    report("open", start, 100_000)
    val lines = (99999 downTo 99950).joinToString("|") {
        String(data, it * 64, 64, Charsets.UTF_8).trimEnd()
    }
    val key = "cobalt-harbor".toByteArray()
    val begin = System.nanoTime()
    var hits = 0
    for (index in 7 until data.size step 64) {
        if (data[index] == key[0] && key.indices.all { data[index + it] == key[it] }) hits++
    }
    check(hits == 1)
    report("search", begin, hits)
    return "platform $stamp|$lines"
}

private fun secret(folder: String): String {
    val alias = "dev.exact.appcode.timing"
    val file = File(folder, "timing.enc")
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    try {
        val start = System.nanoTime()
        val gen = KeyGenerator.getInstance("AES", "AndroidKeyStore")
        gen.init(KeyGenParameterSpec.Builder(alias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, gen.generateKey())
        val data = "sample".toByteArray()
        file.writeBytes(cipher.iv + cipher.doFinal(data))
        val bytes = file.readBytes()
        val key = store.getKey(alias, null) as SecretKey
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, 12))
        check(cipher.doFinal(bytes, 12, bytes.size - 12).contentEquals(data))
        return report("secret", start, 1)
    } finally {
        file.delete()
        store.deleteEntry(alias)
    }
}

private fun receive(): String {
    val key = Base64.getEncoder().encodeToString(ByteArray(16).also { SecureRandom().nextBytes(it) })
    val start = System.nanoTime()
    Socket("127.0.0.1", 18443).use { socket ->
        socket.soTimeout = 60000
        val request = "GET /live HTTP/1.1\r\nHost: 127.0.0.1:18443\r\n" +
            "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n" +
            "Sec-WebSocket-Key: $key\r\n\r\n"
        socket.getOutputStream().write(request.toByteArray())
        val input = DataInputStream(socket.getInputStream().buffered())
        val head = StringBuilder()
        while (!head.endsWith("\r\n\r\n")) head.append(input.readUnsignedByte().toChar())
        check(head.startsWith("HTTP/1.1 101"))
        val magic = key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
        val digest = MessageDigest.getInstance("SHA-1").digest(magic.toByteArray())
        check(head.contains("Sec-WebSocket-Accept: " + Base64.getEncoder().encodeToString(digest)))
        val connected = System.nanoTime()
        val digits = ByteArray(5)
        repeat(10_000) {
            check(input.readUnsignedShort() == 0x8105)
            input.readFully(digits)
            check(String(digits, Charsets.US_ASCII).toInt() == it)
        }
        val ms = (System.nanoTime() - start) / 1e6
        val connect = (connected - start) / 1e6
        Log.i("ChatTiming", "PHONE platform socket ms=$ms count=10000 connect_ms=$connect")
        return "socket %.2f ms".format(ms)
    }
}

private fun sendFile(folder: String): String {
    val file = File(folder, "picture.rgba")
    val start = System.nanoTime()
    val http = URL("http://127.0.0.1:18443/picture").openConnection() as HttpURLConnection
    try {
        http.requestMethod = "PUT"
        http.doOutput = true
        http.setFixedLengthStreamingMode(file.length())
        http.outputStream.use { out -> file.inputStream().use { it.copyTo(out, 65536) } }
        check(http.responseCode == 200 && http.inputStream.use { String(it.readBytes()) } == "20000000")
        return report("picture", start, 20_000_000)
    } finally {
        http.disconnect()
    }
}

class TimingApp {
    suspend fun platformOpen(folder: String): String = openTable(folder)

    suspend fun frameTime(rows: String): String = suspendCoroutine { cont ->
        val (who, timestamp) = rows.substringBefore('|').split(" ")
        Handler(Looper.getMainLooper()).post {
            val frames = Choreographer.getInstance()
            frames.postFrameCallback {
                frames.postFrameCallback {
                    val ms = System.currentTimeMillis() - timestamp.toDouble()
                    Log.i("ChatTiming", "PHONE $who frame ms=$ms count=50")
                    cont.resume("Frame %.2f ms".format(ms))
                }
            }
        }
    }

    suspend fun platformWork(folder: String): String = suspendCoroutine { cont ->
        thread {
            val report = listOf({ secret(folder) }, { receive() }, { sendFile(folder) })
                .joinToString(" · ") { probe ->
                    runCatching(probe).getOrElse {
                        Log.e("ChatTiming", "PHONE platform ERROR $it")
                        "Error $it"
                    }
                }
            cont.resume(report)
        }
    }
}

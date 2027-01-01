package exact.android

import java.net.ConnectException
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.net.ssl.SSLException

private const val WS_RFC6455_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

internal sealed class WsHandshakeOutcome {
    class Opened(val protocol: String, val encodedHeaders: ByteArray) : WsHandshakeOutcome()
    class Failed(
        val errKind: Int,
        val httpStatus: Int,
        val message: String,
        val encodedHeaders: ByteArray?,
    ) : WsHandshakeOutcome()
}

internal fun interleaveHappyEyeballs(addrs: Array<InetAddress>): List<InetAddress> {
    val v6 = ArrayList<InetAddress>()
    val v4 = ArrayList<InetAddress>()
    for (a in addrs) {
        when (a) {
            is Inet6Address -> v6.add(a)
            is Inet4Address -> v4.add(a)
            else -> v4.add(a)
        }
    }
    val out = ArrayList<InetAddress>(addrs.size)
    var i6 = 0
    var i4 = 0
    while (i6 < v6.size || i4 < v4.size) {
        if (i6 < v6.size) out.add(v6[i6++])
        if (i4 < v4.size) out.add(v4[i4++])
    }
    return out
}

internal fun classifyWsError(t: Throwable): Int {
    var cur: Throwable? = t
    var depth = 0
    while (cur != null && depth < 6) {
        when (cur) {
            is SocketTimeoutException -> return NioLibrarySocketsPool.WS_ERR_TIMEOUT
            is UnknownHostException -> return NioLibrarySocketsPool.WS_ERR_NAME_NOT_FOUND
            is SSLException -> return NioLibrarySocketsPool.WS_ERR_TLS
            is ConnectException -> return NioLibrarySocketsPool.WS_ERR_NO_CONNECTION
        }
        cur = cur.cause
        depth += 1
    }
    val msg = t.message?.lowercase().orEmpty()
    return when {
        msg.contains("timed out") || msg.contains("timeout") -> NioLibrarySocketsPool.WS_ERR_TIMEOUT
        msg.contains("unknown host") || msg.contains("nodename") || msg.contains("dns") ->
            NioLibrarySocketsPool.WS_ERR_NAME_NOT_FOUND
        msg.contains("ssl") || msg.contains("tls") || msg.contains("cert") ->
            NioLibrarySocketsPool.WS_ERR_TLS
        msg.contains("refused") || msg.contains("unreachable") ->
            NioLibrarySocketsPool.WS_ERR_NO_CONNECTION
        else -> NioLibrarySocketsPool.WS_ERR_OTHER
    }
}

// A text frame crosses JNI as bytes. ASCII needs neither a decoder nor a String.
@Suppress("NOTHING_TO_INLINE")
internal inline fun validWsText(bytes: ByteArray, offset: Int = 0, size: Int = bytes.size): Boolean {
    for (i in offset until offset + size) {
        if (bytes[i] < 0) return validateUtf8Strict(bytes, offset, size) != null
    }
    return true
}

internal fun validateUtf8Strict(bytes: ByteArray, offset: Int = 0, len: Int = bytes.size): String? {
    return try {
        val dec = StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
        dec.decode(ByteBuffer.wrap(bytes, offset, len)).toString()
    } catch (_: CharacterCodingException) {
        null
    }
}

internal fun isValidWireCloseCode(code: Int): Boolean =
    (code in 1000..1003) || (code in 1007..1014) || (code in 3000..4999)

internal fun encodeWsClosePayload(code: Int, reason: String): ByteArray {
    if (code == 1005) return ByteArray(0)
    val reasonBytes = reason.toByteArray(StandardCharsets.UTF_8)
    val payload = ByteArray(2 + reasonBytes.size)
    payload[0] = ((code ushr 8) and 0xFF).toByte()
    payload[1] = (code and 0xFF).toByte()
    System.arraycopy(reasonBytes, 0, payload, 2, reasonBytes.size)
    return payload
}

internal fun decodeWsClosePayloadStrict(payload: ByteArray): Triple<Int, String, Boolean>? {
    if (payload.isEmpty()) return Triple(1005, "", true)
    if (payload.size == 1) return Triple(1002, "", false)
    val code = ((payload[0].toInt() and 0xFF) shl 8) or (payload[1].toInt() and 0xFF)
    val reason = validateUtf8Strict(payload, 2, payload.size - 2) ?: return null
    return Triple(code, reason, isValidWireCloseCode(code))
}

internal fun encodeWsClientFrame(rng: SecureRandom, opcode: Int, payload: ByteArray): ByteArray {
    val len = payload.size
    val hdrLen = when {
        len <= 125 -> 6
        len <= 65535 -> 8
        else -> 14
    }
    val out = ByteArray(hdrLen + len)
    out[0] = (0x80 or (opcode and 0x0F)).toByte()
    var pos = 2
    when {
        len <= 125 -> out[1] = (0x80 or len).toByte()
        len <= 65535 -> {
            out[1] = (0x80 or 126).toByte()
            out[2] = ((len ushr 8) and 0xFF).toByte()
            out[3] = (len and 0xFF).toByte()
            pos = 4
        }
        else -> {
            out[1] = (0x80 or 127).toByte()
            val l = len.toLong()
            for (i in 0 until 8) {
                out[2 + i] = ((l ushr ((7 - i) * 8)) and 0xFFL).toByte()
            }
            pos = 10
        }
    }
    val mask = ByteArray(4)
    rng.nextBytes(mask)
    System.arraycopy(mask, 0, out, pos, 4)
    pos += 4
    for (i in 0 until len) {
        out[pos + i] = (payload[i].toInt() xor mask[i and 3].toInt()).toByte()
    }
    return out
}

internal fun parseWsHandshakeResponse(
    head: String,
    clientKey: String,
    requestedProtocols: List<String>,
): WsHandshakeOutcome {
    val lines = head.split("\r\n")
    val statusParts = lines.firstOrNull()?.trim()?.split(Regex("\\s+")) ?: emptyList()
    val httpVersion = statusParts.getOrNull(0).orEmpty()
    val statusCode = statusParts.getOrNull(1)?.toIntOrNull()
    if (!httpVersion.startsWith("HTTP/1.") || statusCode == null) {
        return WsHandshakeOutcome.Failed(
            NioLibrarySocketsPool.WS_ERR_PROTOCOL,
            0,
            "malformed WebSocket handshake status line",
            null,
        )
    }
    var hasUpgrade = false
    var hasConn = false
    var gotAccept: String? = null
    var gotProto: String? = null
    var protoCount = 0
    var hasUnrequestedExt = false
    val respHeaders = ArrayList<Pair<String, String>>()
    for (i in 1 until lines.size) {
        val line = lines[i]
        val colon = line.indexOf(':')
        if (colon <= 0) continue
        val k = line.substring(0, colon).trim()
        val v = line.substring(colon + 1).trim()
        respHeaders.add(k to v)
        when {
            k.equals("upgrade", ignoreCase = true) &&
                v.split(',').any { it.trim().equals("websocket", ignoreCase = true) } ->
                hasUpgrade = true
            k.equals("connection", ignoreCase = true) &&
                v.split(',').any { it.trim().equals("upgrade", ignoreCase = true) } ->
                hasConn = true
            k.equals("sec-websocket-accept", ignoreCase = true) -> gotAccept = v
            k.equals("sec-websocket-protocol", ignoreCase = true) -> {
                protoCount += 1
                gotProto = v
            }
            k.equals("sec-websocket-extensions", ignoreCase = true) && v.isNotEmpty() ->
                hasUnrequestedExt = true
        }
    }
    val encodedHeaders = encodeWsHeaders(respHeaders)
    if (statusCode != 101) {
        return WsHandshakeOutcome.Failed(
            NioLibrarySocketsPool.WS_ERR_HTTP_STATUS,
            statusCode,
            "WebSocket handshake rejected with HTTP $statusCode",
            encodedHeaders,
        )
    }
    val sha1 = MessageDigest.getInstance("SHA-1")
        .digest((clientKey + WS_RFC6455_GUID).toByteArray(StandardCharsets.ISO_8859_1))
    val expectedAccept = Base64.getEncoder().encodeToString(sha1)
    if (!hasUpgrade || !hasConn || gotAccept != expectedAccept) {
        return WsHandshakeOutcome.Failed(
            NioLibrarySocketsPool.WS_ERR_PROTOCOL,
            0,
            "invalid WebSocket upgrade response",
            null,
        )
    }
    if (hasUnrequestedExt) {
        return WsHandshakeOutcome.Failed(
            NioLibrarySocketsPool.WS_ERR_PROTOCOL,
            0,
            "server selected unrequested WebSocket extension",
            null,
        )
    }
    if (protoCount > 1) {
        return WsHandshakeOutcome.Failed(
            NioLibrarySocketsPool.WS_ERR_PROTOCOL,
            0,
            "server sent duplicate Sec-WebSocket-Protocol headers",
            null,
        )
    }
    val selectedProto = gotProto.orEmpty()
    if (selectedProto.isNotEmpty() && !requestedProtocols.contains(selectedProto)) {
        return WsHandshakeOutcome.Failed(
            NioLibrarySocketsPool.WS_ERR_PROTOCOL,
            0,
            "server selected unrequested subprotocol `$selectedProto`",
            null,
        )
    }
    return WsHandshakeOutcome.Opened(selectedProto, encodedHeaders)
}

internal fun canParseCompleteWsFrame(buf: ByteArray, start: Int, end: Int): Boolean {
    val avail = end - start
    if (avail < 2) return false
    val len7 = buf[start + 1].toInt() and 0x7F
    val headerLen = when (len7) {
        in 0..125 -> 2
        126 -> 4
        else -> 10
    }
    if (avail < headerLen) return false
    val payloadLen = when (len7) {
        in 0..125 -> len7.toLong()
        126 -> (((buf[start + 2].toInt() and 0xFF) shl 8) or (buf[start + 3].toInt() and 0xFF)).toLong()
        else -> {
            var v = 0L
            for (i in 0 until 8) {
                v = (v shl 8) or (buf[start + 2 + i].toLong() and 0xFFL)
            }
            v
        }
    }
    return payloadLen >= 0L && avail.toLong() >= headerLen.toLong() + payloadLen
}

internal fun decodeWsSpec(buf: ByteBuffer): Triple<String, List<Pair<String, String>>, List<String>>? {
    val slice = buf.duplicate().order(ByteOrder.LITTLE_ENDIAN)
    fun readInt(): Int? = if (slice.remaining() >= 4) slice.int else null
    fun readStr(): String? {
        val len = readInt() ?: return null
        if (len < 0 || len > slice.remaining()) return null
        val b = ByteArray(len)
        slice.get(b)
        return String(b, StandardCharsets.UTF_8)
    }
    val url = readStr() ?: return null
    val hCount = readInt() ?: return null
    if (hCount < 0 || hCount > slice.remaining() / 8) return null
    val headers = ArrayList<Pair<String, String>>(hCount)
    for (i in 0 until hCount) {
        val k = readStr() ?: return null
        val v = readStr() ?: return null
        headers.add(k to v)
    }
    val pCount = readInt() ?: return null
    if (pCount < 0 || pCount > slice.remaining() / 4) return null
    val protocols = ArrayList<String>(pCount)
    for (i in 0 until pCount) {
        protocols.add(readStr() ?: return null)
    }
    return if (slice.remaining() == 0) Triple(url, headers, protocols) else null
}

internal fun encodeWsHeaders(headers: List<Pair<String, String>>): ByteArray {
    if (headers.isEmpty()) return ByteArray(0)
    val pairs = ArrayList<Pair<ByteArray, ByteArray>>(headers.size)
    var total = 4
    for ((k, v) in headers) {
        val kb = k.toByteArray(StandardCharsets.UTF_8)
        val vb = v.toByteArray(StandardCharsets.UTF_8)
        pairs.add(kb to vb)
        total += 8 + kb.size + vb.size
    }
    val out = ByteBuffer.allocate(total).order(ByteOrder.LITTLE_ENDIAN)
    out.putInt(pairs.size)
    for ((kb, vb) in pairs) {
        out.putInt(kb.size)
        out.put(kb)
        out.putInt(vb.size)
        out.put(vb)
    }
    return out.array()
}

private const val EV_MESSAGE = 2
private const val EV_MESSAGES = 6

// A read grant ends at the first nonempty drain. Counted grants survive a short read.
internal class WsInbox {
    private var credits = 0
    private var readPending = false
    private var first: ByteArray? = null
    private var firstKind = 0
    private var packed = ByteArray(0)
    private var used = 0

    val canRead get() = readPending || credits > 0

    fun grant(count: Int) {
        if (count == 0) readPending = true
        else credits = (credits.toLong() + count).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
    }

    // A complete run of short, final data frames already has lengths in the wire
    // buffer. Leave partial tails for the next read and mixed runs for the full decoder.
    fun shortRead(bytes: ByteArray, start: Int, end: Int, ctx: Long, id: Long, send: LibrarySocketsEvent): Int {
        if (!readPending) return start
        var at = start
        while (end - at >= 2) {
            val tag = bytes[at].toInt() and 255
            if (tag == 0x88) break
            if (tag != 0x81 && tag != 0x82) return start
            val size = bytes[at + 1].toInt()
            if (size !in 0..125) return start
            if (end - at < 2 + size) break
            if (tag == 0x81 && !validWsText(bytes, at + 2, size)) return start
            at += size + 2
        }
        if (at == start) return start
        send(ctx, id, EV_MESSAGES, 2L, 0, bytes.copyOfRange(start, at), null)
        readPending = false
        return at
    }

    fun add(kind: Int, bytes: ByteArray, offset: Int = 0, size: Int = bytes.size) {
        if (!readPending) credits--
        val previous = first
        if (previous == null) {
            firstKind = kind
            first = if (size == bytes.size) bytes else bytes.copyOfRange(offset, offset + size)
        } else {
            if (used == 0) pack(firstKind, previous, 0, previous.size)
            pack(kind, bytes, offset, size)
        }
    }

    private fun pack(kind: Int, bytes: ByteArray, offset: Int, size: Int) {
        val end = used + 5 + size
        if (end > packed.size) packed = packed.copyOf(maxOf(1024, end, packed.size * 2))
        packed[used] = kind.toByte()
        packed[used + 1] = size.toByte()
        packed[used + 2] = (size ushr 8).toByte()
        packed[used + 3] = (size ushr 16).toByte()
        packed[used + 4] = (size ushr 24).toByte()
        System.arraycopy(bytes, offset, packed, used + 5, size)
        used = end
    }

    fun flush(ctx: Long, id: Long, send: LibrarySocketsEvent) {
        val one = first ?: return
        if (used == 0) {
            send(ctx, id, EV_MESSAGE, firstKind.toLong(), 0, one, null)
        } else {
            send(ctx, id, EV_MESSAGES, if (readPending) 1L else 0L, 0, packed.copyOf(used), null)
            if (packed.size > 256 * 1024) packed = ByteArray(0)
            used = 0
        }
        first = null
        readPending = false
    }
}

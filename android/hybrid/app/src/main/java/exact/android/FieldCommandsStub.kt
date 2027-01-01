@file:Suppress("UNUSED_PARAMETER")
package exact.android

import java.nio.ByteBuffer

internal const val FIELD_COMMANDS = false

internal typealias FieldCommandHost = MarkdownHost
internal const val focusCommand = 0L
internal fun FieldCommandHost.applyFieldCommand(id: Int, blur: Boolean) {}
internal fun ExactFieldHost?.moveFocus(canvas: ExactCanvasView?, id: Int, blur: Boolean, choice: Boolean = false) {}
internal fun FieldCommandHost.selectRange(id: Int, anchor: Int, edge: Int) {}

internal fun ByteBuffer.blursField(surface: Int, top: Int, field: Int): Boolean = false

internal inline fun ByteBuffer.applyFieldCommands(
    reveal: (ByteBuffer, Boolean) -> Unit, select: (id: Int, anchor: Int, edge: Int) -> Unit, field: (id: Int, kind: Int) -> Unit,
    format: (id: Int, words: String) -> Unit,
    replace: (Int, String, Int, Int, Int) -> Unit,
) {}

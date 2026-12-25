@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.app.Activity
import java.nio.ByteBuffer

internal const val SELECT_MENUS = false
typealias SelectHost = ExactPickerHost

internal fun SceneState.clearSelects(hardReset: Boolean) {}
internal fun SceneState.removeSelect(id: Int) {}
internal fun SceneState.isSelect(id: Int) = false
internal fun SceneState.readSelect(node: SceneNode, buf: ByteBuffer): FieldHints? = null
internal fun SceneState.dismissMenu() {}
internal fun SceneState.reconcileMenu() {}
internal fun SceneState.showMenu(
    activity: Activity, id: Int, generation: Int, dark: Boolean, canvas: ExactCanvasView, commit: (String) -> Unit,
) = false

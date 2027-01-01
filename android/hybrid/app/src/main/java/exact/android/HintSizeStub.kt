package exact.android

internal const val HINT_SIZE = false
internal typealias HintLines = FieldLengthHints
@Suppress("UNUSED_PARAMETER")
internal var FieldHints.hintLineHeight: Float
    get() = 0f
    set(value) {}
@Suppress("UNUSED_PARAMETER")
internal var FieldHints.hintChoices: Boolean
    get() = false
    set(value) {}
internal inline val SceneNode.hintSize: Int get() = 0

@Suppress("UNUSED_PARAMETER")
internal fun ExactFieldHost.FieldBinding.syncHintSize(node: SceneNode, density: Float) {}

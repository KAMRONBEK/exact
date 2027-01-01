package exact.android

import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.util.TypedValue
import android.view.accessibility.AccessibilityEvent
import exact.android.ExactFieldHost.Companion.PLACEHOLDER_COLOURED_BIT
import exact.android.ExactFieldHost.Companion.resolveFieldBackground
import exact.android.ExactFieldHost.FieldBinding
import kotlin.math.roundToInt

// A prompt has no canvas. The uniform renderer lacks the default field surface and some animated and hover colours.
private val ExactFieldHost.editorsPaintBoxes get() = canvasView == null || UNIFORM && scene.uniform.draws

// An opaque stroke may have to hide text even when the canvas has already painted a translucent fill.
internal fun ExactFieldHost.editorFill(color: Int) = if (color ushr 24 == 255 || editorsPaintBoxes) color else 0

/** Whether every side has the top edge and the first corner, which the editor repeats all around. */
private fun ExactFieldHost.isBorderEven(node: SceneNode) =
    node.borderTop == node.borderRight && node.borderTop == node.borderBottom && node.borderTop == node.borderLeft &&
        node.borderColorTop == node.borderColorRight && node.borderColorTop == node.borderColorBottom &&
        node.borderColorTop == node.borderColorLeft && node.radiusTL == node.radiusTR &&
        node.radiusTL == node.radiusBR && node.radiusTL == node.radiusBL && (!BORDER_PATTERNS || scene.borderPattern(node) == 0)

/** Only opaque parts of an overlapping editor need to cover text drawn after the canvas. */
internal fun ExactFieldHost.showBoxes() {
    val all = editorsPaintBoxes
    val compare = !all && bindings.size > 1
    if (compare) for (binding in bindings.values) {
        val edit = binding.view
        val place = binding.bounds
        // The matrix includes mirroring and the predictive back preview.
        edit.drawnBounds.apply {
            set(0f, 0f, place.width.toFloat(), place.height.toFloat())
            edit.matrix.mapRect(this)
            offset(place.leftMargin.toFloat(), place.topMargin.toFloat())
        }
    }
    for (binding in bindings.values) {
        val edit = binding.view
        val covers = compare && edit.alpha == 1f && (binding.bgColor ushr 24 == 255 || binding.borderCovers) &&
            (edit.parent as? FieldScrollLayout)?.isOverAnother(edit) == true
        val background = edit.background ?: continue
        val alpha = if (all || covers) 255 else 0
        if (background.alpha == alpha) continue
        background.alpha = alpha
        if (edit.drawInPort) canvasView?.invalidate()
    }
}

internal fun ExactFieldHost.syncVisualStyle(
    binding: FieldBinding,
    node: SceneNode,
    axHidden: Boolean,
    windowDark: Boolean,
    density: Float,
) {
    val edit = binding.view
    if (HINT_SIZE) {
        if (node.fieldHints?.hintChoices != true) binding.syncHintSize(node, density)
    } else if (binding.hint != node.placeholder) {
        binding.hint = node.placeholder
        edit.hint = node.placeholder
    }
    binding.testId = node.testId
    val invalid = node.isAxInvalid
    val invalidChanged = binding.isInvalid != invalid
    if (invalidChanged) binding.isInvalid = invalid
    val nextExpanded = CanvasAccessibility.expandedStateOf(node)
    val expandedChanged = binding.expandedState != nextExpanded
    if (expandedChanged) binding.expandedState = nextExpanded
    val notifyExpanded = expandedChanged && Build.VERSION.SDK_INT >= 36
    if ((invalidChanged || notifyExpanded) && !axHidden &&
        axManager?.isEnabled == true && edit.isAttachedToWindow && isSurfaceExposed()
    ) {
        val event = CanvasAccessibility.newAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
        var types = 0
        if (invalidChanged) {
            types = types or if (Build.VERSION.SDK_INT >= 34) {
                AccessibilityEvent.CONTENT_CHANGE_TYPE_CONTENT_INVALID
            } else {
                AccessibilityEvent.CONTENT_CHANGE_TYPE_UNDEFINED
            }
        }
        if (notifyExpanded) {
            types = types or AccessibilityEvent.CONTENT_CHANGE_TYPE_EXPANDED
        }
        event.contentChangeTypes = types
        edit.sendAccessibilityEventUnchecked(event)
    }
    val desc = if (axHidden) "" else node.label
    if (binding.contentDesc != desc) {
        binding.contentDesc = desc
        edit.contentDescription = desc.ifEmpty { null }
    }
    if (DESCRIPTIONS && !axHidden) node.tellDescription(edit)
    val fSize = node.fieldFontSize
    if (binding.fontSize != fSize) {
        binding.fontSize = fSize
        edit.setTextSize(TypedValue.COMPLEX_UNIT_DIP, fSize)
    }
    val spacing = node.letterSpacing / fSize
    if (edit.letterSpacing != spacing) {
        edit.letterSpacing = spacing
        edit.fontFeatureSettings = letterFeatures(tabularNums = false, spacing != 0f)
    }
    binding.typefaceKey = node.syncFieldTypeface(binding.typefaceKey) { family, weight, italic ->
        if (fonts != null) edit.typeface = fonts.resolveTypeface(family, weight, italic, opticalSize(family, fSize))
    }
    if (TEXT_LANGUAGE) edit.speak(node.language)
    val field = node.fieldHints
    val darkMode = if (FIELD_SCHEME && field != null) field.traits and DARK_FIELD_BIT != 0 else windowDark
    if (FIELD_SCHEME && edit.isFocused) binding.syncSelection(edit, field, fieldTheme)
    val tColor = if (node.hasTextColor) node.textColor else if (darkMode) 0xFFF8FAFC.toInt() else 0xFF0F172A.toInt()
    if (!binding.textColorSet || binding.textColor != tColor) {
        binding.textColorSet = true
        binding.textColor = tColor
        edit.setTextColor(tColor)
    }
    if (CARET_COLOR) binding.syncCaret(edit, field)
    val hColor = if (field != null && ((field.traits and PLACEHOLDER_COLOURED_BIT) != 0 || field.placeholderColor != 0)) {
        field.placeholderColor
    } else if (darkMode) {
        0xFF94A3B8.toInt()
    } else {
        0xFF64748B.toInt()
    }
    if (!binding.hintColorSet || binding.hintColor != hColor) {
        binding.hintColorSet = true
        binding.hintColor = hColor
        edit.setHintTextColor(hColor)
    }
    // A transparent frame is a colour in its own right. The resting field already has its surface.
    val bg = if (KEYFRAMES && node.hasKeyframes) node.bgColor else resolveFieldBackground(node, darkMode)
    val rad = node.radiusTL * density
    val bPx = if (node.borderTop > 0f && node.borderColorTop != 0) {
        (node.borderTop * density).roundToInt().coerceAtLeast(1)
    } else {
        0
    }
    val bColor = if (bPx > 0) node.borderColorTop else 0
    // `showBoxes` can run when the node no longer has the colours of a hover look.
    binding.borderCovers = bColor ushr 24 == 255 && isBorderEven(node)
    if (!binding.bgColorSet || binding.bgColor != bg || binding.radiusPx != rad || binding.borderPx != bPx || binding.borderColor != bColor) {
        binding.bgColorSet = true
        binding.bgColor = bg
        binding.radiusPx = rad
        binding.borderPx = bPx
        binding.borderColor = bColor
        edit.background = GradientDrawable().apply {
            setColor(editorFill(bg))
            cornerRadius = rad
            if (bPx > 0) setStroke(bPx, bColor)
        }
    }
}

internal fun ExactFieldHost.syncFieldInsets(binding: FieldBinding, node: SceneNode, density: Float) {
    val edit = binding.view
    val field = node.fieldHints
    val room = if (LINE_ROOM && binding.isMultiline) roomPx(lineRoom(node.lineHeight), density) else 0
    val above = if (binding.isMultiline) syncFontLines(node, edit, density, room) else 0
    if (SINGLE_LINE_INPUTS && !binding.isMultiline) edit.syncOutline(binding)
    val left = ((field?.left ?: 0f) * density).roundToInt()
    val top = ((field?.top ?: 0f) * density).roundToInt()
    // Round each pair once so two half-pixel edges cannot take a pixel from the text.
    val right = if (field == null) 0 else ((field.left + field.right) * density).roundToInt() - left
    // The room above the first line comes out of the bottom inset, as far as there is one.
    val inset = if (field == null) 0 else ((field.top + field.bottom) * density).roundToInt() - top
    val bottom = (inset - above).coerceAtLeast(0)
    if (edit.paddingLeft != left || edit.paddingTop != top + above ||
        edit.paddingRight != right || edit.paddingBottom != bottom
    ) {
        edit.setPadding(left, top + above, right, bottom)
    }
    if (!edit.isLayoutRequested || (SINGLE_LINE_INPUTS && !binding.isMultiline)) return
    // Two pitches count the room after the last line, which an editor does not draw.
    val inner = if (!node.growsWithContent && (room > 0 || lineOf(node.lineHeight) > 0f)) {
        edit.lineSpacingExtra.roundToInt() - edit.paddingTop - edit.paddingBottom
    } else {
        room - top - inset
    }
    val limit = textareaLineLimit(edit, binding.bounds.height + inner)
    if (edit.maxLines != limit) edit.maxLines = limit
}

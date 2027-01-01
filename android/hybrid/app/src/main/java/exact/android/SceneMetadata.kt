package exact.android

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.RenderNode
import android.os.Build
import android.text.StaticLayout
import android.view.accessibility.AccessibilityNodeInfo
import java.nio.ByteBuffer

const val VECTOR_TAIL_MAGIC = 0x45585643
const val ENTRIES_TAIL_MAGIC = 0x454E5452

class ReorderSlotMeta(
    val rowNode: Int,
    val logicalIndex: Int,
    val key: String,
)

class ReorderListMeta(
    val node: Int,
    val listId: String,
    val group: String,
    val totalCount: Int,
    val slots: ArrayList<ReorderSlotMeta> = ArrayList(16),
) {
    var tiles = false
}

class ReorderHandleMeta(
    val handleNode: Int,
    val rowNode: Int,
    val listNode: Int,
    val disabled: Boolean,
)

data class SceneEntry(
    val visit: Long,
    val nodeId: Int,
    val outlet: Int,
    val colX: Float,
    val colW: Float,
    val order: Int,
    val modalGroup: Int,
    val column: Int,
    val presentation: Int,
    val selected: Boolean,
    val backGuarded: Boolean,
    val isPlaceholder: Boolean,
    val isBackTop: Boolean = false,
    val isBackIncoming: Boolean = false,
) : PageParts() {
    /** The node on the page beneath that this page grows out of. */
    var sourceNode = 0
}

const val FIT_FILL = 0
const val FIT_CONTAIN = 1
const val FIT_COVER = 2
const val FIT_NONE = 3
const val FIT_SCALE_DOWN = 4
internal const val FIT_MASK = 7

/** The mount can receive input before it becomes scrollable. */
internal class InputToken {
    var scroll: ScrollMotion? = null
}

/** Distance moved by local input, in layout units, excluding changes to row placement. */
internal class ScrollMotion {
    var x = 0.0
    var y = 0.0
}

class SceneNode(var id: Int) : ZoomNode() {
    var generation: Int = 0
    var kind: Int = KIND_BOX
    var role: Int = 0
    var flags: Int = 0
    var parentId: Int = 0
    var x: Float = 0f
    var y: Float = 0f
    internal var layoutSample: DoubleArray? = null
    var width: Float = 0f
    var height: Float = 0f

    var bgColor: Int = 0
    var borderTop: Float = 0f
    var borderRight: Float = 0f
    var borderBottom: Float = 0f
    var borderLeft: Float = 0f
    var borderColorTop: Int = 0
    var borderColorRight: Int = 0
    var borderColorBottom: Int = 0
    var borderColorLeft: Int = 0
    var radiusTL: Float = 0f
    var radiusTR: Float = 0f
    var radiusBR: Float = 0f
    var radiusBL: Float = 0f

    /** The vertical radii in the same order, if a corner is not a circle. */
    var radiiY: FloatArray? = null

    /** Fills [to] with x and y of each corner, clockwise from the top left. */
    internal fun radii(to: FloatArray, unit: Float = 1f): FloatArray {
        // Android squares every corner when one radius is infinite.
        fun corner(index: Int, radius: Float) {
            to[2 * index] = minOf(radius * unit, Float.MAX_VALUE)
            to[2 * index + 1] = minOf((radiiY?.get(index) ?: radius) * unit, Float.MAX_VALUE)
        }
        corner(0, radiusTL)
        corner(1, radiusTR)
        corner(2, radiusBR)
        corner(3, radiusBL)
        return to
    }

    var textColor: Int = 0
    val hasTextColor: Boolean get() = (textFlags and 16) != 0
    var fontSize: Float = 0f
    var fontWeight: Int = 400
    var fontFamily: Int = 0
    var textFlags: Int = 0
    var maxLines: Int = 0
    val isPointerNone: Boolean get() = (textFlags and 32) != 0
    val italic: Boolean get() = (textFlags and 2) != 0
    val singleLine: Boolean get() = (textFlags and 64) != 0
    val ellipsize: Boolean get() = (textFlags and 128) != 0
    val cutsMiddle: Boolean get() = (textFlags and 256) != 0

    fun layoutText(source: String): String =
        if (maxLines == 1) source.replace('\n', ' ').replace('\r', ' ') else source

    var lineHeight: Float = 0f
    var letterSpacing: Float = 0f
    var textAlign: Int = 0
    val tabularNums: Boolean get() = (textFlags and 1) != 0
    var opacity: Float = 1f
    var objectFit: Int = FIT_FILL

    var clipEnabled: Boolean = false
    var clipX: Float = 0f
    var clipY: Float = 0f
    var clipW: Float = 0f
    var clipH: Float = 0f

    var contentWidth: Float = 0f
    var contentHeight: Float = 0f
    @JvmField internal var scrollFlags: Byte = 0
    val reportsScrollX: Boolean get() = scrollFlags.toInt() and 2 != 0
    // The bit asks a field for focus and a scroller for `scrollend`.
    val reportsScrollEnd: Boolean get() = scrollFlags.toInt() and 16 != 0 && isScrollable
    val reportOffset: Float get() = if (reportsScrollX) scrollX else scrollY
    var quietLo: Float = Float.POSITIVE_INFINITY
    var quietHi: Float = Float.NEGATIVE_INFINITY
    var inert: Boolean = false
    var axValue: Int = 0
    internal var lastApplyStamp: Long = 0
    internal var posnSeenStamp: Long = 0

    var children: IntArray = EMPTY_INTS
    var text: String = ""
    var label: String = ""
    var testId: String = ""
    var imageUrl: String = ""
    var placeholder: String = ""
    internal var fieldHints: FieldHints? = null
    internal var mountedAt = 0L
    internal var inputToken: InputToken? = null
    internal fun inputIdentity(): InputToken = inputToken ?: InputToken().also { inputToken = it }
    internal var motion: CanvasMotion? = null
    var gestureSpec: String = ""
    var gestureStyleMask: Int = 0
    var gestureAuthoredTx: Float = 0f
    var gestureAuthoredTy: Float = 0f
    var gestureAuthoredScale: Float = 1f
    var gestureAuthoredRot: Float = 0f
    var gestureAuthoredHeight: Float = 0f
    var isReorderHandle: Boolean = false
    var reorderHandleDisabled: Boolean = false
    var reorderRowNode: Int = 0
    var reorderListNode: Int = 0

    // Platform-owned scroll state for scrollable containers.
    var scrollX: Float = 0f
    var leftward = false
    var travelX = 0f
    /** How far the offset moved with the content since the scroller of the view started. */
    var glideX = 0f
    var scrollY: Float = 0f

    // Cached HWUI display list for list rows and static panels.
    var renderNode: RenderNode? = null
    var renderDirty: Boolean = true

    // Cached StaticLayout & single-line fast-path metrics for text nodes.
    var cachedLayout: StaticLayout? = null
    var cachedLayoutWidthPx: Int = -1
    var singleLineState: Int = 0 // 0=unknown, 1=single-line drawText, 2=needs StaticLayout, 3=one line in a StaticLayout
    var singleLineWidthPx: Float = 0f

    // Cached BitmapShader for rounded image nodes.
    var cachedShader: BitmapShader? = null
    var cachedShaderBmp: Bitmap? = null
    var cachedShaderW: Float = -1f
    var cachedShaderH: Float = -1f
    var cachedShaderFit: Int = -1

    /** Lets go of what holds the pixels of the pictures that the host has drawn. */
    internal fun forgetPictures() {
        renderNode = null
        cachedShader = null
        cachedShaderBmp = null
    }

    val isScrollable: Boolean get() = (flags and FLAG_SCROLLS) != 0
    val isPressable: Boolean get() = (flags and FLAG_PRESSABLE) != 0
    val isEditable: Boolean get() = (flags and FLAG_EDITABLE) != 0 || kind == KIND_FIELD
    val isDisabled: Boolean get() = (flags and FLAG_DISABLED) != 0
    val isFieldReadonly: Boolean get() = (flags and FLAG_FIELD_READONLY) != 0
    val isReadonlyField: Boolean get() = isFieldReadonly
    val hasFieldPolicy: Boolean get() = (flags and FLAG_FIELD_POLICY) != 0
    val listensFieldFocus: Boolean get() = (flags and FLAG_FIELD_FOCUS) != 0
    val listensFieldBlur: Boolean get() = (flags and FLAG_FIELD_BLUR) != 0
    val acceptsSubmit: Boolean get() = (flags and FLAG_FIELD_SUBMIT) != 0
    val isFieldBare: Boolean get() = (flags and FLAG_FIELD_BARE) != 0
    val isFieldMultiline: Boolean get() = (flags and FLAG_FIELD_MULTILINE) != 0
    val isAxSelected: Boolean get() = (flags and FLAG_AX_SELECTED) != 0
    val isAxChecked: Boolean get() = (flags and FLAG_AX_CHECKED) != 0
    val isAxPressed: Boolean get() = (flags and FLAG_AX_PRESSED) != 0
    val isAxExpanded: Boolean get() = (flags and FLAG_AX_EXPANDED) != 0
    val isAxHidden: Boolean get() = (flags and FLAG_AX_HIDDEN) != 0
    val isCovered: Boolean get() = (flags and FLAG_COVERED) != 0
    val isDialogRoot: Boolean get() = (flags and FLAG_DIALOG_ROOT) != 0
    val isAxLiveOff: Boolean get() = (flags and FLAG_AX_LIVE_OFF) == FLAG_AX_LIVE_OFF
    val isAxLivePolite: Boolean get() = (flags and FLAG_AX_LIVE_OFF) == FLAG_AX_LIVE_POLITE
    val isAxLiveAssertive: Boolean get() = (flags and FLAG_AX_LIVE_OFF) == FLAG_AX_LIVE_ASSERTIVE
    val isAxLive: Boolean get() = LiveRegionTracker.liveRegionModeOf(this) != 0
    val isAxInvalid: Boolean get() = (flags and FLAG_AX_INVALID) != 0
    val isAxValued: Boolean get() = (flags and FLAG_AX_VALUED) != 0
    val isAxCollapsed: Boolean get() = (flags and FLAG_AX_COLLAPSED) != 0 && !isAxExpanded
    // Under `display: none` a scroller has no box, and no clamp may move it.
    private val boxless: Boolean get() = width == 0f && height == 0f
    val maxScrollX: Float get() = if (boxless) travelX else (extentX - width).coerceAtLeast(0f)
    val maxScrollY: Float get() = if (boxless) scrollY else (extentY - height).coerceAtLeast(0f)
    val canScrollX: Boolean get() = isScrollable && maxScrollX > 0.5f
    val canScrollY: Boolean get() = isScrollable && maxScrollY > 0.5f

    fun resetScroll() {
        scrollX = 0f; scrollY = 0f
        leftward = false; travelX = 0f; glideX = 0f
    }

    fun reset(newId: Int) {
        inputToken = null
        if (NATIVE_CONTROLS) nativeControl = false
        if (CONTEXT_MENUS) clearContext()
        if (POINTER_EVENTS) clearPointer()
        if (ACCESS_SETS) forgetAccessSet()
        if (INTEREST) forgetInterest()
        if (DESCRIPTIONS) forgetDescription()
        layoutSample = null
        id = newId
        generation = 0; kind = KIND_BOX; role = 0; flags = 0; parentId = 0
        x = 0f; y = 0f; width = 0f; height = 0f
        if (MATERIAL_BACKDROPS) resetBackdrop(0L)
        bgColor = 0; borderTop = 0f; borderRight = 0f; borderBottom = 0f; borderLeft = 0f
        borderColorTop = 0; borderColorRight = 0; borderColorBottom = 0; borderColorLeft = 0
        radiusTL = 0f; radiusTR = 0f; radiusBR = 0f; radiusBL = 0f; radiiY = null
        letterSpacing = 0f
        if (TEXT_LANGUAGE) language = ""
        textColor = 0; fontSize = 0f; fontWeight = 400; fontFamily = 0; textFlags = 0; maxLines = 0; lineHeight = 0f
        textAlign = 0; opacity = 1f; objectFit = FIT_FILL
        clipEnabled = false; clipX = 0f; clipY = 0f; clipW = 0f; clipH = 0f
        if (SCROLL_CLIP) resetScrollClip()
        contentWidth = 0f; contentHeight = 0f
        scrollFlags = 0
        quietLo = Float.POSITIVE_INFINITY; quietHi = Float.NEGATIVE_INFINITY
        inert = false; axValue = 0; lastApplyStamp = 0; posnSeenStamp = 0; children = if (PAINT_ORDER) resetOrder() else EMPTY_INTS
        text = ""; label = ""; testId = ""; imageUrl = ""; placeholder = ""
        fieldHints = null
        motion = null
        gestureSpec = ""
        gestureStyleMask = 0; gestureAuthoredTx = 0f; gestureAuthoredTy = 0f
        gestureAuthoredScale = 1f; gestureAuthoredRot = 0f; gestureAuthoredHeight = 0f
        isReorderHandle = false; reorderHandleDisabled = false; reorderRowNode = 0; reorderListNode = 0
        resetScroll(); renderDirty = true
        cachedLayout = null; cachedLayoutWidthPx = -1; singleLineState = 0; singleLineWidthPx = 0f
        cachedShader = null; cachedShaderBmp = null; cachedShaderW = -1f; cachedShaderH = -1f; cachedShaderFit = -1
    }

    companion object {
        val EMPTY_INTS = IntArray(0)
    }
}

internal fun SceneNode.readTextStyle(buf: ByteBuffer) {
    textColor = buf.int
    fontSize = buf.float
    fontWeight = buf.short.toInt() and 0xFFFF
    lineHeight = buf.float
    val alignment = buf.get().toInt()
    textAlign = alignment and 0x3F
    textFlags = (buf.get().toInt() and 0xFF) or ((alignment and 0x40) shl 2)
    opacity = buf.float
    objectFit = buf.get().toInt() and 0xFF
    fontFamily = buf.short.toInt() and 0xFFFF
    maxLines = when {
        singleLine -> 1
        ellipsize -> buf.int.also { require(it > 0) }
        else -> 0
    }
    letterSpacing = if (alignment and 0x80 != 0) buf.float else 0f
}

internal fun accessibilityClassNameOf(node: SceneNode): String = when (node.role) {
    ROLE_BUTTON, ROLE_MENUITEM -> "android.widget.Button"
    ROLE_TEXTBOX, ROLE_SEARCHBOX -> "android.widget.EditText"
    ROLE_CHECKBOX, ROLE_MENUITEM_CHECKBOX -> "android.widget.CheckBox"
    ROLE_SWITCH -> "android.widget.Switch"
    ROLE_RADIO, ROLE_MENUITEM_RADIO -> "android.widget.RadioButton"
    ROLE_SLIDER -> "android.widget.SeekBar"
    ROLE_PROGRESSBAR -> "android.widget.ProgressBar"
    ROLE_COMBOBOX, ROLE_SPINBUTTON -> if (SPINBUTTONS && node.hearsArrows) "android.widget.SeekBar" else "android.widget.Spinner"
    ROLE_TAB -> "android.widget.TabWidget"
    ROLE_LIST, ROLE_LISTBOX, ROLE_MENU -> "android.widget.ListView"
    ROLE_IMAGE -> "android.widget.ImageView"
    ROLE_HEADING, ROLE_LINK, ROLE_TEXT -> "android.widget.TextView"
    else -> when {
        node.isEditable -> "android.widget.EditText"
        node.isPressable -> "android.widget.Button"
        node.isScrollable && node.maxScrollX > 0.5f && node.maxScrollY <= 0.5f ->
            "android.widget.HorizontalScrollView"
        node.isScrollable -> "android.widget.ScrollView"
        node.kind == KIND_TEXT -> "android.widget.TextView"
        node.kind == KIND_IMAGE -> "android.widget.ImageView"
        else -> "android.view.ViewGroup"
    }
}

internal fun isCheckableAccessibilityRole(role: Int): Boolean = when (role) {
    ROLE_CHECKBOX,
    ROLE_SWITCH,
    ROLE_RADIO,
    ROLE_MENUITEM_CHECKBOX,
    ROLE_MENUITEM_RADIO,
    -> true
    else -> false
}

internal fun applyAccessibilityNodeRoleAndRange(info: AccessibilityNodeInfo, node: SceneNode) {
    info.className = accessibilityClassNameOf(node)
    info.isHeading = node.role == ROLE_HEADING
    info.isSelected = node.isAxSelected || node.isAxPressed
    val checkable = isCheckableAccessibilityRole(node.role) || node.isAxChecked
    info.isCheckable = checkable
    if (checkable) {
        @Suppress("DEPRECATION")
        info.isChecked = node.isAxChecked
    }
    info.liveRegion = CanvasAccessibility.liveRegionModeOf(node)
    info.isContentInvalid = node.isAxInvalid
    if (Build.VERSION.SDK_INT >= 36) {
        info.expandedState = CanvasAccessibility.expandedStateOf(node)
    }
    if (node.isAxValued) {
        val pct = CanvasAccessibility.rangePercentOf(node)
        info.rangeInfo = if (Build.VERSION.SDK_INT >= 30) {
            AccessibilityNodeInfo.RangeInfo(
                AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_PERCENT,
                0f,
                100f,
                pct,
            )
        } else {
            @Suppress("DEPRECATION")
            AccessibilityNodeInfo.RangeInfo.obtain(
                AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_PERCENT,
                0f,
                100f,
                pct,
            )
        }
    } else if (node.role == ROLE_PROGRESSBAR && Build.VERSION.SDK_INT >= 36) {
        info.rangeInfo = AccessibilityNodeInfo.RangeInfo.INDETERMINATE
    }
}

internal data class FieldHints(
    val traits: Int,
    val placeholderColor: Int,
    val top: Float = 0f,
    val right: Float = 0f,
    val bottom: Float = 0f,
    val left: Float = 0f,
    val scrollMarginTop: Float = 0f,
    val scrollMarginBottom: Float = 0f,
) : HintLines()

internal fun ByteBuffer.readFieldHints(encoded: Int): FieldHints {
    val tag = encoded and 0x0f
    if (tag == 7) {
        val traits = int
        val imagePadding = float
        return FieldHints(traits, 0, float, float, float, float, scrollMarginTop = imagePadding)
    }
    val packed = int
    val color = int
    val caretBit = 1 shl 20
    val caret = if (CARET_COLOR && packed and caretBit != 0) int else null
    val traits = if (caret == null) packed else packed and caretBit.inv()
    val pitch = if (HINT_SIZE && EXACT_FIELD_SIZING_ENABLED && traits ushr 25 != 0 &&
        traits and (1 shl 19) != 0
    ) float else 0f
    val above = if (tag >= 5) float else 0f
    val below = if (tag >= 5) float else 0f
    val hints = if (tag == 3 || tag == 6) {
        FieldHints(traits, color, float, float, float, float, above, below)
    } else {
        FieldHints(traits, color, scrollMarginTop = above, scrollMarginBottom = below)
    }
    if (CARET_COLOR) hints.caretColor = caret
    if (HINT_SIZE) {
        hints.hintLineHeight = pitch
        hints.hintChoices = encoded and 0xf0 == 0x50
    }
    return hints
}

internal fun SceneState.beginFieldMounts(whole: Boolean): Map<Int, Int>? {
    autofocusRequests = null
    if (KEY_SURFACES) newKeys.clear()
    // A theme refresh replaces the scene objects without remounting the elements.
    if (whole && KEY_SURFACES) return nodes.mapValues { it.value.generation }
    if (!whole || editableIds.isEmpty()) return null
    return editableIds.associateWith { nodes.getValue(it).generation }
}

internal fun SceneState.takeAutofocus(live: Set<Int>): Int? {
    val requests = autofocusRequests ?: return null
    autofocusRequests = null
    return requests.firstOrNull { id ->
        val node = nodes.getValue(id)
        id in live && !node.isDisabled && !node.isReadonlyField && !isEffectivelyAxHidden(id)
    }
}

internal class SavedScroll(node: SceneNode) {
    val gen = node.generation
    val x = node.scrollX
    val y = node.scrollY
    val leftward = node.leftward
    val travelX = node.travelX
}

// Only nodes with an authored position or an unsent report need a record. The requested value
// stays independent of the clamped offset and any subsequent user swipe.
internal class ScrollRequest(
    val generation: Int,
    val left: Float?,
    val top: Float?,
    val stamp: Long,
    val across: Boolean,
    previous: ScrollRequest?,
) {
    @JvmField var writeX = left != null && left != previous?.left
    var writeY = top != null && top != previous?.top
    var reportDue: Boolean = previous != null && previous.across == across && previous.reportDue
        set(value) {
            field = value
            if (TRACK_OVERFLOW) layoutOnly = false
        }
    @JvmField var layoutOnly: Boolean = TRACK_OVERFLOW && reportDue && previous?.layoutOnly == true
}

internal fun SceneState.wroteScroll(id: Int, across: Boolean): Boolean {
    val request = scrollRequests?.get(id) ?: return false
    return request.stamp == applyStamp && (if (across) request.writeX else request.writeY)
}

// A pending owner still needs a report if the new value clamps to the
// same offset. Resample at delivery, just as for owners already queued.
internal fun SceneState.replaceDeferredScroll(id: Int, generation: Int, across: Boolean): Boolean {
    if (!wroteScroll(id, across)) return false
    scrollRequests?.get(id)?.takeIf { it.generation == generation && it.across == across }?.reportDue = true
    return true
}

// A glide owns both axes. Preserve the final report if the app wrote only the other one.
internal inline fun SceneState.interruptScroll(id: Int, across: Boolean, glide: Boolean, stop: (Boolean) -> Unit) {
    if (wroteScroll(id, across) || (glide && wroteScroll(id, !across))) {
        val written = wroteScroll(id, nodes[id]?.reportsScrollX == true)
        if (written) scrollRequests?.get(id)?.reportDue = true
        stop(glide && !written)
    }
}

internal fun SceneState.oweScrollReport(node: SceneNode): ScrollRequest {
    val requests = scrollRequests ?: HashMap<Int, ScrollRequest>().also { scrollRequests = it }
    val request = requests.getOrPut(node.id) {
        ScrollRequest(node.generation, null, null, applyStamp, node.reportsScrollX, null)
    }
    request.reportDue = true
    return request
}

internal fun SceneState.readScrollRequest(node: SceneNode, geometry: Int, buf: ByteBuffer): ScrollRequest? {
    if (geometry and 12 == 0) {
        val last = scrollRequests?.remove(node.id)
        if (last?.reportDue == true && last.generation == node.generation) {
            val pending = oweScrollReport(node)
            if (TRACK_OVERFLOW) pending.layoutOnly = last.layoutOnly
        }
        return null
    }
    val left = if (geometry and 4 != 0) buf.float else null
    val top = if (geometry and 8 != 0) buf.float else null
    check(node.isScrollable && left?.isFinite() != false && top?.isFinite() != false)
    val requests = scrollRequests ?: HashMap<Int, ScrollRequest>().also { scrollRequests = it }
    val previous = requests[node.id]?.takeIf { it.generation == node.generation }
    return ScrollRequest(node.generation, left, top, applyStamp, node.reportsScrollX, previous).also {
        if (SCROLL_SNAP) cancelSnapSettle(node, it.writeX, it.writeY)
        requests[node.id] = it
    }
}

@JvmOverloads
internal fun SceneNode.applyScrollBounds(
    saved: SavedScroll?, request: ScrollRequest?, placed: Boolean, owesReport: () -> Unit = {},
): Boolean {
    if (saved != null && saved.gen == generation) {
        scrollX = saved.x
        scrollY = saved.y
        leftward = saved.leftward
        travelX = saved.travelX
    }
    val beforeX = scrollX
    val beforeY = scrollY
    // Content that continues to the left starts at its right end. An offset counts from the left
    // edge, so keep the distance from that end.
    val turned = flags and FLAG_LAYOUT_RTL != 0
    if (turned != leftward || (turned && travelX != maxScrollX)) {
        val distance = if (leftward) travelX - scrollX else scrollX
        scrollX = if (turned) maxScrollX - distance else distance
        glideX += scrollX - beforeX
        leftward = turned
    }
    travelX = maxScrollX
    if (request?.writeX == true) scrollX = checkNotNull(request.left) + if (turned) maxScrollX else 0f
    if (request?.writeY == true) scrollY = checkNotNull(request.top)
    // Content that ends above the offset moves it, and the app hears of that too (CSSOM View).
    val fromX = if (request?.writeX == true) beforeX else scrollX
    val fromY = if (request?.writeY == true) beforeY else scrollY
    // Placement bounds the axis of its rows when it commits, unless the app wrote that offset.
    if (!LIST_STRIP || !placed || !placesAcross || request?.writeX == true) scrollX = scrollX.coerceIn(0f, maxScrollX)
    if (!placed || LIST_STRIP && placesAcross || request?.writeY == true) scrollY = scrollY.coerceIn(0f, maxScrollY)
    inputToken?.scroll?.let {
        if (request?.writeX == true || scrollX != beforeX) it.x = 0.0
        if (request?.writeY == true || scrollY != beforeY) it.y = 0.0
    }
    if (if (reportsScrollX) scrollX != fromX else scrollY != fromY) {
        if (request != null) request.reportDue = true else owesReport()
    }
    return scrollX != beforeX || scrollY != beforeY
}

// A document change can reuse both the numeric ID and the generation.
internal class ScrollOwner(node: SceneNode, val throughFade: Boolean = false, val settled: Boolean = false) {
    val id = node.id
    val generation = node.generation
    val across = node.reportsScrollX
    private val token = node.inputIdentity()

    fun matches(node: SceneNode) = node.id == id && node.generation == generation &&
        node.inputToken === token && node.reportsScrollX == across
}

// A distant write can leave all mounted rows outside the viewport. Queue
// the owner so a reveal in this publication can still change its offset.
internal fun SceneState.queueScrollWrites(
    pending: LinkedHashMap<Int, ScrollOwner>?, root: Int, onWrite: (SceneNode) -> Unit = {},
): LinkedHashMap<Int, ScrollOwner>? {
    var reports = pending
    if (SCROLL_SNAP) takeKeptStops(nodes) { canReplayScroll(it, root) }?.let { stops ->
        reports = (reports ?: LinkedHashMap()).apply { putAll(stops) }
    }
    for ((id, request) in scrollRequests ?: return reports) {
        if (!request.reportDue) continue
        val node = nodes[id] ?: continue
        if (node.generation != request.generation || !canReplayScroll(node, root)) continue
        val layoutOnly = TRACK_OVERFLOW && request.layoutOnly
        request.reportDue = false
        // Placement reports authored writes along its rows when it commits the mount.
        if (LIST_PLACEMENT && (LIST_STRIP || !node.reportsScrollX) && placements.owns(node)) {
            if (SNAP_CHANGES && !layoutOnly) onWrite(node)
            continue
        }
        if (reports == null) reports = LinkedHashMap()
        reports[id] = ScrollOwner(node, settled = true)
        if (!layoutOnly) onWrite(node)
    }
    return reports
}

// Only the canvas that presents the entire chain can settle a scroll.
internal inline fun SceneState.walkScrollChain(
    start: SceneNode, root: Int, captured: Boolean = false, visit: (SceneNode) -> Unit,
): Boolean {
    var node = start
    var depth = 0
    // The captured target already carries effective inertness up to its modal boundary.
    var aboveModal = false
    while (true) {
        if (node.isCovered || ++depth > nodes.size || (node === start && node.inert)) return false
        if (!captured && (node.unseen || (node.inert && !aboveModal))) return false
        if (node.isDialogRoot && node.id != root) return false
        visit(node)
        if (root != 0 && node.id == root) return true
        if (!captured && !aboveModal && entryByNode.isNotEmpty()) {
            val entry = entryByNode[node.id]
            aboveModal = entry != null && (entry.modalGroup != 0 || entry.presentation == PRESENTATION_SHEET)
        }
        if (node.parentId == 0) return root == 0 && node.id in roots
        node = nodes[node.parentId] ?: return false
    }
}

// An immediate send for another owner leaves the quiet drag deferred until it settles.
internal fun MutableMap<Int, ScrollOwner>.nextDeferred(
    current: ScrollOwner?, incoming: ScrollOwner, defer: Boolean,
): ScrollOwner? {
    remove(incoming.id)
    if (!defer) return current?.takeUnless { it.id == incoming.id }
    if (current != null && current.id != incoming.id) put(current.id, current)
    return incoming
}

// A captured drag may finish through a fade. Its fling requires a visible owner.
internal fun SceneState.canReplayScroll(node: SceneNode, root: Int, captured: Boolean = false): Boolean =
    node.isScrollable && node.width > 0f && node.height > 0f && walkScrollChain(node, root, captured) {}

internal fun SceneState.takePendingScroll(pending: MutableMap<Int, ScrollOwner>, root: Int, captured: Int = 0): SceneNode? {
    val entries = pending.entries.iterator()
    while (entries.hasNext()) {
        val (id, report) = entries.next()
        entries.remove()
        val node = nodes[id] ?: continue
        if (report.matches(node) &&
            !isUnboundedQuiet(node.quietLo, node.quietHi) &&
            canReplayScroll(node, root, report.throughFade || id == captured)
        ) return node
    }
    return null
}

// Whole snapshots rebuild the node pool. Preserve the identities used by active input.
internal class ObservedMount(node: SceneNode) {
    val generation = node.generation
    val mountedAt = node.mountedAt
    val token = node.inputToken
}

internal fun SceneState.survivingMounts(removed: IntArray, renewed: IntArray): Map<Int, ObservedMount>? {
    var observed: HashMap<Int, ObservedMount>? = null
    for (node in nodes.values) {
        if (LIST_PLACEMENT) placements.remember(this, node)
        if (node.inputToken == null) continue
        val saved = observed ?: HashMap<Int, ObservedMount>().also { observed = it }
        saved[node.id] = ObservedMount(node)
    }
    for (id in removed) observed?.remove(id)
    for (id in renewed) observed?.remove(id)
    return observed
}

internal fun SceneState.markAncestors(id: Int, into: MutableSet<Int> = gestureAncestors) {
    var parent = nodes[id]?.parentId ?: 0
    repeat(MAX_SCENE_DEPTH) {
        if (parent == 0 || !into.add(parent)) return
        parent = nodes[parent]?.parentId ?: 0
    }
}

internal fun SceneState.rebuildGestureAncestors() {
    gestureAncestors.clear()
    for (gid in gestureNodeIds) markAncestors(gid)
    transforms.forEachNodeId { markAncestors(it) }
    layoutMotion.forEachNode {
        markAncestors(it)
        // A box in motion moves and clips its children, so no recording of it can be kept.
        if (nodes[it]?.children?.isNotEmpty() == true) gestureAncestors.add(it)
    }
    if (EXIT_MOTION) exits.forEachParent {
        markAncestors(it)
        gestureAncestors.add(it)
    }
    for (id in motionIds) {
        val m = nodes[id]?.motion ?: continue
        if (m.hasTransform || m.kind != 0) markAncestors(id)
    }
    for (list in reorderLists) {
        markAncestors(list.node)
        for (slot in list.slots) markAncestors(slot.rowNode)
    }
    for (h in reorderHandles) markAncestors(h.handleNode)
}

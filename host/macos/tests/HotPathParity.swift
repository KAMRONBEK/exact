// AppKit regression suite covering layer-cache pixel parity, Light/Dark transitions,
// key-listener projection parity, focus retention across toggles/reparenting/reorders,
// memoized placement accuracy, and incremental scroll-extent invalidation.

// Host shims for isolated production Applier/Controls/Borders/Scroll/WorkspaceRules testing.
typealias SceneRevision = Revision

// The plain scroll mounts every text during apply.
extension Snapshot {
  var raw: Snapshot { self }
}
func exact_snapshot_whole(_: Snapshot) -> Revision? { preconditionFailure() }
extension Revision {
  convenience init(_: Revision) { preconditionFailure() }
}
struct AccessProjection {
  func applied(_: SessionView, _: Revision) { preconditionFailure() }
}

let macosHasScroll = true
let macosIsUniform = false
@MainActor func applyMacUniform(_ host: SessionView, _ revision: Revision, _ snapshot: Snapshot) {
}
@MainActor func showMacUniform(_ host: SessionView) {}
@MainActor func scrollMacUniform(_ host: SessionView, _ node: UInt32, _ view: NSView) {}
let macosHasHrefs = false
let macosHasLinks = false
let macosHasRouter = false
let macosHasDialogs = true
let macKeyFlags = SceneFlag.fieldKey
func appHasDialogSurfaces(_ host: SessionView) -> Bool { false }
let macosHasTestIdentifiers = false
let macosHasHeading = true
let macosHasImageRole = true
let macosHasMaterial = true
let macosHasNavChrome = false
let macosHasSceneAdmission = false
let macosHasVisualEffects = false
func sampleMacScrollTimeline(_: NSView?) {}
func macTimelineCreditChange(_: NSView, _: NSEdgeInsets) -> (() -> Void)? { nil }
let macosHasListStrip = true
let macosHasSnap = false
let macCoreOffMain = false
func macEditsSettled(_ host: SessionView, includingModules: Bool = true) -> Bool { true }
let macHasTabRanks = false
let macGroupedLineInset: CGFloat = 10
let macValuedMask: UInt32 = 1
func macShowsBorders() -> Bool { false }
@MainActor func observeMacBorders(_ changed: @escaping @MainActor () -> Void) -> NSObject? { nil }

struct MacBackground {
  var active = false
  var configurations = 0
  mutating func configure(_ s: Snapshot, _ n: ExactSceneNode, still: Bool) {
    precondition(!still)
    configurations += 1
    active = (s.transforms[n.node]?.transitions ?? 0) & 64 != 0
  }
  mutating func reset() { configurations = 0 }
  mutating func detach() {}
  func painted(_ l: CALayer) {}
}

struct MacPointerTarget {
  var stopsPan: Bool { false }
  var takesDrag = false
  var hits = false
}

struct NativeGradient {
  @MainActor static func current(_ v: AnyObject) -> NativeGradient? { nil }
  @MainActor static func configure(_ v: AnyObject, _ s: Snapshot, _ id: UInt32) {}
  @MainActor static func clear(_ v: AnyObject) {}
  @MainActor func paint(_ l: CALayer, dark: Bool) {}
}

struct MacTransitions {
  static func settleScale(_ view: NSView) {}
  static func recentreTurn(_ view: NSView) {}
  static func reset(_ view: NSView) {}
  init(_ h: SessionView, _ s: Snapshot, _ r: Revision) {}
  mutating func placing(_ h: SessionView, _ s: Snapshot, _ id: UInt32) {}
  func apply(_ h: SessionView, _ s: Snapshot) {}
}

struct ExactSceneEntry {
  var visit: UInt64 = 0
  var node: UInt32
  var back_withheld: UInt32 = 0
  var outlet: UInt32 = 1
  var column: UInt32 = 0
  var modal_group: UInt32 = 0
  var presentation: UInt32 = 0
}

struct ExactSceneTransform {
  var node: UInt32
  var transitions: UInt32 = 0
  var scale: Float = 1
  var scale_y: Float = 1
  var axis_z: Float = 1
  var angle: Float = 0
  var tx: Float = 0
  var ty: Float = 0
  var tx_pct: Float = 0
  var ty_pct: Float = 0
}

enum ScenePresentation: UInt32 { case fullscreen = 1 }
struct AppRouteSheets {
  let transitioning = false
  func prepare(_ groups: [[ExactSceneEntry]]) -> UInt32? { nil }
}
extension AppRouteRoots {
  @MainActor func update(
    _ host: SessionView, _ snapshot: Snapshot, entriesChanged: Bool, removals: [ExactSceneRemoval]
  ) -> Set<UInt32> {
    removals.withUnsafeBufferPointer {
      update(host, snapshot, entriesChanged: entriesChanged, removals: $0)
    }
  }
}
func entryBackWithheld(_ e: ExactSceneEntry) -> Bool { e.back_withheld != 0 }
func entryPresentedStack(_ e: ExactSceneEntry) -> UInt32 { 0 }
func waitingForDialog(_ host: SessionView) -> Bool { false }
@MainActor func macInputWindow(_ host: SessionView) -> NSWindow? { host.window }
func appToolbarBack(_ host: SessionView) -> (id: UInt32, enabled: Bool)? { nil }
func prepareAppBackEdit(_ host: SessionView) -> Bool { false }
func saveMacFieldEdit(_ view: NSView) {}
func finishAppFieldComposition(_ host: SessionView) -> Bool { false }
func postAppBack(_ session: UnsafeMutableRawPointer) -> Bool { false }

struct ExactSceneBoxShadow {}

struct MacRouteOwners {
  var mount: (node: UInt32, pane: NSView)?
  var hasMounts: Bool { mount != nil }
  func pane(_ id: UInt32, _ gen: UInt32) -> NSView? { mount?.node == id ? mount?.pane : nil }
  func retainMounted(_ snapshot: Snapshot) {}
  func localOrigin(_ id: UInt32, _ gen: UInt32, _ o: CGPoint) -> CGPoint { o }
}

struct MacSmoothing { init(_ s: Snapshot, _ id: UInt32) {} }
struct MacInlineRuns {
  static let enabled = false
  var hasLinks: Bool { false }
  var joined: String? = nil
  init() {}
  init(_ h: SessionView, _ s: Snapshot, _ id: UInt32, _ text: String, _ f: inout MacUpdateFonts) {}
}

enum MacImageResults {
  static func reset(_ h: SessionView, id: UInt32, stays: Bool) {}
}

struct MacPaintedSelection {}
extension SceneTextView {
  var paintsSelection: Bool { false }
  func withdrawSelection() {}
  func takesSelection(_: NSPoint) -> Bool { false }
  func fillSelection(in _: CGContext) {}
}
enum MacParagraph {
  static func reader(_ view: SceneTextView) -> NSView? { view.subviews.first }
  static func configure(
    _ host: SessionView, _ t: SceneTextView, _ s: Snapshot, _ id: UInt32, _ e: Bool, _ p: Bool
  ) {}
}

struct MacEditorIdle { mutating func activity() {} }
struct MacPress { func refresh(_ host: SessionView) {} }
struct MacScrollGeometry { func schedule(_ h: SessionView, node: UInt32) {} }
final class MacRowImages { var active = false }

typealias MacInterestControl = SceneBoxView
typealias MacLinkControl = SceneControlView
final class AppSceneControl: SceneControlView {}

final class SceneTextView: SceneIdentifiedView, MacAccessibilityLeaf {
  struct Label { var runs = MacInlineRuns() }
  func applyTextBox(_ row: ExactSceneTextStyle?) {}
  var label: Label?
  var configurations = 0
  var axHidden = false
  var backgroundTransition = MacBackground()
  func configure(
    text: String, font: NSFont, lightInk: UInt32, darkInk: UInt32, hasInk: Bool,
    alignment: NSTextAlignment, direction: NSWritingDirection, decoration: UInt32,
    spacing: Float, lineHeight: CGFloat?,
    clamp: Int, ellipsis: Bool, keepsEnd: Bool, tightening: Bool?, whitespace: UInt32,
    paint: ExactScenePaint?,
    runs: MacInlineRuns, insets: NSEdgeInsets, smoothing: MacSmoothing, lineInk: TextLineInk,
    language: TextLanguage
  ) {
    configurations += 1
  }
  func resetForRecycle(live: Bool = false) { configurations = 0 }
}

final class SceneLinkTextView: SceneControlView {
  let textView = SceneTextView(frame: .zero)
}

extension NSView {
  func acceptsPointerPress(at point: NSPoint) -> Bool { true }
}

func zoomMacPresentations(_ host: SessionView) {}

final class SessionView: NSView {
  var pageZoom = MacPageZoom()
  var geometryObservers: SessionView { self }
  func moved(_ host: SessionView, _ root: UInt32) {}

  var flip = true
  override var isFlipped: Bool { flip }
  struct RestingCursor { func wake() {} }
  let restingCursor = RestingCursor()
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var textMounts = MacTextMounts()
  let accessActions = AccessProjection()
  let comboboxes = AccessProjection()
  let accessDetails = AccessProjection()
  let spokenText = AccessProjection()
  var views: [UInt32: NSView] = [:]
  var hiddenByScene: Set<UInt32> = []
  var hoverPath: [ExactSceneTarget] = []
  var crossings = ""
  var fieldFocus: (node: UInt32, generation: UInt32)?
  var placementScale: CGFloat = 2.0
  var textScale: CGFloat = 2.0
  var fades = MacFades()
  let routeRoots = AppRouteRoots()
  let routeSheets = AppRouteSheets()
  let retired = false
  var isDarkAppearance = false
  let shadows = MacBoxShadowHost()
  func activeFocusedMacNodeId() -> UInt32? { nil }
  var routeOwners = MacRouteOwners()
  var fieldMaterials = MacFieldMaterials()
  var identifierCursor: UInt64 = 0
  var testIdSlots: [UInt32: UInt64] = [:]
  var testIds: [UInt32: String] = [:]
  var keyListeners = MacKeyListeners()
  var lastApplyPlacementCount = 0
  var lastApplyReorderParentCount = 0
  var createdViewCount = 0
  var recycledViewCount = 0
  var keyViewLoopDirty = false
  var keyGroups = MacKeyGroups()
  var isWindowKey = false
  var buttonBezels = MacButtonBezels()
  var scrollReportsStorage: AnyObject?
  var deferredWrites = MacDeferredWrites()
  let restingCursor = (wake: {}, rests: false)
  var retiredViews = MacRetiredViews()
  var idleTrim: Timer?
  var updateFonts = MacUpdateFonts()
  var batchRecycleAllowed: Bool?
  let assistance = MacAssistance()
  var editorIdle = MacEditorIdle()
  var press = MacPress()
  var scrollGeometry = MacScrollGeometry()

  func flushPendingFocusOut() {}
  func performAccessiblePress(_ id: UInt32, mouse: NSEvent? = nil) -> Bool { false }
  func sequentialKeyView(_ id: UInt32, kind: UInt32) -> NSView? { views[id] }
  var focusEvents: [UInt32] = []
  func deliverMacNodeFocus(_ id: UInt32, focused: Bool) {
    if focused { focusEvents.append(id) }
  }
  func restoreRootResponder() {}
  func presentRefusal(_ msg: String) { preconditionFailure(msg) }
  func refreshPointerTarget() {}
  func take() {}
}

func macTabRank(_ s: Snapshot, _ id: UInt32) -> Int? { nil }
struct MacKeyGroups {
  static let enabled = false
  func asked(_: UInt32, _: Snapshot) -> Bool? { nil }
  static func move(_: NSEvent, _: SessionView?, in _: NSWindow?) -> Bool { false }
  static func hold(_: SessionView) -> Never? { nil }
  static func recover(_: Never?, _: SessionView) {}
}
func macRetainsFocus(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func focusMacList(_ row: SceneControlView) {}
func forwardBoxWheelToScrollOwner(_ v: NSView, _ e: NSEvent) -> Bool { false }
func removeAppMaterialFromBox(_ box: SceneBoxView, savingFor host: SessionView? = nil) {}
func macBackdropRadius(_ box: SceneBoxView) -> CGFloat? { nil }
func appContextClick(_ box: SceneBoxView) -> Bool { false }
func isLocalDropHit(_ box: SceneBoxView) -> Bool { false }
func macHitsEveryBox() -> Bool { false }
enum MacWindowRegion {
  case around
  var hits: Bool { false }
}
func clearMacAccessValue(_ box: SceneBoxView) {}
func hasMacButtonSpinner(_ face: MacButtonFace?) -> Bool { false }
func macMovesWindow(_ hit: NSView?, unless taker: NSView? = nil) -> Bool? { nil }
func paintMacChoice(_ view: SceneControlView, _ layer: CALayer, _ pressed: Bool) {
  guard view.choiceSelected else { return }
  layer.backgroundColor = packedCGColor(pressed ? 0x1E64_F052 : 0x1E64_F029)
  layer.borderColor = packedCGColor(0x1E64_F0FF)
  layer.borderWidth = 2
}
func macReturnPresses(_ control: SceneControlView) -> Bool { false }
func drawMacPress(_ control: SceneControlView, _ pressed: Bool) {}
func forgetMacPress(_ control: SceneControlView) {}
func bindDragLink(_ view: SceneControlView, _ node: ExactSceneNode?, _ snapshot: Snapshot?) {}
func bindSpringLink(_ view: SceneControlView, _ node: ExactSceneNode, _ snapshot: Snapshot) {}
func syncMacChoice(_ view: SceneControlView, _ snapshot: Snapshot) {}
final class TestBackdrop: NSView {
  var effect: NSView? { subviews.first }
}
typealias MacMaterialView = TestBackdrop
func isAppBackdropSubview(_ v: NSView) -> Bool {
  if #available(macOS 26, *), v is NSGlassEffectContainerView { return true }
  return v is TestBackdrop
}
func isMacSidebarBacking(_: NSView) -> Bool { false }
struct MacSidebarLists {
  @inline(__always) func countColours(
    _: SessionView, _: Snapshot, _: UInt32, _: inout (UInt32, UInt32)?, _: inout ExactScenePaint?
  ) {}
  func sync(_: SessionView, _: Snapshot, _: Revision, _: Set<UInt32>) {}
}
extension SessionView {
  var sidebarLists: MacSidebarLists { MacSidebarLists() }
}
func isFormControlSceneKind(_ kind: UInt32) -> Bool { false }
func macHeaderCovered(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func macInStatusBar(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func macTabRanksChanged(_ r: Revision, _ before: Snapshot) -> Bool { false }
func macListStopsChanged(_ r: Revision, _ before: Snapshot) -> Bool { false }
func macPaneHidden(_ e: ExactSceneEntry) -> Bool { false }
func macPaneSuccessor(_ e: [ExactSceneEntry], _ v: Set<UInt32>, _ f: (UInt32) -> Bool) -> UInt32? {
  nil
}
@MainActor func enterMacPage(_ h: SessionView, _ page: UInt32, _ target: UInt32) -> Bool { false }
func restoreMacCovers(_ h: SessionView, _ s: Snapshot, _ r: Revision, _ i: inout [UInt32]) {}
func refreshShownAuthority(_ s: UnsafeMutableRawPointer, _ snap: Snapshot) {}
func syncAppDialogs(_ h: SessionView, _ s: Snapshot, _ r: Revision) {}
func collectTestIdentifiers(
  _ s: UnsafeMutableRawPointer, _ c: inout UInt64, _ sl: inout [UInt32: UInt64],
  _ ids: inout [UInt32: String]
) {}
extension SessionView {
  func prepareMacRowRecycle(_ s: Snapshot, _ r: Revision, _ rm: [UInt32]) -> Int { 0 }
  func detachMacRecycledViews(_ plan: Int) -> Int { 0 }
  func adoptMacRecycledViews(_ d: Int) {}
  func swiped(_ frame: CGRect, _ id: UInt32, _ s: Snapshot) -> CGRect { frame }
}
func syncMacDisclosure(_ v: SceneControlView, _ s: Snapshot) {}
func returnMacDisclosureFocus(_ h: SessionView, _ s: Snapshot) {}
func appRowRecycleContainsOld(_ plan: Int, _ id: UInt32) -> Bool { false }
@MainActor func retireAppBoxShadow(_ h: SessionView, _ id: UInt32) { h.shadows.retire(id) }
func addGlyphTextTouched(_ set: inout Set<UInt32>, _ r: Revision) {}
func addVectorTouched(_ set: inout Set<UInt32>, _ r: Revision, _ s: Snapshot) {}
struct TextLineInk: Hashable {
  init() {}
  init<T>(_: T, _: UInt32) {}
  func mark(_: inout [NSAttributedString.Key: Any], dark: Bool) {}
}
struct TextLanguage: Hashable {}
func textLanguage(_ s: Snapshot, _ id: UInt32) -> TextLanguage { TextLanguage() }
func withLanguages(_ nodes: [UInt32], _ r: Revision) -> [UInt32] { nodes }
func showLanguage(_ f: MacButtonFace, _ s: Snapshot, _ id: UInt32) {}
func isAppToolbarChromeNode(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func nameMacText(_ view: NSView, _ s: Snapshot, _ id: UInt32) {}
func macSuppressesFocusRing(_ flags: UInt32) -> Bool { false }
func syncMacFocusRing(_ v: NSView, _ flags: UInt32) {}
func macHasTitle(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func applyMacTitle(_ v: NSView, _ s: Snapshot, _ id: UInt32) {}
func macPanChanged(_ view: NSView, _ s: Snapshot, _ id: UInt32) -> Bool { false }
func macHasPointerTarget(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func applyMacPointerTarget(_ v: NSView, _ s: Snapshot, _ id: UInt32) {}
func macWindowRegion(_ s: Snapshot, _ id: UInt32) -> MacWindowRegion { .around }
func applyMacWindowRegion(_ v: NSView, _ s: Snapshot, _ id: UInt32) {}
func syncMacLeafPad(_ v: NSView, _ s: Snapshot, _ id: UInt32, _ n: ExactSceneNode) {}
func appDialogRowsChanged(_ r: Revision) -> Bool { !r.dialogs.isEmpty }
func appRemovesDialog(_ row: ExactSceneRemoval) -> Bool { row.table == SceneTable.sheet.rawValue }
func isExternallyHostedAppDialog(_ h: SessionView, _ id: UInt32) -> Bool { false }
func placeNewMacNativeView(_ v: NSView, _ f: CGRect, _ id: UInt32, _ s: Snapshot) -> Bool { false }
@MainActor func applyAppBoxShadow(_ b: NSView, _ id: UInt32, _ s: Snapshot, _ h: SessionView) {
  h.shadows.sync(b, id, s, h)
}
@MainActor func macScrollDocumentContainer(_ v: NSView) -> NSView? {
  (v as? SceneScrollView)?.flippedDoc
}
@MainActor func macScrollDocumentNode(_ v: NSView) -> UInt32? {
  (v as? FlippedDocumentView)?.scrollOwner?.nodeId
}
var menusReordered = false
func syncAppMenuCommands(
  _ h: SessionView, _ s: Snapshot, _ r: Revision, whole: Bool, changed: Set<UInt32>,
  removed: [UInt32], reordered: Bool
) { menusReordered = reordered }
func syncAppToolbarChrome(
  _ h: SessionView, _ s: Snapshot, _ r: Revision, whole: Bool, changed: Set<UInt32>,
  removed: [UInt32], reordered: Bool
) {}
func syncAppSmoothing(_ h: SessionView, _ s: Snapshot, _ r: Revision, mounted: [UInt32]) {}
func applyAppColourScopes(
  _ h: SessionView, _ s: Snapshot, _ r: Revision, whole: Bool, changed: Set<UInt32>,
  removed: [UInt32]
) {}
func syncAppCaretRevision(_ h: SessionView, _ r: Revision, _ t: Bool) {}
func syncAppCaret(_ h: SessionView) {}
func syncMacWorkspace(
  _ h: SessionView, _ s: Snapshot, _ w: Bool, _ t: Set<UInt32>, _ rm: [UInt32], _ r: Revision
) {}
struct MacDeferredWrites {
  func remove(_ view: NSView) {}
  func resume(_ view: NSView) {}
}
struct ScrollPositionWrites {
  init(_ revision: Revision, _ snapshot: Snapshot) {}
  func apply(_ host: SessionView, _ revision: Revision, _ touched: Set<UInt32>, mounted: [UInt32]) {
  }
}
func drainMacWorldCommands(_ h: SessionView) {}
func snapshotDocumentTitle(_ h: SessionView, _ s: Snapshot) -> String { "" }
func retireMacNativeView(_ v: NSView) {}
func retireMacVideo(_ v: NSView) {}
func isImageSceneKind(_ k: UInt32) -> Bool { false }
func isMacImageView(_ v: NSView) -> Bool { false }
func makeMacImageView(_ id: UInt32) -> NSView { NSView() }
func isSvgSceneKind(_ k: UInt32) -> Bool { false }
func isMacVectorView(_ v: NSView) -> Bool { false }
func makeMacVectorView() -> NSView { NSView() }
func macReaderView(_ k: UInt32, _ v: NSView?) -> NSView? { nil }
func macNativeView(_ k: UInt32, _ v: NSView?) -> NSView? { nil }
func isVideoSceneKind(_ k: UInt32) -> Bool { false }
func isMacVideoView(_ v: NSView) -> Bool { false }
func makeMacVideoView(_ id: UInt32) -> NSView { NSView() }
func isWorldSceneKind(_ k: UInt32) -> Bool { false }
func isMacWorldView(_ v: NSView) -> Bool { false }
func makeMacWorldView(_ id: UInt32, _ snapshot: Snapshot) -> NSView { NSView() }
func macFormControlView(_: UInt32, _: NSView?, _: UInt32, _: Snapshot) -> NSView? { nil }
func hasGlyphLinesRow(_ s: Snapshot, _ id: UInt32) -> Bool { false }
func isMacGlyphTextView(_ v: NSView) -> Bool { false }
func makeMacGlyphTextView() -> NSView { NSView() }
func resetRecycledMacGlyphText(_ v: NSView, _ s: Snapshot?, _ id: UInt32) {}
func snapshotFieldHints(_ s: Snapshot, _ id: UInt32) -> Int? { nil }
func macFieldInsets(_ s: Snapshot, _ id: UInt32) -> NSEdgeInsets { NSEdgeInsets() }
func projectsSearchTokens(_: Snapshot, _: UInt32) -> Bool { false }
func macTokenFields(_: Snapshot, _: some Sequence<UInt32>) -> [UInt32] { [] }
func matchesMacFieldView(
  _ v: NSView, _ node: ExactSceneNode, _ scene: Snapshot, multiline: Bool, hints: Int?
) -> Bool { false }
private final class ReluctantField: NSTextField {
  var attempts = 0
  override func becomeFirstResponder() -> Bool {
    attempts += 1
    return attempts > 1 && super.becomeFirstResponder()
  }
}
@MainActor func makeMacFieldView(_ id: UInt32, multiline: Bool, hints: Int?, host: SessionView) -> (
  NSView, Bool
) { (ReluctantField(), false) }
@MainActor func isMacScrollView(_ v: NSView) -> Bool { v is SceneScrollView }
@MainActor func makeMacScrollView(_ id: UInt32, host: SessionView) -> NSView {
  let s = SceneScrollView(nodeId: id, frame: .zero)
  s.host = host
  return s
}
func isClosedAppDialog(_ h: SessionView, _ id: UInt32, _ s: Snapshot) -> Bool {
  s.dialogs[id]?.commanded == 1
}
func snapshotEffectRow(_ s: Snapshot, _ id: UInt32) -> ExactSceneEffect? { nil }
func configureMacGlyphTextView(
  _ v: NSView, _ id: UInt32, _ s: Snapshot, _ h: SessionView, _ i: String?, _ pointerNone: Bool
) -> Bool { false }
func configureMacImageView(
  _ v: NSView, _ id: UInt32, _ n: ExactSceneNode, _ s: Snapshot, _ h: SessionView, _ i: String?
) -> Bool { false }
func configureMacVectorView(
  _ v: NSView, _ id: UInt32, _ s: Snapshot, _ h: SessionView, _ i: String?
) -> Bool { false }
func configureMacNativeView(_ v: NSView, _ h: SessionView, _ n: ExactSceneNode, _ d: Bool) throws
  -> Bool
{ false }
func configureMacReader(
  _ v: NSView, _ id: UInt32, _ n: ExactSceneNode, _ s: Snapshot, _ h: SessionView, _ i: String?
) -> Bool { false }
func configureMacVideoView(
  _ v: NSView, _ host: SessionView, _ id: UInt32, _ s: Snapshot, _ i: String?, _ disabled: Bool,
  _ pointerNone: Bool
) -> Bool { false }
func configureMacWorldView(
  _ v: NSView, _ id: UInt32, _ s: Snapshot, _ h: SessionView, _ i: String?
) -> Bool { false }
func configureMacFieldView(
  _ v: NSView, _ id: UInt32, _ n: ExactSceneNode, _ s: Snapshot, _ h: SessionView,
  _ d: Bool, _ i: Bool, _ idStr: String?, _ f: inout MacUpdateFonts
) -> Bool { false }
func configureMacFormControlView(
  _ v: NSView, _ id: UInt32, _ n: ExactSceneNode, _ s: Snapshot, _ h: SessionView,
  _ d: Bool, _ i: Bool, _ idStr: String?
) -> Bool { false }
func macFocusTargetView(_ v: NSView) -> NSView { v }
func macTabKeyView(_ v: NSView?) -> NSView? { nil }
func macNativeKeyView(_ v: NSView) -> NSView? { nil }
func revealMacKeyView(_ host: SessionView, expecting field: NSView) {}
func appSearchField(_ host: SessionView, _ id: UInt32) -> NSTextField? { nil }
func focusAppSearchField(_ host: SessionView, _ id: UInt32, _ notify: Bool) -> Bool? { nil }
func snapshotTextStyleExtra(_ r: ExactSceneTextStyle) -> MacTextStyleExtra { MacTextStyleExtra() }
let macosHasMiddleEllipsis = false
func macTextEllipsis(_ raw: UInt32) -> Bool { false }
func macTextKeepsEnd(_ raw: UInt32) -> Bool { false }
func macWhitespaceIsNowrap(_ w: UInt32) -> Bool { false }
@MainActor func configureMacScrollView(
  _ v: NSView, _ id: UInt32, _ s: Snapshot, _ h: SessionView, _ i: String?, _ axHidden: Bool
) -> Bool { v is SceneScrollView }
func appContextTarget(_ s: Snapshot, _ n: ExactSceneNode) -> Bool { false }
func macHasMaterial(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
func applyAppMaterialOnBox(
  _ b: SceneBoxView, _ id: UInt32, _ s: Snapshot, _ h: SessionView, closed: Bool
) {}
func shrinkMacTitle(_ f: MacButtonFace, _ s: Snapshot, _ id: UInt32) {}
func tintMacButton(_ f: MacButtonFace, _ s: Snapshot, _ id: UInt32) {}
func retintMacButtons(_ h: SessionView, _ s: Snapshot, _ r: Revision) {}
struct MacButtonStack {
  var title: String { "" }
  init?(_ h: SessionView, _ s: Snapshot, _ id: UInt32, _ spec: MacButtonFaceSpec?) { return nil }
  func show(_ f: MacButtonFace, _ h: SessionView, _ s: Snapshot, _ fonts: inout MacUpdateFonts) {}
}
func configureMacButtonSymbol(
  _ f: MacButtonFace, _ sym: UInt32?, leading: Bool, _ s: Snapshot, _ h: SessionView
) {}
@MainActor func appOuterShadowCarriers(_ h: SessionView, _ id: UInt32) -> [NSView] {
  h.shadows.outerCarriers(for: id)
}
func deferAppScrollOrder(_ p: NSView, _ desired: [NSView]) -> Bool { false }
func refreshAppMaterialAppearance(_ b: SceneBoxView, _ ap: NSAppearance?) {}
func textAlignment(_ raw: UInt32) -> NSTextAlignment { .natural }
func resolveMacCustomFont(
  _ h: SessionView, _ f: UInt32, _ s: CGFloat, _ w: UInt32, _ sl: UInt32, _ n: UInt32
) -> NSFont? { nil }
func resolveMacFont(
  _ size: CGFloat, _ weight: UInt32, _ slant: UInt32, _ numeric: UInt32, _ family: UInt32
) -> NSFont { NSFont.systemFont(ofSize: size) }
func macClippedRowImage(_ v: NSView) -> Bool { false }
func queryAppScrollQuiet(
  _ s: UnsafeMutableRawPointer, _ id: UInt32, _ lo: UnsafeMutablePointer<Double>,
  _ hi: UnsafeMutablePointer<Double>
) -> Bool { false }
func setAppScrollInteractive(_ s: UnsafeMutableRawPointer, _ i: Bool) {}
func postAppScrolled(
  _ s: UnsafeMutableRawPointer, _ sid: UInt64, _ gen: UInt32,
  _ target: UnsafeMutablePointer<ExactSceneTarget>, _ offset: Double, _ max: Double, _ done: Bool
) -> Bool { false }

@MainActor
private func captureRGBA(_ view: NSView) -> [UInt8] {
  view.window?.layoutIfNeeded()
  view.window?.displayIfNeeded()
  CATransaction.flush()
  guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
    preconditionFailure("bitmapImageRepForCachingDisplay returned nil")
  }
  view.cacheDisplay(in: view.bounds, to: rep)
  let count = rep.bytesPerRow * rep.pixelsHigh
  guard let ptr = rep.bitmapData else { preconditionFailure("missing bitmapData") }
  return Array(UnsafeBufferPointer(start: ptr, count: count))
}

private typealias AddNode = (UInt32, SceneKind, UInt32, Float, Float, Float, Float, [UInt32]) ->
  Void

@MainActor
private func makeRevision(
  _ revNum: inout UInt64, whole: Bool, roots: [UInt32],
  build: (Revision, AddNode) -> Void
) -> Revision {
  revNum += 1
  let rev = Revision()
  rev.header = ExactSceneHeader(
    revision: revNum, session: 1, generation: 1, whole: whole ? 1 : 0, roots: UInt32(roots.count))
  rev.children = roots
  let addNode: AddNode = {
    id, kind, flags, x, y, w, h, kids in
    let off = UInt32(rev.children.count)
    rev.children.append(contentsOf: kids)
    rev.nodes.append(
      ExactSceneNode(
        node: id, generation: 1, kind: kind.rawValue, flags: flags,
        x: x, y: y, width: w, height: h,
        children_offset: off, children_count: UInt32(kids.count)))
  }
  build(rev, addNode)
  return rev
}

private let uniformRounded = ExactScenePaint(
  background_light: 0xE8F0_FEFF, background_dark: 0x1A2A_44FF,
  top: 1, right: 1, bottom: 1, left: 1,
  top_light: 0x3B82_F6FF, right_light: 0x3B82_F6FF,
  bottom_light: 0x3B82_F6FF, left_light: 0x3B82_F6FF,
  top_dark: 0x60A5_FAFF, right_dark: 0x60A5_FAFF,
  bottom_dark: 0x60A5_FAFF, left_dark: 0x60A5_FAFF,
  top_left_x: 8, top_left_y: 8, top_right_x: 8, top_right_y: 8,
  bottom_right_x: 8, bottom_right_y: 8, bottom_left_x: 8, bottom_left_y: 8)

@MainActor
private func checkBoxLayerPixelParity() {
  let smallCorners = MacBoxBorder(p: uniformRounded, dark: false).path(
    in: CGRect(x: 1, y: 1, width: 98, height: 98), inner: true)
  precondition(
    !smallCorners.contains(CGPoint(x: 2, y: 2)) && smallCorners.contains(CGPoint(x: 4, y: 4)))
  // Chromium, 100 point square with a 10 point border. The inner arc at x=40
  // reaches y=20, and the straight side at x=90 ends the fill.
  for vertical in [false, true] {
    var paint = ExactScenePaint(top: 10, right: 10, bottom: 10, left: 10)
    paint.top_left_x = vertical ? 50 : 100
    paint.top_left_y = vertical ? 100 : 50
    let inner = CGRect(x: 10, y: 10, width: 80, height: 80)
    let path = MacBoxBorder(p: paint, dark: false).path(in: inner, inner: true)
    func filled(_ x: CGFloat, _ y: CGFloat) -> Bool {
      path.contains(vertical ? CGPoint(x: y, y: x) : CGPoint(x: x, y: y))
    }
    precondition(!filled(40, 18) && filled(40, 21), "inset corner changed centre")
    precondition(filled(89, 50) && !filled(91, 50))
  }

  let win = NSWindow(
    contentRect: NSRect(x: 0, y: 0, width: 400, height: 200),
    styleMask: [.titled], backing: .buffered, defer: false)
  win.appearance = NSAppearance(named: .aqua)
  let root = SessionView(frame: NSRect(x: 0, y: 0, width: 400, height: 200))
  root.wantsLayer = true
  win.contentView = root

  func assertMatchesFresh(
    _ box: SceneBoxView, paint: ExactScenePaint?, clip: ExactSceneClipRect?,
    overrideDark: Bool? = nil, label: String
  ) {
    let actual = captureRGBA(box)
    let fresh = SceneBoxView(nodeId: 999, frame: box.frame)
    fresh.appearance =
      overrideDark.map { NSAppearance(named: $0 ? .darkAqua : .aqua) } ?? box.appearance
    fresh.paint = paint
    root.addSubview(fresh)
    fresh.applyClip(clip)
    fresh.needsDisplay = true
    let expected = captureRGBA(fresh)
    fresh.removeFromSuperview()
    precondition(actual == expected, "pixel mismatch for \(label)")
  }

  // 1. Uniform direct layer (radius 0), 2. Unclipped rounded (fillLayer), 3. Square per-side
  // border (reused borderLayers), 4. Rounded heterogeneous border (CAShapeLayer ring).
  let uniformDirect = ExactScenePaint(
    background_light: 0xF5F7_FAFF, background_dark: 0x1E22_2BFF,
    top: 1, right: 1, bottom: 1, left: 1,
    top_light: 0xCBD5_E1FF, right_light: 0xCBD5_E1FF,
    bottom_light: 0xCBD5_E1FF, left_light: 0xCBD5_E1FF,
    top_dark: 0x4755_69FF, right_dark: 0x4755_69FF,
    bottom_dark: 0x4755_69FF, left_dark: 0x4755_69FF)
  let squareBottom = ExactScenePaint(
    background_light: 0xFFFF_FFFF, background_dark: 0x1118_27FF,
    bottom: 2, left: 3,
    bottom_light: 0xE5E7_EBFF, left_light: 0x2563_EBFF,
    bottom_dark: 0x3741_51FF, left_dark: 0x60A5_FAFF)
  let roundedMulti = ExactScenePaint(
    background_light: 0xFEF3_C7FF, background_dark: 0x451A_03FF,
    top: 2, right: 1, bottom: 3, left: 2,
    top_light: 0xD977_06FF, right_light: 0xB453_09FF,
    bottom_light: 0x9240_0EFF, left_light: 0xF59E_0BFF,
    top_dark: 0xFBBF_24FF, right_dark: 0xF59E_0BFF,
    bottom_dark: 0xD977_06FF, left_dark: 0xFDE6_8AFF,
    top_left_x: 10, top_left_y: 10, top_right_x: 4, top_right_y: 4,
    bottom_right_x: 10, bottom_right_y: 10, bottom_left_x: 4, bottom_left_y: 4)

  let styles: [(String, ExactScenePaint)] = [
    ("uniform-direct", uniformDirect),
    ("uniform-rounded", uniformRounded),
    ("square-per-side", squareBottom),
    ("rounded-heterogeneous", roundedMulti),
  ]

  for (name, p) in styles {
    let box = SceneBoxView(nodeId: 1, frame: NSRect(x: 10, y: 10, width: 80, height: 32))
    box.paint = p
    root.addSubview(box)
    box.needsDisplay = true
    let lightInitial = captureRGBA(box)
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) initial light")

    // Capture layer identities to verify in-place reuse on resize.
    let sublayersBefore = (box.layer?.sublayers ?? []).map { ObjectIdentifier($0) }

    // Unchanged redraw must remain pixel-identical.
    box.needsDisplay = true
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) unchanged redraw")

    if name == "uniform-direct" || name == "uniform-rounded" {
      root.views[box.nodeId] = box
      let frame = box.frame
      let hit = box.expandedHitBounds
      for (zoom, width) in [(0.25, 4 / win.backingScaleFactor), (2, 1), (1, 1)] {
        applyMacPageZoom(root, 74, UInt32(truncatingIfNeeded: zoom.bitPattern))
        applyMacPageZoom(root, 75, UInt32(zoom.bitPattern >> 32))
        box.displayIfNeeded()
        CATransaction.flush()
        let stroke = name == "uniform-direct" ? box.layer : box.fillLayer
        precondition(stroke?.borderWidth == width, "wrong \(name) border at zoom \(zoom)")
        precondition(box.frame == frame && box.expandedHitBounds == hit)
      }
      root.views[box.nodeId] = nil
    }

    // Width resize: unclipped uniform rounded reuses fillLayer; square per-side reuses edges.
    box.frame = NSRect(x: 10, y: 10, width: 160, height: 32)
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) width resize 80->160")
    if name == "uniform-rounded" || name == "square-per-side" {
      let sublayersAfter = (box.layer?.sublayers ?? []).map { ObjectIdentifier($0) }
      precondition(
        sublayersBefore == sublayersAfter && !sublayersAfter.isEmpty,
        "\(name) must reuse CALayer sublayers across width resize")
    }

    // Height shrink below 2 * radius (clamps radius 8 -> 4), then restore.
    box.frame = NSRect(x: 10, y: 10, width: 160, height: 8)
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) clamped-radius shrink")
    box.frame = NSRect(x: 10, y: 10, width: 80, height: 32)
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) restore 80x32")

    // Clip toggle switches unclipped uniform rounded between fillLayer and direct backing layer.
    let clip = ExactSceneClipRect(node: 1, x: 0, y: 0, width: 80, height: 32)
    box.applyClip(clip)
    box.needsDisplay = true
    assertMatchesFresh(box, paint: p, clip: clip, label: "\(name) clipped light")
    box.applyClip(nil)
    box.needsDisplay = true
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) unclipped light")

    // Window appearance Light -> Dark -> Light transition.
    win.appearance = NSAppearance(named: .darkAqua)
    let darkPixels = captureRGBA(box)
    precondition(darkPixels != lightInitial, "\(name) dark appearance must repaint")
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) dark appearance")

    win.appearance = NSAppearance(named: .aqua)
    let restoredLight = captureRGBA(box)
    precondition(restoredLight == lightInitial, "\(name) light restore must match initial")
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) restored light")

    // Per-view appearance override.
    box.appearance = NSAppearance(named: .darkAqua)
    assertMatchesFresh(box, paint: p, clip: nil, overrideDark: true, label: "\(name) view dark")
    box.appearance = nil
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) view inherited light")

    // Transition to paintless and back.
    box.paint = nil
    box.needsDisplay = true
    assertMatchesFresh(box, paint: nil, clip: nil, label: "\(name) cleared paint")
    box.paint = p
    box.needsDisplay = true
    assertMatchesFresh(box, paint: p, clip: nil, label: "\(name) re-painted")

    box.removeFromSuperview()
  }

  // SceneControlView selected bezel toggle must invalidate cached paintless layer.
  let control = SceneControlView(nodeId: 2, frame: NSRect(x: 10, y: 10, width: 100, height: 28))
  root.addSubview(control)
  control.needsDisplay = true
  let plainBezel = captureRGBA(control)
  control.setAccessibilitySelected(true)
  let face = control.applyNativeButton(
    title: "Select", font: .systemFont(ofSize: 13), ink: nil, drawBezel: true,
    bezels: MacButtonBezels())
  control.needsDisplay = true
  let selectedPixels = captureRGBA(control)
  precondition(selectedPixels != plainBezel, "selected bezel must paint")
  func pixels() -> CGImage {
    face.updateLayer()
    guard let image = face.layer?.contents else { fatalError("missing button bitmap") }
    return image as! CGImage
  }
  let first = pixels()
  face.needsDisplay = true
  precondition(pixels() === first, "unchanged caption repainted")
  _ = control.applyNativeButton(
    title: "Remove", font: .systemFont(ofSize: 13), ink: nil, drawBezel: true,
    bezels: MacButtonBezels())
  let renamed = pixels()
  precondition(renamed !== first, "reused the previous title")
  control.setPressed(true)
  control.updateLayer()
  let down = pixels()
  precondition(down !== renamed, "reused the released button")
  control.setPressed(false)
  control.updateLayer()
  precondition(pixels() !== down, "button stayed pressed")
  face.appearance = NSAppearance(named: .darkAqua)
  let dark = pixels()
  face.appearance = NSAppearance(named: .aqua)
  precondition(pixels() !== dark, "reused a dark caption")
  face.setFrameSize(NSSize(width: 140, height: 28))
  let resized = pixels()
  precondition(resized.width > first.width, "old bitmap stretched after resize")
  root.scaleUnitSquare(to: NSSize(width: 2, height: 2))
  precondition(pixels().width == 2 * resized.width, "button ignored page zoom")
  root.scaleUnitSquare(to: NSSize(width: 0.5, height: 0.5))
  control.setAccessibilitySelected(false)
  control.clearNativeButton()
  control.needsDisplay = true
  let clearedBezel = captureRGBA(control)
  precondition(clearedBezel == plainBezel, "clearing selected bezel must restore paintless layer")
  control.removeFromSuperview()
}

@MainActor
private func checkKeyListenersFocusPlacementAndScrollExtent() {
  let win = NSWindow(
    contentRect: NSRect(x: 0, y: 0, width: 800, height: 600),
    styleMask: [.titled], backing: .buffered, defer: false)
  win.appearance = NSAppearance(named: .aqua)
  let host = SessionView(frame: NSRect(x: 0, y: 0, width: 800, height: 600))
  host.wantsLayer = true
  win.contentView = host
  var dummySession = 1
  host.session = withUnsafeMutablePointer(to: &dummySession) { UnsafeMutableRawPointer($0) }

  var revNum: UInt64 = 0
  let cardPaint = ExactScenePaint(background_light: 0xF1F5_F9FF, background_dark: 0x1E29_3BFF)
  let hoverPaint = ExactScenePaint(background_light: 0xE2E8_F0FF, background_dark: 0x3341_55FF)

  for mounted in [false, true] {
    try! host.apply(
      makeRevision(&revNum, whole: true, roots: [1]) { rev, add in
        add(1, .box, 0, 0, 0, 100, 100, [2, 4])
        rev.paints[1] = cardPaint
        add(2, .box, 0, 0, 0, 100, 100, [3])
        rev.paintorders[2] = ExactScenePaintOrder(node: 2, rank: 1)
        if mounted { rev.paints[2] = cardPaint }
        add(3, .pressable, SceneFlag.pressable, 0, 0, 100, 100, [])
        add(4, .pressable, SceneFlag.pressable, 0, 0, 100, 100, [])
      })
    let parent = host.views[1]!
    let front = host.views[3]!
    let face = host.views[2] ?? front
    precondition((host.views[2] != nil) == mounted)
    precondition(face.layer?.zPosition == 1 && parent.subviews.last === face, "wrapper rank")
    precondition(front.layer?.zPosition == (mounted ? 0 : 1))
    let point = CGPoint(x: parent.frame.midX, y: parent.frame.midY)
    precondition(parent.hitTest(point) === front, "hit behind positioned wrapper")
    try! host.apply(
      makeRevision(&revNum, whole: false, roots: [1]) { rev, _ in
        rev.removals.append(ExactSceneRemoval(table: SceneTable.paintorder.rawValue, key: 2))
      })
    precondition(face.layer?.zPosition == 0 && parent.hitTest(point) === host.views[4])
    try! host.apply(
      makeRevision(&revNum, whole: false, roots: [1]) { rev, _ in
        rev.paintorders[2] = ExactScenePaintOrder(node: 2, rank: 1)
        rev.presented = [2]
      })
    precondition(face.layer?.zPosition == 1 && parent.hitTest(point) === front)
  }

  // Build initial tree:
  // 1 (root, fieldKey) -> [10 (left pane), 20 (right pane)]
  //   10 (box) -> [11 (focusable control, fieldKey), 12 (sibling box)]
  //   20 (box) -> [21 (control, fieldKey), 30 (scrollA), 40 (scrollB)]
  //     30 (scrollA) -> [31 (wrapper)] -> [100, 101, 102] (rows, height 50 each -> 150)
  //     40 (scrollB) -> [200] (row, height 40 -> 40)
  try! host.apply(
    makeRevision(&revNum, whole: true, roots: [1]) { rev, add in
      add(1, .box, SceneFlag.fieldKey, 0, 0, 800, 600, [10, 20])
      add(10, .box, SceneFlag.autofocus, 0, 0, 240, 600, [11, 12])
      rev.paintorders[10] = ExactScenePaintOrder(node: 10, rank: 1)
      let flags = SceneFlag.pressable | SceneFlag.fieldKey | SceneFlag.autofocus
      add(11, .pressable, flags | SceneFlag.focusable, 8, 8, 224, 32, [])
      add(12, .box, 0, 8, 48, 224, 32, [])
      add(20, .box, 0, 240, 0, 560, 600, [21, 30, 40])
      add(21, .pressable, flags, 8, 8, 120, 28, [])
      add(30, .scroll, SceneFlag.scrolls, 8, 44, 544, 240, [31])
      add(31, .box, 0, 0, 0, 544, 150, [100, 101, 102])
      for (i, id) in [UInt32(100), 101, 102].enumerated() {
        add(id, .box, SceneFlag.nativeHover, 0, Float(i * 50), 544, 50, [])
        rev.paints[id] = cardPaint
      }
      add(40, .scroll, SceneFlag.scrolls, 8, 300, 544, 200, [200])
      add(200, .box, 0, 0, 0, 544, 40, [])
      for id: UInt32 in [1, 10, 11, 12, 20, 21, 200] { rev.paints[id] = cardPaint }
    })

  let snap = host.snapshot!
  func update(_ roots: [UInt32] = [1], _ build: (Revision, AddNode) -> Void) {
    snap.scrollExtentCallCount = 0
    try! host.apply(makeRevision(&revNum, whole: false, roots: roots, build: build))
  }
  let scrollA = host.views[30] as! SceneScrollView
  let scrollB = host.views[40] as! SceneScrollView
  let focused = host.views[11]!
  precondition(win.firstResponder === focused, "autofocus must skip box 10 and stop at control 11")
  precondition(host.keyListeners.order == [1, 11, 21], "initial key listener order")
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 150))
  precondition(scrollB.flippedDoc.frame.size == CGSize(width: 544, height: 40))
  let panes = host.views[1]!
  precondition(panes.subviews == [host.views[20]!, host.views[10]!], "initial z order")
  let backdrop = TestBackdrop(frame: panes.bounds)
  panes.addSubview(backdrop)
  update { rev, _ in
    rev.removals.append(ExactSceneRemoval(table: SceneTable.paintorder.rawValue, key: 10))
  }
  precondition(
    panes.subviews == [backdrop, host.views[10]!, host.views[20]!], "backdrop behind both panes")
  backdrop.removeFromSuperview()

  // Verify memoized placement matches uncached placement for every mounted view.
  func verifyPlacementParity(_ label: String) {
    for id in snap.all {
      guard let view = host.views[id] else { continue }
      let (expectedParent, rawFrame, absOrigin, _) = host.placement(id, in: snap)
      let expectedFrame = PixelGrid(scale: host.textScale).snapRect(
        rawFrame, origin: absOrigin, in: expectedParent)
      precondition(view.superview === expectedParent, "\(label): wrong superview for \(id)")
      precondition(view.frame == expectedFrame, "\(label): wrong frame for \(id)")
    }
  }
  verifyPlacementParity("initial")

  // 1. Paint/hover-only update inside scrollA: scrollExtent MUST be skipped, focus retained.
  update { rev, add in
    add(101, .box, SceneFlag.nativeHover, 0, 50, 544, 50, [])
    rev.paints[101] = hoverPaint
  }
  precondition(snap.scrollExtentCallCount == 0, "hover-only repaint must skip scrollExtent")
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 150))
  precondition(win.firstResponder === focused, "hover repaint lost focus")

  // 2. Pure sibling swap inside scrollA (non-fork container 31):
  //    scrollExtent skipped, keyListeners order intact, subviews reordered.
  update { rev, add in
    add(31, .box, 0, 0, 0, 544, 150, [101, 100, 102])
  }
  precondition(snap.scrollExtentCallCount == 0, "pure sibling swap must skip scrollExtent")
  precondition(host.keyListeners.order == [1, 11, 21])
  precondition(
    scrollA.flippedDoc.subviews.map { ObjectIdentifier($0) }
      == [host.views[101]!, host.views[100]!, host.views[102]!].map { ObjectIdentifier($0) },
    "sibling swap must reorder scroll document subviews")
  precondition(menusReordered, "a sibling swap must reach the menus")
  precondition(win.firstResponder === focused)

  // 3. Row height grows inside scrollA -> scrollExtent MUST recompute immediately.
  update { rev, add in
    add(102, .box, SceneFlag.nativeHover, 0, 100, 544, 110, [])
    rev.paints[102] = cardPaint
  }
  precondition(snap.scrollExtentCallCount == 1, "child height growth must recompute scrollExtent")
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 210))

  // 4. Reparent row 102 directly from wrapper 31 (inside scrollA) into scrollB:
  //    BOTH scrollA (shrinks) and scrollB (grows) MUST recompute their extents!
  update { rev, add in
    add(31, .box, 0, 0, 0, 544, 100, [101, 100])
    add(40, .scroll, SceneFlag.scrolls, 8, 300, 544, 200, [200, 102])
    add(102, .box, SceneFlag.nativeHover, 0, 40, 544, 110, [])
  }
  precondition(snap.scrollExtentCallCount == 2, "reparent across scrolls must update both")
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 100))
  precondition(scrollB.flippedDoc.frame.size == CGSize(width: 544, height: 150))
  verifyPlacementParity("after-reparent")

  // 5. Remove row 100 from scrollA -> scrollA recomputes and shrinks (100 -> 50? 101 is at y=50, h=50 -> 100;
  //    remove 101 at y=50 so remaining 100 is at y=0, h=50 -> 50).
  update { rev, add in
    add(31, .box, 0, 0, 0, 544, 50, [100])
    rev.removals.append(ExactSceneRemoval(table: SceneTable.node.rawValue, key: 101))
  }
  precondition(snap.scrollExtentCallCount == 1, "removing row must recompute scrollExtent")
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 50))

  // A row that leaves as another arrives keeps the order of the page, and its views are in order.
  update { _, add in
    add(31, .box, 0, 0, 0, 544, 100, [103, 100])
    add(103, .box, SceneFlag.nativeHover, 0, 50, 544, 50, [])
  }
  update { rev, add in
    add(31, .box, 0, 0, 0, 544, 100, [100, 104])
    add(104, .box, SceneFlag.nativeHover, 0, 50, 544, 50, [])
    rev.removals.append(ExactSceneRemoval(table: SceneTable.node.rawValue, key: 103))
  }
  precondition(!menusReordered, "a row in and a row out must not rebuild the menus")
  precondition(
    scrollA.flippedDoc.subviews == [host.views[100]!, host.views[104]!], "row out, row in: order")
  update { rev, add in
    add(31, .box, 0, 0, 0, 544, 50, [100])
    rev.removals.append(ExactSceneRemoval(table: SceneTable.node.rawValue, key: 104))
  }

  // 6. ClipRect added then removed on wrapper 31 (height 50, child 100 grows to 120):
  //    With ClipRect on 31, walk stops at 31 (extent 50); removing ClipRect exposes child (120).
  update { rev, add in
    add(100, .box, SceneFlag.nativeHover, 0, 0, 544, 120, [])
    rev.clips.append(ExactSceneClipRect(node: 31, x: 0, y: 0, width: 544, height: 50))
  }
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 50))
  update { rev, _ in
    rev.removals.append(ExactSceneRemoval(table: SceneTable.cliprect.rawValue, key: 31))
  }
  precondition(snap.scrollExtentCallCount == 1, "removing ClipRect must recompute scrollExtent")
  precondition(scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 120))

  // 7. Explicit ScrollExtent added then removed on scrollA.
  update { rev, _ in
    rev.presented.append(30)
    rev.scroll_extents.append(ExactSceneScrollExtent(node: 30, width: 544, height: 500))
  }
  precondition(snap.scrollExtentCallCount == 1, "adding ScrollExtent must recompute")
  precondition(
    scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 500), "ScrollExtent add size")
  update { rev, _ in
    rev.removals.append(ExactSceneRemoval(table: SceneTable.scrollextent.rawValue, key: 30))
  }
  precondition(snap.scrollExtentCallCount == 1, "removing ScrollExtent must recompute")
  precondition(
    scrollA.flippedDoc.frame.size == CGSize(width: 544, height: 120), "ScrollExtent remove size")

  // 8. Dialog row added & removed on child 102 inside scrollB triggers extent recompute.
  update { rev, _ in
    rev.presented.append(102)
    rev.dialogs.append(ExactSceneDialog(node: 102, commanded: 1))
  }
  precondition(snap.scrollExtentCallCount >= 1, "adding Dialog must recompute")
  precondition(scrollB.flippedDoc.frame.size == CGSize(width: 544, height: 40), "Dialog add size")
  precondition(host.views[102]!.superview != nil, "a closed dialog stays where it is")
  snap.roles[102] = .menu
  update { rev, add in
    add(102, .box, SceneFlag.nativeHover, 0, 40, 544, 111, [])
    rev.dialogs.append(ExactSceneDialog(node: 102, commanded: 1))
  }
  precondition(host.views[102]!.superview == nil, "a closed menu must not be in the window")
  update { rev, add in
    add(102, .box, SceneFlag.nativeHover, 0, 40, 544, 110, [])
    rev.dialogs.append(ExactSceneDialog(node: 102, commanded: 1))
  }
  snap.roles[102] = nil
  update { rev, _ in
    rev.removals.append(ExactSceneRemoval(table: SceneTable.sheet.rawValue, key: 102))
  }
  precondition(snap.scrollExtentCallCount >= 1, "removing Dialog must recompute")
  precondition(
    scrollB.flippedDoc.frame.size == CGSize(width: 544, height: 150), "Dialog remove size")
  precondition(
    host.views[102]!.superview === scrollB.flippedDoc, "a box that is no dialog any more is placed")

  // 9. Promote row 102 from scrollB to scene roots -> scrollB MUST recompute and shrink.
  update([1, 102]) { rev, add in
    add(40, .scroll, SceneFlag.scrolls, 8, 300, 544, 200, [200])
  }
  precondition(snap.scrollExtentCallCount == 1, "promoting child to root must update old scroll")
  precondition(scrollB.flippedDoc.frame.size == CGSize(width: 544, height: 40))

  // 10. Focus retention across toggle (append/remove overlay) + #5885 attach-before-detach
  //     container swap + sibling reorder around focused control 11.
  // Toggle overlay 900 on and off.
  update { rev, add in
    add(1, .box, SceneFlag.fieldKey, 0, 0, 800, 600, [10, 20, 900])
    add(900, .box, SceneFlag.fieldKey, 200, 100, 400, 300, [])
    rev.paints[900] = cardPaint
    rev.removals.append(ExactSceneRemoval(table: SceneTable.node.rawValue, key: 102))
  }
  precondition(host.keyListeners.order == [1, 11, 21, 900], "adding key listener")
  precondition(win.firstResponder === focused, "opening overlay lost focus")

  update { rev, add in
    add(1, .box, SceneFlag.fieldKey, 0, 0, 800, 600, [10, 20])
    rev.removals.append(ExactSceneRemoval(table: SceneTable.node.rawValue, key: 900))
  }
  precondition(host.keyListeners.order == [1, 11, 21], "removing key listener")
  precondition(win.firstResponder === focused, "closing overlay lost focus")

  // Attach-before-detach (#5885): demote painted container 10 to layout-only (remove paint) while
  // mounting brand-new painted container 15 wrapping focused control 11 and sibling 12.
  update { rev, add in
    add(10, .box, 0, 0, 0, 240, 600, [15])
    rev.removals.append(ExactSceneRemoval(table: SceneTable.paint.rawValue, key: 10))
    add(15, .box, 0, 4, 4, 232, 592, [11, 12])
    rev.paints[15] = cardPaint
  }
  precondition(host.views[10] == nil && host.views[15] != nil)
  precondition(focused.superview === host.views[15], "focused control must attach to new container")
  precondition(win.firstResponder === focused, "attach-before-detach container swap lost focus")
  verifyPlacementParity("after-container-swap")

  // Sibling swap around focused control 11 inside container 15 must retain firstResponder.
  update { rev, add in
    add(15, .box, 0, 4, 4, 232, 592, [12, 11])
  }
  let box15 = host.views[15]!
  precondition(
    box15.subviews.map { ObjectIdentifier($0) }
      == [host.views[12]!, focused].map { ObjectIdentifier($0) },
    "sibling swap around focused control must reorder subviews")
  precondition(win.firstResponder === focused, "sortMacSubviews sibling swap lost focus")

  // 11. Key listener flag toggle (update) + fork branch swap.
  update { rev, add in
    add(11, .pressable, SceneFlag.pressable | SceneFlag.focusable, 8, 8, 224, 32, [])
  }
  precondition(host.keyListeners.order == [1, 21], "clearing fieldKey must drop listener")
  update { rev, add in
    add(
      11, .pressable, SceneFlag.pressable | SceneFlag.focusable | SceneFlag.fieldKey, 8, 8, 224,
      32, [])
  }
  precondition(host.keyListeners.order == [1, 11, 21], "restoring fieldKey must re-add listener")
  update { rev, add in
    add(1, .box, SceneFlag.fieldKey, 0, 0, 800, 600, [20, 10])
  }
  precondition(host.keyListeners.order == [1, 21, 11], "fork swap must reorder key listeners")
  precondition(win.firstResponder === focused, "branch swap lost focus")
  verifyPlacementParity("final")

  // Pane 20 now precedes pane 10. The field accepts requests but refuses its first one.
  update { _, add in
    let flags = SceneFlag.pressable | SceneFlag.autofocus
    add(15, .box, 0, 4, 4, 232, 592, [12, 11, 16])
    add(16, .pressable, flags, 8, 88, 120, 28, [])
    add(20, .box, 0, 240, 0, 560, 600, [22, 23, 21, 30, 40])
    add(22, .field, SceneFlag.autofocus, 140, 8, 120, 28, [])
    add(23, .pressable, flags, 272, 8, 120, 28, [])
  }
  let field = host.views[22] as! ReluctantField
  precondition(field.attempts == 1, "autofocus must try the first field in scene order")
  precondition(win.firstResponder === host.views[23], "a refusal must advance to the next control")
  precondition(host.focusEvents == [11, 23], "only successful requests may report focus")
  host.applyMacAutofocus(snap.subtree([20]), in: snap, notifyEngine: false)
  precondition(field.currentEditor() === win.firstResponder && host.focusEvents == [11, 23])

  // Direct rows keep their frames in the document while its bounds move.
  func moveRows(_ top: Float, whole: Bool = false, height: Float = 44, left: Float = 0) {
    try! host.apply(
      makeRevision(&revNum, whole: whole, roots: [40]) { rev, add in
        if whole {
          add(40, .scroll, SceneFlag.scrolls, 0, 0, 320, 200, [201, 202])
          rev.scroll_extents = [ExactSceneScrollExtent(node: 40, width: 404)]
        }
        add(201, .pressable, SceneFlag.pressable, left, top, 120, height, [])
        add(202, .box, SceneFlag.nativeHover, left, top + height, 320, 500, [])
      })
  }
  moveRows(106, whole: true)
  let list = host.views[40] as! SceneScrollView
  let button = host.views[201]!
  let row = host.views[202]!
  let local = button.frame
  list.contentView.scroll(to: CGPoint(x: 0, y: 40))
  let screen = button.accessibilityFrame()
  precondition(!screen.isEmpty)
  moveRows(98)
  precondition(button.frame == local && host.lastApplyPlacementCount == 1)
  precondition(list.contentView.bounds.minY == 40)
  precondition(list.flippedDoc.frame.height == 642)
  precondition(button.accessibilityFrame() == screen.offsetBy(dx: 0, dy: 8))
  precondition(button.convert(button.bounds, to: list).minY == 58)
  verifyPlacementParity("translated document")
  host.resnapDescendants(40, in: snap)
  precondition(button.frame == local, "resnapping lost the document translation")
  moveRows(98, height: 60)
  precondition(button.frame.height == 60 && row.convert(row.bounds, to: list).minY == 118)
  moveRows(106, height: 60)
  precondition(list.flippedDoc.bounds.origin == .zero)
  precondition(row.convert(row.bounds, to: list).minY == 126)

  // A partial move or two different deltas must leave the document alone.
  try! host.apply(
    makeRevision(&revNum, whole: false, roots: [40]) { _, add in
      add(202, .box, SceneFlag.nativeHover, 0, 170, 320, 500, [])
    })
  precondition(button.convert(button.bounds, to: list).minY == 66)
  moveRows(98, height: 60)
  precondition(list.flippedDoc.bounds.origin == .zero)
  precondition(button.convert(button.bounds, to: list).minY == 58)
  precondition(row.convert(row.bounds, to: list).minY == 118)

  // Move an 84-point margin between edges while reading below the start.
  list.contentView.scroll(to: CGPoint(x: 16, y: 40))
  let original = button.accessibilityFrame()
  let position = list.contentView.bounds.origin
  precondition(position == CGPoint(x: 16, y: 40))
  let resting = button.frame
  func hitsButton(_ x: CGFloat) -> Bool {
    list.hitTest(list.convert(CGPoint(x: x, y: 80), to: list.superview)) === button
  }
  precondition(hitsButton(24) && !hitsButton(144))
  moveRows(98, height: 60, left: 84)
  precondition(host.lastApplyPlacementCount == 1, "side clearance placed individual rows")
  precondition(button.frame == resting && list.contentView.bounds.origin == position)
  precondition(button.accessibilityFrame() == original.offsetBy(dx: 84, dy: 0))
  precondition(!hitsButton(24) && hitsButton(144))
  verifyPlacementParity("side clearance")
  moveRows(106, height: 60, left: 84)
  precondition(button.accessibilityFrame() == original.offsetBy(dx: 84, dy: -8))
  moveRows(98, height: 60)
  precondition(host.lastApplyPlacementCount == 1 && list.flippedDoc.bounds.origin == .zero)
  precondition(
    button.accessibilityFrame() == original && list.contentView.bounds.origin == position)
  precondition(hitsButton(24) && !hitsButton(144))

  // Two rows moving different distances still need their own placements.
  try! host.apply(
    makeRevision(&revNum, whole: false, roots: [40]) { _, add in
      add(201, .pressable, SceneFlag.pressable, 84, 106, 120, 60, [])
      add(202, .box, SceneFlag.nativeHover, 42, 166, 320, 500, [])
    })
  precondition(list.flippedDoc.bounds.origin == .zero)
  precondition(button.accessibilityFrame() == original.offsetBy(dx: 84, dy: -8))
  precondition(row.convert(row.bounds, to: list).minX == 26)

  // Half a sheet pixel is a whole pixel in the zoomed window.
  let priorScale = host.textScale
  let sheet = NSWindow(
    contentRect: win.frame, styleMask: [.titled], backing: .buffered, defer: false)
  let scale = sheet.backingScaleFactor
  host.textScale = 2 * scale
  host.routeOwners.mount = (40, sheet.contentView!)
  moveRows(106, whole: true)
  precondition(
    button.window === sheet && button.frame == local, "whole scene skipped retained rows")
  moveRows(106 + Float(0.5 / scale))
  precondition(list.flippedDoc.bounds.minY == 0, "fractional sheet shift moved the document")
  precondition(button.frame.minY == 106 + 1 / scale)
  moveRows(98 + Float(0.5 / scale))
  precondition(list.flippedDoc.bounds.minY == 8 && host.lastApplyPlacementCount == 1)
  precondition(button.frame.minY == 106 + 1 / scale)
  host.routeOwners.mount = nil
  host.textScale = priorScale

  // The tick and both labels move. Only one label also changes its paint.
  func labels(_ offset: Float, whole: Bool = false, paint: ExactScenePaint? = nil) {
    try! host.apply(
      makeRevision(&revNum, whole: whole, roots: [1]) { rev, add in
        if whole {
          add(1, .box, 0, 0, 0, 240, 100, [2, 3, 4])
          rev.paints[4] = cardPaint
        }
        add(2, .text, 0, offset, 0, 40, 20, [])
        add(3, .text, 0, 60, offset, 40, 20, [])
        add(4, .box, 0, offset, 24, 1, 10, [])
        if let paint {
          rev.paints[3] = paint
          rev.presented = [3]
          rev.raising = [3]
        } else if !whole && snap.paints[3] != nil {
          rev.removals.append(ExactSceneRemoval(table: SceneTable.paint.rawValue, key: 3))
        }
      })
  }
  labels(0, whole: true)
  let horizontal = host.views[2] as! SceneTextView
  let vertical = host.views[3] as! SceneTextView
  let tick = host.views[4] as! SceneBoxView
  labels(1)
  precondition(horizontal.frame.minX == 1 && vertical.frame.minY == 1)
  precondition(
    horizontal.configurations == 1 && vertical.configurations == 1,
    "moving a label configured its text again")
  labels(2, paint: cardPaint)
  labels(3)
  precondition(horizontal.frame.minX == 3 && vertical.frame.minY == 3)
  precondition(horizontal.configurations == 1 && vertical.configurations == 3)
  precondition(
    tick.frame.minX == 3 && tick.backgroundTransition.configurations == 1,
    "tick at \(tick.frame.minX) configured \(tick.backgroundTransition.configurations) times")

  try! host.apply(
    makeRevision(&revNum, whole: false, roots: [1]) { rev, _ in
      rev.transforms = [.init(node: 2)]
      rev.raising = [2]
    })
  precondition(host.lastApplyPlacementCount == 1 && horizontal.configurations == 1)
  for policy: UInt32 in [64, 0] {
    try! host.apply(
      makeRevision(&revNum, whole: false, roots: [1]) { rev, _ in
        rev.transforms = [2, 4].map { .init(node: $0, transitions: policy) }
        rev.raising = [2, 4]
      })
    precondition(tick.backgroundTransition.active == (policy != 0), "stale box transition policy")
    precondition(
      horizontal.backgroundTransition.active == (policy != 0), "stale text transition policy")
  }
  try! host.apply(
    makeRevision(&revNum, whole: false, roots: [1]) { _, add in
      add(1, .box, SceneFlag.authoredInert, 0, 0, 240, 100, [2, 3, 4])
      add(2, .text, 0, 4, 0, 40, 20, [])
    })
  precondition(horizontal.frame.minX == 4 && horizontal.axHidden && vertical.axHidden)
  precondition(vertical.configurations == 3, "inertness reconfigured a stationary label")
  checkInheritedState(host, &revNum)
  checkInertTabs(host, &revNum)
}

/// A revision names only the boxes and records that changed. The lines of the card follow both.
@MainActor
private func checkGroupedLines() {
  let win = NSWindow(
    contentRect: NSRect(x: 0, y: 0, width: 240, height: 80),
    styleMask: [.titled], backing: .buffered, defer: false)
  let host = SessionView(frame: win.contentView!.bounds)
  win.contentView = host
  host.session = Unmanaged.passUnretained(host).toOpaque()
  var revNum: UInt64 = 0
  func start(_ artwork: Float?, _ edges: [ExactSceneSite], whole: Bool = false) -> CGFloat? {
    try! host.apply(
      makeRevision(&revNum, whole: whole, roots: [1]) { rev, add in
        if whole {
          add(1, .box, 0, 0, 0, 240, 80, [2, 3])
          add(2, .box, 0, 0, 0, 240, 40, [4, 5])
          add(3, .box, 0, 0, 40, 240, 40, [])
          rev.paints[1] = uniformRounded
        }
        if let artwork {
          add(4, .box, 0, 10, 8, artwork, 24, [])
          add(5, .text, 0, 18 + artwork, 10, 212 - artwork, 20, [])
        }
        rev.sites = edges
      })
    return (host.views[1] as! SceneBoxView).groupedLines.shape?.path?.boundingBox.minX
  }
  func row(_ edges: UInt32) -> ExactSceneSite { .init(node: 2, grouped_edges: edges) }
  let title = ExactSceneSite(node: 5, grouped_edges: 1 << 31)
  let first = start(24, [row(1), .init(node: 3, grouped_edges: 1), title], whole: true)
  precondition(first == 42, "the line starts at the title: \(String(describing: first))")
  precondition(start(40, []) == 58, "the line follows the title past wider artwork")
  precondition(start(nil, [row(5)]) == nil, "a zero border alone hides the line")
  precondition(start(nil, [row(1)]) == 58, "the line comes back when the border goes")
}

@available(macOS 26, *)
@MainActor private func checkGlassMoves() {
  let frame = NSRect(x: 0, y: 0, width: 400, height: 160)
  let window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
  let host = SessionView(frame: frame)
  window.contentView = host
  host.session = Unmanaged.passUnretained(host).toOpaque()
  var revision: UInt64 = 0
  func place(_ grouped: Bool, initial: Bool = false) {
    try! host.apply(
      makeRevision(&revision, whole: initial, roots: [1]) { rev, add in
        add(2, .box, 0, 0, 0, 200, 160, grouped ? [] : [4])
        add(6, .box, 0, 200, 0, 200, 160, grouped ? [4] : [])
        guard initial else { return }
        add(1, .box, 0, 0, 0, 400, 160, [2, 6])
        add(4, .pressable, SceneFlag.pressable, 10, 10, 180, 130, [3, 5])
        add(3, .box, 0, 8, 10, 120, 30, [])
        add(5, .box, 0, 8, 60, 120, 30, [])
        rev.sites = [.init(node: 4, grouped_edges: 1 << 12)]
        for id: UInt32 in 1...6 { rev.paints[id] = uniformRounded }
      })
    window.layoutIfNeeded()
  }
  place(false, initial: true)
  let card = host.views[4] as! SceneControlView
  let pane = host.views[6] as! SceneBoxView
  let group = NSGlassEffectContainerView(frame: pane.bounds)
  pane.addSubview(group)
  pane.syncContent { group.contentView = $0 }
  let backdrop = TestBackdrop(frame: card.bounds)
  let glass = NSGlassEffectView(frame: card.bounds)
  backdrop.addSubview(glass)
  card.addSubview(backdrop, positioned: .below, relativeTo: nil)
  let children = [host.views[3]!, host.views[5]!]
  for grouped in [true, false] {
    place(grouped)
    precondition((glass.contentView != nil) == grouped, "glass membership")
    let parent = glass.contentView ?? card
    for (index, child) in children.enumerated() {
      precondition(child.window === window && child.superview === parent, "stale glass parent")
      let rect = child.convert(child.bounds, to: host)
      precondition(
        rect == NSRect(x: grouped ? 218 : 18, y: 20 + CGFloat(index) * 50, width: 120, height: 30))
    }
    if grouped {
      syncSectionIndicator(card, host.snapshot!, true)
      syncSectionIndicator(card, host.snapshot!, false)
      layoutSectionIndicator(card)
      let arrows = parent.subviews.compactMap { $0 as? NSButton }
      precondition(
        arrows.count == 1 && arrows[0].frame.maxX == card.bounds.width
          && !card.subviews.contains { $0 is NSButton }, "glass arrow")
      clearSectionIndicator(card)
      precondition(arrows[0].superview == nil)
    } else {
      precondition(glass.contentView == nil && card.subviews.first === backdrop)
    }
  }
}

MainActor.assumeIsolated {
  let app = NSApplication.shared
  app.setActivationPolicy(.prohibited)
  if #available(macOS 26, *) { checkGlassMoves() }
  checkHoverPath()
  checkDisplayNoneOwnership()
  checkHiddenContainer()
  checkHiddenScroll()
  checkRouteVisibility()
  checkBoxLayerPixelParity()
  checkKeyListenersFocusPlacementAndScrollExtent()
  checkLiveRecycleAndRetiredSubtreeLeaves()
  checkIdleTrim()
  checkOuterShadows()
  checkGroupedLines()
}

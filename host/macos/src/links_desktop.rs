//! Opt-in macOS link emitters for native form controls (`Select`/`Checkbox`/`Switch`/`Range`),
//! multi-layer `BoxShadow`, `Shortcut`s, `ContextMenu`s, `ExactApp` multi-window, ordered
//! `HostCommand`s and text selection (`LLP 1258.001` D1-D3, `LLP 1258.003` D2, `P9`).

use crate::build::SelectedPlan;
use crate::links::{bindings, hooks, optional};
use exact_apple_tool::swift_sources;
use std::fmt::Write;

pub(crate) const PICKER_VALUE: &str = include_str!("../../../apple/scene/PickerValue.swift");

pub(crate) fn emit_selection(selected: &SelectedPlan, swift: &mut String) {
    swift.push_str("@MainActor struct MacEditorData {\n  let textExport = MacTextExport()\n");
    swift_sources!(swift; selected.tier2 => ["  weak var glyphAnchor: MacGlyphTextView?\n"]);
    swift_sources!(swift; selected.editor_keys || selected.keyboard_navigation => ["  weak var delivered: NSEvent?\n"]
        else "  var delivered: NSEvent? { get { nil } set {} }\n");
    swift_sources!(swift; selected.field_selection || selected.document_selection => [
        "  let selections = MacSelections()\n}\n",
        include_str!("../swift/SelectionEvents.swift"),
        &format!("let macMeasuresRanges = {}\nlet macSelectsDocuments = {}\n",
            selected.range_frame, selected.document_selection)
    ] else "}\n@inline(__always) func refreshAppSelection(_ host: SessionView) {}\n");
    swift_sources!(swift; selected.field_selection => [include_str!("../swift/SelectionCommands.swift")]
        else "struct MacFieldSelection {\n  @inline(__always) func focus(_ host: SessionView?, _ id: UInt32, _ field: NSView, _ editor: NSTextView?) {}\n  @inline(__always) func reset() {}\n  @inline(__always) func selectionChanged() {}\n  @inline(__always) func edited() {}\n  @inline(__always) func reported(_ range: NSRange) {}\n  @inline(__always) func refresh() {}\n}\nstruct MacFieldCommandStub {\n  @inline(__always) mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32, _ edits: MacTextReplacement) -> Bool { false }\n}\ntypealias MacFieldCommand = MacFieldCommandStub\n");
    swift_sources!(swift; selected.document_selection => ["typealias MacDocumentSelection = MacSelectionWatch\n"]
        else "struct MacDocumentSelection {\n  @inline(__always) func bind(_ host: SessionView, _ id: UInt32, _ view: NSView, _ editor: NSTextView) {}\n}\n");
    swift_sources!(swift; selected.document_selection || selected.label_selection => [r#"@MainActor func clearMacDocumentSelection(_ host: SessionView) {
  guard let owner = macInputWindow(host) else { return }
"#, optional(selected.label_selection, "  if let label = host.editorData.glyphAnchor, label.window === owner { label.clearSelection() }\n"),
        optional(selected.document_selection, r#"  for case let view as SceneTextView in host.views.values {
    guard let reader = MacParagraph.reader(view), reader.selectedRange().length > 0,
      reader.window === owner else { continue }
    reader.setSelectedRange(NSRange(location: 0, length: 0))
  }
"#), r#"  NotificationCenter.default.post(name: Notification.Name("exact.documentSelectionCleared"), object: owner)
}
"#] else "@inline(__always) func clearMacDocumentSelection(_ host: SessionView) {}\n");
}

pub(crate) fn emit_live_regions(selected: &SelectedPlan, swift: &mut String) {
    if selected.live_regions {
        use exact_scene::state::{LIVEASSERTIVE, LIVEOFF, LIVEPOLITE};
        writeln!(swift, "let macLivePoliteMask: UInt32 = {LIVEPOLITE}").unwrap();
        writeln!(swift, "let macLiveAssertiveMask: UInt32 = {LIVEASSERTIVE}").unwrap();
        writeln!(swift, "let macLiveOffMask: UInt32 = {LIVEOFF}").unwrap();
    }
    swift_sources!(swift; selected.live_regions => [include_str!("../swift/LiveRegions.swift")]
        else "struct MacLiveRegions { @inline(__always) func applied(_: SessionView, _: Revision? = nil) {} }\n");
}

pub(crate) fn emit_default_focus(selected: &SelectedPlan, swift: &mut String) {
    if selected.default_focus {
        let mask = exact_scene::state::DEFAULTFOCUS;
        writeln!(swift, "let macDefaultFocusMask: UInt32 = {mask}").unwrap();
    }
    swift_sources!(swift; selected.default_focus => [include_str!("../swift/DefaultFocus.swift")]
        else "struct MacDefaultFocus { @inline(__always) func offer(_: SessionView) {} }\n");
}

pub(crate) fn emit_route_owners(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    swift_sources!(swift; selected.native_chain => [include_str!("../swift/SheetChain.swift")]
        else include_str!("../swift/PlainSheet.swift"));
    swift.push_str(include_str!("../swift/RouteOwners.swift"));
    swift_sources!(swift; selected.field => [r#"extension AppRoutePane {
  override func mouseDown(with event: NSEvent) {
    endMacFieldEdit(event)
    super.mouseDown(with: event)
  }
}
"#]);
    if !selected.route_sheets {
        return;
    }
    swift.push_str(include_str!("../swift/RoutePlacement.swift"));
    bindings! { header, swift, selected.session_prefix();
        selected.route_inspectors && selected.captured.is_some(), "ExactColumnRect", "inspector_column",
            "void *" => "private let macInspectorColumn";
    }
    let worker = selected.worker_engine && selected.route_inspectors;
    bindings! { header, swift, "exact_worker_";
        worker, "bool", "owners_released", "void *" => "private let macOwnersReleased";
        worker, "int32_t", "attach_inspector", "void *, uint64_t, ExactContentOwnerId, bool" => "let exact_session_attach_inspector";
    }
    swift_sources!(swift; !worker => ["private func macOwnersReleased(_ session: UnsafeMutableRawPointer) -> Bool { true }\n"]);
    swift_sources!(swift; selected.route_inspectors && !selected.scroll => ["@MainActor func saveMacInspectorReader(_ host: SessionView, _ id: ExactContentOwnerId) {}\n"]);
    swift_sources!(swift; selected.route_inspectors => [include_str!("../swift/Inspector.swift")]
        else include_str!("../swift/NoInspector.swift"));
}

pub(crate) fn emit_workspace_links(selected: &SelectedPlan, swift: &mut String) {
    hooks! { swift, selected.workspace_activation;
        @MainActor "activateMacListRow(_ host: SessionView, _ target: ExactSceneTarget, _ event: NSEvent?)" =>
            "if event?.clickCount == 2 { (host.workspaceStorage as? MacWorkspace)?.activateListRow(target) }";
    }
    hooks! { swift, selected.workspace || !selected.route_dividers.is_empty();
        @MainActor "syncMacWorkspace(_ host: SessionView, _ snapshot: Snapshot, _ whole: Bool, _ changed: Set<UInt32>, _ removed: [UInt32], _ revision: Revision)" =>
            ["{\n  host.routeDividers.sync(host, snapshot)\n  syncWorkspacePanes(host, snapshot, whole, changed, removed, revision)\n}"];
    }
    hooks! { swift, selected.workspace;
        @MainActor "syncWorkspacePanes(_ host: SessionView, _ snapshot: Snapshot, _ whole: Bool, _ changed: Set<UInt32>, _ removed: [UInt32], _ revision: Revision)" =>
            "(host.workspaceStorage as? MacWorkspace)?.sync(snapshot, whole: whole, changed: changed, removed: removed, revision: revision)";

        @MainActor "installMacWorkspace(_ window: ExactWindow, _ host: SessionView)" =>
            [r#"{
  let name = (window.delegate as? MacWindowRegistry)?.windowName(host.sessionId) ?? ""
  let workspace = MacWorkspace(host: host, name: name)
  host.workspaceStorage = workspace
  workspace?.install(in: window)
}"#];
        @MainActor "canCloseMacWorkspace(_ window: ExactWindow) -> Bool" =>
            "(window.sessionView?.workspaceStorage as? MacWorkspace)?.windowShouldClose(window) ?? true", "true";
        @MainActor "reviewMacQuit(_ completion: @escaping @MainActor (Bool) -> Void) -> NSApplication.TerminateReply" => [r#"{
  MacWorkspace.review(windows: NSApp.windows.compactMap { $0 as? ExactWindow }, completion: completion)
}"#], ".terminateNow";
    }
    swift_sources!(swift; !selected.workspace => ["@inline(__always) func trimMacWorkspaceCaches(_ host: SessionView) {}\n"]);
    if selected.workspace {
        use exact_scene::state::*;
        let mask = SELECTED | PRESSED;
        if selected.archive_plan.mac_table {
            let ids = serde_json::to_string(&selected.workspace_columns).unwrap();
            writeln!(swift, "let macTableIDs = {ids}").unwrap();
            writeln!(swift, "let macAscending: UInt32 = {SORTASCENDING}").unwrap();
            writeln!(swift, "let macDescending: UInt32 = {SORTDESCENDING}").unwrap();
        }
        writeln!(swift, "let macTableSelectionMask: UInt32 = {mask}").unwrap();
    }
}

pub(crate) fn emit_desktop_links(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    if selected.scroll {
        swift_sources!(swift; selected.route_inspectors => [include_str!("../swift/InspectorReader.swift")]
            else include_str!("../swift/NoInspectorReader.swift"));
    }
    let prefix = selected.session_prefix();
    swift_sources!(swift; selected.workspace || !selected.route_dividers.is_empty() => [include_str!("../swift/Dividers.swift")]);
    if !selected.route_dividers.is_empty() {
        bindings! { header, swift, prefix;
            true, "int32_t", "set_split_width", "void *, uint32_t, uint32_t" => "private let macSetSplitWidth";
        }
        swift.push_str("private let macRouteDividers: [UInt32: (CGFloat, CGFloat, CGFloat)] = [\n");
        for (route, width, min, max) in &selected.route_dividers {
            writeln!(swift, "  {route}: ({width}, {min}, {max}),").unwrap();
        }
        swift.push_str("]\n");
        swift.push_str(include_str!("../swift/RouteDivider.swift"));
    } else {
        swift.push_str(
            r#"struct AppRouteDividers {
  @inline(__always) func sync(_: SessionView, _: Snapshot) {}
  @inline(__always) func appendStops(to _: inout [NSView], in _: NSWindow) {}
  @inline(__always) func retry() {}
}
@inline(__always) func macRouteDividerCursor(_: NSView?) -> NSCursor? { nil }
@inline(__always) func isMacRouteDivider(_: NSView?) -> Bool { false }
"#,
        );
    }
    if selected.archive_plan.wakelock {
        exact_apple_tool::build::wakelock::register(prefix, header, swift);
        swift.push_str(include_str!("../../../apple/wakelock/WakeCombiner.swift"));
        swift.push_str(include_str!("../swift/Wakelock.swift"));
    } else {
        swift.push_str("@inline(__always) func syncMacWakelock(_: SessionView) {}\n@inline(__always) func closeMacWakelock(_: SessionView) {}\n");
    }
    if selected.archive_plan.sounds {
        exact_apple_tool::build::sounds::register(prefix, &selected.sound_files, header, swift);
    } else {
        swift.push_str("@inline(__always) func drainSounds(_: SessionView) {}\n@inline(__always) func closeSounds(_: SessionView) {}\n");
    }
    if selected.archive_plan.clipboard_writer {
        exact_apple_tool::build::clipboard::register(prefix, header, swift);
    } else {
        swift.push_str("func activateClipboardPopover(_: SessionView, _: NSView) {}\n");
        swift.push_str("@inline(__always) func afterClipboardWrites(_: SessionView, _ close: () -> Void) { close() }\n");
        swift.push_str("@inline(__always) func drainClipboardWrites(_: SessionView) {}\n@inline(__always) func closeClipboardWriter(_: SessionView) {}\n");
    }
    let export = selected.archive_plan.mac_text_export;
    swift_sources!(swift; export => [include_str!("../swift/TextExport.swift")] else r#"
struct MacTextExport {
  @inline(__always) func activation(_ host: SessionView) -> UInt64 { 0 }
}
struct MacExportCommand {
  @inline(__always) mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) -> Bool { false }
}
"#);
    swift_sources!(swift; selected.mouse_press || export => ["let macMouseActivation: UInt32? = SceneNativeEvent.activate.rawValue\n"]
        else "let macMouseActivation: UInt32? = nil\n");
    emit_window_page(selected, header, swift);
    emit_video_and_world_links(selected, swift);
    emit_form_control_links(selected, swift);
    emit_box_shadow_links(selected, swift);
    swift_sources!(swift; selected.archive_plan.inline_atoms => [
        include_str!("../../../apple/fonts/AtomPill.swift"),
        include_str!("../swift/AtomText.swift"),
        optional(selected.text_selection && selected.native_hints, include_str!("../swift/AtomReader.swift"))
    ]);
    swift_sources!(swift; selected.inline_paragraphs || selected.origin => [
        include_str!("../swift/InlineRuns.swift"),
        optional(
            !selected.archive_plan.inline_atoms,
            "typealias MacAtoms = Void\ntypealias MacJoinedText = String\n",
        ),
        if selected.archive_plan.markdown_runs {
            concat!(include_str!("../../../apple/scene/MarkdownWire.swift"), include_str!("../swift/MarkdownRuns.swift"))
        } else {
            "@inline(__always) func macMarkdownRuns(_: SessionView, _: Snapshot, _: UInt32, _: String, _: inout MacUpdateFonts) -> [MacMarkdownSpan] { [] }\n"
        }
    ] else r#"
struct MacInlineRuns: Hashable {
  static let enabled = false
  var joined: String? { nil }
  var hasLinks: Bool { false }
  var hasPills: Bool { false }
  init() {}
  init(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String, _ fonts: inout MacUpdateFonts) {}
  func attributed(_ style: NSParagraphStyle, _ fallback: Any, _ dark: Bool) -> NSAttributedString? { nil }
}
"#);
    swift_sources!(swift; selected.inline_pills => [include_str!("../swift/InlinePills.swift")] else r#"struct MacRunPill: Hashable { static var none: Self { Self() } }
@inline(__always) func macRunPill(_: Snapshot, _: UInt32, in outer: MacRunPill) -> MacRunPill { outer }
@inline(__always) func macPillRun(_: MacRunPill, _: NSFont) -> Any? { nil }
enum MacPillRun { static let key = NSAttributedString.Key("") }
extension SceneTextView {
  @inline(__always) func drawPills(_: MacLabel, _: NSAttributedString, _: [CTLine], _: [CGPoint],
    shortened: Bool, height: CGFloat, dark: Bool, in: CGContext) {}
}
"#);
    swift_sources!(swift; selected.hrefs && (selected.inline_paragraphs || selected.origin) => [include_str!("../swift/InlineLinks.swift")]
        else r#"struct MacInlineHits {
  @inline(__always) func link(in view: SceneTextView, at point: NSPoint) -> SceneLinkTextView? { nil }
}
extension SceneLinkTextView {
  var inlineBox: (NSView, NSRect)? { nil }
}
"#);
    swift_sources!(swift; selected.link_titles && selected.tooltips && (selected.inline_paragraphs || selected.origin) => [
        include_str!("../swift/InlineToolTips.swift")
    ] else r#"struct MacInlineToolTips {
  @inline(__always) func sync(_ view: SceneTextView) {}
  @inline(__always) static func changed(_ link: NSView) {}
  @inline(__always) func textChanged(_ view: SceneTextView) {}
}
"#);
    swift_sources!(swift; selected.text_selection && selected.native_hints => [
        include_str!("../../../apple/selection/ParagraphStorage.swift"),
        if selected.paragraph_links {
            include_str!("../../../apple/selection/ParagraphLinks.swift")
        } else {
            include_str!("../../../apple/selection/NoParagraphLinks.swift")
        },
        if selected.archive_plan.mac_paragraph_menus {
            include_str!("../swift/ParagraphMenu.swift")
        } else if selected.hover {
            r#"@MainActor class MacParagraphBase: NSTextView {
  private(set) var node: UInt32 = 0
  func bindOwner(_ host: SessionView, _ id: UInt32) { node = id }
}
"#
        } else {
            "typealias MacParagraphBase = NSTextView\nextension MacParagraph { @inline(__always) func bindOwner(_ host: SessionView, _ id: UInt32) {} }\n"
        },
        include_str!("../swift/SelectableParagraph.swift")
    ] else r#"
@MainActor enum MacParagraph {
  @inline(__always) static func display(_ reader:NSTextView, _ text:NSAttributedString) {}
  @inline(__always) static func reader(_ view: SceneTextView) -> NSTextView? { nil }
  @inline(__always) static func isReader(_ view: NSView) -> Bool { false }
  @inline(__always) static func configure(_ host: SessionView, _ view: SceneTextView, _ snapshot: Snapshot, _ id: UInt32, _ enabled: Bool, _ pointerNone: Bool) {}
}
"#);
    swift_sources!(swift; selected.gradient && selected.native_hints => [
        include_str!("../../../apple/gradient/NativeGradient.swift"),
        optional(selected.archive_plan.background_layers, include_str!("../../../apple/gradient/BackgroundLayers.swift"))
    ]
        else r#"
struct NativeGradient {
  @inline(__always) static func current(_ view: AnyObject) -> NativeGradient? { nil }
  @inline(__always) static func clear(_ view: AnyObject) {}
  @inline(__always) static func configure(_ view: AnyObject, _ snapshot: Snapshot, _ id: UInt32) {}
  @inline(__always) func paint(_ owner: CALayer, dark: Bool) {}
}
"#);
    swift_sources!(swift; selected.share => [
        include_str!("../../../apple/swift/ShareRequest.swift"),
        include_str!("../swift/Share.swift"),
        optional(selected.nav_chrome, include_str!("../swift/ShareToolbar.swift")),
        if selected.archive_plan.share_html {
            include_str!("../../../apple/excerpt/Excerpt.swift")
        } else {
            include_str!("../../../apple/excerpt/Plain.swift")
        }
    ] else r#"
struct MacShare {
  @inline(__always) static var anchorsItems: Bool { false }
  @inline(__always) func apply(_: SessionView, _: UInt32, _: UInt32) {}
}
"#);
    swift_sources!(swift; selected.fades => [
        exact_scene::MOTION_SWIFT,
        include_str!("../../../apple/motion/KeyframeTracks.swift"),
        include_str!("../swift/Fades.swift")
    ] else r#"
struct MacFades {
  @inline(__always) func scale(_ id: UInt32, at time: Double? = nil, resting: CGFloat) -> CGFloat? { nil }
  @inline(__always) func compact(floor: Int) {}
  @inline(__always) func retire(_ host: SessionView, _ snapshot: Snapshot, _ removed: [UInt32], _ whole: Bool, _ recycled: (UInt32) -> Bool) {}
  @inline(__always) func apply(_ host: SessionView, _ snapshot: Snapshot, _ updates: [UInt32]) {}
}
"#);
    swift_sources!(swift; selected.transform => [include_str!("../swift/Transform.swift")]
        else r#"
extension Revision { var macTransformNodes: EmptyCollection<(UInt32, Bool)> { .init() } }
@inline(__always) func macScaleCollapsed(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
@MainActor @inline(__always) func placeMacView(_ view: NSView, _ frame: CGRect, _ id: UInt32, _ snapshot: Snapshot) -> Bool {
  guard view.frame != frame else { return false }
  view.frame = frame
  return true
}
"#);
    let worker_layout = selected.layout_transitions && selected.worker_engine;
    swift_sources!(header; worker_layout => ["bool exact_worker_frame_resized(void *);\n"]);
    swift_sources! { swift;
        worker_layout => [r#"
@MainActor struct MacLayoutViewport {
  static let enabled = true
  func changed(_ host: SessionView) -> Bool {
    host.placementScale != host.textScale || (host.session.map(exact_worker_frame_resized) ?? false)
  }
}
"#];
        selected.layout_transitions && !worker_layout => [include_str!("../swift/LayoutViewport.swift")];
        !selected.layout_transitions => [r#"
struct MacLayoutViewport {
  static let enabled = false
  @inline(__always) func changed(_ host: SessionView) -> Bool { false }
}
"#];
    }
    swift_sources!(swift; selected.transitions => [
        optional(selected.scale_keyframes, "struct MacScaleSample { let value: CGFloat? }\n"),
        optional(!selected.scale_keyframes, r#"struct MacScaleSample {
  init(value: CGFloat?) {}
  var value: CGFloat? { nil }
}
"#),
        include_str!("../../../apple/transform/TransitionTiming.swift"),
        include_str!("../swift/Transitions.swift")
    ] else r#"
struct MacBackground {
  @inline(__always) mutating func configure(_ snapshot: Snapshot, _ node: ExactSceneNode) {}
  @inline(__always) mutating func reset() {}
  @inline(__always) func detach() {}
  var active: Bool { false }
  @inline(__always) func painted(_ layer: CALayer) {}
}
struct MacTransitions {
  @inline(__always) init(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) {}
  @inline(__always) mutating func placing(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) {}
  @inline(__always) func apply(_ host: SessionView, _ snapshot: Snapshot) {}
  @inline(__always) static func reset(_ view: NSView) {}
  @inline(__always) static func settleScale(_ view: NSView) {}
  @inline(__always) static func recentreTurn(_ view: NSView) {}
}
"#);
    emit_shortcut_and_context_menu_links(selected, swift);
    emit_window_links(selected, header, swift);
}

fn emit_window_page(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    // An Origin presentation is not a Core or worker session. It has no page entry.
    if !selected.window_page || selected.origin {
        swift.push_str(
            r#"
struct MacWindowPage {
  @inline(__always) func observe(_ host: SessionView) {}
  @inline(__always) func stop() {}
}
@inline(__always) func publishWindowPage(_ host: SessionView) {}
"#,
        );
        return;
    }
    let prefix = selected.mac_prefix();
    let args = "void *, bool, bool, bool, uint16_t";
    writeln!(header, "int32_t {prefix}window_page({args});").unwrap();
    swift.push_str(include_str!("../swift/WindowPage.swift"));
    write!(
        swift,
        r#"
@MainActor func publishWindowPage(_ host: SessionView) {{
  guard !host.retired else {{ return }}
  let page = host.windowPage.sample(host)
  guard let raw = host.session, page != host.windowPage.sent else {{ return }}
  let status = {prefix}window_page(raw, page.focused, page.hidden, page.kept, page.restores)
  if status > 0 {{ host.windowPage.sent = page }}
  if status < 0 {{
    // Retry only the current sample. A later restore supersedes an earlier hide.
    DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(8)) {{ [weak host] in
      guard let host, !host.retired, host.windowPage.sample(host) == page else {{ return }}
      publishWindowPage(host)
    }}
  }} else if status == 0 {{
    host.presentRefusal(host.sessionError())
  }} else if !macCoreOffMain {{
    // A key change can arrive inside take() while installing a child window.
    DispatchQueue.main.async {{ [weak host] in host?.take() }}
  }}
}}
"#
    )
    .unwrap();
}

fn emit_video_and_world_links(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.video_controls => [
        "func presentMacVideoControls(_ view: SceneVideoView, _ shown: Bool) { view.presentPlaybackControls(shown) }\n"
    ] else r#"@inline(__always) func macVideoKeyView(_ view: NSView) -> NSView? { nil }
@inline(__always) func macVideoBlocksFocus(_ responder: NSResponder?) -> Bool { false }
"#);
    swift_sources!(swift; selected.video && !selected.video_controls => ["@inline(__always) func presentMacVideoControls(_ view: SceneVideoView, _ shown: Bool) {}\n"]);
    swift_sources!(swift; selected.video_seeks => [include_str!("../swift/VideoSeek.swift")] else r#"
struct MacVideoSeek {
  @inline(__always) func apply(_ host: SessionView, _ kind: UInt32, _ word: UInt32) {}
}
"#);
    hooks! { swift, selected.video;
        @inline(__always) "isVideoSceneKind(_ kind: UInt32) -> Bool" => ["{ kind == SceneKind.video.rawValue }"], "false";
        "makeMacVideoView(_ id: UInt32) -> NSView" =>
            ["{ SceneVideoView(nodeId: id, frame: .zero) }"], "SceneBoxView(nodeId: id, frame: .zero)";
        "isMacVideoView(_ view: NSView) -> Bool" => ["{ view is SceneVideoView }"], "false";
        "retireMacVideo(_ view: NSView)" => "(view as? SceneVideoView)?.stopPlayback()";
        "closeMacVideos(_ host: SessionView)" =>
            "for case let view as SceneVideoView in host.views.values { view.stopPlayback() }";
        "resetRecycledMacVideo(_ view: NSView, newId: UInt32)" =>
            "(view as? SceneVideoView)?.resetForRecycle(newId: newId)";
        "configureMacVideoView(_ view: NSView, _ host: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ testId: String?, _ disabled: Bool, _ pointerNone: Bool) -> Bool" => [r#"{
  guard let vid = view as? SceneVideoView else { return false }
  let previous = vid.controls
  let focused = previous.map { (view.window?.firstResponder as? NSView)?.isDescendant(of: $0) == true } ?? false
  let enabledChanged = vid.disabled != disabled
  vid.disabled = disabled
  if focused && disabled { view.window?.makeFirstResponder(nil) }
  vid.pointerNone = pointerNone
  let row: ExactSceneVideoMedia? = snapshot.row(id, .videomedia)
  let src = row == nil ? "" : stringBytes {
    exact_snapshot_side_text(snapshot.raw, SceneTable.videomedia.rawValue, UInt64(id), $0)
  }
  let paint: ExactScenePaint? = snapshot.row(id, .paint)
  vid.axHidden = snapshot.isAccessibilityHidden(id)
  vid.configure(
    source: src, flags: row?.flags ?? 1, fit: row?.fit ?? 0, label: snapshot.name(id), paint: paint,
    volume: row?.volume ?? 1, rate: row?.rate ?? 1, position: row?.position ?? -1)
  if enabledChanged || previous !== vid.controls {
    host.keyViewLoopDirty = true
    if focused { host.restoreRootResponder() }
  }
  vid.setAccessibilityIdentifier(testId ?? "")
  return true
}"#], "false";
        "prepareMacVideoSnapshot(_ view: NSView)" => "(view as? SceneVideoView)?.prepareForSnapshot()";
    }

    swift_sources!(swift; selected.worlds => [&selected.world_selector]);
    hooks! { swift, selected.worlds;
        @inline(__always) "isWorldSceneKind(_ kind: UInt32) -> Bool" => ["{ kind == SceneKind.canvas.rawValue }"], "false";
        @MainActor "makeMacWorldView() -> NSView" =>
            ["{ MacWorldView(frame: .zero) }"], "SceneBoxView(nodeId: 0, frame: .zero)";
        @MainActor "isMacWorldView(_ view: NSView) -> Bool" => ["{ view is MacWorldView }"], "false";
        @MainActor "configureMacWorldView(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView, _ testId: String?) -> Bool" => [r#"{
  guard let wv = view as? MacWorldView else { return false }
  if wv.onRecord == nil {
    guard let surface = worldSurface(snapshot.row(id, .site)) else {
      NSLog("Exact world refusal: missing canvas surface for node %u", id)
      return true
    }
    wv.surfaceName = surface
    wv.onRecord = { [weak host] json in
      guard let host, let s = host.session else { return }
      let ok = Array(surface.utf8).withUnsafeBufferPointer { np in
        Array(json.utf8).withUnsafeBufferPointer { jp in
          exact_session_set_surface_record(s, np.baseAddress, np.count, jp.baseAddress, jp.count)
        }
      }
      if ok { host.take() }
    }
    wv.onRefusal = { msg in fputs("exact-macos world refusal: \(msg)\n", stderr) }
  }
  if wv.window != nil { wv.mountIfNeeded() }
  if let testId { wv.setAccessibilityIdentifier(testId) }
  return true
}"#], "false";
        @MainActor "drainMacWorldCommands(_ host: SessionView)" => [r#"{
  guard let s = host.session else { return }
  while true {
    var tPtr: UnsafePointer<UInt8>?
    var mPtr: UnsafePointer<UInt8>?
    var tLen = 0
    var mLen = 0
    if !exact_session_take_surface_message(s, &tPtr, &tLen, &mPtr, &mLen) { break }
    let target = tPtr.map { String(decoding: UnsafeBufferPointer(start: $0, count: tLen), as: UTF8.self) } ?? "world"
    let msg = mPtr.map { String(decoding: UnsafeBufferPointer(start: $0, count: mLen), as: UTF8.self) } ?? ""
    for v in host.views.values {
      if let wv = v as? MacWorldView, wv.surfaceName == target {
        wv.sendCommand(msg)
      }
    }
  }
}"#];
        @MainActor "closeMacWorldViews(_ host: SessionView)" => [r#"{
  for v in host.views.values {
    (v as? MacWorldView)?.closeHandle()
  }
}"#];
        @MainActor "forwardMacWorldKey(_ host: SessionView, event: NSEvent, down: Bool) -> Bool" => [r#"{
  for v in host.views.values {
    if let wv = v as? MacWorldView, !wv.isHiddenOrHasHiddenAncestor, wv.sendKeyEvent(event, down: down) {
      return true
    }
  }
  return false
}"#], "false";
        @MainActor "macWorldsMounted(_ host: SessionView) -> Bool" =>
            "host.views.values.contains { $0 is MacWorldView }", "false";
    }
    if selected.worlds {
        hooks! { swift, selected.archive_plan.development;
            @MainActor "enableMacWorldSnapshot(_ handle: OpaquePointer, offscreenProbe: Bool)" =>
                "exact_world_enable_snapshot(handle, offscreenProbe)";
            @MainActor "readMacWorldSnapshot(_ handle: OpaquePointer, _ outW: UnsafeMutablePointer<UInt32>, _ outH: UnsafeMutablePointer<UInt32>, _ outGen: UnsafeMutablePointer<UInt64>, _ buf: UnsafeMutablePointer<UInt8>?, _ cap: Int) -> Int" =>
                "exact_world_take_snapshot(handle, outW, outH, outGen, buf, cap)", "0";
        }
    }
    hooks! { swift, selected.worlds && selected.archive_plan.development;
        @MainActor "macWorldsPendingSnapshot(_ host: SessionView) -> Bool" => [r#"{
  for v in host.views.values {
    if let wv = v as? MacWorldView, !wv.isHiddenOrHasHiddenAncestor, wv.snapshotGeneration() == 0 {
      return true
    }
  }
  return false
}"#], "false";
        @MainActor "prepareMacWorldSnapshot(_ view: NSView) -> Bool" =>
            "(view as? MacWorldView)?.installSnapshotStillLayer() ?? false", "false";
        @MainActor "cleanupMacWorldSnapshot(_ view: NSView)" => "(view as? MacWorldView)?.removeSnapshotStillLayer()";
        @inline(__always) "macWorldSnapshotSupported() -> Bool" => ["{ true }"], "false";
    }
}

fn emit_form_control_links(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.archive_plan.select_control => [r#"let macTracksSelectPicks = macCoreOffMain
typealias MacSelectPicks = Set<UInt32>

extension SessionView {
  func finishSelectPicks() {
    guard !selectPicks.isEmpty, let snapshot else { return }
    for id in selectPicks {
      if let node = snapshot.node(id), !macFieldSettled(self, node) { continue }
      selectPicks.remove(id)
      (views[id] as? SceneSelectView)?.updateChoices(snapshot)
    }
  }
}
"#] else r#"let macTracksSelectPicks = false
struct MacSelectPicks {
  @inline(__always) func contains(_: UInt32) -> Bool { false }
  @inline(__always) func insert(_: UInt32) {}
}
extension SessionView { @inline(__always) func finishSelectPicks() {} }
"#);
    if selected.form_controls && selected.native_hints {
        swift_sources! { swift;
            selected.archive_plan.control_label => [include_str!("../swift/ControlLabel.swift")];
            selected.archive_plan.date_picker => [PICKER_VALUE];
            selected.day_picker => [
                include_str!("../swift/MacDatePicker.swift"),
                "extension MacDatePicker: MacFormControl {}\n"
            ];
            selected.time_picker => [
                include_str!("../swift/MacTimePicker.swift"),
                "extension MacTimePicker: MacFormControl {}\n"
            ];
            selected.archive_plan.live_options => [include_str!("../swift/LiveOptions.swift")];
        }
        let checked = exact_scene::state::CHECKED;
        writeln!(swift, "let macFormCheckedMask: UInt32 = {checked}").unwrap();
        let node = "nodeId: id";
        let frame = "frame: .zero";
        let select = if selected.archive_plan.live_options {
            "LiveSelectView"
        } else {
            "SceneSelectView"
        };
        let controls = [
            (true, "select", select, node),
            (true, "checkbox", "SceneCheckboxView", node),
            (true, "switch", "SceneSwitchView", node),
            (true, "range", "SceneRangeView", node),
            (selected.day_picker, "date", "MacDatePicker", frame),
            (selected.time_picker, "time", "MacTimePicker", frame),
        ]
        .into_iter()
        .filter(|row| row.0);
        swift.push_str("@inline(__always) func isFormControlSceneKind(_ kind: UInt32) -> Bool {\n");
        for (index, (_, kind, _, _)) in controls.clone().enumerate() {
            let prefix = if index == 0 { "  " } else { "    || " };
            writeln!(swift, "{prefix}kind == SceneKind.{kind}.rawValue").unwrap();
        }
        swift.push_str(
            r#"}
@MainActor func macFormControlView(_ kind: UInt32, _ old: NSView?, _ id: UInt32, _ scene: Snapshot) -> NSView? {
  switch kind {
"#,
        );
        swift_sources! { swift;
            selected.archive_plan.control_label => [r#"  case SceneKind.box.rawValue where (scene.row(id, .formcontrol) as ExactSceneFormControl?) != nil:
    return old as? MacControlLabel ?? MacControlLabel(nodeId: id, frame: .zero)
"#];
            selected.search_controls => [r#"  case SceneKind.select.rawValue where (scene.row(id, .formcontrol) as ExactSceneFormControl?)?.flags == 256:
    return old as? MacSearchScopes ?? MacSearchScopes()
"#];
        }
        for (_, kind, view, args) in controls {
            let case = format_args!("  case SceneKind.{kind}.rawValue");
            writeln!(swift, "{case}: return old as? {view} ?? {view}({args})").unwrap();
        }
        swift.push_str("  default: return nil\n  }\n}\n");
    } else {
        swift.push_str(
            r#"@inline(__always) func isFormControlSceneKind(_ kind: UInt32) -> Bool { false }
@inline(__always) func macFormControlView(_ kind: UInt32, _ old: NSView?, _ id: UInt32, _ scene: Snapshot) -> NSView? { nil }
@inline(__always) func macFormControlNodeId(_ view: NSView) -> UInt32? { nil }
@inline(__always) func macFocusTargetView(_ view: NSView) -> NSView { (view as? NSScrollView)?.documentView ?? view }
@inline(__always) func resetRecycledMacFormControl(_ view: NSView, newId: UInt32) {}
@inline(__always) func scriptMacSelectControl(_ view: NSView, _ value: String) -> Bool { false }
@inline(__always) func scriptMacToggleControl(_ view: NSView) -> Bool { false }
@inline(__always) func scriptMacRangeControl(_ view: NSView, _ value: String) -> Bool { false }
@inline(__always) func configureMacFormControlView(
  _ view: NSView, _ id: UInt32, _ node: ExactSceneNode, _ snapshot: Snapshot, _ host: SessionView,
  _ disabled: Bool, _ inert: Bool, _ testId: String?
) -> Bool { false }
"#,
        );
    }
}

fn emit_box_shadow_links(selected: &SelectedPlan, swift: &mut String) {
    let shadow = selected.box_shadow && selected.native_hints;
    swift_sources!(swift; shadow => [r#"@MainActor private func macBoxShadowHost(_ host: SessionView) -> MacBoxShadowHost {
  if let existing = host.boxShadowHostStorage as? MacBoxShadowHost { return existing }
  let created = MacBoxShadowHost()
  host.boxShadowHostStorage = created
  return created
}
"#]);
    hooks! { swift, shadow;
        @MainActor "applyAppBoxShadow(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView)" =>
            "macBoxShadowHost(host).sync(view, id, snapshot, host)";
        @MainActor "retireAppBoxShadow(_ host: SessionView, _ id: UInt32)" =>
            "(host.boxShadowHostStorage as? MacBoxShadowHost)?.retire(id)";
        @MainActor "appOuterShadowCarriers(_ host: SessionView, _ id: UInt32) -> [NSView]" =>
            "(host.boxShadowHostStorage as? MacBoxShadowHost)?.outerCarriers(for: id) ?? []", "[]";
    }
}

fn emit_shortcut_and_context_menu_links(selected: &SelectedPlan, swift: &mut String) {
    hooks! { swift, selected.has_menu_host() && selected.native_hints;
        "appMenuAllowsBack(_ host: SessionView) -> Bool" =>
            "(host.menuHostStorage as? MacMenuHost)?.allowsBack ?? true", "true";
        "dispatchAppMenuKeyEquivalent(_ host: SessionView, _ event: NSEvent) -> Bool" =>
            "(host.menuHostStorage as? MacMenuHost)?.dispatchKeyEquivalent(event) ?? false", "false";
        "dispatchAppShortcutSpec(_ host: SessionView, _ spec: String) -> Bool" => [r#"{
  guard let menus = host.menuHostStorage as? MacMenuHost, let chord = MacKeyChord.parse(spec)
  else { return false }
  return menus.dispatchShortcut(chord)
}"#], "false";
    }

    hooks! { swift, selected.archive_plan.mac_paragraph_menus;
        "appContextHandler(_ scene: Snapshot, _ owner: UInt32?, _ listener: UInt32?) -> UInt32?" => [r#"{
  if let owner, let listener, listener != owner, let node = scene.node(owner),
    node.flags & SceneFlag.nativeContextMenu == 0,
    let text: ExactSceneText = scene.row(listener, .text), text.selectable != 0
  {
    return listener
  }
  return owner ?? listener
}"#], "owner ?? listener";
    }
    hooks! { swift, selected.context_menus && selected.native_hints;
        "snapshotContextMenuTarget(_ snapshot: Snapshot, _ id: UInt32) -> UInt32?" => [r#"{
  let row: ExactSceneContextMenu? = snapshot.row(id, .contextmenu)
  return row.map(\.target)
}"#], "nil";
        "appContextTarget(_ snapshot: Snapshot, _ node: ExactSceneNode) -> Bool" =>
            "node.flags & SceneFlag.nativeContextMenu != 0 || snapshotContextMenuTarget(snapshot, node.node) != nil", "false";
        "appContextHit(_ host: SessionView, _ point: NSPoint) -> NSView?" => [r#"{
  guard let menus = host.menuHostStorage as? MacMenuHost else { return nil }
  menus.locatingOwner = true
  defer { menus.locatingOwner = false }
  return host.contentHit(at: point)
}"#], "nil";
        "appContextClick(_ box: SceneBoxView) -> Bool" => [r#"{
  NSApp.currentEvent?.type == .rightMouseDown
    || (box.enclosingSessionView()?.menuHostStorage as? MacMenuHost)?.locatingOwner == true
}"#], "false";
        "requestAppContextMenu(_ host: SessionView, _ id: UInt32, _ point: NSPoint, _ event: NSEvent?) -> Bool" =>
            "(host.menuHostStorage as? MacMenuHost)?.requestMenu(for: id, at: point, event) ?? false", "false";
    }
    hooks! { swift, selected.native_hints && (selected.context_menus || selected.external_links);
        // An NSTextView, a selectable paragraph too, asks for its menu itself.
        "appControlClick(_ host: SessionView, _ event: NSEvent, _ window: NSWindow) -> Bool" => [r#"{
  event.type == .leftMouseDown && event.modifierFlags.contains(.control)
    && window === host.window && host.activePointerRoot(in: window) != nil
    && !(host.contentHit(at: event.locationInWindow) is NSTextView)
}"#], "false";
    }
    hooks! { swift, selected.text_menus && selected.native_hints;
        "appContextText(_ host: SessionView, _ view: NSView) -> UInt32?" => [r#"{
  guard view is SceneTextView || isMacGlyphTextView(view), let scene = host.snapshot,
    let id = host.views.first(where: { $0.value === view })?.key, let node = scene.node(id),
    !scene.inert(id), appContextTarget(scene, node),
    snapshotEffectRow(scene, id)?.interactive != 0
  else { return nil }
  return id
}"#], "nil";
        "appContextTextHit(_ text: SceneTextView, _ point: NSPoint) -> Bool" => [r#"{
  guard !text.isHidden, text.frame.contains(point),
    let host = sequence(first: text as NSView, next: \.superview).lazy.compactMap({
      ($0 as? SceneBoxView)?.enclosingSessionView() ?? $0 as? SessionView
    }).first, (host.menuHostStorage as? MacMenuHost)?.locatingOwner == true
  else { return false }
  return appContextText(host, text) != nil
}"#], "false";
    }
    hooks! { swift, selected.character_ranges && selected.tier2;
        "macGlyphCharacter(_ view: NSView, _ point: CGPoint) -> NSRange?" =>
            "(view as? MacGlyphTextView)?.document.character(at: point)", "nil";
    }
    if !selected.character_ranges {
        swift.push_str("@inline(__always) func macCharacterRange(_ view: NSView?, _ location: NSPoint?) -> String { \"\" }\n");
    }
    hooks! { swift, selected.collects_menu_rows();
        "macSubmenu(_ snapshot: Snapshot, _ id: UInt32) -> UInt32?" => [r#"{
  guard let inv: ExactSceneInvocation = snapshot.row(id, .invocation),
    inv.command == 4 || inv.command == 6, snapshot.role(inv.target) == .menu
  else { return nil }
  return inv.target
}"#], "nil";
        r#"collectAppContextMenuItems(
  _ snapshot: Snapshot, _ menuId: UInt32, submenus: Bool = false
) -> [(title: String, nodeId: UInt32, enabled: Bool, destructive: Bool, checked: Bool)]"# => [r#"{
  var items: [(title: String, nodeId: UInt32, enabled: Bool, destructive: Bool, checked: Bool)] = []
  let nodes = snapshot.subtree([menuId])
  // A submenu can be authored inside the menu that opens it.
  var nested = submenus ? Set(nodes.compactMap { macSubmenu(snapshot, $0) }) : []
  for sub in nodes where sub != menuId {
    let parent = UInt32(exactly: snapshot.parent(sub))
    if nested.contains(sub) || parent.map({ $0 != menuId && nested.contains($0) }) == true {
      nested.insert(sub)
      continue
    }
    guard let sn = snapshot.node(sub) else { continue }
    let role = snapshot.role(sub)
    let part: ExactSceneDialogPart? = snapshot.row(sub, .dialogpart)
    if role == .separator {
      items.append((title: "-", nodeId: 0, enabled: false, destructive: false, checked: false))
      continue
    }
    guard part?.part == 4 || role == .menuitem || role == .menuitemcheckbox || role == .menuitemradio else { continue }
    let label = snapshot.name(sub).isEmpty ? snapshot.text(sub) : snapshot.name(sub)
    let authored: ExactSceneAuthored? = snapshot.row(sub, .authored)
    items.append((
      title: label.isEmpty ? "Action" : label, nodeId: sub,
      enabled: (sn.flags & SceneFlag.disabled) == 0 && !snapshot.inert(sub),
      destructive: (part?.style ?? 0) == 2,
      checked: ((authored?.state ?? 0) & macChoiceMask) != 0))
  }
  return items
}"#], "[]";
    }
}

fn emit_window_links(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    swift_sources!(swift; selected.window_commands => [include_str!("../swift/WindowCommands.swift")]
        else "@inline(__always) func applyMacWindowCommand(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) {}\n");
    let retains_window = selected.account.is_some()
        || selected.keep_running
        || selected.status_items
        || selected.accessory;
    // A constant lets a release drop the menu bar an accessory never installs.
    swift_sources!(swift; selected.accessory && selected.archive_plan.development => ["let macAccessory = Bundle.main.object(forInfoDictionaryKey: \"LSUIElement\") as? Bool == true\n"]
        else if selected.accessory { "let macAccessory = true\n" } else { "let macAccessory = false\n" });
    swift_sources!(swift; retains_window => [include_str!("../swift/KeptWindow.swift")]
        else r#"struct MacKeptWindow {
  var active: Bool { false }
  var restores: UInt16 { 0 }
}
@inline(__always) func settleMacAccessory(_ host: SessionView) {}
@inline(__always) func hideMacWindowIfKept(_ window: ExactWindow) -> Bool { false }
@inline(__always) func clearMacReopen(_ window: ExactWindow) {}
"#);
    let has_registry = selected.has_window_registry();
    let install = optional(retains_window, "win.delegate = app");
    swift_sources!(swift; has_registry => [r#"func registerAppWindow(_ app: ExactMacAppDelegate, _ win: ExactWindow, sessionId: UInt64 = 1) {
  let reg = (app.windowRegistryStorage as? MacWindowRegistry) ?? MacWindowRegistry()
  reg.appHandle = app.appHandle
  app.windowRegistryStorage = reg
  _ = reg.register(win, sessionId: sessionId)
}
"#] else &format!(r#"@inline(__always) func registerAppWindow(_ app: ExactMacAppDelegate, _ win: ExactWindow, sessionId: UInt64 = 1) {{ {install} }}
"#));
    hooks! { swift, has_registry;
        "applyAppSchemeToRegistry(_ app: ExactMacAppDelegate, _ scheme: UInt8) -> Bool" => [r#"{
  guard let reg = app.windowRegistryStorage as? MacWindowRegistry else { return false }
  reg.applyAppSchemeToAllWindows(scheme)
  return true
}"#], "false";
        "appLiveWindowCount(_ app: ExactMacAppDelegate?) -> Int" =>
            "(app?.windowRegistryStorage as? MacWindowRegistry)?.liveCount ?? 1", "1";
    }

    // A child can save its initial viewport. Defer both the URL and the default route.
    let opens = !selected.worker_engine && !selected.viewport;
    writeln!(swift, "let macWindowOpensAtCreation = {opens}").unwrap();
    let windows = selected.multi_window && !selected.origin;
    if windows && selected.protocol_handlers {
        header.push_str(
            "typedef struct { uint64_t id; const char *opening; } ExactWindowCandidate;\n\
             bool exact_app_protocol_window(void *, const uint8_t *, size_t, const ExactWindowCandidate *, size_t, uint64_t *);\n",
        );
        swift.push_str(include_str!("../swift/ProtocolOpens.swift"));
        swift_sources!(header; selected.worker_engine => [
            "int32_t exact_worker_protocol_open(void *, const uint8_t *, size_t, uint64_t *);\n",
            "void *exact_worker_take_protocol(void *, uint64_t *, bool *);\n"
        ]);
        swift_sources!(swift; selected.worker_engine => [r#"extension AppProtocolOpens {
  func send(_ session: UnsafeMutableRawPointer, _ url: String) -> Bool {
    Array(url.utf8).withUnsafeBufferPointer {
      exact_worker_protocol_open(session, $0.baseAddress, $0.count, &waiting) != 0
    }
  }
  func take(_ session: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? {
    if waiting == 0 { return exact_session_take(session) }
    return exact_worker_take_protocol(session, &waiting, &accepted)
  }
}
"#] else r#"extension AppProtocolOpens {
  func send(_ session: UnsafeMutableRawPointer, _ url: String) -> Bool {
    accepted = Array(url.utf8).withUnsafeBufferPointer {
      exact_session_open(session, $0.baseAddress, $0.count)
    }
    return true
  }
  func take(_ session: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? {
    exact_session_take(session)
  }
}
"#);
    } else {
        swift.push_str(
            r#"struct AppProtocolOpens {
  @inline(__always) func finish(_ host: SessionView) {}
  @inline(__always) func take(_ session: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? {
    exact_session_take(session)
  }
}
@MainActor func openMacProtocol(_ app: ExactMacAppDelegate, _ route: String) {
  let views = NSApp.windows.compactMap { ($0 as? ExactWindow)?.sessionView }
  guard let view = views.first(where: { $0.isPrimaryWindow && !$0.retired }),
    let session = view.session else { return }
  let opened = Array(route.utf8).withUnsafeBufferPointer {
    exact_session_open(session, $0.baseAddress, $0.count)
  }
  if opened { view.take() }
}
"#,
        );
    }
    hooks! { swift, windows;
        "closeAuxiliarySessions(_ app: ExactMacAppDelegate)" =>
            "(app.windowRegistryStorage as? MacWindowRegistry)?.teardownAuxiliarySessions()";
        "createMacExactApp(_ planData: Data) -> UnsafeMutableRawPointer?" =>
            "withDecodedPlanBytes(planData) { exact_app_create($0.baseAddress, $0.count) }", "nil";
        "destroyMacExactApp(_ app: UnsafeMutableRawPointer)" => "exact_app_destroy(app)";
        "findAppWindowByTarget(_ app: UnsafeMutableRawPointer?, _ targetId: String) -> UInt64" => [r#"{
  guard let app else { return 0 }
  return Array(targetId.utf8).withUnsafeBufferPointer {
    exact_app_find_window_by_target(app, $0.baseAddress, $0.count)
  }
}"#], "0";
    }
    if windows {
        swift_sources!(header; selected.window_name => ["void *exact_app_for_window(void *, const uint8_t *, size_t);\n"]);
        swift_sources! { swift;
            !selected.worker_engine => [r#"private final class MacWindowWakeBox {
  weak var view: SessionView?
  init(_ view: SessionView) { self.view = view }
}
"#];
            true => [r#"func createAppSessionInApp(
  _ host: SessionView, _ owner: UnsafeMutableRawPointer, _ id: UInt64,
  _ primary: Bool, _ rooted: Bool, _ w: Float, _ h: Float, _ font: Float, _ url: String
) -> UnsafeMutableRawPointer? {
"#];
            selected.window_name => [r#"  guard let delegate = NSApp.delegate as? ExactMacAppDelegate,
    let registry = delegate.windowRegistryStorage as? MacWindowRegistry else { return nil }
  let launch = primary ? nil : Array(registry.windowName(id).utf8).withUnsafeBufferPointer {
    exact_app_for_window(owner, $0.baseAddress, $0.count)
  }
  guard primary || launch != nil else { return nil }
  defer { if let launch { exact_app_destroy(launch) } }
  let app = launch ?? owner
"#] else "  let app = owner\n";
        }
        let intent = if selected.worker_engine {
            header.push_str("void *exact_worker_create_mac_window(void *, uint64_t, bool, bool, float, float, float, void *, ExactWorkerCtxCreate, ExactWorkerCtxDrop, ExactWorkerStyledMeasure);\n");
            header.push_str("uint32_t exact_worker_take_window_intent(void *, const uint8_t **, size_t *, const uint8_t **, size_t *, bool *, uint64_t *);\n");
            let fonts = if selected.worker_needs_faces() {
                "Unmanaged.passRetained(makeMacFontSeed()).toOpaque(), nil, dropMacFontSeed, measureMacFontSeed"
            } else {
                "nil, createWorkerCoreTextContext, dropWorkerCoreTextContext, measureWorkerCoreText"
            };
            swift.push_str(&format!("  return exact_worker_create_mac_window(app, id, primary, rooted, w, h, font, {fonts})\n}}\n"));
            "exact_worker_take_window_intent"
        } else {
            swift.push_str(
                r#"  let wakeBox = Unmanaged.passRetained(MacWindowWakeBox(host)).toOpaque()
  let wakeFn: @convention(c) (UnsafeMutableRawPointer?) -> Void = { ctx in
    guard let ctx else { return }
    let box = Unmanaged<MacWindowWakeBox>.fromOpaque(ctx).takeUnretainedValue()
    DispatchQueue.main.async { [weak box] in
      box?.view?.take()
    }
  }
  let wakeDrop: @convention(c) (UnsafeMutableRawPointer?) -> Void = { ctx in
    guard let ctx else { return }
    Unmanaged<MacWindowWakeBox>.fromOpaque(ctx).release()
  }
  return (macWindowOpensAtCreation ? Array(url.utf8) : []).withUnsafeBufferPointer { buf in
    exact_session_create_styled_in_app(
      app, id, primary, rooted, w, h, font, measureStyledTextMac, appLinks(macWindowOpensAtCreation),
      buf.baseAddress, buf.count, wakeBox, wakeFn, wakeDrop)
  }
}
"#,
            );
            "exact_session_take_window_intent"
        };
        swift.extend([
            r#"func drainAppWindowIntents(_ host: SessionView) {
  guard let session = host.session, let app = NSApp.delegate as? ExactMacAppDelegate,
    let registry = app.windowRegistryStorage as? MacWindowRegistry,
    registry.checkOpening(host, epoch: exact_app_auth_epoch(host.appHandle))
  else { return }
  while true {
    var urlPtr, tgtPtr: UnsafePointer<UInt8>?
    var urlLen = 0, tgtLen = 0
    var flag = false
    var epoch: UInt64 = 0
    let kind = "#,
            intent,
            r#"(
      session, &urlPtr, &urlLen, &tgtPtr, &tgtLen, &flag, &epoch)
    if kind == 0 { break }
    guard epoch == exact_app_auth_epoch(host.appHandle) else { continue }
    if kind == 1 {
      let url = urlPtr.map { String(decoding: UnsafeBufferPointer(start: $0, count: urlLen), as: UTF8.self) } ?? "/"
      let target = tgtPtr.map { String(decoding: UnsafeBufferPointer(start: $0, count: tgtLen), as: UTF8.self) }
      registry.appHandle = app.appHandle
      _ = registry.openAuxiliaryWindow(
        planData: app.planData, url: url, title: host.window?.title ?? "Exact",
        size: host.frame.width > 100 ? host.frame.size : NSSize(width: 680, height: 500),
        targetId: target?.isEmpty == true ? nil : target, reuse: flag, epoch: epoch)
    } else if kind == 2 && !host.isPrimaryWindow {
      if flag { host.window?.close() } else { host.window?.performClose(nil) }
      return
    }
  }
}
"#,
        ]);
    } else {
        swift.push_str(
            r#"@inline(__always) func createAppSessionInApp(_ host: SessionView, _ app: UnsafeMutableRawPointer, _ id: UInt64, _ primary: Bool, _ rooted: Bool, _ w: Float, _ h: Float, _ font: Float, _ url: String) -> UnsafeMutableRawPointer? { nil }
@inline(__always) func drainAppWindowIntents(_ host: SessionView) {}
"#,
        );
    }

    swift_sources!(swift; selected.replace_text => [
        include_str!("../../../apple/selection/TextReplacement.swift"),
        include_str!("../swift/ReplaceText.swift"),
        if selected.field_selection {
            include_str!("../swift/SelectionReplacement.swift")
        } else {
            include_str!("../swift/PlainReplacement.swift")
        }
    ] else "struct MacTextReplacement {\n  init(_ host: SessionView, _ ids: @autoclosure () -> [UInt32]) {}\n  func owns(_ id: UInt32, _ generation: UInt32) -> Bool { false }\n  @inline(__always) mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) -> Bool { false }\n}\n");
    hooks! { swift, selected.select_text;
        @MainActor "selectMacFieldText(_ host: SessionView, _ id: UInt32)" => [r#"{
  guard let field = appSearchField(host, id) ?? host.views[id], macFieldNodeId(field) == id,
    let owner = macInputWindow(host),
    (owner.firstResponder as? NSTextView)?.hasMarkedText() != true,
    host.focusMacNodeById(id, notifyEngine: true),
    let editor = owner.firstResponder as? NSTextView, host.activeFocusedMacNodeId() == id,
    !editor.hasMarkedText()
  else { return }
  editor.selectAll(nil)
}"#];
    }
    swift_sources!(swift; selected.prepare_editor => [r#"struct AppEditorIdle {
  static let enabled = true
  var pending: MacEditorWait?
  func activity() { pending?.postpone() }
}

@MainActor func prepareMacShortcutEditor(_ host: SessionView) {
  guard host.isWindowKey, host.firstFrameTime != nil, let window = host.window,
    window.fieldEditor(false, for: nil) == nil
  else { return }
  let wait = MacEditorWait()
  host.editorIdle.pending = wait
  wait.schedule(host, window)
}

final class MacEditorWait {
  private var deadline = DispatchTime.now() + .milliseconds(100)

  func postpone() { deadline = .now() + .milliseconds(100) }

  @MainActor func schedule(_ host: SessionView, _ window: NSWindow) {
    DispatchQueue.main.asyncAfter(deadline: deadline) { [weak self, weak host, weak window] in
      guard self != nil else { return }
      let idle = CFRunLoopObserverCreateWithHandler(
        nil, CFRunLoopActivity.beforeWaiting.rawValue, false, CFIndex.max
      ) { [weak self, weak host, weak window] _, _ in
        guard let self, let host, let window, !host.retired, host.isWindowKey,
          host.window === window
        else { return }
        // The run loop can wait between keys or scroll events. Move the
        // deadline on input, but keep only one wake pending for the window.
        if self.deadline > .now() {
          self.schedule(host, window)
          return
        }
        host.editorIdle.pending = nil
        guard window.firstResponder === host || window.firstResponder === window,
          window.fieldEditor(false, for: nil) == nil,
          let editor = window.fieldEditor(true, for: nil) as? NSTextView,
          editor.delegate == nil, editor.window == nil, editor.string.isEmpty
        else { return }
        // Initialize cursor services without attaching the editor or moving focus.
        editor.setSelectedRange(NSRange(location: 0, length: 0))
        host.prepareDialogGlass()
      }
      CFRunLoopAddObserver(CFRunLoopGetMain(), idle, .defaultMode)
    }
  }
}
"#] else r#"struct AppEditorIdle {
  static let enabled = false
  @inline(__always) func activity() {}
}
@inline(__always) func prepareMacShortcutEditor(_ host: SessionView) {}
"#);
    let archive = &selected.archive_plan;
    swift_sources!(swift; selected.opening_keys => [r#"struct AppOpeningKeys {
  private var events: [NSEvent]? = []
  var isOpening: Bool { events != nil }

  mutating func cancel() {
    events?.removeAll()
  }

  mutating func stop() {
    events = nil
  }

  @MainActor mutating func hold(_ event: NSEvent, _ host: SessionView) -> Bool {
    guard events != nil else { return false }
    switch event.type {
    case .keyDown, .keyUp:
      guard !host.retired, host.isWindowKey, event.window == nil || event.window === host.window
      else { return false }
      events?.append(event)
      resume(host)
      return true
    case .leftMouseDown, .rightMouseDown, .otherMouseDown:
      if host.firstFrameTime == nil { cancel() } else { stop() }
    default:
      break
    }
    return false
  }

"#,
        if archive.mac_store.is_some() && !archive.ibex_carrier {
            r#"  private var storeDeadline: DispatchTime?
  private var scheduled = false
  private var retrying = false

  @MainActor mutating func ready(_ host: SessionView) {
    // A local store can still be filling the first scene's placeholders.
    // Never hold typing for a native editor that already has focus.
    if host.window?.firstResponder is NSTextView { return deliver(host) }
    storeDeadline = .now() + .seconds(5)
    resume(host)
  }

  @MainActor mutating func resume(_ host: SessionView) {
    guard let deadline = storeDeadline, isOpening, !host.retired else { return }
    let idle = (host.callsStorage as? MacCalls).map { exact_mac_calls_idle($0.raw) } == true
    if DispatchTime.now() >= deadline || (idle && macEditsSettled(host, includingModules: false)) {
      storeDeadline = nil
      return deliver(host)
    }
    guard events?.isEmpty == false else { return }
    // Only a queued key needs a wake if local work never settles.
    if !scheduled {
      scheduled = true
      DispatchQueue.main.asyncAfter(deadline: deadline) { [weak host] in
        guard let host, host.openingKeys.storeDeadline != nil else { return }
        host.openingKeys.resume(host)
      }
    }
    // Store answers wake the window. An engine turn that changes no
    // views can finish silently after the last answer was delivered.
    guard idle, !retrying else { return }
    retrying = true
    DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(8)) { [weak host] in
      guard let host else { return }
      host.openingKeys.retrying = false
      host.openingKeys.resume(host)
    }
  }
"#
        } else {
            r#"  @MainActor mutating func ready(_ host: SessionView) { deliver(host) }
  @inline(__always) func resume(_ host: SessionView) {}
"#
        },
        r#"
  @MainActor private mutating func deliver(_ host: SessionView) {
    guard events?.isEmpty == false, let window = host.window else {
      stop()
      return
    }
    // Let the first scene finish applying autofocus and unwind before delivering native events.
    DispatchQueue.main.async { [weak host, weak window] in
      guard let host, let keys = host.openingKeys.events else { return }
      host.openingKeys.stop()
      guard let window else { return }
      for key in keys {
        guard !host.retired, host.isWindowKey, host.window === window else { return }
        if replayMacEdit(host, window, key) { continue }
        window.sendEvent(key)
      }
    }
  }
}
"#] else r#"struct AppOpeningKeys {
  @inline(__always) func cancel() {}
  @inline(__always) func stop() {}
  @inline(__always) func ready(_ host: SessionView) {}
  @inline(__always) func resume(_ host: SessionView) {}
}
"#);
    let replay_keys = selected.opening_keys || selected.ordered_keys;
    if replay_keys {
        swift_sources!(swift; selected.field => [r#"// A replayed sendEvent bypasses AppKit's Edit menu. Keep the original event
// until focus settles, then validate the standard item against this window's editor.
@MainActor private func macStandardEdit(_ event: NSEvent) -> NSMenuItem? {
  guard event.type == .keyDown, event.modifierFlags.contains(.command),
    let key = event.charactersIgnoringModifiers,
    let menu = NSApp.mainMenu?.items.first(where: { $0.identifier?.rawValue == "Edit" })?.submenu
  else { return nil }
  let flags = event.modifierFlags.intersection([.command, .option, .control])
  let equivalent = event.modifierFlags.contains(.shift) ? key.uppercased() : key.lowercased()
  return menu.items.first {
    $0.target == nil && $0.action != nil && $0.keyEquivalent == equivalent
      && $0.keyEquivalentModifierMask == flags
  }
}

extension ExactWindow {
  override func performKeyEquivalent(with event: NSEvent) -> Bool {
    // A text area runs Undo itself, ahead of the keys before it.
    if let host = sessionView, holdMacEdit(host, self, event) { return true }
    if super.performKeyEquivalent(with: event) { return true }
    guard let host = sessionView, "#,
            optional(selected.opening_keys, "host.openingKeys.isOpening || "),
            r#"host.shortcutInput.hasPendingKey,
      !host.retired, host.isWindowKey,
      event.window == nil || event.window === self, macStandardEdit(event) != nil
    else { return false }
    return "#,
            optional(selected.opening_keys, "host.openingKeys.hold(event, host) || "),
            r#"host.shortcutInput.hold(event, host)
  }
}

@MainActor func replayMacEdit(_ host: SessionView, _ window: NSWindow, _ event: NSEvent) -> Bool {
  guard let item = macStandardEdit(event), let action = item.action else { return false }
  if host.shortcutInput.hold(event, host) { return true }
  guard macInputWindow(host) === window, let editor = window.firstResponder as? NSTextView,
    editor.window === window, !editor.hasMarkedText()
  else { return false }
  if editor.performKeyEquivalent(with: event) { return true }
  if editor.validateMenuItem(item) { _ = editor.tryToPerform(action, with: item) }
  return true
}
"#] else "@inline(__always) func replayMacEdit(_ host: SessionView, _ window: NSWindow, _ event: NSEvent) -> Bool { false }\n");
    }
    swift_sources!(swift; selected.ordered_keys && selected.field => [r#"@MainActor func holdMacEdit(_ host: SessionView, _ window: NSWindow, _ event: NSEvent) -> Bool {
  window.firstResponder is NSTextView && host.shortcutInput.hasPendingKey && !host.retired
    && AppShortcutInput.keyWindow(host) === window
    && (event.window == nil || event.window === window)
    && macStandardEdit(event) != nil && host.shortcutInput.hold(event, host)
}
"#] else "@inline(__always) func holdMacEdit(_ host: SessionView, _ window: NSWindow, _ event: NSEvent) -> Bool { false }\n");
    swift_sources!(header; selected.ordered_keys => [
        "bool exact_worker_key_needs_wake(void *, uint64_t);\n",
        "bool exact_worker_shortcut(void *, const ExactSceneTarget *, const ExactShownIdentity *, uint64_t);\n"
    ]);
    swift_sources!(swift; selected.ordered_keys => [include_str!("../swift/WorkerShortcut.swift")]
        else r#"struct AppShortcutInput {
  var hasPendingKey: Bool { false }
  @inline(__always) func waitingForFocus(_ session: UnsafeMutableRawPointer) -> Bool { false }
  @inline(__always) func postFocus(_ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ snapshot: Snapshot, _ kind: UInt32, _ related: String) -> Bool {
    postAppNativeEvent(session, target, kind, related, snapshot)
  }
  @inline(__always) func cancel() {}
  @inline(__always) func hold(_ event: NSEvent, _ host: SessionView) -> Bool { false }
  @inline(__always) func holdDefaultAction(_ host: SessionView, _ event: NSEvent, _ responder: NSResponder, _ target: ExactSceneTarget) -> Bool {
    queryAppNativeDecisionAllowed(host.session!, 0, target.node) == false
  }
  @inline(__always) func postKey(_ host: SessionView, _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ snapshot: Snapshot, _ event: NSEvent, composing: Bool = false) -> Bool {
    postAppNativeEvent(session, target, 6, macKeyboardPayload(event, composing: composing), snapshot)
  }
  @inline(__always) func post(_ host: SessionView, _ target: ExactSceneTarget, _ snapshot: Snapshot, _ activation: UInt64 = 0) -> Bool {
    postAppPress(host.session!, target, snapshot)
  }
}
"#);

    let reorder = selected.archive_plan.gestures;
    swift_sources!(header; reorder => [exact_apple_tool::build::GESTURE_BRIDGE_C_HEADER]);
    swift_sources!(swift; reorder => [
        include_str!("../../../apple/motion/GestureEvents.swift"),
        include_str!("../../../apple/motion/AppleReorder.swift"),
        include_str!("../swift/Reorder.swift"),
        "typealias AppPointerInput = GestureSessionHost\n"
    ] else "typealias AppPointerInput = MacPointerInput\n");
    swift_sources!(swift; selected.hover => [
        include_str!("../swift/Hover.swift"),
        "@MainActor func macHoverControlNode(_ view: NSView) -> UInt32? {\n",
        optional(selected.video, "  if let video = view as? SceneVideoView { return video.nodeId }\n"),
        optional(selected.text_selection && selected.native_hints,
            "  if let text = view as? MacParagraph { return text.node }\n"),
        "  return macFieldNodeId(view) ?? macFormControlNodeId(view)\n}\n"
    ]
        else r#"struct MacHoverPath {}
extension SessionView {
  @inline(__always) func updateHover(_ hit: NSView?) {}
  @inline(__always) func leaveHover(where leaves: (UInt32) -> Bool) {}
}
"#);
    swift_sources!(swift; selected.hover || selected.pointer => [include_str!("../swift/LeafPad.swift")]
        else "@inline(__always) func syncMacLeafPad(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32, _ node: ExactSceneNode) {}\n");
    swift_sources!(swift; selected.pointer => [
        &include_str!("../swift/Pointer.swift").replace("/* $final */", optional(!reorder, "final"))
    ]
        else r#"struct MacPointerTarget {
  var hits: Bool { false }
  var listens: Bool { false }
}
struct MacPointerInput {
  @inline(__always) func route(_ host: SessionView, _ event: NSEvent, from sender: NSWindow? = nil) -> Bool { false }
  @inline(__always) func end(_ host: SessionView) {}
  @inline(__always) func revalidate(_ host: SessionView) {}
  @inline(__always) func cancel() {}
  @inline(__always) func moved(_ host: SessionView, _ event: NSEvent, _ hit: NSView?) {}
  @inline(__always) func cursor(_ hit: NSView?) -> NSCursor? { nil }
}
@inline(__always) func macHasPointerTarget(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
@inline(__always) func applyMacPointerTarget(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32) {}
"#);
    swift.push_str("extension ExactWindow {\n  override func sendEvent(_ event: NSEvent) {\n");
    let keys = replay_keys || selected.editor_keys || selected.shortcuts;
    // A Control-click opens a context menu before a control takes it as a press.
    let menus = (selected.context_menus || selected.external_links) && selected.native_hints;
    swift_sources!(swift; keys || selected.pointer || selected.hover || menus => [
        "    if let host = sessionView, host.session != nil {\n",
        optional(selected.opening_keys, "      if host.openingKeys.hold(event, host) { return }\n"),
        optional(selected.shortcuts, r#"      // Window delivery bypasses the menu bar. Queue a matched command by identity
      // before a pending worker action can change which button owns the chord.
      if event.type == .keyDown, !event.modifierFlags.isDisjoint(with: [.command, .control, .option]),
        dispatchAppMenuKeyEquivalent(host, event)
      {
        return
      }
"#),
        r#"      if host.shortcutInput.hold(event, host) { return }
      if host.routePointer(event, from: self) { return }
      if routeAppEditorKey(host, self, event) { return }
    }
"#
    ]);
    swift.push_str(
        r#"    if let host = sessionView, handleContentTab(event, host, from: host) { return }
    super.sendEvent(event)
  }
}
"#,
    );
    swift_sources!(swift; selected.editor_keys || selected.ordered_keys => [r#"@MainActor func macKeyRecipient(_ host: SessionView, _ input: NSWindow, _ event: NSEvent) -> NSWindow? {
  guard let sender = event.window, sender !== input else { return input }
  // AppKit can address a popover key to its parent while both windows share the editor.
  guard sender === host.window, let editor = input.firstResponder as? NSTextView,
    editor.window === input, sender.firstResponder === editor else { return nil }
  return sender
}
"#]);
    if selected.editor_keys {
        let expanded = exact_scene::state::EXPANDED;
        writeln!(
            swift,
            "private let macSendReturn: UInt32 = 5, macEditorExpanded: UInt32 = {expanded}"
        )
        .unwrap();
        hooks! { swift, selected.key_capture;
            @MainActor "macEditorHasKeyCapture(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32) -> Bool" => [r#"{
  var parent = UInt32(exactly: snapshot.parent(id))
  while let at = parent, let node = snapshot.node(at) {
    if node.flags & (SceneFlag.keyCapture | SceneFlag.disabled) == SceneFlag.keyCapture {
      return appOpenDialogsCount(host) == 0 || isInsideOpenAppDialog(host, at, snapshot)
    }
    parent = UInt32(exactly: snapshot.parent(at))
  }
  return false
}"#], "false";
        }
    }
    hooks! { swift, selected.editor_keys;
        @MainActor "routeAppEditorKey(_ host: SessionView, _ window: NSWindow, _ event: NSEvent) -> Bool" => [r#"{
  guard event.type == .keyDown, host.editorData.delivered !== event,
    let input = macInputWindow(host), macKeyRecipient(host, input, event) === window,
    let editor = input.firstResponder as? NSTextView,
    let session = host.session, let snapshot = host.snapshot,
    let id = host.activeFocusedMacNodeId(), let node = snapshot.node(id),
    node.kind == SceneKind.field.rawValue, !snapshot.inert(id),
    node.flags & SceneFlag.disabled == 0,
    node.flags & SceneFlag.fieldKey != 0 || macEditorHasKeyCapture(host, snapshot, id)
  else { return false }
  let composing = editor.hasMarkedText()
  // A worker cannot undo an edit or focus change that AppKit already made.
  let required = SceneFlag.fieldMultiline | SceneFlag.fieldKey
  let plain = event.modifierFlags.isDisjoint(with: [.command, .control, .option])
  let unmodified = plain && !event.modifierFlags.contains(.shift)
  let ownsKeys = !composing && unmodified && node.flags & required == required
  let arrow = event.keyCode == 125 || event.keyCode == 126
  let enter = event.keyCode == 36 || event.keyCode == 76
  let sends = ownsKeys && enter && snapshotFieldHints(snapshot, id)?.returnKey == macSendReturn
  let listKey = ownsKeys
    && (enter || arrow || event.keyCode == 48 || event.keyCode == 53)
    && ((snapshot.row(id, .authored) as ExactSceneAuthored?)?.state ?? 0) & macEditorExpanded != 0
  if appOpenDialogsCount(host) > 0 {
    guard isInsideOpenAppDialog(host, id, snapshot) else { return false }
    if !composing && !listKey && event.keyCode == 53 {
      requestCloseTopmostAppDialog(host)
      return true
    }
  }
  let target = ExactSceneTarget(revision: snapshot.header.revision, node: id, generation: node.generation)
  guard host.shortcutInput.postKey(host, session, target, snapshot, event, composing: composing)
  else { return false }
  host.editorData.delivered = event
  let navigation = (plain && event.keyCode == 48)
    || (unmodified && (arrow || [115, 119, 116, 121].contains(event.keyCode)))
  let held = navigation && !composing && !listKey
    && host.shortcutInput.holdDefaultAction(host, event, editor, target)
  host.take()
  // A search handler owns Escape. Native cancellation can revert the draft before
  // the worker returns its blur. The input method still owns marked text.
  return held || listKey || sends || (!composing && event.keyCode == 53) || window.firstResponder !== editor
    || host.activeFocusedMacNodeId() != id
}"#], "false";
    }

    if selected.worker_engine
        && (selected.host_commands || selected.dialogs || selected.ordered_keys)
    {
        header.push_str("void exact_worker_take_window_updates(void *, const ExactSceneAcknowledgement *, void *, void (*)(void *, uint32_t, uint32_t, uint32_t, uint64_t, uint32_t, uint32_t, uint32_t));\n");
        let replacements = selected.archive_plan.mac_replacements;
        swift_sources!(header; replacements => ["void *exact_worker_hold_revisions(void *);\nvoid exact_worker_finish_window_updates(void *);\n"]);
        swift_sources! { swift;
            replacements => [r#"func holdWorkerEdits(_ session: UnsafeMutableRawPointer, _ edits: MacTextReplacement) -> (() -> Void)? {
  guard edits.multiple, let batch = exact_worker_hold_revisions(session) else { return nil }
  return { exact_worker_finish_window_updates(batch) }
}
"#] else "@inline(__always) func holdWorkerEdits(_ session: UnsafeMutableRawPointer, _ edits: MacTextReplacement) -> (() -> Void)? { nil }\n";
            true => [include_str!("../swift/WorkerWindowUpdates.swift")];
            !selected.dialogs => ["@inline(__always) func applyWorkerDialog(_ host: SessionView, _ update: AppWindowUpdates.Update) {}\n"];
            true => ["@MainActor func applyWorkerHostCommand(_ host: SessionView, _ update: AppWindowUpdates.Update, _ reveal: inout MacReveal) {\n"];
            selected.ordered_keys => ["  if update.kind == 9 { return host.shortcutInput.finish(host, update.request, prevented: update.arg != 0) }\n"];
            selected.context_menus && selected.dialogs => [r#"  if update.kind == 4 {
    (host.menuHostStorage as? MacMenuHost)?.resolveMenu(update.request)
    return
  }
"#];
            selected.host_commands => ["  host.applyMacHostCommand(update.kind, update.arg, &reveal)\n"];
        }
        swift.push_str("}\n");
    } else {
        swift.push_str("struct AppWindowUpdates { @inline(__always) func drain(_ host: SessionView, _ session: UnsafeMutableRawPointer) -> Bool { true } }\n");
    }

    swift_sources! { swift;
        !selected.host_commands => ["@inline(__always) "];
        true => ["@MainActor func drainAppHostCommands(_ host: SessionView, _ session: UnsafeMutableRawPointer, _ shown: ExactSceneAcknowledgement? = nil) {\n"];
        selected.worker_engine && selected.host_commands => ["  if var ack = shown { _ = host.windowUpdates.drain(host, session, &ack) }\n"];
    }
    if selected.host_commands && !selected.worker_engine && !selected.origin && !selected.no_std {
        let prefix = selected.session_prefix();
        if selected.captured.is_some() {
            header.push_str(&format!(
                "uint32_t {prefix}take_host_commands(void *, void *, void (*)(void *, uint32_t, uint32_t));\n\
                 uint32_t {prefix}acknowledge_host_commands(void *, const ExactSceneAcknowledgement *, void *, void (*)(void *, uint32_t, uint32_t));\n"
            ));
        }
        swift.push_str(&format!(
            r#"  var commands: [(UInt32, UInt32)] = []
  let receive: @convention(c) (UnsafeMutableRawPointer?, UInt32, UInt32) -> Void = {{ ctx, kind, arg in
    ctx!.assumingMemoryBound(to: [(UInt32, UInt32)].self).pointee.append((kind, arg))
  }}
  withUnsafeMutablePointer(to: &commands) {{ buffer in
    if var ack = shown {{
      _ = {prefix}acknowledge_host_commands(session, &ack, buffer, receive)
    }} else {{
      _ = {prefix}take_host_commands(session, buffer, receive)
    }}
  }}
  if !commands.isEmpty {{ host.applyMacHostCommands(commands) }}
"#
        ));
    }
    swift.push_str("}\n");
}

//! Optional AppKit host-feature link emitters (`Scroll`, `RowRecycle`, `Router`, `Dialogs`,
//! `Menus`, `Chrome`, `Href`, `Material`, `DragDrop`, `ColourScopes`; `LLP 1252`, `P9`).
//!
//! Unselected subsystems emit `@inline(__always)` no-ops so release binaries like `apps/hello`
//! compile and link strictly zero bytes of unused AppKit chrome/dialog/scroll/menu machinery.

use crate::build::SelectedPlan;
use crate::links::{bindings, hooks, optional};
use crate::links_materials::emit_materials;
use crate::links_menus::emit_dialog_and_menu_links;
use crate::links_router::emit_router_and_href_links;
use exact_apple_tool::swift_sources;
use std::fmt::Write;

impl SelectedPlan {
    pub(crate) fn local_collection_back(&self) -> bool {
        self.origin && self.router && self.account.is_none()
    }
}

pub(crate) fn emit_wheel_links(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift;
        selected.scroll || selected.wheel || selected.history_swipe || selected.surfaces => [include_str!("../swift/WheelDelta.swift")];
        selected.scroll => [include_str!("../swift/LineWheel.swift")]
    );
    swift_sources!(swift; selected.wheel => [r#"class MacTextBase: SceneBitmapView {
  var wheelNode: UInt32?
  var acceptsWheel: Bool { wheelNode != nil && NSApp?.currentEvent?.type == .scrollWheel }
}
@MainActor func applyMacTextWheel(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32) {
  guard let text = view as? SceneTextView else { return }
  let row: ExactScenePointerTarget? = snapshot.row(id, .pointertarget)
  text.wheelNode = (row?.wheel ?? 0) != 0 && snapshotEffectRow(snapshot, id)?.interactive != 0 ? id : nil
}
"#] else r#"typealias MacTextBase = SceneBitmapView
extension SceneTextView {
  @inline(__always) var acceptsWheel: Bool { false }
}
"#);
    if !selected.pointer {
        return;
    }
    if !selected.wheel {
        swift.push_str("@inline(__always) func applyMacTextWheel(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32) {}\n");
        if !selected.history_swipe {
            swift.push_str(r#"struct MacWheelInput {
  @inline(__always) func route(_ host: SessionView, _ event: NSEvent, _ window: NSWindow?) -> Bool { false }
  @inline(__always) func cancel() {}
}
"#);
            return;
        }
        swift.push_str("extension SceneTextView { var wheelNode: UInt32? { nil } }\n");
    }
    swift.push_str(include_str!("../swift/Wheel.swift"));
    swift_sources!(swift; selected.scroll => [r#"@MainActor func macWheelScroll(_ view: NSView, _ dx: CGFloat, _ dy: CGFloat, _ choosing: Bool) -> (UInt32?, Bool) {
  guard let scroll = view as? SceneScrollView else { return (nil, view is NSScrollView) }
  return (scroll.nodeId, choosing && scroll.canConsumeWheel(dx: dx, dy: dy))
}
"#] else "@MainActor func macWheelScroll(_ view: NSView, _ dx: CGFloat, _ dy: CGFloat, _ choosing: Bool) -> (UInt32?, Bool) { (nil, view is NSScrollView) }\n");
    swift_sources!(swift; selected.history_swipe => [include_str!("../swift/HistorySwipe.swift")]
        else r#"struct MacHistoryInput {
  @inline(__always) func cancel() {}
  @inline(__always) func begin(_ event: NSEvent, _ send: @escaping (String) -> Void) -> Bool { false }
}
"#);
    swift_sources!(swift; selected.local_collection_back() && selected.history_swipe => [include_str!("../swift/CollectionSwipe.swift")]
        else r#"extension MacHistoryInput {
  @inline(__always) func beginBack(_ event: NSEvent, _ host: SessionView) -> Bool { false }
}
"#);
}

/// The session or origin view that answers placement requests.
pub(crate) fn list_placement_prefix(selected: &SelectedPlan) -> Option<&'static str> {
    let answers = selected.origin || selected.captured.is_some();
    (selected.scroll && selected.virtual_lists && answers).then(|| selected.view_prefix())
}

pub(crate) fn emit_optional_host_links(
    selected: &SelectedPlan,
    header: &mut String,
    swift: &mut String,
) {
    if selected.tab_presentation
        && (selected.origin || selected.captured.is_some() && !selected.native_hints)
    {
        exact_apple_tool::build::measured::bind_view_geometry(
            selected.view_prefix(),
            header,
            swift,
        );
    }
    swift_sources!(swift; selected.tab_presentation => [include_str!("../swift/TabPresentation.swift")]);
    let geometry = selected.scroll;
    let worker = geometry && selected.worker_engine;
    bindings! { header, swift, "exact_worker_";
        worker, "int32_t", "next_scroll_geometry",
            "void *, size_t *, ExactContentOwnerId *, uint8_t *, ExactScrollMeasurement *" => "let nextMacScrollGeometry";
        worker, "int32_t", "update_scroll_geometry",
            "void *, uint64_t, ExactContentOwnerId, const ExactScrollMeasurement *" => "let exact_session_update_scroll_geometry";
    }
    let captured_scroll = selected.captured.is_some() && !selected.native_hints && !worker;
    if geometry && (selected.origin || captured_scroll) {
        let prefix = selected.view_prefix();
        exact_apple_tool::build::measured::bind_scroll(prefix, header, swift);
    }
    swift_sources!(swift; geometry => [
        optional(!worker, "let nextMacScrollGeometry = exact_session_next_scroll_sample\n"),
        include_str!("../swift/ScrollGeometry.swift"),
        include_str!("../swift/GeometryClip.swift"),
        r#"extension Snapshot {
  func appliedGutters(_ id: UInt32) -> SIMD2<UInt8>? {
    guard let node = node(id), let clip: ExactSceneClipRect = row(id, .cliprect) else { return nil }
    let paint: ExactScenePaint = row(id, .paint) ?? ExactScenePaint()
    let width = node.width - clip.width - paint.left - paint.right
    let height = node.height - clip.height - paint.top - paint.bottom
    func halfPoints(_ value: Float) -> UInt8 { UInt8(clamping: Int((value * 2).rounded())) }
    return SIMD2(halfPoints(width), halfPoints(height))
  }
}
"#
    ] else r#"
typealias MacGeometryClip = NSClipView
struct MacScrollGeometry {
  func schedule(_ host: SessionView, node: UInt32? = nil) {}
  func retry(_ host: SessionView) {}
}
"#);
    if selected.range_frame {
        exact_apple_tool::build::range_frames::emit(selected.view_prefix(), header, swift);
        swift.push_str(include_str!("../swift/RangeFrames.swift"));
    } else {
        swift.push_str("@inline(__always) func attachRangeReader(_: SessionView, _: UnsafeMutableRawPointer) {}\n");
    }
    if let Some(prefix) = list_placement_prefix(selected) {
        let worker = selected.worker_engine;
        let result = if worker { "bool" } else { "void" };
        let discard = optional(worker, "_ = ");
        bindings! { header, swift, prefix;
            true, "size_t", "list_rows", "void *, uint32_t, double *" => "let appListRows";
            true, "bool", "placed", "void *, uint64_t, uint32_t, const ExactSceneTarget *, uint32_t, uint32_t, uint32_t, double, double, bool" => "let appListPlaced";
        }
        if selected.archive_plan.list_text && selected.native_hints {
            bindings! { header, swift, prefix;
                true, "size_t", "row_place", "void *, uint32_t" => "let appRowPlace";
                true, "bool", "row_words", "void *, uint32_t, size_t, size_t, void *, void (*)(void *, size_t, uint32_t, const uint8_t *, size_t)" => "let appRowWords";
                true, "void", "hold_rows", "void *, uint32_t" => "let appHoldRows";
                true, "bool", "holds_rows", "void *" => "let appHoldsRows";
            }
            swift.push_str(include_str!("../swift/RowWords.swift"));
        }
        writeln!(header, "{result} {prefix}place_lists(void *, double);").unwrap();
        writeln!(swift, r#"typealias ListPlacementRow = ExactSceneScrollPlacement
func appListPlacementRow(_ snapshot: Snapshot?, _ id: UInt32) -> ExactSceneScrollPlacement? {{ snapshot?.row(id, .scrollplacement) }}
@MainActor func captureAppListRows(_ host: SessionView, _ revision: Revision) {{
  for row in revision.scroll_placements where row.run != 0 {{
    (host.views[row.node] as? SceneScrollView)?.captureRows(for: row)
  }}
}}
func reportAppLists(_ host: SessionView, above pictures: some Sequence<UInt32>) -> Bool {{ host.reportLists(above: pictures) }}
/// Core publishes placement requests once the host answers them, at this display's pixel.
@MainActor func enableAppListPlacement(_ host: SessionView, _ session: UnsafeMutableRawPointer) {{
  let scale = host.window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 0
  {discard}{prefix}place_lists(session, scale > 0 ? 1 / Double(scale) : 0)
}}"#).unwrap();
    } else {
        swift_sources!(swift; selected.scroll => [r#"@inline(__always) func appListRows(_ session: UnsafeMutableRawPointer, _ node: UInt32, _ endSlack: UnsafeMutablePointer<Double>?) -> Int { 0 }
@inline(__always) func appListPlaced(_ session: UnsafeMutableRawPointer, _ sessId: UInt64, _ pubGen: UInt32, _ target: UnsafePointer<ExactSceneTarget>, _ sequence: UInt32, _ epoch: UInt32, _ run: UInt32, _ applied: Double, _ offset: Double, _ cancelled: Bool) -> Bool { true }
typealias ListPlacementRow = (sequence: UInt32, input_epoch: UInt32, kind: UInt32, run: UInt32, total: Float)
@inline(__always) func appListPlacementRow(_ snapshot: Snapshot?, _ id: UInt32) -> ListPlacementRow? { nil }
"#]);
        swift.push_str(
            "@inline(__always) func enableAppListPlacement(_ host: SessionView, _ session: UnsafeMutableRawPointer) {}\n@inline(__always) func captureAppListRows(_ host: SessionView, _ revision: Revision) {}\n@inline(__always) func reportAppLists(_ host: SessionView, above pictures: some Sequence<UInt32>) -> Bool { true }\n",
        );
    }
    swift_sources!(swift; selected.archive_plan.images && selected.symbol_value => [
        include_str!("../../../apple/image-pipeline/SymbolValue.swift")
    ]);
    swift_sources!(swift; selected.archive_plan.images && selected.symbol_scale => [
        include_str!("../../../apple/image-pipeline/SymbolScale.swift")
    ]);
    swift_sources!(swift; selected.archive_plan.images && selected.symbol_replace => [
        include_str!("../swift/SymbolReplace.swift")
    ]);
    swift_sources!(swift; selected.archive_plan.images && selected.symbol_modes => [
        include_str!("../../../apple/image-pipeline/SymbolModes.swift")
    ]);
    swift_sources!(swift; selected.archive_plan.images && (selected.symbol_paint || selected.symbol_modes) => [
        exact_scene_images::SYMBOL_INK_SWIFT,
        include_str!("../../../apple/image-pipeline/SymbolPaint.swift")
    ]);
    swift_sources!(swift; selected.template_icons => [include_str!("../swift/TemplateIcons.swift")]
        else "@inline(__always) func macTemplateIcon(_: String, _: CGFloat, tint: NSColor? = nil) -> NSImage? { nil }\n");
    swift_sources!(swift; selected.focus_ring_override => [r#"func macSuppressesFocusRing(_ flags: UInt32) -> Bool { flags & SceneFlag.suppressFocusRing != 0 }
@MainActor func syncMacFocusRing(_ view: NSView, _ flags: UInt32) {
  let suppress = macSuppressesFocusRing(flags)
  guard suppress || view.focusRingType == .none else { return }
  // A recycled control can move between declarations with different outlines.
  func apply(_ owner: NSView) {
    let normal: NSFocusRingType = owner is SceneControlView ? .exterior : .default
    let ring: NSFocusRingType = suppress ? .none : normal
    if owner.focusRingType != ring { owner.focusRingType = ring }
  }
  apply(view)
  let target = macFocusTargetView(view)
  if target !== view { apply(target) }
}
"#] else r#"@inline(__always) func macSuppressesFocusRing(_ flags: UInt32) -> Bool { false }
@inline(__always) func syncMacFocusRing(_ view: NSView, _ flags: UInt32) {}
"#);
    swift_sources!(swift; selected.key_target => ["struct MacKeyFocus { let id: UInt32? }\n"]
        else "struct MacKeyFocus { init(id: UInt32?) {}\n  var id: UInt32? { nil } }\n");
    swift_sources!(swift; selected.key_releases => [
        include_str!("../swift/KeyRelease.swift"),
        r#"let macKeyFlags = SceneFlag.fieldKey | SceneFlag.keyCapture
func macHearsOnlyRelease(_ flags: UInt32) -> Bool { flags & macKeyFlags == SceneFlag.keyCapture }
"#
    ] else r#"struct MacHeldKeys {
  @inline(__always) func press(_ event: NSEvent, _ owner: ExactSceneTarget, _ host: SessionView) {}
  @inline(__always) func release(_ event: NSEvent, _ host: SessionView) {}
  @inline(__always) func queueMoved(_ host: SessionView) {}
  @inline(__always) func releaseModifier(_ event: NSEvent, _ host: SessionView) -> Bool { true }
}
let macKeyFlags = SceneFlag.fieldKey
@inline(__always) func macHearsOnlyRelease(_ flags: UInt32) -> Bool { false }
"#);
    swift_sources!(swift; true => [
        "let macInputEvents: NSEvent.EventTypeMask = [.keyDown, .leftMouseDown, .rightMouseDown",
        optional(selected.archive_plan.focus_look, ", .otherMouseDown"),
        optional(selected.archive_plan.scroll_drags, ", .scrollWheel"),
        optional(selected.key_releases, ", .keyUp"),
        optional(selected.modifier_keys, ", .flagsChanged"),
        "]\n"
    ]);
    swift_sources!(swift; selected.modifier_keys => [include_str!("../swift/ModifierKeys.swift")]
        else "extension SessionView { @inline(__always) func hearModifier(_ event: NSEvent) {} }\n");
    swift_sources!(swift; selected.field_keys => [r#"typealias MacKeyListeners = MacProjectionIndex<UInt32>
@MainActor func syncMacKeyListeners(
  _ host: SessionView, _ snapshot: Snapshot, _ revision: Revision,
  _ changed: Set<UInt32>, _ removed: [UInt32], _ reordered: Bool
) {
  var candidates = Set<UInt32>()
  for row in revision.nodes where row.flags & macKeyFlags != 0 {
    candidates.insert(row.node)
  }
  if candidates.isEmpty && host.keyListeners.order.isEmpty { return }
  // Inherited availability is checked at dispatch. Only membership and order are cached.
  _ = host.keyListeners.update(
    whole: revision.header.whole != 0, candidates: candidates, changed: changed, removed: removed,
    reordered: reordered, refreshAll: false, roots: revision.children.prefix(Int(revision.header.roots)),
    inherits: false, parent: { snapshot.parent($0) }, children: snapshot.children
  ) { id in
    guard let node = snapshot.node(id), node.flags & macKeyFlags != 0 else { return nil }
    return id
  }
}
"#] else r#"struct MacKeyListeners { var order: [UInt32] { [] } }
@inline(__always) func syncMacKeyListeners(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, _ changed: Set<UInt32>, _ removed: [UInt32], _ reordered: Bool) {}
"#);
    if selected.viewport {
        let prefix = selected.view_prefix();
        if selected.origin {
            bindings! { header, swift, prefix;
                true, "bool", "viewport_cover", "void *" => "let exact_session_viewport_cover";
            }
        }
        let opening = if selected.worker_engine {
            selected.opening_cover.to_string()
        } else {
            "exact_session_viewport_cover(session)".to_owned()
        };
        let worker_sidebar = selected.sidebar_list && selected.worker_engine;
        swift_sources!(header; worker_sidebar => ["uint32_t exact_worker_sidebar_size(void *);\n"]);
        swift_sources!(swift;
            worker_sidebar => [r#"@MainActor private func macSidebarSceneSize(_ host: SessionView) -> UInt32 {
  host.session.map(exact_worker_sidebar_size) ?? 0
}
"#];
            selected.sidebar_list && !worker_sidebar => [r#"@MainActor private func macSidebarSceneSize(_ host: SessionView) -> UInt32 {
  host.sidebarLists.sampledSize
}
"#];
        );
        swift.push_str(&format!(
            "func openingViewportCover(_ session: UnsafeMutableRawPointer) -> Bool {{ {opening} }}\n"
        ));
        if selected.archive_plan.mac_margins
            || selected.system_scheme
            || selected.window_content_insets
            || selected.screen_insets
        {
            swift_sources!(swift; selected.archive_plan.mac_margins => [include_str!("../swift/ContainerMargins.swift")]);
            let scheme = optional(selected.system_scheme, "_and_preferences");
            let flags = optional(
                selected.system_scheme,
                ", bool, bool, bool, bool, bool, uint32_t",
            );
            header.push_str(
                "typedef struct { float x, y, width, height; } ExactWindowRect;\n\
                 typedef struct { ExactWindowRect session, content, display; ExactSafeAreaInsets content_safe; double page_zoom; ExactWindowRect auxiliary[2]; bool reads_auxiliary; } ExactWindowFrames;\n"
            );
            bindings! { header, swift, prefix;
                true, "int32_t", format_args!("resize_with_window_insets{scheme}"),
                    format_args!("void *, float, float, float, ExactSafeAreaInsets, bool, ExactSafeAreaInsets, bool, ExactSafeAreaInsets, const ExactWindowFrames *{flags}") => "private let reportWindowInsets";
            }
            for (name, enabled) in [
                ("readsWindowContent", selected.window_content_insets),
                ("readsScreen", selected.screen_insets),
                ("readsOrientation", selected.archive_plan.screen_turn),
                ("readsNativeChain", selected.native_chain),
                ("readsFullscreen", selected.fullscreen),
                ("readsAuxiliary", selected.auxiliary_areas),
            ] {
                writeln!(swift, "private let {name} = {enabled}").unwrap();
            }
            let display = selected.display_preferences();
            if selected.hide_buttons && selected.system_scheme {
                writeln!(swift, "@MainActor private func reportWindowButtons(_ window: NSWindow, _ scheme: inout SchemeReading) {{
  if window.hasHiddenWindowButtons {{ scheme.display |= {} }}
}}", exact_core_plan::NO_WINDOW_BUTTONS).unwrap();
            }
            if selected.system_scheme {
                for (name, enabled) in [
                    ("readsColorScheme", selected.color_scheme),
                    ("readsScreenReader", selected.screen_reader),
                ] {
                    writeln!(swift, "private let {name} = {enabled}").unwrap();
                }
            }
            if display != 0 {
                writeln!(swift, "private let readsDisplay: UInt32 = {display}").unwrap();
            }
            if selected.native_chain
                && (selected.route_sheets
                    || selected.dialog_sheets
                    || selected.archive_plan.mac_sidebar_content
                    || selected.custom_sidebar)
                && selected.captured.is_some()
            {
                header.push_str("typedef struct { ExactWindowRect pane, presenter, session, display; ExactSafeAreaInsets pane_safe, presenter_safe, session_safe, content, screen; uint32_t has_screen; ExactWindowRect auxiliary[2]; bool reads_auxiliary; } ExactSheetGeometry;\n");
                bindings! { header, swift, prefix;
                    true, "int32_t", "update_sheet",
                        "void *, ExactContentOwnerId, const ExactOwnerSample *, const ExactSheetGeometry *" => "private let reportSheet";
                    selected.route_inspectors || selected.custom_sidebar, "int32_t", "update_column",
                        "void *, ExactContentOwnerId, const ExactOwnerSample *, const ExactSheetGeometry *, const ExactWindowFrames *" => "private let reportColumn";
                }
                swift_sources!(swift; !(selected.route_inspectors || selected.custom_sidebar) => ["private func reportColumn(_ h: UnsafeMutableRawPointer, _ id: ExactContentOwnerId, _ sample: UnsafePointer<ExactOwnerSample>, _ geometry: UnsafePointer<ExactSheetGeometry>, _ frames: UnsafePointer<ExactWindowFrames>) -> Int32 { -1 }\n"]);
            }
            swift.push_str(include_str!("../swift/WindowInsets.swift"));
            swift_sources!(swift; selected.archive_plan.glass_availability => [include_str!("../../../apple/glass/Availability.swift")]);
            swift_sources!(swift; selected.archive_plan.screen_turn => [include_str!("../swift/ScreenOrientation.swift")]);
            swift_sources!(swift; selected.system_scheme => [include_str!("../swift/SystemScheme.swift")]
                else include_str!("../swift/GeometryOnly.swift"));
            swift_sources!(swift; selected.account.is_some() && selected.reads_screen() => [r#"@MainActor @_cdecl("exact_account_display") func accountDisplay(_ id: UInt64) -> UInt32 {
  var reading = SchemeReading()
  reading.read(fullscreen: false)
  if let window = NSApp.windows.first(where: { ($0 as? ExactWindow)?.sessionView?.sessionId == id }) {
    sampleOrientation(window, &reading)
  }
  return reading.display
}
"#]);
            swift_sources!(swift; display != 0 => [include_str!("../swift/DisplayPreferences.swift")]);
            swift_sources!(swift; display == 0 && selected.system_scheme => [r#"extension WindowSource { @inline(__always) func followDisplay() {} }
"#]);
            swift_sources!(swift; display != 0 && !selected.show_borders && !selected.grouped_rows => [r#"@inline(__always) func macShowsBorders() -> Bool { false }
@inline(__always) func observeMacBorders(_: @escaping @MainActor () -> Void) -> NSObject? { nil }
"#]);
        } else {
            if selected.origin {
                bindings! { header, swift, prefix;
                    true, "int32_t", "resize_with_insets",
                        "void *, float, float, float, ExactSafeAreaInsets" => "let exact_session_resize_with_insets";
                }
            }
            swift.push_str(include_str!("../swift/ViewInsets.swift"));
        }
        if selected.window_corners {
            if selected.worker_engine || selected.origin {
                bindings! { header, swift, prefix;
                    true, "int32_t", "window_corners",
                        "void *, float, float, float, float, float, float, float, float" => "let exact_session_window_corners";
                }
            }
            swift.push_str(include_str!("../swift/WindowCorners.swift"));
        }
        swift.push_str(include_str!("../swift/Viewport.swift"));
    } else {
        swift.push_str(
            r#"
@MainActor struct AppViewport {
  let opening = false
  var cover: Bool { false }
  private var lastSize: CGSize = .zero
  func stop() {}

  mutating func start(_ view: SessionView, _ session: UnsafeMutableRawPointer) {
    lastSize = view.bounds.size
  }

  @inline(__always) func applied(_ view: SessionView, _ session: UnsafeMutableRawPointer, _ revision: Revision) {}

  mutating func resize(_ view: SessionView, _ session: UnsafeMutableRawPointer) -> Int32 {
    let size = view.bounds.size
    guard size.width > 0, size.height > 0, size != lastSize || previewFontChanged(view) else { return 0 }
    guard exact_session_resize(session, Float(size.width), Float(size.height), previewFont(view) ?? Float(NSFont.systemFontSize)) else { return -1 }
    lastSize = size
    return 1
  }
}
@inline(__always) private func previewFont(_: some NSView) -> Float? { nil }
@inline(__always) private func previewFontChanged(_: some NSView) -> Bool { false }
"#,
        );
    }
    swift_sources!(swift; selected.system_scheme => [include_str!("../swift/ScriptScheme.swift")]
        else "@inline(__always) func scriptScheme(_: some NSView, _ scheme: UInt32) -> UInt32 { scheme }\n");
    emit_host_init_and_window_links(selected, swift);
    crate::links_desktop::emit_live_regions(selected, swift);
    crate::links_desktop::emit_default_focus(selected, swift);
    crate::links_desktop::emit_access_actions(selected, swift);
    crate::links_desktop::emit_spoken_details(selected, swift);
    crate::links_desktop::emit_disclosures(selected, swift);
    crate::links_desktop::emit_spinbuttons(selected, swift);
    if selected.archive_plan.mac_meter {
        header.push_str(
            "bool exact_snapshot_meter(const void *, uint32_t, float *, float *, float *);\n",
        );
        header.push_str("bool exact_revision_meter(const void *, size_t, uint32_t *);\n");
        swift.push_str(include_str!("../swift/Meter.swift"));
    }
    crate::links_desktop::emit_button_spinner(selected, swift);
    if selected.choice_states || selected.collects_menu_rows() {
        use exact_scene::state::{CHECKED, PRESSED, SELECTED};
        let mask = CHECKED | PRESSED | SELECTED;
        writeln!(swift, "let macChoiceMask: UInt32 = {mask}").unwrap();
    }
    swift_sources!(swift; selected.choice_states => [include_str!("../swift/Choices.swift")]
        else r#"typealias MacChoiceBox = MacDisclosureBox
@inline(__always) func syncMacChoice(_ view: SceneControlView, _ snapshot: Snapshot) {}
@inline(__always) func paintMacChoice(_ view: SceneControlView, _ layer: CALayer, _ pressed: Bool) {}
"#);
    swift_sources!(swift; selected.tab_indices => [r#"let macHasTabRanks = true
private func macTabRank(_ row: ExactSceneKeyboardHints) -> Int64? {
  row.flags & 1 != 0 ? row.rank : nil
}
func macTabRank(_ snapshot: Snapshot, _ id: UInt32) -> Int64? {
  snapshot.row(id, .keyboardhints).flatMap(macTabRank)
}
func macTabRanksChanged(_ revision: Revision, _ before: Snapshot) -> Bool {
  revision.keyboard_hints.contains { macTabRank(before, $0.node) != macTabRank($0) }
    || revision.removals.contains {
      $0.table == SceneTable.keyboardhints.rawValue && macTabRank(before, UInt32($0.key)) != nil
    }
}
"#] else r#"let macHasTabRanks = false
@inline(__always) func macTabRank(_ snapshot: Snapshot, _ id: UInt32) -> Int64? { nil }
@inline(__always) func macTabRanksChanged(_ revision: Revision, _ before: Snapshot) -> Bool { false }
"#);
    if selected.archive_plan.box_transforms {
        let forms = selected.form_controls && selected.native_hints;
        for (enabled, class) in [
            (selected.field, "SceneTextField"),
            (selected.field, "SceneSecureTextField"),
            (selected.field, "SceneTextAreaView"),
            (selected.field, "SceneTextAreaScroll"),
            (forms, "MacFormView"),
            (forms, "MacSwitch"),
            (forms, "MacCheckbox"),
            (forms, "MacSlider"),
            (forms, "MacSelectButton"),
            (forms && selected.archive_plan.date_picker, "MacTimePicker"),
            (forms && selected.day_picker, "MacDatePicker"),
            (forms && selected.archive_plan.file_picker, "MacFilePicker"),
            (forms && selected.archive_plan.color_well, "MacColorWell"),
            (forms && selected.stepper, "MacStepper"),
        ] {
            if enabled {
                writeln!(
                    swift,
                    r#"extension {class} {{
  override func accessibilityFrame() -> NSRect {{
    projectedFrame() ?? super.accessibilityFrame()
  }}
}}"#
                )
                .unwrap();
            }
        }
    } else {
        swift.push_str("typealias MacListView = NSView\n");
        swift_sources!(swift; selected.links && (selected.inline_paragraphs || selected.origin) => [
            "extension NSView { @inline(__always) func projectedFrame(_: NSRect) -> NSRect? { nil } }\n"
        ]);
    }
    swift_sources!(swift; selected.archive_plan.mac_access_sets => [
        &format!("private let macTreeExpanded: UInt32 = {}, macTreeCollapsed: UInt32 = {}\n", exact_scene::state::EXPANDED, exact_scene::state::COLLAPSED),
        include_str!("../swift/AccessSets.swift")
    ] else if selected.archive_plan.box_transforms {
        "typealias MacCollectionView = MacListView\nextension NSView { @inline(__always) func clearMacCollection() {} }\n"
    } else {
        include_str!("../swift/NoAccessSets.swift")
    });
    if !selected.archive_plan.choice_keys {
        swift.push_str("@inline(__always) func focusMacChoice(_: SessionView, _: UInt32) {}\n");
    }
    if selected.archive_plan.choice_keys {
        header.push_str(exact_apple_tool::selection::CHOICE_HEADER);
        writeln!(
            swift,
            "let choiceUnavailable: UInt32 = {}",
            exact_scene::state::ARIADISABLED | exact_scene::state::HIDDEN
        )
        .unwrap();
        writeln!(swift, "let windowChoices = {}", selected.window_choices).unwrap();
        swift.push_str(include_str!("../../../apple/scene/ChoiceKeys.swift"));
        swift.push_str(include_str!("../swift/ChoiceCommands.swift"));
    } else if selected.archive_plan.mac_key_groups {
        swift.push_str(r#"
func choiceControlled(_: Snapshot, _: UInt32) -> Bool { false }
func choiceList(_: Snapshot, _: UInt32, _: FocusStop) -> Bool { false }
func choiceHidden(_: Snapshot, _: UInt32, _: UInt32) -> Bool { false }
extension MacKeyGroups {
  static func choiceInput(_: NSEvent) -> String? { nil }
  static func choiceCommand(_: NSEvent, _: SessionView, _: Snapshot, _: FocusGroup, _: FocusStop) -> Bool { false }
}
"#);
    }
    if selected.archive_plan.mac_key_groups {
        header.push_str(exact_apple_tool::selection::FOCUS_HEADER);
    }
    swift_sources!(swift; selected.archive_plan.mac_key_groups => [
        &format!("private let macGroupSelected: UInt32 = {}\n", exact_scene::state::SELECTED),
        r#"/// The engine marks a toolbar with `aria-orientation="vertical"`.
private func macVerticalToolbar(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  let hints: ExactSceneKeyboardHints? = snapshot.row(id, .keyboardhints)
  return hints.map { $0.flags & (1 << 6) != 0 } ?? false
}
"#,
        include_str!("../../../apple/scene/FocusGroup.swift"),
        include_str!("../swift/GroupKeys.swift")
    ] else r#"struct MacKeyGroups {
  static let enabled = false
  struct Held {}
  @inline(__always) func moved(_: SessionView, _: Snapshot) -> Bool { false }
  @inline(__always) func rank(_: UInt32, _: Snapshot) -> Int64? { nil }
  @inline(__always) func asked(_: UInt32, _: Snapshot) -> Bool? { nil }
  @inline(__always) func read(_: SessionView, _: Snapshot, _: (UInt32) -> NSView?) {}
  @inline(__always) static func move(_: NSEvent, _: @autoclosure () -> SessionView?, in _: NSWindow?) -> Bool { false }
  @inline(__always) static func hold(_: SessionView) -> Held { Held() }
  @inline(__always) static func recover(_: Held, _: SessionView) {}
}
"#);
    let list_keys = selected.list_keys();
    swift_sources!(swift; list_keys => [include_str!("../swift/ListKeys.swift")]
        else r#"@inline(__always) func focusMacList(_ row: SceneControlView) {}
@inline(__always) func macSelectionRow(_ scene: Snapshot, _ id: UInt32) -> Bool { false }
@inline(__always) func macListKeyView(_ view: NSView) -> NSView? { nil }
@inline(__always) func macListTabOrigin(_ view: NSView) -> UInt32? { nil }
@inline(__always) func macListKeyNode(_ focused: NSResponder?) -> UInt32? { nil }
@inline(__always) func macListStopsChanged(_ revision: Revision, _ before: Snapshot) -> Bool { false }
"#);
    if list_keys {
        use exact_scene::state::{BOUNDLIST, SELECTIONMODE};
        writeln!(swift, "let macBoundListMask: UInt32 = {BOUNDLIST}").unwrap();
        writeln!(swift, "let macBoundRowMask: UInt32 = {SELECTIONMODE}").unwrap();
    }
    swift_sources!(swift; selected.list_delete => [r#"@MainActor func addMacListDelete(to menu: NSMenu) {
  menu.addItem(
    withTitle: macMenuTitle("Delete"), action: #selector(NSText.delete(_:)), keyEquivalent: "")
}
"#] else "@MainActor @inline(__always) func addMacListDelete(to _: NSMenu) {}\n");
    swift_sources!(swift; selected.retain_focus => [r#"func macRetainsFocus(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  var node: UInt32? = id
  while let at = node {
    if let row: ExactSceneKeyboardHints = snapshot.row(at, .keyboardhints), row.flags & 2 != 0 { return true }
    node = UInt32(exactly: snapshot.parent(at))
  }
  return false
}
"#] else "@inline(__always) func macRetainsFocus(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }\n");
    swift_sources!(swift; selected.return_presses => [r#"func macReturnPresses(_ control: SceneControlView) -> Bool {
  guard let snapshot = control.enclosingSessionView()?.snapshot else { return false }
  var node: UInt32? = control.nodeId
  while let at = node {
    if let row: ExactSceneKeyboardHints = snapshot.row(at, .keyboardhints), row.flags >> 2 & 3 != 0 {
      return row.flags >> 2 & 3 == 2
    }
    node = UInt32(exactly: snapshot.parent(at))
  }
  return false
}
"#] else "@inline(__always) func macReturnPresses(_ control: SceneControlView) -> Bool { false }\n");
    hooks! { swift, selected.archive_plan.access_options;
        @MainActor "clearMacAccessValue(_ box: SceneBoxView)" => [r#"{
  if box.accessibilityValue() is String { box.setAccessibilityValue(nil) }
}"#];
    }
    let hints = selected.archive_plan.button_hints;
    hooks! { swift, selected.tooltips || hints;
        "macHasTitle(_ snapshot: Snapshot, _ id: UInt32) -> Bool" =>
            "exact_snapshot_row(snapshot.raw, SceneTable.advisorytitle.rawValue, UInt64(id)) != nil", "false";
    }
    if hints {
        swift.push_str(include_str!("../swift/Hints.swift"));
        swift_sources!(swift; selected.archive_plan.access_options => [include_str!("../swift/AccessOptions.swift")] else
            "@inline(__always) func macAdvice(_ snapshot: Snapshot, _ id: UInt32) -> String { snapshot.sideText(id, .advisorytitle) }
@MainActor @inline(__always) func applyMacAccessOptions(_ control: NSView, _ snapshot: Snapshot, _ id: UInt32) {}
");
    } else {
        hooks! { swift, selected.tooltips;
            "macAdvisoryTitle(_ snapshot: Snapshot, _ id: UInt32) -> String?" => [r#"{
  let text = snapshot.sideText(id, .advisorytitle)
  return text.isEmpty ? nil : text
}"#], "nil";
            @MainActor "applyMacTitle(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32)" => [r#"{
  let help = macAdvisoryTitle(snapshot, id)
  if view.toolTip != help {
    view.toolTip = help
    view.setAccessibilityHelp(help)
    if view is SceneLinkTextView { MacInlineToolTips.changed(view) }
  }
}"#];
        }
    }
    let tabs = selected.segmented_controls();
    let title_segments = selected.archive_plan.title_segments && selected.nav_chrome;
    swift_sources!(swift; tabs || title_segments => [include_str!("../swift/Segments.swift")]);
    swift_sources!(swift; tabs => [include_str!("../swift/TabStrip.swift"), include_str!("../../../apple/controls/SegmentWarnings.swift"), &format!(r#"let macSelectedMask: UInt32 = {}
let macCheckedMask: UInt32 = {}
let macCustomSegmentsMask: UInt32 = {}
func macTabContainer(_ snapshot: Snapshot, _ id: UInt32) -> Bool {{
  macTabContainer(snapshot.role(id))
}}
func macTabContainer(_ role: SceneRole) -> Bool {{
  ({} && role == .tablist) || ({} && role == .radiogroup)
}}
"#,
        exact_scene::state::SELECTED,
        exact_scene::state::CHECKED,
        exact_scene::state::CUSTOMSEGMENTS,
        selected.tab_strips,
        selected.radio_strips,
    )] else r#"@inline(__always) func macTabContainer(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }
@inline(__always) func macTabContainer(_ role: SceneRole) -> Bool { false }
@MainActor func cacheMacDisplay(_ host: SessionView, _ view: NSView, _ area: NSRect, _ bitmap: NSBitmapImageRep) {
  view.cacheDisplay(in: area, to: bitmap)
}
"#);
    hooks! { swift, tabs;
        @MainActor "syncMacTabs(_ host: SessionView, _ snapshot: Snapshot, _ ids: [UInt32])" =>
            "MacTabStrip.sync(host, snapshot, ids)";
        @MainActor "macTabKeyView(_ view: NSView?) -> NSView?" => "MacTabStrip.inGroup(view)", "nil";
        @MainActor "macTabFocusNode(_ view: NSView) -> UInt32?" => "(view as? MacTabStrip)?.selectedNode", "nil";
    }
    let panes = selected.archive_plan.pane_choice;
    swift_sources!(swift; selected.tab_sidebar || panes => [
        include_str!("../swift/SidebarPage.swift"),
        optional(!selected.tab_sidebar, r#"
@MainActor func placeMacPage(_ window: ExactWindow, _ page: SessionView) {
  window.contentView = MacSidebarPage(page, minimumHeight: window.contentMinSize.height)
}
"#)
    ]);
    swift_sources!(swift; selected.tab_sidebar => [
        include_str!("../swift/TabSidebar.swift"),
        if selected.archive_plan.mac_sidebar_sections {
            include_str!("../swift/SidebarSections.swift")
        } else {
            "typealias WindowSidebar = MacTabSidebar\n"
        }
    ]);
    swift_sources!(swift; (selected.tab_sidebar || panes) && !selected.archive_plan.bar_placement => [
        "@MainActor func syncMacSidebar(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) {\n",
        optional(selected.tab_sidebar, "  updateMacSidebar(host, snapshot, revision)\n"),
        optional(panes, "  host.syncRouteHeader()\n"),
        "}\n"
    ]);
    swift_sources!(swift; selected.custom_sidebar => [include_str!("../swift/CustomSidebar.swift")] else r#"@MainActor @inline(__always) func customSidebarContainer(_ tabs: NSView) -> NSView { tabs }
@MainActor @inline(__always) func macSyncCustomSidebar(_ sidebar: AnyObject, _ snapshot: Snapshot) -> Bool { false }
@MainActor @inline(__always) func macCustomSidebarPane(_ host: SessionView) -> NSView? { nil }
"#);
    let menus = selected.sidebar_menus && selected.context_menus && selected.native_hints;
    swift_sources!(swift; menus => [
        include_str!("../swift/SidebarMenus.swift")
    ] else "@inline(__always) func macSidebarOffset(_ host: SessionView, _ id: UInt32, _ point: NSPoint) -> NSPoint? { nil }\n");
    swift_sources!(swift; selected.sidebar_drops && selected.local_drops => [
        include_str!("../swift/SidebarDrops.swift")
    ]);
    swift_sources!(swift; !selected.sidebar_drops && selected.local_drops => [
        "@inline(__always) func macSidebarDropPath(_ host: SessionView, _ point: NSPoint, _ root: NSView, _ scene: Snapshot, _ item: LocalLinkTransfer, commit: Bool) -> DropPath? { nil }\n"
    ]);
    swift_sources!(swift; selected.tab_sidebar || selected.archive_plan.pane_choice =>
        [include_str!("../swift/SidebarCommand.swift")]
        else "@inline(__always) func macSidebarItem(_ main: NSMenu) -> NSMenuItem? { nil }\n");
    emit_scroll_and_recycle_links(selected, header, swift);
    if selected.archive_plan.interest {
        for (name, delay) in ["Hover", "Focus"].into_iter().zip(selected.tooltip_delays) {
            let delay = delay.map_or_else(|| "nil".to_string(), |n| n.to_string());
            swift.push_str(&format!("let mac{name}Delay: Int? = {delay}\n"));
        }
    }
    swift_sources!(swift; selected.archive_plan.interest => [include_str!("../swift/Interest.swift")]
        else r#"
typealias MacInterestControl = MacChoiceBox
struct MacInterest {
  var sheet: NSView? { nil }
  @inline(__always) func track(_ host: SessionView, _ pane: @autoclosure () -> NSView?) {}
  var shown: UInt32? { nil }
  @inline(__always) func update(_ host: SessionView, _ hit: NSView?, keyboard: Bool) {}
  @inline(__always) func stale(_ id: UInt32, _ snapshot: Snapshot) -> Bool { false }
  @inline(__always) func closed(_ id: UInt32) {}
  @discardableResult @inline(__always) func dismiss(_ host: SessionView) -> Bool { false }
}
"#);
    emit_router_and_href_links(selected, header, swift);
    emit_dialog_and_menu_links(selected, swift);
    crate::links_toolbar::emit_toolbar_links(selected, swift);
    emit_material_and_scope_links(selected, swift);
}

fn emit_host_init_and_window_links(selected: &SelectedPlan, swift: &mut String) {
    crate::links_desktop::emit_workspace_links(selected, swift);
    let editor = "(host.views[id] as? SceneTextAreaScroll)?.textArea";
    let key_view = if selected.field { editor } else { "nil" };
    swift_sources!(swift; selected.workspace => [r#"@MainActor func workspaceKeyView(_ host: SessionView, _ id: UInt32) -> NSView? {
  (host.workspaceStorage as? MacWorkspace)?.keyView(id) ?? "#, editor, "\n}\n"]
        else &format!("@inline(__always) func workspaceKeyView(_ host: SessionView, _ id: UInt32) -> NSView? {{ {key_view} }}\n"));
    swift_sources!(swift; selected.field || (selected.text_selection && selected.native_hints) => [r#"@MainActor func addMacServices(to menu: NSMenu) {
  let services = NSMenu(title: macMenuTitle("Services"))
  menu.insertItem(withTitle: services.title, action: nil, keyEquivalent: "", at: 0).submenu =
    services
  menu.insertItem(.separator(), at: 1)
  // Registering takes several milliseconds. Launch does not wait for it.
  DispatchQueue.main.async { NSApp.servicesMenu = services }
}
"#] else "@inline(__always) func addMacServices(to menu: NSMenu) {}\n");
    // Commands and the replay of early editing keys look menus up. Other apps skip the writes.
    hooks! { swift, selected.has_menu_host() || (selected.opening_keys && selected.field);
        "identifyMacMenu(_ item: NSMenuItem, _ name: String)" =>
            "item.identifier = NSUserInterfaceItemIdentifier(name)";
    }
    if selected.menu_titles && selected.menu_languages {
        swift.push_str(include_str!("../swift/MenuLanguage.swift"));
    } else {
        hooks! { swift, selected.menu_titles;
            "macMenuTitle(_ name: String) -> String" =>
                "(Bundle.main.object(forInfoDictionaryKey: \"ExactMenuTitles\") as? [String: String])?[name] ?? name", "name";
        }
    }
    hooks! { swift, selected.menu_titles;
        "macAppMenuTitle(_ verb: String) -> String" =>
            "macMenuTitle(verb + \" %@\").replacingOccurrences(of: \"%@\", with: macAppName)", "\"\\(verb) \\(macAppName)\"";
    }
    swift_sources!(swift; !selected.field => [r#"@inline(__always) func addMacPlainPaste(to menu: NSMenu) {}
@inline(__always) func macWorkspaceComposing(_ host: SessionView) -> Bool { false }
@inline(__always) func finishAppFieldComposition(_ host: SessionView) -> Bool { false }
@inline(__always) func prepareAppFieldPress(_ host: SessionView, action: UInt32? = nil, _ valid: () -> Bool) -> Bool { true }
"#]);
    let drag = selected.drag_links && selected.hrefs && selected.native_hints;
    swift_sources!(swift; selected.private_drags => [
        include_str!("../swift/PrivateDrag.swift")
    ] else r#"@inline(__always) func macDragTypes(_ types: [NSPasteboard.PasteboardType]) -> [NSPasteboard.PasteboardType] { types }
@inline(__always) func markPrivateDrag(_ item: NSPasteboardItem) -> Bool { false }
"#);
    swift_sources!(swift; drag || selected.local_drops => [
        include_str!("../../../apple/motion/LocalTransfer.swift")
    ]);
    if selected.local_drops {
        hooks! { swift, drag;
            @MainActor "macLocalTransfer(_ sender: NSDraggingInfo?) -> LocalLinkTransfer?" =>
                "(sender?.draggingSource as? LinkSource)?.localTransfer", "nil";
        }
    }
    swift_sources!(swift; selected.imports_files() => [
        include_str!("../../../apple/scene/PickedFiles.swift"),
        include_str!("../swift/ImportedFiles.swift")
    ] else r#"struct MacImportedFiles {
  @inline(__always) func close() {}
}
"#);
    swift_sources!(swift; selected.file_drops => [
        include_str!("../../../apple/motion/FileDropFilter.swift"),
        include_str!("../swift/FinderDrop.swift")
    ] else r#"struct MacFileDrops {
  @inline(__always) func close() {}
  @inline(__always) func begin() {}
  @inline(__always) func ended(_ sender: NSDraggingInfo) {}
  @inline(__always) func exit(_ sender: NSDraggingInfo?) {}
  @inline(__always) func route(_ sender: NSDraggingInfo, on host: SessionView, commit: Bool) -> Bool? { nil }
}
"#);
    swift_sources!(swift; selected.local_drops => [
        include_str!("../../../apple/motion/LocalDrop.swift"),
        include_str!("../swift/DropLinks.swift")
    ] else r#"@inline(__always) func isLocalDropHit(_ box: SceneBoxView) -> Bool { false }
extension SessionView { @inline(__always) func exitLocalDrag(_ sender: NSDraggingInfo?) {} }
extension SessionView { @inline(__always) func localLinkDrop(_ sender: NSDraggingInfo, commit: Bool) -> NSDragOperation? { nil } }
"#);
    swift.push_str(
        "@inline(__always) @MainActor func initMacOptionalHosts(_ host: SessionView) {\n",
    );
    swift_sources! { swift;
        selected.module_launch => [r#"  if host.isPrimaryWindow, let app = NSApp.delegate {
    AppModuleHost.move(from: app, to: host)
    AppModuleHost.attached(to: host)?.forEachModule { $0.context.displayView = host }
  }
"#];
        selected.selection_colours => ["  host.observeSelectionWindows()\n"];
        selected.has_menu_host() => ["  let mh = MacMenuHost(); mh.host = host; host.menuHostStorage = mh\n"];
        selected.has_menu_host() && selected.pad_buttons => ["  hearPads(mh)\n"];
        selected.dialogs => ["  let dh = MacDialogHost(); dh.host = host; host.dialogHostStorage = dh\n"];
        selected.field => ["  let dd = MacDragDropHost(); dd.host = host; dd.register(on: host); host.dragDropHostStorage = dd\n"];
        selected.local_drops => ["  host.registerForDraggedTypes(macDragTypes([.string, .html, .fileURL]))\n"];
    }
    swift.push_str("}\n");

    hooks! { swift, selected.field;
        @MainActor "validateAppDrag(_ host: SessionView, _ sender: NSDraggingInfo) -> NSDragOperation" =>
            "(host.dragDropHostStorage as? MacDragDropHost)?.validateDrag(sender, in: host) ?? []", "[]";
        @MainActor "performAppDrop(_ host: SessionView, _ sender: NSDraggingInfo) -> Bool" =>
            "(host.dragDropHostStorage as? MacDragDropHost)?.performDrop(sender, in: host) ?? false", "false";
    }
}

fn emit_scroll_and_recycle_links(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    if selected.scroll && selected.archive_plan.scroll_zoom {
        exact_apple_tool::build::scroll_zoom::emit(false, header, swift);
        swift.push_str(include_str!("../swift/ScrollZoom.swift"));
        if selected.native_hints {
            *swift += exact_apple_tool::build::scroll_zoom::DOUBLE_TAP;
        }
        if selected.archive_plan.images {
            *swift += "@MainActor func zoomSource(_ child: NSView) -> String? { (child as? SceneImageView)?.photoSource }\n";
            *swift += "@MainActor func zoomSize(_ child: NSView) -> CGSize { (child as? SceneImageView)?.photoSize ?? child.bounds.size }\n";
        }
        swift.push_str(include_str!("../swift/ScrollZoomApply.swift"));
    }
    let paint_margin = selected.scroll && selected.archive_plan.scroll_clip;
    if paint_margin {
        exact_apple_tool::build::scroll_clip::emit(false, header, swift);
        swift.push_str(include_str!("../swift/ScrollPaint.swift"));
    }
    let active = selected.scroll && selected.worker_engine && !selected.origin;
    bindings! { header, swift, "exact_worker_";
        active, "void", "scroll_active", "void *, bool" => "let setAppScrollActive";
    }
    swift_sources!(swift; selected.scroll && !active => ["@inline(__always) func setAppScrollActive(_ session: UnsafeMutableRawPointer, _ active: Bool) {}\n"]);
    swift_sources!(swift; selected.border_patterns && !selected.uniform => [
        include_str!("../../../apple/border/BorderPatterns.swift"),
        include_str!("../swift/PatternedEdges.swift")
    ]);
    swift_sources!(swift; selected.text_shadow && selected.native_hints && !selected.uniform => [
        if selected.box_shadow { "" } else { exact_scene::SHADOW_SWIFT },
        include_str!("../swift/TextShadow.swift")
    ]);
    swift_sources!(swift; selected.scroll || (selected.box_shadow && selected.native_hints) => [include_str!("../swift/BitmapCache.swift")]);
    swift_sources!(swift; !selected.scroll => ["@inline(__always) func appRowImage(_ view: NSView, _ label: MacLabel, _ ink: CGColor, _ scale: CGFloat, _ space: CGColorSpace, _ draw: () -> CGImage?, centered: Bool = false) -> CGImage? { draw() }\n"]);
    if selected.grouped_rows {
        let metric = exact_schema::metrics::named("-exact-grouped-separator-end").unwrap();
        let exact_schema::MetricValue::Number(end) = metric.macos else {
            panic!("the Mac separator inset must resolve to points")
        };
        swift.push_str(&format!("let macGroupedLineInset: CGFloat = {end}\n"));
    }
    swift_sources!(swift; selected.grouped_rows => [
        include_str!("../../../apple/list-placement/GroupedTitle.swift"),
        include_str!("../swift/GroupedLines.swift")
    ]
        else r#"struct MacGroupedLines {
  var active: Bool { false }
  @inline(__always) func clear() {}
  @inline(__always) func paint(_ layer: CALayer, _ fill: CALayer?, _ dark: Bool) {}
}
@inline(__always) func applyMacGroupedLines(_ host: SessionView, _ snapshot: Snapshot, _ ids: [UInt32], _ sites: some Sequence<ExactSceneSite>) {}
"#);
    swift_sources!(swift; selected.grouped_rows || selected.show_borders => [include_str!("../swift/ShowBorders.swift")]);
    swift_sources!(swift; selected.pinned_headers => [
        include_str!("../../../apple/list-placement/SectionPinning.swift"),
        include_str!("../swift/SectionHeaders.swift")
    ]
        else r#"struct MacHeaderFace: Equatable {
  static func pins(_ node: ExactSceneNode) -> Bool { false }
  var pinned: Bool { false }
  func ground(_ dark: Bool) -> CGColor? { nil }
}
struct MacSectionHeaders {
  func reset() {}
  func position(_ list: NSScrollView) {}
}
@inline(__always) func applyMacSectionHeaders(_ host: SessionView, _ snapshot: Snapshot, _ ids: [UInt32], changed: Set<UInt32>?) {}
"#);
    swift_sources!(swift; orders_items(selected) => [
        include_str!("../swift/ItemOrder.swift"),
        &reading_order(selected, "SceneBoxView", "enclosingSessionView()"),
        &reading_order(selected, "ExactWindow", "sessionView")
    ]
        else "@inline(__always) func macReadingOrder(_: SessionView?, _ sorted: [NSAccessibilityElementProtocol]?) -> [NSAccessibilityElementProtocol]? { sorted }\n");
    swift_sources!(swift; selected.scroll && selected.indicator_flash => [
        include_str!("../swift/IndicatorFlash.swift")
    ] else "@inline(__always) func flashIndicators(_: SessionView, _: UInt32) {}\n");
    swift_sources!(swift; selected.scroll && selected.reveal => [
        include_str!("../../../apple/reveal/RevealOffset.swift"),
        include_str!("../swift/Reveal.swift")
    ]
        else "struct MacReveal { @inline(__always) func apply(_ host: SessionView, _ id: UInt32, _ kind: UInt32) {} }
@inline(__always) func carryMacReveal(_: NSView, by _: CGFloat, _ move: () -> Void) { move() }
");
    let results = selected.scroll && selected.reveal && selected.reveal_following;
    swift_sources!(swift; results => [
        include_str!("../../../apple/scene/RevealResults.swift"),
        include_str!("../swift/RevealFollowing.swift")
    ]
        else "@inline(__always) func followMacReveal(_: SessionView, _: UInt32, _: UInt32, _: UInt32?, _: (((UInt32, CGPoint) -> Void)?) -> Void) -> Bool { false }
");
    hooks! { swift, selected.scroll;
        @MainActor "macScrollIsLive(_ view: NSView) -> Bool" =>
            ["{ (view as? SceneScrollView)?.isLiveScrolling == true }"], "false";
        "isMacScrollView(_ view: NSView) -> Bool" => ["{ view is SceneScrollView }"], "false";
        @MainActor r#"revealMacKeyView(
  _ host: SessionView?, from origin: NSView? = nil, expecting field: NSView? = nil
)"# => [r#"{
  guard let host, let id = host.activeFocusedMacNodeId(), let target = host.views[id],
    field == nil || field === target, origin?.isDescendant(of: target) != true,
    !target.isHiddenOrHasHiddenAncestor,
    let window = target.window, window === macInputWindow(host)
  else { return }
  // A parent gesture must also keep the nested document under the pointer.
  let path = macScrollPath(target)
  guard !path.contains(where: macScrollIsLive) else { return }
  let (owner, box) = (target as? SceneLinkTextView)?.inlineBox ?? (target, target.bounds)
  for case let scroll as SceneScrollView in path {
    // AppKit counts the clip insets. Only the document's share scrolls away.
    let credit = scroll.documentCredit
    let doc = scroll.flippedDoc
    var rect = doc.convert(box, from: owner)
    rect.origin.x -= credit.left
    rect.origin.y -= credit.top
    rect.size.width += credit.left + credit.right
    rect.size.height += credit.top + credit.bottom
    _ = doc.scrollToVisible(rect)
  }
}"#];
        @MainActor "appDefersRestingPointer(_ hit: NSView?) -> Bool" => [r#"{
  guard let hit else { return false }
  return macScrollPath(hit).contains(where: macScrollIsLive)
}"#], "false";
        "makeMacScrollView(_ id: UInt32, host: SessionView) -> NSView" => [r#"{
  let s = SceneScrollView(nodeId: id)
  s.host = host
  return s
}"#], "SceneBoxView(nodeId: id, frame: .zero)";
        "macScrollDocumentContainer(_ view: NSView) -> NSView?" => "(view as? SceneScrollView)?.flippedDoc", "nil";
        "macScrollDocumentNode(_ view: NSView) -> UInt32?" =>
            "(view as? FlippedDocumentView)?.scrollOwner?.nodeId", "nil";
        @MainActor "deferAppScrollOrder(_ parent: NSView, _ desired: [NSView]) -> Bool" =>
            "macCoreOffMain && (parent as? FlippedDocumentView)?.deferOrder(desired) == true", "false";
        @MainActor "forwardBoxWheelToScrollOwner(_ box: NSView, _ event: NSEvent) -> Bool" => [r#"{
  guard let owner = macScrollOwner(box) else { return false }
  owner.scrollWheel(with: event)
  return true
}"#], "false";
        "scriptAppScroll(_ host: SessionView, _ id: UInt32, _ offset: Double, relative: Bool = false) -> Bool" => [r#"{
  guard let scroll = host.views[id] as? SceneScrollView else { return false }
  if !scroll.isLiveScrolling { scroll.beginScrollGesture() }
  let axis = scroll.mainAxis()
  scroll.acceptScrollRequest(axis.across ? 1 : 2)
  let clamped = max(0, min(axis.maximum, relative ? axis.offset + offset : offset))
  let other = relative ? axis.position : .zero
  let pt = axis.across ? NSPoint(x: clamped, y: other.y) : NSPoint(x: other.x, y: clamped)
  scroll.contentView.scrollToPosition(pt)
  scroll.reflectScrolledClipView(scroll.contentView)
  host.enqueueMacScroll(scroll, allowQuiet: true, interactive: true)
  host.flushMacScrollReports()
  return true
}"#], "false";
        "scriptAppScrollSettle(_ host: SessionView, _ id: UInt32) -> Bool" => [r#"{
  guard let scroll = host.views[id] as? SceneScrollView else { return false }
  scroll.finishScrollSettle()
  return true
}"#], "false";
    }
    swift_sources!(swift; selected.scroll => [
        include_str!("../../../apple/list-placement/AppliedPlacement.swift"),
        include_str!("../swift/StripReader.swift"),
        include_str!("../swift/DeferredDisplays.swift"),
        r#"@MainActor func configureMacScrollView(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView, _ testId: String?, _ axHidden: Bool) -> Bool {
  guard let scroll = view as? SceneScrollView else { return false }
  scroll.host = host
  let extent: ExactSceneScrollExtent? = snapshot.row(id, .scrollextent)
  scroll.reportAxis = extent?.report_axis ?? 0
"#,
        optional(selected.overscroll, "  scroll.overscrollY = extent?.overscroll_y ?? 0\n"),
        optional(selected.refresh, "  MacRefreshControl.sync(scroll, id, snapshot)\n"),
        optional(selected.scroll_policy || selected.scroller_style, "  let policy: ExactSceneScrollPolicy? = snapshot.row(id, .scrollpolicy)\n"),
        if selected.scroller_style {
            "  scroll.setScrollerStyle(overlay: (policy?.indicators ?? 0) & 4 != 0, launch: host.scrollGeometry.scrollerStyle)\n"
        } else {
            "  scroll.setScrollerStyle(overlay: false, launch: host.scrollGeometry.scrollerStyle)\n"
        },
        optional(selected.scroll_policy, r#"  scroll.setScrollPolicy(policy.map { row in
    MacScrollPolicy(
      manual: row.mode == 4, automaticIndicators: row.indicators & 3 != 2,
      content: NSEdgeInsets(
        top: CGFloat(row.content_top), left: CGFloat(row.content_left),
        bottom: CGFloat(row.content_bottom), right: CGFloat(row.content_right)),
      track: NSEdgeInsets(
        top: CGFloat(row.vertical_top), left: CGFloat(row.horizontal_left),
        bottom: CGFloat(row.vertical_bottom), right: CGFloat(row.horizontal_right)))
  }, placing: true)
"#),
        r#"  if macosHasScrollIndicators, let node = snapshot.node(id) {
    scroll.setIndicators(
      hidden: node.flags & SceneFlag.scrollbarHidden != 0,
      thin: node.flags & SceneFlag.scrollbarThin != 0)
  }
  scroll.snapAxis = macosHasSnap ? (snapshotSnapPortRow(snapshot, id)?.axes ?? 0) : 0
  let paint = snapshot.row(id, .paint) ?? ExactScenePaint()
  scroll.fill = (paint.background_light, paint.background_dark)
  scroll.applyRoundedClip(
    radius: CGFloat(paint.top_left_x),
    border: NSEdgeInsets(
      top: CGFloat(paint.top), left: CGFloat(paint.left),
      bottom: CGFloat(paint.bottom), right: CGFloat(paint.right))"#,
        optional(paint_margin, ", margin: scrollPaintMargin(snapshot, id)"),
        r#")
  // A content-derived name could visit every mounted row on each scroll.
  let label: ExactSceneLabel? = snapshot.row(id, .label)
  scroll.syncAccessibility(label: label == nil ? "" : snapshot.name(id), identifier: testId ?? "", hidden: axHidden)
  return true
}
func appRowRecycleContainsOld(_ plan: MacRowRecyclePlan, _ id: UInt32) -> Bool {
  plan.contains { $0.old == id }
}
"#
    ] else r#"@inline(__always) func deferMacScrollText(_ view: NSView) -> Bool { false }
@inline(__always) func trimMacScrollReports(_ host: SessionView) -> Bool { true }
struct MacScrollReports {
  var quietHitCount: Int { 0 }
  var postedCount: Int { 0 }
  func cancel() {}
  func revisitOrder(_ parents: inout [ObjectIdentifier: NSView]) {}
}
extension SessionView {
  var scrollReports: MacScrollReports { MacScrollReports() }
  @inline(__always) func prepareMacRowRecycle(_ snapshot: Snapshot, _ revision: Revision, _ removed: [UInt32]) -> Int { 0 }
  @inline(__always) func detachMacRecycledViews(_ plan: Int) -> Int { 0 }
  @inline(__always) func adoptMacRecycledViews(_ detached: Int) {}
}
@inline(__always) func appRowRecycleContainsOld(_ plan: Int, _ id: UInt32) -> Bool { false }
@inline(__always) func updateAppScrollExtent(
  _ view: NSView, _ extent: @autoclosure () -> CGSize, paneSize: CGSize? = nil,
  extentDirty: Bool = true, place: () -> Void = {}
) { place() }
@inline(__always) func configureMacScrollView(_ view: NSView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView, _ testId: String?, _ axHidden: Bool) -> Bool { false }
@discardableResult @inline(__always) func flushAppScrollReports(_ host: SessionView, beforeDrop: Bool = false) -> Bool { true }
"#);
}

/// Whether a route's sheet has a toolbar and a title of its own.
pub(crate) fn route_toolbars(selected: &SelectedPlan) -> bool {
    selected.route_sheets && selected.captured.is_some() && !selected.origin
}

/// AppKit sorts the children of each object a client can ask, including a window.
pub(crate) fn reading_order(selected: &SelectedPlan, class: &str, host: &str) -> String {
    let order = "accessibilityChildrenInNavigationOrder()";
    let source = format!("extension {class} {{\n  override func {order} -> [NSAccessibilityElementProtocol]? {{ macReadingOrder({host}, super.{order}) }}\n}}\n");
    optional(orders_items(selected), &source).to_owned()
}

pub(crate) fn orders_items(selected: &SelectedPlan) -> bool {
    selected.item_order || selected.origin
}

fn emit_material_and_scope_links(selected: &SelectedPlan, swift: &mut String) {
    swift_sources!(swift; selected.material && selected.native_hints && selected.field => [include_str!("../swift/FieldMaterials.swift")]
        else r#"struct MacFieldMaterials {
  @inline(__always) func compact(floor: Int) {}
  @inline(__always) subscript(_ id: UInt32) -> NSView? { nil }
  @inline(__always) func place(_ field: NSView, _ node: ExactSceneNode, _ snapshot: Snapshot) {}
  @inline(__always) func remove(_ id: UInt32) {}
}
"#);
    let button_face = selected.button_face && selected.native_hints;
    let accent = button_face && selected.button_accent;
    if button_face {
        swift.push_str(
            "@inline(__always) func macButtonBezel(_ style: UInt32) -> MacButtonFaceSpec.Bezel {\n  switch style {\n",
        );
        for (index, name) in exact_schema::BUTTON_STYLES.iter().enumerate() {
            let style = exact_schema::button_style(name).unwrap();
            let bezel = match style.macos.trim_start_matches('~') {
                "borderless" => "borderless",
                "push-accent" if accent => "accent",
                _ => continue,
            };
            writeln!(swift, "  case {}: return .{bezel}", index + 1).unwrap();
        }
        swift.push_str("  default: return .push\n  }\n}\n");
    } else {
        swift.push_str("@inline(__always) func macButtonBezel(_ style: UInt32) -> MacButtonFaceSpec.Bezel { .push }\n");
    }
    hooks! { swift, button_face;
        "macButtonFaceSpec(_ snapshot: Snapshot, _ id: UInt32) -> MacButtonFaceSpec?" => [r#"{
  guard let row: ExactSceneButtonFace = snapshot.row(id, .buttonface) else { return nil }
  return MacButtonFaceSpec(
    style: row.style, controlSize: row.control_size,
    circlePaddingDifference: row.corner_style == 7
      ? (row.inset_left + row.inset_right) - (row.inset_top + row.inset_bottom) : nil,
    imagePlacement: row.image_placement, textAlign: row.text_align, lineBreak: row.line_break)
}"#], "nil";
    }
    hooks! { swift, accent;
        @MainActor "macApplyButtonAccent(_ face: MacButtonFace, _ accent: Bool, _ disabled: Bool)" =>
            "face.applyAccent(accent, disabled: disabled)";
    }
    let role = button_face && selected.archive_plan.destructive_button;
    swift_sources!(swift; role => [include_str!("../swift/ButtonRole.swift")]
        else "typealias MacRoleCell = MacTitleCell\n");
    if role || button_face && selected.button_shape {
        swift.push_str(
            r#"func macButtonDrawsDisabled(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  guard let row: ExactSceneButtonFace = snapshot.row(id, .buttonface) else { return false }
  return row.flags & 128 != 0 || (row.corner_style != 0 && row.corner_style != 6)
}

@MainActor func macButtonEnable(_ face: MacButtonFace, _ disabled: Bool, _ dimBox: inout Bool) {
  guard face.faceSpec.bezel != .accent else { return }
  let enabled = !disabled || !face.cell.isBordered
  if !enabled { dimBox = false }
  if face.cell.isEnabled != enabled {
    face.cell.isEnabled = enabled
    face.invalidateDisplay()
  }
}
"#,
        );
    }
    let tint = (button_face || selected.markdown_editor) && selected.button_tint;
    if tint && selected.scene_admission {
        hooks! { swift, selected.markdown_editor;
            @MainActor "retintMacTasks(_ view: NSView?)" =>
                "((view as? SceneTextAreaScroll)?.textArea as? MacTaskArea)?.needsLayout = true";
        }
    }
    swift_sources!(swift; tint => [include_str!("../swift/ButtonTint.swift")]
        else "@inline(__always) func tintMacButton(_: MacButtonFace, _: Snapshot, _: UInt32) {}\n");
    // Without `accent-color` the scene header can lack the scopes that this reads.
    swift_sources!(swift; tint && selected.scene_admission => [include_str!("../swift/ButtonAccentScopes.swift")]
        else "@inline(__always) func retintMacButtons(_: SessionView, _: Snapshot, _: Revision) {}\n");
    if !(tint && selected.scene_admission) {
        let accent = if tint { "appAccent" } else { "nil" };
        writeln!(swift, "@inline(__always) func macButtonAccent(_: Snapshot, _: UInt32) -> (light: UInt32, dark: UInt32)? {{ {accent} }}").unwrap();
    }
    if !selected.archive_plan.images {
        swift.push_str("typealias MacCaptionCell = NSButtonCell\n");
    }
    swift_sources!(swift; button_face && selected.archive_plan.button_subtitles => [include_str!("../swift/ButtonSubtitle.swift")]
        else r#"struct MacButtonStack {
  var title: String { "" }
  @inline(__always) init?(_: SessionView, _: Snapshot, _: UInt32, _: MacButtonFaceSpec?) { return nil }
  @inline(__always) func show(_: MacButtonFace, _: SessionView, _: Snapshot, _: inout MacUpdateFonts) {}
}
typealias MacTitleCell = MacCaptionCell
@inline(__always) func fitMacStack(_: NSButtonCell) -> Bool { false }
"#);
    swift_sources!(swift; button_face && selected.button_shape => [include_str!("../swift/ButtonShape.swift")]
        else "typealias MacShapedCell = MacRoleCell\n");
    swift_sources!(swift; button_face && selected.shrinking_titles => [include_str!("../swift/ButtonFit.swift")]
        else r#"@inline(__always) func newMacButtonCell() -> NSButtonCell { MacShapedCell(textCell: "") }
@inline(__always) func shrinkMacTitle(_: MacButtonFace, _: Snapshot, _: UInt32) {}
"#);
    if selected.material && selected.native_hints {
        emit_materials(swift);
    } else {
        swift.push_str(
            "@inline(__always) func isAppBackdropSubview(_ view: NSView) -> Bool { false }\n\
             @inline(__always) func macBackdropRadius(_ box: SceneBoxView) -> CGFloat? { nil }\n\
             struct MacMaterialCapture { mutating func prepare(_ view: NSView) {}\n func restore() {} }\n\
             @inline(__always) func trimMacMaterialCaches(_ host: SessionView) {}\n\
             struct MacGlassBackdrops {}\n\
             extension SessionView { @inline(__always) func prepareDialogGlass(_ opening: UInt32? = nil) {} }\n\
             @inline(__always) func removeAppMaterialFromBox(_ box: SceneBoxView, savingFor host: SessionView? = nil) {}\n\
             @inline(__always) func macHasMaterial(_ snapshot: Snapshot, _ id: UInt32) -> Bool { false }\n\
             @inline(__always) func applyAppMaterialOnBox(_ box: SceneBoxView, _ id: UInt32, _ snapshot: Snapshot, _ host: SessionView, closed: Bool) {}\n\
             @inline(__always) func refreshAppMaterialAppearance(_ box: SceneBoxView, _ ap: NSAppearance?) {}\n",
        );
    }

    swift_sources!(swift;
        selected.numerals => [
            include_str!("../../../apple/numerals/NumericText.swift"),
            include_str!("../swift/Numerals.swift")
        ];
        selected.numerals && selected.tier2 => [include_str!("../swift/GlyphNumerals.swift")]
    );
    if selected.text_labels {
        swift.push_str(
            "func macName(_ stored: @autoclosure () -> String?) -> String? { stored() }\n",
        );
    }
    swift_sources!(swift; selected.heading => [include_str!("../swift/Headings.swift")]);
    swift_sources!(swift; selected.tier2 && !selected.heading => [
        "@inline(__always) func headMacText(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32) {}\n"
    ]);
    hooks! { swift, selected.text_labels;
        // VoiceOver reads a static text by its value, as SwiftUI names it too. A selection and a
        // module's mark count in the visible text, which stays the value there.
        "nameMacText(_ view: NSView, _ snapshot: Snapshot, _ id: UInt32)" => [r#"{
  let label: ExactSceneLabel? = snapshot.row(id, .label)
  var name = label == nil ? nil : snapshot.name(id)
  if name?.isEmpty == true { name = nil }
  // Setting the value of an editor would replace its text.
  guard !(view is NSTextView) else {
    let shown = view.accessibilityValue() as? String
    return view.setAccessibilityLabel(name == shown ? nil : name)
  }
  view.setAccessibilityLabel(name)
  let text: ExactSceneText? = snapshot.row(id, .text)
  view.setAccessibilityValue((text?.selectable ?? 0) != 0 ? nil : name)
}"#];
    }
    hooks! { swift, selected.caret_color;
        @MainActor "syncAppCaret(_ host: SessionView, field: UInt32? = nil)" => [r#"{
  guard let snapshot = host.snapshot, let id = field ?? host.activeFocusedMacNodeId(),
    let view = host.views[id],
    let editor = (view as? SceneTextAreaScroll)?.textArea
      ?? ((view as? NSTextField)?.currentEditor() as? NSTextView)
  else { return }
  // The window reuses its field editor, including its previous insertion point colour.
  var color = NSColor.textInsertionPointColor
  var current: UInt32? = id
  while let node = current {
    if let scope: ExactSceneColourScope = snapshot.row(node, .colourscope),
      scope.caret != SceneScopeAccent.inherit.rawValue {
      if scope.caret == SceneScopeAccent.rgba.rawValue {
        color = packedNSColor(macViewIsDark(view) ? scope.caret_dark : scope.caret_light)
      }
      break
    }
    current = UInt32(exactly: snapshot.parent(node))
  }
  if editor.insertionPointColor != color { editor.insertionPointColor = color }
}"#];
        @MainActor "syncAppCaretRevision(_ host: SessionView, _ revision: Revision, _ topology: Bool)" => [r#"{
  if topology || !revision.scopes.isEmpty || revision.removals.contains(where: {
    $0.table == SceneTable.colourscope.rawValue
  }) {
    syncAppCaret(host)
  }
}"#];
    }
    swift_sources!(swift; selected.face_options => [include_str!("../../../apple/fonts/FaceOptions.swift")]
        else include_str!("../../../apple/fonts/FaceOptionsStub.swift"));
    swift_sources!(swift; selected.symbol_variants => [include_str!("../../../apple/image-pipeline/SymbolVariant.swift")]
        else include_str!("../../../apple/image-pipeline/SymbolVariantStub.swift"));
    swift_sources!(swift; selected.archive_plan.font_smoothing => [include_str!("../swift/FontSmoothing.swift")]
        else r#"struct MacSmoothing: Hashable {
  @inline(__always) init() {}
  @inline(__always) init(_: Snapshot, _: UInt32) {}
  @inline(__always) func apply(to _: CGContext?) {}
  @inline(__always) func apply(to _: NSTextView) {}
}
@inline(__always) func syncAppSmoothing(_: SessionView, _: Snapshot, _: Revision, mounted: [UInt32]) {}
"#);
    if selected.field {
        swift_sources!(swift; selected.archive_plan.font_smoothing => [include_str!("../swift/FieldSmoothing.swift")]
            else r#"@inline(__always) @MainActor func macPlaceholderLabel() -> NSTextField { MacPlaceholderLabel(labelWithString: "") }
@inline(__always) func smoothMacCell(_: NSView?) {}
@inline(__always) func smoothMacEditor(_: NSView?, _: NSText?) {}
"#);
    }
    hooks! { swift, selected.scene_admission;
        "macAuthoredAppearance(_ snapshot: Snapshot, _ id: UInt32) -> NSAppearance?" => [r#"{
  let scope: ExactSceneColourScope? = snapshot.row(id, .colourscope)
  // The bits above the scheme hold the font smoothing.
  return macSchemeAppearance((scope?.scheme ?? 0) & 3)
}"#], "nil";
        @MainActor r#"applyAppColourScopes(
  _ host: SessionView, _ snapshot: Snapshot, _ revision: Revision, whole: Bool,
  changed: Set<UInt32>, removed: [UInt32]
)"# => [r#"{
  // A whole publication can retire scopes without explicit removal rows.
  var candidates = whole ? host.installedColourScopes : changed.intersection(host.installedColourScopes)
  candidates.formUnion(revision.scopes.map(\.node))
  for id in removed where host.installedColourScopes.contains(id) { candidates.insert(id) }
  guard !candidates.isEmpty else { return }
  var roots: [UInt32] = []
  for id in candidates {
    guard let view = host.views[id] else {
      host.installedColourScopes.remove(id)
      continue
    }
    let desired = macAuthoredAppearance(snapshot, id)
    if desired != nil { host.installedColourScopes.insert(id) }
    else { host.installedColourScopes.remove(id) }
    if view.appearance?.name != desired?.name {
      view.appearance = desired
      host.fieldMaterials[id]?.appearance = desired
      roots.append(id)
    }
  }
  if !roots.isEmpty { host.refreshAppearances(in: snapshot.subtree(roots)) }
}"#];
    }
}

pub(crate) fn emit_world_view(selected: &SelectedPlan, swift: &mut String) {
    swift.push_str(
        "@MainActor func makeAppWorldView(_ id: UInt32, _ snapshot: Snapshot) -> MacWorldView {\n",
    );
    if selected.surfaces {
        let view = if selected.surface_editor {
            "WritingSurface"
        } else {
            "SurfaceView"
        };
        writeln!(
            swift,
            "  if drawsSurface(worldSurface(snapshot.row(id, .site))) {{ return {view}(frame: .zero) }}"
        )
        .unwrap();
    }
    let canvas = if selected.archive_plan.world_models {
        "ModelCanvas"
    } else {
        "MacWorldView"
    };
    writeln!(swift, "  return {canvas}(frame: .zero)\n}}").unwrap();
}

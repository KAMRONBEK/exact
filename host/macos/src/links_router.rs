//! The Swift that a routed app links: its sheets, their owners, and its links to other apps.

use crate::build::SelectedPlan;
use crate::links::optional;
use crate::links_optional::reading_order;
use exact_apple_tool::swift_sources;
use std::fmt::Write;

pub(crate) fn emit_router_and_href_links(
    selected: &SelectedPlan,
    header: &mut String,
    swift: &mut String,
) {
    swift_sources!(swift; selected.router && selected.dialogs && selected.native_hints => [r#"@MainActor func waitingForDialog(_ host: SessionView) -> Bool {
  guard let dialogs = host.dialogHostStorage as? MacDialogHost else { return false }
  return dialogs.transitions.waitForDismissal { [weak host] in
    if let host { host.routeSheets.settle(host) }
  }
}
"#] else "@inline(__always) func waitingForDialog(_ host: SessionView) -> Bool { false }\n");
    swift_sources!(swift; selected.dialogs || !selected.route_heights.is_empty() => [include_str!("../swift/SheetHeight.swift")]);
    let captured = selected.captured.is_some() && !selected.origin;
    if captured && selected.route_sheets {
        if selected.form_widths.is_empty() {
            swift.push_str(r#"struct MacFormWidth {
  @inline(__always) mutating func open(_ route: UInt32, _ width: CGFloat, _ parent: NSWindow) -> CGFloat { width }
  @inline(__always) mutating func fit(_ sheet: MacRouteSheet, _ pane: AppRoutePane, _ size: inout CGSize) {}
}
"#);
        } else {
            swift.push_str(include_str!("../swift/FormWidth.swift"));
            swift.push_str(
                "private func formWidth(_ route: UInt32) -> CGFloat? {\n  switch route {\n",
            );
            for (route, width) in &selected.form_widths {
                writeln!(swift, "  case {route}: return {width:?}").unwrap();
            }
            swift.push_str("  default: return nil\n  }\n}\n");
        }
        if selected.route_heights.is_empty() {
            swift.push_str(r#"struct MacRouteHeight {
  @inline(__always) mutating func open(_ route: UInt32, _ height: CGFloat, _ parent: NSWindow) -> CGFloat { height }
  @inline(__always) func fit(_ sheet: MacRouteSheet, _ pane: NSView, _ id: ExactContentOwnerId, _ size: inout CGSize) {}
}
"#);
        } else {
            swift.push_str(include_str!("../swift/RouteHeight.swift"));
            swift.push_str("private func routeDetent(_ route: UInt32) -> MacSheetHeight? {\n  switch route {\n");
            for (route, word) in &selected.route_heights {
                writeln!(swift, "  case {route}: return MacSheetHeight({word:?})").unwrap();
            }
            swift.push_str("  default: return nil\n  }\n}\n");
        }
        swift.push_str(include_str!("../swift/RouteSheets.swift"));
        swift.push_str(&reading_order(selected, "MacRouteSheet", "host"));
        let drops = selected.field || selected.local_drops;
        swift_sources!(swift; drops => [include_str!("../swift/SheetDrops.swift")]);
        swift_sources!(swift; !(selected.nav_chrome && selected.native_hints) => ["@inline(__always) func syncRouteToolbars(_ host: SessionView, _ snapshot: Snapshot) {}\n"]);
    } else {
        swift.push_str(
            r#"struct AppRouteSheets {
  @inline(__always) var front: NSWindow? { nil }
  @inline(__always) var toolbar: AnyObject? { nil }
  @inline(__always) func prepare(_ groups: [[ExactSceneEntry]]) -> UInt32? { nil }
  @inline(__always) var transitioning: Bool { false }
  @inline(__always) var probePending: Bool { false }
  @inline(__always) func deferTake() -> Bool { false }
  @discardableResult
  @MainActor @inline(__always) func settle(_ host: SessionView, beforeCommit: Bool = false) -> Bool {
    host.routeRoots.restoreFocus(host)
    return false
  }
  @inline(__always) func changedChrome() {}
  @inline(__always) func retry(_ host: SessionView) {}
  @inline(__always) func retire() {}
}
"#,
        );
    }
    if captured && (selected.route_sheets || selected.dialog_sheets) {
        crate::links_desktop::emit_route_owners(selected, header, swift);
        swift_sources!(swift; selected.dialog_sheets => [include_str!("../swift/DialogOwner.swift")]);
    } else {
        swift.push_str(
            r#"struct AppRouteOwners {
  @inline(__always) func fitChanged() {}
  @inline(__always) var hasMounts: Bool { false }
  @inline(__always) func pane(_ id: UInt32, _ generation: UInt32) -> NSView? { nil }
  @inline(__always) func localOrigin(_ id: UInt32, _ generation: UInt32, _ origin: CGPoint) -> CGPoint { .zero }
  @inline(__always) func retainMounted(_ snapshot: Snapshot) {}
  @inline(__always) func retry(_ host: SessionView) {}
}
"#,
        );
    }
    swift_sources!(swift; !selected.router => [r#"struct AppRouteRoots {
  @inline(__always) func restores(_ node: ExactSceneNode) -> Bool { false }
  @inline(__always) func restoreFocus(_ host: SessionView) {}
  var toolbarRoutes: Set<UInt32> { [] }
  var showBack: Bool { false }
  var backAllowed: Bool { false }
  var backRoute: UInt32? { nil }
  @inline(__always) func contains(_ node: UInt32) -> Bool { false }
  @inline(__always) func hides(_ node: UInt32) -> Bool { false }
  @inline(__always) func update(_ host: SessionView, _ snapshot: Snapshot, _ revision: Revision) -> Set<UInt32> { [] }
}
extension SessionView {
  @inline(__always) func performNavigationBack() -> Bool { false }
}
"#]);

    let hrefs = selected.hrefs && selected.native_hints;
    swift_sources!(swift; selected.drag_links && hrefs => [
        include_str!("../../../apple/swift/LinkOffer.swift"),
        include_str!("../swift/DragLinks.swift")
    ] else "@inline(__always) func bindDragLink(_ view: SceneControlView, _ node: ExactSceneNode?, _ snapshot: Snapshot?) {}\n");
    swift_sources!(swift; selected.external_links && hrefs => [include_str!("../swift/ExternalLinks.swift")]
        else "typealias MacLinkControl = SceneControlView\n\
              @inline(__always) func showAppLinkMenu(_ host: SessionView, _ event: NSEvent) -> Bool { false }\n");
    swift_sources!(swift; selected.spring_links && hrefs => [include_str!("../swift/SpringLinks.swift")]
        else "typealias AppSceneControl = MacLinkControl\n\
             @inline(__always) func bindSpringLink(_ view: SceneControlView, _ node: ExactSceneNode, _ snapshot: Snapshot) {}\n");
    swift_sources!(swift; hrefs || selected.open_url => [&r#"struct AppExternalLinks {
  var open: (URL) -> Bool = { NSWorkspace.shared.open($0) }

  static func destination(_ text: String) -> URL? {
    guard !text.unicodeScalars.contains(where: { $0.properties.generalCategory == .control }),
      let url = URL(string: text), let scheme = url.scheme?.lowercased(),
      ["$schemes"].contains(scheme)
    else { return nil }
    return url
  }
}
"#.replace("$schemes", &crate::links::href_schemes())] else "struct AppExternalLinks {}\n");
    // Like a native button, a control takes the click that also activates its window. A box, a
    // scroll area or the space around a switch inside a control can take the hit and pass it on.
    swift_sources!(swift; selected.first_click => [r#"@MainActor func macAcceptsFirstClick(_ hit: NSView) -> Bool {
  for view in sequence(first: hit, next: \.superview) {
    guard let box = view as? SceneBoxView, box.isPressable else { continue }
    return !box.isDisabled && !box.pointerEventsNone
  }
  return false
}
extension SceneBoxView {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { macAcceptsFirstClick(self) }
}
"#,
        optional(selected.form_controls && selected.native_hints, r#"extension MacFormView {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { macAcceptsFirstClick(self) }
}
"#),
        optional(selected.scroll, r#"extension FlippedDocumentView {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { macAcceptsFirstClick(self) }
}
extension RangeClipView {
  override func acceptsFirstMouse(for event: NSEvent?) -> Bool { macAcceptsFirstClick(self) }
}
"#)
    ]);
    swift_sources!(swift; selected.open_url => [include_str!("../swift/OpenURL.swift")]
        else "struct MacURLCommand { @MainActor @inline(__always) mutating func consume(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) -> Bool { false } }\n");
    swift_sources!(swift; hrefs => [r#"private func appHrefValue(_ snapshot: Snapshot, _ id: UInt32) -> String {
  snapshot.sideText(id, .href)
}
private func appExternalURL(_ snapshot: Snapshot, _ id: UInt32) -> URL? {
  AppExternalLinks.destination(appHrefValue(snapshot, id))
}
extension SceneControlView {
  override func accessibilityURL() -> URL? {
    guard axRole == .link, !axHidden, let host = enclosingSessionView(), !host.retired,
      host.views[nodeId] === self, let snapshot = host.snapshot,
      let row: ExactSceneHref = snapshot.row(nodeId, .href), row.external != 0
    else { return nil }
    return appExternalURL(snapshot, nodeId)
  }
}
func followAppHref(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) -> Bool {
  guard let row: ExactSceneHref = snapshot.row(id, .href), let session = host.session,
    let node = snapshot.node(id)
  else { return false }
  if row.external == 0 {
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: id, generation: node.generation)
    // Native event wire: navigate = 3.
    if postAppNativeEvent(session, target, 3, snapshot.sideText(id, .href), snapshot) {
      host.take()
    }
    return true
  }
  if let url = appExternalURL(snapshot, id) {
    _ = host.externalLinks.open(url)
  }
  return true
}
"#] else "@inline(__always) func followAppHref(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) -> Bool { false }\n");
}

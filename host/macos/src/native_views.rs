//! Link the AppKit module hooks only for selected app capabilities.
use crate::select::SelectedPlan;
use exact_apple_tool::swift_sources;
use std::fmt::Write;

/// A worker's mailbox carries no action names.
const NO_ISSUER: &str = "func exact_app_modules_issuer(_: UnsafeMutableRawPointer, _: UInt64, _: UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>? { nil }\n";

pub(crate) fn emit(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    use exact_apple_tool::build::native_views::calls::{
        mac_collection, notice, FINISH_MAC_STREAMS, HEADER, VIEW_ONLY_ACK,
    };
    let measures = selected.archive_plan.native_measure;
    swift.push_str(&format!("let measuresNativeViews = {measures}\n"));
    if measures {
        exact_apple_tool::build::native_views::emit_destination(
            selected.origin.then(|| selected.view_prefix()),
            header,
            swift,
        );
    } else {
        swift.push_str("@inline(__always) func attachNativeDestination(_: SessionView, _: UnsafeMutableRawPointer) {}\n@inline(__always) func refreshNativeDestination(_: SessionView) {}\n");
    }
    let modules = selected.archive_plan.app_modules;
    if modules && selected.worker_engine {
        header.push_str(&HEADER.replace("exact_app_modules_", "exact_worker_app_modules_"));
        for entry in ["take", "live", "publish", "reply"] {
            let name = format_args!("app_modules_{entry}");
            writeln!(swift, "let exact_{name} = exact_worker_{name}").unwrap();
        }
        if selected.archive_plan.development {
            swift.push_str(NO_ISSUER);
        }
    } else if modules && selected.origin {
        mac_collection(header, swift);
    } else if modules {
        header.push_str(HEADER);
    }
    if selected.archive_plan.mac_view_commands {
        header.push_str("uint64_t exact_worker_app_modules_through(void *, bool);\n");
        swift.push_str(
            r#"@MainActor func captureMacViewCommands(_ view: SessionView) {
  view.pumpAppModules()
}
@MainActor func completeMacModuleCommands(_ view: SessionView, _ accepted: Bool) {
  guard let session = view.session else { return }
  completeModuleCommands(view, accepted, through: exact_worker_app_modules_through(session, accepted))
}
"#,
        );
    } else {
        swift.push_str(
            r#"@inline(__always) func captureMacViewCommands(_ view: SessionView) {}
@MainActor func completeMacModuleCommands(_ view: SessionView, _ accepted: Bool) {
  completeModuleCommands(view, accepted)
}
"#,
        );
    }
    if selected.imports_files() || selected.field_paste {
        swift_sources!(swift; selected.picked_files => [r#"@_spi(Picker) import ExactAppModules
@discardableResult @MainActor func registerPickedFiles(_ view: SessionView, _ directory: URL, _ paths: [(String, String)]) -> Bool {
  let host = AppModuleHost.owned(by: view)
  let services = host.services as? ExactSDKHost ?? ExactSDKHost(anchor: view)
  host.services = services
  services.registerPickedFiles(directory, paths: paths, remove: removeMacFiles)
  return true
}
@MainActor func forgetPickedFiles(_ view: SessionView, _ directory: URL) {
  (AppModuleHost.attached(to: view)?.services as? ExactSDKHost)?.forgetPickedFiles(directory)
}
"#] else r#"@discardableResult @inline(__always) func registerPickedFiles(_ view: SessionView, _ directory: URL, _ paths: [(String, String)]) -> Bool { false }
@inline(__always) func forgetPickedFiles(_ view: SessionView, _ directory: URL) {}
"#);
    }
    crate::document::emit(selected, header, swift);
    let offers = selected.native_views || modules;
    let controls = selected.form_controls && selected.native_hints;
    if selected.tier2 {
        swift_sources!(swift; offers && selected.text_selection => [include_str!("../swift/TextMark.swift")]
            else r#"struct MacGlyphMark {
  var range: Range<Int>? { nil }
  @inline(__always) func bind(_ node: UInt32) {}
}
"#);
    }
    let presents = offers && (selected.context_menus || selected.opens_page_menus() || controls);
    swift_sources! { swift;
        offers && selected.archive_plan.images => [include_str!("../swift/ImageOriginal.swift")];
        !offers && selected.archive_plan.images => [r#"
struct MacImageOriginal {
  @inline(__always) mutating func keep(_ files: ExactAppFiles, _ name: String, _ file: AppImageFile?) {}
  @inline(__always) func read(_ name: String) -> Data? { nil }
}
"#];
        presents => [include_str!("../swift/MenuPresenter.swift")];
        !presents && (controls || selected.has_menu_host()) => [r#"
@MainActor @inline(__always) func presentMacMenu(
  _ host: SessionView, _ menu: NSMenu, in view: NSView, at point: NSPoint,
  selected: NSMenuItem?, style: (NSMenuItem) -> (destructive: Bool, checkable: Bool),
  finish: @escaping (NSMenuItem?) -> Void
) -> Bool { false }
"#];
        controls => [include_str!("../swift/SelectButton.swift")];
        selected.rust_streams => [FINISH_MAC_STREAMS]
            else "@inline(__always) func finishMacStreams() {}\n";
        modules => [notice(selected.archive_plan.development)];
        !modules => ["@inline(__always) func activateNativeModules(_ view: SessionView) {}\n",
            if selected.native_views { VIEW_ONLY_ACK } else { "@inline(__always) func completeModuleCommands(_ view: SessionView, _ accepted: Bool) {}\n" }];
        selected.embedded_routes && !selected.origin => [include_str!("../swift/EmbeddedRoutes.swift")];
        !selected.embedded_routes || selected.origin => [r#"@inline(__always) func applyEmbeddedScheme(_ host: SessionView, _ scheme: UInt32) {}
@inline(__always) func closeEmbeddedRoute(_ host: SessionView) -> Bool { false }
"#];
        selected.native_views => [include_str!("../swift/NativeViews.swift")];
        !selected.native_views => [
            if modules { "extension SessionView { func disposeAllNativeViews() { AppModuleHost.detach(from: self) } }\n" }
            else { "extension SessionView { @inline(__always) func disposeAllNativeViews() {} }\n" },
            r#"
struct MacNativeKeyViews {
  @inline(__always) func changed(_ resolve: (UInt32) -> NSView?) -> Bool { false }
  @inline(__always) func recordLinks() {}
  @inline(__always) func reset() {}
  @inline(__always) func record(_ id: UInt32, in host: SessionView, target: NSView?) {}
}
@inline(__always) func macNativeKeyView(_ view: NSView) -> NSView? { nil }
@inline(__always) func macModule(_ view: NSView) -> NSView? { nil }
@MainActor @inline(__always) func linkMacKeyView(_ entry: NSView, to next: NSView) { entry.nextKeyView = next }
@inline(__always) func macModuleExit(_ entry: NSView) -> NSView { entry }
@inline(__always) func macNativeTabOrigin(_ host: SessionView, _ snapshot: Snapshot, _ view: NSView, forward: Bool) -> UInt32? { nil }
@inline(__always) func prepareMacNativeTab(_ host: SessionView, _ event: NSEvent) {}
@inline(__always) func macNativeView(_ kind: UInt32, _ old: NSView?) -> NSView? { nil }
@inline(__always) func placeNewMacNativeView(_ view: NSView, _ frame: CGRect, _ id: UInt32, _ snapshot: Snapshot) -> Bool { false }
@inline(__always) func configureMacNativeView(_ view: NSView, _ host: SessionView, _ node: ExactSceneNode, _ blocked: Bool) throws -> Bool { false }
@inline(__always) func retireMacNativeView(_ view: NSView) {}
extension SessionView {
  @inline(__always) var nativeViewWorkPending: Bool { false }
  @inline(__always) func withNativePictures(for png: URL?, _ draw: () -> Void) { draw() }
}
"#];
        selected.archive_plan.development && selected.native_views => [r#"extension SessionView {
  func captureControlPage(to url: URL) async throws {
    try await withCheckedThrowingContinuation { continuation in
      withNativePictures(for: url) {
        continuation.resume(
          with: Result { _ = try self.captureSnapshotPNG(to: url, complete: true) })
      }
    }
  }
}
"#];
        selected.archive_plan.development && !selected.native_views => [r#"extension SessionView {
  @inline(__always) func captureControlPage(to url: URL) async throws {
    _ = try captureSnapshotPNG(to: url, complete: true)
  }
}
"#];
    }
}

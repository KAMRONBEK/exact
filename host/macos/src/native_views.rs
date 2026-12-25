//! Link the AppKit module hooks only for selected app capabilities.
use crate::select::SelectedPlan;
use exact_apple_tool::swift_sources;
use std::fmt::Write;

pub(crate) fn emit(selected: &SelectedPlan, header: &mut String, swift: &mut String) {
    use exact_apple_tool::build::native_views::calls::{HEADER, VIEW_ONLY_ACK};
    let modules = selected.archive_plan.app_modules;
    if modules && selected.worker_engine {
        header.push_str(&HEADER.replace("exact_app_modules_", "exact_worker_app_modules_"));
        for entry in ["take", "live", "publish", "reply"] {
            let name = format_args!("app_modules_{entry}");
            writeln!(swift, "let exact_{name} = exact_worker_{name}").unwrap();
        }
    } else if modules {
        header.push_str(HEADER);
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
    let presents = offers && (selected.context_menus || controls);
    swift_sources! { swift;
        offers && selected.archive_plan.images => [include_str!("../swift/ImageOriginal.swift")];
        !offers && selected.archive_plan.images => [r#"
struct MacImageOriginal {
  @inline(__always) mutating func source(_ files: ExactAppFiles, _ name: String) throws -> CGImageSource? { try files.source(name) }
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
        controls && offers => [include_str!("../swift/SelectButton.swift")];
        controls && !offers => [if selected.keyboard_navigation {
            r#"final class MacSelectButton: NSPopUpButton {
  override var canBecomeKeyView: Bool { isMacTabStop || super.canBecomeKeyView }
}
"#
        } else {
            "typealias MacSelectButton = NSPopUpButton\n"
        }];
        !modules => ["@inline(__always) func activateNativeModules(_ view: SessionView) {}\n",
            if selected.native_views { VIEW_ONLY_ACK } else { "@inline(__always) func completeModuleCommands(_ view: SessionView, _ accepted: Bool) {}\n" }];
        selected.native_views => [include_str!("../swift/NativeViews.swift")];
        !selected.native_views => [
            if modules { "extension SessionView { func disposeAllNativeViews() { AppModuleHost.detach(from: self) } }\n" }
            else { "extension SessionView { @inline(__always) func disposeAllNativeViews() {} }\n" },
            r#"
@inline(__always) func macNativeView(_ kind: UInt32, _ old: NSView?) -> NSView? { nil }
@inline(__always) func placeNewMacNativeView(_ view: NSView, _ frame: CGRect, _ id: UInt32, _ snapshot: Snapshot) -> Bool { false }
@inline(__always) func configureMacNativeView(_ view: NSView, _ host: SessionView, _ node: ExactSceneNode, _ blocked: Bool) throws -> Bool { false }
@inline(__always) func retireMacNativeView(_ view: NSView) {}
extension SessionView { @inline(__always) var nativeViewWorkPending: Bool { false } }
"#];
    }
}

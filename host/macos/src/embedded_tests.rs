use super::{embedded_swift, EmbeddedSwift};
use std::fs;

#[test]
fn embedded_host_includes_the_accessibility_tables_its_links_read() {
    let app = tempfile::tempdir().unwrap();
    let out = app.path().join("host");
    let entry = app.path().join("app.contract");
    fs::write(&entry,
        "component App:\n  view:\n    column role=\"grid\" aria-rowcount=4 box-shadow=\"0 1px 2px black\":\n      input aria-label=\"Title\"\n",
    ).unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    assert!(embedded_swift(app.path(), &plan, &out)
        .unwrap_err()
        .contains("workerEngine"));
    assert!(!out.exists());
    fs::write(
        app.path().join("app.json"),
        r#"{"host":{"macos":{"workerEngine":false,"store":true}}}"#,
    )
    .unwrap();
    assert!(embedded_swift(app.path(), &plan, &out)
        .unwrap_err()
        .contains("store"));
    assert!(!out.exists());
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.example.host","name":"Host"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    let swift = embedded_swift(app.path(), &plan, &out).unwrap();
    assert!(swift.defines.iter().any(|name| name == "CAPTURED_SHOWN"));
    let ios = app.path().join("ios");
    exact_apple_tool::build::embedded_swift(app.path(), (plan, map.unwrap()), &ios).unwrap();
    assert!(!fs::read_to_string(ios.join("Scene.h"))
        .unwrap()
        .contains("ExactSceneAccessSet"));
    let sources = swift.sources;
    assert!(sources.contains(&out.join("Scene.swift")));
    assert!(sources.contains(&out.join("Links.swift")));
    assert!(sources.contains(&out.join("ShadowWire.swift")));
    assert!(out.join("Links.h").is_file());
    assert!(fs::read_to_string(out.join("Scene.h"))
        .unwrap()
        .contains("ExactSceneAccessSet"));
    assert!(fs::read_to_string(out.join("Scene.swift"))
        .unwrap()
        .contains("accessset"));
    for file in &sources {
        assert!(
            !fs::read_to_string(file).unwrap().contains("@main"),
            "{}",
            file.display()
        );
    }
    let links = fs::read_to_string(out.join("Links.swift")).unwrap();
    assert!(!links.contains("func appLinks("));
    for name in [
        "startMacCalls",
        "attachMacServices",
        "bindMacServicePaste",
        "closeMacServices",
        "reconcileMacServices",
        "reviewMacServicesQuit",
    ] {
        assert!(!links.contains(&format!("func {name}(")), "{name}");
    }
    assert!(links.contains("pumpEmbeddedCalls(host)"));
    assert!(!links.contains("view.callsStorage = nil"));
}

#[test]
fn embedded_dialog_without_inputs_acknowledges_commands() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    let plan = contract::compile(
        "component App:\n  view:\n    dialog aria-label=\"Edit\":\n      text \"A\"\n",
    )
    .unwrap();
    let out = app.path().join("mac");
    embedded_swift(app.path(), &plan, &out).unwrap();
    assert!(fs::read_to_string(out.join("Links.h"))
        .unwrap()
        .contains("acknowledge_dialogs"));
}

fn presenters(app: &std::path::Path) -> (EmbeddedSwift, EmbeddedSwift) {
    use exact_apple_stamp::vectors;

    fs::write(
        app.join("app.json"),
        r#"{"app":{"name":"Embed","id":"com.exact.embed"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        r#"type Page = { visibilityState: string }
component App:
  resource page = exactPage() as shape Page
  resource wall = exactTime()
  state title = ""
  action go:
    title = "Done"
  view:
    column border-radius="max(24px, -exact-concentric)":
      text wall.epochAtZero
      text page.visibilityState
      input aria-label="Title" submit=go
      button "Open" popovertarget="details"
      column id="details" popover="auto":
        text "More"
      dialog aria-label="Edit":
        ::backdrop:
          background-color="red"
        text "A"
      svg width=24 height=24 viewBox="0 0 24 24" aria-label="Add":
        path d="M12 5v14M5 12h14"
"#,
    )
    .unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    let mac = app.join("mac");
    let ios = app.join("ios");
    let desktop = embedded_swift(app, &plan, &mac).unwrap();
    assert_eq!(
        desktop.resources["vectors.bin"],
        vectors::bake_appkit(&plan).unwrap()
    );
    let ios_vectors = vectors::bake(&plan).unwrap();
    let mobile = exact_apple_tool::build::embedded_swift(app, (plan, map.unwrap()), &ios).unwrap();
    assert_eq!(mobile.resources["vectors.bin"], ios_vectors);

    (mobile, desktop)
}

#[test]
fn embedded_presenters_link_the_submission_and_backdrop_readers() {
    let app = tempfile::tempdir().unwrap();
    let (mobile, desktop) = presenters(app.path());
    let ios = app.path().join("ios");
    assert!(mobile
        .sources
        .iter()
        .any(|p| p.ends_with("FieldSubmit.swift")));
    let links = fs::read_to_string(ios.join("Links.swift")).unwrap();
    assert!(links.contains("let postFieldSubmit = "));
    assert!(links.contains("install_field_submit"));
    assert!(links.contains("wallClockNotifications"));
    assert!(links.contains("exact_session_window_visibility"));
    for target in ["ios", "mac"] {
        assert!(
            fs::read_to_string(app.path().join(target).join("EmbeddedBridge.h"))
                .unwrap()
                .contains("EXACT_APPLE_BACKDROP")
        );
    }
    assert!(desktop.sources.iter().any(|p| p.ends_with("Dialogs.swift")));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links both Apple SDK targets"]
fn embedded_presenters_link_with_a_host_session() {
    let app = tempfile::tempdir().unwrap();
    let (mobile, desktop) = presenters(app.path());
    let ios = app.path().join("ios");
    let mac = app.path().join("mac");
    link_host(
        &ios,
        &mobile,
        "iphonesimulator",
        "arm64-apple-ios16.0-simulator",
        r#"@main struct Host { static func main() {} }
func appLinks(_ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { nil }
import UIKit
typealias LaunchScreen = UIViewController
typealias LaunchAppDelegate = UIResponder
func observeLaunchForeground(_ screen: ScreenController) {}
func observeLaunchCommit(_ view: SessionView, _ revision: UInt64) {}
func prepareAppTransport(_ screen: ScreenController) {}
func installAppTransport(_ screen: ScreenController, _ view: SessionView) {}
func pumpAppTransport(_ view: SessionView) {}
func openAppSession(_ view: SessionView, _ session: UnsafeMutableRawPointer, _ location: String, launching: Bool) -> Bool { true }
"#,
    );
    link_host(
        &mac,
        &desktop,
        "macosx",
        "arm64-apple-macos14.0",
        r#"@main struct Host { static func main() {} }
func appLinks(_ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { nil }
import AppKit
func startMacCalls(_ host: SessionView, _ plan: Data) -> Bool { true }
func pumpEmbeddedCalls(_ host: SessionView) {}
func attachMacServices(_ window: ExactWindow, _ view: SessionView) {}
func bindMacServicePaste(_ item: NSMenuItem, _ app: ExactMacAppDelegate) {}
func closeMacServices(_ view: SessionView) {}
func reconcileMacServices(_ view: SessionView, _ session: UnsafeMutableRawPointer) {}
func reviewMacServicesQuit(_ view: SessionView?) -> NSApplication.TerminateReply { .terminateNow }
"#,
    );
}

#[cfg(target_os = "macos")]
fn link_host(out: &std::path::Path, swift: &EmbeddedSwift, sdk: &str, target: &str, host: &str) {
    use std::process::Command;
    let path = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()
        .unwrap();
    assert!(path.status.success());
    let source = out.join("Harness.swift");
    fs::write(&source, host).unwrap();
    let mut command = Command::new("xcrun");
    command
        .args([
            "--sdk",
            sdk,
            "swiftc",
            "-target",
            target,
            "-sdk",
            std::str::from_utf8(&path.stdout).unwrap().trim(),
            "-swift-version",
            "5",
            "-parse-as-library",
            "-whole-module-optimization",
            "-import-objc-header",
        ])
        .arg(out.join("EmbeddedBridge.h"))
        .arg("-I")
        .arg(out)
        .args([
            "-I",
            "../../apple/include",
            "-I",
            "../../uniform/apple/include",
        ]);
    for flag in &swift.defines {
        command.arg("-D").arg(flag);
    }

    // The executable is never run. Only the native session entries in this fixture
    // can resolve to a trap. The host must supply every Swift callback.
    let session = out.join("Session.c");
    let object = out.join("Session.o");
    fs::write(&session, SESSION).unwrap();
    assert!(Command::new("xcrun")
        .args(["--sdk", sdk, "clang", "-target", target, "-c"])
        .arg(session)
        .arg("-o")
        .arg(&object)
        .status()
        .unwrap()
        .success());
    command.arg(object);
    let status = command
        .arg(source)
        .args(&swift.sources)
        .arg("-o")
        .arg(out.join("Host"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(target_os = "macos")]
const SESSION: &str = r#"
#define STUB(name) void exact_##name(void) { __builtin_trap(); }
STUB(apple_recovery_order)
STUB(session_refresh_wall_clock) STUB(session_window_visibility)
#define CLOCK(name) STUB(clock_shown_##name)
CLOCK(acknowledge) CLOCK(acknowledge_dialogs) CLOCK(alert_target) CLOCK(back)
CLOCK(column_rects) CLOCK(create_styled) CLOCK(create_styled_dialogs) CLOCK(deadline)
CLOCK(dismiss_modal) CLOCK(display_corner) CLOCK(error) CLOCK(field_edit_queued) CLOCK(fixtures) CLOCK(free)
CLOCK(install_field_policy) CLOCK(install_field_submit) CLOCK(keyboard_settled)
CLOCK(image_sizes) CLOCK(live_clock) CLOCK(native) CLOCK(native_decision) CLOCK(navigation_clearance)
CLOCK(next_scroll_sample) CLOCK(next_view_geometry) CLOCK(open) CLOCK(present_frames)
CLOCK(press) CLOCK(reads_native_hierarchy) CLOCK(refuse) CLOCK(resize) CLOCK(resize_native)
CLOCK(resize_placed) CLOCK(resize_placed_chain) CLOCK(resize_with_insets)
CLOCK(resize_with_sample) CLOCK(run) CLOCK(run_shown) CLOCK(run_shown_with_delivery) CLOCK(scroll_clearance)
CLOCK(scroll_padding) CLOCK(scroll_terms) CLOCK(set_presented_dialogs) CLOCK(shown_identity)
CLOCK(submit) CLOCK(take) CLOCK(text) CLOCK(update_controller) CLOCK(update_controller_chain)
CLOCK(update_controller_native) CLOCK(update_controller_regions) CLOCK(update_owner)
CLOCK(update_scroll_geometry) CLOCK(update_view_geometry) CLOCK(url) CLOCK(viewport_cover)
CLOCK(viewport_layout_pass) CLOCK(wake) CLOCK(window_corners)
#define SNAPSHOT(name) STUB(snapshot_##name)
SNAPSHOT(accepts_target) SNAPSHOT(all) SNAPSHOT(apply) SNAPSHOT(children) SNAPSHOT(create)
SNAPSHOT(entries) SNAPSHOT(error) SNAPSHOT(font) SNAPSHOT(free) SNAPSHOT(grid_update)
SNAPSHOT(has_modal) SNAPSHOT(header) SNAPSHOT(inert) SNAPSHOT(name) SNAPSHOT(node)
SNAPSHOT(order) SNAPSHOT(parent) SNAPSHOT(pixel_rect) SNAPSHOT(place) SNAPSHOT(role)
SNAPSHOT(row) SNAPSHOT(scroll_extent) SNAPSHOT(side_text) SNAPSHOT(text) SNAPSHOT(title)
SNAPSHOT(whole)
STUB(mac_window_page) STUB(mac_text_scale) STUB(process_start) STUB(revision_header) STUB(revision_release)
STUB(revision_rows) STUB(shown_identity_release) STUB(shown_identity_same)
"#;

fn refused(feature: &str, file: Option<&str>, body: &str) {
    let app = tempfile::tempdir().unwrap();
    let app = app.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.embed","name":"Embed"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    fs::write(&entry, format!("component App:\n  {body}\n")).unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    if let Some(file) = file {
        let path = app.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "{}").unwrap();
    }
    check_refusal(app, feature, plan, map.unwrap());
}

fn check_refusal(
    app: &std::path::Path,
    feature: &str,
    plan: exact_plan::Plan,
    map: contract::SourceMap,
) {
    let mac = app.join("mac");
    let ios = app.join("ios");
    let errors = [
        embedded_swift(app, &plan, &mac).err(),
        exact_apple_tool::build::embedded_swift(app, (plan, map), &ios)
            .err()
            .map(|e| e.to_string()),
    ];
    assert!(
        errors.iter().all(|error| error
            .as_ref()
            .is_some_and(|e| e.contains(feature) && e.contains("standalone"))),
        "{feature}: {errors:?}, wrote files: {:?}",
        [mac.exists(), ios.exists()]
    );
    assert!(!mac.exists() && !ios.exists());
}

#[test]
fn embedded_app_code() {
    refused("app.rs", Some("app.rs"), "view:\n    text \"A\"");
}

#[test]
fn embedded_delivery() {
    refused(
        "delivery.json",
        Some("delivery.json"),
        "view:\n    text \"A\"",
    );
}

#[test]
fn embedded_packages() {
    let app = tempfile::tempdir().unwrap();
    let app = app.path();
    let module = app.join("modules/meter");
    fs::create_dir_all(module.join("ios")).unwrap();
    fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["local/meter"],"host":{"macos":{"workerEngine":false}}}"#).unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async read() -> string\n",
    )
    .unwrap();
    fs::write(module.join("ios/Meter.swift"), "import Foundation").unwrap();
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        r#"use read from "local/meter"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    check_refusal(app, "local/meter", plan, map.unwrap());
}

#[test]
fn embedded_clipboard() {
    refused(
        "copyText",
        None,
        "action copy:\n    copyText(\"A\")\n  view:\n    button \"Copy\" press=copy",
    );
}

#[test]
fn embedded_delegate_requires_an_entry_point() {
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("App.swift");
    fs::write(&path, "struct App {}").unwrap();
    assert!(
        exact_apple_tool::build::embedded_delegate(&path, app.path())
            .unwrap_err()
            .contains("@main")
    );
    assert!(!app.path().join("EmbeddedDelegate.swift").exists());
}

#[test]
fn embedded_services_follow_the_window_and_session() {
    let app = tempfile::tempdir().unwrap();
    let (_, desktop) = presenters(app.path());
    let source = |name: &str| {
        fs::read_to_string(desktop.sources.iter().find(|p| p.ends_with(name)).unwrap()).unwrap()
    };
    let delegate = source("EmbeddedDelegate.swift");
    let view = source("SessionView.swift");
    let ordered = |mut source: &str, calls: &[&str]| {
        for call in calls {
            source = source
                .split_once(call)
                .unwrap_or_else(|| panic!("missing {call}"))
                .1;
        }
    };
    ordered(
        &delegate,
        &[
            "installMacWorkspace(win, view)",
            "view.bootIfNeeded()",
            "attachMacServices(win, view)",
        ],
    );
    ordered(
        &delegate,
        &[
            "#selector(NSText.paste(_:))",
            "bindMacServicePaste(paste, self)",
            "addMacPlainPaste(to: editMenu)",
        ],
    );
    assert!(delegate.contains("guard delay > 0 else { return reviewMacServicesQuit(sessionView) }"));
    ordered(
        &view,
        &[
            "retireMacCalls(self)",
            "DispatchQueue.main.async",
            "closeMacServices(self)",
            "callsStorage = nil",
        ],
    );
    ordered(
        &view,
        &[
            "finishSelectPicks()",
            "reconcileMacServices(self, session)",
            "drainAppHostCommands(self, session, ack)",
            "reconcileMacServices(self, session)",
        ],
    );
}

#[test]
fn picture_cache_requires_a_host_carrier() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{
      "app":{"id":"org.example.photos","name":"Photos"},
      "host":{
        "macos":{"workerEngine":false,"pictureCache":{"sources":["thumb"],"account":"user"}},
        "ios":{"pictureCache":{"sources":["thumb"],"account":"user"}}
      }
    }"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        r#"source thumb(token: string) -> Image:
  url "https://photos.example/thumb"
  header "Authorization" "Bearer {token}"

component App:
  state user = "one"
  resource photo = thumb("key")
  view:
    text photo.src
"#,
    )
    .unwrap();
    let (plan, map) = contract::compile_path_all(&entry, true).unwrap();
    crate::admit::admit_plan(&plan, app, false).unwrap();
    let local = crate::admit::admit_plan(&plan, app, true).unwrap_err();
    assert!(local.iter().any(|e| e.message.contains("pictureCache")));
    check_refusal(app, "pictureCache", plan, map.unwrap());
}

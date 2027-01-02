//! Apps that load their modules from the bundle.
use super::*;

#[test]
#[ignore = "opens two AppKit windows with and without a module launch grant"]
fn only_the_first_window_receives_the_launched_module() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/one");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use status from "local/one"
routes nav:
  home "/"
component App:
  resource stateText = status() as shape string
  action another:
    openWindow("/", reuse=false)
  view:
    column:
      if stateText == "ready":
        button "Another" press=another testId="another"
"#,
    )
    .unwrap();
    fs::write(
        module.join("macos/Provider.swift"),
        r#"import AppKit
import ExactAppModules
import struct ExactModules.CallContext

final class OneModule: ExactModule {
  private var started = false

  func launch() {
    precondition(context.displayView?.window == nil)
    print("launch")
    started = true
  }

  override func destroy() {
    print("destroy", started)
  }

  func status(context: CallContext, args: LocalOne_StatusArgs) async throws -> String {
    precondition(self.context.displayView?.window != nil)
    print("page", context.sessionId, started)
    if context.sessionId != 1 {
      DispatchQueue.main.async { NSApp.terminate(nil) }
    }
    return "ready"
  }
}
"#,
    )
    .unwrap();
    let watch = app.join("modules/watch/apple/launch");
    fs::create_dir_all(&watch).unwrap();
    fs::write(
        watch.join("Watch.swift"),
        r#"import AppKit
enum WatchLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    print("start")
    return {
      precondition(AppModuleHost.attached(to: NSApp.delegate!) == nil)
      print("stop")
    }
  }
}

// Stand in for the store and Origin at the two boundaries before a session exists.
extension ExactMacAppDelegate {
  var macOpensStore: Bool { CommandLine.arguments.contains("--fail-store") }

  @MainActor func startMacCalls(_ view: SessionView, _ plan: Data) -> Bool {
    precondition(view.session == nil && AppModuleHost.attached(to: view) != nil)
    print("store refused")
    view.presentRefusal("The store refused to start.")
    return false
  }
}

extension SessionView {
  var macosUsesOrigin: Bool { CommandLine.arguments.contains("--await-origin") }

  func startAppOriginSession(_ view: SessionView) {
    precondition(view.session == nil && AppModuleHost.attached(to: view) != nil)
    view.originStartupStorage = NSObject()
    print("waiting")
    DispatchQueue.main.async { NSApp.terminate(nil) }
  }
}
"#,
    )
    .unwrap();
    for granted in [true, false] {
        let (grants, requires, expected) = if granted {
            (
                vec!["app.launch"],
                "  requires app.launch\n",
                "start\nlaunch\npage 1 true\npage 2 false\ndestroy true\ndestroy false\nstop\n",
            )
        } else {
            (
                vec![],
                "",
                "start\npage 1 false\npage 2 false\ndestroy false\ndestroy false\nstop\n",
            )
        };
        let manifest = serde_json::json!({
            "app":{"id":"test.exact.launch","name":"Launch"},
            "packages":["local/one"], "grants":grants, "launch":["watch"]
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        fs::write(
            module.join("module.contract"),
            format!("module:\n{requires}  read status() -> string\n"),
        )
        .unwrap();
        let product = build_app(app, &MacosBuildOptions::default()).unwrap();
        let log = app.join("events");
        if granted {
            let waiting = "start\nlaunch\nwaiting\ndestroy true\nstop\n";
            let refused = "start\nlaunch\nstore refused\ndestroy true\nstop\n";
            for (args, code, events) in [
                (&["--exact-background", "--await-origin"][..], 0, waiting),
                (&["--fail-store"], 1, refused),
                (&["--exact-background", "--fail-store"], 1, refused),
            ] {
                let mut cmd = Command::new(&product.executable);
                cmd.args(args).stdout(fs::File::create(&log).unwrap());
                let status = run_probe_command(&product.executable, &mut cmd);
                assert_eq!(status.code(), Some(code), "{args:?}");
                assert_eq!(fs::read_to_string(&log).unwrap(), events, "{args:?}");
            }
        }
        let mut cmd = Command::new(&product.executable);
        cmd.args([
            "--exact-background",
            "--exact-script",
            "wait-for:another:5000;press:another",
            "--exact-probe",
        ])
        .arg(app.join("probe.json"))
        .stdout(fs::File::create(&log).unwrap());
        assert!(run_probe_command(&product.executable, &mut cmd).success());
        assert_eq!(fs::read_to_string(log).unwrap(), expected);
    }
}

#[test]
#[ignore = "links and launches a routed AppKit release without native chrome"]
fn routed_home_links_with_the_minimal_session() {
    let ws = workspace_root();
    let out = ws.join("target/macos-routed-home");
    let product = build_app(
        &ws.join("host/macos/tests/package/routed"),
        &release_in(out.clone()),
    )
    .unwrap();
    assert!(product.no_std);
    let probe = run_with_probe(&product.executable, &out.join("home.json"));
    assert_eq!(probe["window_count"], 1);
    assert_eq!(probe_texts(&probe), ["Home"]);
}

#[test]
#[ignore = "builds Shop and navigates to its AppKit entry control"]
fn shop_loads_local_modules_in_the_search_tab() {
    shop_search(false);
}

#[test]
#[ignore = "builds release Shop with the AppKit list worker and navigates to its entry control"]
fn shop_loads_local_modules_on_the_list_worker() {
    shop_search(true);
}

fn shop_search(release: bool) {
    let dir = tempfile::tempdir().unwrap();
    let product = build_app(
        &workspace_root().join("apps/shop"),
        &MacosBuildOptions {
            release,
            out_dir: Some(dir.path().join("out")),
            unsigned: true,
            ..Default::default()
        },
    )
    .unwrap();
    let receipt =
        fs::read_to_string(product.bundle.join("Contents/Resources/ExactModules.json")).unwrap();
    assert!(receipt.contains("local/item-entry"));
    assert!(
        !receipt.contains("local/item-code"),
        "the item code library must not also open as a native adapter"
    );
    let probe = run_with_probe_and_script(
        &product.executable,
        &dir.path().join("report.json"),
        Some("press:tab-search"),
    );
    assert!(
        probe_texts(&probe).contains(&"Search products by name."),
        "{probe}"
    );
}

#[test]
#[ignore = "selects rows in an AppKit window and reads their App Entities after they recycle"]
fn selected_entities_outlive_their_rows() {
    let ws = workspace_root();
    exercise_window(
        &ws.join("apple/tool/tests/list/entities"),
        &ws.join("target/macos-library-entities"),
        "Library",
        include_str!("EntitiesWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "presses a button that calls Swift some thousand times in an AppKit window"]
fn thousands_of_presses_leave_room_for_the_replies_of_their_calls() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/speaker");
    fs::create_dir_all(module.join("apple")).unwrap();
    for (path, text) in [
        (
            app.join("app.json"),
            r#"{"app":{"id":"test.exact.speaker","name":"Speaker"},"packages":["local/speaker"]}"#,
        ),
        (
            module.join("module.contract"),
            "module:\n  async silence() -> unit\n",
        ),
        (
            module.join("apple/Speaker.swift"),
            r#"import ExactAppModules
import ExactModules

final class SpeakerModule: ExactModule {
  func silence(context: CallContext, args: LocalSpeaker_SilenceArgs) async throws {}
}
"#,
        ),
        (
            app.join("app.contract"),
            r#"use silence from "local/speaker"
component App:
  state n = 0
  action stop:
    silence()
    n = n + 1
  view:
    button `Stopped ${n}` press=stop testId="stop"
"#,
        ),
    ] {
        fs::write(path, text).unwrap();
    }
    let cache = workspace_root().join("target/macos-speaker");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let script = format!("{}bench-press:stop:3000", "press:stop;".repeat(100));
    let probe = run_with_probe_and_script(&host.executable, &app.join("probe.json"), Some(&script));
    assert_eq!(probe_texts(&probe), ["Stopped 3100"]);
}

#[test]
#[ignore = "launches a tabbed app and presses a tab in an AppKit window"]
fn tabs_with_symbols_stay_in_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.exact.tabs","name":"Tabs"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"routes nav:
  tab chats "/"
  tab settings "/settings"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        for t in nav.tabs key=t.name:
          column role="tabpanel" id=`panel-${t.name}` position="absolute" inset=0:
            for e in t.stack key=e.id:
              column navigationKey=`${e.id}` position="absolute" inset=0:
                header:
                  text role="heading" aria-level=1 "Messages"
                text `Now ${nav.tab}`
      row role="tablist":
        button role="tab" aria-controls="panel-chats" aria-selected=(nav.tab == "chats") press=pick("chats") flex=1:
          image "symbol:home"
          text "Chats"
        button role="tab" aria-controls="panel-settings" aria-selected=(nav.tab == "settings") press=pick("settings") flex=1 testId="settings":
          image "symbol:gear"
          text "Settings"
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-symbol-tabs");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let probe = run_with_probe_and_script(
        &host.executable,
        &app.join("probe.json"),
        Some("press:settings"),
    );
    assert_eq!(probe["script"]["missed"], serde_json::json!([]), "{probe}");
    assert!(probe_texts(&probe).contains(&"Now settings"), "{probe}");
}

/// Build an app that owns one `dial` module, and report its probe after each script.
fn probe_dial(module: &str, swift: &str, source: &str, scripts: &[&str]) -> Vec<serde_json::Value> {
    probe_built_dial(false, module, swift, source, scripts)
}

fn probe_built_dial(
    release: bool,
    module: &str,
    swift: &str,
    source: &str,
    scripts: &[&str],
) -> Vec<serde_json::Value> {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let dial = app.join("modules/dial");
    fs::create_dir_all(dial.join("apple")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.exact.dial","name":"Dial","version":"2.4","buildNumber":"17"},"packages":["local/dial"]}"#,
    )
    .unwrap();
    fs::write(dial.join("module.contract"), module).unwrap();
    fs::write(dial.join("apple/Dial.swift"), swift).unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
    let host = build_app(
        &app,
        &MacosBuildOptions {
            release,
            unsigned: release,
            out_dir: Some(dir.path().join("out")),
            ..Default::default()
        },
    )
    .unwrap();
    let report = dir.path().join("probe.json");
    let run = |script: &&str| {
        let mut cmd = Command::new(&host.executable);
        cmd.args(["--exact-background", "--exact-exit-after-probe"])
            .args(["--exact-script", *script, "--exact-probe"])
            .arg(&report)
            .arg("--exact-origin-dir")
            .arg(dir.path().join("data"));
        assert!(run_probe_command(&host.executable, &mut cmd).success());
        serde_json::from_slice(&fs::read(&report).unwrap()).unwrap()
    };
    scripts.iter().map(run).collect()
}

#[test]
#[ignore = "builds and launches a collection app with a native view"]
fn a_collection_app_reads_its_version_and_the_events_of_a_native_view() {
    let probe = probe_dial(
        "module:\n  view dial-box:\n    event turned(degrees: number)\n",
        r#"import AppKit
import ExactAppModules

final class DialModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Dial.tag: Dial.factory(measureAtWidth: Dial.fit) { _, events in Dial(events: events) }]
  }
}

final class Dial: LocalDial_DialBox {
  static func fit(_ width: CGFloat, _ props: Props) -> ExactNativeFactory.Measurement? {
    (width * 2, nil)
  }
  private let box = NSView()
  override var view: ExactNativeView { box }
  override init(events: ExactNativeEvents) {
    super.init(events: events)
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      try? self.emitTurned(Double(self.box.bounds.height))
    }
  }
}
"#,
        r#"use dial-box from "local/dial"
type Note = { id: string }
type Build = { version: string, buildNumber: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource release = exactDelivery() as shape Build
  state degrees = 0
  action turn(value: number):
    degrees = value
  view:
    column:
      text `Version ${release.version} (${release.buildNumber})`
      dial-box turned=turn width=45 min-height=1
      if degrees > 0:
        text `Turned ${degrees}` testId="turned"
      list virtualized=true height=240 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.id
"#,
        &["wait-for:turned:10000"],
    );
    let texts = probe_texts(&probe[0]);
    assert!(texts.contains(&"Turned 90"), "{probe:?}");
    assert!(texts.contains(&"Version 2.4 (17)"), "{texts:?}");
}

#[test]
#[ignore = "builds and launches a release and tabs onto a group around a native view"]
fn tab_runs_the_focus_action_of_a_group_around_a_native_view() {
    let probes = probe_built_dial(
        true,
        "module:\n  view dial-box:\n    event turned(degrees: number)\n",
        r#"import AppKit
import ExactAppModules

final class DialModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Dial.tag: Dial.factory { _, events in Dial(events: events) }]
  }
}

final class Knob: NSView {
  override var acceptsFirstResponder: Bool { true }
  override var canBecomeKeyView: Bool { true }
}

final class Dial: LocalDial_DialBox {
  private let knob = Knob()
  override var view: ExactNativeView { knob }
  override var keyView: NSView? { knob }
}
"#,
        r#"use dial-box from "local/dial"
component App:
  state seen = ""
  action enter:
    seen = seen + "in "
  action leave:
    seen = seen + "out "
  view:
    column:
      button "Last" testId="last"
      column tabindex=0 focus=enter blur=leave aria-label="Results" testId="results":
        dial-box testId="dial" width=40 height=40
      if seen == "in ":
        text "Entered" testId="entered"
      if seen == "in out ":
        text "Left" testId="left"
      if seen == "in out in ":
        text "Back" testId="back"
"#,
        &[
            "focus:last;tab;wait-for:entered:3000",
            "focus:last;tab;tab;wait-for:left:3000",
            "focus:last;tab;focus:dial;focus:results;wait-for:back:3000",
        ],
    );
    check_focus(&probes[0], "results", 3, &[]);
    // The view inside is an element of its own, as on the web.
    check_focus(&probes[1], "dial", 4, &[]);
    check_focus(&probes[2], "results", 5, &[]);
}

#[test]
#[ignore = "builds and launches an app and commands a native view on two visits of one route"]
fn a_view_command_reaches_the_visit_that_ran_it() {
    let swift = r#"import AppKit
import ExactAppModules

final class DialModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Dial.tag: Dial.factory { _, events in Dial(events: events) }]
  }
}

final class Dial: LocalDial_DialBox {
  private let box = NSView()
  override var view: ExactNativeView { box }
  override func perform(_ command: Command) throws {
    switch command {
    case .turn(let degrees): try emitTurned(degrees)
    }
  }
}
"#;
    let source = r#"use dial-box from "local/dial"
routes nav:
  home "/" Home:
    dial "/dial/:id" Turning
  notfound NotFound
component App:
  action open(id: string):
    nav = push(nav, path("dial", id))
  action leave:
    nav = back(nav)
  view:
    column:
      button "First" testId="open-1" press=open("1")
      button "Second" testId="open-2" press=open("2")
      button "Back" testId="back" press=leave
      main navigationKey=`${top(nav).id}`:
        outlet
component Home:
  view:
    text "Home"
component Turning(id: string):
  state degrees = 0
  action turn:
    dial-box.turn(target="dial", degrees=90)
  action turned(value: number):
    degrees = degrees + value
  view:
    column:
      dial-box id="dial" turned=turned width=40 height=40
      button "Turn" testId=`turn-${id}` press=turn
      text `Dial ${id} at ${degrees}`
      if degrees > 0:
        text "Turned" testId=`turned-${id}`
component NotFound:
  view:
    text "Not found"
"#;
    let module = "module:\n  view dial-box:\n    event turned(degrees: number)\n    command turn(degrees: number) once\n";
    let second = "press:open-1;wait-for:turn-1:5000;press:open-2;wait-for:turn-2:5000;press:turn-2;wait-for:turned-2:5000";
    let first = format!("{second};press:back;wait:1000");
    let turned_first = format!("{first};press:turn-1;wait-for:turned-1:5000");
    let probes = probe_dial(module, swift, source, &[second, &first, &turned_first]);
    for (probe, text) in probes
        .iter()
        .zip(["Dial 2 at 90", "Dial 1 at 0", "Dial 1 at 90"])
    {
        assert_eq!(probe["script"]["missed"], serde_json::json!([]), "{probe}");
        assert!(probe_texts(probe).contains(&text), "{probe}");
    }
}

#[test]
#[ignore = "counts the observations of a Swift provider in an AppKit window"]
fn readers_of_one_stream_share_an_observation() {
    let ws = workspace_root();
    let app = ws.join("apple/tool/tests/native_views/streams");
    let steps = fs::read_to_string(app.join("steps.swift")).unwrap();
    exercise_window(
        &app,
        &ws.join("target/macos-streams"),
        "Streams",
        &include_str!("StreamsWindow.swift").replace("STEPS", &steps),
        true,
    );
}

#[test]
#[ignore = "fits a wrapping field before placement in an AppKit window"]
fn native_view_measures_proposed_widths() {
    let ws = workspace_root();
    let app = tempfile::tempdir().unwrap();
    let modules = app.path().join("modules/apple");
    fs::create_dir_all(&modules).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.fit","name":"Fit"},"modules":["wrapping-field"]}"#,
    )
    .unwrap();
    let fixture = ws.join("apple/tool/tests/appearance");
    fs::copy(
        fixture.join("ProposedSize.swift"),
        modules.join("Fit.swift"),
    )
    .unwrap();
    fs::copy(
        fixture.join("ProposedSize.contract"),
        app.path().join("app.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &ws.join("target/macos-native-fit"),
        "Fit",
        include_str!("SizeWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "lays out native views beside a text in an AppKit window"]
fn a_native_view_reports_its_size_and_first_baseline() {
    let ws = workspace_root();
    let app = tempfile::tempdir().unwrap();
    let modules = app.path().join("modules/apple");
    fs::create_dir_all(&modules).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.size","name":"Size"},"modules":["measured-panel","split-word","busy-panel"]}"#,
    )
    .unwrap();
    let fixture = ws.join("apple/tool/tests/appearance");
    fs::copy(
        fixture.join("NativeViewSize.swift"),
        modules.join("Size.swift"),
    )
    .unwrap();
    let source = fs::read_to_string(fixture.join("NativeViewSize.contract")).unwrap();
    // A virtualized list moves the engine to its own thread.
    let list = format!(
        r#"{source}        list virtualized=true height=80 estimated-item-height=40:
          for i in range(8) key=i:
            text `row ${{i}}` height=40
"#
    );
    for (source, out) in [(&source, "direct"), (&list, "worker")] {
        fs::write(app.path().join("app.contract"), source).unwrap();
        exercise_window(
            app.path(),
            &ws.join("target/macos-native-size").join(out),
            "Size",
            include_str!("SizeWindow.swift"),
            false,
        );
    }
}

#[test]
#[ignore = "shows system definitions over the words of an AppKit window"]
fn a_definition_opens_at_the_baseline_of_its_word() {
    let ws = workspace_root();
    let page = ws.join("modules/packages/dictionary/tests/definitions");
    let app = tempfile::tempdir().unwrap();
    fs::copy(page.join("app.json"), app.path().join("app.json")).unwrap();
    let source = &fs::read_to_string(page.join("app.contract")).unwrap();
    // A virtualized list moves the engine to its own thread.
    let rows = r#"        for row in ["far", "b", "c", "d", "e", "f", "g", "h"] key=row:
          text (row == "far" ? "Far harbour" : row) id=row testId=row height=40"#;
    let (head, rest) = source.split_once("        column:\n").unwrap();
    let (_, tail) = rest.split_once("          box height=300").unwrap();
    let list =
        format!("{head}{rows}{tail}").replacen("scroll height", "list virtualized=true height", 1);
    // Balanced lines are painted as glyphs.
    let list = list.replace(
        "line-height=\"26px\"",
        "line-height=\"26px\" text-wrap=\"balance\"",
    );
    assert_eq!(list.matches("balance").count(), 2);
    for (source, out) in [(source, "direct"), (&list, "worker")] {
        fs::write(app.path().join("app.contract"), source).unwrap();
        exercise_window(
            app.path(),
            &ws.join("target/macos-definitions").join(out),
            "Definitions",
            include_str!("DefinitionsWindow.swift"),
            true,
        );
    }
}

#[test]
#[ignore = "reads a named pasteboard from a menu command of an AppKit window"]
fn a_menu_command_reads_what_another_app_copied() {
    let ws = workspace_root();
    let page = ws.join("modules/packages/clipboard/tests/paste");
    let app = tempfile::tempdir().unwrap();
    fs::copy(page.join("app.json"), app.path().join("app.json")).unwrap();
    let source = fs::read_to_string(page.join("app.contract")).unwrap();
    let button = "button \"Paste\" press=paste";
    assert_eq!(source.matches(button).count(), 1);
    let command = format!("{button} -exact-menu=\"file\" aria-keyshortcuts=\"Meta+Shift+V\"");
    fs::write(
        app.path().join("app.contract"),
        source.replace(button, &command),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &ws.join("target/macos-pasteboard"),
        "Pasteboard",
        include_str!("PasteWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "asks the system about a named pasteboard from an AppKit window"]
fn a_menu_offers_to_paste_only_an_address() {
    let ws = workspace_root();
    exercise_window(
        &ws.join("modules/packages/clipboard/tests/article"),
        &ws.join("target/macos-article"),
        "Article",
        include_str!("ArticleWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "copies to a named pasteboard from an AppKit window, and reads it in another process"]
fn another_process_pastes_each_form_of_a_copy() {
    let ws = workspace_root();
    exercise_window(
        &ws.join("modules/packages/clipboard/tests/copy"),
        &ws.join("target/macos-copied"),
        "Copied",
        include_str!("CopyWindow.swift"),
        false,
    );
}

pub(super) fn check_app_modules(cache: &Path) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("app.contract"), include_str!("Panel.contract")).unwrap();
    fs::create_dir_all(app.join("modules/apple")).unwrap();
    fs::write(
        app.join("modules/apple/Panel.swift"),
        include_str!("../NativePanel.swift"),
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
        "app":{"id":"org.example.launchparts","name":"LaunchParts"},
        "modules":["sample-panel","route-panel"],
        "launch":["reader","gate"],
        "host":{"macos":{"resources":[{"from":"sample","to":"Resources/Example/data.txt"}]}}
    }"#,
    )
    .unwrap();
    fs::write(app.join("sample"), "sample data").unwrap();
    for (name, source) in [
        (
            "reader",
            r#"import Foundation
enum ReaderLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    let file = Bundle.main.resourceURL!.appendingPathComponent("Example/data.txt")
    print(try String(contentsOf: file, encoding: .utf8))
    return { print("reader closed") }
  }
}"#,
        ),
        (
            "gate",
            r#"import Foundation
enum GateLaunch: ExactLaunchPart {
  static func launch() throws -> () -> Void {
    print("gate open")
    if CommandLine.arguments.contains("--refuse") { throw CocoaError(.userCancelled) }
    return { print("gate closed") }
  }
}"#,
        ),
    ] {
        let root = app.join(format!("modules/{name}/apple/launch"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(format!("{name}.swift")), source).unwrap();
    }
    let host = exact_macos::build::build_or_stamp_dev_host_generation(app, cache, Some(3)).unwrap();
    assert!(host.bundle.starts_with(cache.join("app-gen-3")));
    let log = app.join("events");
    for mode in ["--refuse", "--refuse-props", "normal", "--close-at-quit"] {
        let report = app.join(format!("{mode}.json"));
        let mut cmd = Command::new(&host.executable);
        cmd.current_dir(app)
            .env("CFFIXED_USER_HOME", app)
            .args([
                "--exact-background",
                "--exact-exit-after-probe",
                "--exact-probe",
            ])
            .arg(&report)
            .stdout(fs::File::create(&log).unwrap());
        if mode != "normal" {
            cmd.arg(mode);
        }
        if mode != "--refuse" {
            cmd.args([
                "--exact-script",
                "scroll:rows:900;scroll-settle:rows;press:other",
            ]);
        }
        let status = run_probe_command(&host.executable, &mut cmd);
        let events = fs::read_to_string(&log).unwrap();
        if mode == "--refuse" {
            assert!(!status.success() && !report.exists());
            assert_eq!(events, "sample data\ngate open\nreader closed\n");
        } else {
            assert!(status.success());
            let scene = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
            let labels = probe_texts(&scene);
            assert!(
                labels.contains(&"mounted") && !labels.contains(&"stale"),
                "{scene}"
            );
            assert_eq!(scene["script"]["steps"], 3, "{scene}");
            assert_eq!(scene["script"]["missed"], serde_json::json!([]), "{scene}");
            assert_eq!(scene["window_count"], 2, "{scene}");
            let recovery = if mode == "--refuse-props" {
                "panel recovered\n"
            } else {
                ""
            };
            assert_eq!(
                events,
                format!("sample data\ngate open\n{recovery}panel module closed\nauxiliary module closed\ngate closed\nreader closed\n")
            );
        }
    }
}

#[test]
#[ignore = "tabs to the mounted deck picker in an AppKit window"]
fn tab_reaches_the_deck_picker() {
    let ws = workspace_root();
    exercise_window(
        &ws.join("host/macos/tests/forms"),
        &ws.join("target/macos-forms"),
        "Forms",
        include_str!("../forms/Tab.swift"),
        false,
    );
}

#[test]
#[ignore = "changes a mounted goal gauge in an AppKit window"]
fn goal_gauge_tracks_the_committed_count() {
    let ws = workspace_root();
    exercise_window(
        &ws.join("apple/tool/tests/native_views/gauge"),
        &ws.join("target/macos-goal"),
        "Goal",
        include_str!("GoalWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "places live Contract rows in an AppKit box"]
fn native_slot_card() {
    let ws = workspace_root();
    let fixture = ws.join("apple/tool/tests/native_views/slots");
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::copy(fixture.join("app.json"), root.join("app.json")).unwrap();
    assert!(Command::new("/bin/cp")
        .arg("-R")
        .arg(fixture.join("modules"))
        .arg(root)
        .status()
        .unwrap()
        .success());
    // A virtualized list selects the AppKit worker for the queue test.
    let mut source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    source.push_str(
        r#"      list virtualized=true height=80 estimated-item-height=40:
        for i in range(8) key=i:
          text `row ${i}` height=40
"#,
    );
    fs::write(root.join("app.contract"), source).unwrap();
    exercise_window(
        root,
        &ws.join("target/macos-d2-native-children"),
        "Slots",
        include_str!("SlotWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "switches Swift stores in an AppKit window"]
fn restart_words() {
    let ws = workspace_root();
    let app = ws.join("apple/tool/tests/native_views/restart");
    let steps = fs::read_to_string(app.join("steps.swift")).unwrap();
    exercise_window(
        &app,
        &ws.join("target/macos-restart"),
        "RestartWords",
        &include_str!("StreamsWindow.swift").replace("STEPS", &steps),
        true,
    );
}

#[test]
#[ignore = "opens Finder selections in AppKit windows"]
fn finder_book_windows() {
    let ws = workspace_root();
    let home = exercise_window(
        &ws.join("host/macos/tests/package/books"),
        &ws.join("target/macos-books"),
        "Books",
        include_str!("books/Windows.swift"),
        true,
    );
    for selection in ["--link", "--note", "--missing"] {
        run_window(&home, "Books", [selection]);
    }
}

#[test]
#[ignore = "opens files in a status app without a Swift reader or protocol handlers"]
fn finder_status_windows() {
    let app = tempfile::tempdir().unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_str(include_str!("books/app.json")).unwrap();
    let settings = manifest.as_object_mut().unwrap();
    settings.insert("packages".into(), serde_json::json!(["local/import-bar"]));
    settings.remove("protocol_handlers");
    manifest["host"]["macos"]["activationPolicy"] = "automatic".into();
    let module = app.path().join("modules/import-bar");
    fs::create_dir_all(module.join("macos")).unwrap();
    let schema = include_str!("../forms/modules/import-bar/module.contract")
        .replace("module:", "module:\n  requires fs.read");
    fs::write(module.join("module.contract"), schema).unwrap();
    fs::write(
        module.join("macos/ImportBar.swift"),
        include_str!("../forms/modules/import-bar/macos/ImportBar.swift"),
    )
    .unwrap();
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"use import-bar from "local/import-bar"

routes nav:
  home "/"
  read "/read"

component App:
  action show:
    focus()
  view:
    column:
      button "Books" -exact-menu="status" press=show
      import-bar(label=top(nav).name, known=true, fraction=1, width=100, height=32)
"#,
    )
    .unwrap();
    let home = build_window_fixture(
        app.path(),
        &workspace_root().join("target/macos-status-books"),
        "TrayBooks",
        include_str!("books/Status.swift"),
        WindowMode::Visible,
    );
    run_window(&home, "TrayBooks", []);
    run_window(&home, "TrayBooks", ["--pair"]);
}

#[test]
#[ignore = "checks hit testing in an AppKit window"]
fn a_reading_label_leaves_the_click_to_its_button() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in exact_module_schema::local::install::files("reading-text").unwrap() {
        let file = app.join("modules/reading-text").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.reading","name":"Reading"},"packages":["local/reading-text"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use { reading-text, ReadingRun } from "local/reading-text"
component App:
  derive runs = [ReadingRun(id="station", base="東京", reading=some("とうきょう"), spans=[])]
  state visits = 0
  action visit:
    visits = visits + 1
  view:
    column:
      button testId="station" press=visit aria-label="東京" appearance="none" width=150 height=60:
        reading-text runs=runs revealed=["station"] singleLine=true width=150 height=40 lang="ja" font-family="Hiragino Sans" font-size="-exact-scaled(21px, -exact-headline)" color="-exact-secondary-label"
      reading-text runs=runs revealed=["station"] width=150 height=40 lang="ja" font-family="Missing Reading Face" font-size="-exact-scaled(21px, -exact-headline)" color="-exact-secondary-label"
      text "東京" testId="face" width=150 lang="ja" font-family="Hiragino Sans" font-size="-exact-scaled(21px, -exact-headline)" color="-exact-secondary-label"
      text "東京" testId="fallback" width=150 lang="ja" font-family="Missing Reading Face" font-size="-exact-scaled(21px, -exact-headline)" color="-exact-secondary-label"
      text `Visits: ${visits}` testId="visits"
"#,
    )
    .unwrap();
    exercise_window(
        app,
        &workspace_root().join("target/macos-reading"),
        "Reading",
        include_str!("ReadingWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "resizes an action row in an AppKit window"]
fn fit_actions_keeps_focus_and_changes_the_whole_row() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (name, content) in exact_module_schema::local::install::files("fit-actions").unwrap() {
        let file = app.join("modules/fit-actions").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.actions","name":"Actions"},"packages":["local/fit-actions"],"host":{"macos":{"keyboardNavigation":true}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        include_str!("../../../../modules/schema/src/local/install/fit-actions/row.contract"),
    )
    .unwrap();
    exercise_window(
        app,
        &workspace_root().join("target/macos-fit-actions"),
        "Actions",
        include_str!("ActionsWindow.swift"),
        false,
    );
}

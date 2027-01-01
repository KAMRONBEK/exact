//! AppKit hardware checks and floor measurements (LLP 1252 D4/D5, P16).
//! The offscreen check runs by default on macOS. For full bundle measurements run
//! `cargo test --locked -p exact-macos --test appkit_hardware -- --ignored --nocapture --test-threads=1`
#![cfg(target_os = "macos")]

use exact_macos::{build_app, MacosBuildOptions};
use floor::{build_floor_app, zip_bytes};
use package::WindowMode;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

fn release_in(out_dir: PathBuf) -> MacosBuildOptions {
    MacosBuildOptions {
        release: true,
        out_dir: Some(out_dir),
        ..Default::default()
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn run_with_probe_and_script(
    exec: &Path,
    probe_path: &Path,
    script: Option<&str>,
) -> serde_json::Value {
    run_with_probe_and_options(exec, probe_path, script, &[])
}

fn run_with_probe_and_options(
    exec: &Path,
    probe_path: &Path,
    script: Option<&str>,
    more: &[&str],
) -> serde_json::Value {
    run_probe(Command::new(exec).args(more), probe_path, script)
}

fn run_probe(cmd: &mut Command, probe_path: &Path, script: Option<&str>) -> serde_json::Value {
    let _ = fs::remove_file(probe_path);
    cmd.args([
        "--exact-background",
        "--exact-probe",
        probe_path.to_str().unwrap(),
        "--exact-exit-after-probe",
    ]);
    if let Some(s) = script {
        cmd.args(["--exact-script", s]);
    }
    let status = run_probe_command(&PathBuf::from(cmd.get_program()), cmd);
    let text = fs::read_to_string(probe_path)
        .unwrap_or_else(|e| panic!("read probe {}: {e}", probe_path.display()));
    let probe: serde_json::Value = serde_json::from_str(&text).unwrap();
    let missed = !probe["script"]["reasons"].is_null();
    assert_eq!(status.code(), Some(missed.into()), "{probe}");
    probe
}

fn run_probe_command(exec: &Path, cmd: &mut Command) -> std::process::ExitStatus {
    let child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {}: {e}", exec.display()));
    wait_for_probe(exec, child)
}

fn wait_for_probe(exec: &Path, child: std::process::Child) -> std::process::ExitStatus {
    wait_for_exit(exec, child, Duration::from_secs(20))
}

fn wait_for_exit(
    exec: &Path,
    mut child: std::process::Child,
    timeout: Duration,
) -> std::process::ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("timed out waiting for {}", exec.display());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn probe_texts(probe: &serde_json::Value) -> Vec<&str> {
    probe["texts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect()
}

fn run_with_probe(exec: &Path, probe_path: &Path) -> serde_json::Value {
    run_with_probe_and_script(exec, probe_path, None)
}

fn process_usage(pid: libc::pid_t) -> Option<libc::rusage_info_v4> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the buffer matches the requested version and is read only after success.
    unsafe {
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, usage.as_mut_ptr().cast()) != 0 {
            return None;
        }
        Some(usage.assume_init())
    }
}

fn memory_report(sample: Option<libc::rusage_info_v4>, secs: u64) -> String {
    match sample {
        Some(usage) => format!(
            "rss@{secs}s={} KiB, footprint@{secs}s={:.1} MiB",
            usage.ri_resident_size / 1024,
            usage.ri_phys_footprint as f64 / 1_048_576.0
        ),
        None => format!("rss@{secs}s=unavailable, footprint@{secs}s=unavailable"),
    }
}

#[test]
fn macos_memory_report_keeps_rss_and_footprint_separate() {
    let mut usage = process_usage(std::process::id() as libc::pid_t).unwrap();
    assert!(usage.ri_resident_size > 0 && usage.ri_phys_footprint > 0);

    usage.ri_resident_size = 8192 * 1024;
    usage.ri_phys_footprint = 2560 * 1024;
    assert_eq!(
        memory_report(Some(usage), 3),
        "rss@3s=8192 KiB, footprint@3s=2.5 MiB"
    );
    assert_eq!(
        memory_report(process_usage(-1), 3),
        "rss@3s=unavailable, footprint@3s=unavailable"
    );
}

fn measure_memory_at_rest(exec: &Path, probe_path: &Path, settle_secs: u64) -> String {
    let _ = fs::remove_file(probe_path);
    let mut child = Command::new(exec)
        .args([
            "--exact-background",
            "--exact-probe",
            probe_path.to_str().unwrap(),
        ])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !probe_path.is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        probe_path.is_file(),
        "probe did not appear for {}",
        exec.display()
    );
    std::thread::sleep(Duration::from_secs(settle_secs));
    let sample = process_usage(child.id() as libc::pid_t);
    let _ = child.kill();
    let _ = child.wait();
    memory_report(sample, settle_secs)
}

#[test]
#[ignore = "runs the macOS text normalizer with the Swift toolchain"]
fn windows_line_endings_collapse_to_one_space() {
    let source = include_str!("../swift/Text.swift");
    let start = source.find("func collapseWhitespace(").unwrap();
    let end = source.find("func clampBaseline(").unwrap();
    run_swift(&[
        "import Foundation",
        &source[start..end],
        r#"precondition(collapseWhitespace("  Natural\r\n  spacing  ") == "Natural spacing")
precondition(collapseWhitespace("\r\n🍰\t\tcafé\r\n") == "🍰 café")"#,
    ]);
}

// Optimized as in a release app: the optimizer can leave a string on AppKit's live storage where
// the interpreter copies it.
fn run_swift(parts: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let (main, probe) = (dir.path().join("main.swift"), dir.path().join("probe"));
    fs::write(&main, parts.join("\n")).unwrap();
    let built = Command::new("xcrun")
        .args(["swiftc", "-O", "-o"])
        .args([&probe, &main])
        .status()
        .unwrap();
    assert!(built.success(), "Swift probe did not compile: {built}");
    let status = Command::new(&probe).status().unwrap();
    assert!(status.success(), "Swift probe exited with {status}");
}

#[test]
#[ignore = "runs the native AppKit editor with the Swift toolchain"]
fn seeded_text_area_undo_cannot_escape_the_edited_note() {
    let source = include_str!("../swift/Field.swift");
    let section = |start: &str, end: &str| {
        let rest = &source[source.find(start).unwrap()..];
        &rest[..rest.find(end).unwrap()]
    };
    run_swift(&[
        field_input::text_comparison(),
        section("private let macAreaInset", "/// What AppKit adds"),
        "let macFieldBorder: (line: Float, area: Float) = (0, 0)",
        section("private let macAreaLight", "extension NSTextField {"),
        section(
            "class SceneTextAreaView:",
            "final class SceneTextAreaScroll:",
        ),
        section(
            "@MainActor protocol MacDraftEditor:",
            "extension SessionView {",
        ),
        include_str!("../../../apple/selection/TextReplacement.swift"),
        include_str!("../../../apple/selection/WaitingFormats.swift"),
        include_str!("../../../apple/selection/EditorText.swift"),
        include_str!("../swift/ReplaceText.swift"),
        include_str!("../swift/PlainReplacement.swift"),
        include_str!("FieldSelectionStub.swift"),
        // The stub of a plan without `maxlength`.
        "@MainActor func insertAppText(_ editor: NSTextView, _ text: String, _ range: NSRange) { editor.insertText(text, replacementRange: range) }",
        include_str!("../swift/WritingSuggestionsStub.swift"),
        include_str!("../swift/CompositionStartStub.swift"),
        include_str!("../swift/Composition.swift")
            .split("extension SessionView")
            .next()
            .unwrap(),
        include_str!("Replacement.swift"),
        include_str!("../swift/MarkdownImages.swift"),
        include_str!("ImageReplacement.swift"),
        include_str!("EditorText.swift"),
    ]);
}

#[test]
#[ignore = "builds and launches overlapping cards on macOS"]
fn reversing_keyed_siblings_reorders_existing_views() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("app.contract"),
        r##"component Cards:
  state reverse = false
  action flip:
    reverse = !reverse
  view:
    column width="100%" height="100%" padding=12:
      button testId="flip" press=flip:
        text (reverse ? "Reversed" : "Original")
      box width=240 height=240 position="relative" background-color="#ababab":
        for i in range(3) key=(reverse ? 2 - i : i):
          box width=150 height=150 position="absolute" top=16 left=16 background-color=((reverse ? 2 - i : i) == 0 ? "#ff8800" : "#123456")
"##,
    )
    .unwrap();
    let app = build_app(
        root,
        &MacosBuildOptions {
            release: true,
            out_dir: Some(workspace_root().join("target/macos-keyed-cards")),
            ..Default::default()
        },
    )
    .unwrap();
    let probe =
        run_with_probe_and_script(&app.executable, &root.join("flip.json"), Some("press:flip"));
    assert_eq!(probe["texts"][0], "Reversed");
    assert_eq!(probe["created_views"], probe["view_count"]);
    assert_eq!(probe["last_apply_reorder_parents"], 1);
}

#[path = "package/mod.rs"]
mod package;

#[path = "control/mod.rs"]
mod control;

#[test]
fn appkit_reports_title_and_toolbar_bands_at_fixed_size() {
    let source = check_viewport(&[
        include_str!("../swift/ViewInsets.swift"),
        include_str!("Viewport.swift"),
    ]);
    let leaked = source.replace(
        "window.contentView === view || pageBesideSidebar(window) === view",
        "true",
    );
    assert_ne!(leaked, source);
    let result = Command::new("xcrun")
        .args(["swift", "-e", &leaked])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("embedded fit changed the window chrome")
    );
}

#[test]
fn appkit_reports_the_system_scheme_under_window_overrides() {
    // Both collection products enter the viewport through this SessionView method.
    let session = include_str!("../swift/SessionView.swift");
    let start = session.find("  func mountPreparedOriginSession(").unwrap();
    let mount = session[start..]
        .split_once("  private func sessionOpened(")
        .unwrap()
        .0;
    check_viewport(&[
        include_str!("../swift/WindowInsets.swift"),
        include_str!("../swift/SystemScheme.swift"),
        include_str!("../../../apple/glass/Availability.swift"),
        include_str!("../swift/ScreenOrientation.swift"),
        "extension SessionView {",
        mount,
        "}",
        include_str!("SystemScheme.swift"),
    ]);
}

#[test]
fn appkit_reports_glass_alone_before_open() {
    check_viewport(&[
        include_str!("../swift/WindowInsets.swift"),
        include_str!("../swift/SystemScheme.swift"),
        include_str!("../../../apple/glass/Availability.swift"),
        include_str!("DisplayWindow.swift"),
        include_str!("GlassOpening.swift"),
    ]);
}

#[test]
fn appkit_reports_each_display_setting_that_the_app_reads() {
    check_viewport(&[
        include_str!("../swift/WindowInsets.swift"),
        include_str!("../swift/SystemScheme.swift"),
        include_str!("../swift/DisplayPreferences.swift"),
        include_str!("DisplayWindow.swift"),
        include_str!("DisplayPreferences.swift"),
    ]);
}

#[test]
fn show_borders_calls_back_while_somebody_observes_it() {
    let source = [
        include_str!("../swift/ShowBorders.swift"),
        include_str!("ShowBorders.swift"),
    ]
    .join("\n");
    let status = Command::new("xcrun")
        .args(["swift", "-e", &source])
        .status();
    assert!(status.unwrap().success());
}

fn check_viewport(parts: &[&str]) -> String {
    let shared = concat!(
        include_str!("../swift/PageZoom.swift"),
        include_str!("../swift/Viewport.swift"),
        "extension NSWindow { func keepTop(of _: NSRect) {} }\n",
        include_str!("ViewportSession.swift")
    );
    let source = format!("{shared}\n{}", parts.join("\n"));
    assert!(Command::new("xcrun")
        .args(["swift", "-e", &source])
        .status()
        .unwrap()
        .success());
    source
}

#[test]
fn a_preview_keeps_its_layout_and_sheets_after_an_edit() {
    let between = |source: &str, start: &str, end: &str| {
        let from = source.find(start).unwrap();
        let to = from + source[from..].find(end).unwrap();
        source[from..to].to_owned()
    };
    let mut selected = exact_macos::select::dynamic_dev_selection("14.0");
    selected.viewport = false;
    let links = exact_macos::build::emit_links(&selected).1;
    let controls = include_str!("../swift/Controls.swift");
    let source = [
        include_str!("PreviewWindow.swift"),
        include_str!("../../../apple/preview/PreviewDisplay.swift"),
        include_str!("../swift/Preview.swift"),
        &between(controls, "extension NSView {", "final class MacBoxContent"),
        &between(&links, "@MainActor struct AppViewport", "\n}\n"),
        "\n}\n",
    ]
    .join("\n");
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    fs::write(&main, source).unwrap();
    let display = r#"{"width":320,"height":400,"text-scale":1.5}"#;
    fs::write(dir.path().join("preview.json"), display).unwrap();
    assert!(Command::new("xcrun")
        .arg("swift")
        .arg(&main)
        .arg("--host-socket")
        .arg(dir.path().join("edit"))
        .status()
        .unwrap()
        .success());
}

#[test]
#[ignore = "builds Fieldbook and exercises AppKit, TextKit, menus and persistence offscreen"]
fn fieldbook_uses_real_appkit_editing_and_restores_the_workspace() {
    let ws = workspace_root();
    let out = ws.join("target/macos-fieldbook-window");
    let home = exercise_window(
        &ws.join("apps/fieldbook"),
        &out,
        "Fieldbook",
        include_str!("FieldbookWindow.swift"),
        false,
    );
    let root = home.path();
    for name in [
        "light", "panel", "note", "saved", "markdown", "divider", "table", "narrow", "dark",
    ] {
        let filename = format!("{name}.png");
        let png = fs::read(root.join(&filename)).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{filename}");
        fs::write(out.join(&filename), png).unwrap();
    }
}

#[test]
#[ignore = "exercises the same editing and close behavior with the direct session"]
fn fieldbook_workspace_on_main() {
    let ws = workspace_root();
    let app = ws.join("apps/fieldbook");
    let direct = tempfile::tempdir().unwrap();
    for name in ["app.contract", "app.ts", "writing.ts", "store.rs"] {
        fs::copy(app.join(name), direct.path().join(name)).unwrap();
    }
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(app.join("app.json")).unwrap()).unwrap();
    manifest["host"]["macos"]["workerEngine"] = false.into();
    fs::write(direct.path().join("app.json"), manifest.to_string()).unwrap();
    exercise_window(
        direct.path(),
        &ws.join("target/macos-fieldbook-direct"),
        "Fieldbook",
        include_str!("FieldbookWindow.swift"),
        false,
    );
}

fn exercise_window(
    app: &Path,
    out: &Path,
    name: &str,
    exercise: &str,
    visible: bool,
) -> tempfile::TempDir {
    let mode = if visible {
        WindowMode::Visible
    } else {
        WindowMode::Offscreen
    };
    let home = build_window_fixture(app, out, name, exercise, mode);
    if name == "ListStrip" {
        for style in ["Always", "WhenScrolling"] {
            run_window(
                &home,
                name,
                ["--exact-background", "-AppleShowScrollBars", style],
            );
        }
    } else {
        run_window(&home, name, (!visible).then_some("--exact-background"));
    }
    home
}

fn build_window_fixture(
    app: &Path,
    out: &Path,
    name: &str,
    exercise: &str,
    mode: WindowMode,
) -> tempfile::TempDir {
    let live = matches!(mode, WindowMode::Live);
    let ws = workspace_root();
    let product = build_app(app, &release_in(out.to_owned())).unwrap();
    let (plan, _, envelope) = exact_macos::build::compile_app_or_origin(app).unwrap();
    let config = exact_macos::MacosAppConfig::load(app).unwrap();
    let selected = exact_macos::select::select_for_plan(&plan, &config, true);
    let work = out.join("work");
    let host = ws.join("host/macos/swift");
    let home = tempfile::tempdir_in(out).unwrap();
    let root = home.path().canonicalize().unwrap();
    let contents = root.join(format!("{name}.app/Contents"));
    let executable = contents.join("MacOS").join(name);
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    let shipped = product.bundle.join("Contents");
    let bundle_id = package::window_plist(&shipped, &contents, &root, name, mode);
    if matches!(name, "ListVideo" | "ListAudio") {
        // Offscreen windows can mount the first row before exerciseWindow runs.
        let data = root
            .join("Library/Application Support")
            .join(bundle_id)
            .join("data");
        fs::create_dir_all(&data).unwrap();
        let (source, saved) = if name == "ListAudio" {
            ("tone.wav", "next.wav")
        } else {
            ("clip.mp4", "saved.mp4")
        };
        fs::copy(app.join("assets").join(source), data.join(saved)).unwrap();
    }
    assert!(Command::new("/bin/cp")
        .arg("-R")
        .arg(shipped.join("Resources"))
        .arg(contents.join("Resources"))
        .status()
        .unwrap()
        .success());
    // Exercise the same window setup as the executable. Replace only the event loop.
    let source = fs::read_to_string(host.join("App.swift")).unwrap();
    let fixture = if live {
        mail::live_entry(source)
    } else {
        let exercise = "MainActor.assumeIsolated { delegate.exerciseWindow() }";
        assert!(source.contains("app.run()") && source.contains("RunLoop.main.run()"));
        source
            .replace("app.run()", exercise)
            .replace("RunLoop.main.run()", exercise)
    };
    let fixture = if name == "ListRestore" {
        fixture
            .replace("NSApplication.shared", "ReviewApplication.shared")
            .replace("reviewMacQuit {", "reviewForTest {")
            .replace("reviewMacServicesQuit(sessionView)", "reviewApp.services")
    } else if name == "Fieldbook" {
        fixture.replace("NSApplication.shared", "FieldbookApplication.shared")
    } else if matches!(name, "ListWindows" | "Links") {
        fixture.replace("NSApplication.shared", "PageApplication.shared")
    } else {
        fixture
    };
    let entry = root.join("App.swift");
    fs::write(&entry, format!("{fixture}\n{exercise}")).unwrap();
    let mut compile = Command::new("xcrun");
    compile.args(["--sdk", "macosx", "swiftc"]);
    if name == "PageMenu" {
        compile.args(["-D", "DEVELOPMENT"]);
    }
    compile
        .args(exact_macos::select::swift_defines(&selected))
        .args([
            "-parse-as-library",
            "-swift-version",
            "5",
            "-target",
            &exact_macos::select::swift_target_triple(&config.minimum_os),
            "-whole-module-optimization",
            "-Osize",
            "-framework",
            "Security",
            "-framework",
            "QuartzCore",
            "-Xlinker",
            "-dead_strip",
            "-import-objc-header",
        ])
        .arg(if live {
            mail::live_bridge(&root, selected.worker_engine)
        } else {
            work.join("Bridge.h")
        })
        .arg("-I")
        .arg(&work)
        .arg("-I")
        .arg(ws.join("apple/include"));
    for &source in exact_macos::build::HOST_SOURCES {
        let path = match source {
            "App.swift" => entry.clone(),
            "Input.swift" if live => mail::window_input(&root, "MailWheelWindow"),
            "Input.swift" if name == "ListWindows" => mail::window_input(&root, "PageWindow"),
            "Input.swift" if name == "ListScreen" => mail::window_input(&root, "ScreenWindow"),
            "Input.swift" if name == "ListWeights" => mail::window_input(&root, "LabelScaleWindow"),
            "Input.swift" if name == "Words" => mail::window_input(&root, "WordsWindow"),
            "Input.swift" if name == "ListEditorEvents" => {
                mail::window_input(&root, "EditorWindow")
            }
            _ => host.join(source),
        };
        compile.arg(path);
    }
    let mut links = work.join("Links.swift");
    if name == "ListRestore" {
        // Simulate an update that removed secondary windows. Refuse a worker
        // request at the queue boundary without racing the engine thread.
        let mut source = fs::read_to_string(&links).unwrap().replace(
            "let macosHasMultiWindow: Bool = true",
            "let macosHasMultiWindow = !CommandLine.arguments.contains(\"--missing\")",
        );
        if selected.worker_engine {
            source = source
                .replace(
                    "restoreMacRecord(raw,",
                    "!CommandLine.arguments.contains(\"--full\") && restoreMacRecord(raw,",
                )
                .replace("exact_worker_export_window(raw,", "exportForTest(raw,");
        }
        links = root.join("Links.swift");
        fs::write(&links, source).unwrap();
    }
    if matches!(name, "Pickup" | "Types") {
        // Hold the pick's frame at the same boundary as a sheet resize.
        let source = fs::read_to_string(&links)
            .unwrap()
            .replace(
                "struct AppRouteSheets {",
                "final class AppRouteSheets { var applying = false",
            )
            .replace(
                "func deferTake() -> Bool { false }",
                "func deferTake() -> Bool { applying }",
            );
        links = root.join("Links.swift");
        fs::write(&links, source).unwrap();
    }
    if let Some((right, wrong)) = buttons::faces::seed(name).or_else(|| mail::seed(name)) {
        let source = fs::read_to_string(&links).unwrap();
        assert!(source.contains(right), "{name} seeds nothing");
        links = root.join("Links.swift");
        fs::write(&links, source.replace(right, wrong)).unwrap();
    }
    if matches!(name, "TextExport" | "ReaderSelection") {
        links = export::isolated_panel(&links, &root);
    }
    if name == "ListSheetReturn" {
        // Let the host mount the authored editors. Supply only the plain paste action.
        let source = fs::read_to_string(&links).unwrap();
        let area = "typealias MacAreaView = SceneTextAreaView";
        assert!(source.contains(area));
        links = root.join("Links.swift");
        fs::write(
            &links,
            source.replace(area, "typealias MacAreaView = SheetEditor"),
        )
        .unwrap();
    }
    if name == "ListProtocol" && selected.worker_engine {
        // Hold admission at the worker boundary until the test delivers the capacity wake.
        let source = fs::read_to_string(&links).unwrap();
        let held = source
            .replace(
                "final class AppProtocolOpens {",
                "final class AppProtocolOpens {\n  var full = false",
            )
            .replace(
                "exact_worker_protocol_open(session,",
                "!full && exact_worker_protocol_open(session,",
            );
        links = root.join("Links.swift");
        fs::write(&links, held).unwrap();
    }
    if name == "Panes" {
        // The checks fill the worker's queue for the split.
        let source = fs::read_to_string(&links).unwrap();
        let binding = "private let macSetSplitWidth = ";
        assert!(source.contains(binding) && selected.worker_engine);
        let held = "@MainActor var macSplitQueueFull = false
@MainActor private func macSetSplitWidth(
  _ session: UnsafeMutableRawPointer, _ route: UInt32, _ width: UInt32
) -> Int32 { macSplitQueueFull ? -2 : macSendSplitWidth(session, route, width) }
private let macSendSplitWidth = ";
        links = root.join("Links.swift");
        fs::write(&links, source.replace(binding, held)).unwrap();
    }
    if name == "ListHeaders" {
        let source = fs::read_to_string(&links).unwrap();
        let counted = source
            .replace(
                "final class MacSectionHeaders {",
                "final class MacSectionHeaders {\n  var bindings = 0",
            )
            .replace(
                "mounted.removeAll(keepingCapacity: true)",
                "bindings += 1\n    mounted.removeAll(keepingCapacity: true)",
            );
        links = root.join("Links.swift");
        fs::write(&links, counted).unwrap();
    }
    compile.args([links, work.join("Scene.swift")]);
    if selected.workspace {
        compile.arg(work.join("Workspace.swift"));
    }
    let menus = selected.dialogs || selected.menus || selected.shortcuts || selected.context_menus;
    let chrome = selected.nav_chrome
        || selected.material
        || selected.multi_window
        || selected.router
        || selected.workspace;
    let calls = config.store || app.join("app.ts").is_file();
    for (enabled, file) in [
        (
            selected.workspace || selected.field || selected.field_keys || menus || chrome,
            "WorkspaceRules",
        ),
        (calls, "Calls"),
        (envelope.is_some(), "OriginStartup"),
        (selected.scroll, "Scroll"),
        (selected.scroll, "ScrollReports"),
        (selected.scroll, "ListPlacement"),
        (selected.scroll, "ListReader"),
        (selected.scroll, "RowRecycle"),
        (menus, "Menus"),
        (menus && !selected.menu_shortcuts, "NoMenuShortcuts"),
        (selected.field, "DragDrop"),
        (selected.field, "Field"),
        (selected.recipient_fields, "Recipients"),
        (selected.workspace, "Documents"),
        (selected.router, "Router"),
        (selected.dialogs, "Dialogs"),
        (
            selected.form_controls && selected.native_hints,
            "FormControls",
        ),
        (chrome, "Chrome"),
        (
            selected.context_menus && selected.native_hints && chrome,
            "ToolbarMenu",
        ),
        (selected.archive_plan.images, "Images"),
        (selected.tier2, "GlyphText"),
        (selected.definitions, "Definitions"),
        (selected.definitions && selected.tier2, "GlyphDefinitions"),
        (selected.character_ranges, "CharacterRange"),
        (selected.vectors, "Vectors"),
        (selected.custom_fonts, "Fonts"),
        (selected.clock, "Wake"),
        (selected.transport, "TransportHost"),
        (selected.video_controls, "VideoControls"),
        (selected.video_picture, "MacVideoPicture"),
        (selected.video_reports, "MacVideoReports"),
    ] {
        if name == "ListScrollDrag" && file == "Scroll" {
            let source = fs::read_to_string(host.join("Scroll.swift")).unwrap();
            let scroll = root.join("Scroll.swift");
            fs::write(
                &scroll,
                source.replace(
                    "SceneScrollView: NSScrollView",
                    "SceneScrollView: ReplayScrollView",
                ),
            )
            .unwrap();
            compile.arg(scroll);
        } else if enabled {
            compile.arg(host.join(format!("{file}.swift")));
        }
    }
    if selected.form_controls && selected.native_hints {
        compile.arg(ws.join("apple/controls/SwitchWidth.swift"));
    }
    if selected.box_shadow && selected.native_hints {
        compile.args([host.join("BoxShadow.swift"), work.join("ShadowWire.swift")]);
    }
    if calls {
        compile.arg(ws.join("apple/native-views/AppWorker.swift"));
    }
    if selected.tier2 {
        for file in ["GlyphLayout", "GlyphInks", "GlyphCharacter"] {
            compile.arg(ws.join(format!("apple/selection/{file}.swift")));
        }
        compile.arg(work.join("ExglWire.swift"));
    }
    if selected.transport {
        compile.arg(ws.join("apple/transport/Carrier.swift"));
        compile.arg(ws.join("apple/transport/RequestProof.swift"));
    }
    if selected.worker_engine {
        compile.args(["-D", "TEST_WORKER_ENGINE"]);
        compile.arg(ws.join("apple/worker/CoreTextMeasure.swift"));
    }
    if selected.audio {
        compile.arg(ws.join("apple/video/AudioPlayer.swift"));
    }
    if selected.archive_plan.images || selected.video || selected.audio {
        compile.arg(ws.join("apple/image-pipeline/ExactAppFiles.swift"));
    }
    if selected.video_poster {
        compile.arg(ws.join("apple/video/VideoPoster.swift"));
        if selected.video_controls {
            compile.arg(ws.join("apple/video/VideoPosterControls.swift"));
        }
    }
    if selected.video_part {
        compile.arg(ws.join("apple/video/VideoPart.swift"));
    }
    if selected.video_picture {
        compile.arg(ws.join("apple/video/VideoPicture.swift"));
    }
    if selected.video_reports {
        compile.arg(ws.join("apple/video/VideoReports.swift"));
    }
    if selected.video_cuts {
        compile.arg(ws.join("apple/video/VideoCuts.swift"));
    }
    if selected.video_start {
        compile.arg(ws.join("apple/video/VideoStart.swift"));
    }
    if selected.video {
        compile
            .arg(ws.join("apple/video/VideoResolution.swift"))
            .arg(host.join("VideoView.swift"))
            .args(["-framework", "AVFoundation"]);
    }
    if selected.mac_file_open || !config.url_schemes.is_empty() {
        compile.arg(work.join("ProtocolRoutes.swift"));
    }
    if matches!(name, "Presenter" | "Size" | "Frames" | "Fit") {
        compile
            .arg(work.join("AppModules.swift"))
            .arg(ws.join("modules/apple-runtime/ExactAppModules.swift"))
            .arg(ws.join("apple/native-views/NativeProviders.swift"))
            .arg(ws.join("apple/native-views/NativeMount.swift"))
            .arg(ws.join("apple/native-views/NativeViewHost.swift"))
            .arg(app.join(format!("modules/apple/{name}.swift")));
    }
    if let Some(provider) = match name {
        "Books" => Some("-lLocalBook"),
        "ProcessIdentity" => Some("-lLocalDiagnostics"),
        "ListFileDrop" | "Paste" | "PasteDirect" => Some("-lLocalReader"),
        "Activation" => Some("-lLocalAsker"),
        "Streams" => Some("-lLocalDeck"),
        "RestartWords" => Some("-lLocalWords"),
        "Pictures" => Some("-lLocalLibrary"),
        "Pads" => Some("-lLocalGamepad"),
        "Definitions" => Some("-lExactDictionary"),
        "Pasteboard" | "Article" | "Copied" | "ListPaste" => Some("-lExactClipboard"),
        _ => None,
    } {
        compile
            .arg(work.join("AppModules.swift"))
            .arg(ws.join("apple/native-views/NativeProviders.swift"))
            .arg(ws.join("apple/native-views/NativeCalls.swift"))
            .arg("-L")
            .arg(&work)
            .args([provider, "-lExactAppModules", "-lExactModules"]);
    }
    if matches!(
        name,
        "Library" | "Forms" | "Meter" | "Goal" | "Actions" | "Reading" | "Slots" | "TrayBooks"
    ) {
        if name == "Slots" {
            compile.arg(ws.join("apple/native-views/NativeSlots.swift"));
        }
        if name == "Library" {
            compile.arg(ws.join("apple/native-views/NativeCalls.swift"));
        }
        for file in ["NativeProviders", "NativeMount", "NativeViewHost"] {
            compile.arg(ws.join(format!("apple/native-views/{file}.swift")));
        }
        compile
            .arg(work.join("AppModules.swift"))
            .arg("-L")
            .arg(&work)
            .args(match name {
                "Forms" => &["-lLocalDeckPopup", "-lLocalImportBar"][..],
                "TrayBooks" => &["-lLocalImportBar"],
                "Meter" => &["-lLocalDesktopWindow"],
                "Goal" => &["-lLocalGoalGauge"],
                "Actions" => &["-lLocalFitActions"],
                "Reading" => &["-lLocalReadingText"],
                "Slots" => &["-lLocalCard"],
                _ => &["-lLocalLibrary", "-lLocalProbe"],
            })
            .args(["-lExactAppModules", "-lExactModules"]);
    }
    if selected.archive_plan.clipboard_writer {
        mail::clipboard::link_named_board(&mut compile, &ws, &work, &root);
    } else if selected.archive_plan.clipboard_html {
        compile
            .arg("-I")
            .arg(ws.join("modules/packages/clipboard/swift/include"));
    }
    if selected.webview {
        compile.arg(ws.join("modules/packages/webview/swift/ExactWebView.swift"));
        compile.args(["-framework", "WebKit"]);
    }
    if selected.vectors || selected.template_icons {
        compile.arg(ws.join("apple/vectors/swift/VectorRecord.swift"));
    }
    if selected.vector_dashes {
        compile.arg(ws.join("apple/vectors/swift/VectorDashes.swift"));
    }
    if selected.uniform {
        compile.args([host.join("Uniform.swift"), host.join("DrawnTexts.swift")]);
        compile.args([ws.join("apple/uniform/Pages.swift"), work.join("uniform.o")]);
        if selected.archive_plan.images {
            compile.arg(host.join("DrawnImages.swift"));
        }
        if selected.paragraph_links {
            compile.arg(host.join("DrawnParagraph.swift"));
            compile.arg(ws.join("apple/selection/MeasuredLines.swift"));
        }
        compile.arg("-I").arg(ws.join("uniform/apple/include"));
        for framework in ["Metal", "MetalPerformanceShaders", "Accelerate"] {
            compile.args(["-framework", framework]);
        }
    }
    // The archive of a collection has its own directory.
    let origin = fs::read_dir(&work)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .find(|entry| entry.starts_with("rust-origin-"));
    let (core, piece) = match (&origin, selected.tier2) {
        (Some(origin), _) => (origin.as_str(), "origin"),
        (_, true) => ("rust-core-tier2", product.piece.as_str()),
        _ => ("rust-core", product.piece.as_str()),
    };
    let target = exact_macos::select::macos_target_triple();
    let library = format!("release/libexact_apple_{piece}.a");
    let status = compile
        .arg(work.join("Clock.o"))
        .arg(work.join(core).join(target).join(library))
        .arg("-o")
        .arg(&executable)
        .status()
        .unwrap();
    assert!(status.success(), "compile {name} AppKit fixture");
    home
}

fn launch_window<'a>(
    root: &Path,
    name: &str,
    args: impl IntoIterator<Item = &'a str>,
) -> std::process::Output {
    let executable = root.join(format!("{name}.app/Contents/MacOS/{name}"));
    Command::new(executable)
        .args(args)
        .current_dir(root)
        .env("HOME", root)
        .env("CFFIXED_USER_HOME", root)
        .env("TMPDIR", root)
        .output()
        .unwrap()
}

fn run_window<'a>(home: &tempfile::TempDir, name: &str, args: impl IntoIterator<Item = &'a str>) {
    let root = home.path().canonicalize().unwrap();
    let result = launch_window(&root, name, args);
    let stderr = String::from_utf8_lossy(&result.stderr);
    if name == "ListInputReceipt" {
        assert_eq!(
            stderr.matches("exact-macos refusal:").count(),
            1,
            "{stderr}"
        );
        assert!(stderr.contains("CommitRefused"), "{stderr}");
    }
    if name == "ListProtocol" && result.status.success() {
        assert!(stderr.contains("CommitRefused"), "{stderr}");
    }
    if name == "ListScreen" && result.status.success() {
        let refused = stderr.matches("this window cannot enter full screen now");
        assert_eq!(refused.count(), 4, "{stderr}");
    }
    if !result.status.success() || (name == "Fieldbook" && stderr.contains("exact-macos refusal:"))
    {
        let report = fs::read_to_string(root.join("report.json")).unwrap_or_default();
        panic!("{name} window {}: {stderr}\n{report}", result.status);
    }
}

#[path = "mail/field_input.rs"]
mod field_input;

mod export;
mod mail;

#[path = "reader/mod.rs"]
mod reader;

mod menus;

mod tabs;

#[path = "select/mod.rs"]
mod select;

#[path = "buttons/mod.rs"]
mod buttons;

#[path = "subtitle/mod.rs"]
mod subtitle;

#[test]
#[ignore = "sorts a keyed Contract table in an AppKit workspace window"]
fn seeded_workspace_table_headers() {
    let home = build_window_fixture(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/words"),
        &workspace_root().join("target/macos-words"),
        "Words",
        include_str!("words/Window.swift"),
        WindowMode::Offscreen,
    );
    run_window(&home, "Words", ["--exact-background", "--adjacent"]);
    run_window(&home, "Words", ["--exact-background", "--remove-row"]);
    run_window(&home, "Words", ["--exact-background"]);
    let report = fs::read_to_string(home.path().join("report.json")).unwrap();
    eprintln!("{report}");
    for i in 0..5 {
        let path = format!("sort-{i}.png");
        fs::copy(
            home.path().join(&path),
            workspace_root().join("target/macos-words").join(path),
        )
        .unwrap();
    }
}

mod cold_boot;
mod document;
mod files;
mod floor;
mod geometry;
mod guides;
mod images;
mod pages;
mod panes;
mod paste;
mod reorder;
mod slices;
mod wheel;

#[test]
#[ignore = "renders border patterns in a release AppKit window"]
fn border_patterns_on_appkit() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), r##"
component App:
  state phase = 0
  action advance():
    phase = phase + 1
  view:
    main(width="100%", height="100%", background-color="#ffffff"):
      column(padding=24, gap=20, align-items="flex-start"):
        row(testId="ring", width=300, height=60, border-width=2, border-style=(phase == 0 ? "dashed" : phase == 1 ? "dotted" : "solid"), border-color="#111111", border-radius=12)
        column(testId="line", width=(phase == 0 ? 300 : 380), border-bottom-width=2, border-bottom-style="dashed", border-bottom-color="#111111", height=10)
        row(testId="seed", width=300, height=60, border-width=2, border-style="solid", border-color="#111111", border-radius=12)
        text "Link" testId="link" role="link" press=advance width=300 height=60 border-width=2 border-style="dashed" border-color="#111111" border-radius=12
        text "Label" testId="label" width=300 height=60 border-width=2 border-style=(phase == 0 ? "solid" : phase == 1 ? "dashed" : "solid") border-color="#111111" border-radius=12 background-color="-exact-platform-color(macos systemYellowColor, #ffffff)"
        button(testId="next", press=advance):
          text "Next"
"##).unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-border-patterns"),
        "Borders",
        include_str!("BorderPixels.swift"),
        false,
    );
}

#[test]
fn macos_only_patterned_borders_link_the_stroke_painter() {
    let config = exact_macos::MacosAppConfig::defaults_for("Borders");
    for style in ["solid", "dashed", "dotted"] {
        let plan = contract::compile(&format!(
            r##"component App:
  view:
    row width=300 height=60 border-width=2 border-style="{style}" border-color="#111111"
"##
        ))
        .unwrap();
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        let (_, swift) = exact_macos::build::emit_links(&selected);
        assert_eq!(
            swift.contains(include_str!("../../../apple/border/BorderPatterns.swift")),
            style != "solid"
        );
    }
}

#[test]
#[ignore = "presses popover buttons in an offscreen AppKit window"]
fn popover_buttons() {
    let app = tempfile::tempdir().unwrap();
    let source = include_str!("../../linux/tests/popover-buttons/app.contract");
    let cases = include_str!("../../linux/tests/popover-buttons/cases.tsv");
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Buttons","id":"org.example.buttons"},"host":{"macos":{"workerEngine":false}}}"#,
    ).unwrap();
    for kind in ["auto", "manual"] {
        std::fs::write(
            app.path().join("app.contract"),
            source.replace("\"auto\"", &format!("\"{kind}\"")),
        )
        .unwrap();
        exercise_window(
            app.path(),
            &workspace_root().join("target/macos-buttons"),
            "Buttons",
            &include_str!("menus/PopoverButtons.swift")
                .replace("CASES", &serde_json::to_string(cases).unwrap())
                .replace("IS_AUTO", if kind == "auto" { "true" } else { "false" }),
            false,
        );
    }
}

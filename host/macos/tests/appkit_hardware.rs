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
    let _ = fs::remove_file(probe_path);
    let mut cmd = Command::new(exec);
    cmd.args([
        "--exact-background",
        "--exact-probe",
        probe_path.to_str().unwrap(),
        "--exact-exit-after-probe",
    ]);
    if let Some(s) = script {
        cmd.args(["--exact-script", s]);
    }
    let status = run_probe_command(exec, &mut cmd);
    assert!(status.success(), "{} exited with {status}", exec.display());
    let text = fs::read_to_string(probe_path)
        .unwrap_or_else(|e| panic!("read probe {}: {e}", probe_path.display()));
    serde_json::from_str(&text).unwrap()
}

fn run_probe_command(exec: &Path, cmd: &mut Command) -> std::process::ExitStatus {
    let child = cmd
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {}: {e}", exec.display()));
    wait_for_probe(exec, child)
}

fn wait_for_probe(exec: &Path, mut child: std::process::Child) -> std::process::ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(20);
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

fn run_swift(parts: &[&str]) {
    let program = parts.join("\n");
    let status = Command::new("swift")
        .args(["-e", &program])
        .status()
        .unwrap();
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
        include_str!("../swift/ReplaceText.swift"),
        include_str!("../swift/PlainReplacement.swift"),
        include_str!("FieldSelectionStub.swift"),
        include_str!("../swift/Composition.swift")
            .split("extension SessionView")
            .next()
            .unwrap(),
        include_str!("Replacement.swift"),
        include_str!("../swift/MarkdownImages.swift"),
        include_str!("ImageReplacement.swift"),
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
    let leaked = source.replace(", window.contentView === view", "");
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
    check_viewport(&[
        include_str!("../swift/WindowInsets.swift"),
        include_str!("../swift/SystemScheme.swift"),
        include_str!("SystemScheme.swift"),
    ]);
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
    run_window(&home, name, (!visible).then_some("--exact-background"));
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
    let (plan, _) = exact_macos::build::compile_app_plan(app).unwrap();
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
    if name == "ListVideo" {
        // Offscreen windows can mount the first row before exerciseWindow runs.
        let data = root
            .join("Library/Application Support")
            .join(bundle_id)
            .join("data");
        fs::create_dir_all(&data).unwrap();
        fs::copy(app.join("assets/clip.mp4"), data.join("saved.mp4")).unwrap();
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
    let fixture = if name == "ListWindows" {
        fixture.replace("NSApplication.shared", "PageApplication.shared")
    } else {
        fixture
    };
    let entry = root.join("App.swift");
    fs::write(&entry, format!("{fixture}\n{exercise}")).unwrap();
    let mut compile = Command::new("xcrun");
    compile.args(["--sdk", "macosx", "swiftc"]);
    if selected.captured.is_some_and(|c| c.shown) {
        compile.args(["-D", "CAPTURED_SHOWN"]);
    }
    compile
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
    if name == "TextExport" {
        links = export::isolated_panel(&links, &root);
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
        (selected.archive_plan.images, "Images"),
        (selected.tier2, "GlyphText"),
        (selected.character_ranges, "CharacterRange"),
        (selected.vectors, "Vectors"),
        (selected.custom_fonts, "Fonts"),
        (selected.clock, "Wake"),
        (selected.transport, "TransportHost"),
        (selected.video_controls, "VideoControls"),
    ] {
        if enabled {
            compile.arg(host.join(format!("{file}.swift")));
        }
    }
    if selected.box_shadow && selected.native_hints {
        compile.args([host.join("BoxShadow.swift"), work.join("ShadowWire.swift")]);
    }
    if calls {
        compile.arg(ws.join("apple/native-views/AppWorker.swift"));
    }
    if selected.tier2 {
        compile.arg(ws.join("apple/selection/GlyphLayout.swift"));
        compile.arg(work.join("ExglWire.swift"));
    }
    if selected.transport {
        compile.arg(ws.join("apple/transport/Carrier.swift"));
    }
    if selected.worker_engine {
        compile.args(["-D", "TEST_WORKER_ENGINE"]);
        compile.arg(ws.join("apple/worker/CoreTextMeasure.swift"));
    }
    if selected.archive_plan.images || selected.video {
        compile.arg(ws.join("apple/image-pipeline/ExactAppFiles.swift"));
    }
    if selected.video {
        compile
            .arg(host.join("VideoView.swift"))
            .args(["-framework", "AVFoundation"]);
    }
    if !config.url_schemes.is_empty() {
        compile.arg(work.join("ProtocolRoutes.swift"));
    }
    if name == "Presenter" {
        compile
            .arg(work.join("AppModules.swift"))
            .arg(ws.join("modules/apple-runtime/ExactAppModules.swift"))
            .arg(ws.join("apple/native-views/NativeProviders.swift"))
            .arg(ws.join("apple/native-views/NativeMount.swift"))
            .arg(ws.join("apple/native-views/NativeViewHost.swift"))
            .arg(app.join("modules/apple/Presenter.swift"));
    }
    if name == "ProcessIdentity" {
        compile
            .arg(work.join("AppModules.swift"))
            .arg(ws.join("apple/native-views/NativeProviders.swift"))
            .arg(ws.join("apple/native-views/NativeCalls.swift"))
            .arg("-L")
            .arg(&work)
            .args(["-lLocalDiagnostics", "-lExactAppModules", "-lExactModules"]);
    }
    if name == "Library" {
        for file in [
            "NativeCalls",
            "NativeProviders",
            "NativeMount",
            "NativeViewHost",
        ] {
            compile.arg(ws.join(format!("apple/native-views/{file}.swift")));
        }
        compile
            .arg(work.join("AppModules.swift"))
            .arg("-L")
            .arg(&work)
            .args(["-lLocalLibrary", "-lLocalProbe"])
            .args(["-lExactAppModules", "-lExactModules"]);
    }
    if selected.archive_plan.clipboard_writer {
        mail::clipboard::link_named_board(&mut compile, &ws, &work, &root);
    }
    if selected.webview {
        compile.arg(ws.join("modules/packages/webview/swift/ExactWebView.swift"));
        compile.args(["-framework", "WebKit"]);
    }
    if selected.vectors || selected.template_icons {
        compile.arg(ws.join("apple/vectors/swift/VectorRecord.swift"));
    }
    let core = if selected.tier2 {
        "rust-core-tier2"
    } else {
        "rust-core"
    };
    let target = exact_macos::select::macos_target_triple();
    let library = format!("release/libexact_apple_{}.a", product.piece);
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

fn run_window<'a>(home: &tempfile::TempDir, name: &str, args: impl IntoIterator<Item = &'a str>) {
    let root = home.path().canonicalize().unwrap();
    let executable = root.join(format!("{name}.app/Contents/MacOS/{name}"));
    let result = Command::new(executable)
        .args(args)
        .current_dir(&root)
        .env("HOME", &root)
        .env("CFFIXED_USER_HOME", &root)
        .env("TMPDIR", &root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    if name == "ListProtocol" && result.status.success() {
        assert!(stderr.contains("CommitRefused"), "{stderr}");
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
    let home = exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/words"),
        &workspace_root().join("target/macos-words"),
        "Words",
        include_str!("words/Window.swift"),
        false,
    );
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
mod floor;
mod geometry;
mod images;
mod pages;
mod paste;
mod reorder;
mod slices;
mod wheel;

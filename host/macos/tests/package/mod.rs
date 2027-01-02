use super::*;

mod modules;
use modules::check_app_modules;

mod login_item;
mod probe;
mod reminders;

pub(super) enum WindowMode {
    Offscreen,
    Visible,
    Live,
}

pub(super) fn window_plist(
    shipped: &Path,
    contents: &Path,
    root: &Path,
    name: &str,
    mode: WindowMode,
) -> String {
    let plist = contents.join("Info.plist");
    fs::copy(shipped.join("Info.plist"), &plist).unwrap();
    let stamp = |args: [&str; 4]| {
        assert!(Command::new("/usr/bin/plutil")
            .args(args)
            .arg(&plist)
            .status()
            .unwrap()
            .success());
    };
    let suite = format!(
        "test.{name}.{}",
        root.file_name().unwrap().to_string_lossy().replace('.', "")
    );
    stamp(["-replace", "CFBundleIdentifier", "-string", &suite]);
    // Text input can wait for the login session even with a deferred window.
    // Live bundles can be staged and launched again in the foreground.
    if matches!(mode, WindowMode::Offscreen) {
        stamp(["-insert", "LSBackgroundOnly", "-bool", "YES"]);
    }
    suite
}

#[test]
fn only_offscreen_fixtures_are_background_only() {
    let root = tempfile::tempdir().unwrap();
    let shipped = root.path();
    let config = exact_macos::MacosAppConfig::defaults_for("Sample");
    let info = exact_macos::plist::render_info_plist(&config).unwrap();
    fs::write(shipped.join("Info.plist"), &info).unwrap();
    let contents = shipped.join("fixture");
    fs::create_dir(&contents).unwrap();
    for mode in [WindowMode::Offscreen, WindowMode::Visible, WindowMode::Live] {
        let background = matches!(mode, WindowMode::Offscreen);
        window_plist(shipped, &contents, root.path(), "Sample", mode);
        let fixture = fs::read_to_string(contents.join("Info.plist")).unwrap();
        assert_eq!(fixture.contains("LSBackgroundOnly"), background);
        assert_eq!(
            fs::read_to_string(shipped.join("Info.plist")).unwrap(),
            info
        );
    }
}

#[test]
fn seeded_bundle_damage_preserves_the_previous_release() {
    check_damaged_bundle(false);
}

#[test]
#[ignore = "mounts a UDZO image and verifies the app before and after copying it"]
fn seeded_bundle_damage_preserves_a_verified_image() {
    check_damaged_bundle(true);
}

fn check_image_install(dmg: &Path) {
    let dir = tempfile::tempdir().unwrap();
    let volume = dir.path().join("volume");
    let app = volume.join("Sample.app");
    let copy = dir.path().join("Sample.app");
    let verify = |path: &Path| {
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(path)
            .status()
    };
    fs::create_dir(&volume).unwrap();
    assert!(Command::new("/usr/bin/hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(&volume)
        .arg(dmg)
        .status()
        .unwrap()
        .success());
    // Detach before asserting so a broken signature cannot leave a mounted volume.
    let link = fs::read_link(volume.join("Applications"));
    let mounted = verify(&app);
    let copied = Command::new("/usr/bin/ditto").arg(&app).arg(&copy).status();
    assert!(Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&volume)
        .status()
        .unwrap()
        .success());
    assert_eq!(link.unwrap(), Path::new("/Applications"));
    assert!(copied.unwrap().success());
    let installed = verify(&copy).unwrap();
    assert!(mounted.unwrap().success() && installed.success());
}

fn check_damaged_bundle(build_image: bool) {
    use exact_macos::{package::package_dmg, MacosProduct};
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Sample.app");
    let executable = bundle.join("Contents/MacOS/Sample");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::copy("/usr/bin/true", &executable).unwrap();
    let helpers = bundle.join("Contents/Helpers");
    fs::create_dir(&helpers).unwrap();
    fs::copy("/usr/bin/true", helpers.join("tool")).unwrap();
    let plist = bundle.join("Contents/Info.plist");
    fs::write(
        &plist,
        r#"<plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>test.sample</string>
        <key>CFBundleExecutable</key><string>Sample</string>
        <key>CFBundlePackageType</key><string>APPL</string></dict></plist>"#,
    )
    .unwrap();
    assert!(Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&bundle)
        .status()
        .unwrap()
        .success());
    let product = MacosProduct {
        bundle,
        executable,
        identifier: "test.sample".into(),
        signed: true,
        hardened_runtime: false,
        entitlements_path: None,
        catalogue: String::new(),
        piece: String::new(),
        no_std: false,
        dsym_archive: None,
        compiler_work: dir.path().join("work"),
        executable_bytes: 0,
        bundle_bytes: 0,
        plan_digest: String::new(),
    };
    let dmg = dir.path().join("Sample.dmg");
    let external = MacosProduct {
        signed: false,
        entitlements_path: Some(dir.path().join("Sample.entitlements.plist")),
        ..product.clone()
    };
    let why = package_dmg(&external, &plist, Some("Example")).unwrap_err();
    assert!(
        why.contains("Developer ID") && why.contains("--unsigned"),
        "{why}"
    );
    if build_image {
        let package = package_dmg(&product, dir.path(), None).unwrap();
        assert_eq!(package.dmg, dmg);
        assert_eq!(fs::metadata(&dmg).unwrap().len(), package.dmg_bytes);
        check_image_install(&dmg);
    } else {
        fs::write(&dmg, b"previous release").unwrap();
    }
    let image = fs::read(&dmg).unwrap();
    assert!(!image.is_empty());
    let why = package_dmg(&product, dir.path(), Some("Example")).unwrap_err();
    assert!(why.contains("sign the app and helper together"), "{why}");
    fs::write(plist, b"invalid").unwrap();
    let failure = package_dmg(&product, dir.path(), None).unwrap_err();
    assert!(failure.contains("verify signature"), "{failure}");
    assert_eq!(fs::read(&dmg).unwrap(), image);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
#[ignore = "builds and signs a native macOS Origin app"]
fn dev_host_keeps_build_products_outside_disposable_generations() {
    let app = workspace_root().join("apps/notes/fixtures/local");
    let cache = tempfile::tempdir().unwrap();
    let dir = cache.path();
    let build =
        |n| exact_macos::build::build_or_stamp_dev_host_generation(&app, dir, Some(n)).unwrap();
    let first = build(1);
    assert!(dir.join("work").is_dir());
    let next = build(2);
    assert_ne!(first.bundle, next.bundle);
    assert!(first.executable.is_file() && next.executable.is_file());
    assert!(!dir.join("app-gen-2/work").exists());
}

#[test]
#[ignore = "builds and runs the AppKit module fixture"]
fn native_panel_sessions() {
    check_app_modules(&workspace_root().join("target/macos-native-panel"));
}

fn check_refusals(
    run: impl FnOnce(&str) -> serde_json::Value,
    steps: &[&str],
) -> serde_json::Value {
    let probe = run(&steps.join(";"));
    let script = &probe["script"];
    assert_eq!(script["missed"], serde_json::json!(steps), "{probe}");
    assert_eq!(script["steps"], 0, "{probe}");
    let reasons = script["reasons"].as_array().unwrap();
    let explained: Vec<_> = reasons.iter().map(|row| &row["step"]).collect();
    assert_eq!(explained, steps.iter().collect::<Vec<_>>(), "{probe}");
    for metric in ["median_ms", "p95_ms", "max_ms"] {
        assert_eq!(script[metric].as_f64(), Some(0.0), "{probe}");
    }
    probe
}

pub(super) fn check_focus(probe: &serde_json::Value, focused: &str, steps: u64, missed: &[&str]) {
    assert_eq!(
        probe["script"]["missed"],
        serde_json::json!(missed),
        "{probe}"
    );
    assert_eq!(probe["script"]["steps"], steps, "{probe}");
    assert_eq!(probe["focused_test_id"], focused, "{probe}");
}

/// A hidden development app and its control socket. The app ends with it.
pub(super) struct Control {
    child: Option<std::process::Child>,
    executable: std::path::PathBuf,
    dir: tempfile::TempDir,
}

impl Control {
    pub(super) fn start(executable: &Path, args: &[&str]) -> Self {
        let control = Self::launch(executable, args, "--exact-control-socket");
        let ping = control.send(r#"{"op":"ping"}"#);
        assert_eq!(
            (&ping["ok"], &ping["host"]),
            (&true.into(), &"macos".into())
        );
        control
    }

    pub(super) fn launch(executable: &Path, args: &[&str], socket: &str) -> Self {
        Self::spawn(executable, &["--exact-background", socket], args)
    }

    pub(super) fn visible(executable: &Path) -> Self {
        Self::spawn(
            executable,
            &["--exact-control-socket"],
            &["--exact-appearance", "light"],
        )
    }

    fn spawn(executable: &Path, flags: &[&str], args: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let child = Command::new(executable)
            .args(flags)
            .arg(dir.path().join("control"))
            .args(args)
            .spawn()
            .unwrap();
        Self {
            child: Some(child),
            executable: executable.to_owned(),
            dir,
        }
    }

    pub(super) fn send(&self, request: &str) -> serde_json::Value {
        self.call(request)
            .unwrap_or_else(|e| panic!("control request {request} failed with {e}"))
    }

    fn call(&self, request: &str) -> std::io::Result<serde_json::Value> {
        use std::io::ErrorKind::{ConnectionRefused, NotFound};
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixStream;

        // The first run of a new build is slow on a busy Mac.
        let limit = Duration::from_secs(60);
        let deadline = Instant::now() + limit;
        let mut stream = loop {
            match UnixStream::connect(self.dir.path().join("control")) {
                Ok(stream) => break stream,
                Err(e)
                    if matches!(e.kind(), NotFound | ConnectionRefused)
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(e),
            }
        };
        stream.set_read_timeout(Some(limit))?;
        writeln!(stream, "{request}")?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    }

    pub(super) fn close(mut self) {
        assert_eq!(self.send(r#"{"op":"close"}"#)["ok"], true);
        let child = self.child.take().unwrap();
        assert!(wait_for_probe(&self.executable, child).success());
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub(super) fn control_replies<const N: usize>(
    executable: &Path,
    requests: [&str; N],
) -> [serde_json::Value; N] {
    let control = Control::start(executable, &[]);
    let replies = requests.map(|request| control.send(request));
    control.close();
    replies
}

pub(super) fn check_worker_bursts(executable: &Path, out_root: &Path) {
    // Steps match the presses the engine ran, past the size of the worker's queue.
    // A button can disable itself on the last repeat or before it.
    let bursts = run_with_probe_and_script(
        executable,
        &out_root.join("list-bursts.json"),
        Some(concat!(
            "press:next;bench-press:tens:9;bench-press:next:64;",
            "bench-press:tens:40;bench-press:absent:40;",
            "bench-press:next:5000;bench-press:detail:3"
        )),
    );
    let missed = serde_json::json!([
        "bench-press:tens:40",
        "bench-press:absent:40",
        "bench-press:detail:3"
    ]);
    assert_eq!(bursts["script"]["missed"], missed, "{bursts}");
    assert_eq!(bursts["script"]["steps"], 5081, "{bursts}");
    assert!(probe_texts(&bursts).contains(&"Cursor 5081"), "{bursts}");
}

pub(super) fn check_image_results(app: &Path, out: &Path) {
    let fixture = r#"component App:
  state fallback = false
  state photos = 0
  state symbols = 0
  state failures = 0
  state reason = ""
  action photoLoaded:
    photos = photos + 1
  action symbolLoaded:
    symbols = symbols + 1
  action failed(message: string):
    failures = failures + 1
    reason = message
    fallback = true
  view:
    column:
      image (fallback ? "assets/sample.png" : "assets/missing.png") alt="" width=80 height=40 load=photoLoaded error=failed
      image "symbol:sf/star.fill" alt="" width=40 height=40 load=symbolLoaded
      text `${reason} ${failures}, photo ${photos}, symbol ${symbols}`
"#;
    fs::write(app.join("app.contract"), fixture).unwrap();
    let product = build_app(app, &release_in(out.join("image-results-build"))).unwrap();
    let report = out.join("image-results.json");
    let mut cmd = Command::new(&product.executable);
    cmd.args(["--exact-background", "--exact-probe"])
        .arg(&report)
        .arg("--exact-snapshot-png")
        .arg(out.join("image-results.png"))
        .arg("--exact-exit-after-probe");
    assert!(run_probe_command(&product.executable, &mut cmd).success());
    let probe = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    let texts = probe_texts(&probe);
    assert!(texts.contains(&"error 1, photo 1, symbol 1"), "{texts:?}");
}

#[test]
#[ignore = "builds and launches fresh and reused AppKit hosts"]
fn fresh_and_reused_hosts_render_the_same_plan() {
    use exact_macos::build::build_or_stamp_dev_host;
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path();
    let apps = workspace_root().join("apps");
    let render = |phase: &str| {
        let app = build_or_stamp_dev_host(&apps.join("apple-vectors"), cache).unwrap();
        let decision: serde_json::Value =
            serde_json::from_slice(&fs::read(cache.join("host-decision.json")).unwrap()).unwrap();
        assert_eq!(decision["action"], phase, "{decision}");
        let probe = run_with_probe(&app.executable, &cache.join(format!("{phase}.json")));
        assert!(probe["view_count"].as_u64().unwrap() >= 10);
        (
            app.plan_digest,
            probe["view_count"].clone(),
            probe["texts"].clone(),
        )
    };
    let fresh = render("rebuilt");
    let hello = build_or_stamp_dev_host(&apps.join("hello"), cache).unwrap();
    let plan = hello.bundle.join("Contents/Resources/plan.bin");
    let original = fs::read(&plan).unwrap();
    let record = cache.join("host-decision.json");
    fs::remove_file(&record).unwrap();
    fs::create_dir(&record).unwrap();
    assert!(build_or_stamp_dev_host(&apps.join("apple-vectors"), cache).is_err());
    assert_eq!(
        fs::read(plan).unwrap(),
        original,
        "failed publication replaced Hello"
    );
    fs::remove_dir(record).unwrap();
    assert_eq!(render("reused"), fresh);
}

#[test]
#[ignore = "builds the module guide example and launches two AppKit processes"]
fn process_identity_survives_refresh_windows_and_runtime_replacement() {
    let name = "ProcessIdentity";
    let home = build_window_fixture(
        &workspace_root().join("apps/process-identity"),
        &workspace_root().join("target/macos-process-identity"),
        name,
        include_str!("ProcessIdentity.swift"),
        WindowMode::Offscreen,
    );
    let launch = || {
        run_window(&home, name, ["--exact-background"]);
        let report = fs::read(home.path().join("identity.json")).unwrap();
        serde_json::from_slice::<[String; 4]>(&report).unwrap()
    };
    let stable = |values: &[String; 4]| {
        !values[0].is_empty() && values.iter().all(|value| value == &values[0])
    };
    let valid = |a: &[String; 4], b: &[String; 4]| stable(a) && stable(b) && a[0] != b[0];
    let mut first = launch();
    let next = launch();
    assert!(
        valid(&first, &next),
        "initial, refresh, second window, replacement: {first:?}, relaunched: {next:?}"
    );

    // Reject a value persisted across launches and one scoped to the second window.
    assert!(!valid(&first, &first));
    first[2] = next[2].clone();
    assert!(!valid(&first, &next));
}

#[test]
#[ignore = "builds and launches a localized development app"]
fn development_window_uses_the_device_language_and_hour_cycle() {
    localized_window("", "")
}

#[test]
#[ignore = "builds and launches a localized collection app"]
fn collection_window_uses_the_device_language_and_hour_cycle() {
    localized_window(
        r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
"#,
        r#"      list virtualized=true height=240 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.id
"#,
    )
}

#[test]
#[ignore = "builds and launches a routed app, in development and as a release"]
fn going_back_runs_the_action_of_the_pages_back_control() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    let source = r#"routes nav:
  list "/":
    note "/note"
component App:
  state closed = false
  action open:
    nav = push(nav, "/note")
  action back:
    closed = true
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          text e.name
          text `Closed ${closed}`
          button "Open" press=open testId=`open-${e.name}`
          if e.name == "note":
            button "Back" id="back" press=back
"#;
    fs::write(app.join("app.contract"), source).unwrap();
    let host =
        exact_macos::build::build_or_stamp_dev_host(&app, &dir.path().join("cache")).unwrap();
    let release = build_app(&app, &release_in(dir.path().join("out"))).unwrap();
    for executable in [&host.executable, &release.executable] {
        let run = |script: &str| {
            run_with_probe_and_script(executable, &dir.path().join("probe.json"), Some(script))
        };
        let opened = "press:open-list;wait-for:open-note:5000";
        assert!(probe_texts(&run(opened)).contains(&"note"));
        let back = run(&format!("{opened};back;wait:300"));
        assert_eq!(back["script"]["missed"], serde_json::json!([]), "{back}");
        assert!(!probe_texts(&back).contains(&"note"), "{back}");
        assert!(probe_texts(&back).contains(&"Closed true"), "{back}");
    }
}

/// The windows of a signed-in app call entries that only its own archive carries.
#[test]
#[ignore = "builds a release of an account app"]
fn an_account_app_with_a_second_window_links() {
    let dir = tempfile::tempdir().unwrap();
    let notes = workspace_root().join("apps/notes/release");
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::copy(notes.join("app.json"), app.join("app.json")).unwrap();
    let mut source = fs::read_to_string(notes.join("app.contract")).unwrap();
    for (at, more) in [
        (
            "  action signOut:\n",
            "  action other:\n    openWindow(path(\"note\", \"other\"))\n",
        ),
        (
            "        button \"Sign out\"",
            "        button \"Other\" press=other testId=\"other\"\n",
        ),
    ] {
        assert_eq!(source.matches(at).count(), 1);
        source = source.replace(at, &format!("{more}{at}"));
    }
    fs::write(app.join("app.contract"), source).unwrap();
    build_app(&app, &release_in(dir.path().join("out"))).unwrap();
}

#[test]
#[ignore = "builds and launches a collection app"]
fn a_collection_app_keeps_its_saved_state() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::copy(
        workspace_root().join("apps/notes/fixtures/local/app.json"),
        app.join("app.json"),
    )
    .unwrap();
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  state n = 0 persist
  action more:
    n = n + 1
  view:
    column:
      text `Count ${n}`
      button "More" press=more testId="more"
      list virtualized=true height=240 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.id
"#;
    fs::write(app.join("app.contract"), source).unwrap();
    let host =
        exact_macos::build::build_or_stamp_dev_host(&app, &dir.path().join("cache")).unwrap();
    for (settings, script, count) in [
        ("A", "press:more", "Count 1"),
        ("A", "", "Count 1"),
        ("B", "", "Count 0"),
        ("A", "press:more", "Count 2"),
    ] {
        let report = dir.path().join("probe.json");
        let mut cmd = Command::new(&host.executable);
        cmd.args(["--exact-background", "--exact-exit-after-probe"])
            .args(["--exact-script", script, "--exact-probe"])
            .arg(&report)
            .arg("--exact-origin-dir")
            .arg(dir.path().join("data"))
            .arg("--exact-settings-dir")
            .arg(dir.path().join(settings));
        assert!(run_probe_command(&host.executable, &mut cmd).success());
        let probe = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        let texts = probe_texts(&probe);
        assert_eq!(texts[0], count, "{settings} {script}: {texts:?}");
    }
}

#[test]
#[ignore = "builds and launches a collection app"]
fn a_scroller_answers_in_a_collection_app() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::copy(
        workspace_root().join("apps/notes/fixtures/local/app.json"),
        app.join("app.json"),
    )
    .unwrap();
    // The guide's example with forty rows and with one. The bars of the third scroller take 30
    // points at each end.
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  state long = "none"
  state short = "none"
  state barred = "none"
  state page = true
  state offset = 0
  action report(x: number, y: number):
    offset = y
  action detach:
    page = false
  action down:
    scrollBy(0, 120)
  action look:
    long = (match scrollMetrics("feed") { case some(m) => `${m.scrollTop} ${m.clientHeight} ${m.scrollTop + m.clientHeight < m.scrollHeight}`, case none => "none" })
    short = (match scrollMetrics("one") { case some(m) => `${m.clientHeight} ${m.scrollTop + m.clientHeight < m.scrollHeight}`, case none => "none" })
    barred = (match scrollMetrics("bars") { case some(m) => `${m.clientHeight} ${m.scrollTop + m.clientHeight < m.scrollHeight}`, case none => "none" })
  action sized(width: number, height: number):
    look()
  view:
    column:
      text long
      text short
      text barred
      text `Offset ${offset}` testId=`offset-${offset}`
      button "Detach" press=detach testId="detach"
      button "Down" press=down testId="down"
      button "Look" press=look testId="look"
      scroll document=page scroll=report id="feed" testId="feed" height=300 resize=sized scrollend=look:
        for i in range(40) key=i:
          text `Row ${i}`
      scroll id="one" height=300 resize=sized:
        text "Row"
      scroll id="bars" height=300 -exact-scroll-content-inset="30px 0px":
        column height=400
      list virtualized=true height=100 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.id
"#;
    fs::write(app.join("app.contract"), source).unwrap();
    let host =
        exact_macos::build::build_or_stamp_dev_host(&app, &dir.path().join("cache")).unwrap();
    let log = dir.path().join("stderr");
    let read = |script: &str| -> Vec<String> {
        let report = dir.path().join("probe.json");
        let mut cmd = Command::new(&host.executable);
        cmd.stderr(fs::File::create(&log).unwrap());
        cmd.args(["--exact-background", "--exact-exit-after-probe"])
            .args(["--exact-script", script, "--exact-probe"])
            .arg(&report)
            .arg("--exact-origin-dir")
            .arg(dir.path().join("data"))
            .arg("--exact-settings-dir")
            .arg(dir.path().join("settings"));
        assert!(run_probe_command(&host.executable, &mut cmd).success());
        let probe: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        if !script.is_empty() {
            assert_eq!(probe["script"]["missed"], serde_json::json!([]), "{probe}");
        }
        let texts = probe_texts(&probe);
        texts.iter().take(3).map(|text| text.to_string()).collect()
    };
    assert_eq!(
        read("")[..2],
        ["0 300 true", "300 false"],
        "the first layout"
    );
    assert_eq!(read("press:look"), ["0 300 true", "300 false", "240 true"]);
    assert_eq!(
        read("press:down;wait-for:offset-120:8000;press:look")[0],
        "120 300 true"
    );
    assert_eq!(read("press:detach;press:down;press:look")[0], "0 300 true");
    assert_eq!(
        fs::read_to_string(log.as_path())
            .unwrap()
            .matches(exact_core_engine::NO_DOCUMENT_SCROLLER)
            .count(),
        1
    );
    let end = read("scroll:feed:100000;scroll-settle:feed");
    assert!(end[0].ends_with(" 300 false"), "at the end {end:?}");
}

fn localized_window(declarations: &str, list: &str) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let strings = app.join("strings");
    fs::create_dir_all(&strings).unwrap();
    fs::write(strings.join("en.json"), r#"{"label":"Title"}"#).unwrap();
    fs::write(strings.join("de.json"), r#"{"label":"Titel"}"#).unwrap();
    fs::copy(
        workspace_root().join("apps/notes/fixtures/local/app.json"),
        app.join("app.json"),
    )
    .unwrap();
    let source = r#"component App:
  state initial = t("label")
  action english:
    setLocale("en")
  action restore:
    setLocale("")
  view:
    column:
      text initial
      text t("label")
      text formatTime(46800000, 0, "short")
      button "English" press=english testId="english"
      button "System" press=restore testId="restore"
"#;
    fs::write(
        app.join("app.contract"),
        format!("{declarations}{source}{list}"),
    )
    .unwrap();
    let host =
        exact_macos::build::build_or_stamp_dev_host(&app, &dir.path().join("cache")).unwrap();
    for (script, initial, label) in [
        ("press:english;press:restore", "Titel", "Titel"),
        ("press:english", "Titel", "Title"),
        ("press:restore", "Title", "Titel"),
    ] {
        let report = dir.path().join("probe.json");
        let mut cmd = Command::new(&host.executable);
        cmd.args([
            "-AppleLanguages",
            "(ja, de-AT)",
            "-AppleLocale",
            "en_US@hours=h23",
            "--exact-background",
            "--exact-script",
            script,
            "--exact-exit-after-probe",
            "--exact-probe",
        ])
        .arg(&report)
        .arg("--exact-origin-dir")
        .arg(dir.path().join("data"))
        .arg("--exact-settings-dir")
        .arg(dir.path().join("settings"));
        assert!(run_probe_command(&host.executable, &mut cmd).success());
        let probe = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        let texts = probe_texts(&probe);
        assert!(texts.starts_with(&[initial, label, "13:00"]), "{texts:?}");
    }
}

mod helpers;

#[test]
#[ignore = "links the Rust query product with each Apple session archive"]
fn live_rust_queries_link_each_archive() {
    use exact_apple_tool::build::{build_target_core_archive, queries, CoreArchivePlan};
    let app = tempfile::tempdir().unwrap();
    let dir = app.path().canonicalize().unwrap();
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let sdk = workspace_root();
    write(
        "logic/Cargo.toml",
        &format!(
            r#"[package]
name = "reader-logic"
version = "0.1.0"
[lib]
crate-type = ["cdylib"]
[dependencies]
reader-data = {{ path = "../data" }}
exact-logic-abi = {{ path = {:?} }}
"#,
            sdk.join("logic/abi")
        ),
    );
    write(
        "logic/src/lib.rs",
        "exact_logic_abi::export!(reader_data::Reader, Default::default());",
    );
    write(
        "data/Cargo.toml",
        &format!(
            r#"[package]
name = "reader-data"
version = "0.1.0"
edition = "2021"
[dependencies]
exact-data-seam = {{ path = {:?} }}
"#,
            sdk.join("data/seam")
        ),
    );
    write(
        "data/src/lib.rs",
        r#"use exact_data_seam::{DataSource, DataError, Value};
#[derive(Default)]
pub struct Reader(u32);
impl DataSource for Reader {
    fn query(&mut self, name: &str, args: &[Value]) -> Result<Value, DataError> {
        self.0 += 1;
        let page = args[0].as_number().unwrap();
        Ok(Value::str(&format!("{name} {page} call {}", self.0)))
    }
}
"#,
    );
    let source = queries::select(&dir, "reader-logic", false).unwrap();
    // App calls currently select the clock even without an authored timer. Exercise
    // the HTTP and shown-input archives independently of that selection.
    let mut archive = CoreArchivePlan {
        target: "aarch64-apple-darwin".into(),
        development: true,
        quick: true,
        appkit_host: true,
        catalogue: "rust-native".into(),
        queries: Some(Box::new(source)),
        ..Default::default()
    };
    for piece in ["transport", "shown", "inputs", "session"] {
        archive.piece = piece.into();
        let product = build_target_core_archive(&dir.join("work"), &archive, None).unwrap();
        assert!(product.is_file(), "{piece}");
    }
}

fn query_app(dir: &Path, origin: &str) {
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "app.json",
        r#"{"app":{"id":"org.example.queries","name":"Queries"}}"#,
    );
    write(
        "app.contract",
        &r#"api desk:
  url "ORIGIN"
  source label() -> string:
    get "/label"
component App:
  state page = 1
  action next:
    page = page + 1
  resource title = article(page) as shape string
  resource label = desk.label() as shape string
  view:
    column:
      text title
      if label != "":
        text label testId="remote"
      button "Next" press=next testId="next"
"#
        .replace("ORIGIN", origin),
    );
    write(
        "app.rs",
        r#"use std::cell::Cell;

exact_app::export!(Reader: article);

#[derive(Default)]
struct Reader(Cell<u32>);

impl Reader {
    async fn article(&self, page: f64) -> Result<String, exact_app::Error> {
        let calls = self.0.get() + 1;
        self.0.set(calls);
        Ok(format!("article {page} call {calls}"))
    }
}
"#,
    );
}

#[test]
#[ignore = "builds app.rs and presses a button in AppKit"]
fn live_rust_queries_keep_one_source_per_window() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    query_app(dir, &format!("http://{}", listener.local_addr().unwrap()));
    let product = build_app(dir, &MacosBuildOptions::default()).unwrap();
    let server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        for stream in listener.incoming().take(2) {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
            assert!(lines.next().unwrap().starts_with("GET /label "));
            assert!(lines.any(|line| line.is_empty()));
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n\"Library\"").unwrap();
        }
    });
    let report = dir.join("probe.json");
    for (script, expected) in [
        ("wait-for:remote:5000", "article 1 call 1"),
        ("wait-for:remote:5000;press:next", "article 2 call 2"),
    ] {
        let probe = run_with_probe_and_script(&product.executable, &report, Some(script));
        let texts = probe_texts(&probe);
        assert!(
            texts.contains(&"Library") && texts.contains(&expected),
            "{probe}"
        );
    }
    server.join().unwrap();
}

#[test]
#[ignore = "holds the first read in an AppKit window and reopens its store in another process"]
fn first_collection_write_survives_restart() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.exact.firstwriteprobe","name":"Notebook"},
            "host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
routes nav:
  home "/"
  add "/add"
component Notebook:
  state pressed = false
  task launch when top(nav).name == "add":
    after(1, save)
  action save:
    pressed = true
    write added = notes.add(Note(title="First note"))
  view:
    column:
      button "Save" press=save aria-keyshortcuts="Meta+S" testId=(pressed ? "pressed" : "save")
      if !pending(notes):
        text "Ready" testId="ready"
      if failed(added):
        text "Failed" testId="failed"
      elif pressed && !pending(added):
        text "Saved" testId="saved"
      list virtualized=true height=320 estimated-item-height=40:
        for note in notes:
          row height=40:
            text note.title testId=`row-${note.id}`
"#,
    )
    .unwrap();
    let name = "FirstWrite";
    let home = build_window_fixture(
        app.path(),
        &workspace_root().join("target/macos-first-write"),
        name,
        include_str!("FirstWrite.swift"),
        WindowMode::Offscreen,
    );
    for action in ["press", "key", "link"] {
        let store = home.path().join(action);
        let run = |mode: &str| {
            run_window(
                &home,
                name,
                ["--exact-origin-dir", store.to_str().unwrap(), mode],
            );
        };
        run(action);
        if action == "press" {
            let lease = fs::File::open(&store).unwrap();
            lease.try_lock().unwrap();
            run("busy");
        }
        run("restart");
    }
}

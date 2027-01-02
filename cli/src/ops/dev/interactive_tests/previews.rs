//! Previews in `exact dev`: which one runs, with which settings, and what an edit does to it.
use super::*;

#[cfg(target_os = "macos")]
#[test]
fn ios_preview_requires_setup_for_a_swift_module_link() {
    let app = meter();
    let path = app.path().join("app.contract");
    let mut source = fs::read_to_string(&path).unwrap();
    source.push_str("\npreview \"Meter\":\n  App()\n");
    fs::write(&path, &source).unwrap();
    let mut ios = IosRunner::new(app.path().to_owned());
    assert!(matches!(
        ios.preflight(io::sink()).unwrap(),
        InteractiveHost::Modules
    ));
    ios.preview = Some("Meter".into());
    let error = ios.preflight(io::sink()).unwrap_err().to_string();
    assert!(
        error.contains("setup") && error.contains("without --preview"),
        "{error}"
    );
    fs::write(
        path,
        source.replace("\"Meter\":", "\"Meter\"(setup=\"meter/seed\"):"),
    )
    .unwrap();
    assert!(matches!(
        ios.preflight(io::sink()).unwrap(),
        InteractiveHost::Modules
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn dev_preview_requires_a_native_host_and_an_exact_name() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.contract"),
        "component App:\n  view:\n    text \"App\"\n\npreview \"Long title\":\n  text \"Sample\"\n",
    )
    .unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.row","name":"Row"}}"#,
    )
    .unwrap();
    for (host, name, reason) in [
        (Some("ios"), "Long", "Long title"),
        (None, "Long", "dev macos"),
        (Some("macos"), "Long", "Long title"),
        (Some("macos"), "", "Long title"),
    ] {
        let args = std::iter::once("dev")
            .chain(host)
            .chain(["--once", "--preview", name])
            .map(String::from)
            .collect::<Vec<_>>();
        let (_, request) = crate::parse::parse(&crate::grammar(), &args, app.path()).unwrap();
        let result = run(&request);
        assert!(
            result.findings.iter().any(|d| d.message.contains(reason)),
            "{:?}",
            result.findings
        );
    }
}

#[test]
fn dev_preview_leaves_unspecified_settings_to_the_window() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    fs::write(
        &entry,
        r#"component App:
  view:
    text "Root"

preview "Narrow"(width=320, reduced-motion=false):
  text "Row"

preview "Default":
  text "Row"
"#,
    )
    .unwrap();
    let mut session = contract::CompileSession::new();
    let mut display = |name| {
        let contract::PortCompiled::Ordinary(_, map) =
            session.compile_dev_preview(&entry, "ios", name).unwrap()
        else {
            panic!("expected an ordinary plan")
        };
        map.preview_launch().unwrap().display.clone()
    };
    assert_eq!(
        display("Narrow"),
        json!({"width":320.0, "reduced-motion":false})
    );
    assert_eq!(display("Default"), json!({}));
}

#[cfg(target_os = "macos")]
const DECLARED: &str =
    r#"(width=320, height=400, scheme="dark", text-scale=1.5, reduced-motion=true)"#;

/// A component whose text sizes show the root font and what the example reads from its viewport.
#[cfg(target_os = "macos")]
const ROW: &str = r#"type Media = {
  prefersColorScheme: string,
  prefersReducedMotion: bool,
}

component Row(title: string, tap: action()):
  resource media = exactViewport() as shape Media
  view:
    column:
      text "Scale"
      text "Scheme" font-size=(media.prefersColorScheme == "dark" ? 31 : 21)
      text "Motion" font-size=(media.prefersReducedMotion ? 30 : 20)
      button title press=tap
"#;

/// Edits every setting of the open example, then removes them all.
#[cfg(target_os = "macos")]
fn check_display_edits(dir: &Path, system_font: u32, mut save: impl FnMut(&str)) {
    let check = |expected: &[(&str, serde_json::Value)], labels: &[u32]| {
        let actual = ios::preview(dir, &json!(true)).unwrap();
        for (key, value) in expected {
            assert_eq!(&actual[key], value, "{key}: {actual}");
        }
        for size in labels {
            assert!(
                actual["labels"].as_array().unwrap().contains(&json!(size)),
                "no text of {size} points: {actual}"
            );
        }
        actual
    };
    let size = |width, height| [("width", json!(width)), ("height", json!(height))];
    check(&size(320, 400), &[24, 30, 31]);
    save(r#"(width=320, height=400, scheme="light", text-scale=1.0, reduced-motion=false)"#);
    check(&size(320, 400), &[16, 20, 21]);
    // An example wider than the window keeps its layout width and is drawn smaller.
    save(r#"(width=1200, height=400, scheme="light", text-scale=2.0, reduced-motion=true)"#);
    let wide = check(&size(1200, 400), &[32, 30, 21]);
    assert!(wide["scale"].as_f64().unwrap() < 1.0, "{wide}");
    save("");
    let plain = check(&[("scale", json!(1))], &[system_font]);
    assert_ne!(plain["width"], json!(1200), "{plain}");
    save(DECLARED);
    check(&size(320, 400), &[24, 30, 31]);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens the selected Contract preview in AppKit"]
fn mac_preview_survives_a_missing_name_and_reloads_the_same_sample() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.samples","name":"Samples"}}"#,
    );
    write(
        "app.contract",
        "use Row from \"./rows.contract\"\n\ncomponent App:\n  view:\n    text \"Ordinary root\"\n",
    );
    let edit = |name: &str, value: &str| {
        write(
            "rows.contract",
            &format!(
                r#"{ROW}
preview "Another":
  Row(title="Other sample")

preview "{name}"{DECLARED}:
  Row(title="{value}")
"#
            ),
        )
    };
    edit("Long", "First value");
    let mut inputs = InputWatch::new(app.path());
    let mut runner = MacosRunner::new(app.path().to_owned());
    runner.preview = Some("Long".into());
    runner.launch(&mut inputs).unwrap();
    let plan = |runner: &MacosRunner| {
        let path = runner
            .current_bundle
            .as_ref()
            .unwrap()
            .join("Contents/Resources/plan.bin");
        String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned()
    };
    let first = plan(&runner);
    assert!(first.contains("First value"));
    assert!(!first.contains("Other sample") && !first.contains("Ordinary root"));
    let pid = runner.child.as_ref().unwrap().id();
    let rows = app.path().join("rows.contract");
    let declared = fs::read_to_string(&rows).unwrap();
    let dir = runner.listener.as_ref().unwrap().path().to_owned();
    check_display_edits(&dir, 13, |options| {
        fs::write(&rows, declared.replace(DECLARED, options)).unwrap();
        inputs.rebuild(false, |inputs| runner.reload(inputs).unwrap());
    });
    assert_eq!(runner.child.as_ref().unwrap().id(), pid);
    edit("Renamed", "Wrong value");
    assert!(runner.reload(&mut inputs).is_err());
    assert!(runner.child.as_mut().unwrap().try_wait().unwrap().is_none());
    assert_eq!(plan(&runner), first);
    edit("Long", "Corrected value");
    runner.reload(&mut inputs).unwrap();
    assert!(plan(&runner).contains("Corrected value"));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens a preview on the Simulator named by EXACT_SIM"]
fn ios_preview_stamps_only_the_selected_import() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.rows","name":"Rows"},
            "background_tasks":[{"id":"sync","kind":"refresh","handler":"sync"}]}"#,
    );
    write("app.ibc", "unused app bytecode");
    write("app.rs", "compile_error!(\"unused app library\");");
    write(
        "app.contract",
        r#"use Row from "./row.contract"

component App:
  view:
    text "Ordinary root"
"#,
    );
    write(
        "row.contract",
        &format!(
            r#"{ROW}
preview "Short":
  Row(title="First value")

preview "Long"{DECLARED}:
  Row(title="Another sample")
"#
        ),
    );
    let mut runner = IosRunner::new(app.path().to_owned());
    let sim = std::env::var("EXACT_SIM").unwrap();
    runner.preview = Some("Long".into());
    let host = runner.choose(Some(&sim), false, None).unwrap();
    runner.stamp_and_launch(host).unwrap();
    let plan = |built: &Publication| {
        String::from_utf8_lossy(&fs::read(built.bundle.join("hello.plan")).unwrap()).into_owned()
    };
    let publication = runner.current.as_ref().unwrap();
    let manifest = &publication.manifest().json;
    assert!(manifest.get("background_tasks").is_none());
    assert!(!publication.bundle.join("app.ibc").exists());
    assert!(!publication.bundle.join(app_code::IOS_BUNDLED).exists());
    let sample = plan(publication);
    assert!(sample.contains("Another sample"));
    assert!(!sample.contains("First value") && !sample.contains("Ordinary root"));
    let pid = runner.launched_pid.unwrap();
    let rows = fs::read_to_string(app.path().join("row.contract")).unwrap();
    let dir = runner.listener.as_ref().unwrap().path().to_owned();
    check_display_edits(&dir, 17, |options| {
        write("row.contract", &rows.replace(DECLARED, options));
        runner.reload(None).unwrap();
    });
    assert_eq!(runner.launched_pid, Some(pid));
    write("row.contract", &rows.replace("Long", "Missing"));
    assert!(runner.reload(None).is_err());
    assert!(pid_alive(pid));
    write(
        "row.contract",
        &rows.replace("Another sample", "Edited sample"),
    );
    runner.reload(None).unwrap();
    assert_eq!(runner.launched_pid, Some(pid));
    write(
        "row.contract",
        &rows
            .replace("  button title press=tap", "  text title")
            .replace("Another sample", "Reopened sample"),
    );
    runner.reload(None).unwrap();
    let reopened = runner.launched_pid.unwrap();
    assert_ne!(reopened, pid);
    assert!(pid_alive(reopened));
    assert!(plan(runner.current.as_ref().unwrap()).contains("Reopened sample"));
    write(
        "app.json",
        r#"{"app":{"id":"org.example.rows","name":"Rows"}}"#,
    );
    fs::remove_file(app.path().join("app.ibc")).unwrap();
    fs::remove_file(app.path().join("app.rs")).unwrap();
    runner.preview = None;
    let out = tempfile::tempdir().unwrap();
    let ordinary = plan(&runner.build_resident(out.path()).unwrap());
    assert!(ordinary.contains("Ordinary root"));
    assert!(!ordinary.contains("First value") && !ordinary.contains("Reopened sample"));
}

#[test]
fn dev_preview_selects_an_imported_shop_card_without_replacing_the_app() {
    let entry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/shop/app.contract");
    let mut session = contract::CompileSession::new();
    let sample = session
        .compile_dev_preview(&entry, "macos", "ProductCard · Regular")
        .unwrap();
    let app = session
        .compile_path_ported_for_target(&entry, "macos")
        .unwrap();
    let has_sample = |product| {
        let contract::PortCompiled::Ordinary(plan, _) = product else {
            panic!("expected an ordinary plan")
        };
        String::from_utf8_lossy(&plan.encode()).contains("preview-card-regular")
    };
    assert!(has_sample(sample));
    assert!(!has_sample(app));
}

#[test]
fn dev_preview_infers_omitted_action_after_module_resolution() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let module = root.join("modules/item-code");
    fs::create_dir_all(&module).unwrap();
    fs::write(
        module.join("module.contract"),
        include_str!("../../../../tests/fixtures/item-code/module.contract"),
    )
    .unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.row","name":"Row"},"packages":["local/item-code"]}"#,
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"app Root uses []
use normalize from "local/item-code"
component Row(pick: action):
  view:
    button "Pick" press=pick("sample")

component Root:
  mutation code as shape string
  action choose(value: string):
    send code = normalize(value=value)
  view:
    Row(pick=choose)

preview "Pick":
  Row()
"#,
    )
    .unwrap();
    contract::CompileSession::new()
        .compile_dev_preview(&entry, "macos", "Pick")
        .unwrap_or_else(|e| panic!("{e:?}"));
}

#[test]
fn dev_preview_reports_the_declaration() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    fs::write(
        &entry,
        "use Row from \"./rows.contract\"\ncomponent Root:\n  view:\n    Row()\n",
    )
    .unwrap();
    let mut session = contract::CompileSession::new();
    for (extra, id, file, line, col) in [
        (
            "preview \"Row\":\n  Row()\npreview \"Row\":\n  Row()\n",
            "preview-name",
            "rows.contract",
            6,
            1,
        ),
        (
            "preview \"Row\"(scheme=\"blue\"):\n  Row()\n",
            "preview-invalid-option",
            "rows.contract",
            4,
            15,
        ),
        (
            "preview \"Row\"(now=253402300800000):\n  Row()\n",
            "preview-invalid-option",
            "rows.contract",
            4,
            15,
        ),
        ("", "preview-name", "app.contract", 2, 1),
    ] {
        fs::write(
            app.path().join("rows.contract"),
            format!("component Row:\n  view:\n    text \"Row\"\n{extra}"),
        )
        .unwrap();
        let errors = session
            .compile_dev_preview(&entry, "macos", "Row")
            .err()
            .unwrap();
        let e = &errors[0];
        assert_eq!(
            (e.id.as_str(), e.span.line, e.span.col),
            (id, line, col),
            "{errors:?}"
        );
        assert!(e.file.as_ref().unwrap().ends_with(file), "{errors:?}");
    }
}

#[test]
fn dev_preview_respects_the_string_table_read_limit() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        "component App:\n  view:\n    text \"App\"\npreview \"Row\":\n  text \"Sample\"\n",
    )
    .unwrap();
    fs::create_dir(root.join("strings")).unwrap();
    fs::write(
        root.join("strings/en.json"),
        format!("{{\"label\":\"{}\"}}", "x".repeat(512)),
    )
    .unwrap();
    let policy = contract::WorkspacePolicy::new(root, 512, 4096).unwrap();
    let mut session = contract::CompileSession::with_workspace_policy(policy);
    let errors = session
        .compile_dev_preview(&entry, "macos", "Row")
        .err()
        .unwrap();
    assert_eq!(errors[0].id, "strings-table", "{errors:?}");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens AppKit and the Simulator named by EXACT_SIM"]
fn preview_fixes_the_date_across_layout_edits_while_timers_run() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.review","name":"Review"}}"#,
    )
    .unwrap();
    let source = r#"type Clock = { epochAtZero: number }
component App:
  resource clock = exactTime() as shape Clock
  state sampled = 0
  state tapped = false
  state finished = false
  action finish:
    finished = true
  action review:
    tapped = true
    motion("card", then=finish)
  action sample:
    sampled = clock.epochAtZero + performanceNow()
  task timer mount:
    every(100, sample)
  view:
    column padding=10:
      text (sampled >= 1800000000000 ? "Due" : "Later")
      text sampled.toString()
      text "Layout" font-size=18
      button "Review" testId="review" press=review
      box id="card" width=48 height=48 opacity=(tapped ? 0 : 1) transition="opacity 200ms ease"
      text (finished ? "Reviewed" : "Ready")

preview "Before"(now=1799999999999):
  App()

preview "Due"(now=1800000000000):
  App()

preview "Live":
  App()
"#;
    for (name, expected) in [
        ("Before", Some(1799999999999.)),
        ("Due", Some(1800000000000.)),
        ("Live", None),
    ] {
        let entry = root.join("app.contract");
        fs::write(&entry, source).unwrap();
        let mut inputs = InputWatch::new(root);
        let mut mac = MacosRunner::new(root.to_owned());
        mac.preview = Some(name.into());
        mac.launch(&mut inputs).unwrap();
        let mut ios = IosRunner::new(root.to_owned());
        ios.preview = Some(name.into());
        let sim = std::env::var("EXACT_SIM").unwrap();
        let host = ios.choose(Some(&sim), false, None).unwrap();
        ios.stamp_and_launch(host).unwrap();
        let request = |dir: &Path, message: &str| {
            let reply = ios::exchange(dir, message.as_bytes(), false).unwrap();
            serde_json::from_slice::<serde_json::Value>(&reply).unwrap()
        };
        let check = |dir: &Path, layout: u32, reviewed: bool| {
            let start = std::time::Instant::now();
            loop {
                let display = ios::preview(dir, &json!(true)).unwrap();
                let reply = request(dir, "{\"texts\":\"\"}\n");
                let labels = reply["platformTexts"].as_array().unwrap();
                let sampled = labels
                    .iter()
                    .find_map(|text| text.as_str()?.parse::<f64>().ok());
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs_f64()
                    * 1000.;
                if let Some(stamp) = sampled {
                    let status = if stamp >= 1800000000000. {
                        "Due"
                    } else {
                        "Later"
                    };
                    if expected.map_or((stamp - now).abs() < 10000., |time| stamp == time)
                        && labels.contains(&json!(status))
                        && (!reviewed || labels.contains(&json!("Reviewed")))
                        && display["labels"]
                            .as_array()
                            .unwrap()
                            .contains(&json!(layout))
                    {
                        break;
                    }
                }
                assert!(start.elapsed().as_secs() < 10, "{name}: {reply} {display}");
                thread::sleep(Duration::from_millis(50));
            }
        };
        for dir in [
            mac.listener.as_ref().unwrap().path(),
            ios.listener.as_ref().unwrap().path(),
        ] {
            check(dir, 18, false);
            let answer = request(dir, "{\"press\":\"review\"}\n");
            assert!(answer["result"]["Ok"].is_object(), "{answer}");
            check(dir, 18, true);
        }
        fs::write(&entry, source.replace("font-size=18", "font-size=19")).unwrap();
        mac.reload(&mut inputs).unwrap();
        ios.reload(None).unwrap();
        check(mac.listener.as_ref().unwrap().path(), 19, false);
        check(ios.listener.as_ref().unwrap().path(), 19, false);
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens an AppKit preview"]
fn mac_preview_reuses_the_window_only_while_the_date_matches() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.clock","name":"Clock"}}"#,
    )
    .unwrap();
    let save = |width: u32, now: &str| {
        fs::write(
            root.join("app.contract"),
            format!(
                r#"type Clock = {{ epochAtZero: number }}
component App:
  resource clock = exactTime() as shape Clock
  view:
    text (clock.epochAtZero + performanceNow() >= 1800000000000 ? "Due" : "Later")

preview "Review"(width={width}{now}):
  App()
"#
            ),
        )
        .unwrap();
    };
    let before = ", now=1799999999999";
    save(320, before);
    let mut inputs = InputWatch::new(root);
    let mut mac = MacosRunner::new(root.to_owned());
    mac.preview = Some("Review".into());
    mac.launch(&mut inputs).unwrap();
    let read = |mac: &MacosRunner, expected| {
        let dir = mac.listener.as_ref().unwrap().path();
        let reply = ios::exchange(dir, b"{\"texts\":\"\"}\n", false).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&reply).unwrap();
        assert!(
            value["platformTexts"]
                .as_array()
                .unwrap()
                .contains(&json!(expected)),
            "{value}"
        );
    };
    read(&mac, "Later");
    let decision = mac.cache_dir.join("host-decision.json");
    fs::remove_file(&decision).unwrap();
    save(400, before);
    inputs.rebuild(false, |inputs| mac.reload(inputs).unwrap());
    read(&mac, "Later");
    assert!(
        !decision.exists(),
        "a width change rebuilt the fixed preview"
    );
    save(400, ", now=1800000000000");
    inputs.rebuild(false, |inputs| mac.reload(inputs).unwrap());
    read(&mac, "Due");
}

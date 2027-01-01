//! Builds and drives the fixture apps of the mail tests.

use super::*;
use live::live_mail;

pub(in super::super) fn exercise_list_fixture(
    worker: bool,
    case: &str,
    contract: &str,
    fixture: &str,
) -> tempfile::TempDir {
    let name = format!("List{case}");
    let language = match (case, worker) {
        ("Keys", _) | ("Navigation", false) => "ja",
        ("Navigation", true) => "ar",
        _ => "en",
    };
    let compact_toolbar = worker && matches!(case, "Search" | "Regions" | "Review");
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::write(dir.join("app.contract"), contract).unwrap();
    if matches!(
        case,
        "Spring"
            | "Share"
            | "Atoms"
            | "FieldAtoms"
            | "PaperTitle"
            | "Title"
            | "AutoTitle"
            | "TabSymbols"
    ) {
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(
            dir.join("assets/sender.png"),
            include_bytes!("assets/sender.png"),
        )
        .unwrap();
    }
    if matches!(case, "Title" | "AutoTitle") {
        fs::write(dir.join("assets/broken.png"), b"invalid").unwrap();
    }
    if case == "SharedPhoto" {
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(
            dir.join("assets/photo.png"),
            include_bytes!("assets/photo.png"),
        )
        .unwrap();
    }
    if case == "Comment" {
        fs::create_dir(dir.join("assets")).unwrap();
        for face in ["Regular", "Italic", "BoldItalic"] {
            let file = format!("Exeter-{face}.ttf");
            fs::copy(
                workspace_root().join("fonts/exeter").join(&file),
                dir.join("assets").join(file),
            )
            .unwrap();
        }
    }
    if case == "Audio" {
        // A 500 Hz tone, sampled at 8 kHz. The player is muted.
        let size = 30 * 16_000_u32;
        let mut tone = b"RIFF".to_vec();
        tone.extend((size + 36).to_le_bytes());
        tone.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data");
        tone.extend(size.to_le_bytes());
        for i in 0..size / 2 {
            tone.extend(if i % 16 < 8 { 100_i16 } else { -100 }.to_le_bytes());
        }
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/tone.wav"), tone).unwrap();
    }
    if case.starts_with("Video") {
        fs::create_dir(dir.join("assets")).unwrap();
        for name in ["clip.mp4", "clip.mov"] {
            fs::write(dir.join("assets").join(name), include_bytes!("clip.mp4")).unwrap();
        }
        fs::write(dir.join("assets/broken.mp4"), "no film").unwrap();
        if case == "VideoControls" {
            fs::write(
                dir.join("assets/cover.png"),
                include_bytes!("assets/sender.png"),
            )
            .unwrap();
        }
        if case == "VideoPart" {
            fs::write(
                dir.join("assets/numbers.mp4"),
                include_bytes!("../../../../web/tests/fixtures/video-part/assets/numbers.mp4"),
            )
            .unwrap();
        }
    }
    let mut manifest = serde_json::json!({
        "lang": language,
        "data": if matches!(case, "Atoms" | "Collection" | "SelectionGroup") { vec!["markdown-links"] } else { vec![] },
        "app":{"name":name,"id":format!("org.example.{}",name.to_lowercase())},
        "host":{"macos":{"workerEngine":worker,"window":{"keepRunning":matches!(case, "Windows" | "RenameRetirement" | "Audio" | "UnloadKept" | "UnloadHTTP"), "compactToolbar":compact_toolbar}}}
    });
    if case == "Paste" {
        manifest["packages"] =
            serde_json::json!([exact_module_schema::local::clipboard::PACKAGE_ID]);
        manifest["grants"] = serde_json::json!(["clipboard.write"]);
    }
    if case == "OpenURL" {
        manifest["open_url"] = serde_json::json!({"schemes":["reader"]});
    }
    if case == "Share" {
        manifest["grants"] = serde_json::json!(["fs.read app:/data"]);
    }
    if matches!(
        case,
        "Tab" | "Sidebar" | "PressLook" | "PressAtoms" | "GroupKeys"
    ) {
        manifest["host"]["macos"]["keyboardNavigation"] = true.into();
    }
    if case == "Screen" || (case == "Review" && worker) {
        manifest["host"]["macos"]["window"]["autoHideToolbar"] = true.into();
    }
    if matches!(case, "Review" | "PaperTitle" | "Title") {
        manifest["host"]["macos"]["window"]["hiddenTitle"] = true.into();
    }
    if case == "Region" {
        manifest["host"]["macos"]["window"]["trafficLights"] = false.into();
    }
    if case == "Cancel" {
        manifest["host"]["macos"]["workspace"] = serde_json::json!({
            "panes":["left","right"], "dividers":["divider"], "rows":"scroll",
            "documentField":"draft", "documentTitle":"find"
        });
    }
    if case == "Sidebar" && worker {
        manifest["start_url"] = "/deck/2/cards?q=owl".into();
    }
    if case == "Restore" {
        manifest["start_url"] = "/library".into();
        manifest["protocol_handlers"] = serde_json::json!([
            {"protocol":"books-demo","url":"/book?source=%s"}
        ]);
    }
    if case == "Protocol" {
        manifest["protocol_handlers"] = serde_json::json!([
            {"protocol":"orders-demo","url":"/open?source=%s"},
            {"protocol":"utility","url":"/single?source=%s"},
            {"protocol":"fresh","url":"/new?source=%s"},
            {"protocol":"current","url":"/away?source=%s"}
        ]);
    }
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let suffix = if worker { "" } else { "-direct" };
    let out = format!("target/macos-{}{suffix}", case.to_lowercase());
    // The hourly run requests an offscreen window. Otherwise check the live editor in a key window.
    let active_editor =
        case == "KeepMounted" && std::env::var("EXACT_MAIL_VISIBLE").as_deref() != Ok("0");
    exercise_window(
        dir,
        &workspace_root().join(out),
        &name,
        &format!("private let expectsWorker = {worker}\n{fixture}"),
        // A background window draws its dialogs inside itself.
        matches!(
            case,
            "Protocol"
                | "VideoPicture"
                | "DoubleClick"
                | "TitleSegments"
                | "Closing"
                | "Unload"
                | "UnloadKept"
                | "UnloadHTTP"
                | "WorkerRestart"
        ) || active_editor,
    )
}

pub(super) fn exercise_mail(ibex: bool) {
    let ws = workspace_root();
    let out = std::env::var_os("EXACT_MAIL_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| ws.join("target/macos-mail"));
    let app = ws.join("host/macos/tests/mail");
    let out = if ibex { out.join("ibex") } else { out };
    let copy = out.join("worker-mail");
    let requested = std::env::var("EXACT_APPLE_WORKER").ok().map(|v| v == "1");
    let worker = requested.unwrap_or(true);
    let app = if requested.is_some() || ibex {
        fs::create_dir_all(&copy).unwrap();
        fs::copy(app.join("app.contract"), copy.join("app.contract")).unwrap();
        fs::create_dir_all(copy.join("assets")).unwrap();
        fs::copy(
            app.join("assets/sender.png"),
            copy.join("assets/sender.png"),
        )
        .unwrap();
        if ibex {
            fs::copy(app.join("ibex.ts"), copy.join("app.ts")).unwrap();
        } else {
            fs::copy(app.join("store.rs"), copy.join("store.rs")).unwrap();
        }
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(app.join("app.json")).unwrap()).unwrap();
        if let Some(enabled) = requested {
            manifest["host"]["macos"]["workerEngine"] = enabled.into();
        }
        manifest["host"]["macos"]["store"] = (!ibex).into();
        fs::write(copy.join("app.json"), manifest.to_string()).unwrap();
        copy
    } else {
        app
    };
    let mode = std::env::var("EXACT_MAIL_VISIBLE").unwrap_or_default();
    if matches!(
        mode.as_str(),
        "live" | "physical" | "stage" | "replay" | "acceleration"
    ) {
        return live_mail(&app, &out, &mode, worker);
    }
    let visible = mode == "1";
    let home = exercise_window(
        &app,
        &out,
        "MailBench",
        concat!(
            include_str!("MailMaterials.swift"),
            "\n",
            include_str!("MailRowImages.swift"),
            "\n",
            include_str!("MailWindow.swift")
        ),
        visible,
    );
    probe::check_script(&out, home.path());
    let bytes = fs::read(home.path().join("report.json")).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    fs::write(
        out.join(if visible {
            "desktop.json"
        } else {
            "offscreen.json"
        }),
        &bytes,
    )
    .unwrap();
    eprintln!("{}", String::from_utf8_lossy(&bytes));
    assert_eq!(report["worker"], worker);
    let [rows, key, ready] = ["launch_rows_ms", "launch_first_key_ms", "launch_ready_ms"]
        .map(|stage| report[stage].as_f64().unwrap());
    assert!(
        0.0 < rows && rows <= key && key <= ready,
        "{rows} {key} {ready}"
    );
    assert_eq!(report["sweep_gaps"], 0);
    assert_eq!(report["covers_viewport"], true);
    assert_eq!(report["missed_moves"], 0);
    assert_eq!(report["key_loop_rebuilds"], 0);
    assert_eq!(report["tracking_areas"], 1);
    assert_eq!(report["tab_rows_ms"].as_array().unwrap().len(), 50);
    if !visible {
        assert_eq!(report["archive_first_ms"].as_array().unwrap().len(), 24);
    }
    let actions = &report["actions"];
    if worker {
        // Most one-row advances stay inside the already mounted band.
        let follow = report["follow_posted"].as_u64().unwrap();
        let quiet = report["follow_quiet"].as_u64().unwrap();
        assert!(follow < quiet, "{follow} follow reports, {quiet} quiet");
        let scroll = report["scroll_posted"].as_u64().unwrap();
        assert!((1..120).contains(&scroll), "{scroll} reports for 240 steps");
    }
    assert_eq!(actions["f13"]["work"]["published"], 0);
    for (action, count) in [
        ("repeat_j_30ms", 40),
        ("repeat_j_60hz", 120),
        ("tab_rows", 50),
        ("escape", 96),
    ] {
        assert_eq!(actions[action]["n"], count, "{action}");
        assert_eq!(actions[action]["work"]["published"], count, "{action}");
        assert_eq!(actions[action]["work"]["created"], 0, "{action}");
    }
}

#[test]
#[ignore = "sends keys to a listbox and a tree in a background AppKit window"]
fn choice_keys_on_appkit() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "ChoiceKeys",
            include_str!("choices.contract"),
            include_str!("ChoiceKeysWindow.swift"),
        );
    }
}

#[test]
#[ignore = "sends mouse events through an AppKit window"]
fn three_listeners_hear_the_down_before_the_button() {
    exercise_list_fixture(
        false,
        "DownCapture",
        include_str!("../../../../apple/tool/tests/gestures/down-capture/app.contract"),
        include_str!("DownCaptureWindow.swift"),
    );
}

#[test]
#[ignore = "clicks a text label and controls after a field loses focus"]
fn capture_in_a_window() {
    exercise_list_fixture(
        false,
        "Capture",
        include_str!("Capture.contract"),
        include_str!("CaptureWindow.swift"),
    );
}

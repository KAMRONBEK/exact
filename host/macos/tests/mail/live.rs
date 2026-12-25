use super::*;

// An empty AppKit scroll queue does not tell us whether the engine has
// finished publishing the last scroll. Use the existing worker barrier.
pub(crate) fn live_bridge(root: &Path, worker: bool) -> PathBuf {
    let bridge = root.join("MailBridge.h");
    let query = if worker {
        r#"bool exact_worker_settled(void *, bool);
static inline bool mailSessionSettled(void *session) {
  return exact_worker_settled(session, true);
}"#
    } else {
        "static inline bool mailSessionSettled(void *session) { return true; }"
    };
    fs::write(&bridge, format!("#include \"Bridge.h\"\n{query}\n")).unwrap();
    bridge
}

// Keep the selected window's responder overrides in both exercises.
pub(crate) fn window_input(root: &Path, superclass: &str) -> PathBuf {
    let input = root.join("Input.swift");
    let source = include_str!("../../swift/Input.swift");
    let base = "class ExactWindow: NSWindow";
    assert_eq!(source.matches(base).count(), 1);
    fs::write(
        &input,
        source.replace(base, &format!("class ExactWindow: {superclass}")),
    )
    .unwrap();
    input
}

// The opt-in replay and trackpad tests use a foreground NSWindow.
pub(crate) fn live_entry(source: String) -> String {
    let policy = "app.setActivationPolicy(";
    let activate = "win.makeKeyAndOrderFront(nil)\n      NSApp.activate(ignoringOtherApps: true)";
    let boot = "    view.bootIfNeeded()";
    for anchor in [policy, activate, boot, "  private var window: ExactWindow?"] {
        assert_eq!(source.matches(anchor).count(), 1, "{anchor}");
    }
    source
        .replace(
            "  private var window: ExactWindow?",
            "  var mailLive: MailLive?\n  private var window: ExactWindow?",
        )
        .replace(
            policy,
            "app.setActivationPolicy(!MailLive.foreground ? .accessory : ",
        )
        .replace(
            boot,
            &format!("{boot}\n    defer {{\n      mailLive = MailLive(win, view)\n      mailLive!.start()\n    }}"),
        )
        .replace(
            activate,
            &format!("if MailLive.foreground {{\n        {activate}\n      }} else {{ win.orderFront(nil) }}"),
        )
}

pub(super) fn live_mail(app: &Path, out: &Path, mode: &str, worker: bool) {
    let home = build_window_fixture(
        app,
        out,
        "MailBench",
        include_str!("MailLive.swift"),
        WindowMode::Live,
    );
    let bundle = home.path().join("MailBench.app");
    assert!(Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&bundle)
        .status()
        .unwrap()
        .success());
    if mode == "stage" {
        eprintln!("Staged MailBench.app in {}", home.keep().display());
        return;
    }
    let physical = mode == "physical";
    let arg = match mode {
        "physical" => Some("--trackpad"),
        "replay" => Some("--replay"),
        "acceleration" => Some("--exact-background"),
        _ => None,
    };
    run_window(&home, "MailBench", arg);
    let bytes = fs::read(home.path().join("report.json")).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    fs::write(out.join("live.json"), &bytes).unwrap();
    eprintln!("{}", String::from_utf8_lossy(&bytes));
    assert_eq!(report["worker"], worker);
    assert_eq!(report["repeat"]["dispatch"]["n"], 64);
    assert_eq!(report["repeat"]["to_next_target"]["n"], 64);
    assert_eq!(report["hidden"], mode == "acceleration");
    if matches!(mode, "replay" | "acceleration") {
        let count = if mode == "replay" { 400 } else { 254 };
        assert_eq!(report["sweep"]["dispatch"]["n"], count);
        assert_eq!(report["sweep"]["to_next_target"]["n"], count);
        assert_eq!(
            report["frame_intervals"]["n"],
            report["callback_intervals"]["n"]
        );
        assert!(report["callback_intervals"]["n"].as_u64().unwrap() >= count);
        assert!(report["offset"].as_f64().unwrap().abs() <= 1.0);
        assert_eq!(report["idle_scroll_posts"], 0);
        assert!(report["peak_offset"].as_f64().unwrap() > 6_000.);
        assert_eq!(report["occluded_frames"], 0);
        assert_eq!(report["settled"], true);
    }
    if physical {
        assert!(report["drag"]["dispatch"]["n"].as_u64().unwrap() > 0);
        assert!(report["clip"]["to_commit"]["n"].as_u64().unwrap() > 0);
        assert_eq!(
            report["clip"]["to_commit"]["n"],
            report["clip"]["to_next_target"]["n"]
        );
        assert_eq!(report["valid_scroll"], true);
        assert_eq!(report["settled"], true);
    }
    assert_eq!(report["missed_moves"], 0);
    assert_eq!(report["uncovered_frames"], 0);
}

//! What a scripted probe of a packaged app reports, and what it reports as missed.
use super::*;

#[test]
#[ignore = "runs a signed development host with invalid capture destinations"]
fn seeded_probe_failures_do_not_claim_a_capture() {
    let cache = workspace_root().join("target/macos-probe-dev");
    let host =
        exact_macos::build::build_or_stamp_dev_host(&workspace_root().join("apps/hello"), &cache)
            .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let socket = root.join("control");
    let error = root.join("error");
    let run = |args: &[&str]| {
        let mut cmd = Command::new(&host.executable);
        cmd.current_dir(root)
            .args(["--exact-background", "--exact-control-socket"])
            .arg(&socket)
            .args(args)
            .stderr(fs::File::create(&error).unwrap());
        let status = run_probe_command(&host.executable, &mut cmd);
        assert!(!socket.exists(), "leaked control socket for {args:?}");
        (status, fs::read_to_string(&error).unwrap())
    };
    let report = root.join("report");
    fs::write(&report, b"previous").unwrap();
    let probe = "--exact-probe";
    let png = "--exact-snapshot-png";
    let refuse = |args: &[&str], expected: &str| {
        let (status, diagnostic) = run(args);
        assert_eq!(status.code(), Some(1), "{args:?}: {diagnostic}");
        assert!(diagnostic.contains(expected), "{args:?}: {diagnostic}");
        assert_eq!(fs::read(&report).unwrap(), b"previous");
    };
    refuse(&[probe, "report", png, "."], png);
    refuse(&[probe, "."], probe);
    refuse(&[probe, "report", png, "./report"], "distinct");
    std::os::unix::fs::symlink(root, root.join("alias")).unwrap();
    refuse(&[probe, "new", png, "alias/new"], "distinct");
    assert!(!root.join("new").exists());
    if root.join("Report").exists() {
        refuse(&[probe, "report", png, "Report"], "distinct");
    }
    refuse(&[probe, "report", png], png);
    refuse(&[probe, png, "shot.png"], probe);
    refuse(&[png, "shot.png"], probe);
    let misspelled = [probe, "report", "--exact-snapshot", "shot.png"];
    refuse(&misspelled, "The nearest is --exact-snapshot-png.");
    let (status, diagnostic) = run(&[probe, "report", png, "shot.png", "--exact-exit-after-probe"]);
    assert!(status.success(), "{diagnostic}");
    let json: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert!(probe_texts(&json).iter().any(|s| s.contains("Hello world")));
    assert!(json.get("world_snapshot_captured").is_none());
    assert!(fs::read(root.join("shot.png"))
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
#[ignore = "drives a packaged AppKit view that delivers its event on the next main queue turn"]
fn seeded_probe_waits_only_for_the_named_mount() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::create_dir_all(app.join("modules/apple")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.probewait","name":"ProbeWait"},"modules":["sample-panel","sample-typist"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"component App:
  state playing = false
  state ready = false
  state label = "Ready"
  state query = ""
  state day = "2026-01-01"
  state clock = "10:00"
  state sent = 0
  state draft = ""
  state commits = 0
  state blurs = 0
  state cue = ""
  state typed = false
  state ring = false
  state loud = false
  action play:
    playing = true
  action receive(value: string):
    ready = value == "mounted"
  action step:
    label = "Resume"
  action send:
    sent = sent + 1
  action keep:
    sent = sent
  action commit(value: string):
    draft = value
    commits = commits + 1
  action leave:
    blurs = blurs + 1
  action prompt(value: string):
    cue = value
  action inserted(value: string):
    typed = true
  view:
    column testId="form" background-color="white":
      button "Once" testId="once" disabled=playing press=play
      button "Play" testId="playtest" press=play
      button "Locked" testId="locked" disabled=true press=step
      input bind=query submit=send aria-label="Query" testId="query" width=120 height=24
      input bind=query submit=send aria-label="Frozen" testId="frozen" disabled=true width=120 height=24
      input bind=query aria-label="Fixed" testId="fixed" readonly=true width=120 height=24
      input bind=query submit=keep aria-label="Quiet" testId="quiet" width=120 height=24
      input bind=query submit=send pointer-events="none" aria-label="Ghost" testId="ghost" width=120 height=24
      input type="date" bind=day aria-label="Day" testId="day"
      input type="time" bind=clock aria-label="Time" testId="clock"
      if draft == "":
        input value=draft change=commit submit=send aria-label="Draft" testId="draft" width=120 height=24
      // The scroll view also selects the engine inputs that deliver a submit.
      scroll height=24 testId="scroll":
        input value=draft change=commit blur=leave aria-label="Plain" testId="plain" width=120 height=24
      input value=cue input=prompt aria-label="Cue" testId="cue" width=120 height=24
      sample-panel phase=playing message=receive width=50 height=50
      sample-typist phase=cue message=inserted testId="typist" width=10 height=10
      row role="tablist" testId="period" width=200 height=32:
        button role="tab" aria-selected=true width=100 height=32 press=keep testId="today":
          text "Today"
        button role="tab" aria-selected=false width=100 height=32 press=keep testId="week":
          text "Week"
      if typed:
        text "Typed" testId="typed"
      if ready:
        button "Step" testId="Step" press=step
      text label testId="label"
      text query testId="echo"
      text `Sent ${sent}` testId="sent"
      text `Draft ${draft}` testId="drafted"
      text `Commits ${commits}, blurs ${blurs}` testId="left"
      input type="checkbox" bind=ring aria-label="Ring" testId="ring"
      input type="checkbox" switch bind=loud aria-label="Loud" testId="loud"
      text `Ring ${ring}, loud ${loud}` testId="rung"
"#,
    )
    .unwrap();
    fs::write(
        app.join("modules/apple/Panel.swift"),
        r#"import AppKit
let exactModule: ExactModule.Type = PanelModule.self
final class PanelModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      "sample-panel": ExactNativeFactory(for: PanelModule.self, firstFrame: true) { _, _, events in
        print("Creating sample panel")
        return Panel(events: events)
      },
      "sample-typist": ExactNativeFactory(for: PanelModule.self) { _, _, events in
        Typist(events: events)
      },
    ]
  }
}
final class Panel: ExactNativeInstance {
  let box = NSView()
  override var view: ExactNativeView { box }
  override func setProps(_ props: [String: String]) throws {
    DispatchQueue.main.async { [events] in events.message("mounted") }
  }
}
final class ValidatingField: NSTextField {
  override func textShouldEndEditing(_ textObject: NSText) -> Bool {
    textObject.string != "stay"
  }
}
// Type into the focused editor or start an edit inside the module.
final class Typist: ExactNativeInstance {
  let box = ValidatingField()
  override var view: ExactNativeView { box }
  override func setProps(_ props: [String: String]) throws {
    guard let text = props["phase"], !text.isEmpty else { return }
    DispatchQueue.main.async { [events, box] in
      if text == "own" || text == "stay" { box.window?.makeFirstResponder(box) }
      guard let editor = NSApp.windows.lazy.compactMap({ $0.firstResponder as? NSTextView }).first
      else { return }
      editor.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
      events.message(editor.string)
    }
  }
}
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-probe-wait");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let run = |script: &str| {
        run_with_probe_and_script(&host.executable, &app.join("report"), Some(script))
    };

    let stdout = app.join("stdout");
    check_refusals(
        |script| {
            let mut cmd = Command::new(&host.executable);
            cmd.stdout(fs::File::create(&stdout).unwrap());
            run_probe(&mut cmd, &app.join("report"), Some(script))
        },
        &["press:locked"],
    );
    assert!(fs::read_to_string(stdout)
        .unwrap()
        .contains("Creating sample panel"));

    // A field that already owns its editor still counts. Refusals keep it focused.
    let focus = run("focus:query;focus:query;focus:frozen;focus:label");
    check_focus(&focus, "query", 2, &["focus:frozen", "focus:label"]);

    // Only the focused target can blur. The draft stays uncommitted until then.
    let others = [
        "blur:label",
        "blur:frozen",
        "blur:query",
        "blur:playtest",
        "blur:scroll",
    ];
    let draft = format!(
        "focus:plain;type:cue:x;wait-for:typed:2000;{}",
        others.join(";")
    );
    let kept = run(&draft);
    check_focus(&kept, "plain", 3, &others);
    assert!(probe_texts(&kept).contains(&"Commits 0, blurs 0"), "{kept}");

    let left = run(&format!("{draft};blur:plain;blur:plain"));
    let mut missed = others.to_vec();
    missed.push("blur:plain");
    check_focus(&left, "", 4, &missed);
    assert!(probe_texts(&left).contains(&"Draft x"), "{left}");
    assert!(probe_texts(&left).contains(&"Commits 1, blurs 1"), "{left}");

    // A module can focus its own editor and veto the end of an edit.
    let module =
        run("type:cue:own;wait-for:typed:2000;blur:label;blur:form;blur:typist;blur:typist");
    check_focus(&module, "", 3, &["blur:label", "blur:form", "blur:typist"]);
    let refused = run("type:cue:stay;wait-for:typed:2000;blur:typist");
    check_focus(&refused, "typist", 2, &["blur:typist"]);

    // The native strip keeps focus on the selected tab.
    let tabs = run("focus:week;blur:week;blur:period;blur:today");
    check_focus(&tabs, "", 2, &["blur:week", "blur:period"]);

    let [fixed, edited, cleared, refused @ .., quiet, query] = control_replies(
        &host.executable,
        [
            r#"{"op":"type","testId":"fixed","text":"blocked"}"#,
            r#"{"op":"type","testId":"query","text":"ok"}"#,
            r#"{"op":"type","testId":"query","text":""}"#,
            r#"{"op":"submit","testId":"frozen"}"#,
            r#"{"op":"submit","testId":"ghost"}"#,
            r#"{"op":"submit","testId":"plain"}"#,
            r#"{"op":"submit","testId":"day"}"#,
            r#"{"op":"submit","testId":"echo"}"#,
            r#"{"op":"submit","testId":"absent"}"#,
            r#"{"op":"submit","testId":"quiet"}"#,
            r#"{"op":"submit","testId":"query"}"#,
        ],
    );
    assert_eq!(fixed["ok"], false, "{fixed}");
    assert!(!probe_texts(&fixed).contains(&"blocked"));
    assert_eq!(edited["ok"], true, "{edited}");
    assert!(probe_texts(&edited).contains(&"ok"));
    assert_eq!(cleared["ok"], true, "{cleared}");
    assert!(!probe_texts(&cleared).contains(&"ok"));
    for reply in refused {
        assert_eq!(reply["ok"], false, "{reply}");
    }
    assert_eq!(quiet["ok"], true, "{quiet}");
    assert!(probe_texts(&quiet).contains(&"Sent 0"), "{quiet}");
    assert_eq!(query["ok"], true, "{query}");
    assert!(probe_texts(&query).contains(&"Sent 1"), "{query}");

    let typed = check_refusals(
        run,
        &[
            "type:frozen:blocked",
            "type:fixed:blocked",
            "type:label:blocked",
            "type:absent:blocked",
            "type:day:garbage",
            "type:clock:24:00",
        ],
    );
    assert!(!probe_texts(&typed).contains(&"blocked"), "{typed}");

    // Keep the colon in the time and the empty value when clearing a field.
    let typed = run(
        "type:query:ok;type:query:ok;type:query:;type:frozen:blocked;\
         type:query:ok;type:day:2026-03-04;type:clock:14:30",
    );
    assert_eq!(
        typed["script"]["missed"],
        serde_json::json!(["type:frozen:blocked"]),
        "{typed}"
    );
    assert_eq!(typed["script"]["steps"], 6, "{typed}");
    assert!(probe_texts(&typed).contains(&"14:30"), "{typed}");
    assert!(probe_texts(&typed).contains(&"ok"), "{typed}");
    assert!(probe_texts(&typed).contains(&"2026-03-04"), "{typed}");

    // A handler can accept a submit without changing the scene.
    check_refusals(
        run,
        &[
            "submit:frozen",
            "submit:ghost",
            "submit:plain",
            "submit:day",
            "submit:echo",
            "submit:absent",
        ],
    );
    let sent = run("submit:frozen;submit:query;submit:quiet;submit:query");
    assert_eq!(
        sent["script"]["missed"],
        serde_json::json!(["submit:frozen"]),
        "{sent}"
    );
    assert_eq!(sent["script"]["steps"], 3, "{sent}");
    assert!(probe_texts(&sent).contains(&"Sent 2"), "{sent}");
    // Commit even when the field has no handler or the commit removes the field.
    for field in ["plain", "draft"] {
        let submit = format!("submit:{field}");
        let drafted = run(&format!(
            "focus:{field};type:cue:x;wait-for:typed:2000;{submit}"
        ));
        assert_eq!(
            drafted["script"]["missed"],
            serde_json::json!([submit]),
            "{drafted}"
        );
        assert_eq!(drafted["script"]["steps"], 3, "{drafted}");
        assert!(probe_texts(&drafted).contains(&"Draft x"), "{drafted}");
        assert!(probe_texts(&drafted).contains(&"Sent 0"), "{drafted}");
    }
    let direct = run("focus:draft;submit:draft");
    assert_eq!(
        direct["script"]["missed"],
        serde_json::json!([]),
        "{direct}"
    );
    assert!(probe_texts(&direct).contains(&"Sent 1"), "{direct}");
    let toggled = run("press:ring;press:loud;press:ring");
    assert!(
        probe_texts(&toggled).contains(&"Ring false, loud true"),
        "{toggled}"
    );
    // Tab leaves a field for the next stop, and Shift-Tab for the one before it.
    for (steps, stop) in [
        ("focus:query;tab", "quiet"),
        ("focus:quiet;tab:back", "query"),
    ] {
        let report = run(steps);
        assert_eq!(report["focused_test_id"], stop, "{steps}: {report}");
    }

    // The report says why it left out each step, and the later steps still run.
    let reasons = [
        ("wait-for:playtest:60001", "whole number from 1 to 60000"),
        ("bench-press:playtest:5001", "whole number from 1 to 5000"),
        ("shortcut:cmd+z", "aria-keyshortcuts"),
        ("key:cmd+z", "Write shortcut:cmd+z."),
        ("tap:playtest", "No step has this name"),
        ("sleep:500", "No step has this name"),
        ("press:absent", "No element with this testId"),
        ("press:locked", "disabled"),
        ("bench-press:locked:3", "0 of 3 presses"),
        ("wait:soon", "wait:250"),
        ("resize:big", "resize:<width>:<height>"),
        ("hover:absent", "No element with this testId"),
        ("scroll:playtest:far", "scroll:list:300"),
        ("wait-for:absent:25", "in time"),
        ("back", "nothing to go back to"),
    ];
    let explained = check_refusals(run, &reasons.map(|(step, _)| step));
    for (row, (step, reason)) in
        (explained["script"]["reasons"].as_array().unwrap().iter()).zip(reasons)
    {
        let given = row["reason"].as_str().unwrap();
        assert!(given.contains(reason), "{step}: {given}");
    }

    // An already mounted target must not yield to the queued callback.
    let misses = [
        "press:locked",
        "press:Step",
        "wait-for:playtest",
        "wait-for:playtest:60001",
        "wait-for::25",
    ];
    let early = run(&format!(
        "press:playtest;wait-for:locked:60000;{}",
        misses.join(";")
    ));
    let ready = run("press:playtest;wait-for:Step:2000;press:Step");
    let late = run("wait-for:Step:25;press:playtest;wait-for:Step:2000;press:Step");
    assert_eq!(
        early["script"]["missed"],
        serde_json::json!(misses),
        "{early}"
    );
    assert_eq!(early["script"]["steps"], 2);
    assert!(early["script"].get("timeouts").is_none());
    assert!(probe_texts(&early).contains(&"Ready"));
    assert_eq!(ready["script"]["missed"], serde_json::json!([]), "{ready}");
    assert_eq!(ready["script"]["steps"], 3);
    assert!(ready["script"].get("timeouts").is_none());
    assert!(probe_texts(&ready).contains(&"Resume"), "{ready}");
    assert_eq!(
        late["script"]["missed"],
        serde_json::json!(["wait-for:Step:25"]),
        "{late}"
    );
    let timeouts = late["script"]["timeouts"].as_array().unwrap();
    assert_eq!(timeouts.len(), 1);
    assert_eq!(timeouts[0]["test_id"], "Step");
    assert!(
        (25..2000).contains(&timeouts[0]["waited_ms"].as_u64().unwrap()),
        "{late}"
    );
    assert_eq!(late["script"]["steps"], 3);
    assert!(probe_texts(&late).contains(&"Resume"), "{late}");

    // A burst counts and times only accepted presses, then the script continues.
    check_refusals(
        run,
        &[
            "bench-press:locked:3",
            "bench-press:absent:2",
            "bench-press:absent:9223372036854775807",
        ],
    );
    let bursts = [
        "bench-press:once:3",
        "bench-press:playtest",
        "bench-press:playtest:0",
        "bench-press:playtest:-1",
        "bench-press:playtest:1.5",
        "bench-press:playtest:5001",
    ];
    let burst = run(&format!(
        "{};bench-press:playtest:5000;press:playtest",
        bursts.join(";")
    ));
    assert_eq!(
        burst["script"]["missed"],
        serde_json::json!(bursts),
        "{burst}"
    );
    assert_eq!(burst["script"]["steps"], 5002, "{burst}");
    // Without a worker, a timing covers the engine's turn too.
    assert!(burst["script"].get("timing").is_none(), "{burst}");
}

#[test]
#[ignore = "packages a persisted counter and relaunches the same AppKit executable"]
fn seeded_probe_settings_stay_in_the_selected_directory() {
    use std::os::unix::fs::PermissionsExt;

    struct Domain(String);
    impl Drop for Domain {
        fn drop(&mut self) {
            let _ = Command::new("defaults").args(["delete", &self.0]).output();
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let id = format!(
        "org.example.settings.{}",
        root.file_name().unwrap().to_str().unwrap().replace('.', "")
    );
    fs::write(
        root.join("app.json"),
        format!(r#"{{"app":{{"id":"{id}","name":"Probe"}}}}"#),
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        r#"component App:
  state n = 0 persist
  action inc():
    if n == 1:
      forget n
    else:
      n = n + 1
  view:
    button(testId="inc", press=inc()):
      text `Count ${n}`
"#,
    )
    .unwrap();
    let product = build_app(
        root,
        &MacosBuildOptions {
            out_dir: Some(root.join("out")),
            unsigned: true,
            ..Default::default()
        },
    )
    .unwrap();
    let domain = Domain(id);
    let defaults = |op: &str, args: &[&str]| {
        let result = Command::new("defaults")
            .args([op, &domain.0, "exact.state.n"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        result.stdout
    };
    defaults("write", &["-string", "7"]);
    let report = root.join("report.json");
    let error = root.join("stderr");
    let run = |args: &[&str], press: bool, expected: Result<&str, &str>| {
        fs::write(&report, b"previous").unwrap();
        let mut cmd = Command::new(&product.executable);
        cmd.current_dir(root)
            .arg("--exact-background")
            .args(args)
            .stderr(fs::File::create(&error).unwrap());
        if expected.is_ok() {
            cmd.arg("--exact-exit-after-probe");
        }
        if press {
            cmd.args(["--exact-script", "press:inc"]);
        }
        let status = run_probe_command(&product.executable, &mut cmd);
        let diagnostic = fs::read_to_string(&error).unwrap();
        let bytes = fs::read(&report).unwrap();
        match expected {
            Ok(text) => {
                assert!(status.success(), "{diagnostic}");
                let scene = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(probe_texts(&scene), [text], "{args:?}");
            }
            Err(reason) => {
                assert_eq!(status.code(), Some(1), "{diagnostic}");
                assert!(diagnostic.contains(reason), "{diagnostic}");
                assert_eq!(bytes, b"previous");
            }
        }
    };
    let settings = "--exact-settings-dir";
    let probe = "--exact-probe";
    let in_dir =
        |dir, press, expected| run(&[probe, "report.json", settings, dir], press, expected);
    in_dir("A", true, Ok("Count 1"));
    in_dir("B", false, Ok("Count 0"));
    in_dir("A", false, Ok("Count 1"));
    run(&[probe, "report.json"], false, Ok("Count 7"));
    in_dir("app.json", true, Err(settings));
    assert_eq!(defaults("read", &[]), b"7\n");
    run(&[probe, "report.json", settings], true, Err(settings));
    run(&[settings, "A"], true, Err(probe));
    let slot = fs::read_dir(root.join("A"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read(&slot).unwrap(), b"1");
    in_dir("A", true, Ok("Count 0"));
    assert!(!slot.exists());
    in_dir("A", false, Ok("Count 0"));
    let mut value = vec![b'1'];
    value.resize(256 * 1024, b' ');
    fs::write(&slot, &value).unwrap();
    in_dir("A", false, Ok("Count 1"));
    value.push(b' ');
    fs::write(&slot, value).unwrap();
    in_dir("A", false, Ok("Count 0"));
    fs::remove_file(&slot).unwrap();
    std::os::unix::fs::symlink(root.join("app.json"), &slot).unwrap();
    in_dir("A", true, Err("read"));
    assert!(slot.is_symlink());

    let locked = root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    in_dir("locked", true, Err("save"));
    assert_eq!(defaults("read", &[]), b"7\n");
}

#[test]
#[ignore = "packages a release app whose engine runs on a worker thread"]
fn seeded_worker_probe_misses_text_a_person_cannot_type() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.workertype","name":"WorkerType"}}"#,
    )
    .unwrap();
    let source = r#"component App:
  state query = ""
  state sent = 0
  state blurs = 0
  state day = "2026-01-01"
  state clock = "10:00"
  state reminder = ""
  state rows = range(40)
  action leave:
    blurs = blurs + 1
  action edit(value: string):
    query = value
  action send:
    sent = sent + 1
  view:
    column width="100%" height="100%":
      input value=query input=edit submit=send blur=leave maxlength=2 aria-label="Query" testId="query" width=120 height=24
      input value=query input=edit submit=send aria-label="Locked" testId="locked" disabled=true width=120 height=24
      input value=query input=edit aria-label="Fixed" testId="fixed" readonly=true width=120 height=24
      column inert=true:
        input value=query input=edit submit=send aria-label="Inert" testId="inert" width=120 height=24
      input value=query aria-label="Shown" testId="shown" width=120 height=24
      input aria-label="Free" testId="free" width=120 height=24
      input value=query submit=send pointer-events="none" aria-label="Ghost" testId="ghost" width=120 height=24
      input type="date" bind=day min="2026-01-01" max="2026-12-31" aria-label="Day" testId="day"
      input type="time" bind=clock min="09:00" max="17:00" aria-label="Clock" testId="clock"
      input type="datetime-local" bind=reminder min="2027-01-08T23:30" max="2027-01-09T01:00" aria-label="Reminder" testId="reminder"
      input type="date" bind=day readonly=true aria-label="Fixed day" testId="fixed-day"
      input type="time" bind=clock readonly=true aria-label="Fixed clock" testId="fixed-clock"
      text `echo:${query}` testId="echo"
      text `Sent ${sent}` testId="sent"
      text `Blurs ${blurs}` testId="blurs"
      list virtualized=true width="100%" height=200:
        for i in rows key=i:
          row width="100%" height=40:
            text `Row ${i}`
"#;
    fs::write(app.join("app.contract"), source).unwrap();
    let plan = contract::compile(source).unwrap();
    let config = exact_macos::MacosAppConfig::load(app).unwrap();
    assert!(exact_macos::build::select_for_plan(&plan, &config, true).worker_engine);
    let built = build_app(
        app,
        &release_in(workspace_root().join("target/macos-worker-type")),
    )
    .unwrap();
    let run = |script: &str| {
        run_with_probe_and_script(&built.executable, &app.join("report"), Some(script))
    };

    // A worker post does not report these refusals, so the host checks each target.
    let refused = check_refusals(
        run,
        &[
            "type:locked:blocked",
            "type:fixed:blocked",
            "type:inert:blocked",
            "type:shown:blocked",
            "type:free:blocked",
            "type:echo:blocked",
        ],
    );
    assert!(probe_texts(&refused).contains(&"echo:"), "{refused}");

    let typed = run("type:locked:blocked;type:query:ok;type:query:ok");
    assert_eq!(
        typed["script"]["missed"],
        serde_json::json!(["type:locked:blocked"]),
        "{typed}"
    );
    assert_eq!(typed["script"]["steps"], 2, "{typed}");
    assert!(probe_texts(&typed).contains(&"echo:ok"), "{typed}");

    // A step enters what a paste would: `maxlength` cuts the rest.
    let cut = run("type:query:okay");
    assert_eq!(cut["script"]["steps"], 1, "{cut}");
    assert!(probe_texts(&cut).contains(&"echo:ok"), "{cut}");

    let left = run("focus:query;blur:locked;blur:echo;type:query:ok;blur:query;blur:query");
    check_focus(&left, "", 3, &["blur:locked", "blur:echo", "blur:query"]);
    assert!(probe_texts(&left).contains(&"Blurs 1"), "{left}");

    // Without a field, nothing here hears a key. In one, only a character is typed.
    let keyed = run("key:o:31;focus:query;key:o:31;key:k:40;key:\u{1b}:53");
    check_focus(&keyed, "query", 3, &["key:o:31", "key:\u{1b}:53"]);
    assert!(probe_texts(&keyed).contains(&"echo:ok"), "{keyed}");
    let reason = keyed["script"]["reasons"][1]["reason"].as_str().unwrap();
    assert!(reason.contains("write type:<testId>:<text>"), "{keyed}");

    let invalid = [
        "type:day:garbage",
        "type:day:2026-02-30",
        "type:day:2025-12-31",
        "type:day:2027-01-01",
        "type:clock:24:00",
        "type:clock:08:59",
        "type:clock:17:01",
        "type:reminder:2027-01-08T00:30",
        "type:fixed-day:2026-03-04",
        "type:fixed-clock:11:00",
    ];
    let refused = check_refusals(run, &invalid);
    for value in ["2026-01-01", "10:00"] {
        assert!(probe_texts(&refused).contains(&value), "{refused}");
    }
    let dated = run(
        "type:day:2026-03-04;type:day:garbage;type:clock:17:00;type:reminder:2027-01-09T00:30;type:query:ok",
    );
    assert_eq!(
        dated["script"]["missed"],
        serde_json::json!(["type:day:garbage"]),
        "{dated}"
    );
    assert_eq!(dated["script"]["steps"], 4, "{dated}");
    for value in ["2026-03-04", "17:00", "2027-01-09T00:30", "echo:ok"] {
        assert!(probe_texts(&dated).contains(&value), "{dated}");
    }

    // The host checks for an enabled handler before the worker accepts the post.
    let refusals = [
        "submit:locked",
        "submit:inert",
        "submit:ghost",
        "submit:shown",
        "submit:echo",
    ];
    let sent = run(&format!("{};submit:query", refusals.join(";")));
    assert_eq!(
        sent["script"]["missed"],
        serde_json::json!(refusals),
        "{sent}"
    );
    assert_eq!(sent["script"]["steps"], 1, "{sent}");
    assert!(probe_texts(&sent).contains(&"Sent 1"), "{sent}");
}

#[test]
#[ignore = "drives a packaged AppKit alert whose cancel handler keeps it open"]
fn seeded_probe_misses_a_close_request_no_open_dialog_receives() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.probeclose","name":"ProbeClose"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"component App:
  state cancels = 0
  state closes = 0
  action block:
    cancels = cancels + 1
    preventDefault()
  action closed:
    closes = closes + 1
  view:
    column:
      text "Heading" testId="heading"
      text `cancels:${cancels}|closes:${closes}` testId="state"
      button commandfor="confirm" command="show-modal" testId="open":
        text "Open"
      button commandfor="pinned" command="show-modal" testId="open-pinned":
        text "Open pinned"
      button commandfor="note" command="show-modal" testId="open-note":
        text "Open note"
      dialog id="confirm" role="alertdialog" aria-label="Discard?" cancel=block close=closed testId="confirm":
        text "Unsaved work."
        button commandfor="confirm" command="close" testId="done":
          text "Done"
      dialog id="pinned" aria-label="Pinned" closedby="none" cancel=block close=closed testId="pinned":
        text "Pinned."
        button commandfor="pinned" command="close":
          text "OK"
      dialog id="note" aria-label="Note" close=closed testId="note":
        text "Note."
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-probe-close");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let run = |script: &str| {
        run_with_probe_and_script(&host.executable, &app.join("report"), Some(script))
    };
    let state = |probe: &serde_json::Value, expected: &str| {
        assert!(probe_texts(probe).contains(&expected), "{probe}");
    };

    // Neither a label nor a closed dialog can receive the request.
    let refused = run("request-close:heading;request-close:confirm;request-close:absent");
    assert_eq!(
        refused["script"]["missed"],
        serde_json::json!([
            "request-close:heading",
            "request-close:confirm",
            "request-close:absent"
        ]),
        "{refused}"
    );
    assert_eq!(refused["script"]["steps"], 0, "{refused}");
    state(&refused, "cancels:0|closes:0");

    // An open dialog that refuses to close still received the request.
    let guarded =
        run("request-close:heading;press:open;request-close:confirm;request-close:confirm");
    assert_eq!(
        guarded["script"]["missed"],
        serde_json::json!(["request-close:heading"]),
        "{guarded}"
    );
    assert_eq!(guarded["script"]["steps"], 3, "{guarded}");
    assert_eq!(guarded["dialogs_open"], 1, "{guarded}");
    state(&guarded, "cancels:2|closes:0");

    // A dialog with `closedby="none"` takes no close request.
    let pinned = run("press:open-pinned;request-close:pinned");
    assert_eq!(
        pinned["script"]["missed"],
        serde_json::json!(["request-close:pinned"]),
        "{pinned}"
    );
    assert_eq!(pinned["script"]["steps"], 1, "{pinned}");
    assert_eq!(pinned["dialogs_open"], 1, "{pinned}");
    state(&pinned, "cancels:0|closes:0");

    // Without a `cancel` handler the request closes the dialog.
    let allowed = run("press:open-note;request-close:note");
    assert_eq!(
        allowed["script"]["missed"],
        serde_json::json!([]),
        "{allowed}"
    );
    assert_eq!(allowed["script"]["steps"], 2, "{allowed}");
    assert_eq!(allowed["dialogs_open"], 0, "{allowed}");
    state(&allowed, "cancels:0|closes:1");

    // An explicit close still dismisses the guarded dialog, which then refuses requests.
    let closed = run("press:open;request-close:confirm;press:done;request-close:confirm");
    assert_eq!(
        closed["script"]["missed"],
        serde_json::json!(["request-close:confirm"]),
        "{closed}"
    );
    assert_eq!(closed["script"]["steps"], 3, "{closed}");
    assert_eq!(closed["dialogs_open"], 0, "{closed}");
    state(&closed, "cancels:1|closes:1");
}

#[test]
#[ignore = "packages AppKit fields whose plans select no scroll view"]
fn probe_submits_a_field_without_a_scroll_view() {
    let dir = tempfile::tempdir().unwrap();
    let out = workspace_root().join("target/macos-field-submit");
    // A title selects native hints without selecting the inputs archive.
    for (name, extra, release) in [
        ("plain", "", true),
        ("hinted", r#" title="Send""#, true),
        ("development", "", false),
    ] {
        let app = dir.path().join(name);
        fs::create_dir(&app).unwrap();
        fs::write(
            app.join("app.json"),
            format!(r#"{{"app":{{"id":"org.example.submit{name}","name":"Submit"}}}}"#),
        )
        .unwrap();
        let source = format!(
            r#"component App:
  state draft = ""
  state count = 0
  action send:
    count = count + 1
  view:
    column:
      input bind=draft submit=send aria-label="Draft" testId="draft"{extra} width=120 height=24
      text `Count ${{count}}`
"#
        );
        fs::write(app.join("app.contract"), &source).unwrap();
        let plan = contract::compile(&source).unwrap();
        let config = exact_macos::MacosAppConfig::load(&app).unwrap();
        let selected = exact_macos::build::select_for_plan(&plan, &config, release);
        assert_eq!(selected.archive_plan.piece, "shown", "{name}");
        let product = build_app(
            &app,
            &MacosBuildOptions {
                release,
                unsigned: true,
                out_dir: Some(out.join(name)),
                ..Default::default()
            },
        )
        .unwrap();
        let probe = run_with_probe_and_script(
            &product.executable,
            &app.join("report.json"),
            Some("type:draft:hi;submit:draft;submit:draft"),
        );
        assert_eq!(
            probe["script"]["missed"],
            serde_json::json!([]),
            "{name} {probe}"
        );
        assert!(probe_texts(&probe).contains(&"Count 2"), "{name} {probe}");
    }
}

#[test]
#[ignore = "drags the elements of a packaged AppKit app in a hidden window"]
fn seeded_probe_drags_an_element_and_reports_a_drag_without_effect() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.probedrag","name":"ProbeDrag"},"host":{"macos":{"window":{"width":600,"height":560,"minWidth":400,"minHeight":500}}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"component App:
  state x = 0
  state y = 0
  state log = ""
  state moves = 0
  state level = 20
  state notes = "one two"
  state rows = ["Ada", "Bo", "Cy", "Di"]
  state drop = "none"
  action shift(dx: number, dy: number):
    x = x + dx
    y = y + dy
  action start:
    log = log + "D"
  action move:
    moves = moves + 1
  action finish:
    log = log + "U"
  action moved(item: string, before: string?):
    drop = `${item} before ${before ?? "end"}`
  view:
    column width="100%" height="100%":
      box testId="dancer" width=60 height=40 pan=shift touch-action="none" translate=`${x}px ${y}px`
      box testId="pad" width=200 height=40 pointerdown=start pointermove=move pointerup=finish
      input type="range" min=0 max=100 step=1 bind=level aria-label="Level" testId="level" width=200 height=24
      textarea bind=notes aria-label="Notes" testId="notes" width=200 height=40
      select bind=drop aria-label="Drop" testId="menu":
        option "None" value="none"
      text "Still" testId="still"
      text `at ${x},${y}`
      text `log ${log} ${moves}`
      text `level ${level}`
      text `drop ${drop}`
      list id="rows" testId="rows" virtualized=true reorderdrop=moved estimated-item-height=40 height=160 width="100%":
        for name in rows key=name:
          row height=40 width="100%":
            column reorderFor="rows" testId=`grip-${name}` touch-action="none" aria-label=`Reorder ${name}` width=34 height=30
            text name
      box testId="below" width=60 height=40 pan=shift translate="0px 900px"
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-probe-drag");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let run = |script: &str| {
        run_with_probe_and_script(&host.executable, &app.join("report"), Some(script))
    };

    let dragged = run("drag:dancer:30,20;drag:pad:20,5;drag:level:60,0;drag:grip-Di:0,-90");
    assert_eq!(dragged["script"]["steps"], 4, "{dragged}");
    let texts = probe_texts(&dragged);
    for text in ["at 30,20", "log DU 12", "drop Di before Bo"] {
        assert!(texts.contains(&text), "no {text}: {dragged}");
    }
    let level = texts.iter().find_map(|text| text.strip_prefix("level "));
    let level: f64 = level.unwrap().parse().unwrap();
    assert!((75.0..90.0).contains(&level), "{dragged}");

    let nothing = "changed nothing";
    let reasons = [
        ("drag:still:30,0", nothing),
        ("drag:notes:60,0", nothing),
        ("drag:dancer:30", "drag:<testId>:<dx>,<dy>"),
        ("drag:absent:1,1", "No element with this testId"),
        ("drag:below:1,1", "out of view"),
        ("drag:menu:0,30", "a menu"),
        ("resize:100:100", "400 by 500"),
    ];
    let refused = check_refusals(run, &reasons.map(|(step, _)| step));
    for (row, (step, reason)) in
        (refused["script"]["reasons"].as_array().unwrap().iter()).zip(reasons)
    {
        let given = row["reason"].as_str().unwrap();
        assert!(given.contains(reason), "{step}: {given}");
    }
    assert_eq!(refused["window_width"], 400, "{refused}");
    assert_eq!(refused["window_height"], 500, "{refused}");

    let [small] = control_replies(
        &host.executable,
        [r#"{"op":"resize","width":100,"height":600}"#],
    );
    assert_eq!(
        small,
        serde_json::json!({"ok": true, "width": 400, "height": 600})
    );
}

#[test]
#[ignore = "changes the scheme of a packaged AppKit app in a hidden window"]
fn a_scheme_step_is_the_setting_that_the_page_reads() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.probescheme","name":"ProbeScheme"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"type Viewport = { prefersColorScheme: string }
component App:
  resource vp = exactViewport() as shape Viewport
  state log = ""
  action note:
    log = `${log} ${vp.prefersColorScheme}`
  view:
    column:
      button "Note" press=note testId="note"
      text `read${log}`
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-probe-scheme");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let noted = |schemes: &[&str]| {
        let step = |name: &&str| format!("scheme:{name};wait:300;press:note");
        let script: Vec<_> = schemes.iter().map(step).collect();
        let probe = app.join("report");
        run_with_probe_and_options(
            &host.executable,
            &probe,
            Some(&script.join(";")),
            &["--exact-appearance", "light"],
        )
    };
    let report = noted(&["dark", "light", "dark", "system"]);
    let texts = probe_texts(&report);
    assert!(texts.contains(&"read dark light dark light"), "{report}");
}

#[test]
#[ignore = "steps through the tabs of a packaged AppKit app in a hidden window"]
fn seeded_probe_takes_the_element_of_the_open_tab() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.probetabs","name":"ProbeTabs"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"routes nav:
  tab first "/" First
  tab second "/second" Second
  notfound render=build

component App:
  action openSecond:
    nav = select(nav, "second")
  view:
    main width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 min-height=0 position="relative":
        outlet
      button "Second" press=openSecond testId="tab-second"

component First:
  state presses = 0
  action add:
    presses = presses + 1
  view:
    column height="100%":
      Page(name="first")
      text "Only here" testId="only"
    button "Another root" press=add testId="root"

component Second:
  view:
    column height="100%":
      Page(name="second")
      column testId="plain-box":
        button "Silent" testId="silent"

component Page(name: string):
  state presses = 0
  state at = 0
  state who = ""
  action moved(x: number, y: number):
    at = y
  action add:
    presses = presses + 1
  view:
    text `${name}: ${presses} presses, ${who} at ${at}`
    for n in range(6) key=n:
      button "Add" press=add testId=`add-${n}`
    button "Gone" press=add testId="gone" display="none"
    input bind=who aria-label="Name" testId="who"
    scroll height=100 testId="main" scroll=moved:
      box height=1000
"#,
    )
    .unwrap();
    let cache = workspace_root().join("target/macos-probe-tabs");
    let host = exact_macos::build::build_or_stamp_dev_host(app, &cache).unwrap();
    let adds: String = (0..6).map(|n| format!("press:add-{n};")).collect();
    let steps = format!(
        "press:tab-second;wait-for:plain-box:25;press:silent;{adds}type:who:Ada;scroll:main:300;scroll-settle:main"
    );
    let hidden = [
        "press:only",
        "hover:only",
        "drag:only:9,9",
        "press:gone",
        "wait-for:only:25",
        "press:root",
        "press:plain-box",
    ];
    let report = run_with_probe_and_script(
        &host.executable,
        &app.join("report"),
        Some(&format!("{steps};{}", hidden.join(";"))),
    );
    assert!(
        probe_texts(&report).contains(&"second: 6 presses, Ada at 300"),
        "{report}"
    );
    assert_eq!(
        report["script"]["missed"],
        serde_json::json!(hidden),
        "{report}"
    );
    let reasons = report["script"]["reasons"].as_array().unwrap();
    for reason in &reasons[..4] {
        let given = reason["reason"].as_str().unwrap();
        assert!(given.contains("out of sight"), "{reason}");
    }

    let [_, pressed, moved, refused] = control_replies(
        &host.executable,
        [
            r#"{"op":"press","testId":"tab-second"}"#,
            r#"{"op":"press","testId":"add-0"}"#,
            r#"{"op":"scroll","testId":"main","offset":200}"#,
            r#"{"op":"press","testId":"only"}"#,
        ],
    );
    assert!(
        pressed.to_string().contains("second: 1 presses"),
        "{pressed}"
    );
    assert!(moved.to_string().contains("at 200"), "{moved}");
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(refused.to_string().contains("out of sight"), "{refused}");
}

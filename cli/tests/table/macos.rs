use super::{android::run_app, finding, finding_sites, run, Files, Verdict};

#[test]
fn text_export_grant_locates_only_callable_text_saves() {
    let source = r#"component App:
  action unused:
    saveFile("draft", text="Draft", suggestedName="Draft.txt")
  action save:
    saveFile("path", "app:/data/tea.tsv", "Tea.tsv")
    saveFile("export", text="Tea", suggestedName="Tea.md")
    saveFile("other", text="Coffee", suggestedName="Coffee.md")
  view:
    button "Export" press=save
"#;
    let files: Files = &[
        ("app.contract", source.as_bytes()),
        (
            "app.json",
            br#"{"app":{"id":"org.example.export","name":"Export"}}"#,
        ),
    ];
    let (mac, _) = run("exact check macos", files);
    let key = "command.saveFile.text";
    assert_eq!(
        finding_sites(&mac, key),
        [("app.contract", 6), ("app.contract", 7)]
    );
    let grant = finding(&mac, key).unwrap();
    let range = grant.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "saveFile");
    assert!(grant.message.contains("fs.write doc:/"));
    assert_eq!(
        finding_sites(&mac, "command.saveFile"),
        [("app.contract", 5)]
    );
    let (ios, _) = run("exact check ios", files);
    assert_eq!(
        finding_sites(&ios, "command.saveFile"),
        [3, 5, 6, 7].map(|line| ("app.contract", line))
    );
}

#[test]
fn seeded_a_mobile_check_locates_a_text_save() {
    let source = br#"component App:
  action save:
    saveFile("export", text="Tea", suggestedName="Tea.md")
  view:
    button "Export" press=save
"#;
    let files: Files = &[
        ("app.contract", source),
        (
            "app.json",
            br#"{"app":{"id":"org.example.export","name":"Export"}}"#,
        ),
    ];
    for check in ["exact check ios", "exact check android"] {
        let (found, _) = run(check, files);
        let sites = finding_sites(&found, "command.saveFile");
        assert_eq!(sites, [("app.contract", 3)], "{check}");
    }
}

#[test]
fn macos_apple_sign_in_plans_require_a_profile() {
    let files: Files = &[
        ("app.json", br#"{"app":{"id":"test.probe","name":"Probe"},"packages":["local/probe"],"grants":["signin.apple"]}"#),
        ("modules/probe/module.contract", b"module:\n  requires signin.apple\n  async read() -> string\n"),
        ("modules/probe/macos/Probe.swift", b""),
        ("app.contract", br#"use read from "local/probe"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#),
    ];
    for flags in [
        "",
        "--release",
        "--release --sign-identity Example",
        "--release --sign-identity Example --notary-profile Local --dmg",
    ] {
        let (plan, dir) = run(&format!("exact build macos --plan {flags}"), files);
        assert_eq!(plan.result["state"], "blocked", "{plan:?}");
        let why = plan.result["blockers"][0].as_str().unwrap();
        assert!(
            why.contains("--unsigned") && why.contains("Developer ID"),
            "{why}"
        );
        assert!(!dir.0.join(".exact/build/macos").exists());
        if cfg!(target_os = "macos") {
            let (build, _) = run(
                &format!("exact build macos --out app.contract {flags}"),
                files,
            );
            assert_eq!(build.findings[0].id, "build.signing-unavailable");
            assert_eq!(build.findings[0].message, why);
            let fix = serde_json::to_value(&build.findings[0].fixes[0]).unwrap();
            let args = fix["action"]["argv"].as_array().unwrap();
            assert!(args.iter().any(|a| a == "--unsigned"));
            assert_eq!(
                args.iter().any(|a| a == "--release"),
                flags.contains("--release")
            );
        }
    }
    let (store, _) = run(
        "exact build macos --release --plan --profile app-store",
        files,
    );
    assert_eq!(store.result["state"], "blocked");
    let blockers = store.result["blockers"].to_string();
    assert!(
        blockers.contains("--installer-identity") && !blockers.contains("--unsigned"),
        "{blockers}"
    );
    let (plan, _) = run("exact build macos --release --plan --sign-identity Example --provisioning-profile Probe.provisionprofile", files);
    assert_eq!(plan.result["state"], "prepared", "{plan:?}");
    assert!(plan.result["entitlements"]
        .as_str()
        .unwrap()
        .contains("com.apple.developer.applesignin"));
    for flags in [
        "--unsigned",
        "--release --unsigned",
        "--release --unsigned --dmg",
    ] {
        let (plan, dir) = run(&format!("exact build macos --plan {flags}"), files);
        assert_eq!(plan.result["state"], "prepared", "{plan:?}");
        let step = plan.result["steps"][0].as_str().unwrap();
        assert!(
            step.contains("embed") && step.contains("provisioning profile"),
            "{step}"
        );
        assert!(plan.result["entitlements"]
            .as_str()
            .unwrap()
            .contains("com.apple.developer.applesignin"));
        assert!(!dir.0.join(".exact/build/macos").exists());
    }
    let mut unused = files.to_vec();
    unused.last_mut().unwrap().1 = b"component App:\n  view:\n    text \"Hello\"\n";
    unused[0].1 = br#"{"app":{"id":"test.probe","name":"Probe"},"packages":["local/probe"],"grants":["signin.apple"],"host":{"macos":{"resources":[{"from":"missing.txt","to":"Resources/hello.txt"}]}}}"#;
    let (plan, _) = run("exact build macos --plan", &unused);
    assert_eq!(plan.result["state"], "prepared");
    assert!(plan.result.get("entitlements").is_none());
    assert!(plan.result.get("steps").is_none());
}

#[test]
fn macos_passkey_plans_require_an_external_profile() {
    let files = super::ios::ACCOUNT;
    let (plan, _) = run("exact build macos --plan --release", files);
    assert_eq!(plan.result["state"], "blocked", "{plan:?}");
    let why = plan.result["blockers"][0].as_str().unwrap();
    assert!(
        why.contains("passkeys") && why.contains("--unsigned"),
        "{why}"
    );
    let (plan, _) = run("exact build macos --plan --unsigned", files);
    assert_eq!(plan.result["state"], "prepared", "{plan:?}");
    assert!(plan.result["steps"][0]
        .as_str()
        .unwrap()
        .contains("every entitlement"));
    let xml = plan.result["entitlements"].as_str().unwrap();
    assert_eq!(xml.matches("<key>").count(), 1);
    assert!(xml.contains("<key>com.apple.developer.associated-domains</key><array><string>webcredentials:example.org</string></array>"));
}

#[test]
fn alert_checkbox_has_a_targeted_plain_dialog_remedy() {
    let app = r#"component App:
  state suppress = false
  action archive:
    suppress = false
  view:
    dialog id="ask" role="alertdialog" aria-label="Archive?":
      input type="checkbox" bind=suppress aria-label="Do not ask again"
      button "Archive" press=archive command="close" commandfor="ask"
      button "Cancel" command="close" commandfor="ask"
"#;
    let manifest = br#"{"name":"Archive","app":{"id":"org.example.archive","name":"Archive"}}"#;
    for host in ["macos", "web", "ios", "android", "windows", "linux"] {
        let check = |source: &str| {
            let files: Files = &[("app.json", manifest), ("app.contract", source.as_bytes())];
            run(&format!("exact check {host}"), files).0
        };
        let out = check(app);
        if matches!(host, "macos" | "web") {
            assert_eq!(out.verdict, Verdict::Pass, "{host} {:?}", out.findings);
        } else {
            let error = finding(&out, "[lower-alertdialog]").unwrap();
            assert_eq!(error.range.as_ref().unwrap().line, 7);
            assert!(error.message.contains("checkbox") && error.message.contains("plain `dialog`"));
            let mut plain = app.replace(" role=\"alertdialog\"", "");
            if host == "ios" {
                assert!(error.message.contains("`switch`"));
                plain = plain.replace(" bind=", " switch bind=");
            }
            let repaired = check(&plain);
            assert_eq!(
                repaired.verdict,
                Verdict::Pass,
                "{host} {:?}",
                repaired.findings
            );
        }
    }
}

#[test]
fn ios_refuses_find_without_a_document() {
    let source = br#"component App:
  state target = "chapter"
  action search:
    openFind(target)
  view:
    button "Find" press=search
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source)]);
    assert_eq!(out.exit_code, 1);
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("`openFind` needs an `iframe`")),
        "{:?}",
        out.findings
    );
}

#[test]
fn open_find_requires_the_target_editor_to_opt_in() {
    let source = r#"component App:
  state note = ""
  action search:
    openFind("body")
  view:
    column:
      button "Find" press=search
      textarea id="other" aria-label="Other" -exact-find=true
      textarea id="body" aria-label="Body" bind=note -exact-find=true
"#;
    for host in ["ios", "macos"] {
        let check = |page: &str| {
            run(
                &format!("exact check {host}"),
                &[("app.contract", page.as_bytes())],
            )
            .0
        };
        let out = check(source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let out =
            check(&source.replace("bind=note -exact-find=true", "bind=note -exact-find=false"));
        assert_eq!(out.exit_code, 1);
        assert!(out
            .findings
            .iter()
            .any(|f| f.message.contains("openFind") && f.message.contains("-exact-find=true")));
    }
}

#[test]
fn ios_and_macos_open_find_in_a_document() {
    let source = r#"component App:
  action search():
    openFind("chapter")
  view:
    column:
      button "Find" press=search
      iframe "data:text/html,Hello" id="chapter" sandbox="" height=300
"#;
    let files: Files = &[
        ("app.contract", source.as_bytes()),
        (
            "app.json",
            br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#,
        ),
    ];
    for host in ["ios", "macos"] {
        let (out, _) = run(&format!("exact check {host} --strict"), files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    // The web takes no `data:` address.
    let page = source.replace("data:text/html,Hello", "https://example.org/chapter");
    let files: Files = &[("app.contract", page.as_bytes()), files[1]];
    for host in ["web", "android", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(out.exit_code, 1, "{host}");
        let named = out.findings.iter().any(|f| f.message.contains("openFind"));
        assert!(named, "{host}: {:?}", out.findings);
        if matches!(host, "android" | "linux") {
            let refusal = finding(&out, "command.openFind").unwrap();
            assert!(refusal.message.contains("iOS and macOS"), "{refusal:?}");
        }
    }
}

#[test]
fn ios_and_macos_open_a_document_at_a_place_and_report_the_next() {
    let source = r#"component App:
  state place = 0
  action moved(left: number, top: number):
    place = top
  view:
    column:
      text `${place}`
      iframe "data:text/html,Hello" sandbox="" PLACE height=300
"#;
    let manifest = br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#;
    for (place, word) in [("scrollTop=place", "scrolltop"), ("scroll=moved", "scroll")] {
        let app = source.replace("PLACE", place);
        let page = app.replace("data:text/html,Hello", "https://example.org/chapter");
        for host in ["ios", "macos"] {
            let (out, _) = run(
                &format!("exact check {host} --strict"),
                &[("app.contract", app.as_bytes()), ("app.json", manifest)],
            );
            assert_eq!(out.exit_code, 0, "{host}: {place}: {:?}", out.findings);
        }
        for host in ["web", "ios", "android", "linux", "windows"] {
            let (out, _) = run(
                &format!("exact check {host}"),
                &[("app.contract", page.as_bytes()), ("app.json", manifest)],
            );
            assert_eq!(out.exit_code, 1, "{host}: {place}");
            // No web page works on iOS yet.
            let word = if host == "ios" { "iframe" } else { word };
            let named = |f: &exact_diag::Diagnostic| f.message.to_lowercase().contains(word);
            assert!(out.findings.iter().any(named), "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn readers_size_local_documents_with_scripts_off() {
    let source = br#"component App
  view
    scroll height="100%"
      iframe src="data:text/html,<p>Message</p>" sandbox="" width="100%" frame-sizing="content-height" max-height=240
      iframe "/chapter.html" sandbox="" frame-sizing="auto"
"#;
    let files: Files = &[
        ("app.contract", source),
        ("chapter.html", b"<p>Chapter</p>"),
        (
            "app.json",
            br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#,
        ),
    ];
    for host in ["ios", "macos", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host} --strict"), files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn ios_and_macos_keep_a_document_clear_of_a_bar_over_it() {
    let source = r#"component App:
  state bar = 80
  action collapse:
    bar = 34
  view:
    column:
      iframe "data:text/html,Hello" sandbox="" title="Chapter" height=300 scroll-padding-bottom=bar
      button "Collapse" press=collapse
"#;
    let page = source.replace("data:text/html,Hello", "https://example.org/chapter");
    let manifest = br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#;
    for (host, source, exit) in [
        ("macos --strict", source, 0),
        ("ios", source, 0),
        ("android", source, 1),
        ("linux", source, 1),
        ("windows", source, 1),
        ("web", &page, 1),
    ] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes()), ("app.json", manifest)],
        );
        assert_eq!(out.exit_code, exit, "{host}: {:?}", out.findings);
        let named = |f: &exact_diag::Diagnostic| f.message.contains("Remove `scroll-padding");
        assert_eq!(
            out.findings.iter().any(named),
            exit == 1,
            "{host}: {:?}",
            out.findings
        );
    }
}

#[test]
fn only_macos_says_that_a_document_lost_its_process() {
    let source = br#"component App:
  state broken = false
  action lost(e: FrameNavigation):
    broken = true
  action retry:
    reload("chapter")
  view:
    column:
      iframe "data:text/html,Hello" id="chapter" sandbox="" height=300 navigateerror=lost
      if broken:
        button "Retry" press=retry
"#;
    let files: Files = &[
        ("app.contract", source),
        (
            "app.json",
            br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#,
        ),
    ];
    let (out, _) = run("exact check macos --strict", files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    for host in ["ios", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(out.exit_code, 1, "{host}");
        let named = |f: &exact_diag::Diagnostic| f.message.contains("navigateerror");
        assert!(out.findings.iter().any(named), "{host}: {:?}", out.findings);
    }
}

#[test]
fn only_the_web_and_android_fit_a_web_page() {
    let source = r#"component App:
  state count = 0
  action pick(e: MouseEvent):
    count = e.detail
  view:
    column:
      iframe src="https://preview.example/message" sandbox="" frame-sizing="content-height"
      iframe src="https://preview.example/message" sandbox="" frame-sizing="auto"
      dialog aria-label="Message":
        ::backdrop:
          background-color="red"
        button "Open" press=pick
"#;
    let files: Files = &[
        ("app.contract", source.as_bytes()),
        (
            "app.json",
            br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#,
        ),
    ];
    let (web, _) = run("exact check web --strict", files);
    assert_eq!(web.exit_code, 0, "{:?}", web.findings);
    for host in ["macos", "ios", "android", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(out.exit_code, i32::from(host != "android"), "{host}");
        // The desktops measure a document of the app alone.
        let fits =
            |f: &&exact_diag::Diagnostic| f.message.contains("only from a document of the app");
        let refused = out.findings.iter().filter(fits).count();
        let desktop = matches!(host, "linux" | "windows");
        assert_eq!(refused, usize::from(desktop), "{host} {:?}", out.findings);
        let backdrop = |e: &exact_diag::Diagnostic| e.message.contains("::backdrop");
        assert!(!out.findings.iter().any(backdrop), "{host}");
        assert!(finding(&out, "[mouse-detail-target]").is_none());
    }
}

#[test]
fn check_says_what_each_host_leaves_out_of_a_backdrop() {
    let source = r#"component App:
  view:
    dialog aria-label="Message":
      ::backdrop:
        background-color="light-dark(#00000066, #00000099)"
        backdrop-filter="blur(8px)"
      text "Sent"
"#;
    let files: Files = &[
        ("app.contract", source.as_bytes()),
        (
            "app.json",
            br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#,
        ),
    ];
    for (host, line) in [
        ("linux", Some(6)),
        ("windows", None),
        ("ios", Some(5)),
        ("macos", Some(5)),
        ("android", None),
    ] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let note = |f: &&exact_diag::Diagnostic| f.message.contains("::backdrop");
        let note = out.findings.iter().find(note);
        assert_eq!(note.map(|f| f.range.as_ref().unwrap().line), line, "{host}");
    }
}

fn check_focus(host: &str, source: &str) -> super::Envelope {
    run(
        &format!("exact check {host}"),
        &[
            ("app.contract", source.as_bytes()),
            (
                "app.json",
                br#"{"app":{"id":"org.example.panes","name":"Panes"}}"#,
            ),
        ],
    )
    .0
}

#[test]
fn pane_focus_requires_non_editor_events() {
    let app = r#"component App:
  state active = ""
  action enter(paneId: string):
    active = paneId
  view:
    column:
      Pane(paneId="folder", enter=enter)
      Pane(paneId="note", enter=enter)
      text active

component Pane(paneId: string, enter: action(string)):
  view:
    column focusin=enter(paneId) focusout=enter(""):
      button "Open" tabindex=0
"#;
    for host in ["web", "macos", "ios"] {
        let out = check_focus(host, app);
        assert_eq!(out.verdict, Verdict::Pass, "{host} {:?}", out.findings);
    }
    let field = app.replace("button \"Open\" tabindex=0", "input aria-label=\"Filter\"");
    let mixed = app.replace(
        "button \"Open\" tabindex=0",
        "input aria-label=\"Filter\"\n      button \"Submit\"",
    );
    for host in ["android", "linux", "windows"] {
        let out = check_focus(host, app);
        for name in ["focusin", "focusout"] {
            assert!(
                out.findings.iter().any(|f| f.message.contains(name)
                    && f.message.contains("press")
                    && f.range.as_ref().is_some_and(|r| r.line == 13)),
                "{host} {:?}",
                out.findings
            );
        }
    }
    for host in ["ios", "android", "linux"] {
        for form in [&field, &mixed] {
            let out = check_focus(host, form);
            assert_eq!(out.verdict, Verdict::Pass, "{host} {:?}", out.findings);
        }
    }
}

#[test]
fn focus_within_requires_a_host_that_knows_both_elements() {
    let source = r#"component App
  state open = true
  action left(e: FocusEvent)
    if !e.within
      open = false
  view
    column focusout=left
      input aria-label="Search"
"#;
    let compare = source
        .replace("state open = true", "state last: FocusEvent? = none")
        .replace("!e.within", "last != some(e)")
        .replace("open = false", "last = some(e)");
    for host in ["web", "ios", "macos", "android", "linux"] {
        for source in [source, &compare] {
            let out = check_focus(host, source);
            assert_eq!(out.verdict, Verdict::Pass, "{host} {:?}", out.findings);
        }
    }
    let out = check_focus("windows", source);
    let error = finding(&out, "[focus-within-target]").unwrap();
    let range = error.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "within");
    assert!(error
        .message
        .contains("target web, iOS, macOS, Android or Linux"));
}

#[test]
fn a_character_range_requires_a_host_that_measures_text() {
    let source = r#"component App
  state start = 0
  action inspect(e: PointerEvent)
    start = e.characterRange?.start ?? -1
  view
    text "Some text" contextmenu=inspect
"#;
    for host in ["web", "macos", "ios"] {
        let out = check_focus(host, source);
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    }
    let plain = source.replace("e.characterRange?.start ?? -1", "e.offsetX");
    for host in ["android", "linux", "windows"] {
        let out = check_focus(host, source);
        let error = finding(&out, "[character-range-target]").unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(&source[range.start..range.end], "characterRange");
        let out = check_focus(host, &plain);
        assert!(finding(&out, "[character-range-target]").is_none());
    }
}

#[test]
fn android_sends_optional_pointer_fields_on_hover() {
    let source = r#"component App:
  state seen = ""
  action over(inside: bool, e: PointerEvent):
    seen = e.target
  action down(e: PointerEvent):
    seen = e.pointerType
  view:
    box width=40 height=40 hover=over pointerdown=down
"#;
    let out = check_focus("android", source);
    assert!(finding(&out, "[event-field-target]").is_none());
}

#[test]
fn a_field_of_an_event_requires_a_host_that_sends_it() {
    let app = |record: &str, node: &str, read: &str| {
        let key = if record == "KeyboardEvent" {
            "key: string, "
        } else {
            ""
        };
        format!(
            r#"component App
  state seen = ""
  action hear({key}e: {record})
    seen = `${{{read}}}`
  view
    column
      {node}=hear
      text seen
"#
        )
    };
    let locks = [
        r#"e.getModifierState("CapsLock")"#,
        r#"e.getModifierState("NumLock")"#,
    ];
    let hosts = ["web", "macos", "android", "linux", "ios", "windows"];
    for (record, node, reads) in [
        (
            "KeyboardEvent",
            r#"input id="a" aria-label="A" keydown"#,
            ["e.target", "e.defaultPrevented"].as_slice(),
        ),
        (
            "MouseEvent",
            r#"button "Go" id="go" press"#,
            &["e.target", "e.defaultPrevented", "e.pointerType"],
        ),
        (
            "PointerEvent",
            r#"view id="pad" width=40 height=40 pointerdown"#,
            &[
                "e.target",
                "e.width",
                "e.height",
                "e.movementX",
                "e.movementY",
            ],
        ),
    ] {
        for read in reads.iter().chain(&locks) {
            let source = app(record, node, read);
            for host in hosts {
                let out = check_focus(host, &source);
                assert!(
                    finding(&out, "[event-field-target]").is_none(),
                    "{host} {read}"
                );
            }
        }
        // The four modifiers are fields of every host.
        let source = app(record, node, r#"e.getModifierState("Shift")"#);
        for host in ["ios", "macos", "windows"] {
            assert!(finding(&check_focus(host, &source), "[event-field-target]").is_none());
        }
    }
    let scroll = r#"getModifierState("ScrollLock")"#;
    let node = "box width=40 height=40 pointerdown";
    let source = app("PointerEvent", node, &format!("e.{scroll}"));
    for host in hosts {
        let out = check_focus(host, &source);
        let refused = finding(&out, "[event-field-target]");
        let sends = matches!(host, "web" | "windows" | "android");
        assert_eq!(refused.is_none(), sends, "{host}");
        if let Some(error) = refused {
            let read = format!("PointerEvent.{scroll}");
            assert!(error.message.contains(&read), "{}", error.message);
            let range = error.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], "getModifierState");
        }
    }
    let alert = r#"component App
  state seen = ""
  action hear(e: MouseEvent)
    seen = `${e.pointerType} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")}`
  view
    column
      dialog id="prompt" role="alertdialog" aria-label="Prompt"
        button "Confirm" press=hear commandfor="prompt" command="close"
      button "Ask" commandfor="prompt" command="show-modal"
      text seen
"#;
    for host in ["ios", "android"] {
        let out = check_focus(host, alert);
        let error = finding(&out, "[event-field-target]").unwrap();
        assert!(error.message.contains("native"), "{}", error.message);
    }
    let out = check_focus("windows", alert);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
}

#[test]
fn an_image_load_action_can_read_the_size_on_every_host() {
    let source = r#"component App:
  state size = ""
  action loaded(e: ImageLoadEvent):
    size = `${e.naturalWidth} × ${e.naturalHeight}`
  view:
    column:
      image "https://example.com/dot.png" alt="Dot" width=100 height=100 load=loaded
      text size
"#;
    let plain = source
        .replace("(e: ImageLoadEvent)", "")
        .replace("`${e.naturalWidth} × ${e.naturalHeight}`", r#""loaded""#);
    for host in ["web", "android", "linux", "macos", "ios", "windows"] {
        for app in [source, &plain] {
            let out = check_focus(host, app);
            assert_eq!(out.verdict, Verdict::Pass, "{host} {:?}", out.findings);
        }
    }
    let page = source.replace(
        "image \"https://example.com/dot.png\" alt=",
        "iframe \"https://example.com\" title=",
    );
    let out = check_focus("web", &page);
    let error = finding(&out, "[analyze-handler-arity]").unwrap();
    assert!(
        error.message.contains("declare `action loaded`"),
        "{error:?}"
    );
}

#[test]
fn press_points_and_counts_are_available_on_ordinary_buttons() {
    let app = r#"component App:
  state count = 0
  action pick(e: MouseEvent):
    count = e.offsetX + e.offsetY + e.clientX + e.clientY + e.detail
  view:
    button "Talk" press=pick
"#;
    for host in ["web", "macos", "ios", "android", "linux", "windows"] {
        let out = check_focus(host, app);
        assert_eq!(out.verdict, Verdict::Pass, "{host} {:?}", out.findings);
    }
    let switch = br#"component App:
  state enabled = true
  state x = 0
  action pick(e: MouseEvent):
    x = e.offsetX + e.offsetY + e.detail
  view:
    input type="checkbox" switch bind=enabled press=pick aria-label="Sound"
"#;
    let (out, _) = run("exact check ios", &[("app.contract", switch)]);
    for field in ["offsetX", "offsetY", "detail"] {
        assert!(
            out.findings.iter().any(|f| f.message.contains(field)
                && f.message.contains("switch")
                && f.message.contains("ordinary button")),
            "{field} {:?}",
            out.findings
        );
    }
}

#[test]
fn press_detail_requires_a_pointer_event_on_mobile() {
    let alert = r#"dialog id="prompt" role="alertdialog" aria-label="Prompt":
            button "Confirm" press=pick commandfor="prompt" command="close""#;
    let menu = r#"button "Open" popovertarget="options"
          column id="options" popover="auto" role="menu":
            button "Item" press=pick popovertarget="options" popovertargetaction="hide""#;
    let header = "header:\n            button \"Header\" press=pick";
    let toolbar = r#"row role="toolbar" toolbarPlacement="bottom":
            button "Toolbar" press=pick"#;
    let glass = r#"button "Glass" appearance="none" backgroundMaterial="glass" press=pick"#;
    let radio = r#"row role="radiogroup" aria-label="Mode":
            for item in ["A", "B"] key=item:
              button role="radio" aria-checked=(item == "A") press=pick:
                text item"#;
    let check = |host, bar, content| {
        let app = format!(
            r#"routes nav:
  home "/"
component App:
  state count = 0
  action pick(e: MouseEvent):
    count = e.detail + e.offsetX
  action coordinate(e: MouseEvent):
    count = e.clientX
  view:
    main navigationKey=`${{top(nav).id}}` navigationBack="":
      for entry in stack(nav) key=entry.id:
        column navigationKey=`${{entry.id}}` navigationBar="{bar}":
          {content}
          button "Talk" press=pick
"#
        );
        run(
            &format!("exact check {host}"),
            &[("app.contract", app.as_bytes())],
        )
        .0
    };
    for (host, content, kind) in [
        ("ios", alert, "alert action"),
        ("android", alert, "alert action"),
        ("ios", menu, "menu action"),
        ("ios", header, "navigation item"),
        ("ios", toolbar, "toolbar item"),
        ("ios", radio, "segmented radio button"),
    ] {
        let out = check(host, "auto", content);
        for id in ["mouse-detail-target", "mouse-offset-target"] {
            assert!(
                out.findings.iter().any(|f| f.message.contains(id)
                    && f.message.contains(kind)
                    && f.message.contains("ordinary button")),
                "{host} {content}: {:?}",
                out.findings
            );
        }
    }
    for (bar, content) in [
        ("none", header),
        ("auto", glass),
        ("auto", &glass.replace("\"glass\"", "\"glass-clear\"")),
        ("auto", &format!("{glass} glassInteractive=false")),
        (
            "auto",
            &radio.replace("row role", r#"row appearance="none" role"#),
        ),
        ("auto", &alert.replace("press=pick", "press=coordinate")),
    ] {
        let out = check("ios", bar, content);
        assert_eq!(out.verdict, Verdict::Pass, "{content}: {:?}", out.findings);
    }
}

#[test]
fn press_detail_requires_a_touch_on_a_native_tab_bar() {
    let tabs = r#"routes nav:
  tab home "/"
  tab saved "/saved"
component App:
  state clicks = 0
  action pick(name: string, e: MouseEvent):
    clicks = e.detail
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="":
      for t in nav.tabs key=t.name:
        column role="tabpanel" id=`panel-${t.name}`:
          for e in t.stack key=e.id:
            column navigationKey=`${e.id}`:
              text e.name
      row role="tablist":
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home"):
          image "symbol:star"
          text "Home"
        button role="tab" aria-controls="panel-saved" aria-selected=(nav.tab == "saved") press=pick("saved"):
          image "symbol:heart"
          text "Saved"
"#;
    let check = |app: &str| run("exact check ios", &[("app.contract", app.as_bytes())]).0;
    let native = check(tabs);
    assert!(
        native
            .findings
            .iter()
            .any(|f| f.message.contains("mouse-detail-target")
                && f.message.contains("tab bar item")
                && f.message.contains("ordinary button")),
        "{:?}",
        native.findings
    );
    let local = check(&tabs.replace("e.detail", "e.offsetX"));
    assert!(local
        .findings
        .iter()
        .any(|f| f.message.contains("MouseEvent.offsetX")
            && f.message.contains("tab bar item")
            && f.message.contains("ordinary button")));
    let coordinates = tabs.replace("e.detail", "e.clientX");
    let text_tabs = r#"      row role="tablist":
        button "One" role="tab" aria-selected=true press=read
        button "Two" role="tab" aria-selected=false press=read
"#;
    for app in [
        tabs.replace("row role", r#"row appearance="none" role"#),
        tabs.replace("row role", r#"row aria-orientation="vertical" role"#),
        coordinates.replace(
            "  view:",
            "  action read(e: MouseEvent):\n    clicks = e.detail\n  view:",
        ) + text_tabs,
        coordinates,
    ] {
        let out = check(&app);
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    }
}

#[test]
fn press_detail_follows_a_forwarded_event_at_each_header() {
    let source = r#"routes nav:
  home "/"
component App:
  state count = 0
  action pick(e: MouseEvent):
    count = e.detail
  view:
    main navigationKey=`${top(nav).id}` navigationBack="":
      for entry in stack(nav) key=entry.id:
        column navigationKey=`${entry.id}` navigationBar="auto":
          header:
            Control(send=pick)
        column navigationKey=`${entry.name}` navigationBar="none":
          header:
            Control(send=pick)

component Control(send: action(MouseEvent)):
  action forward(e: MouseEvent):
    send(e)
  view:
    button "Select" press=forward
"#;
    let check = |app: &str| run("exact check ios", &[("app.contract", app.as_bytes())]).0;
    let inline = check(&source.replace("\"auto\"", "\"none\""));
    assert_eq!(inline.verdict, Verdict::Pass, "{:?}", inline.findings);
    let native = check(source);
    assert!(
        native
            .findings
            .iter()
            .any(|f| f.message.contains("mouse-detail-target")
                && f.message.contains("navigation item")),
        "{:?}",
        native.findings
    );
}

#[test]
fn macos_locates_unpresented_roles_and_field_types_before_packaging() {
    let source = r##"component App:
  state hex = "#7C5CFF"
  action picked(next: string):
    hex = next
  view:
    column role="marquee" aria-label="Steps":
      input type="month" value=hex aria-label="Text color" change=picked
      column role=(hex == "" ? "group" : "marquee"):
        text hex
      input type="file" aria-label="Upload"
      input type="radio" aria-label="Pick"
      input type="datetime-local" min="2027" step="90" aria-label="Start"
      if hex == "":
        input type="file" role="marquee" aria-label="Conditional upload"
      input type="date" min="2026-12-07" step="7" aria-label="Week starting"
      input type="time" min="08:00" step="900" aria-label="Reminder"
      input type="date" step="1.5" aria-label="Invalid interval"
"##;
    let files: Files = &[("app.contract", source.as_bytes())];
    let (check, _) = run("exact check macos --strict", files);
    let keys = [
        ("host.macos.unpresented-role.marquee", &[6, 8, 14][..]),
        ("host.macos.unpresented-field.month", &[7][..]),
        ("host.macos.unpresented-control.radio", &[11][..]),
        ("host.macos.time-precision", &[12][..]),
        ("host.macos.time-step", &[12][..]),
        ("host.macos.date-step", &[17][..]),
    ];
    assert_eq!(check.exit_code, 1, "{check:?}");
    for (key, lines) in keys {
        let expected: Vec<_> = lines.iter().map(|&line| ("app.contract", line)).collect();
        assert_eq!(finding_sites(&check, key), expected);
        let diagnostic = finding(&check, key).unwrap();
        assert!(diagnostic.expected.is_some());
        if let Some(word) = key.strip_prefix("host.macos.unpresented-control.") {
            assert_eq!(
                diagnostic.message,
                format!("AppKit cannot present input type={word:?}")
            );
        }
    }
    if cfg!(target_os = "macos") {
        let (build, scratch) = run("exact build macos --unsigned", files);
        assert_eq!(build.exit_code, 1, "{build:?}");
        for (key, _) in keys {
            let actual = finding(&build, key).unwrap();
            let expected = finding(&check, key).unwrap();
            assert_eq!(actual.range, expected.range);
            assert_eq!(actual.related, expected.related);
            assert_eq!(actual.message, expected.message);
            assert_eq!(actual.expected, expected.expected);
        }
        assert!(!scratch.0.join(".exact/build/macos").exists());
    }
    assert!(finding(&check, "host.macos.unpresented-control.file").is_none());
    let shown = source
        .replace("marquee", "group")
        .replace("type=\"radio\"", "type=\"date\"")
        .replace(" min=\"2027\" step=\"90\"", "")
        .replace(" step=\"1.5\"", "");
    for ty in ["text", "email", "password", "color"] {
        let app = shown.replace("type=\"month\"", &format!("type=\"{ty}\""));
        let (out, _) = run(
            "exact check macos --strict",
            &[("app.contract", app.as_bytes())],
        );
        assert_eq!(out.exit_code, 0, "{ty}: {:?}", out.findings);
    }
}

#[test]
fn macos_check_and_build_locate_the_vector_catalogue_refusal() {
    let bound_points = r#"component App:
  state pts = "0,0 4,4"
  view:
    svg(width=24, height=24):
      polyline(points=pts)
"#;
    let key = "host.macos.vector";
    let check = |command: &str, text: &str, token: &str, repair: &str| {
        let (out, scratch) = run(command, &[("app.contract", text.as_bytes())]);
        assert_ne!(out.exit_code, 0, "{command}");
        let issue = finding(&out, key).unwrap_or_else(|| panic!("{command}: {:?}", out.findings));
        let span = issue.range.as_ref().unwrap();
        assert_eq!(span.line, 5);
        assert_eq!(
            span.column,
            if token == "stroke-miterlimit" { 16 } else { 7 }
        );
        assert_eq!(&text[span.start..span.end], token);
        let fix = issue.expected.as_deref().unwrap();
        assert!(
            fix.contains(repair) && issue.message.contains(fix),
            "{issue:?}"
        );
        let rendered = exact_cli::render::envelope(&out);
        assert!(rendered.contains(&issue.message), "{rendered}");
        assert_eq!(exact_diag::render(issue).matches(fix).count(), 1);
        assert!(!scratch.0.join(".exact/build/macos").exists());
    };
    let bound_path = r#"component App:
  state d = "M0 0L4 4"
  view:
    svg(width=24, height=24):
      path(d=d)
"#;
    let invalid = bound_path.replace("d=d", r#"d="M0 0Lbroken""#);
    let command = "exact check macos --strict";
    let check_refusals = |cmd| {
        let refused = bound_points.replace(
            "points=pts",
            r#"stroke-miterlimit=(pts == "" ? 3 : 4), points=pts"#,
        );
        check(cmd, &refused, "stroke-miterlimit", "Write a literal number");
        check(cmd, &invalid, "path", "Correct the path data");
    };
    check_refusals(command);
    if cfg!(target_os = "macos") {
        check_refusals("exact build macos --unsigned");
    }
    let literal = bound_path.replace("d=d", r#"d="M0 0L4 4", stroke=(d == "" ? "red" : "blue")"#);
    for (host, text) in [
        (command, bound_path),
        (command, bound_points),
        (command, literal.as_str()),
        ("exact check ios", bound_path),
    ] {
        let (out, _) = run(host, &[("app.contract", text.as_bytes())]);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn macos_window_dimensions_are_manifest_findings() {
    for (width, height) in [(300, 300), (400, 200)] {
        let manifest = serde_json::json!({
            "app": {"id": "org.example.small", "name": "Probe"},
            "host": {"macos": {"window": {"width": width, "height": height}}}
        })
        .to_string();
        let files: Files = &[
            ("app.json", manifest.as_bytes()),
            (
                "app.contract",
                b"component App:\n  view:\n    text \"One\"\n",
            ),
        ];
        let (check, _) = run("exact check macos", files);
        assert_eq!(check.verdict, Verdict::Findings, "{check:?}");
        assert_eq!(check.exit_code, 1);
        assert_eq!(check.findings[0].id, "check.finding");
        let message = &check.findings[0].message;
        assert!(
            message.contains("host.macos.window minWidth/minHeight"),
            "{message}"
        );
        assert!(message.contains("fix app.json"));
        if cfg!(target_os = "macos") {
            let (build, scratch) = run("exact build macos --unsigned", files);
            assert_eq!(build.verdict, check.verdict, "{build:?}");
            assert_eq!(build.exit_code, 1);
            assert_eq!(build.findings[0].id, "check.finding");
            assert_eq!(&build.findings[0].message, message);
            assert!(!scratch.0.join(".exact/build/macos").exists());
        }
    }
}

#[test]
fn check_admits_audio_and_video_but_only_video_controls() {
    let app = br#"component App:
  state shown = false
  view:
    column:
      audio src="https://example.org/chapter.mp3" paused=shown playbackRate=1.25
      video src="https://media.example/clip.mp4" controls=shown width=320 height=180
      video src="https://media.example/clip.mp4" controls=false width=320 height=180
"#;
    let files: Files = &[("app.contract", app)];
    let (mac, _) = run("exact check macos", files);
    assert_eq!(mac.verdict, Verdict::Pass, "{:?}", mac.findings);
    let audio =
        b"component App:\n  view:\n    audio \"https://media.example/clip.mp3\" controls=true\n";
    let (refused, _) = run("exact check macos", &[("app.contract", audio)]);
    assert!(
        finding(&refused, "node.Audio").is_some(),
        "{:?}",
        refused.findings
    );
}

#[test]
fn macos_workspace_refusals_locate_the_authored_declaration() {
    let source = include_str!("../../../host/macos/tests/words/app.contract");
    let manifest = include_str!("../../../host/macos/tests/words/app.json");
    let duplicate = source.replace("id=\"last\"", "id=\"reads\"");
    let missing = manifest.replace("\"vocabulary\"", "\"absent\"");
    let wrong = manifest.replace("\"vocabulary\"", "[\"vocabulary\"]");
    let unknown = manifest.replace(
        "\"vocabulary\"",
        "\"vocabulary\", \"sortColumn\": \"absent\"",
    );
    let syntax = source.replace(" key=w.id", "");
    for (code, json, file, token) in [
        (duplicate.as_str(), manifest, "app.contract", "th"),
        (source, &missing, "app.json", "\"absent\""),
        (source, &wrong, "app.json", "[\"vocabulary\"]"),
        (source, &unknown, "app.json", "\"sortColumn\""),
        (syntax.as_str(), manifest, "app.contract", ":"),
    ] {
        let files: Files = &[
            ("app.json", json.as_bytes()),
            ("app.contract", code.as_bytes()),
        ];
        let mut expected = None;
        for cmd in [
            "exact check macos",
            "exact build macos --release --unsigned",
        ] {
            if cmd.contains("build") && !cfg!(target_os = "macos") {
                continue;
            }
            let (out, dir) = run(cmd, files);
            assert_eq!(out.exit_code, 1, "{out:?}");
            let issue = &out.findings[0];
            let span = issue.range.as_ref().unwrap_or_else(|| panic!("{issue:?}"));
            assert_eq!(span.file, file);
            let text = if file == "app.json" { json } else { code };
            assert_eq!(&text[span.start..span.end], token);
            if token == "th" {
                assert_eq!(
                    span.start,
                    duplicate.rfind("th scope=\"col\" id=\"reads\"").unwrap()
                );
            }
            assert_eq!(expected.get_or_insert(span.clone()), span);
            assert!(!dir.0.join(".exact/build/macos").exists());
        }
    }
}

#[test]
fn workspace_type_selection_refusals_name_the_attribute_and_remedy() {
    let files: Files = &[
        (
            "app.json",
            br#"{"name":"Words","app":{"name":"Words","id":"org.example.words"}}"#,
        ),
        (
            "app.contract",
            b"component App:\n  view:\n    button \"Word\" -exact-type-select=\"kyou\"\n",
        ),
    ];
    for host in ["macos", "ios", "android", "linux", "web"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(out.exit_code, 1, "{host}: {:?}", out.findings);
        assert!(
            out.findings
                .iter()
                .any(|d| d.message.contains("-exact-type-select")
                    && (d.message.contains("visible search text")
                        || d.expected
                            .as_deref()
                            .is_some_and(|s| s.contains("visible search text")))),
            "{host}: {:?}",
            out.findings
        );
    }
}

#[test]
fn macos_helper_plans_require_a_signed_direct_release() {
    let files: Files = &[
        ("app.json", br#"{"app":{"id":"org.example.client","name":"Client"},"host":{"macos":{"resources":[{"from":"speech","to":"Helpers/speech"}]}}}"#),
        ("app.contract", br#"component App:
  view:
    column height=40 overflow-y="auto":
      view height=80
"#),
    ];
    let refusal = "host.macos.resources with a helper requires exact build macos --release --profile direct without --unsigned";
    for flags in ["", "--release --unsigned", "--release --profile app-store"] {
        let (plan, _) = run(&format!("exact build macos --plan {flags}"), files);
        assert_eq!(plan.result["state"], "blocked", "{plan:?}");
        assert_eq!(plan.result["blockers"][0], refusal);
    }
    let (plan, _) = run("exact build macos --plan --release --profile direct", files);
    assert_eq!(plan.result["state"], "prepared", "{plan:?}");
    for (command, prefix) in [("exact check macos", ""), ("exact check", "[macos] ")] {
        for flags in [
            "--unsigned",
            "--profile app-store",
            "--release --profile app-store",
        ] {
            let (check, _) = run(&format!("{command} {flags}"), files);
            let messages: Vec<_> = check.findings.iter().map(|d| d.message.as_str()).collect();
            assert_eq!(
                messages,
                [format!("{prefix}{refusal}")],
                "{command} {flags}"
            );
            assert_eq!(check.result["errors"], 1);
        }
    }
}

#[test]
fn selectable_box_needs_a_passive_owner() {
    let source = r#"component App:
  view:
    column padding=24 gap=12 user-select="text":
      text "The first paragraph."
      text "The second paragraph."
"#;
    let focusable = source.replace("column", "column tabindex=0");
    for command in ["exact check macos", "exact check ios"] {
        let check = |app: &str| run(command, &[("app.contract", app.as_bytes())]).0;
        let refused = check(&focusable);
        let error = finding(&refused, "value.style.user_select").unwrap();
        assert_eq!(error.range.as_ref().unwrap().line, 3);
        let remedy = error.expected.as_deref().unwrap();
        assert!(remedy.contains("focus") && remedy.contains("handlers") && remedy.contains("href"));
        let repaired = check(source);
        assert_eq!(repaired.verdict, Verdict::Pass, "{:?}", repaired.findings);
    }
}

#[test]
fn selectable_paragraph_context_menu_is_a_secondary_click_on_macos() {
    let app = r#"component App:
  state target = ""
  state saved = ""
  action aim(id: string):
    target = id
  action save:
    saved = target
  view:
    column:
      text "今日も本を読む。" user-select="text" contextmenu=aim("first") contextPopover="actions"
      column id="actions" popover="auto" role="menu":
        button "Save sentence" press=save popovertarget="actions" popovertargetaction="hide"
      text saved
"#;
    let files: Files = &[("app.contract", app.as_bytes())];
    let mac = run("exact check macos", files).0;
    assert_eq!(mac.verdict, Verdict::Pass, "{:?}", mac.findings);
    let ios = run("exact check ios", files).0;
    let error = finding(&ios, "value.style.user_select").unwrap();
    assert_eq!(error.range.as_ref().unwrap().line, 10);
    for word in ["user-select", "contextmenu", "long press", "macOS", "web"] {
        assert!(error.message.contains(word), "{error:?}");
    }
}

#[test]
fn native_check_warns_when_nothing_scrolls_a_page_of_repeated_rows() {
    let page = |body: &str| {
        format!(
            r#"component App:
  state dishes = ["Soup"]
  action add:
    dishes = dishes.concat(["Pie"])
  view:
    main width="100%" height="100%":
      button "Add" press=add
{body}
"#
        )
    };
    let rows = |open: &str| {
        page(&format!(
            "      {open}:\n        for dish in dishes key=dish:\n          text dish"
        ))
    };
    let warned = |host: &str, source: &str| {
        let out = run_app(&format!("exact check {host}"), source);
        assert_eq!(out.exit_code, 0, "{source}\n{:?}", out.findings);
        let found = out.findings.iter().find(|f| {
            f.id == "check.warning"
                && f.message
                    .contains(r#"`scroll width="100%" height="100%":`"#)
        });
        found.map(|f| f.range.as_ref().unwrap().line)
    };
    for host in ["android", "ios", "macos"] {
        assert_eq!(warned(host, &rows("column gap=8")), Some(8), "{host}");
    }
    assert_eq!(warned("web", &rows("column gap=8")), None);
    let grid = r#"column display="grid" grid-template-columns="1fr 1fr""#;
    assert_eq!(warned("macos", &rows(grid)), Some(8));
    for reached in [
        r#"scroll width="100%" height="100%""#,
        r#"column height=200 overflow="auto""#,
        r#"dialog id="all" aria-label="All dishes""#,
        "row gap=8",
    ] {
        assert_eq!(warned("macos", &rows(reached)), None, "{reached}");
    }
    let constant =
        "      column:\n        for dish in [\"Soup\", \"Pie\"] key=dish:\n          text dish";
    assert_eq!(warned("macos", &page(constant)), None);
    let named = page("      column:\n        for dish in NAMES key=dish:\n          text dish");
    let named = format!("data NAMES: string[] = [\"Soup\", \"Pie\"]\n{named}");
    assert_eq!(warned("macos", &named), None);
    let first =
        |count: u32| rows("column").replace("in dishes", &format!("in dishes.slice(0, {count})"));
    assert_eq!(warned("macos", &first(5)), None);
    assert_eq!(warned("macos", &first(50)), Some(8));
    let layers = "      column:\n        for dish in dishes key=dish:\n          column position=\"absolute\" inset=0:\n            text dish";
    assert_eq!(warned("macos", &page(layers)), None);
    // A row that a component draws is in the page of its caller.
    let through = |open: &str| {
        let calls = format!("      {open}:\n        Dishes(dishes=dishes)");
        let part = "\ncomponent Dishes(dishes: string[]):\n  view:\n    column:\n      for dish in dishes key=dish:\n        text dish\n";
        page(&calls) + part
    };
    assert_eq!(warned("macos", &through("column")), Some(13));
    let scroller = r#"scroll width="100%" height="100%""#;
    assert_eq!(warned("macos", &through(scroller)), None);
}

#[test]
fn native_checks_and_builds_refuse_an_icon_that_cannot_be_decoded() {
    // A 1 by 1 grey PNG whose row starts with `filter`. Its lengths and checksums are right.
    let icon = |filter: u8| {
        let mut file = Vec::new();
        let encoder = png::Encoder::new(&mut file, 1, 1);
        let sum = u16::from(filter) + 1;
        let row = [0x78, 1, 1, 2, 0, 0xfd, 0xff, filter, 0];
        let data = [&row[..], &(2 * sum).to_be_bytes(), &sum.to_be_bytes()].concat();
        let mut writer = encoder.write_header().unwrap();
        writer.write_chunk(png::chunk::IDAT, &data).unwrap();
        drop(writer);
        file
    };
    let icons = r#""icons":[{"src":"assets/icon.png","sizes":"1024x1024"}]"#;
    let findings = |command: &str, icons: &str, png: &[u8]| {
        let manifest = format!(r#"{{"app":{{"id":"org.example.kiln","name":"Kiln"}},{icons}}}"#);
        let files: Files = &[
            (
                "app.contract",
                b"component App\n  view\n    text \"Kiln\"\n",
            ),
            ("app.json", manifest.as_bytes()),
            ("assets/icon.png", png),
        ];
        run(command, files).0.findings
    };
    for host in ["android", "ios", "macos", "web"] {
        for command in [
            format!("exact check {host}"),
            format!("exact build {host} --plan"),
        ] {
            let refused = |png: &[u8]| {
                let mut found = findings(&command, icons, png);
                found.retain(|f| f.message.contains("icon"));
                found
            };
            assert!(refused(&icon(0)).is_empty(), "{command}");
            let found = refused(&icon(253));
            assert_eq!(found.len(), 1, "{command}: {found:?}");
            let id = match command.as_str() {
                "exact check web" => "web.input-invalid",
                _ => "check.finding",
            };
            assert_eq!(found[0].id, id);
            for word in ["app.json", "assets/icon.png", "filter method"] {
                assert!(found[0].message.contains(word), "{command}: {found:?}");
            }
        }
    }
    let alternate = format!(r#""alternate_icons":[{{"name":"Alt",{icons}}}]"#);
    let found = findings("exact build ios --plan", &alternate, &icon(253));
    assert!(found[0].message.contains("filter method"), "{found:?}");
}

#[test]
fn macos_cargo_helper_modes_and_manifest_only_plans() {
    let files: Files = &[
        ("app.json", br#"{"app":{"id":"org.example.client","name":"Client"},"rust":{"module":{"package":"data"}},"host":{"macos":{"resources":[{"bin":"companion","to":"Helpers/mcp"}]}}}"#),
        ("app.contract", b"component App:\n  view:\n    text \"Hello\"\n"),
        ("Cargo.toml", b"[workspace]\n[package]\nname='data'\nversion='0.1.0'\n"),
        ("src/lib.rs", b""),
        ("src/bin/companion.rs", b"fn main() {}"),
    ];
    let manifest = &files[..2];
    for flags in ["", "--release --profile direct"] {
        let (plan, _) = run(&format!("exact build macos --plan {flags}"), manifest);
        assert_eq!(plan.result["state"], "prepared", "{plan:?}");
        let (check, _) = run(&format!("exact check macos {flags}"), files);
        assert_eq!(check.exit_code, 0, "{check:?}");
    }
    let (missing, _) = run("exact check macos", &files[..4]);
    assert!(missing.findings[0].message.contains("companion"));
    for flags in ["--release --unsigned", "--release --profile app-store"] {
        let (plan, _) = run(&format!("exact build macos --plan {flags}"), manifest);
        assert_eq!(plan.result["state"], "blocked", "{plan:?}");
        let (check, _) = run(&format!("exact check macos {flags}"), manifest);
        assert!(check.findings[0].message.contains("resources[].bin"));
        assert_eq!(plan.result["blockers"][0], check.findings[0].message);
    }
    for flags in ["--host-pack absent", "--export-host-pack"] {
        let (plan, _) = run(
            &format!("exact build macos --plan --release {flags}"),
            manifest,
        );
        let reason = &plan.findings[0].message;
        for option in ["resources[].bin", "--host-pack", "--export-host-pack"] {
            assert!(reason.contains(option), "{plan:?}");
        }
    }
    if cfg!(target_os = "macos") {
        let (build, _) = run("exact build macos --release --unsigned", manifest);
        assert_eq!(build.findings[0].id, "check.finding");
    }
}

use super::*;

#[test]
fn field_range_in_an_action() {
    for tag in ["textarea", "input"] {
        let source = format!(
            r#"component App:
  state draft = "😀猫B"
  action choose:
    focus("draft")
    setSelectionRange("draft", 2, 3)
  view:
    column:
      {tag} id="draft" bind=draft aria-label="Draft"
      button "Select word" press=choose
"#
        );
        assert_eq!(
            admit(&plan(&source), &App::default()).unwrap(),
            Runner::Standard
        );
        let answer = source.replace("2, 3)", "2, 3, then=selected)\n  action selected(outcome: string, start: number, end: number):\n    draft = outcome");
        let refusal = refused(&plan(&answer));
        assert!(
            refusal.contains("setSelectionRange") && refusal.contains("then="),
            "{refusal}"
        );
    }
}

#[test]
fn a_range_replacement_in_an_action() {
    for (tag, arguments) in [
        ("textarea", ""),
        ("input", ", 1, 2"),
        ("input type=\"password\"", ", 1, 2, \"end\""),
    ] {
        let source = format!(
            r#"component App:
  state draft = "a🦊b"
  action insert:
    setRangeText("draft", "🙂"{arguments})
  view:
    column:
      {tag} id="draft" bind=draft aria-label="Draft"
      button "Insert" press=insert
"#
        );
        let runner = admit(&plan(&source), &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{source}");
    }
}

#[test]
fn a_password_cannot_start_a_composition() {
    let field = plan(
        r#"component App:
  state count = 0
  action begin(value: string):
    count = count + 1
  view:
    input type="password" compositionstart=begin aria-label="Secret"
"#,
    );
    let message = refused(&field);
    assert!(
        message.contains("compositionstart") && message.contains("password"),
        "{message}"
    );
}

#[test]
fn a_range_needs_a_field() {
    for (name, arguments) in [("setSelectionRange", "2, 3"), ("setRangeText", "\"x\"")] {
        let page = plan(&format!(
            r#"component App:
  action choose:
    {name}("draft", {arguments})
  view:
    button "Change" press=choose
"#
        ));
        let message = refused(&page);
        assert!(
            message.contains(name) && message.contains("input"),
            "{message}"
        );
    }
}

#[test]
fn the_file_button_takes_filters_several_files_and_folders() {
    let input = |folder: bool| {
        view(&format!(
            r#"input type="file" accept=".csv" multiple webkitdirectory={folder} aria-label="Import""#
        ))
    };
    for folder in [false, true] {
        assert_eq!(
            admit(&input(folder), &App::default()).unwrap(),
            Runner::Standard
        );
    }
}

#[test]
fn a_colour_input_is_a_button_of_the_standard_program() {
    let app = App::default();
    let page = |attributes: &str| {
        plan(&format!(
            "component App:\n  state old = \"\"\n  action down:\n    preventDefault()\n  action start(value: string):\n    old = value\n  view:\n    column scale=0.5:\n      input type=\"color\" value=\"#123456\" {attributes} aria-label=\"Accent\"\n"
        ))
    };
    for accepted in ["pointerdown=down", "autofocus=true"] {
        assert_eq!(admit(&page(accepted), &app).unwrap(), Runner::Standard);
    }
    let message = refused(&page("alpha=true"));
    assert!(message.contains("`alpha`"), "{message}");
    for event in ["submit=down", "compositionstart=start"] {
        let message = refused(&page(event));
        assert!(message.contains("Handle `change`"), "{message}");
    }
}

#[test]
fn a_type_that_changes_cannot_become_a_colour() {
    let page = |other: &str| {
        plan(&format!(
            "component App:\n  state on = false\n  view:\n    input type=(on ? \"{other}\" : \"text\") aria-label=\"Value\"\n"
        ))
    };
    let runner = admit(&page("password"), &App::default());
    assert_eq!(runner.unwrap(), Runner::Standard);
    let message = refused(&page("color"));
    assert!(message.contains("`color`"), "{message}");
}

#[test]
fn a_field_takes_a_hint_size_and_no_other_data() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("app.contract");
    std::fs::write(
        folder.path().join("app.json"),
        r#"{"name":"Mail","app":{"id":"org.example.mail","name":"Mail"},"data":["kind"]}"#,
    )
    .unwrap();
    let field = |tag: &str, more: &str| {
        let source = format!("component App:\n  view:\n    {tag} placeholder=\"Hint\" aria-label=\"Search\"{more}:\n      ::placeholder:\n        font-size=16\n");
        std::fs::write(&path, source).unwrap();
        match contract::compile_path_ported_for_target(&path, "windows") {
            Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
            Ok(_) => panic!("the app has no collection"),
            Err(errors) => panic!("{}", contract::format_compile_errors(&errors)),
        }
    };
    for tag in ["input", "textarea", "input type=\"password\""] {
        assert_eq!(refused(&field(tag, "")), "", "{tag}");
    }
    let sized = refused(&field("textarea", " field-sizing=\"content\""));
    assert!(sized.contains("field-sizing"), "{sized}");
    let more = refused(&field("input", " data-kind=\"search\""));
    assert!(more.contains("`data-*`"), "{more}");
    for size in ["0", "128", "x"] {
        let mut plan = field("input", "");
        let at = plan.strings.iter().position(|s| s == "16").unwrap();
        plan.strings.set(at, size);
        assert!(refused(&plan).contains("`data-*`"), "{size}");
    }
    // A colour well has no hint. The compiler refuses this, so the plan is changed by hand.
    let mut plan = field("input type=\"email\"", "");
    let at = plan.strings.iter().position(|s| s == "email").unwrap();
    plan.strings.set(at, "color");
    assert!(refused(&plan).contains("`data-*`"));
}

const SOURCE: &str = r##"decoration comment color="#15803d" font-style="italic"
component Example:
  state draft = "let x = 1;\n// note"
  derive start = draft.indexOf("//")
  derive marks = TextDecorations(value=draft, spans=start < 0 ? [] : [TextDecorationSpan(name="comment", start=start, end=draft.length)])
  action edit(value: string)
    draft = value
  view:
    textarea value=draft input=edit decorations=marks font-family="monospace" aria-label="Source"
"##;

#[test]
fn decorations_belong_to_plain_fields() {
    let source = SOURCE;
    assert_eq!(
        admit(&plan(source), &App::default()).unwrap(),
        Runner::Standard
    );
    let color = source.replace(" font-style=\"italic\"", "");
    for tag in [
        "input",
        "input type=\"search\"",
        "input type=\"tel\"",
        "input type=\"email\"",
        "input type=\"url\"",
    ] {
        admit(&plan(&color.replace("textarea", tag)), &App::default()).unwrap();
    }
    for kind in ["password", "number", "color"] {
        let mut field = plan(&color.replace("textarea", "input type=\"search\""));
        let at = field.strings.iter().position(|s| s == "search").unwrap();
        field.strings.set(at, kind);
        assert!(refused(&field).contains("decorations"), "{kind}");
    }
    let label = color.replace("textarea value=draft input=edit", "text draft");
    assert!(refused(&plan(&label)).contains("only on fields"));
}

#[test]
fn a_decorated_package_needs_a_runner_that_knows_ranges() {
    let source = SOURCE;
    let bare = source.replace(" decorations=marks", "");
    let package = |source: &str| encode(&App::default(), &plan(source), &Art::default()).unwrap();
    let decorated = package(source);
    let plain = package(&bare);
    let header = |bytes: &[u8]| {
        let end = bytes[32..].iter().position(|&b| b == b'\n').unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes[32..32 + end]).unwrap();
        value["protocol"].as_str().unwrap().to_owned()
    };
    let reading = |source: &str| {
        package(
            &source
                .replace(
                    "  view:",
                    r#"  action hear(k: string, e: KeyboardEvent):
    draft = e.target
  view:"#,
                )
                .replace("textarea value=", "textarea keydown=hear value="),
        )
    };
    let both = reading(source);
    let keys = reading(&bare);
    assert_ne!(header(&both), header(&decorated));
    assert_ne!(header(&keys), header(&plain));
    let pad = r#"component App:
  state log = ""
  action hear(e: PointerEvent):
    log = `${e.isPrimary}`
  view:
    column:
      input aria-label="Name"
      box width=100 height=40 pointerdown=hear
      text log
"#;
    assert_eq!(header(&package(pad)), header(&plain));
    assert_eq!(
        header(&package(&pad.replace("isPrimary", "target"))),
        header(&keys)
    );
    for source in [
        pad.replace("isPrimary", r#"getModifierState("ScrollLock")"#),
        pad.replace("PointerEvent", "MouseEvent")
            .replace("box width", r#"button "Go" width"#)
            .replace("pointerdown", "press")
            .replace("isPrimary", "isTrusted"),
    ] {
        let bytes = package(&source);
        assert_eq!(header(&bytes), header(&keys));
        decode(&bytes, Runner::Standard).unwrap();
    }
    assert_ne!(header(&keys), format!("{}/event-facts", header(&plain)));
    assert_eq!(header(&both), exact_windows_api::protocol(Runner::Standard));
    assert_ne!(header(&decorated), header(&plain));
    for bytes in [&plain, &decorated, &keys, &both] {
        decode(bytes, Runner::Standard).unwrap();
    }
    for (bytes, other, mismatch) in [
        (&decorated, &plain, "field decorations"),
        (&keys, &plain, "event fields"),
        (&plain, &keys, "event fields"),
    ] {
        let protocol = header(bytes);
        let at = bytes
            .windows(protocol.len())
            .position(|s| s == protocol.as_bytes())
            .unwrap();
        let mut changed = bytes.clone();
        changed.splice(at..at + protocol.len(), header(other).bytes());
        let digest = Sha256::digest(&changed[32..]);
        changed[..32].copy_from_slice(&digest);
        assert!(decode(&changed, Runner::Standard)
            .unwrap_err()
            .contains(mismatch));
    }
}

#[test]
fn markdown_toolbar() {
    let page = plan(
        r##"component App:
  state note = "# Plan\n\nSome **bold** text\n\n[Site](https://expo.dev)"
  action bold:
    format("note", "bold")
  action link:
    format("note", "link", "https://expo.dev")
  view:
    column:
      button "Bold" press=bold retainFocus=true
      button "Link" press=link retainFocus=true
      textarea id="note" bind=note aria-label="Note" markup="markdown"
"##,
    );
    assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard);
}

#[test]
fn format_needs_a_markdown_editor() {
    for markup in ["", r#" markup="none""#] {
        let message = refused(&plan(&format!(
            r#"component App:
  action bold:
    format("note", "bold")
  view:
    column:
      button "Bold" press=bold
      textarea id="note" aria-label="Note"{markup}
"#
        )));
        assert!(
            message.contains("format") && message.contains("markup=\"markdown\""),
            "{message}"
        );
    }
}

#[test]
fn markdown_needs_a_textarea_even_in_a_hand_built_plan() {
    let mut page = view(r#"textarea aria-label="Note" markup="markdown""#);
    assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard);
    let at = page.strings.iter().position(|s| s == "textarea").unwrap();
    page.strings.set(at, "input");
    assert!(refused(&page).contains("textarea"));
}

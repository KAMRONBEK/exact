use super::{command_refusal, emit, emit_drain, select, uses_share, CapturedInputs, Commands};
use exact_core_plan::AdmissionHost;
use exact_plan::Plan;
use std::path::PathBuf;

fn assert_sources(sources: &[PathBuf], expected: &[&str]) {
    assert_eq!(sources.len(), expected.len(), "{sources:?}");
    for name in expected {
        assert!(sources.iter().any(|p| p.ends_with(name)), "{sources:?}");
    }
}

fn check_editor(plan: &Plan, key: &str, files: &[&str]) {
    exact_core_link::admit_ios(plan, false).unwrap();
    assert!(exact_core_link::plan_uses_field_commands(plan));
    assert!(exact_core_link::plan_uses_host_commands(plan));
    assert_eq!(command_refusal(plan, false, false), None);
    for (canvas, origin) in [(true, false), (false, true)] {
        assert_eq!(command_refusal(plan, canvas, origin).unwrap().0, key);
    }
    for host in [
        AdmissionHost::AppKit,
        AdmissionHost::UIKit,
        AdmissionHost::Portable,
        AdmissionHost::AndroidCanvas,
    ] {
        let report = exact_core_link::DYNAMIC
            .admit_on(host, plan, |_, _| {})
            .unwrap();
        assert_eq!(
            report.missing.contains_key(key),
            match host {
                AdmissionHost::AppKit | AdmissionHost::UIKit => false,
                AdmissionHost::AndroidCanvas => {
                    ![
                        "command.setSelectionRange",
                        "command.selectText",
                        "command.format",
                        "command.setRangeText",
                    ]
                    .contains(&key)
                }
                _ => true,
            },
            "{:?}",
            report.missing
        );
    }
    assert_sources(&command_sources(plan), files);
}

fn command_sources(plan: &Plan) -> Vec<PathBuf> {
    let commands = super::select(plan, false, false, false).unwrap();
    assert!(commands.field && commands.field_drain);
    let mut sources = Vec::new();
    commands.link_modal_blur(
        exact_core_plan::dialog_commands_required(plan),
        &mut sources,
    );
    emit(
        None,
        commands,
        &mut sources,
        &mut String::new(),
        &mut String::new(),
    );
    sources
}

#[test]
fn remove_all_ranges_drains_without_a_field() {
    let plan = contract::compile(
        r#"component App:
  action clear:
    removeAllRanges()
  view:
    column:
      text "Select some of this text" user-select="text"
      button "Clear" press=clear
"#,
    )
    .unwrap();
    exact_core_link::admit_ios(&plan, false).unwrap();
    for (canvas, origin) in [(true, false), (false, true)] {
        assert_eq!(
            command_refusal(&plan, canvas, origin).unwrap().0,
            "command.removeAllRanges"
        );
    }
    let commands = select(&plan, false, false, false).unwrap();
    let mut sources = Vec::new();
    emit(
        None,
        commands,
        &mut sources,
        &mut String::new(),
        &mut String::new(),
    );
    assert_sources(&sources, &["FieldCommands.swift", "ClearSelection.swift"]);
}

#[test]
fn seeded_capture_keys_select_editor_commands_in_order() {
    let plan = contract::compile(
        r#"component App:
  state text = "Draft"
  action edit(value: string):
    text = value
  action find(key: string):
    if key=="f":
      selectText("query")
      setRangeText("query", "New")
      setSelectionRange("query", 1, 2)
  view:
    column keycapture=find:
      input id="query" aria-label="Search" value=text input=edit
"#,
    )
    .unwrap();
    assert!(crate::selection::window_keys(&plan));
    let plain = contract::compile("component App:\n  view:\n    text \"Ready\"\n").unwrap();
    let expected = [
        "apple/selection/TextReplacement.swift",
        "apple/swift/ReplaceText.swift",
        "apple/swift/SelectEditorText.swift",
        "apple/swift/FieldRangeUIKit.swift",
    ];
    assert_eq!(
        command_sources(&plan),
        expected.map(|file| crate::root().join(file))
    );
    let [replacement, door, rest @ ..] = &expected;
    let format = [
        "apple/selection/WaitingFormats.swift",
        "apple/swift/FormatMarkdown.swift",
    ];
    // A resident host can receive these with any later plan.
    let answers = [
        "apple/selection/SelectionResult.swift",
        "apple/selection/AnswerSelection.swift",
        "apple/selection/EditorText.swift",
        "apple/selection/RangeCommits.swift",
    ];
    for plan in [&plan, &plain] {
        let commands = super::select(plan, false, false, true).unwrap();
        assert!(commands.field && commands.field_drain);
        assert_eq!(
            commands.editor_sources,
            [&[*replacement, *door], &format[..], rest, &answers].concat()
        );
        let mut sources = Vec::new();
        assert!(!commands.link_modal_blur(false, &mut sources));
        assert!(sources.is_empty());
        assert!(commands.link_modal_blur(true, &mut sources));
        assert_sources(&sources, &["ModalBlur.swift"]);
    }
    let plain = super::select(&plain, false, false, false).unwrap();
    assert!(!plain.field && !plain.field_drain && plain.editor_sources.is_empty());
}

#[test]
fn seeded_editor_commands_need_a_field_even_when_a_button_sends_them() {
    for (command, key) in [
        (r#"selectText("query")"#, "command.selectText"),
        (r#"setRangeText("query", "New")"#, "command.setRangeText"),
        (r#"format("query", "bold")"#, "command.format"),
        (
            r#"setSelectionRange("query", 1, 2)"#,
            "command.setSelectionRange",
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  action find:\n    {command}\n  view:\n    button \"Find\" press=find\n"
        ))
        .unwrap();
        let errors = crate::admit::admit_ios_plan(&plan, &crate::root(), false).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.key.as_deref() == Some(key) && error.message.contains("field")),
            "{errors:?}"
        );
    }
}

#[test]
fn selecting_an_editor_requires_the_captured_uikit_session() {
    let plan = contract::compile(
        r#"component App:
  action find:
    selectText("query")
  view:
    column:
      input id="query" value="Soup" aria-label="Search"
      button press=find:
        text "Find"
"#,
    )
    .unwrap();
    check_editor(&plan, "command.selectText", &["SelectEditorText.swift"]);
}

#[test]
fn range_text_selects_the_apple_editor_and_ordered_drain_only_on_apple() {
    for arguments in [
        r#""note", "a""#,
        r#""note", "b", 1, 3"#,
        r#""note", "", 0, 2, "end""#,
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state draft = "text"
  action edit(value: string):
    draft = value
  action replace:
    setRangeText({arguments})
  view:
    column:
      textarea id="note" aria-label="Note" value=draft input=edit
      button "Replace" press=replace
"#
        ))
        .unwrap();
        check_editor(
            &plan,
            "command.setRangeText",
            &["TextReplacement.swift", "ReplaceText.swift"],
        );
    }
}

#[test]
fn formatting_takes_the_replacement_door_of_the_captured_session() {
    let plan = contract::compile(
        r#"component App:
  state draft = "text"
  action bold:
    format("note", "bold")
  view:
    column:
      textarea id="note" aria-label="Note" markup="markdown" bind=draft
      button "Bold" press=bold
"#,
    )
    .unwrap();
    check_editor(
        &plan,
        "command.format",
        &[
            "TextReplacement.swift",
            "ReplaceText.swift",
            "WaitingFormats.swift",
            "FormatMarkdown.swift",
        ],
    );
}

#[test]
fn a_range_commit_brings_the_names_of_editor_texts() {
    let plan = contract::compile(
        r#"component App:
  state draft = "text"
  state saved: TextRange? = none
  mutation result as shape RangeResult
  action keep(range: TextRange):
    saved = some(range)
  action insert:
    match saved:
      some(range):
        send result = commitTextRange(range=range, replacement=some("x"))
      none:
        draft = "x"
  view:
    column:
      textarea id="note" aria-label="Note" bind=draft selectionchange=keep
      button "Insert" press=insert
"#,
    )
    .unwrap();
    check_editor(
        &plan,
        "send.commitTextRange",
        &[
            "TextReplacement.swift",
            "EditorText.swift",
            "RangeCommits.swift",
        ],
    );
    // The answer reaches the engine as a native event.
    assert!(crate::selection::native_hints(&plan));
}

fn selection_source(direction: &str) -> String {
    format!(
        r#"component App:
  action move:
    setSelectionRange("query", 1, 3{direction})
  view:
    column:
      textarea id="query" value="Blue" aria-label="Colors"
      button press=move:
        text "Move"
"#
    )
}

#[test]
fn resident_editors_refuse_direction_before_stamping() {
    let app = tempfile::tempdir().unwrap();
    std::fs::copy(
        crate::root().join("apps/hello/app.json"),
        app.path().join("app.json"),
    )
    .unwrap();
    let preflight = |direction| {
        std::fs::write(app.path().join("app.contract"), selection_source(direction)).unwrap();
        super::super::resident::Resident::preflight("range", app.path())
    };
    preflight("").unwrap();
    let error = preflight(r#", "backward""#).unwrap_err().to_string();
    assert!(error.contains("setSelectionRange"), "{error}");
}

#[test]
fn uikit_accepts_only_the_undirected_range() {
    let simple = contract::compile(&selection_source("")).unwrap();
    let caret = selection_source(r#", affinity="upstream""#).replace("1, 3", "1, 1");
    check_editor(
        &contract::compile(&caret).unwrap(),
        "command.setSelectionRange",
        &["FieldRangeUIKit.swift"],
    );
    let backward = contract::compile(&selection_source(r#", "backward""#)).unwrap();
    for host in [AdmissionHost::UIKit, AdmissionHost::AppKit] {
        let report = exact_core_link::DYNAMIC
            .admit_on(host, &backward, |_, _| {})
            .unwrap();
        assert_eq!(
            report
                .missing
                .contains_key("command.setSelectionRange.direction"),
            host == AdmissionHost::UIKit
        );
        assert!(!report.missing.contains_key("command.setSelectionRange"));
    }
    check_editor(
        &simple,
        "command.setSelectionRange",
        &["FieldRangeUIKit.swift"],
    );
}

#[test]
fn only_a_selection_that_names_an_action_links_its_answer() {
    let plan = contract::compile(
        &selection_source(", then=moved").replace(
            "  action move:",
            "  state last = \"\"\n  action moved(outcome: string, start: number, end: number):\n    last = outcome\n  action move:",
        ),
    )
    .unwrap();
    check_editor(
        &plan,
        "command.setSelectionRange",
        &[
            "FieldRangeUIKit.swift",
            "SelectionResult.swift",
            "AnswerSelection.swift",
        ],
    );
    let commands = select(&plan, false, false, false).unwrap();
    assert!(commands.selection_results && !commands.reveal_results);
    // The answer reaches the engine as a native event.
    assert!(crate::selection::native_hints(&plan));
    for (host, admits) in [
        (AdmissionHost::AppKit, true),
        (AdmissionHost::UIKit, true),
        (AdmissionHost::Portable, false),
        (AdmissionHost::AndroidCanvas, false),
        (AdmissionHost::Gtk, true),
    ] {
        let report = exact_core_link::DYNAMIC
            .admit_on(host, &plan, |_, _| {})
            .unwrap();
        let missing = report
            .missing
            .contains_key("command.setSelectionRange.then");
        assert_eq!(missing, !admits, "{:?}", report.missing);
    }
    // No field could answer.
    let plan = contract::compile(
        "component App:\n  state last = \"\"\n  action moved(outcome: string, start: number, end: number):\n    last = outcome\n  action move:\n    setSelectionRange(\"none\", 1, 2, then=moved)\n  view:\n    button press=move:\n      text last\n",
    )
    .unwrap();
    let (key, message) = select(&plan, false, false, false).err().unwrap();
    assert_eq!(key, "command.setSelectionRange.then");
    assert!(message.contains("needs an `input` or a `textarea`"));
}

#[test]
fn only_an_app_file_selects_the_share_reader() {
    for (call, files) in [
        (r#"share(text="Words")"#, false),
        (r##"share(files=["#card"])"##, false),
        (r#"share(files=["app:/data/words.csv"])"#, true),
        (r#"send outcome = share(files=[path])"#, true),
    ] {
        let plan = contract::compile(&format!(
            r#"type Page = {{ canShareFiles: bool }}
component App:
  resource page = exactPage() as shape Page
  state path = "app:/data/words.csv"
  mutation outcome as shape string
  action send:
    if page.canShareFiles:
      {call}
  view:
    button "Share" id="card" press=send
"#
        ))
        .unwrap();
        let commands = select(&plan, false, false, false).unwrap();
        let mut archive = super::super::CoreArchivePlan::default();
        commands.configure_archive(&mut archive);
        assert_eq!(archive.share_files, files, "{call}");
        assert_eq!(
            super::super::delivery::ios_needs(&plan).contains("host.ios.v1.share_files"),
            files,
            "{call}"
        );
        let mut sources = Vec::new();
        emit(
            None,
            commands,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        for name in [
            "ShareCopies.swift",
            "ShareFiles.swift",
            "ActivityFile.swift",
            "Sheet.swift",
        ] {
            assert_eq!(
                sources.iter().any(|p| p.ends_with(name)),
                files,
                "{call}: {name}"
            );
        }
    }
}

#[test]
fn a_share_without_a_field_selects_one_acknowledged_command_drain() {
    let plan = contract::compile(
        r#"component App:
  action send:
    share(text="Hello")
  task ready mount:
    after(100, send)
  view:
    text "Share"
"#,
    )
    .unwrap();
    assert!(uses_share(&plan));
    let commands = select(&plan, false, false, false).unwrap();
    assert!(commands.share && !commands.share_html && !commands.share_preview);
    let rich = contract::compile(
        "component App:\n  action send:\n    share(text=\"Hello\", html=\"<b>Hello</b>\")\n  view:\n    button \"Send\" press=send\n",
    )
    .unwrap();
    let commands = select(&rich, false, false, false).unwrap();
    assert!(commands.share_html && !commands.share_preview);
    let chosen = contract::compile(
        "component App:\n  action send:\n    share(text=\"Hello\", preview=\"#chart\")\n  view:\n    button \"Send\" id=\"chart\" press=send\n",
    )
    .unwrap();
    assert!(select(&chosen, false, false, false).unwrap().share_preview);
    let mut sources = Vec::new();
    let mut text = [String::new(), String::new()];
    let [header, registry] = &mut text;
    emit(None, commands, &mut sources, header, registry);
    assert_sources(
        &sources,
        &[
            "FieldCommands.swift",
            "MountedPicture.swift",
            "NoFiles.swift",
            "ShareRequest.swift",
            "Share.swift",
            "Excerpt.swift",
            "Sheet.swift",
            "None.swift",
        ],
    );
    let inputs = CapturedInputs::for_plan(&plan, true, false, false, false).unwrap();
    assert!(inputs.shown);
    for (field_drain, companion) in [(true, true), (false, true), (true, false), (false, false)] {
        let (mut header, mut registry, mut sources) = (String::new(), String::new(), Vec::new());
        if field_drain {
            emit_drain(
                Some(inputs),
                companion,
                &mut sources,
                &mut header,
                &mut registry,
            );
        }
        emit(
            Some(inputs),
            Commands {
                companion,
                field_drain,
                share: true,
                reveal: true,
                scheme: true,
                open_url: true,
                ..Default::default()
            },
            &mut sources,
            &mut header,
            &mut registry,
        );
        assert_sources(
            &sources,
            &[
                "FieldCommands.swift",
                "MountedPicture.swift",
                "NoFiles.swift",
                "ShareRequest.swift",
                "Share.swift",
                "Plain.swift",
                "None.swift",
                "Reveal.swift",
                "RevealOffset.swift",
                "OpenURL.swift",
                "URLPolicy.swift",
            ],
        );
        for name in ["take_host_commands", "acknowledge_host_commands"] {
            assert_eq!(header.matches(name).count(), 1);
            assert_eq!(registry.matches(name).count(), 1);
        }
        let receipt = if companion {
            "exact_images_clock_shown_acknowledge_host_commands"
        } else {
            "exact_clock_shown_acknowledge_host_commands"
        };
        for output in [&header, &registry] {
            assert!(output.contains("exact_clock_shown_take_host_commands"));
            assert!(output.contains(receipt));
        }
        assert_eq!(registry.matches("func applyWindowScheme(").count(), 1);
    }
}

#[test]
fn a_reveal_without_fields_or_sharing_selects_the_session_drain() {
    let (mut header, mut registry, mut sources) = (String::new(), String::new(), Vec::new());
    emit(
        None,
        Commands {
            reveal: true,
            ..Default::default()
        },
        &mut sources,
        &mut header,
        &mut registry,
    );
    assert!(!registry.contains("applyWindowScheme"));
    assert_sources(
        &sources,
        &["Reveal.swift", "RevealOffset.swift", "FieldCommands.swift"],
    );
    assert!(header.contains("exact_session_take_host_commands"));
    assert!(registry.contains("exact_session_acknowledge_host_commands"));
}

#[test]
fn a_focus_command_links_the_drain_for_named_controls_and_key_surfaces() {
    for (command, view, selected) in [
        (
            "focus(\"it\")",
            "view id=\"it\" tabindex=0 keydown=hear",
            true,
        ),
        ("blur()", "canvas id=\"it\" tabindex=0 keydown=hear", true),
        (
            "seen = \"\"",
            "view id=\"it\" tabindex=0 keydown=hear",
            false,
        ),
        ("focus(\"it\")", "view id=\"it\" keydown=hear", false),
        ("focus(\"it\")", "button \"Done\" id=\"it\"", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state seen = ""
  action hear(key: string):
    seen = key
  action go:
    {command}
  view:
    column:
      button "Go" press=go
      {view}
"#
        ))
        .unwrap();
        let commands = super::select(&plan, false, false, false).unwrap();
        assert!(!commands.field_drain);
        let (mut header, mut registry, mut sources) = Default::default();
        emit(None, commands, &mut sources, &mut header, &mut registry);
        let drain = crate::root().join("apple/swift/FieldCommands.swift");
        assert_eq!(sources.contains(&drain), selected, "{command} {view}");
    }
}

#[test]
fn modal_blur_checks_command_order_inside_an_action() {
    for (body, selected) in [
        ("blur()", false),
        ("focus(\"query\")\n    showModal(\"pick\")", false),
        ("showModal(\"pick\")\n    blur()", false),
        ("blur()\n  action other:\n    showModal(\"pick\")", false),
        ("blur()\n    showModal(\"pick\")", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  action open:
    {body}
  view:
    column:
      input id="query" aria-label="Query"
      button "Open" press=open
      dialog id="pick":
        text "Pick"
"#
        ))
        .unwrap();
        let sources = command_sources(&plan);
        let origin = super::select(&plan, false, true, false).unwrap();
        assert!(!origin.link_modal_blur(true, &mut Vec::new()));
        assert_eq!(
            sources.iter().any(|p| p.ends_with("swift/ModalBlur.swift")),
            selected,
            "{body}"
        );
    }
}

#[test]
fn modal_blur_across_action_props() {
    let plan = contract::compile(include_str!("../../tests/fields/focus.contract")).unwrap();
    assert!(plan.actions.iter().any(|action| {
        exact_plan::bytecode::instructions_of(plan.code_at(action.body))
            .flatten()
            .filter(|step| step.op == exact_plan::Opcode::CallActionProp)
            .count()
            == 2
    }));
    assert!(command_sources(&plan)
        .iter()
        .any(|p| p.ends_with("ModalBlur.swift")));
}

#[test]
fn only_a_reveal_that_names_an_action_links_the_observer_of_scroll_views() {
    for (then, observer) in [("", false), (", then=finished", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state last = "@then/finished"
  action finished(outcome: string):
    last = outcome
  action show:
    scrollIntoView("end"{then})
  view:
    scroll height=100:
      button "Show" press=show
      text last id="end"
"#
        ))
        .unwrap();
        let commands = select(&plan, false, false, false).unwrap();
        assert_eq!(commands.reveal_results, observer);
        // The answer reaches the engine as a native event.
        assert_eq!(crate::selection::native_hints(&plan), observer);
        let mut sources = Vec::new();
        emit(
            None,
            Commands {
                reveal: true,
                ..commands
            },
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        let mut expected = vec!["Reveal.swift", "RevealOffset.swift", "FieldCommands.swift"];
        if observer {
            expected.extend(["RevealResults.swift", "RevealFollowing.swift"]);
        }
        assert_sources(&sources, &expected);
        for (canvas, origin) in [(true, false), (false, true)] {
            assert_eq!(
                command_refusal(&plan, canvas, origin).map(|(key, _)| key),
                observer.then_some("command.scrollIntoView.then"),
            );
        }
        for (host, admits) in [
            (AdmissionHost::AppKit, true),
            (AdmissionHost::UIKit, true),
            (AdmissionHost::Portable, false),
            (AdmissionHost::AndroidCanvas, true),
        ] {
            let report = exact_core_link::DYNAMIC
                .admit_on(host, &plan, |_, _| {})
                .unwrap();
            assert_eq!(
                report.missing.contains_key("command.scrollIntoView.then"),
                observer && !admits,
                "{:?}",
                report.missing
            );
        }
    }
}

#[test]
fn only_a_callable_image_copy_needs_the_grant_and_capture() {
    for (button, reachable) in [
        ("text \"Chart\"", false),
        ("button \"Copy\" press=copy", true),
    ] {
        let plan = contract::compile(&format!(
            r##"component App:
  action copy:
    copyImage("#chart")
  view:
    {button} id="chart"
"##
        ))
        .unwrap();
        let select_writer =
            |manifest: &serde_json::Value| crate::build::clipboard::select(&plan, manifest, true);
        let granted = serde_json::json!({"grants":["clipboard.write"]});
        assert_eq!(select_writer(&granted), Ok(reachable));
        if reachable {
            let why = select_writer(&serde_json::Value::Null).unwrap_err();
            assert!(why.contains("copyImage") && why.contains("clipboard.write"));
        }
        exact_core_link::admit_ios(&plan, false).unwrap();
        let commands = select(&plan, false, false, false).unwrap();
        let mut sources = Vec::new();
        emit(
            None,
            commands,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        assert_sources(
            &sources,
            if reachable {
                &["MountedPicture.swift"]
            } else {
                &[]
            },
        );
    }
}

#[test]
fn uikit_links_the_picker_command_only_on_demand() {
    use crate::build::{
        core_product::{Own, Selected},
        BuildAction,
    };
    let standalone = |plan: &Plan| {
        let mut product = Selected::of(&BuildAction::Link);
        product
            .configure_plan_providers(plan, &serde_json::Value::Null, (false, false, false))
            .unwrap();
        product
    };
    let source = r#"component App:
  action choose:
    showPicker("target")
  view:
    column:
      button "Choose" press=choose
      input id="target" type="file" aria-label="Attachment"
"#;
    for input in ["file", "date", "time", "datetime-local", "color", "select"] {
        let source = if input == "select" {
            source.replace(
                r#"input id="target" type="file" aria-label="Attachment""#,
                "select id=\"target\" aria-label=\"Choice\":\n        option \"A\" value=\"a\"",
            )
        } else {
            source.replace("file", input)
        };
        let plan = contract::compile(&source).unwrap();
        exact_core_link::admit_ios(&plan, false).unwrap();
        for host in [AdmissionHost::AndroidCanvas, AdmissionHost::Portable] {
            let gaps = exact_core_link::DYNAMIC
                .admit_on(host, &plan, |_, _| {})
                .unwrap()
                .missing;
            assert_eq!(
                gaps.contains_key("command.showPicker"),
                host == AdmissionHost::Portable,
                "{gaps:?}"
            );
        }
        let mut seed = Selected::of(&BuildAction::LinkOwn(Own::Seed));
        let error = seed
            .select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap_err();
        assert!(
            error.contains("showPicker") && error.contains("core-seed"),
            "{error}"
        );
        let product = standalone(&plan);
        assert!(
            product.is_core(),
            "{input} needs a picker command in its archive"
        );
        let archive =
            product.ios_plan(false, ("rust-native", "aarch64-apple-ios", "inputs"), false);
        let args = crate::build::core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert!(args.iter().any(|arg| arg.contains("exact_show_picker")));
        let command = select(&plan, false, false, false).unwrap();
        let mut sources = Vec::new();
        emit(
            None,
            command,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        assert_sources(&sources, &["FieldCommands.swift", "ShowPicker.swift"]);
    }
    let tap = contract::compile(
        "component App:\n  view:\n    input type=\"file\" aria-label=\"Attach\"\n",
    )
    .unwrap();
    assert!(!standalone(&tap).is_core());
    for reloadable in [false, true] {
        let command = select(&tap, false, false, reloadable).unwrap();
        let mut sources = Vec::new();
        emit(
            None,
            command,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        assert_eq!(
            sources.iter().any(|p| p.ends_with("ShowPicker.swift")),
            reloadable
        );
    }
}

#[test]
fn indicator_flash_takes_one_id_on_apple_hosts() {
    let source = r#"component App:
  action show:
    flashScrollIndicators("answer")
  view:
    scroll id="answer" height=100:
      button "Show" press=show
"#;
    let plan = contract::compile(source).unwrap();
    let commands = select(&plan, false, false, false).unwrap();
    assert!(commands.flash && !commands.reveal_results);
    assert!(exact_core_link::plan_uses_host_commands(&plan));
    for host in [
        AdmissionHost::UIKit,
        AdmissionHost::AppKit,
        AdmissionHost::AndroidCanvas,
    ] {
        let report = exact_core_link::DYNAMIC
            .admit_on(host, &plan, |_, _| {})
            .unwrap();
        assert_eq!(
            report.missing.contains_key("command.flashScrollIndicators"),
            host == AdmissionHost::AndroidCanvas
        );
    }
    for args in ["", "1", r#""answer", true"#] {
        assert!(contract::compile(&source.replace(r#"("answer")"#, &format!("({args})"))).is_err());
    }
}

#[test]
fn only_motion_with_an_action_links_completion_even_without_fields() {
    for (command, waits) in [("", false), (r#"    motion("card", then=advance)"#, true)] {
        let plan = contract::compile(&format!(
            r#"component Deck:
  state graded = false
  action advance:
    graded = false
  action grade:
    graded = true
{command}
  view:
    button (graded ? "Next" : "Good") id="card" press=grade
"#
        ))
        .unwrap();
        let commands = select(&plan, false, false, false).unwrap();
        assert_eq!(commands.motion_results, waits);
        let archive =
            crate::build::SessionArchive::for_plan(&plan, false, None).unwrap_or_default();
        let (_, _, args) = archive.recipe("out", "aarch64-apple-ios", "rust-native", "inputs");
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_motion_results")),
            waits
        );
        assert_eq!(exact_core_link::plan_uses_host_commands(&plan), waits);
        let mut sources = Vec::new();
        emit(
            None,
            commands,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        if waits {
            assert_sources(
                &sources,
                &[
                    "FieldCommands.swift",
                    "MotionResults.swift",
                    "AnswerMotion.swift",
                ],
            );
            for (canvas, origin) in [(true, false), (false, true)] {
                assert_eq!(
                    command_refusal(&plan, canvas, origin).unwrap().0,
                    "command.motion.then"
                );
            }
        } else {
            assert!(sources.is_empty());
        }
    }
}

#[test]
fn quick_look_selects_its_own_drain_without_a_share_sheet() {
    let plan = contract::compile(include_str!(
        "../../../../contract/corpus/show-file.contract"
    ))
    .unwrap();
    exact_core_link::admit_ios(&plan, false).unwrap();
    let commands = select(&plan, false, false, false).unwrap();
    let mut archive = crate::build::CoreArchivePlan::default();
    commands.configure_archive(&mut archive);
    assert!(archive.uikit.show_file);
    let mut sources = Vec::new();
    emit(
        None,
        commands,
        &mut sources,
        &mut String::new(),
        &mut String::new(),
    );
    assert_sources(
        &sources,
        &[
            "FieldCommands.swift",
            "ShareCopies.swift",
            "ShownFile.swift",
            "ShowFile.swift",
        ],
    );
}

#[test]
fn only_a_canvas_capture_links_the_png_writer() {
    for save in [false, true] {
        let command = if save {
            r#"    captureScreenshot("ink", "app:/tmp/picture.png")"#
        } else {
            ""
        };
        let plan = contract::compile(&format!(
            r#"component App:
  state level = 0
  action draw:
    level = 1
{command}
  task launch mount:
    after(500, draw)
  view:
    canvas surface=board(level=level) id="ink" width=40 height=20
"#
        ))
        .unwrap();
        let commands = select(&plan, false, false, false).unwrap();
        let mut archive = crate::build::CoreArchivePlan::default();
        commands.configure_archive(&mut archive);
        assert_eq!(archive.canvas_capture, save);
        let hooks = crate::build::swift_hooks::SwiftHooks {
            canvas_capture: commands.canvas_capture,
            ..Default::default()
        };
        let inputs =
            CapturedInputs::for_plan(&plan, true, false, false, hooks.needs_shown_input(false))
                .unwrap();
        assert_eq!(inputs.shown, save);
        let mut sources = Vec::new();
        emit(
            None,
            commands,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        if save {
            assert_sources(&sources, &["FieldCommands.swift", "CanvasCapture.swift"]);
            for (canvas, origin) in [(true, false), (false, true)] {
                assert_eq!(
                    command_refusal(&plan, canvas, origin).unwrap().0,
                    "command.captureScreenshot"
                );
            }
        } else {
            assert!(sources.is_empty());
        }
    }
}

#[test]
fn page_scroll_is_available_outside_canvas() {
    let plan = contract::compile(
        r#"component App:
  action down:
    scrollBy(0, 120)
  view:
    button "Down" press=down
"#,
    )
    .unwrap();
    for prefix in ["exact_origin_view_", "exact_account_view_"] {
        let mut commands = select(&plan, false, true, false).unwrap();
        commands.origin = Some(prefix);
        commands.reveal = crate::build::swift_hooks::owner_policy(&plan).element_scroll;
        let (mut sources, mut header, mut swift) = Default::default();
        emit(None, commands, &mut sources, &mut header, &mut swift);
        assert_sources(
            &sources,
            &["FieldCommands.swift", "Reveal.swift", "RevealOffset.swift"],
        );
        for entry in ["take_host_commands", "acknowledge_host_commands"] {
            let symbol = format!("{prefix}{entry}");
            assert!(header.contains(&format!("{symbol}(")), "{symbol}");
            assert!(swift.contains(&format!("= {symbol}\n")), "{symbol}");
        }
    }
    for origin in [false, true] {
        assert_eq!(command_refusal(&plan, false, origin), None);
        assert!(select(&plan, false, origin, true).is_ok());
        let refusal = command_refusal(&plan, true, origin).unwrap();
        assert_eq!(refusal.0, "command.scrollBy.page");
        assert!(refusal.1.contains("Canvas") && !refusal.1.contains("collection"));
        assert!(refusal.1.contains("scrollBy(x, y)"));
        assert_eq!(select(&plan, true, origin, true).err(), Some(refusal));
    }
}

#[test]
fn share_templates_require_a_standalone_app() {
    let app = tempfile::tempdir().unwrap();
    let club = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/simulator/share/club");
    let source = std::fs::read_to_string(club.join("app.contract")).unwrap()
        .replace("  view:", "  action shareReport:\n    share(files=[\"#report\"])\n  view:")
        .replace("    main:", "    main:\n      template id=\"report\" width=360:\n        text \"Today\"\n      button \"Share\" press=shareReport");
    std::fs::copy(club.join("app.json"), app.path().join("app.json")).unwrap();
    let file = app.path().join("app.contract");
    std::fs::write(&file, source).unwrap();
    let contract::PortCompiled::Collection(compiled) =
        contract::compile_path_ported(&file).unwrap()
    else {
        panic!()
    };
    let plan = compiled.plan.plan();
    let errors = crate::admit::check_ios_product(plan, &club, true, true, true, false)
        .err()
        .unwrap_or_default();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("template") && e.message.contains("column")),
        "{errors:?}"
    );
}

#[test]
fn only_a_share_template_links_detached_views() {
    use exact_core_plan::{native_tables, presentation};
    for (tag, scale) in [
        ("column", 0),
        ("template", 1),
        ("template scale=2", 2),
        ("template scale=3", 3),
    ] {
        let source = REPORT.replace("template scale=2", tag);
        let plan = contract::compile(&source).unwrap();
        exact_core_link::admit_ios(&plan, false).unwrap();
        let commands = select(&plan, false, false, false).unwrap();
        let mut sources = Vec::new();
        emit(
            None,
            commands,
            &mut sources,
            &mut String::new(),
            &mut String::new(),
        );
        assert_eq!(
            sources.iter().any(|p| p.ends_with("share/Template.swift")),
            scale != 0
        );
        if scale != 0 {
            for (canvas, origin) in [(true, false), (false, true)] {
                let refusal = command_refusal(&plan, canvas, origin);
                assert!(
                    refusal
                        .is_some_and(|(_, msg)| msg.contains("template") && msg.contains("column")),
                    "{refusal:?}"
                );
            }
        }
        assert_eq!(crate::selection::native_hints(&plan), scale != 0);
        let mask = native_tables::selection_for_native(&plan, true);
        assert_eq!(mask & native_tables::PRESENTATION != 0, scale != 0);
        let rows = presentation::resolve_for(&plan, None, AdmissionHost::UIKit);
        let scales: Vec<_> = rows
            .iter()
            .map(|(_, p)| p.grouped_edges >> 14 & 3)
            .filter(|&n| n != 0)
            .collect();
        assert_eq!(scales, if scale == 0 { vec![] } else { vec![scale] });
    }
}

const REPORT: &str = r##"component Report:
  action send:
    share(files=["#report"])
  view:
    column:
      template scale=2 id="report" width=360:
        text "Today"
      button "Share" press=send
"##;

#[test]
fn a_world_refuses_a_share_template_at_check_and_build() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.json"), r#"{"app":{"id":"dev.exact.rows","name":"Rows"},"worlds":{"world":"exact-game-vector-swarm"}}"#).unwrap();
    let compiled =
        contract::compile_path_source_mapped(&app.path().join("app.contract"), REPORT).unwrap();
    let errors = crate::admit::admit_ios_plan(&compiled.0, app.path(), false).unwrap_err();
    let refusal = errors
        .iter()
        .find(|e| e.key.as_deref() == Some("node.template"))
        .unwrap();
    let failure = crate::admit::check_product(
        &compiled,
        app.path(),
        false,
        true,
        false,
        None,
        Vec::new(),
        &["exact", "check", "ios"],
    )
    .err()
    .expect("world build accepted a template");
    assert!(failure.to_string().contains(&refusal.message), "{failure}");
}

#[test]
fn prebuilt_sessions_refuse_a_share_template() {
    use super::super::resident::{InteractiveHost, Resident};
    let app = tempfile::tempdir().unwrap();
    std::fs::copy(
        crate::root().join("apps/hello/app.json"),
        app.path().join("app.json"),
    )
    .unwrap();
    std::fs::write(app.path().join("app.contract"), REPORT).unwrap();
    let why = match Resident::preflight_interactive("report", app.path()) {
        Ok(preview) => match preview.host {
            InteractiveHost::Standalone(why) => why,
            other => panic!("unexpected host {other:?}"),
        },
        Err(error) => error.to_string(),
    };
    assert!(why.contains("template"), "{why}");
    let error = Resident::preflight("report", app.path()).unwrap_err();
    assert!(error.to_string().contains("template"), "{error}");
}

#[test]
fn a_reloadable_host_without_a_share_template_omits_the_renderer() {
    let plan = contract::compile(&REPORT.replace("template scale=2", "column")).unwrap();
    let commands = select(&plan, false, false, true).unwrap();
    assert!(!commands.templates);
    let report = contract::compile(REPORT).unwrap();
    assert_eq!(
        select(&report, false, false, true).err().unwrap().0,
        "node.template"
    );
}

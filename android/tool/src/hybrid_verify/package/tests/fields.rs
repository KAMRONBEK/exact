use super::*;

#[test]
fn only_a_field_with_a_hint_size_or_choices_links_hint_paint() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let plan = hello_plan(
        dir.path(),
        r#"input aria-label="Books" placeholder=["Find books", "Find"]"#,
    );
    let sources = Features::for_plan(&plan)
        .kotlin_sources(&root, dir.path())
        .unwrap();
    assert!(sources.iter().any(|p| p.ends_with("fields/HintSize.kt")));
    for tag in ["input", "textarea"] {
        for part in ["", ":\n      ::placeholder:\n        font-size=16"] {
            let field = format!(r#"{tag} aria-label="Name" placeholder="Name"{part}"#);
            let plan = hello_plan(dir.path(), &field);
            let sources = Features::for_plan(&plan)
                .kotlin_sources(&root, dir.path())
                .unwrap();
            let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
            assert_eq!(has("fields/HintSize.kt"), !part.is_empty());
            assert_eq!(has("HintSizeStub.kt"), part.is_empty());
        }
    }
}

#[test]
fn only_a_decorated_field_selects_its_paint() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let spans = r#" decorations=TextDecorations(value=note, spans=[])"#;
    for field in ["input", "textarea"] {
        for paint in ["", spans] {
            let source = format!("component App:\n  state note = \"\"\n  action typed(value: string):\n    note = value\n  view:\n    {field} value=note input=typed aria-label=\"Note\"{paint}\n");
            let plan = contract::compile(&source).unwrap();
            let sources = Features::for_plan(&plan)
                .kotlin_sources(&root, dir.path())
                .unwrap();
            let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
            assert_eq!(has("fields/FieldDecorations.kt"), !paint.is_empty());
            assert_eq!(has("FieldDecorationsStub.kt"), paint.is_empty());
        }
    }
}

#[test]
fn only_a_markdown_field_selects_its_styles_and_commands() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (field, selected) in [
        ("", false),
        (r#" markup="none""#, false),
        (r#" markup="markdown""#, true),
    ] {
        let source = format!("component App:\n  state note = \"\"\n  view:\n    column:\n      text \"**a**\" markup=\"markdown\"\n      textarea bind=note aria-label=\"Note\"{field}\n");
        let features = Features::for_plan(&contract::compile(&source).unwrap());
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("fields/MarkdownField.kt"), selected, "{field}");
        assert_eq!(has("MarkdownFieldStub.kt"), !selected, "{field}");
        assert_eq!(
            features.jni_map().contains("MarkdownNative"),
            selected,
            "{field}"
        );
    }
}

#[test]
fn replacing_a_plain_selection_links_the_toolbar_without_markdown() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let source = r#"component App:
  state note = "Milk"
  action hide:
    setRangeText("note", "…")
  view:
    column:
      textarea id="note" bind=note aria-label="Note"
      button "Hide" press=hide retainFocus=true
"#;
    let build = |source: &str| Features::for_plan(&contract::compile(source).unwrap());
    let features = build(source);
    let focus = build(&source.replace(r#"setRangeText("note", "…")"#, r#"focus("note")"#));
    let replacement = "--cfg=exact_set_range_text";
    assert!(!focus.link_flags.contains(&replacement));
    assert!(features.link_flags.contains(&replacement));
    let sources = features.kotlin_sources(&root, dir.path()).unwrap();
    let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
    assert!(has("fields/FieldCommands.kt") && has("fields/FieldToolbar.kt"));
    assert!(has("MarkdownFieldStub.kt") && !has("fields/MarkdownField.kt"));
}

#[test]
fn caret_selects_the_scope_and_cursor_but_only_a_role_needs_the_palette() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (style, caret, dynamic) in [
        ("", false, false),
        (r##" caret-color="#123456""##, true, false),
        (r#" caret-color="AccentColor""#, true, true),
    ] {
        let body = format!(r#"input aria-label="Name"{style}"#);
        let features = Features::for_plan(&hello_plan(dir.path(), &body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("fields/Caret.kt"), caret, "{body}");
        assert_eq!(has("CaretStub.kt"), !caret, "{body}");
        assert_eq!(has("colours/ExactDynamicPalette.kt"), dynamic, "{body}");
        for flag in ["--cfg=exact_caret_color", "--cfg=exact_scene_admission"] {
            assert_eq!(features.link_flags.contains(&flag), caret, "{body}");
        }
    }
}

#[test]
fn only_a_field_selects_keyboard_motion() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let drag = r#"scroll keyboardDismissMode="on-drag" height=200:
      text "Hello""#;
    let chat = r#"column:
      scroll keyboardDismissMode="on-drag" height=200:
        text "Hello"
      input value="" aria-label="Name""#;
    for (body, moves, scheme) in [
        (r#"text "Hello""#, false, false),
        (r#"text "Hello" color-scheme="dark""#, false, false),
        (r#"input value="" aria-label="Name""#, true, false),
        (drag, false, false),
        (chat, true, false),
        (
            r#"textarea aria-label="Note" color-scheme="dark""#,
            true,
            true,
        ),
    ] {
        let sources = Features::for_plan(&hello_plan(dir.path(), body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("KeyboardMotionStub.kt"), !moves);
        assert_eq!(has("keyboard/KeyboardMotion.kt"), moves);
        assert_eq!(has("order/NodeViews.kt"), moves);
        assert_eq!(has("NodeViewsStub.kt"), !moves);
        assert_eq!(has("KeyboardDismissalStub.kt"), body != chat);
        assert_eq!(has("keyboard/KeyboardDismissal.kt"), body == chat);
        assert_eq!(has("FieldSchemeStub.kt"), !scheme);
        assert_eq!(has("fields/FieldScheme.kt"), scheme);
    }
}

/// `build.sh` and this builder choose the same editor for a field that grows.
#[cfg(unix)]
#[test]
fn a_growing_field_has_the_sources_and_flags_of_the_shell_build() {
    let script = include_str!("../../../../../hybrid/build.sh");
    let part = |from: &str, to: &str| {
        let part = &script[script.find(from).unwrap()..];
        &part[..part.find(to).unwrap() + to.len()]
    };
    let probe = [
        part("if [ \"$has_field_sizing\" = \"1\" ]", "\nfi\n"),
        part("if [ \"$has_vertical_input\" = \"1\" ]", "\nfi\n"),
        include_str!("../../../../../hybrid/host-sources.sh"),
        "printf '%s\\n' $rustflags \"$@\"",
    ]
    .concat();
    // The flags and the files of the editors, with their stubs.
    let editors = |lines: Vec<String>| {
        let mut names: Vec<String> = lines
            .iter()
            .map(|line| line.rsplit(['/', '=']).next().unwrap().to_owned())
            .filter(|name| {
                [
                    "GrowingField",
                    "VerticalInput",
                    "InputEditText",
                    "exact_field_sizing",
                    "exact_vertical_input",
                ]
                .iter()
                .any(|editor| name.starts_with(editor))
            })
            .collect();
        names.sort();
        names
    };
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (field, expected) in [
        (
            "textarea",
            &[
                "GrowingFieldStub.kt",
                "InputEditTextStub.kt",
                "VerticalInputStub.kt",
            ][..],
        ),
        (
            r#"textarea field-sizing="content""#,
            &[
                "GrowingField.kt",
                "InputEditTextStub.kt",
                "VerticalInputStub.kt",
                "exact_field_sizing",
            ],
        ),
        (
            r#"input field-sizing="content" -exact-text-axis="vertical""#,
            &[
                "GrowingField.kt",
                "InputEditText.kt",
                "VerticalInput.kt",
                "exact_field_sizing",
                "exact_vertical_input",
            ],
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state draft = \"\"\n  action edit(next: string):\n    draft = next\n  view:\n    {field} aria-label=\"Draft\" value=draft input=edit\n"
        ))
        .unwrap();
        let answer = |yes: bool| if yes { "1" } else { "0" };
        let shell = Command::new("/bin/sh")
            .args(["-ec", &probe])
            .env("host_dir", &root)
            .env("has_inputs", answer(crate::uses_single_line_inputs(&plan)))
            .env(
                "has_field_sizing",
                answer(exact_core_link::plan_uses_growing_textarea(&plan)),
            )
            .env(
                "has_vertical_input",
                answer(exact_core_link::plan_uses_vertical_input(&plan)),
            )
            .output()
            .unwrap();
        assert!(shell.status.success(), "{field}: {shell:?}");
        let shell = String::from_utf8(shell.stdout).unwrap();
        assert_eq!(
            editors(shell.lines().map(str::to_owned).collect()),
            expected,
            "build.sh: {field}"
        );
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let built = sources
            .iter()
            .map(|path| path.to_str().unwrap().to_owned())
            .chain(features.link_flags.iter().map(|flag| flag.to_string()))
            .collect();
        assert_eq!(editors(built), expected, "{field}");
    }
}

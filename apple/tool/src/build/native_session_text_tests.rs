//! Optional text sources in standalone and embedded hosts.

use super::{host_without, plan, refusals};
use crate::build::swift_link::text_sources;

#[test]
fn only_grouped_sections_link_the_table_fonts() {
    for (view, linked) in [
        (r#"text "Heading" font-weight=600"#, false),
        (
            r#"list listStyle="inset-grouped" height=300:
      section:
        header:
          text "Heading"
        row:
          text "Row""#,
            true,
        ),
    ] {
        let plan = plan(view);
        let mut sources = Vec::new();
        text_sources(&mut sources, true, true, &plan, None);
        let embedded = host_without("").emit(&plan).unwrap();
        if linked {
            assert!(host_without("typography").emit(&plan).is_err());
            assert!(embedded
                .required_sources
                .iter()
                .any(|p| p.ends_with("TextSizeCategory.swift")));
        }
        assert_eq!(
            embedded.required_cfgs.contains(&"exact_grouped_labels"),
            linked
        );
        for files in [sources, embedded.required_sources] {
            assert_eq!(
                files.iter().any(|p| p.ends_with("GroupedLabel.swift")),
                linked,
                "{view}"
            );
        }
    }
}

#[test]
fn only_a_plan_with_room_between_lines_links_it() {
    for (height, linked, leading) in [
        ("1.5", false, false),
        ("\"-exact-gap(4px)\"", true, false),
        ("\"-exact-tight\"", false, true),
        ("\"-exact-loose\"", false, true),
    ] {
        let plan = plan(&format!("text \"One\" line-height={height}"));
        let mut sources = Vec::new();
        text_sources(&mut sources, true, true, &plan, None);
        let host = host_without("").emit(&plan).unwrap();
        assert_eq!(host.swift.contains("func fontLine("), leading);
        if leading {
            assert!(!host.swift.contains("func workerLineRoom("));
        }
        assert_eq!(
            host.required_sources
                .iter()
                .any(|p| p.ends_with("TextSizeCategory.swift")),
            leading
        );
        for files in [sources, host.required_sources] {
            assert_eq!(
                files.iter().any(|p| p.ends_with("LineHeight.swift")),
                height.contains("tight"),
                "{height}"
            );
            let room = files.iter().any(|path| path.ends_with("LineRoom.swift"));
            assert_eq!(room, linked, "{height}: {files:?}");
        }
    }
}

#[test]
fn only_a_plan_with_type_options_links_them() {
    for (style, options, variants) in [
        ("font-variant-numeric=\"tabular-nums\"", false, false),
        ("font-variant-caps=\"small-caps\"", true, false),
        ("-exact-allows-tightening=\"true\"", true, false),
        ("-exact-symbol-variant=\"fill\"", false, true),
    ] {
        let swift = host_without("")
            .emit(&plan(&format!("text \"One\" {style}")))
            .unwrap()
            .swift;
        assert_eq!(
            swift.contains("kLowerCaseSmallCapsSelector"),
            options,
            "{style}"
        );
        assert_eq!(
            swift.contains("name.hasSuffix(\"+fill\")"),
            variants,
            "{style}"
        );
    }
}

#[test]
fn embedded_writing_mode_links_the_column_presenter() {
    let paragraph = plan(r#"text "今日" writing-mode="vertical-rl" height=130"#);
    assert!(refusals(host_without("typography"), &paragraph)
        .iter()
        .any(|(method, _)| method == "typography"));
    for host in [host_without(""), host_without("").title_sizing()] {
        let files = host.emit(&paragraph).unwrap().required_sources;
        for name in ["VerticalText", "UIKitColumns", "FittingWidth"] {
            let file = format!("{name}.swift");
            let count = files.iter().filter(|p| p.ends_with(&file)).count();
            assert_eq!(count, 1, "{file}");
        }
    }
}

#[test]
fn embedded_vertical_selection_links_the_reader_but_decoration_is_refused() {
    let reader = plan(r#"text "今日" writing-mode="vertical-rl" user-select="text""#);
    let files = host_without("").emit(&reader).unwrap().required_sources;
    for name in [
        "ColumnReader.swift",
        "ColumnSelection.swift",
        "SelectableParagraph.swift",
    ] {
        assert!(files.iter().any(|p| p.ends_with(name)), "{name}");
    }
    let decorated = plan(r#"text "今日" writing-mode="vertical-rl" text-decoration="underline""#);
    let message = host_without("").emit(&decorated).err().unwrap().to_string();
    assert!(
        message.contains("text-decoration") && message.contains("Remove"),
        "{message}"
    );
}

#[test]
fn embedded_vertical_menu() {
    let source = include_str!("../../tests/fields/paragraph.contract")
        .replace("text passage", r#"text passage writing-mode="vertical-rl""#);
    let files = host_without("")
        .emit(&contract::compile(&source).unwrap())
        .unwrap()
        .required_sources;
    for name in ["ParagraphMenu.swift", "ActionButtons.swift"] {
        assert_eq!(
            files.iter().filter(|p| p.ends_with(name)).count(),
            1,
            "{name}"
        );
    }
}

#[test]
fn embedded_paragraph_presenters_match_the_app() {
    use crate::build::swift_hooks::{window_hooks::attach_text_selection, SwiftHooks};
    let runs = r#":
      text "Read " font-size=14
      text "the " font-size=18
      text "terms" font-size=16 href="https://example.org/terms""#;
    for (view, reader) in [
        (r#"text "Hello""#.to_owned(), None),
        (format!("text{runs}"), None),
        (
            format!(r#"text user-select="text"{runs}"#),
            Some("TextSelection.swift"),
        ),
        (
            r#"text "Read" user-select="text""#.to_owned(),
            Some("SelectableParagraph.swift"),
        ),
    ] {
        let plan = plan(&view);
        let mut app = Vec::new();
        let mut hooks = SwiftHooks::default();
        let mixed = view.contains("href");
        text_sources(&mut app, mixed, mixed, &plan, None);
        if exact_core_plan::uses_text_selection(&plan) {
            attach_text_selection(&mut hooks, &plan, false, &mut app);
        }
        let embedded = host_without("").emit(&plan).unwrap();
        let files = embedded.required_sources;
        for path in app {
            // The embedder supplies styled measurement and the base label presenters.
            if [
                "TextStyle.swift",
                "TextMeasurement.swift",
                "FittingWidth.swift",
                "TextMeasureTypography.swift",
                "Typography.swift",
            ]
            .iter()
            .any(|name| path.ends_with(name))
            {
                continue;
            }
            assert_eq!(
                files.iter().filter(|p| **p == path).count(),
                1,
                "{view} {path:?}"
            );
        }
        for name in [
            "InlineParagraph.swift",
            "InlineControls.swift",
            "Href.swift",
            "LinkFeedbackControl.swift",
            "TextSelection.swift",
            "SelectableParagraph.swift",
        ] {
            let expected = match name {
                "TextSelection.swift" | "SelectableParagraph.swift" => reader == Some(name),
                _ => mixed,
            };
            assert_eq!(
                files.iter().filter(|p| p.ends_with(name)).count(),
                usize::from(expected),
                "{view} {name}"
            );
        }
        assert_eq!(
            embedded.required_flags.iter().any(|flag| flag == "HREFS"),
            mixed
        );
    }
}

fn styled_host() -> super::Host {
    super::Host::default()
        .appearance()
        .text_styles()
        .typography()
        .native_hints()
        .accessibility()
}

#[test]
fn embedded_links_supply_control_colour_and_navigation() {
    for view in [
        r#"text "Hello""#,
        r#"text:
      text "Read " font-size=14
      text "the " font-size=18
      text "terms" font-size=16 href="https://example.org/terms""#,
        r#"text "Terms" href="https://example.org/terms""#,
    ] {
        let bindings = styled_host().emit(&plan(view)).unwrap();
        let files = &bindings.required_sources;
        for file in ["Href.swift", "NativeInput.swift", "Control.swift"] {
            assert_eq!(
                files.iter().filter(|p| p.ends_with(file)).count(),
                usize::from(view.contains("href")),
                "{view} {file} {files:?}"
            );
        }
    }
}

#[test]
fn embedded_language_links_both_readers_with_the_archive() {
    for (view, linked) in [
        (r#"text "Bonjour" lang="fr""#, true),
        (r#"text "Hello""#, false),
    ] {
        let bindings = styled_host().emit(&plan(view)).unwrap();
        for file in [
            "TextLanguage.swift",
            "LabelLanguage.swift",
            "SpokenText.swift",
            "SceneSpeech.swift",
        ] {
            assert_eq!(
                bindings.required_sources.iter().any(|p| p.ends_with(file)),
                linked
            );
        }
        for name in [
            "exact_revision_text_languages",
            "exact_snapshot_text_language",
        ] {
            assert_eq!(bindings.header.contains(name), linked, "{name}");
        }
        assert_eq!(
            bindings.required_cfgs.contains(&"exact_text_language"),
            linked
        );
    }
}

#[test]
fn embedded_runs_require_their_host_services() {
    let atoms = contract::compile(include_str!("../../tests/fields/atoms.contract")).unwrap();
    let hover = plan(
        r#"text:
      text "Details" hover=over"#,
    );
    for (page, method) in [(&hover, "hover"), (&atoms, "images")] {
        assert!(
            refusals(host_without(method), page)
                .iter()
                .any(|(name, _)| name == method),
            "{method}"
        );
        let _ = host_without("").emit(page).unwrap();
    }
}

#[test]
fn embedded_controls_already_supply_link_colour() {
    let link = plan(r#"text "Terms" href="https://example.org/terms""#);
    for host in [styled_host().button(), styled_host().field()] {
        let files = host.emit(&link).unwrap().required_sources;
        assert!(!files.iter().any(|p| p.ends_with("Control.swift")));
    }
}

#[test]
fn embedded_atom_rows_and_presses_match_the_archive() {
    for pressed in [false, true] {
        let handler = if pressed { "atompress=read" } else { "" };
        let page = contract::compile(&format!(
            r#"atom who link="who:"
component App:
  state name = ""
  action read(e: AtomEvent):
    name = e.source
  view:
    text "[Sam](who:1)" markup="markdown" atoms="who" atomFaces=[] {handler}
"#
        ))
        .unwrap();
        let bindings = styled_host().images().emit(&page).unwrap();
        assert!(bindings.required_cfgs.contains(&"exact_apple_markdown"));
        assert!(bindings.required_cfgs.contains(&"exact_inline_atoms"));
        assert_eq!(
            bindings.required_cfgs.contains(&"exact_atom_press"),
            pressed
        );
        for file in ["NativeInput.swift", "AtomControl.swift"] {
            assert_eq!(
                bindings.required_sources.iter().any(|p| p.ends_with(file)),
                pressed,
                "{file}"
            );
        }
        if pressed {
            assert!(refusals(super::Host::default(), &page)
                .iter()
                .any(|(name, _)| name == "accessibility"));
        }
    }
}

#[test]
fn only_keyboard_controls_with_a_listener_link_the_focus_observer() {
    use crate::build::captured_inputs::CapturedInputs;
    for (view, observes) in [
        (r#"button "Open""#, false),
        (r#"button "Open" focusin=go"#, true),
        (
            r#"column focusout=go:
      button "Open" appearance="none""#,
            true,
        ),
        (
            r#"column focusin=go:
      input aria-label="Name""#,
            false,
        ),
        (
            r#"column:
      input aria-label="Name" focusin=go
      button "Open""#,
            false,
        ),
    ] {
        let plan = plan(view);
        let bindings = host_without("").emit(&plan).unwrap();
        let linked = |name: &str| bindings.required_sources.iter().any(|s| s.ends_with(name));
        assert_eq!(linked("ControlEvents.swift"), observes, "{view}");
        assert_eq!(
            bindings.required_cfgs.contains(&"exact_control_events"),
            observes,
            "{view}"
        );
        assert_eq!(
            bindings.swift.contains("didUpdateFocus"),
            observes,
            "{view}"
        );
        if observes {
            assert!(linked("NativeInput.swift"));
            assert!(
                CapturedInputs::for_plan(&plan, false, false, false, false)
                    .unwrap()
                    .shown
            );
        }
    }
}

#[test]
fn a_button_can_name_a_key_box_as_the_other_element_without_an_editor() {
    for (other, pairs) in [
        ("text \"Note\"", false),
        ("view tabindex=0 keydown=hear", true),
    ] {
        let page = contract::compile(&format!(
            r#"component App:
  state last = ""
  action left(e: FocusEvent):
    last = e.relatedTarget ?? ""
  action hear(key: string):
    last = key
  view:
    column focusout=left:
      button "Open"
      {other}
"#
        ))
        .unwrap();
        let bindings = super::Host::default()
            .heading()
            .button()
            .native_hints()
            .accessibility()
            .field_keys()
            .command_drain()
            .emit(&page)
            .unwrap();
        let linked = |name: &str| bindings.required_sources.iter().any(|s| s.ends_with(name));
        assert!(linked("ControlEvents.swift"));
        assert_eq!(linked("KeySurface.swift"), pairs);
        assert_eq!(linked("FocusPairs.swift"), pairs);
    }
}

#[test]
fn embedded_plain_areas_use_the_same_lines_as_standalone_editors() {
    let field = || {
        super::Host::default()
            .field()
            .native_hints()
            .command_drain()
            .text_styles()
            .typography()
    };
    let fixed = r#"textarea aria-label="Note" height=24"#;
    for (view, host, supply, named) in [
        (fixed, field().textarea(), true, false),
        (fixed, field().textarea().growing_textarea(), false, false),
        (
            r#"textarea aria-label="Note" field-sizing="content""#,
            field().textarea().growing_textarea(),
            false,
            false,
        ),
        (
            r#"textarea aria-label="Note" font-family="Georgia, serif""#,
            field().textarea().growing_textarea(),
            false,
            true,
        ),
    ] {
        let plan = plan(view);
        let bindings = host.emit(&plan).unwrap();
        let copies = |file: &str| {
            bindings
                .required_sources
                .iter()
                .filter(|path| path.ends_with(file))
                .count()
        };
        for name in ["NormalBox.swift", "LayoutLines.swift", "EditorLines.swift"] {
            assert_eq!(copies(name), 1, "{view} {name}");
        }
        // Styled measurement already supplies the width helpers.
        assert_eq!(copies("FittingWidth.swift"), 0, "{view}");
        assert_eq!(copies("GrowingTextArea.swift"), usize::from(supply));
        assert_eq!(copies("NormalLine.swift"), usize::from(named));
        assert!(bindings.swift.contains("return GrowingTextArea.self"));
        assert!(host_without("typography").emit(&plan).is_err());
    }
    let input = field()
        .textarea()
        .growing_textarea()
        .emit(&plan(r#"input aria-label="Name""#))
        .unwrap();
    assert!(!input
        .required_sources
        .iter()
        .any(|path| path.ends_with("EditorLines.swift")));
}

#[test]
fn embedded_reader_without_an_editor_uses_the_fonts_of_its_lines() {
    let page = plan(r#"text "Read" user-select="text" font-family="Georgia, serif""#);
    let files = host_without("").emit(&page).unwrap().required_sources;
    let linked = |name: &str| files.iter().any(|path| path.ends_with(name));
    assert!(linked("ReaderLayout.swift") && linked("LayoutLines.swift"));
    assert!(!linked("EditorLines.swift"));
}

#[test]
fn embedded_reader_and_editor_share_the_line_layout() {
    let page = plan(
        r#"column:
      textarea aria-label="Note" height=24
      text "Read" user-select="text" font-family="Georgia, serif""#,
    );
    let files = host_without("").emit(&page).unwrap().required_sources;
    for name in [
        "SelectableParagraph.swift",
        "ReaderLayout.swift",
        "NormalLine.swift",
        "LayoutLines.swift",
        "EditorLines.swift",
    ] {
        assert_eq!(
            files.iter().filter(|p| p.ends_with(name)).count(),
            1,
            "{name}"
        );
    }
}

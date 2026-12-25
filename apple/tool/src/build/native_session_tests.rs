use super::Host;

macro_rules! methods {
    ($($method:ident)+) => {
        const METHODS: &[&str] = &[$(stringify!($method)),+];

        /// The full host without the named method.
        fn host_without(name: &str) -> Host {
            let mut host = Host::default();
            $(if stringify!($method) != name {
                host = host.$method();
            })+
            host
        }
    };
}

methods! {
    appearance heading text_styles typography button field padded_fields spaced_fields field_input field_keys
    textarea growing_textarea native_hints images material box_shadow transform hover
    visual_effects test_identifiers scene_content accessibility row_recycle scroll scroll_touch
    viewport fold_env clock alerts gestures gesture_commits layout_pan command_drain reports
    navigation
}

const ALERT: &str = r#"column(id="warn", popover="auto", role="alertdialog"):
      text "A"
      button "Close" press=go popovertarget="warn" popovertargetaction="hide""#;

fn plan(view: &str) -> exact_plan::Plan {
    let when = |word, source| if view.contains(word) { source } else { "" };
    let routes = when("nav", "routes nav:\n  tab home \"/\"\n");
    let viewport = when("vp.", "resource vp = exactViewport() as shape Viewport");
    let find = when(
        "=find",
        "action find:\n    selectText(\"a\")\n    setRangeText(\"a\", \"New\")",
    );
    let source = format!(
        r#"type Viewport = {{ safeAreaTop: number, keyboardHeight: number }}
{routes}component App:
  state text = ""
  state open = false
  state x = 0
  {viewport}
  action edit(next: string):
    text = next
  action go:
    text = "Done"
  action over(hovered: bool):
    open = hovered
  action shift(dx: number, dy: number):
    x = x + dx
  {find}
  view:
    {view}
"#
    );
    contract::compile(&source).unwrap_or_else(|error| panic!("{view}: {error}"))
}

/// Each method that the refusal names, with what it says to add.
fn refusals(host: Host, plan: &exact_plan::Plan) -> Vec<(String, String)> {
    let error = host.emit(plan).err().map(|error| error.to_string());
    let line = |line: &str| {
        let (method, link) = line.split_once("() and add ").unwrap();
        let method = method.split_whitespace().next_back().unwrap();
        (method.to_owned(), link.trim_end_matches('.').to_owned())
    };
    error.iter().flat_map(|e| e.lines()).map(line).collect()
}

#[test]
fn letter_spacing_links_only_the_editor_that_draws_it() {
    use crate::selection::{growing_textarea, spaced_field};
    for (view, editors) in [
        (r#"input aria-label="Code""#, (false, false)),
        (r#"input aria-label="Code" letter-spacing=2"#, (true, false)),
        (
            r#"textarea aria-label="Note" letter-spacing=2"#,
            (false, true),
        ),
        // A control takes no spacing from its parents.
        (
            "column letter-spacing=2:\n      input aria-label=\"Code\"",
            (false, false),
        ),
    ] {
        let plan = plan(view);
        assert_eq!(
            (spaced_field(&plan), growing_textarea(&plan)),
            editors,
            "{view}"
        );
    }
}

#[test]
fn seeded_each_missing_need_is_refused_by_name() {
    let views = [
        (
            "appearance",
            r##"column background-color="#ff0000":
      text "A""##,
        ),
        ("heading", r#"text "Title" role="heading""#),
        ("text_styles", r#"text "A" font-size=20"#),
        ("typography", r#"text "A" letter-spacing=2"#),
        ("button", r#"button "Save""#),
        ("field", r#"input aria-label="Name" submit=go"#),
        ("padded_fields", r#"input aria-label="Name" padding=8"#),
        (
            "spaced_fields",
            r#"input aria-label="Code" letter-spacing=2"#,
        ),
        (
            "field_input",
            r#"input aria-label="Name" value=text input=edit"#,
        ),
        (
            "field_keys",
            r#"column keydown=edit:
      text "A""#,
        ),
        ("textarea", r#"textarea aria-label="Note""#),
        (
            "growing_textarea",
            r#"textarea aria-label="Note" field-sizing="content""#,
        ),
        (
            "native_hints",
            r#"input aria-label="Code" value=text input=edit maxlength=4"#,
        ),
        ("images", r#"image "a.png" width=8 height=8"#),
        (
            "material",
            r#"column backgroundMaterial="regular":
      text "A""#,
        ),
        (
            "box_shadow",
            r#"column box-shadow="0 1px 2px black":
      text "A""#,
        ),
        (
            "transform",
            r#"column rotate="4deg":
      text "A""#,
        ),
        (
            "hover",
            r#"column hover=over:
      text "A""#,
        ),
        ("visual_effects", r#"text "A" opacity=0.6"#),
        ("test_identifiers", r#"text "A" testId="a""#),
        ("scene_content", ALERT),
        (
            "accessibility",
            r#"column role="status":
      text "A""#,
        ),
        (
            "row_recycle",
            r#"list height=200:
      for i in range(40) key=i:
        text "A""#,
        ),
        (
            "scroll",
            r#"scroll height=80:
      text "A""#,
        ),
        (
            "scroll_touch",
            r#"scroll height=80:
      button "Save""#,
        ),
        ("viewport", r#"text vp.safeAreaTop.toString()"#),
        ("fold_env", r#"text vp.keyboardHeight.toString()"#),
        (
            "clock",
            r#"column rotate=(open ? "4deg" : "0deg") transition="rotate 1s":
      text "A""#,
        ),
        ("alerts", ALERT),
        (
            "gestures",
            r#"column gesture="pan(x)":
      text "A""#,
        ),
        (
            "gesture_commits",
            r#"column gesture="long-press" longpress=go:
      text "A""#,
        ),
        (
            "layout_pan",
            r#"column pan=shift:
      text "A""#,
        ),
        (
            "command_drain",
            r#"column:
      input id="a" aria-label="A"
      button "Find" press=find"#,
        ),
        (
            "reports",
            r#"list height=200:
      for i in range(40) key=i:
        text "A""#,
        ),
        (
            "navigation",
            r#"column:
      for entry in stack(nav) key=entry.id:
        text entry.name"#,
        ),
    ];
    assert_eq!(views.map(|(method, _)| method), METHODS);
    for (method, view) in views {
        let plan = plan(view);
        let missing = refusals(host_without(method), &plan);
        assert_eq!(missing.len(), 1, "{method}: {missing:?}");
        assert_eq!(missing[0].0, method);
        let full = host_without("").emit(&plan).unwrap();
        // The message names a file that exists, and the define that the full host returns.
        for word in missing[0].1.split_whitespace() {
            if word.ends_with(".swift") {
                assert!(crate::root().join(word).is_file(), "{method}: {word}");
            } else if word.len() > 1 && !word.contains(|c: char| c.is_lowercase()) {
                let flags = &full.required_flags;
                assert!(flags.iter().any(|f| f == word), "{method}: {word}");
            }
        }
        let mut files = full.required_sources;
        assert!(files.iter().all(|file| file.is_file()), "{files:?}");
        let count = files.len();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), count, "{method} repeats a file");
    }
}

#[test]
fn seeded_a_presenter_without_its_companion_is_refused_by_name() {
    let plain = plan("text \"Ready\"");
    assert!(Host::default().emit(&plain).is_ok());
    for (host, companions) in [
        (Host::default().hover(), &["appearance", "native_hints"][..]),
        (Host::default().field_input(), &["field"]),
        (Host::default().field_keys(), &["native_hints"]),
        (Host::default().growing_textarea(), &["field", "textarea"]),
        (Host::default().padded_fields(), &["field", "native_hints"]),
        (Host::default().gestures(), &["appearance", "native_hints"]),
        (
            Host::default().gesture_commits(),
            &["appearance", "native_hints", "gestures"],
        ),
        (
            Host::default().layout_pan(),
            &["appearance", "native_hints", "transform"],
        ),
        (Host::default().scroll_touch(), &["scroll"]),
        (
            Host::default().alerts(),
            &["native_hints", "scene_content", "accessibility"],
        ),
    ] {
        let named = refusals(host, &plain).into_iter().map(|(method, _)| method);
        assert_eq!(named.collect::<Vec<_>>(), companions);
    }
}

#[test]
fn seeded_a_field_without_submit_keeps_the_delivery_stubs() {
    let plan = plan("input aria-label=\"Name\" value=text input=edit");
    let field = || Host::default().field().field_input().command_drain();
    let bindings = field().emit(&plan).unwrap();
    for name in [
        "let exact_session_field_edit_queued",
        "func discardFieldDraft<",
        "func rememberFieldDelivery(",
        "func settleFieldDelivery(",
        "func clearRecycledFieldSubmit(",
    ] {
        assert_eq!(bindings.swift.matches(name).count(), 1, "{name}");
    }
    assert!(!bindings.swift.contains("postFieldSubmit"));
}

#[test]
fn seeded_button_hosts_link_the_configuration_and_read_overrides_with_native_hints() {
    let plan = plan("button \"Save\"");
    let config = crate::root().join("apple/glass/ButtonConfiguration.swift");
    let button = || Host::default().button().heading();
    for (host, face) in [(button(), false), (button().native_hints(), true)] {
        let b = host.emit(&plan).unwrap();
        assert!(b.required_sources.contains(&config));
        assert_eq!(b.swift.contains("func sceneButtonFace("), face);
    }
}

#[test]
fn seeded_password_capture_uses_the_same_entry_in_c_and_swift() {
    let entry = "exact_clock_shown_text_with_capture(";
    let host = || Host::default().field().native_hints().command_drain();
    for (kind, secure) in [("password", true), ("text", false)] {
        let plan = plan(&format!("input type=\"{kind}\" aria-label=\"Name\""));
        let bindings = host().emit(&plan).unwrap();
        assert_eq!(bindings.header.contains(entry), secure);
        assert_eq!(bindings.swift.contains(entry), secure);
        assert_eq!(bindings.swift.contains("composingFields"), secure);
    }
}

#[test]
fn seeded_host_commands_work_with_a_plan_that_has_no_commands_yet() {
    let plan = plan("text \"Ready\"");
    for (host, command_drain) in [
        (Host::default(), false),
        (Host::default().command_drain(), true),
        (Host::default().field().command_drain(), true),
    ] {
        let bindings = host.emit(&plan).unwrap();
        let entry = "let acknowledgeFieldCommands = exact_clock_shown_acknowledge_host_commands\n";
        assert_eq!(
            bindings.swift.matches(entry).count(),
            usize::from(command_drain)
        );
        let file = crate::root().join("apple/swift/FieldCommands.swift");
        assert_eq!(bindings.required_sources.contains(&file), command_drain);
    }
}

#[test]
fn seeded_editor_commands_bring_their_sources() {
    let plan = plan(
        r#"column:
      input id="a" aria-label="A"
      button "Find" press=find"#,
    );
    let bindings = host_without("").emit(&plan).unwrap();
    for file in [
        "apple/selection/TextReplacement.swift",
        "apple/swift/ReplaceText.swift",
        "apple/swift/SelectEditorText.swift",
        "apple/swift/FieldCommands.swift",
        "apple/swift/FieldFocus.swift",
    ] {
        let path = crate::root().join(file);
        assert!(bindings.required_sources.contains(&path), "{file}");
    }
}

#[test]
fn seeded_an_alert_host_links_the_updates_of_an_open_alert() {
    let bindings = host_without("").emit(&plan(ALERT)).unwrap();
    let path = crate::root().join("apple/swift/AlertUpdate.swift");
    assert!(bindings.required_sources.contains(&path));
}

#[test]
fn a_format_command_needs_the_markdown_editor_of_the_product_builder() {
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
    let refused = host_without("").emit(&plan).err().unwrap();
    assert!(refused
        .to_string()
        .contains("command.format requires the product builder"));
}

#[test]
fn seeded_gesture_commits_link_a_bridge_even_before_the_first_handler() {
    let linked = Host::default()
        .appearance()
        .native_hints()
        .gestures()
        .gesture_commits()
        .emit(&plan("text \"Ready\""))
        .unwrap();
    assert!(linked.swift.contains("func dispatchGestureCommit("));
    assert!(!linked.gesture_header.is_empty());
    for file in [
        "motion/GestureEvents.swift",
        "motion/NoReorder.swift",
        "haptics/HapticFeedback.swift",
    ] {
        let path = crate::root().join("apple").join(file);
        assert!(linked.required_sources.contains(&path), "{file}");
    }
}

#[test]
fn seeded_layout_pans_install_native_input_without_a_commit_dispatcher() {
    let pan = || {
        Host::default()
            .layout_pan()
            .transform()
            .appearance()
            .native_hints()
    };
    let compile = |child: &str| {
        plan(&format!(
            "column pan=shift panrelease=shift pancancel=go:\n      {child}"
        ))
    };
    let bindings = pan().emit(&compile("view")).unwrap();
    assert!(bindings.gesture_header.is_empty());
    assert!(bindings.swift.contains("return LayoutPan"));
    assert!(!bindings.swift.contains("dispatchGestureCommit"));
    let receiver = "exact_clock_shown_install_gesture_receiver";
    assert!(bindings.header.contains(receiver));
    assert!(bindings.swift.contains(&format!("{receiver}(session)")));
    for child in [
        r#"view gesture="long-press" longpress=go"#,
        r#"view gesture="pan(x)" panrelease=shift"#,
    ] {
        let mixed = compile(child);
        let missing = refusals(pan(), &mixed)
            .into_iter()
            .map(|(method, _)| method);
        assert_eq!(missing.collect::<Vec<_>>(), ["gestures", "gesture_commits"]);
        let both = pan().gestures().gesture_commits().emit(&mixed).unwrap();
        assert!(both.swift.contains("func dispatchGestureCommit("));
        assert!(both.swift.contains("return LayoutPan"));
    }
    let passive = compile(r#"view gesture="pan(x)""#);
    let bindings = pan().gestures().emit(&passive).unwrap();
    assert!(!bindings.swift.contains("dispatchGestureCommit"));
}

#[test]
fn seeded_pan_companions_follow_the_axis_and_selectable_text() {
    let plan = plan(
        r#"column pan=shift touch-action="pan-y":
      text "Word" user-select="text""#,
    );
    let bindings = host_without("").emit(&plan).unwrap();
    for file in ["AxisLayoutPan.swift", "PanSelection.swift"] {
        assert!(
            bindings.required_sources.iter().any(|s| s.ends_with(file)),
            "{file}"
        );
    }
}

#[test]
fn seeded_tap_handlers_receive_the_requested_positions() {
    let plan = contract::compile(include_str!(
        "../../../../contract/tests/fixtures/tap-positions.contract"
    ))
    .unwrap();
    let bindings = host_without("").emit(&plan).unwrap();
    assert!(bindings.swift.contains("touch.location(in: target)"));
}

#[test]
fn seeded_maxlength_installs_field_policy_for_an_input_only_editor() {
    let plan = plan("input value=text input=edit maxlength=4 aria-label=\"Draft\"");
    let linked = Host::default()
        .field()
        .field_input()
        .native_hints()
        .command_drain()
        .emit(&plan)
        .unwrap();
    assert!(linked
        .swift
        .contains("exact_clock_shown_install_field_policy(session)"));
    assert!(linked
        .required_sources
        .iter()
        .any(|p| p.ends_with("FieldLength.swift")));
    for flags in [["-D", "FIELD_POLICY"], ["-Xcc", "-DNATIVE_HINTS"]] {
        assert!(linked.required_flags.windows(2).any(|pair| pair == flags));
    }
}

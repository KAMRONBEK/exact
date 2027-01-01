use super::*;

struct App;
impl exact_windows::Calls for App {
    fn call(&mut self, _: &str, _: &[exact_plan::Value], _: exact_windows::Answer) {
        panic!("no application calls")
    }
}
impl exact_windows::Sources for App {
    const NAMES: &'static [&'static str] = &[];
    const SINGLE_INPUT: bool = true;
}
const SOURCE: &str = r#"component App:
  state query = ""
  action update(value: string):
    query = value
  view:
    column height="100%":
      input value=query input=update placeholder="Filter" aria-label="Filter" maxlength=80 inputmode="search" height=38
      text query testId="result"
      list virtualized=true estimated-item-height=32 flex=1:
        for item in ["Tea", "海🦊", "海"].filter(x => x.includes(query)) key=item:
          text item height=32 testId=item
"#;
#[test]
fn seeded_native_replacement_needs_a_linked_unique_editor() {
    let source = r#"component App:
  state query = ""
  action update(value: string):
    query = value
  action fill:
    setRangeText("query", "Tea")
  view:
    column:
      button "Fill" press=fill testId="fill" height=32
      input id="query" value=query input=update aria-label="Filter" maxlength=80 height=38
"#;
    let boot = |source: &str| {
        Display::with_calls(
            contract::compile(source).unwrap(),
            App,
            (360, 200),
            96,
            || {},
        )
    };
    #[cfg(not(feature = "range-text"))]
    assert!(boot(source).err().unwrap().contains("setRangeText"));
    #[cfg(feature = "range-text")]
    {
        for command in ["setRangeText(\"query\", \"second\")", "focus(\"fill\")"] {
            let repeated = source.replace("  view:", &format!("    {command}\n  view:"));
            assert!(boot(&repeated).err().unwrap().contains("one setRangeText"));
        }
        for (source, accepted) in [
            (source.replace("id=\"query\"", "id=\"other\""), false),
            (
                source.replace("testId=\"fill\"", "id=\"query\" testId=\"fill\""),
                false,
            ),
            (source.to_owned(), true),
        ] {
            let mut app = boot(&source).unwrap();
            app.dispatch(Expose, |f, _| Ok(f)).unwrap();
            app.host.press(app.host.find("fill").unwrap()).unwrap();
            assert_eq!(app.take_replacement().is_some(), accepted);
            if accepted {
                app.host.press(app.host.find("fill").unwrap()).unwrap();
                let (face, shown) = app.input_face().unwrap();
                let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
                let edit = draft.replace(0..0, "Coffee").unwrap().unwrap();
                app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
                assert!(app.take_replacement().is_none());
                assert_eq!(app.host.field_text(face.field.node), "Coffee");
            }
        }
    }
}

#[test]
fn seeded_input_error_names_the_field_and_assignment_order() {
    let source = SOURCE
        .replace("  action update", "  state row = 1\n  action update")
        .replace("query = value", "row = 0\n    query = value");
    let plan = contract::compile(&source).unwrap();
    let error = Display::with_calls(plan, App, (360, 200), 96, || {})
        .err()
        .expect("accepted a reset before the input assignment");
    assert!(
        error.contains("query") && error.contains("first"),
        "{error}"
    );
    let corrected = source.replace("row = 0\n    query = value", "query = value\n    row = 0");
    let plan = contract::compile(&corrected).unwrap();
    Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
}
#[test]
fn seeded_filter_clears_transient_keys_with_an_empty_list_only() {
    let source = SOURCE
        .replace(
            "  action update",
            "  state keys: string[] = [\"a\"]\n  action update",
        )
        .replace("query = value", "query = value\n    keys = []")
        .replace("text query", "text `Selected ${keys.length}`");
    let open =
        |s: &str| Display::with_calls(contract::compile(s).unwrap(), App, (360, 200), 96, || {});
    let mut app = open(&source).unwrap();
    app.dispatch(Expose, |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected 1"));
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "海").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Selected 0"));
    for rhs in ["[value]", "[\"d\"]", "keys.slice(0, 0)"] {
        assert!(open(&source.replace("keys = []", &format!("keys = {rhs}"))).is_err());
    }
    assert!(open(&source.replace("[\"a\"]", "[\"a\"] persist")).is_err());
}
#[test]
fn seeded_field_colours_follow_the_local_scheme_without_remounting() {
    let open = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let mut app = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
        app.dispatch(Expose, |f, _| Ok(f)).unwrap();
        app
    };
    let mut display = open(SOURCE);
    let (face, frame) = display.input_face().unwrap();
    assert_eq!(face.colors, None);
    let mut draft = exact_windows_editor::Document::new(face.field, frame, "").unwrap();
    let edit = draft.replace(0..0, "海🦊").unwrap().unwrap();
    display
        .deliver(display.targets().edit(edit), |f, _| Ok(f))
        .unwrap();
    display.host.set_dark(true);
    display.dispatch(Tick, |f, _| Ok(f)).unwrap();
    let dark = display.input_face().unwrap().0;
    let (paper, ink) = dark.colors.expect("dark field colours");
    assert!(paper < ink);
    assert_eq!(dark.field, face.field);
    assert_eq!(display.host.field_text(face.field.node), "海🦊");
    let local = open(&SOURCE.replace("column height", "column color-scheme=\"dark\" height"));
    assert_eq!(local.input_face().unwrap().0.colors, dark.colors);
    let source = SOURCE.replace("query = \"\"", "query = \"Tea\"").replace(
            "input value",
            r##"input appearance="none" background-color="#2468ac" border-width=0 color="white" value"##,
        );
    let bare = &open(&source).host;
    let frame = &bare.presented().unwrap().frame;
    assert_eq!(frame.pixel(0, 8), Some(0xff24_68ac));
    assert!(
        frame.pixels[..360 * 38].contains(&0xffff_ffff),
        "white text"
    );
    display.host.set_dark(false);
    display.dispatch(Tick, |f, _| Ok(f)).unwrap();
    assert_eq!(display.input_face().unwrap().0.colors, None);
    assert_eq!(display.host.field_text(face.field.node), "海🦊");
}

#[test]
fn a_resize_gives_an_open_editor_the_hint_that_fits() {
    let source = SOURCE.replace("\"Filter\" aria", "[\"Filter by name\", \"Filter\"] aria");
    let plan = contract::compile(&source).unwrap();
    let mut display = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let (face, mut version) = display.input_face().unwrap();
    let (field, mut hint) = (face.field, face.placeholder);
    for (width, expected) in [
        (360, "Filter by name"),
        (80, "Filter"),
        (360, "Filter by name"),
    ] {
        let resize = Resize((width, 200), 96);
        display.dispatch(resize, |f, _| Ok(f)).unwrap();
        let (face, next) = display.input_face().unwrap();
        // The window places the editor again for a new version.
        assert!(next > version || face.placeholder == hint, "{width}");
        (hint, version) = (face.placeholder, next);
        assert_eq!(hint.as_ref().unwrap().text, expected, "{width}");
        assert_eq!(face.field, field);
    }
    // No hint changes at one width, and none comes or goes.
    let source = SOURCE.replace("\"Filter\" aria", "[query, \"Filter\"] aria");
    let plan = contract::compile(&source).unwrap();
    let refused = Display::with_calls(plan, App, (360, 200), 96, || {}).err();
    assert_eq!(refused.as_deref(), Some("use a constant placeholder"));
}

#[test]
fn seeded_textarea_preserves_rows_and_rejects_invalid_replacements() {
    let source = SOURCE.replace("input value", "textarea value");
    let plan = contract::compile(&source).unwrap();
    let mut display = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
    let show = |f, _| Ok(f);
    display.dispatch(Expose, show).unwrap();
    let (face, shown) = display.input_face().unwrap();
    assert!(face.multiline);
    let targets = display.targets();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "青\t3\n🦊\t4").unwrap().unwrap();
    for text in ["\0".to_owned(), "\r".to_owned(), "🦊".repeat(41)] {
        let mut invalid = edit.clone();
        invalid.inserted = text;
        assert!(display.deliver(targets.edit(invalid), show).is_err());
        assert_eq!(display.host.field_text(face.field.node), "");
    }
    display.deliver(targets.edit(edit), show).unwrap();
    assert_eq!(display.host.field_text(face.field.node), "青\t3\n🦊\t4");
    let edit = draft.replace(3..4, "\n茶\n").unwrap().unwrap();
    display.deliver(targets.edit(edit), show).unwrap();
    assert_eq!(display.host.field_text(face.field.node), "青\t3\n茶\n🦊\t4");
}

#[test]
fn seeded_preview_checks_field_limits_before_launch() {
    let preview = |source: &str| {
        exact_windows::Program::preview(&contract::compile(source).unwrap().encode(), "/")
    };
    preview(SOURCE).unwrap();
    let named = SOURCE
        .replace(
            "      input value",
            "      let caption = \"Filter\"\n      let limit = 80\n      input value",
        )
        .replace(
            "aria-label=\"Filter\" maxlength=80",
            "aria-label=caption maxlength=limit",
        );
    preview(&named).unwrap();
    for invalid in [
        SOURCE.replace("maxlength=80", "maxlength=0"),
        SOURCE.replace("maxlength=80", "maxlength=5000"),
        SOURCE.replace("maxlength=80", "maxlength=-1"),
        SOURCE.replace("maxlength=80", "maxlength=4294967296"),
        SOURCE
            .replace("maxlength=80", "maxlength=1")
            .replace("query = \"\"", "query = \"🦊\""),
    ] {
        assert!(
            matches!(preview(&invalid), Err(e) if e.contains("maxlength")),
            "{invalid}"
        );
    }
}

/// `--check` admits what a launch admits. A window would keep the process alive.
#[cfg(windows)]
#[test]
fn seeded_check_answers_for_a_plan_without_a_window() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("app.plan");
    let check = |source: &str| {
        std::fs::write(&path, contract::compile(source).unwrap().encode()).unwrap();
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_exact-windows"));
        let output = command.arg("--check").arg(&path).output().unwrap();
        let reason = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), reason)
    };
    assert_eq!(check(SOURCE), (true, String::new()));
    let (admitted, reason) = check(&SOURCE.replace("maxlength=80", "maxlength=0"));
    assert!(!admitted && reason.contains("maxlength"), "{reason}");
}

#[test]
fn seeded_input_rejects_other_writers_and_invalid_limits() {
    let input = SOURCE.lines().find(|s| s.contains("input value")).unwrap();
    for invalid in [
        SOURCE.replace("input value", "textarea value").replace(
            "state query = \"\"",
            "state base = \"sea\"\n  state query = base.toLowerCase()",
        ),
        SOURCE.replace("query = value", "query = value.toLowerCase()"),
        SOURCE.replace("query = value", "query = value\n    query = \"other\""),
        SOURCE
            .replace("  action update", "  state row = 0\n  action update")
            .replace("query = value", "query = value\n    row = value.length"),
        SOURCE
            .replace(
                "  action update",
                "  state row = 1 persist\n  action update",
            )
            .replace("query = value", "query = value\n    row = 0"),
        SOURCE.replace("maxlength=80", "maxlength=4097"),
        SOURCE.replace("maxlength=80", "maxlength=0"),
        SOURCE.replace("input=update", "readonly=true"),
        SOURCE.replace(input, &format!("{input}\n{input}")),
        SOURCE
            .replace("  view:", "  action reset:\n    query = \"\"\n  view:")
            .replace(
                "      text query",
                "      button \"Reset\" press=reset\n      text query",
            ),
        SOURCE.replace(
            "      text query",
            "      button \"Reset\" press=update(\"\")\n      text query",
        ),
    ] {
        let plan = contract::compile(&invalid).unwrap();
        assert!(
            Display::with_calls(plan, App, (360, 200), 96, || {}).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn seeded_submit_uses_the_current_draft_without_becoming_a_writer() {
    let source = SOURCE
        .replace(
            "  action update",
            "  state term = \"Waiting\"\n  action search:\n    term = query\n  action update",
        )
        .replace("input=update", "submit=search input=update")
        .replace("text query", "text term");
    let open =
        |s: &str| Display::with_calls(contract::compile(s).unwrap(), App, (360, 200), 96, || {});
    let mut app = open(&source).unwrap();
    assert!(open(&source.replace("term = query", "query = \"\"")).is_err());
    assert!(contract::compile(&source.replace("input value", "textarea value")).is_err());
    let show = |frame, _| Ok(frame);
    app.dispatch(Expose, show).unwrap();
    let (face, shown) = app.input_face().unwrap();
    assert!(face.submit);
    let field = face.field;
    let mut draft = exact_windows_editor::Document::new(field, shown, "").unwrap();
    let targets = app.targets();
    let edit = draft.replace(0..0, "海🦊").unwrap().unwrap();
    let submit = targets.submit(field, shown, edit.revision);
    app.dispatch(FieldFocus(true), show).unwrap();
    let mut pending = None;
    let mut input = Some(submit);
    let event = app
        .sample(targets.edit(edit), &mut pending, || input.take())
        .unwrap();
    app.deliver(event, show).unwrap();
    let submit = pending.unwrap();
    assert!(app.input_face().unwrap().1 > shown);
    let mut replaced = field;
    replaced.generation += 1;
    for invalid in [
        targets.submit(field, shown, 0),
        targets.submit(field, shown, 2),
        targets.submit(field, 0, 1),
        targets.submit(field, u64::MAX, 1),
        targets.submit(replaced, shown, 1),
        exact_windows::Targets::default().submit(field, shown, 1),
    ] {
        app.deliver(invalid, show).unwrap();
    }
    app.dispatch(FieldFocus(false), show).unwrap();
    app.deliver(targets.submit(field, shown, 1), show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("Waiting"));
    app.dispatch(FieldFocus(true), show).unwrap();
    app.deliver(submit, show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("海🦊"));
    let clear = draft.replace(0..3, "").unwrap().unwrap();
    app.deliver(targets.edit(clear), show).unwrap();
    app.deliver(targets.submit(field, shown, 1), show).unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("海🦊"));
}

#[test]
fn seeded_queued_draft_edits_preserve_every_splice_and_the_next_target() {
    let source = r#"component App:
  state query = ""
  state pressed = false
  action update(value: string):
    query = value
  action choose:
    pressed = true
  view:
    column:
      input value=query input=update aria-label="Filter" maxlength=80 height=38
      button "Choose" press=choose height=28
      text query testId="result"
      if pressed:
        text "Pressed" testId="pressed"
"#;
    let mut app = Display::with_calls(
        contract::compile(source).unwrap(),
        App,
        (360, 200),
        96,
        || {},
    )
    .unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let targets = app.targets();
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let mut edit = |range, text: &str| targets.edit(draft.replace(range, text).unwrap().unwrap());
    let first = edit(0..0, "海");
    let mut input = [
        edit(1..1, "🦊"),
        edit(0..1, "茶"),
        edit(3..3, "葉"),
        targets.capture(Down(10, 50)),
        targets.capture(Up(10, 50)),
    ]
    .into_iter();
    let mut pending = None;
    let event = app.sample(first, &mut pending, || input.next()).unwrap();
    let mut frames = 0;
    app.deliver(event, |f, _| {
        frames += 1;
        Ok(f)
    })
    .unwrap();
    assert_eq!(app.host.text("result").as_deref(), Some("茶🦊葉"));
    assert_eq!(app.host.field_text(face.field.node), "茶🦊葉");
    assert!((1..=2).contains(&frames));
    app.deliver(pending.take().unwrap(), show).unwrap();
    app.deliver(input.next().unwrap(), show).unwrap();
    // In the shell a press stays good while its control is where the person saw it.
    assert_eq!(app.host.find("pressed").is_some(), cfg!(feature = "shell"));
    for event in [Down(10, 50), Up(10, 50)] {
        app.dispatch(event, show).unwrap();
    }
    assert!(app.host.find("pressed").is_some());
}

#[test]
fn seeded_queued_draft_stops_at_eight_and_keeps_the_first_other_message() {
    let plan = contract::compile(SOURCE).unwrap();
    let mut app = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Expose, show).unwrap();
    let targets = app.targets();
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let mut input = (0..9).map(|i| targets.edit(draft.replace(i..i, "a").unwrap().unwrap()));
    let mut pending = None;
    let event = app
        .sample(input.next().unwrap(), &mut pending, || input.next())
        .unwrap();
    app.deliver(event, show).unwrap();
    assert_eq!(app.host.field_text(face.field.node), "aaaaaaaa");
    assert!(pending.is_none());
    app.deliver(input.next().unwrap(), show).unwrap();
    assert_eq!(app.host.field_text(face.field.node), "aaaaaaaaa");

    let next = draft.replace(9..9, "b").unwrap().unwrap();
    let mut marked = draft.replace(10..10, "c").unwrap().unwrap();
    marked.composing = true;
    let mut input = Some(targets.edit(marked));
    let event = app
        .sample(targets.edit(next), &mut pending, || input.take())
        .unwrap();
    app.deliver(event, show).unwrap();
    assert_eq!(app.host.field_text(face.field.node), "aaaaaaaaab");
    let composing = pending.take().unwrap();
    let event = app
        .sample(composing, &mut pending, || {
            panic!("read through composition")
        })
        .unwrap();
    app.deliver(event, show).unwrap();
    assert_eq!(app.host.field_text(face.field.node), "aaaaaaaaabc");
}

#[test]
fn seeded_persistent_input_keeps_one_draft_while_results_change() {
    let plan = contract::compile(SOURCE).unwrap();
    assert!(Display::boot(plan.clone(), (360, 200), 96).is_err());
    let mut display = Display::with_calls(plan, App, (360, 200), 96, || {}).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    assert!(display.host.find("Tea").is_some());
    let (face, shown) = display.input_face().unwrap();
    assert_eq!(face.label, "Filter");
    assert!(face.area.w > 20);
    display
        .dispatch(Stroke("Tab", Held::default(), false), |f, _| Ok(f))
        .unwrap();
    assert_eq!(display.host.focus(), Some(face.field.node));
    display
        .dispatch(Stroke("x", Held::default(), false), |f, _| Ok(f))
        .unwrap();
    assert_eq!(display.host.field_text(face.field.node), "");
    let targets = display.targets();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let first = draft.replace(0..0, "海").unwrap().unwrap();
    let second = draft.replace(1..1, "🦊").unwrap().unwrap();
    let show = |f, _| Ok(f);
    let mut foreign = first.clone();
    foreign.field.generation += 1;
    display.deliver(targets.edit(foreign), show).unwrap();
    for displayed in [0, u64::MAX] {
        let mut unseen = first.clone();
        unseen.displayed = displayed;
        display.deliver(targets.edit(unseen), show).unwrap();
    }
    display
        .deliver(exact_windows::Targets::default().edit(first.clone()), show)
        .unwrap();
    assert!(display.host.find("Tea").is_some());
    assert!(display.deliver(targets.edit(second.clone()), show).is_err());
    let mut pending = None;
    let mut input = Some(exact_windows::Targets::default().edit(second.clone()));
    let event = display
        .sample(targets.edit(first), &mut pending, || input.take())
        .unwrap();
    display.deliver(event, show).unwrap();
    display.deliver(pending.unwrap(), show).unwrap();
    assert!(display.host.find("Tea").is_none());
    assert!(display.host.find("海").is_some());
    display.deliver(targets.edit(second), show).unwrap();
    assert!(display.host.find("海").is_none());
    assert!(display.host.find("海🦊").is_some());
    let (again, now) = display.input_face().unwrap();
    assert!(now > shown);
    assert_eq!(again.field, face.field);
    assert_eq!(&*again.initial, "");
    assert_eq!(display.host.text("result").as_deref(), Some("海🦊"));
    let clear = draft.replace(0..3, "").unwrap().unwrap();
    let mut too_long = clear.clone();
    too_long.inserted = "🦊".repeat(41);
    assert!(display.deliver(targets.edit(too_long), show).is_err());
    for (span, text) in [(1..2, ""), (0..3, "a\nb"), (0..4, "")] {
        let mut wrong = clear.clone();
        wrong.replaced = span;
        wrong.inserted = text.into();
        assert!(display.deliver(targets.edit(wrong), show).is_err());
    }
    display.deliver(targets.edit(clear), show).unwrap();
    assert!(display.host.find("Tea").is_some());
}

//! `format` on a mounted Markdown field (LLP 1231.000 D22).
use super::*;

#[path = "../../../../markdown/tests/commands/cases.rs"]
mod cases;

const ID: &str = "draft";

/// An app with one field, whose text comes from `source` as a string literal.
fn app(kind: &str, source: &str, command: &str) -> Host {
    let text = serde_json::to_string(source).unwrap();
    let source = format!(
        r#"component Draft:
  state body = {text}
  action edit(next: string):
    body = next
  action apply:
    {command}
  view:
    column:
      button "Apply" press=apply retainFocus=true testId="apply"
      {kind} id="{ID}" aria-label="Draft" value=body input=edit height=80
"#
    );
    let plan = contract::compile(&source).unwrap();
    let mut host = Host::boot_product(plan, "/", (), (), (260, 260), api::desktop_links()).unwrap();
    host.take_native_aim();
    host
}

/// The field, and what the button of the app asks of it.
fn pressed(kind: &str, source: &str, command: &str) -> (Shown, Vec<(u32, Aimed)>) {
    let host = app(kind, source, command);
    let button = target(&host, "apply");
    let first = [Action::Presented(1), Action::Press(button)];
    let mut frames = replies(host, first.into_iter().chain([Action::End]));
    let frame = frames.iter_mut().find(|f| !f.aim.is_empty()).unwrap();
    let aim = std::mem::take(&mut frame.aim);
    let shown = Shown::new(std::mem::take(&mut frame.controls));
    semantics::wait_for_focus(&shown.window);
    (shown, aim)
}

fn format(name: &str, value: &str) -> Aimed {
    Aimed::Edit(EditorCommand::Format(Box::new([name.into(), value.into()])))
}

/// The text without its marks, and the ends that they name.
fn read(marked: &str) -> (String, (i32, i32)) {
    let mut ends = marked.char_indices().filter(|(_, c)| *c == '|');
    let at = |byte: usize, marks| marked[..byte].chars().count() as i32 - marks;
    let start = at(ends.next().unwrap().0, 0);
    let end = ends.next().map_or(start, |(byte, _)| at(byte, 1));
    (marked.replace('|', ""), (start, end))
}

impl Shown {
    fn buffer(&self) -> gtk4::TextBuffer {
        let view = self.editor.downcast_ref::<gtk4::TextView>();
        view.unwrap().buffer()
    }

    fn text(&self) -> String {
        let b = self.buffer();
        b.text(&b.start_iter(), &b.end_iter(), true).into()
    }

    fn select(&self, (anchor, cursor): (i32, i32)) {
        let b = self.buffer();
        b.select_range(&b.iter_at_offset(cursor), &b.iter_at_offset(anchor));
    }

    fn format(&self, name: &str, value: &str) {
        self.run(vec![(self.field.node, format(name, value))], 0);
    }

    /// The texts that the app hears from the field.
    fn inputs(&self) -> Vec<String> {
        let text = |action| match action {
            Action::Edit(_, _, text) => Some(text),
            _ => None,
        };
        self.heard.try_iter().filter_map(text).collect()
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_edits_the_selection_as_one_step() {
    let kind = r#"textarea markup="markdown""#;
    for [before, name, value, after] in cases::CASES {
        let ((source, start), (result, end)) = (read(before), read(after));
        let command = format!(r#"format("{ID}", "{name}", "{value}")"#);
        let (shown, aim) = pressed(kind, &source, &command);
        let label = format!("{name}: {before:?}");
        shown.select(start);
        shown.run(aim, 0);
        // On X11 a late loss of the primary selection would collapse the range.
        shown.sync();
        assert_eq!(shown.text(), result, "{label}");
        assert_eq!(selection(&shown.editor), end, "{label}");
        assert!(shown.editor.is_focus(), "{label}");
        let changes = source != result;
        let one = |text: &String| changes.then(|| text.clone());
        assert_eq!(shown.inputs(), Vec::from_iter(one(&result)), "{label}");
        let buffer = shown.buffer();
        assert_eq!(buffer.can_undo(), changes, "{label}");
        // Undo and Redo return to the selection from anywhere else.
        for (step, text, ends) in [
            ("text.undo", &source, start),
            ("text.redo", &result, end),
            ("text.undo", &source, start),
        ] {
            if !changes {
                break;
            }
            shown.select((0, 0));
            shown.editor.activate_action(step, None).unwrap();
            shown.sync();
            assert_eq!(shown.text(), *text, "{step}, {label}");
            assert_eq!(selection(&shown.editor), ends, "{step}, {label}");
            assert_eq!(shown.inputs(), Vec::from_iter(one(text)), "{step}, {label}");
        }
        assert!(!buffer.can_undo(), "{label}");
        shown.window.close();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_waits_for_a_composition_and_reads_later_typing() {
    let kind = r#"textarea markup="markdown""#;
    let (shown, aim) = pressed(kind, "a ", &format!(r#"format("{ID}", "bold")"#));
    let compose = |text: &str| shown.editor.emit_by_name::<()>("preedit-changed", &[&text]);
    shown.select((2, 2));
    compose("\u{6728}");
    shown.run(aim, 0);
    settle_composition();
    assert_eq!(shown.text(), "a ");
    compose("");
    shown
        .editor
        .emit_by_name::<()>("insert-at-cursor", &[&"\u{6728}"]);
    settle_composition();
    assert_eq!(shown.text(), "a \u{6728}****");
    assert_eq!(selection(&shown.editor), (5, 5));
    assert_eq!(shown.inputs(), ["a \u{6728}", "a \u{6728}****"]);
    // The app has acknowledged neither input. The command still sees both.
    shown.select((3, 2));
    shown.format("italic", "");
    assert_eq!(shown.text(), "a *\u{6728}*****");
    assert_eq!(selection(&shown.editor), (4, 3), "the caret stays in front");
    shown.window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_moves_a_block_of_the_focused_field() {
    let kind = r#"textarea markup="markdown""#;
    let command = format!(r#"format("{ID}", "moveBlockDown")"#);
    let (shown, aim) = pressed(kind, "top\n\nend", &command);
    let away = gtk4::prelude::GtkWindowExt::set_focus;
    shown.select((1, 1));
    away(&shown.window, None::<&Widget>);
    shown.format("moveBlockDown", "");
    assert_eq!(shown.text(), "top\n\nend");
    shown.editor.grab_focus();
    shown.run(aim, 0);
    assert_eq!(shown.text(), "end\n\ntop");
    assert_eq!(selection(&shown.editor), (6, 6));
    shown.window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_leaves_other_fields_alone() {
    let bold = format!(r#"format("{ID}", "bold")"#);
    for kind in [
        "textarea",
        r#"textarea markup="markdown" readonly=true"#,
        // Two markers need four characters.
        r#"textarea markup="markdown" maxlength=9"#,
    ] {
        let (shown, aim) = pressed(kind, "a word", &bold);
        shown.select((2, 6));
        shown.run(aim, 0);
        assert_eq!(shown.text(), "a word", "{kind}");
        assert!(shown.inputs().is_empty(), "{kind}");
        shown.window.close();
    }
    let kind = r#"textarea markup="markdown""#;
    let host = app(kind, "a word", r#"format("missing", "bold")"#);
    let button = target(&host, "apply");
    let actions = [Action::Presented(1), Action::Press(button), Action::End];
    assert!(replies(host, actions).iter().all(|f| f.aim.is_empty()));
}

const MARKDOWN: &str = r#"textarea markup="markdown""#;
const BOLD: &str = r#"format("draft", "bold")"#;

fn compose(editor: &Widget, text: &str) {
    editor.emit_by_name::<()>("preedit-changed", &[&text]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_checks_the_field_again_after_a_composition() {
    let markdown = |c: &mut Control| c.meta.markup_markdown = false;
    let editable = |c: &mut Control| c.meta.preferences.get_or_insert_default().read_only = true;
    for closes in [markdown as fn(&mut Control), editable] {
        let (mut shown, aim) = pressed(MARKDOWN, "word", BOLD);
        shown.select((0, 4));
        compose(&shown.editor, "\u{4e00}");
        shown.run(aim, 0);
        let field = shown.field;
        let c = shown.controls.iter_mut().find(|c| c.target == field);
        let c = c.unwrap();
        closes(c);
        let native = shown.widgets.get_mut(&field).unwrap();
        assert!(native.reusable(c));
        native.apply(c, 0, &mut Default::default());
        compose(&shown.editor, "");
        settle_composition();
        assert_eq!(shown.text(), "word");
        assert!(shown.inputs().is_empty());
        shown.window.close();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_does_not_wait_for_a_field_that_lost_the_focus() {
    for gone in [true, false] {
        let (mut shown, aim) = pressed(MARKDOWN, "word", BOLD);
        let field = shown.field;
        let c = shown.controls.iter_mut().find(|c| c.target == field);
        let c = c.unwrap();
        c.target.node += 100;
        let (other, editor) = mounted_field(c, shown.input.clone());
        c.target = field;
        let both = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        shown.window.set_child(None::<&Widget>);
        both.append(&shown.widgets[&shown.field].widget);
        both.append(&other.widget);
        shown.window.set_child(Some(&both));
        shown.editors.register(&other);
        editor.grab_focus();
        compose(&editor, "\u{4e00}");
        shown.select((0, 4));
        shown.run(aim, 0);
        settle_composition();
        assert_eq!(shown.text(), "word", "gone={gone}");
        // GTK can keep the marked text of a field without the focus.
        if gone {
            shown.editors.forget(&other.widget);
            both.remove(&other.widget);
            drop(other);
        } else {
            shown.editor.grab_focus();
        }
        settle_composition();
        assert_eq!(shown.text(), "**word**", "gone={gone}");
        assert_eq!(shown.inputs(), ["**word**"], "gone={gone}");
        shown.window.close();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_undo_restores_the_selection_of_its_own_step() {
    let (shown, _) = pressed(MARKDOWN, "a word", BOLD);
    let b = shown.buffer();
    // The same command three times, each with a selection of its own.
    for ends in [(6, 2), (4, 8), (2, 6)] {
        shown.select(ends);
        shown.format("bold", "");
    }
    b.insert(&mut b.end_iter(), "!");
    b.undo();
    for ends in [(2, 6), (4, 8), (6, 2)] {
        b.undo();
        assert_eq!(selection(&shown.editor), ends);
    }
    assert_eq!(shown.text(), "a word");
    b.redo();
    assert_eq!(selection(&shown.editor), (8, 4));
    shown.window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_undo_knows_an_equal_edit_by_hand() {
    let (shown, _) = pressed(MARKDOWN, "a word", BOLD);
    let b = shown.buffer();
    let paste = |text: &str| {
        b.begin_user_action();
        b.delete(&mut b.iter_at_offset(2), &mut b.end_iter());
        b.insert(&mut b.end_iter(), text);
        b.end_user_action();
    };
    shown.select((6, 2));
    shown.format("bold", "");
    paste("word");
    paste("**word**");
    b.undo();
    assert_eq!(shown.text(), "a word");
    assert_ne!(selection(&shown.editor), (6, 2), "after the command");
    b.undo();
    b.undo();
    assert_eq!(selection(&shown.editor), (6, 2));
    // GTK itself selects a deleted range again if it was selected.
    shown.select((6, 6));
    paste("**word**");
    b.undo();
    assert_eq!(shown.text(), "a word");
    assert_ne!(selection(&shown.editor), (6, 2), "instead of the command");
    shown.window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_leaves_the_primary_selection_to_other_steps() {
    for kind in ["textarea", MARKDOWN] {
        let (shown, _) = pressed(kind, "word", BOLD);
        let b = shown.buffer();
        b.insert(&mut b.end_iter(), "!");
        shown.select((0, 2));
        let primary = shown.editor.primary_clipboard();
        assert!(primary.content().is_some(), "{kind}");
        let held = Rc::new(Cell::new(false));
        let during = held.clone();
        b.connect_undo(move |_| during.set(primary.content().is_some()));
        b.undo();
        assert!(held.get(), "{kind}");
        shown.window.close();
    }
}

/// The log of the test `name`, run in a process of its own.
fn log(name: &str) -> String {
    let module = module_path!().split_once("::").unwrap().1;
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(format!("{module}::{name}"))
        .args(["--exact", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&run.stderr).into_owned();
    assert!(run.status.success(), "{log}");
    log
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_format_refusals() {
    let (shown, aim) = pressed(MARKDOWN, "A\n\nB", BOLD);
    shown.select((0, 0));
    shown.format("unknown", "");
    shown.format("moveBlockUp", "");
    // The field has gone before the command runs.
    let aim = bind(aim, &shown.controls, false, &shown.input);
    let late = mount(&shown.widgets, &shown.editors, aim, 0, &shown.input);
    let Shown {
        window, widgets, ..
    } = shown;
    window.set_child(None::<&Widget>);
    drop(widgets);
    run(late);
    window.close();
    // The blocks need one character more between them.
    let kind = r#"textarea markup="markdown" maxlength=5"#;
    let (shown, _) = pressed(kind, "# A\nB", BOLD);
    shown.select((0, 0));
    shown.format("moveBlockDown", "");
    assert_eq!(shown.text(), "# A\nB");
    shown.window.close();
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_format_logs_each_refusal_once() {
    let lines = |name| log(name).matches("changes nothing. ").count();
    assert_eq!(lines("seeded_format_leaves_other_fields_alone"), 4);
    let again = "seeded_format_checks_the_field_again_after_a_composition";
    assert_eq!(lines(again), 2);
    let log = log("seeded_format_refusals");
    assert_eq!(log.matches("changes nothing. ").count(), 4, "{log}");
    let said: Vec<_> = log.lines().filter(|l| l.starts_with("Announced")).collect();
    assert_eq!(said, ["Announced: Block is already first"]);
}

/// An app that shows what `select` reports of the field `kind`.
fn listener(kind: &str, source: &str) -> Host {
    let text = serde_json::to_string(source).unwrap();
    let source = format!(
        r#"component Draft:
  state body = {text}
  state heard = ""
  action edit(next: string):
    body = next
  action hear(s: MarkdownSelection):
    heard = `${{heard}}[${{s.formats}}|${{s.mixed}}|${{s.link}}|${{s.unavailable}}|${{s.atom}}]`
  view:
    column:
      {kind} id="{ID}" aria-label="Draft" value=body input=edit select=hear testId="{ID}" height=80
      text body testId="body"
      text `Heard:${{heard}}` testId="heard"
"#
    );
    let plan = contract::compile(&source).unwrap();
    Host::boot_product(plan, "/", (), (), (260, 260), api::desktop_links()).unwrap()
}

/// The field in a window that has the focus. Its app has heard nothing yet.
fn listening(kind: &str, source: &str) -> Shown {
    let mut frames = replies(listener(kind, source), [Action::Presented(1), Action::End]);
    let shown = Shown::new(std::mem::take(&mut frames[0].controls));
    semantics::wait_for_focus(&shown.window);
    shown.editor.grab_focus();
    settle_composition();
    shown
}

impl Shown {
    fn selects(&self) -> Vec<exact_engine_api::MarkdownSelection> {
        settle_composition();
        let told = |action| match action {
            Action::Formats(target, selection) if target == self.field => Some(*selection),
            _ => None,
        };
        self.heard.try_iter().filter_map(told).collect()
    }

    fn formats(&self) -> Vec<String> {
        self.selects().into_iter().map(|s| s.formats).collect()
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_select_reports_the_formats_when_they_change() {
    // The emoji is one character for GTK and two units for the Markdown crate.
    let source = "\u{1f30e} Some **bold** [x](y)\n\n```\ncode\n```";
    let shown = listening(MARKDOWN, source);
    shown.select((0, 0));
    shown.formats();
    let at = |word: &str| source[..source.find(word).unwrap()].chars().count() as i32;
    let bold = at("bold");
    for (ends, formats) in [
        ((bold, bold), &["bold"][..]),
        // The same formats are told once.
        ((bold + 1, bold + 3), &[]),
        ((at("Some"), at("Some")), &[""]),
        ((bold, bold + 4), &["bold"]),
        // Every format of a wider selection is mixed. Its direction does not matter.
        ((bold + 4, 0), &[""]),
    ] {
        shown.select(ends);
        assert_eq!(shown.formats(), formats, "{ends:?}");
    }
    shown.select((at("x]"), at("x]") + 1));
    let link = shown.selects().pop().unwrap();
    assert_eq!((&*link.formats, &*link.link), ("link", "y"));
    shown.select((bold, at("x]") + 1));
    assert!(shown.selects().pop().unwrap().mixed);
    shown.select((at("code"), at("code")));
    let code = shown.selects().pop().unwrap();
    assert_eq!(code.formats, "codeblock");
    assert!(code.unavailable.contains("bold"));
    assert_eq!(shown.text(), source);
    shown.window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_select_follows_edits_and_the_focus() {
    let shown = listening(MARKDOWN, "a word");
    shown.select((2, 6));
    shown.formats();
    // The app hears of an edit before the formats at its selection.
    shown.format("bold", "");
    settle_composition();
    let heard: Vec<_> = (shown.heard.try_iter())
        .filter_map(|action| match action {
            Action::Edit(_, _, text) => Some(text),
            Action::Formats(_, selection) => Some(selection.formats),
            _ => None,
        })
        .collect();
    assert_eq!(heard, ["a **word**", "bold"]);
    // Another field can have changed the toolbar in the meantime.
    let focus = gtk4::prelude::GtkWindowExt::set_focus;
    focus(&shown.window, None::<&Widget>);
    shown.select((0, 0));
    assert!(shown.formats().is_empty(), "without the focus");
    shown.select((4, 8));
    shown.editor.grab_focus();
    assert_eq!(shown.formats(), ["bold"]);
    shown.window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_select_is_silent_without_an_editor_or_an_action() {
    let kind = format!("{MARKDOWN} readonly=true");
    let locked = listening(&kind, "**a** b");
    let (deaf, _) = pressed(MARKDOWN, "**a** b", BOLD);
    for shown in [locked, deaf] {
        shown.editor.grab_focus();
        for at in [3, 7, 3] {
            let end = shown.buffer().end_iter().offset();
            shown.select((at.min(end), at.min(end)));
            assert!(shown.formats().is_empty());
        }
        shown.window.close();
    }
}

#[test]
fn seeded_select_runs_the_action_of_the_shown_field() {
    let selection = |formats: &str| {
        Box::new(exact_engine_api::MarkdownSelection {
            formats: formats.into(),
            mixed: true,
            link: "l".into(),
            unavailable: "u".into(),
        })
    };
    let read = |frame: &Frame, id: &str| {
        let named = |c: &&Control| c.meta.test_id.as_deref() == Some(id);
        frame.controls.iter().find(named).unwrap().title.clone()
    };
    for (kind, heard) in [
        (MARKDOWN.to_owned(), "Heard:[bold|true|l|u|]"),
        (format!("{MARKDOWN} readonly=true"), "Heard:"),
    ] {
        let host = listener(&kind, "**a**");
        let field = target(&host, ID);
        let stale = Target {
            generation: field.generation + 1,
            ..field
        };
        let actions = [
            Action::Presented(1),
            Action::Formats(stale, selection("stale")),
            Action::Formats(field, selection("bold")),
            Action::End,
        ];
        let frames = replies(host, actions);
        let last = frames.iter().rfind(|f| !f.controls.is_empty()).unwrap();
        assert_eq!(read(last, "heard"), heard, "{kind}");
        assert_eq!(read(last, "body"), "**a**");
    }
}

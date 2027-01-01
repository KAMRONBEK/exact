//! What a combobox tells assistive technology of its options (LLP 1166.001).
use super::{semantics::*, *};
use gtk4::{AccessiblePlatformState, AccessibleRelation};

/// The recipe of the guide.
const GUIDE: &str = include_str!("../../../../contract/reference/docs/recipes/combobox.md");

fn recipe() -> exact_plan::Plan {
    let from = GUIDE.split_once("```contract\n").unwrap().1;
    contract::compile(from.split_once("```").unwrap().0).unwrap()
}

/// The options have the names of those of the last batch, so a reply brings other elements.
const REPLY: &str = r#"component App:
  state active = "one"
  state batch = 1
  action hear(key: string):
    active = key == "ArrowDown" ? "two" : key == "Escape" ? "" : "one"
  action reply:
    batch = batch + 1
  view:
    column width=240 height=300:
      OWNER aria-label="Find" keydown=hear aria-controls="all" aria-activedescendant=active testId="find" height=40
      column id="all" role="listbox" aria-label="Found":
        for n in [batch, batch + 1] key=n:
          PART id=(n % 2 == batch % 2 ? "one" : "two") role="option" aria-selected=(n == batch) height=30:
            text `Plum ${n}`
      button "Reply" id="reply" press=reply testId="reply"
"#;

fn stroke(host: &Host<(), impl Http>, of: &str, key: &str) -> Action {
    let target = target(host, of);
    let stroke = keydown::Stroke {
        code: 0,
        name: key.into(),
        held: crate::Held::NONE,
        repeat: false,
        locks: 0,
    };
    let (answer, _) = futures_channel::oneshot::channel();
    let focus = Some((target.node, target.generation));
    Action::Key(target.visit, focus, stroke, answer)
}

/// What each frame tells: the names of the option that a field has and of the lists it controls.
fn told(frame: &Frame) -> (Option<&str>, usize) {
    let [active] = &frame.active[..] else {
        return (None, 0);
    };
    let option = active.option.as_ref().map(|(_, name)| name.as_str());
    (option, active.controls.len())
}

#[test]
fn the_recipe_tells_its_active_option_on_linux() {
    let plan = recipe();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host = Host::boot(plan, "/", (), (), (300, 400)).unwrap();
    let query = target(&host, "query");
    let key = |name| stroke(&host, "query", name);
    let steps = [
        (Action::Edit(query, 1, "ap".into()), (Some("Apricot"), 1)),
        (key("ArrowDown"), (Some("Apple"), 1)),
        (key("End"), (Some("Apple"), 1)),
        (key("Home"), (Some("Apricot"), 1)),
        (Action::Edit(query, 2, "pl".into()), (Some("Apple"), 1)),
        (key("ArrowDown"), (Some("Plum"), 1)),
        (key("Escape"), (None, 0)),
        (key("ArrowDown"), (Some("Plum"), 1)),
        (key("Enter"), (None, 0)),
    ];
    let mut actions = vec![Action::Presented(1)];
    let mut expected = vec![(None, 0)];
    for (action, told) in steps {
        expected.push(told);
        actions.extend([action, Action::Presented(expected.len() as u64)]);
    }
    actions.push(Action::End);
    let frames = replies(host, actions);
    let seen: Vec<_> = frames.iter().map(told).collect();
    assert_eq!(seen, expected);
}

/// The frames of a field whose active option changes, with a new reply, and goes.
fn answered(owner: &str, part: &str) -> (Target, Vec<Frame>) {
    let source = REPLY.replace("OWNER", owner).replace("PART", part);
    let plan = contract::compile(&source).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 300)).unwrap();
    let (find, reply) = (target(&host, "find"), target(&host, "reply"));
    let actions = [
        Action::Presented(1),
        stroke(&host, "find", "ArrowDown"),
        Action::Presented(2),
        Action::Press(reply),
        Action::Presented(3),
        stroke(&host, "find", "Escape"),
        Action::Presented(4),
        Action::End,
    ];
    let frames = replies(host, actions);
    let expected = [Some("Plum 1"), Some("Plum 2"), Some("Plum 3"), None];
    let all: Vec<_> = frames.iter().map(|f| told(f).0).collect();
    assert_eq!(all, expected, "{owner} {part}");
    (find, frames)
}

/// Neither of its keys changes anything else.
#[test]
fn a_new_active_id_makes_a_frame_of_its_own() {
    answered("input role=\"combobox\"", "button tabindex=-1");
}

#[gtk4::test]
#[ignore = "requires a GTK display with xdotool"]
fn the_active_option_has_the_focus_for_assistive_technology() {
    for (owner, part) in [
        ("input role=\"combobox\"", "button tabindex=-1"),
        (
            r#"input role="combobox""#,
            r#"button tabindex=-1 aria-actions="reply""#,
        ),
        ("input role=\"combobox\"", "column"),
        ("textarea", "row opacity=0.5"),
        ("input role=\"combobox\"", "text press=reply"),
        ("column tabindex=0 role=\"group\"", "button"),
    ] {
        let (find, frames) = answered(owner, part);
        let mut state = button_window(mpsc::channel().0);
        state.window.present();
        let field = |state: &WindowState| native::spoken(&state.widgets[&find].widget);
        let focused = |w: &Widget| w.platform_state(AccessiblePlatformState::Focused);
        let mut last = None;
        for (step, frame) in frames.into_iter().enumerate() {
            let active = frame.active[0].option.as_ref().map(|(target, _)| *target);
            let options = frame.controls.iter().filter(|c| c.role == Role::Option);
            let options: Vec<_> = options.map(|c| c.target).collect();
            assert_eq!(options.len(), 2);
            state.present(frame).unwrap();
            let option = |t: &Target| state.widgets[t].widget.clone();
            let field = field(&state);
            if step == 0 {
                assert!(!options.iter().any(|t| focused(&option(t))), "{owner}");
                wait_for_focus(&state.window);
                assert!(native::stop(&field).unwrap().grab_focus());
            }
            // What a person types still goes to the field, so it stays focused too.
            assert!(focused(&field), "{owner}");
            for target in &options {
                let is = Some(*target) == active;
                assert_eq!(focused(&option(target)), is, "{owner} {part} {step}");
            }
            let has = |relation| gtk4::test_accessible_has_relation(&field, relation);
            assert_eq!(has(AccessibleRelation::ActiveDescendant), active.is_some());
            assert!(has(AccessibleRelation::Controls));
            if step == 1 {
                let option = option(&active.unwrap());
                gtk4::prelude::GtkWindowExt::set_focus(&state.window, None::<&Widget>);
                assert!(!focused(&option), "the field has lost the focus");
                native::stop(&field).unwrap().grab_focus();
                assert!(focused(&option));
                last = Some(option);
            }
        }
        assert!(!focused(&last.unwrap()));
        state.window.destroy();
    }
}

/// The field takes no focus in its first frame, and the option keeps its row when its text changes.
const LATE: &str = r#"component App:
  state batch = 1
  action reply:
    batch = batch + 1
  view:
    column width=240 height=300:
      input role="combobox" aria-label="Find" disabled=(batch == 1) aria-controls="all" aria-activedescendant="one" testId="find" height=40
      column id="all" role="listbox" aria-label="Found":
        PART
      button "Reply" press=reply testId="reply"
"#;

const BOX: &str = r#"column id="one" role="option" aria-selected=true height=30:
          text `Plum ${batch}`"#;
const TEXT: &str = r#"text `Plum ${batch}` id="one" role="option" aria-selected=true height=30"#;

/// Whether the option has the focused state with each frame. The field gets the focus in the second.
fn enabled_later(part: &str) -> [bool; 3] {
    let plan = contract::compile(&LATE.replace("PART", part)).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 300)).unwrap();
    let (find, reply) = (target(&host, "find"), target(&host, "reply"));
    let actions = [
        Action::Presented(1),
        Action::Press(reply),
        Action::Presented(2),
        Action::Press(reply),
        Action::Presented(3),
        Action::End,
    ];
    let frames: [Frame; 3] = replies(host, actions).try_into().ok().unwrap();
    let mut state = button_window(mpsc::channel().0);
    state.window.present();
    let mut step = 0;
    let seen = frames.map(|frame| {
        let (option, _) = frame.active[0].option.clone().unwrap();
        state.present(frame).unwrap();
        let field = native::spoken(&state.widgets[&find].widget);
        if step == 0 {
            assert!(native::stop(&field).is_none());
            wait_for_focus(&state.window);
        } else if step == 1 {
            assert!(native::stop(&field).unwrap().grab_focus());
        }
        step += 1;
        let option = &state.widgets[&option].widget;
        option.platform_state(AccessiblePlatformState::Focused)
    });
    state.window.destroy();
    seen
}

#[gtk4::test]
#[ignore = "requires a GTK display with xdotool"]
fn a_field_enabled_later_gives_its_option_the_focus() {
    assert_eq!(enabled_later(BOX), [false, true, true]);
}

#[gtk4::test]
#[ignore = "requires a GTK display with xdotool"]
fn a_text_option_has_no_focused_state() {
    assert_eq!(enabled_later(TEXT), [false; 3]);
}

/// What the test `name` announces, in a process of its own.
fn said(name: &str) -> Vec<String> {
    let module = module_path!().split_once("::").unwrap().1;
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(format!("{module}::{name}"))
        .args(["--exact", "--ignored", "--nocapture"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{log}");
    let said = log.lines().filter_map(|l| l.strip_prefix("Announced: "));
    said.map(String::from).collect()
}

#[test]
#[ignore = "requires a GTK display with xdotool"]
fn an_option_that_gets_no_focus_event_is_said_with_each_new_name() {
    let all = ["Plum 2", "Plum 3"];
    assert_eq!(said("a_text_option_has_no_focused_state"), all);
    let events = gtk4::minor_version() >= 18;
    let expected: &[_] = if events { &[] } else { &all };
    let seen = said("a_field_enabled_later_gives_its_option_the_focus");
    assert_eq!(seen, expected);
}

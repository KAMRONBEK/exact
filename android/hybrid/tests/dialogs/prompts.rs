//! A prompt's button acts on the text that the person left in its field.

use super::wire::Mirror;
use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};
use exact_scene::NativeEvent::ControlChange;

const RENAME: &str = r#"component App:
  state draft = ""
  state locked = false
  state saved = ""
  action edit(value: string):
    draft = value
    locked = value == "final"
  action settle(value: string):
    draft = `${value}!`
  action save:
    saved = draft
  view:
    column:
      button "Rename" commandfor="ask" command="show-modal" testId="open"
      text saved testId="state"
      input aria-label="Page" testId="page"
      dialog id="ask" role="alertdialog" aria-label="Rename" testId="ask":
        input value=draft readonly=locked input=edit change=settle aria-label="Name" testId="name"
        button "Save" press=save commandfor="ask" command="close"
        button "Cancel" commandfor="ask" command="close"
"#;

struct Prompt {
    session: Session,
    mirror: Mirror,
}

impl Prompt {
    fn open() -> Self {
        let plan = contract::compile(RENAME).unwrap().encode();
        let viewport = Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        };
        let insets = SafeAreaInsets::default();
        let session = Session::boot(&plan, 1, viewport, insets, FixedMeasure).unwrap();
        let mut prompt = Self {
            session,
            mirror: Mirror::default(),
        };
        prompt.show();
        prompt.press("open");
        prompt
    }

    fn press(&mut self, name: &str) {
        let (node, generation) = self.target(name);
        let shown = self.mirror.revision;
        assert!(self.session.press(shown, node, generation, 1));
        self.show();
    }

    fn show(&mut self) {
        while let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.mirror.apply(&delta);
        }
    }

    fn target(&self, name: &str) -> (u32, u32) {
        let node = self.mirror.any_by_test_id(name)[0];
        (node, self.mirror.nodes[&node].generation)
    }

    /// Leave the field with `text`, as the host reports it.
    fn settle(&mut self, text: &str) -> bool {
        let (node, generation) = self.target("name");
        let shown = self.mirror.revision;
        let kind = ControlChange as u32;
        assert!(self
            .session
            .text_with_capture(shown, node, generation, text.into(), false, 2));
        self.session
            .native_event(shown, node, generation, kind, text.into(), 3)
    }

    fn choose(&mut self, title: &str) -> bool {
        let tail = self.mirror.dialogs.as_ref().unwrap();
        let mut actions = tail.dialogs.iter().flat_map(|dialog| &dialog.actions);
        let action = actions.find(|action| action.title == title).unwrap();
        let (node, generation) = (action.node, action.generation);
        let shown = self.mirror.revision;
        self.session
            .activate_dialog_action(shown, node, generation, 4)
    }

    fn state(&mut self) -> String {
        self.show();
        let (node, _) = self.target("state");
        self.mirror.nodes[&node].text.clone()
    }
}

#[test]
fn a_button_acts_on_the_text_that_was_left_just_before() {
    let mut prompt = Prompt::open();
    assert!(prompt.settle("Ada"));
    assert!(prompt.choose("Save"));
    assert_eq!(prompt.state(), "Ada!");
}

#[test]
fn a_button_waits_when_the_app_refused_the_text() {
    let mut prompt = Prompt::open();
    assert!(!prompt.settle("final"));
    assert!(!prompt.choose("Save"));
    assert_eq!(prompt.state(), "");
    // The person has now seen what the app holds.
    assert!(prompt.choose("Save"));
    assert_eq!(prompt.state(), "final");

    let mut prompt = Prompt::open();
    assert!(!prompt.settle("final"));
    assert!(prompt.choose("Cancel"));
    prompt.show();
    let open = &prompt.mirror.dialogs.as_ref().unwrap().open_stack;
    assert!(open.is_empty());
}

#[test]
fn a_button_waits_when_the_text_was_for_an_older_field() {
    let mut prompt = Prompt::open();
    let (node, generation) = prompt.target("name");
    let shown = prompt.mirror.revision;
    let late = "Ada".to_string();
    assert!(!prompt
        .session
        .text_with_capture(shown, node, generation + 1, late, false, 2));
    assert!(!prompt.choose("Save"));
    assert!(prompt.choose("Save"));
}

#[test]
fn a_refusal_ends_with_its_prompt_and_stays_in_it() {
    let mut prompt = Prompt::open();
    assert!(!prompt.settle("final"));
    let (dialog, _) = prompt.target("ask");
    assert!(prompt.session.close_dialog_and_notify(dialog, 4));
    prompt.show();
    prompt.press("open");
    assert!(prompt.choose("Save"));

    // The field of the page behind the prompt loses its text, not the prompt.
    let mut prompt = Prompt::open();
    let (node, generation) = prompt.target("page");
    let shown = prompt.mirror.revision;
    let late = "Ada".to_string();
    assert!(!prompt
        .session
        .text_with_capture(shown, node, generation + 1, late, false, 2));
    assert!(prompt.choose("Save"));
}

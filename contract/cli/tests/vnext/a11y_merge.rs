//! Labels merged by `a11y-merge=true` (`LLP 1223.001` D4).

use super::exact_runner::{Event, Runner};
use super::{boot, view_id, EmptySource};
use exact_kernel_style::PropId;

/// A child hidden by a `display` or `aria-hidden` expression leaves the merged label
/// when hidden and rejoins it when shown.
#[test]
fn a11y_merge_label_follows_conditional_display_and_aria_hidden() {
    let display_src = r#"
component App:
  state shown = false
  action reveal:
    shown = !shown
  view:
    column:
      column background-color="-exact-secondary-background" role="status" aria-live="off" a11y-merge=true testId="flashcard":
        text "Question"
        text "Answer" display=(shown ? "flex" : "none")
      button "Reveal" press=reveal testId="Reveal"
"#;
    let (_p, mut r) = boot(display_src, EmptySource);
    let label = |r: &Runner<EmptySource>, id: &str| {
        r.kernel()
            .node_by_key(r.kernel().find_by_test_id(id)[0])
            .unwrap()
            .props
            .str(PropId::AccessibilityLabel)
            .map(str::to_owned)
    };
    assert_eq!(
        label(&r, "flashcard").as_deref(),
        Some("Question"),
        "a display-hidden answer must not enter the label"
    );
    let reveal = view_id(&r, "Reveal");
    r.dispatch(reveal, Event::Press).unwrap();
    assert_eq!(label(&r, "flashcard").as_deref(), Some("Question, Answer"));
    r.dispatch(reveal, Event::Press).unwrap();
    assert_eq!(label(&r, "flashcard").as_deref(), Some("Question"));

    let hidden_src = r#"
component App:
  state shown = false
  action reveal:
    shown = !shown
  view:
    column:
      column a11y-merge=true testId="flashcard":
        text "Question"
        text "Answer" aria-hidden=(!shown) testId="answer"
      button "Reveal" press=reveal testId="Reveal"
"#;
    let (_p, mut r) = boot(hidden_src, EmptySource);
    assert_eq!(label(&r, "flashcard").as_deref(), Some("Question"));
    let reveal = view_id(&r, "Reveal");
    r.dispatch(reveal, Event::Press).unwrap();
    assert_eq!(label(&r, "flashcard").as_deref(), Some("Question, Answer"));
    // The card reads the answer, so a screen reader must not stop on the text again.
    let answer = r.kernel().find_by_test_id("answer")[0];
    let answer = r.kernel().node_by_key(answer).unwrap();
    assert_eq!(
        answer.props.bool(PropId::AccessibilityElementsHidden),
        Some(true)
    );
    r.dispatch(reveal, Event::Press).unwrap();
    assert_eq!(label(&r, "flashcard").as_deref(), Some("Question"));
}

/// The merged label of a component called with a literal `display` is a constant, whatever type
/// its parameter has.
#[test]
fn a11y_merge_folds_a_literal_display_argument() {
    let plan = |ty: &str, display: &str| {
        let src = format!(
            r#"component App:
  view:
    column a11y-merge=true:
      text "Question"
      Answer(display="{display}")
component Answer(display: {ty}):
  view:
    column:
      text "Answer" display=display
"#
        );
        contract::compile(&src).unwrap().encode()
    };
    let choice = r#"enum<"flex", "none">"#;
    for (display, answers) in [("flex", 2), ("none", 1)] {
        let bytes = plan(choice, display);
        assert_eq!(bytes, plan("string", display));
        assert_eq!(bytes.windows(6).filter(|w| w == b"Answer").count(), answers);
    }
}

/// A `label` in a merged container keeps naming its control, and the container reads the title.
#[test]
fn a_merged_label_still_names_its_control() {
    for (hidden, before) in [
        ("", "Name"),
        (" aria-hidden=(!shown)", ""),
        (r#" display=(shown ? "flex" : "none")"#, ""),
    ] {
        let source = form(&format!(
            r#"label:
          text "Name"{hidden}
          input value=name input=type testId="target"
        text "Now""#
        ));
        let (_p, mut r) = boot(&source, EmptySource);
        let labels = |r: &Runner<EmptySource>| ["target", "card"].map(|id| label(r, id));
        let card = |title: &str| match title {
            "" => "Now".to_owned(),
            title => format!("{title}, Now"),
        };
        assert_eq!(labels(&r), [before.to_owned(), card(before)], "{hidden}");
        let show = view_id(&r, "Show");
        r.dispatch(show, Event::Press).unwrap();
        assert_eq!(labels(&r), ["Name".to_owned(), card("Name")], "{hidden}");
    }
}

/// A control inside a merged container stays reachable while it is shown.
#[test]
fn a_merged_control_stays_reachable() {
    for (control, before) in [
        (
            r#"view role="option" aria-label="Inbox" press=reveal testId="target""#,
            None,
        ),
        (
            r#"view role="option" aria-label="Inbox" press=reveal testId="target" aria-hidden=(!shown)"#,
            Some(true),
        ),
        (
            r#"row aria-label="Actions" testId="target" aria-hidden=(!shown):
          button "Archive" press=reveal"#,
            Some(true),
        ),
    ] {
        let (_p, mut r) = boot(&form(control), EmptySource);
        let hidden = |r: &Runner<EmptySource>| {
            let target = r.kernel().find_by_test_id("target")[0];
            let target = r.kernel().node_by_key(target).unwrap();
            target.props.bool(PropId::AccessibilityElementsHidden)
        };
        assert_eq!(hidden(&r), before, "{control}");
        let show = view_id(&r, "Show");
        r.dispatch(show, Event::Press).unwrap();
        assert_ne!(hidden(&r), Some(true), "{control}");
    }
}

/// The merge does not hide a pressed text from the check for controls.
#[test]
fn a_merged_pressed_text_is_no_control() {
    let source = form(r#"text "Reveal" press=reveal aria-hidden=(!shown)"#);
    assert_eq!(
        contract::compile(&source).unwrap_err().id,
        "lower-press-not-control"
    );
}

fn form(content: &str) -> String {
    format!(
        r#"component App:
  state shown = false
  state name = ""
  action reveal:
    shown = !shown
  action type(next: string):
    name = next
  view:
    column:
      button "Show" press=reveal testId="Show"
      column a11y-merge=true testId="card":
        {content}
"#
    )
}

fn label(r: &Runner<EmptySource>, id: &str) -> String {
    let node = r.kernel().find_by_test_id(id)[0];
    let node = r.kernel().node_by_key(node).unwrap();
    let label = node.props.str(PropId::AccessibilityLabel);
    label.unwrap_or_default().to_owned()
}

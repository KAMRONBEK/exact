//! The captions of buttons.
use super::compile;
use exact_windows::{Display, Input::Expose};

#[test]
fn a_prominent_button_paints_with_the_accent_and_its_contrasting_ink() {
    for (accent, fill, ink) in [
        ("#0000ff", 0xff0000ff, 0xffffffff),
        ("#00ff00", 0xff00ff00, 0xff000000),
    ] {
        let source = format!(
            r#"component App:
  view:
    column accent-color="{accent}":
      button "Go" buttonStyle="bordered-prominent" width=120 height=40
"#
        );
        let mut d = Display::open(&compile(&source), (120, 40), 96, || {}).unwrap();
        d.dispatch(Expose, |f, _| Ok(f)).unwrap();
        let frame = &d.host.presented().unwrap().frame;
        assert_eq!(frame.pixel(10, 20), Some(fill));
        assert!(frame
            .pixels
            .chunks_exact(120)
            .any(|row| row[40..80].contains(&ink)));
    }
}

#[test]
fn captions_skip_hidden_subtrees_and_use_only_the_first_visible_alignment() {
    let source = r#"component App:
  view:
    column testId="root" direction="rtl":
      column display="none":
        text "Hidden"
      button flex-direction="column" width=180 testId="grade":
        text "   Title  "
        text "  שלום   " text-align="right"
"#;
    let mut d = Display::open(&compile(source), (200, 180), 96, || {}).unwrap();
    d.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let view = d.host.view();
    let grade = d.host.find("grade").unwrap();
    let root = d.host.find("root").unwrap();
    for owner in [root, grade] {
        let words: Vec<_> = view.captions(owner).map(|(_, text)| text).collect();
        assert_eq!(words, ["Title", "שלום"]);
        assert_eq!(view.caption_alignment(owner), 2);
    }
    for (node, _) in view.captions(grade) {
        let facts = view.companion.node(node).unwrap().paragraph.unwrap();
        assert_eq!(facts.rtl, Some(true));
    }
}

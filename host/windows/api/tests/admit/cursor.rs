//! The shape of the pointer.
use super::{admit, decode, encode, plan, refused, view, App, Art, Runner};

#[test]
fn cursor_selects_the_standard_window() {
    let page = view(r#"box cursor="crosshair" width=100 height=100"#);
    let bytes = encode(&App::default(), &page, &Art::default()).unwrap();
    assert!(decode(&bytes, Runner::Standard).is_ok());
    assert!(decode(&bytes, Runner::Plain).is_err());
    assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard);
    let page = plan(
        r#"component App:
  state shape = "move"
  view:
    box cursor=shape
"#,
    );
    assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard);
    assert!(refused(&view(r#"input value="" aria-label="Name" cursor="move""#)).contains("cursor"));
}

#[test]
fn cursor_needs_a_window_target() {
    let targets = [
        r#"iframe "terms.html" sandbox="" cursor="move""#,
        "text:\n        text \"run\" cursor=\"move\"",
    ];
    let reason = "pointer target for `cursor`";
    assert_eq!(
        targets.map(|body| refused(&view(body)).contains(reason)),
        [true; 2]
    );
    let mut app = App::default();
    app.uniform = true;
    let uniform = admit(&view(r#"button "Go" cursor="move""#), &app);
    assert_eq!(uniform.unwrap(), Runner::Standard);
}

#[test]
fn seeded_cursor_rejects_an_unknown_literal_or_choice_in_a_package() {
    for value in [r#""move""#, r#"(edge ? "move" : "text")"#] {
        let mut p = plan(&format!(
            "component App:\n  state edge = false\n  view:\n    box cursor={value}\n"
        ));
        assert_eq!(refused(&p), "");
        let index = p.strings.iter().position(|s| s == "move").unwrap();
        p.strings.set(index, "bad");
        assert!(refused(&p).contains("cursor"), "{value}");
    }
}

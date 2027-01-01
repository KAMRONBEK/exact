use super::*;

#[test]
fn bottom_content_insets_extend_travel_and_keep_the_reader_at_the_end() {
    let source = r##"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column:
      button "Change" testId="next" press=next
      column height=300 position="relative":
        scroll id="books" testId="books" height=300 scrollTop=0 -exact-scroll-content-inset="0 0 80px" -exact-scroll-vertical-indicator-insets="0 0 90px":
          column height=500 flex-shrink=0
        if step < 2:
          column position="absolute" bottom=0 height=(step == 0 ? 40 : 60) -exact-scroll-content-inset="bottom #books 8px"
"##;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::By(600.)), 328.);
    assert_eq!(travelled(&mut engine, "books"), [0., 328.]);
    press(&mut engine, "next");
    assert_eq!(travelled(&mut engine, "books"), [0., 348.]);
    press(&mut engine, "next");
    assert_eq!(travelled(&mut engine, "books"), [0., 280.]);
}

#[test]
fn indicator_insets_leave_the_document_end_alone() {
    let source = r#"component App:
  view:
    column height=300:
      scroll testId="books" height=300 -exact-scroll-vertical-indicator-insets="0 0 80px":
        column height=500 flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 200.);
}

#[test]
fn a_changed_bottom_margin_preserves_an_interior_offset_and_clamps_a_request() {
    let source = r#"component App:
  state inset = false
  action toggle:
    inset = !inset
  view:
    column:
      button "Change" testId="toggle" press=toggle
      scroll testId="books" height=300 scrollTop=500 -exact-scroll-content-inset=(inset ? "0 0 -20px" : "0 0 80px"):
        column height=500 flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(travelled(&mut engine, "books"), [0., 280.]);
    scroll(&mut engine, "books", ScrollMotion::Offset(120.));
    press(&mut engine, "toggle");
    assert_eq!(travelled(&mut engine, "books"), [0., 120.]);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 180.);
}

#[test]
fn bottom_inset_uses_free_space_before_adding_travel() {
    let (_dir, mut engine) = open(
        r#"component App:
  view:
    column:
      scroll testId="fits" height=300 scrollTop=500 -exact-scroll-content-inset="0 0 80px":
        column height=220 flex-shrink=0
      scroll testId="over" height=300 -exact-scroll-content-inset="0 0 100px":
        column height=220 flex-shrink=0
"#,
        true,
    );
    assert_eq!(travelled(&mut engine, "fits"), [0., 0.]);
    assert_eq!(scroll(&mut engine, "over", ScrollMotion::End), 20.);
}

#[test]
fn bottom_inset_cannot_enable_a_clipped_axis() {
    for overflow in ["hidden", "clip"] {
        let source = format!(
            r#"component App:
  view:
    column:
      scroll testId="books" height=300 overflow="{overflow}" scrollTop=500 -exact-scroll-content-inset="0 0 80px":
        column height=300 flex-shrink=0
"#
        );
        let (_dir, mut engine) = open(&source, true);
        assert_eq!(travelled(&mut engine, "books"), [0., 0.]);
    }
}

#[test]
fn bottom_inset_metrics_match_the_settled_offset() {
    let source = r#"component App:
  state seen = ""
  action read:
    seen = (match scrollMetrics("books") { case some(m) => `${m.scrollTop} ${m.clientHeight} ${m.scrollHeight}`, case none => "none" })
  view:
    column:
      button "Read" testId="read" press=read
      text seen testId="log"
      scroll id="books" testId="books" height=300 -exact-scroll-content-inset="0 0 80px":
        column height=500 flex-shrink=0"#;
    let check = |app: &str, expected: &str| {
        let (_dir, mut engine) = open(app, true);
        scroll(&mut engine, "books", ScrollMotion::End);
        press(&mut engine, "read");
        assert_eq!(log(&mut engine), expected);
    };
    check(source, "280 220 500");
    let negative = source.replace("80px", "-20px");
    check(&negative, "180 320 500");
    check(&negative.replace("500", "220"), "0 320 320");
    let bar = format!(
        "{source}\n      column height=40 -exact-scroll-content-inset=\"bottom #books 8px\"\n"
    );
    check(&bar, "328 172 500");
    let list = source
        .replace(
            "scroll id",
            "list virtualized=true estimated-item-height=50 listStyle=\"none\" id",
        )
        .replace(
            "column height=500 flex-shrink=0",
            "for i in range(10) key=i:\n          view height=50",
        );
    check(&list, "200 300 500");
}

#[test]
fn bottom_inset_can_supply_the_second_axis() {
    let (_dir, mut engine) = open(
        r#"component App:
  state step = 0
  action resize:
    step = step + 1
  view:
    column:
      button "Resize" testId="resize" press=resize
      scroll testId="books" width=200 height=300 overflow="auto" scrollLeft=60 scrollTop=500 -exact-scroll-content-inset=(step == 0 ? "0 0 80px" : step == 2 ? "0px" : "0 0 100px"):
        column width=400 height=300 flex-shrink=0
"#,
        true,
    );
    assert_eq!(travelled(&mut engine, "books"), [60., 80.]);
    press(&mut engine, "resize");
    assert_eq!(travelled(&mut engine, "books"), [60., 100.]);
    for _ in 0..2 {
        press(&mut engine, "resize");
        assert_eq!(travelled(&mut engine, "books"), [60., 0.]);
    }
    let books = node(&mut engine, "books");
    assert_eq!(engine.test_scroll_horizontal(books), Some(true));
    run(
        &mut engine,
        Event::Pan {
            node: books,
            by: [-30., -80.],
        },
    );
    assert_eq!(travelled(&mut engine, "books"), [90., 80.]);
}

#[test]
fn bottom_inset_does_not_follow_an_append() {
    let source = r#"component App:
  state grew = false
  action next:
    grew = true
  view:
    column:
      button "Change" testId="next" press=next
      scroll testId="books" height=300 -exact-scroll-content-inset="0 0 100px":
        column height=(grew ? 250 : 220) flex-shrink=0
"#;
    let (_dir, mut engine) = open(source, true);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 20.);
    press(&mut engine, "next");
    assert_eq!(travelled(&mut engine, "books"), [0., 20.]);
    assert_eq!(scroll(&mut engine, "books", ScrollMotion::End), 50.);
}

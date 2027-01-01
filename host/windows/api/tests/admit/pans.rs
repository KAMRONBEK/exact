//! Drags of a page (LLP 1271.005 D15).
use super::{admit, plan, refused, App, Runner};
use exact_plan::Plan;

fn page(body: &str) -> Plan {
    plan(&format!(
        r#"component App:
  state x = 0
  state off = false
  action drag(dx: number, dy: number):
    x = x + dx
  action drop(vx: number, vy: number):
    x = 0
  action stop:
    x = 0
  view:
    column:
      {body}
"#
    ))
}

#[test]
fn windows_admits_a_drag_in_the_standard_program() {
    for body in [
        "column pan=drag height=40",
        "column pan=drag panrelease=drop pancancel=stop height=40",
        "column pan=(off ? none : drag) height=40",
        "button \"Go\" press=stop pan=drag",
        "column pan=drag height=40 touch-action=\"none\"",
        "column pan=drag height=40 touch-action=\"pan-y\"",
        "column pan=drag height=40 touch-action=\"pan-left pan-y\"",
        "column pan=drag height=40 touch-action=\"pinch-zoom\"",
        "dialog id=\"a\" pan=(off ? none : drag):\n        ::backdrop:\n          background-color=\"#00000080\"\n        text \"A\"",
    ] {
        let runner = admit(&page(body), &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{body}");
    }
}

#[test]
fn windows_names_the_drags_that_it_cannot_follow() {
    for (body, remedy) in [
        (
            "column panrelease=drop height=40 gesture=\"pan(x)\"",
            "does not run `gesture`",
        ),
        (
            "column panrelease=drop height=40",
            "Add `pan` with an action",
        ),
        (
            "iframe src=\"https://example.com\" aria-label=\"A\" pan=drag height=40",
            "on a box beside it or around it",
        ),
        (
            "text:\n        text \"A\" pan=drag\n        text \" b\"",
            "on the outer `text`",
        ),
        (
            "column pan=drag height=40 -exact-pan-start=\"left 20px\"",
            "on a narrow box at that side",
        ),
        (
            "input aria-label=\"A\" pan=drag",
            "on a box beside it or around it",
        ),
        (
            "textarea aria-label=\"A\" pan=drag",
            "on a box beside it or around it",
        ),
        (
            "input type=\"range\" aria-label=\"A\" pan=drag",
            "on a box beside it or around it",
        ),
        (
            "column height=40 touch-action=\"pan-y\"",
            "on an element with `pan`",
        ),
        (
            "column pan=drag height=40 touch-action=(off ? \"none\" : \"pan-y\")",
            "needs a literal `touch-action`",
        ),
    ] {
        let why = refused(&page(body));
        assert!(why.contains(remedy), "{body}: {why}");
        assert!(!why.contains("`data-*`"), "{body}: {why}");
        assert_eq!(why.lines().count(), 1, "{body}: {why}");
    }
}

/// The condition of a `pan` shares the dataset with the blocks of its element.
#[test]
fn windows_admits_a_conditional_drag_beside_the_blocks_of_a_route() {
    let page = |more: &str| {
        plan(&format!(
            r#"routes nav:
  home "/"
style Fades:
  ::view-transition-old:
    animation="none"
component App:
  state off = false
  action drag(dx: number, dy: number):
    off = true
  view:
    column navigationKey=`${{top(nav).id}}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` class=Fades pan=(off ? none : drag){more}:
          text e.name
"#
        ))
    };
    assert_eq!(refused(&page("")), "");
    let more = refused(&page(" data-kind=\"page\""));
    assert!(more.contains("`data-*`"), "{more}");
}

use crate::expr_tests::{build, days::BUILD_ROUTE, engine};

// Halves on both sides of zero, where rounding rules differ, before and after
// the press.
pub(crate) const MATH_BUTTON: &str = r#"fn price(cents: number) -> string:
  let dollars = floor(cents / 100)
  let rest = cents % 100
  `$${dollars}.${rest < 10 ? "0" : ""}${rest}`

component App:
  state cents = 1250
  action spend:
    cents = cents - 1500
  view:
    column:
      text price(cents) testId="price"
      text `${ceil(cents / 100)} ${round(cents / 100)} ${round(-cents / 100)}` testId="rounded"
      text `${max(cents, 0)} ${min(cents, 0)}` testId="bounds"
      button "Spend" press=spend testId="run"
"#;

#[test]
fn live_number_math_publishes_with_the_runners_labels() {
    let ids = ["price", "rounded", "bounds"].map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!("{route}{MATH_BUTTON}");
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["price"], "$12.50");
        assert_eq!(labels["rounded"], "13 13 -12");
        for id in &ids {
            assert!(html.contains(&format!(">{}<", labels[id])), "{id}: {html}");
        }
        for call in [
            "Math.floor(",
            "Math.ceil(",
            "Math.round(",
            "Math.max(",
            "Math.min(",
        ] {
            assert!(html.contains(call), "{call} missing for {source}");
        }
    }
}

#[test]
fn seeded_live_sine_is_still_refused() {
    let source = MATH_BUTTON.replace("ceil(cents / 100)", "sin(cents / 100)");
    let error = build(&source).unwrap_err();
    assert!(error.contains("Call lowering (Sin)"), "{error}");
}

#[test]
fn unwritten_record_and_enum_state_render_beside_live_state() {
    let source = r#"type Ticket = { title: string, done: bool }
enum Size = Small | Medium

component App:
  state ticket = Ticket(title="Fix login", done=false)
  state size = Size.Medium
  state n = 0
  derive closed = ticket with { done: true }
  action add:
    n = n + 1
  view:
    column:
      text ticket.title testId="title"
      text(closed != ticket ? "Closing changes it" : "Already closed", testId="closed")
      text(size == Size.Medium ? "Medium" : "Other", testId="size")
      button `Count ${n}` press=add testId="add"
"#;
    let html = build(source).unwrap_or_else(|e| panic!("{e}"));
    for text in ["Fix login", "Closing changes it", "Medium", "Count 0"] {
        assert!(html.contains(&format!(">{text}<")), "{text}: {html}");
    }
}

#[test]
fn matching_an_unwritten_enum_needs_no_script() {
    let html = build(
        r#"enum Size = Small | Medium
fn label(s: Size) -> string = match s { case Small => "S", case Medium => "M" }
component App:
  state size = Size.Medium
  view:
    text(label(size))
"#,
    )
    .unwrap();
    assert!(html.contains(">M<"), "{html}");
    assert!(!html.contains("<script"), "{html}");
}

#[test]
fn a_managed_input_adopts_the_rendered_record_field() {
    let html = build(
        r#"type Ticket = { title: string }
component App:
  state ticket = Ticket(title="Fix login")
  state edits = 0
  action edit(value: string):
    edits = edits + 1
  view:
    column:
      input(value=ticket.title, input=edit, aria-label="Title")
      text(`Edits ${edits}`)
"#,
    )
    .unwrap();
    let (markup, script) = html.split_once("<script>").unwrap();
    assert!(markup.contains(r#"value="Fix login""#), "{markup}");
    assert!(script.contains(r#""Fix login""#), "{script}");
}

#[test]
fn seeded_fixed_record_cannot_hide_a_changing_derive() {
    let error = build(
        r#"type Ticket = { title: string }
component App:
  state ticket = Ticket(title="Fix login")
  state n = 0
  derive count = n + 1
  action add:
    n = n + 1
  view:
    button(`${ticket.title} ${count}`, press=add)
"#,
    )
    .unwrap_err();
    assert!(error.contains("Field lowering"), "{error}");
}

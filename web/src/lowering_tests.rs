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

// A number that rounds by its binary value, letters with special case mappings, a `$&`
// replacement, an empty search over a surrogate pair, and reserved characters.
pub(crate) const TEXT_CALLS: &str = r#"component App:
  state n = 1.005
  state name = "Straße 😀, Σίσυφος"
  derive slug = name.toLowerCase().replaceAll(" ", "-")
  action edit:
    n = n * -1000.5
    name = `${name.toUpperCase()} & ${encodeURIComponent(name)}`.replaceAll(",", ";")
  view:
    column:
      text n.toFixed(2) testId="fixed"
      text name.toUpperCase() testId="upper"
      text slug testId="slug"
      text name.replaceAll("t", "[$&]") testId="marked"
      text name.replaceAll("", "|") testId="split"
      text encodeURIComponent(name) testId="encoded"
      button "Edit" press=edit testId="run"
"#;

pub(crate) const TEXT_CALL_LABELS: [&str; 6] =
    ["fixed", "upper", "slug", "marked", "split", "encoded"];

#[test]
fn live_text_calls_publish_with_the_runners_labels() {
    let ids = TEXT_CALL_LABELS.map(String::from);
    for route in ["", BUILD_ROUTE] {
        let source = format!("{route}{TEXT_CALLS}");
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        let labels = engine(&source, &ids);
        assert_eq!(labels["fixed"], "1.00");
        assert_eq!(labels["upper"], "STRASSE 😀, ΣΊΣΥΦΟΣ");
        assert_eq!(labels["slug"], "straße-😀,-σίσυφος");
        for id in &ids {
            assert!(html.contains(&format!(">{}<", labels[id])), "{id}: {html}");
        }
        assert_eq!(html.matches("const $fixed=").count(), 1, "{html}");
    }
    let plain = build(&TEXT_CALLS.replace("n.toFixed(2)", "n.toString()")).unwrap();
    assert!(!plain.contains("$fixed"), "{plain}");
}

/// A page keeps the script it had when one of these calls sits beside something the small
/// script cannot print, and a routed page keeps its length check.
#[test]
fn text_calls_leave_the_scripts_of_other_pages_alone() {
    let count = |body: &str| {
        format!("component App:\n  state word = \"a b\"\n  state n = 0\n{body}      text `${{n}}`\n")
    };
    let add = "  action add(v: string):\n    n = n + 1\n    word = v\n";
    let only_n = "  action add:\n    n = n + 1\n";
    let fixed = count(&format!("{only_n}  view:\n    column:\n      button \"Add\" press=add aria-label=word.toUpperCase()\n"));
    assert!(build(&fixed).unwrap().contains("aria-label=\"A B\""));
    let derive = "  derive caption = word.toUpperCase() + word\n";
    let field = "  view:\n    column:\n      input value=word input=add aria-label=\"Word\"\n      text caption\n";
    let split = "      text word.split(\" \").length.toString()\n";
    for source in [
        count(&format!("{derive}{add}{field}{split}")),
        format!("{BUILD_ROUTE}{}", count(&format!("{derive}{add}{field}"))),
    ] {
        let html = build(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        assert!(html.contains("67108864"), "{html}");
    }
}

// Stored text can feed its own growth on the next turn. A label cannot.
#[test]
fn only_stored_text_carries_the_size_check() {
    let source = r#"component App:
  state name = "a"
  action add:
    name = "b"
  view:
    column:
      text name.toUpperCase()
      button "Add" press=add
"#;
    let label = build(source).unwrap();
    assert!(!label.contains("$concat"), "{label}");
    for (call, measured) in [
        ("name.toLowerCase()", true),
        ("name.toUpperCase()", true),
        (r#"name.replaceAll("a", "aa")"#, true),
        ("encodeURIComponent(name)", true),
        ("name.length.toFixed(2)", false),
    ] {
        let stored = build(&source.replace("\"b\"", call)).unwrap();
        let check = stored.contains("=$concat(") && stored.contains(r#","",67108864);"#);
        assert_eq!(check, measured, "{call}: {stored}");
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

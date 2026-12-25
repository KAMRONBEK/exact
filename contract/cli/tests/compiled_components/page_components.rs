//! A component that a route names can also be called with a key, which keeps a frame for that
//! call. Such a page compares with the inline expansion of the same page without the key.

use super::*;

const APP: &str = r#"routes nav
  home "/" Home
  far "/far/:id" Badge
  also "/also" Badge
  notfound Lost
component App
  action go
    nav = push(nav, path("far", "7"))
  action leave
    nav = back(nav)
  view
    column
      button "go" press=go testId="go"
      button "leave" press=leave testId="leave"
      outlet
component Lost
  view
    text "Lost"
component Home
  state k = 1
  view
    column
      CALL
"#;

/// The page with `call` in its home page, and `rest` for the other components.
fn page(call: &str, rest: &str) -> String {
    format!("{}{rest}", APP.replace("CALL", call))
}

fn assert_like_inline(source: &str) {
    let keyed = contract::compile(source).unwrap_or_else(|e| panic!("{source}\n{e}"));
    assert!(!keyed.component_defs.is_empty(), "{source}");
    let plain = contract::compile_inline(&source.replace(" key=k", "")).unwrap();
    let [mut keyed, mut plain] = [keyed, plain].map(|plan| boot(plan).unwrap());
    assert_eq!(snap_tree(&keyed), snap_tree(&plain), "{source}");
    for step in ["see", "go", "see", "leave", "see"] {
        for r in [&mut keyed, &mut plain] {
            if let Some(button) = find_by_test_id(r, step) {
                r.dispatch(button, Event::Press).unwrap();
            }
        }
        assert_eq!(snap_tree(&keyed), snap_tree(&plain), "{step}\n{source}");
    }
}

/// The snapshots include `navigationKey`, so they also show that each page keeps its own.
#[test]
fn a_page_component_with_a_key_elsewhere_reads_the_router() {
    let badge = |body: &str| format!("component Badge(id: string = \"none\")\n{body}");
    let text =
        badge("  view\n    column\n      text `${top(nav).name} ${stack(nav).length} ${id}`\n");
    for body in [
        "  view\n    column\n      text \"no read\"\n",
        "  derive where = top(nav).name\n  view\n    column\n      if stack(nav).length > 1\n        text where\n",
        "  state seen = \"\"\n  action see\n    seen = top(nav).name\n  view\n    column\n      button \"see\" press=see testId=\"see\"\n      text seen\n",
        "  view\n    column\n      for e in stack(nav) key=e.id\n        text e.name\n",
    ] {
        assert_like_inline(&page("Badge() key=k", &badge(body)));
    }
    assert_like_inline(&page("Badge() key=k\n      Badge()", &text));
    let slot = "component Card\n  slot\n  view\n    column\n      children\n";
    assert_like_inline(&page(
        "Card() key=k:\n        Badge()",
        &format!("{slot}{text}"),
    ));
    let nested = "component Card(nav: string)\n  state n = 0\n  view\n    column\n      text `${nav} ${n}`\n      Badge()\n";
    assert_like_inline(&page(
        "Card(nav=\"mine\") key=k",
        &format!("{nested}{text}"),
    ));
    let merged = "component Card\n  view\n    column a11y-merge=true\n      Badge()\n";
    assert_like_inline(&page("Card() key=k", &format!("{merged}{text}")));
    let own = "component Badge(id: string = \"none\", nav: string = \"mine\")\n  view\n    column\n      text nav\n";
    assert_like_inline(&page("Card() key=k", &format!("{merged}{own}")));
}

/// A `scroll` keeps `Badge` out of a shared body, so the keyed `Card` holds a copy of it.
#[test]
fn a_copied_page_component_reads_the_router_and_not_a_name_of_its_holder() {
    let badge = "component Badge(id: string = \"none\")\n  view\n    scroll max-height=400\n      text `${top(nav).name} ${id}`\n";
    let card = |props: &str, rows: &str| {
        format!("component Card{props}\n  view\n    column\n{rows}{badge}")
    };
    assert_like_inline(&page("Card() key=k", &card("", "      Badge()\n")));
    let rows = "      for nav in [\"a\", \"b\"] key=nav\n        text nav\n        Badge()\n";
    assert_like_inline(&page("Card() key=k", &card("", rows)));
    let tile = "component Tile(nav: string)\n  state n = 0\n  view\n    text `${nav} ${n}`\n";
    let beside = "Card() key=k\n      Tile(nav=\"mine\") key=k";
    assert_like_inline(&page(
        beside,
        &format!("{}{tile}", card("", "      Badge()\n")),
    ));
    // A router that the holder declares under that name serves the copy.
    let handed = card("(nav: Router)", "      text top(nav).name\n      Badge()\n");
    assert_like_inline(&page("Card(nav=nav) key=k", &handed));
    let own = card("(nav: string)", "      text nav\n      Badge()\n");
    let refused = contract::compile(&page("Card(nav=\"mine\") key=k", &own)).unwrap_err();
    assert_eq!(refused.id, "lower-component-key", "{refused}");
}

/// The root of `Badge` is another component, which then also stands under a key.
#[test]
fn a_component_at_the_root_of_a_page_component_can_stand_under_a_key() {
    let nested = "component Badge(id: string = \"none\")\n  view\n    Inner(id=id)\ncomponent Inner(id: string)\n  view\n    column\n      text id\n";
    assert_like_inline(&page("Inner(id=\"x\") key=k", nested));
}

/// Such a `Badge` does not read the router, so a `Card` that declares the name can hold a copy.
#[test]
fn a_copied_page_component_with_its_own_name_for_the_router_stays_in_its_holder() {
    let param = "component Badge(id: string = \"none\", nav: string = \"own\")\n  view\n    scroll max-height=400\n      text `${nav} ${id}`\n";
    let row = "component Badge(id: string = \"none\")\n  view\n    scroll max-height=400\n      for nav in [id, \"own\"] key=nav\n        text nav testId=nav\n";
    let card = "component Card(nav: string)\n  view\n    column\n      text nav\n";
    for (badge, call) in [
        (param, "Badge()"),
        (param, "Badge(nav=nav)"),
        (row, "Badge()"),
    ] {
        assert_like_inline(&page(
            "Card(nav=\"mine\") key=k",
            &format!("{card}      {call}\n{badge}"),
        ));
    }
}

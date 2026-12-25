//! A component's body reads the file's `data`, whatever the root declares.

use super::{boot, text_of, view_id, EmptySource, Event, Kernel, Runner};
use contract::{compile_at_tier, compile_warned, ComponentTier};

/// `Leaf` reads `items` in a state, a derive, an action, a loop and text, in
/// uses that the root, a loop, a slot and another component make.
const APP: &str = "data items: string[] = [\"a\", \"b\", \"c\"]
type Item = { id: string }
source fetch(n: number) as shape Item[]
  url \"https://notes.example/items/{n}\"
component App
  state hits = 0
  ROOT
  action bump
    hits = hits + 1
  view
    column
      button `${hits}` press=bump
      Leaf(id=\"root\")
      for items in [\"row\"] key=items
        Leaf(id=items)
      Card()
        Leaf(id=\"slot\")
component Card
  slot
  view
    column
      Count(id=\"nested\", list=items)
      children
component Count(id: string, list: string[])
  view
    text `${list.length}` testId=id
component Leaf(id: string)
  state size = items.length
  state last = \"-\"
  derive all = items.join(\"\")
  action read
    last = items.join(\"+\")
  view
    column
      button `${size} ${all} ${last}` testId=id press=read
      for item in items key=item
        text item testId=`${id}-${item}`
";

#[test]
fn a_body_reads_the_files_data_beside_a_root_name() {
    use ComponentTier::{Defs, Frames, Inline};
    for root in [
        "state items = \"root\"",
        "derive items = hits + 1",
        "resource items = fetch(hits) as shape Item[] else empty()",
        "mutation items as shape Item",
        "action items\n    hits = 9",
    ] {
        for tier in [Inline, Defs, Frames] {
            let plan = compile_at_tier(&APP.replace("ROOT", root), tier)
                .unwrap_or_else(|e| panic!("{root} {tier:?}: {e}"));
            let (kernel, config) = (Kernel::with_monospace(), Default::default());
            let mut r = Runner::boot(plan, EmptySource, kernel, config, "/").unwrap();
            assert_eq!(text_of(&r, "nested"), "3", "{root} {tier:?}");
            for id in ["root", "row", "slot"] {
                assert_eq!(text_of(&r, id), "3 abc -", "{root} {tier:?} {id}");
                r.dispatch(view_id(&r, id), Event::Press).unwrap();
                assert_eq!(text_of(&r, id), "3 abc a+b+c", "{root} {tier:?} {id}");
                assert_eq!(text_of(&r, &format!("{id}-c")), "c", "{root} {tier:?}");
            }
        }
    }
}

#[test]
fn a_component_that_declares_the_name_reads_its_own() {
    let src = "data title: string = \"file\"
data max: number = 7
component App
  state title = \"root\"
  state max = 1
  state picked = \"\"
  action pick(name: string)
    picked = name
  view
    column
      text `${title}${max}${picked}` testId=\"root\"
      State()
      Prop(title=title)
      Action()
      Passed(title=pick)
      Call()
component State
  state title = \"own\"
  view
    text title testId=\"state\"
component Prop(title: string)
  view
    text title testId=\"prop\"
component Action
  state seen = \"\"
  action title
    seen = \"called\"
  view
    button seen press=title testId=\"action\"
component Passed(title: action(string))
  view
    button \"pick\" press=title(\"-picked\") testId=\"passed\"
component Call
  view
    text `${max(2, 3)} ${max}` testId=\"call\"
";
    let (_, mut r) = boot(src, EmptySource);
    for id in ["action", "passed"] {
        r.dispatch(view_id(&r, id), Event::Press).unwrap();
    }
    let read = ["root", "state", "prop", "action", "call"].map(|id| text_of(&r, id));
    assert_eq!(read, ["root1-picked", "own", "root", "called", "3 7"]);
}

/// A `strong` keeps `Row` inline in the body the two `Outer`s share, so there
/// `Outer`'s prop is the name beside the read.
#[test]
fn a_use_inlined_in_a_shared_body_reads_the_files_data() {
    let src = "data title: string = \"file\"
component App
  view
    column
      Outer(id=\"a\", title=\"one\")
      Outer(id=\"b\", title=\"two\")
component Outer(id: string, title: string)
  view
    column
      text title
      Row(id=id)
component Row(id: string)
  view
    strong title testId=id
";
    let (plan, r) = boot(src, EmptySource);
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(["a", "b"].map(|id| text_of(&r, id)), ["file"; 2]);
}

#[test]
fn a_components_request_sends_the_files_data() {
    let src = "data limit: number = 3
data nav: string = \"map\"
type Item = { id: string }
source fetch(n: number) as shape Item[]
  url \"https://notes.example/items/{n}\"
routes nav
  home \"/\" Home
component App
  state limit = 90
  view
    column
      text `${limit}`
      Leaf()
      outlet(nav)
component Home
  resource shown = fetch(limit) as shape Item[] else empty()
  view
    text `${shown.length}${top(nav).name}` testId=\"home\"
component Leaf
  resource more = fetch(limit + 1) as shape Item[] else empty()
  view
    text `${more.length}${nav}` testId=\"leaf\"
";
    let (_, mut r) = boot(src, EmptySource);
    assert_eq!(text_of(&r, "leaf"), "0map");
    assert_eq!(text_of(&r, "home"), "0home");
    let asked = r.take_requests().into_iter();
    let mut asked: Vec<_> = asked.map(|p| p.request.url.to_string()).collect();
    asked.sort();
    let items = "https://notes.example/items";
    assert_eq!(asked, [format!("{items}/3"), format!("{items}/4")]);
}

#[test]
fn a_message_names_the_data_as_written() {
    let src = "data gone: string = \"x\"
component App
  state gone = \"root\"
  view
    column
      text gone
      Swipe()
component Swipe
  view
    scroll swipeContent=\"row\" swipeTrailing=`delete-${gone}` overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-snap-type=\"x mandatory\"
      row id=\"row\" width=\"100%\" flex-shrink=0 scroll-snap-align=\"start\"
        text \"Milk\"
";
    let (plan, warnings) = compile_warned(src);
    plan.unwrap();
    let message = &warnings[0].message;
    assert!(
        message.contains("`swipeTrailing` names `delete-${gone}`,"),
        "{message}"
    );
}

#[test]
fn a_shared_label_reads_the_same_data_as_its_text() {
    let src = r#"data title: string = "file"
data id: string = "shadowed"
component App:
  state title = "root"
  view:
    column:
      text title
      row a11y-merge=true testId="group":
        Label(id="a")
        Label(id="b")
component Label(id: string):
  derive caption = `${id} ${title}`
  view:
    text caption testId=id
"#;
    let (plan, r) = boot(src, EmptySource);
    assert_eq!(plan.component_uses.len(), 2);
    assert_eq!(text_of(&r, "a"), "a file");
    let key = r.kernel().find_by_test_id("group")[0];
    let row = r.kernel().node_by_key(key).unwrap();
    assert_eq!(
        row.props.str(super::PropId::AccessibilityLabel),
        Some("a file, b file")
    );
}

#[test]
fn the_lean_view_reads_file_data_beside_a_root_state() {
    let source = r#"type Item = { caption: string }
data label: string = "file"
data items: Item[] = [Item(caption=label)]
data item: string = "shadowed"
component App:
  state items = "root"
  view:
    column:
      text items
      Leaf()
component Leaf:
  view:
    column:
      for item in items key=item.caption:
        text item.caption
"#;
    for emit in [contract::lean::lean, contract::lean::lean_components] {
        let emitted = emit(source, "Page").unwrap();
        assert!(emitted.contains(r#"(.var "items")"#), "{emitted}");
        assert!(emitted.contains(r#"(.str "file")"#), "{emitted}");
        assert!(!emitted.contains("shadowed"), "{emitted}");
    }
}

#[test]
fn lean_reads_data_only_in_value_positions() {
    let source = r#"style badge:
  color="red"
data badge: string = "style"
data chart: string = "label"
data cond: bool = true
data document: string = "title"
data switch: string = "Toggle"
data multiple: string = "Files"
component App:
  state enabled = false
  view:
    scroll document height=100:
      canvas surface=chart width=100 height=100
      canvas surface=chart(chart) width=100 height=100
      text document class=badge
      text "choice" class=(cond ? badge : none)
      input type="checkbox" switch bind=enabled aria-label=switch
      input type="file" multiple aria-label=multiple
"#;
    for emit in [contract::lean::lean, contract::lean::lean_components] {
        let program = emit(source, "Page").unwrap();
        for term in [
            r#"("surface", (.var "chart"))"#,
            r#"(.call "chart" [(.typed (.str "label") .string)])"#,
            r#"("class", (.var "badge"))"#,
            r#"(.ternary (.typed (.bool true) .bool) (.var "badge") .none)"#,
            r#""scroll" [(.var "document")]"#,
            r#""input" [(.var "switch")]"#,
            r#""input" [(.var "multiple")]"#,
            r#"(.str "title")"#,
            r#"(.str "Toggle")"#,
            r#"(.str "Files")"#,
        ] {
            assert!(program.contains(term), "missing {term} in {program}");
        }
    }
}

fn lean_with_data(source: &str, data: &str) -> [Result<String, contract::CompileError>; 2] {
    use contract::lean::{lean_components_path, lean_path};
    use std::fs;

    let dir = super::llp1223_001::temp_dir("lean-data");
    let path = dir.join("app.contract");
    fs::write(&path, source).unwrap();
    fs::write(dir.join("data.json"), data).unwrap();
    let programs = [lean_path, lean_components_path].map(|emit| emit(&path, "Page"));
    fs::remove_dir_all(dir).unwrap();
    programs
}

#[test]
fn lean_refuses_unit_in_file_data() {
    let unit = r#"data u: unit from "./data.json"
component App:
  state value = u
  view:
    text "ok"
"#;
    let record = r#"type Row = { u: unit, label: string }
data row: Row from "./data.json"
fn caption() -> string = row.label
component App:
  view:
    text caption()
"#;
    for (source, data) in [(unit, "null"), (record, r#"{"u":null,"label":"file"}"#)] {
        for program in lean_with_data(source, data) {
            let error = program.unwrap_err();
            assert_eq!(error.id, "lean-unexpanded", "{error}");
            assert!(
                error.message.contains("file data of type `unit`"),
                "{error}"
            );
        }
    }
}

/// The compiler shares calls that it cannot expand, or that would expand too far.
#[test]
fn lean_embeds_a_page_that_compiles_with_its_calls_shared() {
    let calls = "      Fold(start=false):\n        Ask()\n".repeat(8);
    let page = format!(
        "type P = {{
  n: number,
}}
component App:
  resource late = wait() as shape P[]
  view:
    column:
{calls}      Fold(start=late.length > 0):
        Ask()
component Fold(start: bool):
  slot
  state open = start
  action turn:
    open = !open
  view:
    column:
      button(\"turn\", press=turn, appearance=\"none\")
      if open:
        children
component Ask:
  resource rows = wait() as shape P[]
  view:
    text(rows.length.toString())
"
    );
    contract::compile(&page).unwrap();
    contract::lean::lean_components(&page, "Page").unwrap();
    let error = contract::lean::lean(&page, "Page").unwrap_err();
    assert_eq!(error.id, "lean-unexpanded", "{error}");
    assert!(
        error.message.contains("`contract lean --components`"),
        "{error}"
    );

    let calls: String = (0..6)
        .map(|i| format!("{}Arms(k=k):\n", "  ".repeat(3 + i)))
        .collect();
    let arms: String = (0..4)
        .map(|arm| format!("      if k == {arm}:\n        children\n"))
        .collect();
    let page = format!(
        "type P = {{
  n: number,
}}
component App:
  state k = 0
  view:
    column:
{calls}{}Ask()
component Arms(k: number):
  slot
  view:
    column:
{arms}component Ask:
  resource rows = wait() as shape P[]
  view:
    text(rows.length.toString())
",
        "  ".repeat(9)
    );
    contract::compile(&page).unwrap();
    for emit in [contract::lean::lean, contract::lean::lean_components] {
        emit(&page, "Page").unwrap();
    }
}

#[test]
fn lean_keeps_the_item_shape_of_an_empty_bounded_list() {
    let source = r#"type Item = { name: string }
enum Catalog = Pending | Ready(items: Item[4], label: string?, note: string?)
data catalog: Catalog from "./data.json"
fn count() -> number = match catalog {
  case Pending => 0,
  case Ready(items, label, note) => items.map(item => item.name).length
}
component App:
  view:
    text `${count()}`
"#;
    let data = r#"{"$":"Ready","items":[],"label":"file","note":null}"#;
    for program in lean_with_data(source, data) {
        let emitted = program.unwrap();
        for term in [
            r#"name := "Item", fields := [{ name := "name", ty := .string }]"#,
            r#"(.list (.record "Item"))"#,
            r#"("Ready__items", (.list []))"#,
            r#"("Ready__label", (.some (.str "file")))"#,
            r#"("Ready__note", .none)"#,
        ] {
            assert!(emitted.contains(term), "missing {term} in {emitted}");
        }
    }
}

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
    text `${shown.length}${top(nav).id}` testId=\"home\"
component Leaf
  resource more = fetch(limit + 1) as shape Item[] else empty()
  view
    text `${more.length}${nav}` testId=\"leaf\"
";
    let (_, mut r) = boot(src, EmptySource);
    assert_eq!(text_of(&r, "leaf"), "0map");
    // A route's component sees the router under that name.
    assert_ne!(text_of(&r, "home"), "0map");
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

//! LLP 1116.020 D1: `delete=action` on a list row is its swipe to delete.
//! Lowering expands it to the swipe form (`contract/lower/src/swipe_rows.rs`):
//! the row in a sideways snap scroll beside a destructive Delete button
//! that runs the action, disabled where the row is, the row styled as its
//! grouped list's row with its inset inside it.

use crate::exact_runner::{DataError, DataSource, Event, Runner, Value};
use crate::exact_runner::{Frame, Kernel, Offer};
use crate::folder::Folder;
use contract_syntax::{Attr, Expr, Node};
use exact_kernel_style::{PropId, StyleId};

struct NoData;
impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

/// Notes `1` and the locked `2`, and `list` as the view under a 402 × 874 column.
fn app(list: &str) -> String {
    let list = list
        .lines()
        .map(|l| format!("      {l}\n"))
        .collect::<String>();
    format!(
        "type Note = {{\n  id: string,\n  title: string,\n  locked: bool,\n}}\n\ncomponent App\n  state notes = [Note(id=\"1\", title=\"Groceries\", locked=false), Note(id=\"2\", title=\"Locked\", locked=true)]\n  state opened = \"\"\n  action remove(id: string)\n    notes = notes.filter(n => n.id != id)\n  action open(id: string)\n    opened = id\n  view\n    column testId=\"root\" width=402 height=874\n{list}"
    )
}

fn boot(list: &str) -> Runner<NoData> {
    boot_source(&app(list))
}

fn boot_source(source: &str) -> Runner<NoData> {
    let plan = contract::bake(
        contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}")),
        NoData,
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = r.kernel_mut();
    let root = k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id;
    k.compute_layout(root, Offer::definite(402.0, 874.0))
        .unwrap();
    r
}

fn id(r: &Runner<NoData>, test_id: &str) -> Option<u32> {
    let k = r.kernel();
    k.find_by_test_id(test_id)
        .first()
        .map(|key| k.node_by_key(*key).unwrap().id)
}

const GROUPED: &str = "list listStyle=\"inset-grouped\" flex=1
  section
    for n in notes key=n.id
      button press=open(n.id) delete=remove(n.id) disabled=n.locked testId=`note-${n.id}`
        text n.title testId=`title-${n.id}`
        image \"symbol:forward-chevron\"
    button press=open(\"plain\")
      text \"Plain\" testId=\"title-plain\"";

#[test]
fn a_grouped_rows_delete_is_its_swipe_and_its_lock_keeps_it() {
    let mut r = boot(GROUPED);
    let row = id(&r, "note-1").unwrap();
    let k = r.kernel();
    let scroll = k.node(k.node(row).unwrap().parent.unwrap()).unwrap();
    assert_eq!(
        scroll.props.str(PropId::SwipeContent),
        Some("exact-swipe-row")
    );
    assert_eq!(
        scroll.props.str(PropId::SwipeTrailing),
        Some("exact-swipe-delete")
    );
    let delete = k.node(id(&r, "note-1-delete").unwrap()).unwrap();
    assert_eq!(delete.props.str(PropId::Id), Some("exact-swipe-delete"));
    assert_eq!(delete.props.bool(PropId::Destructive), Some(true));
    assert_eq!(delete.props.str(PropId::AccessibilityLabel), Some("Delete"));
    // The row is a row: its text where any row's starts, its height a row's. The inset is
    // inside it, so UIKit's cell and its long-press preview hold it: the scroll stands at the
    // card's edge.
    let x = |t: &str| k.node(id(&r, t).unwrap()).unwrap().frame.x;
    assert_eq!(
        x("title-1"),
        x("title-plain"),
        "the text at the row's inset"
    );
    assert_eq!(
        x("title-1") - scroll.frame.x,
        16.0,
        "the scroll at the card's edge"
    );
    assert_eq!(k.node(row).unwrap().frame.height, 52.0, "a row's height");
    // The lock is the delete's: the row still opens.
    let locked = id(&r, "note-2-delete").unwrap();
    assert_eq!(
        k.node(locked).unwrap().props.bool(PropId::Disabled),
        Some(true)
    );
    assert_eq!(
        k.node(id(&r, "note-2").unwrap())
            .unwrap()
            .props
            .bool(PropId::Disabled),
        None
    );
    r.dispatch(id(&r, "note-2").unwrap(), Event::Press).unwrap();
    assert_eq!(r.slot("opened").and_then(Value::as_str), Some("2"));
    // The gesture runs the action.
    r.dispatch(id(&r, "note-1-delete").unwrap(), Event::Press)
        .unwrap();
    assert!(id(&r, "note-1").is_none(), "the row is gone");
}

const WRITTEN: &str = "list listStyle=\"inset-grouped\" flex=1
  section
    for n in notes key=n.id
      scroll swipeContent=`row-${n.id}` swipeTrailing=`flag-${n.id}` testId=`swipe-${n.id}` overflow-x=\"scroll\" overflow-y=\"hidden\" scrollbar-width=\"none\" scroll-snap-type=\"x mandatory\"
        button press=open(n.id) id=`row-${n.id}` testId=`note-${n.id}` width=\"100%\" flex-shrink=0 scroll-snap-align=\"start\"
          text n.title testId=`title-${n.id}`
          image \"symbol:forward-chevron\" testId=`chevron-${n.id}`
        button press=remove(n.id) id=`flag-${n.id}` testId=`flag-${n.id}` flex-shrink=0 scroll-snap-align=\"start\"
          text \"Flag\"
    button press=open(\"plain\")
      text \"Plain\" testId=\"title-plain\"
      image \"symbol:forward-chevron\" testId=\"chevron-plain\"";

/// A swipe written by hand in a grouped list is styled as `delete=`'s is:
/// the row it names is the grouped row, with its inset and its parts'
/// rules, and the scroll takes the row's box in the card, its content and
/// actions side by side.
#[test]
fn a_hand_written_swipe_rows_content_is_the_grouped_row() {
    let r = boot(WRITTEN);
    let k = r.kernel();
    let frame = |t: &str| k.node(id(&r, t).unwrap()).unwrap().frame;
    let scroll = frame("swipe-1");
    assert_eq!(
        frame("title-1").x,
        frame("title-plain").x,
        "the text at the row's inset"
    );
    assert_eq!(
        frame("title-1").x - scroll.x,
        16.0,
        "the scroll at the card's edge"
    );
    assert_eq!(
        frame("chevron-1").x + frame("chevron-1").width,
        frame("chevron-plain").x + frame("chevron-plain").width,
        "the chevron at the row's trailing edge, the accessory"
    );
    assert_eq!(frame("note-1").height, 52.0, "a row's height");
    assert_eq!(
        frame("note-1").width,
        scroll.width,
        "the row as wide as its scroll"
    );
    assert!(
        frame("flag-1").x >= frame("note-1").x + frame("note-1").width,
        "the action beside it"
    );
}

const NESTED: &str = "list listStyle=\"inset-grouped\" flex=1
  section
    for n in notes key=n.id
      scroll swipeContent=`row-${n.id}` swipeLeading=`pin-${n.id}` testId=`swipe-${n.id}` overflow-x=\"scroll\" overflow-y=\"hidden\" scrollbar-width=\"none\" scroll-snap-type=\"x mandatory\"
        row testId=`wrap-${n.id}` width=\"100%\"
          button press=open(n.id) id=`pin-${n.id}` flex-shrink=0 scroll-snap-align=\"start\"
            text \"Pin\"
          button press=open(n.id) id=`row-${n.id}` testId=`note-${n.id}` width=\"100%\" flex-shrink=0 scroll-snap-align=\"start\"
            text n.title testId=`title-${n.id}`
            image \"symbol:forward-chevron\" testId=`chevron-${n.id}`
    button press=open(\"plain\") testId=\"plain\"
      text \"Plain\" testId=\"title-plain\"
      image \"symbol:forward-chevron\" testId=\"chevron-plain\"";

/// A hand-written swipe whose row stands in a wrapper beside its leading
/// actions (Messages' inbox) is the grouped row too.
#[test]
fn a_hand_written_swipes_nested_content_is_the_grouped_row() {
    let r = boot(NESTED);
    let k = r.kernel();
    let frame = |t: &str| k.node(id(&r, t).unwrap()).unwrap().frame;
    assert_eq!(frame("note-1").height, 52.0, "a row's height");
    let inset = |row: &str, chevron: &str| {
        frame(row).x + frame(row).width - frame(chevron).x - frame(chevron).width
    };
    assert_eq!(
        inset("note-1", "chevron-1"),
        inset("plain", "chevron-plain"),
        "the chevron at the row's trailing inset, the accessory"
    );
    assert_eq!(
        frame("title-1").x - frame("note-1").x,
        frame("title-plain").x - frame("plain").x,
        "the text at the row's leading inset"
    );
}

const ARMS: &str = "list listStyle=\"inset-grouped\" flex=1
  section
    for n in notes key=n.id
      scroll swipeContent=`row-${n.id}` swipeTrailing=`flag-${n.id}` testId=`swipe-${n.id}` overflow-x=\"scroll\" overflow-y=\"hidden\" scrollbar-width=\"none\" scroll-snap-type=\"x mandatory\"
        if n.locked
          button press=open(n.id) id=`row-${n.id}` testId=`note-${n.id}` width=\"100%\" flex-shrink=0 scroll-snap-align=\"start\"
            text n.title testId=`title-${n.id}`
            image \"symbol:lock\"
        else
          button press=open(n.id) id=`row-${n.id}` testId=`note-${n.id}` width=\"100%\" flex-shrink=0 scroll-snap-align=\"start\"
            text n.title testId=`title-${n.id}`
            image \"symbol:forward-chevron\" testId=`chevron-${n.id}`
        button press=remove(n.id) id=`flag-${n.id}` flex-shrink=0 scroll-snap-align=\"start\"
          text \"Flag\"
    button press=open(\"plain\") testId=\"plain\"
      text \"Plain\" testId=\"title-plain\"
      image \"symbol:forward-chevron\" testId=\"chevron-plain\"";

/// A hand-written swipe whose content is written in each arm of an `if` is
/// the grouped row in either arm, as a direct child is.
#[test]
fn a_hand_written_swipes_content_in_an_if_is_the_grouped_row() {
    let r = boot(ARMS);
    let k = r.kernel();
    let frame = |t: &str| k.node(id(&r, t).unwrap()).unwrap().frame;
    for n in ["1", "2"] {
        let (row, title, scroll) = (
            frame(&format!("note-{n}")),
            frame(&format!("title-{n}")),
            frame(&format!("swipe-{n}")),
        );
        assert_eq!(row.height, 52.0, "{n}: a row's height");
        assert_eq!(
            title.x,
            frame("title-plain").x,
            "{n}: the text at the row's inset"
        );
        assert_eq!(
            title.x - scroll.x,
            16.0,
            "{n}: the scroll at the card's edge"
        );
    }
}

/// A scroll's class moves the row's insets to the scroll only where one of its arms sets a
/// leading padding, as the same attributes written on the scroll do.
#[test]
fn a_hand_written_swipes_class_is_read_as_its_own_attributes() {
    let tree = |attrs: &str| {
        let list = WRITTEN.replacen("scroll ", &format!("scroll {attrs} "), 1);
        let styles = "style Surface\n  background-color=\"transparent\"\nstyle Round = Surface with\n  border-radius=4\nstyle Padded\n  padding-left=8\nstyle Block\n  padding=\"2px 8px\"\nstyle Logical\n  padding-inline=8\nstyle Inner = Padded with\n  opacity=1\nstyle Trailing\n  padding-right=8\n\n";
        let r = boot_source(&format!("{styles}{}", app(&list)));
        let k = r.kernel();
        let mut nodes = Vec::new();
        let mut stack = vec![id(&r, "root").unwrap()];
        while let Some(node) = stack.pop() {
            let node = k.node(node).unwrap();
            nodes.push(format!("{:?} {:?}", node.frame, node.style));
            stack.extend(node.children());
        }
        let x = |t: &str| k.node(id(&r, t).unwrap()).unwrap().frame.x;
        (nodes, x("title-1") - x("title-plain"))
    };
    for (class, own, leads) in [
        ("Surface", "background-color=\"transparent\"", false),
        (
            "Round",
            "background-color=\"transparent\" border-radius=4",
            false,
        ),
        (
            "(opened == \"\" ? Surface : none)",
            "background-color=(opened == \"\" ? \"transparent\" : none)",
            false,
        ),
        ("Trailing", "padding-right=8", false),
        ("Padded", "padding-left=8", true),
        ("Block", "padding=\"2px 8px\"", true),
        ("Logical", "padding-inline=8", true),
        ("Inner", "padding-left=8 opacity=1", true),
        (
            "(opened == \"\" ? Surface : Padded)",
            "background-color=(opened == \"\" ? \"transparent\" : none) padding-left=(opened == \"\" ? none : 8)",
            true,
        ),
    ] {
        let (classed, offset) = tree(&format!("class={class}"));
        let (written, _) = tree(own);
        assert!(classed == written, "class={class} is not {own}");
        assert!(leads || offset == 0.0, "class={class}: the label is {offset} off");
    }
}

#[test]
fn a_cells_delete_is_its_swipe() {
    let mut r = boot("list flex=1\n  for n in notes key=n.id\n    row id=`own-${n.id}` delete=remove(n.id) testId=`note-${n.id}`\n      text n.title");
    let row = id(&r, "note-1").unwrap();
    let k = r.kernel();
    let scroll = k.node(k.node(row).unwrap().parent.unwrap()).unwrap();
    assert_eq!(
        scroll.props.str(PropId::SwipeContent),
        Some("own-1"),
        "the row's own id"
    );
    r.dispatch(id(&r, "note-1-delete").unwrap(), Event::Press)
        .unwrap();
    assert!(id(&r, "note-1").is_none());
}

/// A section's rows are no cards: a swipe of the author's own there takes no second Delete.
#[test]
fn an_authored_swipe_in_a_section_keeps_its_own_buttons() {
    for list in ["listStyle=\"inset-grouped\"", "listStyle=\"plain\""] {
        let r = boot(&format!(
            "list {list} flex=1\n  section\n    header delete=remove(\"1\") testId=\"header\"\n      text \"Queue\"\n    scroll swipeContent=\"word\" swipeTrailing=\"flag\" delete=remove(\"1\") testId=\"own\" overflow-x=\"scroll\" overflow-y=\"hidden\"\n      row id=\"word\"\n        text \"Word\"\n      button \"Flag\" id=\"flag\" press=remove(\"1\") testId=\"flag\""
        ));
        assert!(
            id(&r, "own").is_some() && id(&r, "flag").is_some(),
            "{list}"
        );
        for name in ["own-delete", "header-delete"] {
            assert_eq!(id(&r, name), None, "{list} {name}");
        }
    }
}

/// LLP 1263.004 D13: a card stands where it stood without `delete=`, and Delete waits past its
/// trailing edge, inside its corners.
#[test]
fn a_cards_delete_leaves_the_card_in_its_place() {
    let styles = [
        "",
        "margin=\"4px 12px\"",
        "margin-left=\"40px\" width=200 box-sizing=\"border-box\"",
        "width=\"100%\" max-width=300 align-self=\"center\" box-sizing=\"border-box\"",
        "flex=1",
        "height=120 margin-bottom=8 box-sizing=\"border-box\"",
        "box-sizing=\"border-box\" min-width=390 border-radius=20 border-width=2 border-style=\"solid\"",
        "position=\"relative\" top=6 box-shadow=\"0px 2px 8px black\"",
        "position=\"absolute\" left=20 top=90 width=200 box-sizing=\"border-box\"",
        "flex-direction=\"row\" margin-top=8",
        "height=\"40%\" margin-top=8 box-sizing=\"border-box\"",
        "min-height=\"30%\" margin-top=8 box-sizing=\"border-box\"",
        "max-height=\"5%\" margin-top=8 box-sizing=\"border-box\"",
    ];
    let boxes = [
        "column gap=16 padding=16 height=700",
        "scroll height=700",
        "section display=\"flex\" flex-direction=\"column\" height=700",
        "list listStyle=\"none\" height=700",
    ];
    for inside in boxes {
        for style in styles {
            // The second note is locked, so a chosen class gives the cards different styles.
            for class in ["", "class=Card", "class=(n.locked ? Plain : Card)"] {
                let at = |delete: &str| {
                    let own = if class.is_empty() { style } else { class };
                    let view = format!("{inside} position=\"relative\"\n  text \"Queue\"\n  for n in notes key=n.id\n    column {own}{delete} testId=`note-${{n.id}}` padding=16\n      text \"New\"\n      text n.title testId=`title-${{n.id}}`\n  text \"End\" testId=\"end\"");
                    let mut source = app(&view);
                    let rows = style.replace("\" ", "\"\n  ").replace("0 ", "0\n  ");
                    let rows = if style.is_empty() { "opacity=1" } else { &rows };
                    source += &format!("style Card\n  {rows}\nstyle Plain\n  opacity=1\n");
                    boot_source(&source)
                };
                let (plain, swiped) = (at(""), at(" delete=remove(n.id) disabled=n.locked"));
                let what = format!("{inside} / {style} / class {class}");
                let place = |f: Frame| (f.x, f.y, f.width, f.height);
                let frame = |r: &Runner<NoData>, name: &str| {
                    place(r.kernel().node(id(r, name).unwrap()).unwrap().frame)
                };
                for name in ["note-1", "title-1", "note-2", "title-2", "end"] {
                    assert_eq!(frame(&swiped, name), frame(&plain, name), "{what}: {name}");
                }
                let (x, _, width, _) = frame(&swiped, "note-1");
                let delete = frame(&swiped, "note-1-delete");
                assert_eq!(delete.0, x + width, "{what}: Delete");
                let k = swiped.kernel();
                let card = k.node(id(&swiped, "note-1").unwrap()).unwrap();
                let scroll = k.node(card.parent.unwrap()).unwrap();
                assert_eq!(place(scroll.frame), place(card.frame), "{what}: the scroll");
                assert_eq!(
                    scroll.props.str(PropId::SwipeTrailing),
                    Some("delete exact-swipe-delete")
                );
                let corners = [&scroll, &card].map(|n| n.style.border_radius_top_left.clone());
                assert_eq!(corners[0], corners[1], "{what}");
                // The scroll clips the card, so a shadow has to be its own.
                let shadow = [&scroll, &card].map(|n| n.style.mask.has(StyleId::BoxShadow));
                assert_eq!(shadow, [style.contains("box-shadow"), false], "{what}");
            }
        }
    }
}

/// The swipe leaves the page with a card that is not displayed, stands in the card's order, and
/// takes only the layers of a shadow that fall outside the card.
#[test]
fn a_cards_swipe_hides_orders_and_shades_with_the_card() {
    let boot = |style: &str, delete: &str| {
        boot(&format!("column gap=16\n  for n in notes key=n.id\n    column {style}{delete} testId=`note-${{n.id}}`\n      text n.title\n  text \"End\" testId=\"end\""))
    };
    let delete = " delete=remove(n.id)";
    let y = |r: &Runner<NoData>, name: &str| r.kernel().node(id(r, name).unwrap()).unwrap().frame.y;
    for style in [
        "display=(n.locked ? \"none\" : \"flex\")",
        "display=\"none\"",
        "display=\"block\"",
        "order=(n.locked ? -1 : 0)",
        "position=\"static\"",
    ] {
        let (plain, swiped) = (boot(style, ""), boot(style, delete));
        for name in ["note-1", "note-2", "end"] {
            assert_eq!(y(&swiped, name), y(&plain, name), "{style}: {name}");
        }
    }
    let shadow = |style: &str, row: &str| {
        let r = boot(style, delete);
        let k = r.kernel();
        let card = k.node(id(&r, row).unwrap()).unwrap();
        let scroll = k.node(card.parent.unwrap()).unwrap();
        [&scroll, &card].map(|n| n.style.box_shadow.clone())
    };
    let (outer, inner) = (
        "0px 2px 8px rgba(0, 0, 0, 0.2)",
        "inset 0px 1px 0px rgba(9, 9, 9, 1)",
    );
    let [both, only] = [format!("{outer}, {inner}"), format!("\"{outer}\"")];
    let want = [
        shadow(&format!("box-shadow={only}"), "note-1")[0].clone(),
        shadow(&format!("box-shadow=\"{inner}\""), "note-1")[1].clone(),
    ];
    assert_ne!(want[0], want[1]);
    assert_eq!(shadow(&format!("box-shadow=\"{both}\""), "note-1"), want);
    let chosen = format!("box-shadow=(n.locked ? \"{inner}\" : {only})");
    assert_eq!(shadow(&chosen, "note-1")[0], want[0]);
    assert_eq!(shadow(&chosen, "note-2")[1], want[1]);
    assert_eq!(shadow(&chosen, "note-1")[1], shadow(&chosen, "note-2")[0]);
}

/// The attributes of the element with the literal `testId` `id`.
fn attrs_for<'a>(nodes: &'a [Node], id: &str) -> Option<&'a [Attr]> {
    nodes.iter().find_map(|node| match node {
        Node::Element {
            attrs, children, ..
        } => {
            if attrs
                .iter()
                .any(|a| a.name == "testId" && matches!(&a.value, Expr::Str(v, _) if v == id))
            {
                Some(attrs.as_slice())
            } else {
                attrs_for(children, id)
            }
        }
        _ => node
            .child_lists()
            .flatten()
            .find_map(|n| attrs_for(std::slice::from_ref(n), id)),
    })
}

#[test]
fn an_embedded_rows_lock_belongs_only_to_its_delete_button() {
    for list in ["list", "list listStyle=\"inset-grouped\"\n  section"] {
        let row = "button press=open(\"1\") delete=remove(\"1\") disabled=true testId=\"locked\"\n  text \"Locked\"";
        let indent = if list.contains("section") {
            "    "
        } else {
            "  "
        };
        let row = row
            .lines()
            .map(|line| format!("{indent}{line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let source = app(&format!("{list}\n{row}"));
        let file = contract_syntax::parse(&source).unwrap();
        let expanded = contract_syntax::expand(&file).unwrap();
        let view = contract_lower::expand_row_deletes(&expanded.root.view, &file.styles);
        let content = attrs_for(&view, "locked").unwrap();
        assert!(content.iter().all(|a| a.name != "disabled"));
        let delete = attrs_for(&view, "locked-delete").unwrap();
        assert!(delete
            .iter()
            .any(|a| a.name == "disabled" && matches!(a.value, Expr::Bool(true, _))));
        assert!(delete
            .iter()
            .any(|a| a.name == "destructive" && matches!(a.value, Expr::Bool(true, _))));
        assert!(delete.iter().any(|a| {
            a.name == "aria-label" && matches!(&a.value, Expr::Str(v, _) if v == "Delete")
        }));
    }
}

/// The content of a written swipe is expanded as the grouped row, whether the scroll's background
/// is its class's or its own.
#[test]
fn a_classed_swipes_content_is_expanded_as_the_grouped_row() {
    let content = |scroll: &str| {
        let list = WRITTEN.replacen("scroll ", &format!("scroll {scroll} "), 1);
        let list = list.replacen("testId=`note-${n.id}`", "testId=\"note\"", 1);
        let source = format!(
            "style Surface\n  background-color=\"transparent\"\nstyle Padded\n  padding-left=8\n\n{}",
            app(&list)
        );
        let file = contract_syntax::parse(&source).unwrap();
        let expanded = contract_syntax::expand(&file).unwrap();
        let view = contract_lower::expand_row_deletes(&expanded.root.view, &file.styles);
        let attrs = attrs_for(&view, "note").unwrap();
        attrs.iter().map(|a| a.name.clone()).collect::<Vec<_>>()
    };
    let row = content("background-color=\"transparent\"");
    assert_eq!(content("class=Surface"), row);
    assert_eq!(content("class=Padded"), content("padding-left=8"));
    assert_ne!(content("class=Padded"), row);
}

#[test]
fn a_delete_no_list_row_holds_is_named() {
    let warned = |list: &str| -> Vec<String> {
        let (plan, warnings) = contract::compile_warned(&app(list));
        plan.unwrap_or_else(|e| panic!("{e}"));
        warnings
            .into_iter()
            .filter(|w| w.id == "lower-delete-row")
            .map(|w| w.message)
            .collect()
    };
    assert!(warned(GROUPED).is_empty());
    assert!(warned(
        "list flex=1\n  for n in notes key=n.id\n    row delete=remove(n.id)\n      text n.title"
    )
    .is_empty());
    // A card in a box whose children go down the page.
    let card = "for n in notes key=n.id\n    row delete=remove(n.id)\n      text n.title";
    for (inside, stray) in [
        ("column", 0),
        ("scroll", 0),
        ("section", 0),
        ("list listStyle=\"none\"", 0),
        ("row display=\"flex\" flex-direction=\"column\"", 0),
        ("row", 1),
        ("view display=\"flex\"", 1),
        ("column flex-direction=\"row\"", 1),
        (
            "column flex-direction=(opened == \"\" ? \"column\" : \"row\")",
            1,
        ),
        ("view display=\"grid\"", 1),
        ("scroll overflow-x=\"scroll\" overflow-y=\"hidden\"", 1),
        ("button press=open(\"1\")", 1),
    ] {
        let found = warned(&format!("{inside}\n  {card}"));
        assert_eq!(found.len(), stray, "{inside}: {found:?}");
        assert!(found.iter().all(|w| w.contains("this element is neither")));
    }
    // A section's header is no row.
    assert_eq!(warned("list listStyle=\"inset-grouped\" flex=1\n  section\n    header delete=remove(\"1\")\n      text \"Notes\"\n    row\n      text \"One\"").len(), 1);
    // A list used as a grouped row takes that row's layout before its own admission.
    let grouped = |attrs: &str| {
        format!("list listStyle=\"inset-grouped\"\n  section\n    list {attrs}\n      row delete=remove(\"1\") testId=\"inner\"\n        text \"Inner\"")
    };
    assert_eq!(warned(&grouped("")).len(), 1);
    assert!(warned(&grouped("display=\"block\"")).is_empty());
}

#[test]
fn enum_arguments_keep_delete_admission_and_warnings_in_agreement() {
    let source = include_str!("../../../../semantics/corpus/views/delete-row-components.contract");
    let (plan, warnings) = contract::compile_warned(source);
    plan.unwrap_or_else(|e| panic!("{e}"));
    let warned: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-delete-row")
        .map(|w| source.lines().nth(w.span.line as usize - 1).unwrap())
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("testId=\"enum-scroll\""), "{warned:?}");
}

/// The element lint, which runs beside an earlier refusal, takes `delete=`
/// as lowering does: the one error is the type error.
#[test]
fn a_delete_beside_another_error_is_not_refused() {
    let src = app(
        "list flex=1\n  for n in notes key=n.id\n    row delete=remove(n.id)\n      text n.titel",
    );
    let Err(errors) =
        contract::compile_path_source_all(std::path::Path::new("app.contract"), &src, false)
    else {
        panic!("the misspelt field refuses this app")
    };
    let ids: Vec<&str> = errors.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["type-unknown-field"], "{errors:?}");
}

/// LLP 1116.021 D5: a destructive button inside the row a `for` repeats,
/// with no `delete=` on the row, is advice to write one; a detail screen's
/// section, a row that says `delete=`, and a dialog or menu in the row are
/// quiet.
#[test]
fn a_destructive_button_in_a_repeated_row_asks_for_delete() {
    let warned = |list: &str| -> Vec<u32> {
        let (plan, warnings) = contract::compile_warned(&app(list));
        plan.unwrap_or_else(|e| panic!("{e}"));
        warnings
            .into_iter()
            .filter(|w| w.id == "lower-row-delete-button")
            .map(|w| w.span.line)
            .collect()
    };
    let row =
        |section: &str| format!("list listStyle=\"inset-grouped\" flex=1\n  section\n{section}");
    // The grouped row and a cell list's row.
    assert_eq!(
        warned(&row("    for n in notes key=n.id\n      row\n        text n.title\n        if !n.locked\n          button press=remove(n.id) destructive=true\n            text \"Delete\"")),
        [22]
    );
    assert_eq!(
        warned("list flex=1\n  for n in notes key=n.id\n    row\n      text n.title\n      button press=remove(n.id) destructive=true aria-label=\"Delete\"\n        image \"symbol:delete\""),
        [20]
    );
    // A row that says `delete=`, and a section that repeats no row.
    assert!(warned(&row("    for n in notes key=n.id\n      row delete=remove(n.id)\n        text n.title\n        button press=remove(n.id) destructive=true\n          text \"Delete\"")).is_empty());
    assert!(warned(&row("    row\n      text \"Groceries\"\n    button press=remove(\"1\") destructive=true\n      text \"Delete Note\"")).is_empty());
    assert!(warned("for n in notes key=n.id\n  list listStyle=\"inset-grouped\" flex=1\n    section\n      button press=remove(n.id) destructive=true\n        text \"Delete Note\"").is_empty());
    // A row's dialog and menu hold their own actions.
    assert!(warned(&row("    for n in notes key=n.id\n      row\n        text n.title\n        dialog id=`ask-${n.id}` role=\"alertdialog\" aria-label=\"Delete?\"\n          button press=remove(n.id) destructive=true\n            text \"Delete\"\n        column popover=\"auto\" id=`menu-${n.id}` role=\"menu\"\n          button press=remove(n.id) destructive=true role=\"menuitem\"\n            text \"Delete\"")).is_empty());
}

/// The advice moves a button's press to the row's swipe. A button that also opens a
/// confirmation would lose it, and a row that has a swipe already keeps its own.
#[test]
fn a_destructive_button_that_opens_a_confirmation_is_no_swipe() {
    let list = |button: &str, row: &str| {
        app(&format!(
            "list listStyle=\"plain\" flex=1\n  section\n    for n in notes key=n.id\n      row{row}\n        text n.title\n        button press=remove(n.id) destructive=true {button}\n          text \"Delete\"\ndialog id=\"ask\" popover=\"auto\" role=\"alertdialog\" aria-label=\"Delete?\"\n  text \"Delete it?\"\n  button \"Delete\" commandfor=\"ask\" command=\"close\" press=remove(\"1\")"
        ))
    };
    let hinted = |source: &str, host: Option<&str>| -> Vec<String> {
        let path = std::path::Path::new("app.contract");
        let report =
            contract::CompileSession::new().check_path_source_for_target(path, source, host);
        assert!(report.ok, "{:?}", report.diagnostics);
        let found = report.diagnostics.into_iter();
        found
            .filter(|d| d.error.id == "lower-row-delete-button")
            .map(|d| d.error.message)
            .collect()
    };
    for button in [
        "commandfor=\"ask\" command=\"show-modal\"",
        "commandfor=\"ask\" command=\"toggle-popover\"",
        "popovertarget=\"ask\"",
    ] {
        for host in [None, Some("ios"), Some("macos")] {
            assert!(
                hinted(&list(button, ""), host).is_empty(),
                "{button} {host:?}"
            );
        }
    }
    for edge in ["swipeLeading", "swipeTrailing"] {
        let row = format!(" id=`row-${{n.id}}` swipeContent=`row-${{n.id}}` {edge}=\"pin\"");
        assert!(hinted(&list("", &row), Some("ios")).is_empty(), "{edge}");
    }
    // A host that refuses `delete=` gets no advice to write it, and one that draws the swipe
    // hears about itself alone.
    let plain = list("", "");
    for host in ["web", "linux", "windows"] {
        assert!(hinted(&plain, Some(host)).is_empty(), "{host}");
    }
    for (host, offer) in [
        (None, "iOS, macOS and Android offer it"),
        (Some("ios"), "iOS offers it"),
        (Some("macos"), "macOS offers it"),
        (Some("android"), "Android offers it"),
    ] {
        let found = hinted(&plain, host);
        assert!(
            found.len() == 1 && found[0].contains(&format!("on the row and {offer} as a swipe")),
            "{host:?} {found:?}"
        );
    }
}

/// An app that compares the platform is compiled for no platform and again for its target. The
/// advice belongs to the target, also beside an error.
#[test]
fn the_swipe_advice_follows_the_checked_platform_through_both_compiles() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let manifest = r#"{"app":{"id":"org.example.swipe","name":"Swipe"}}"#;
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    let button = "row\n          text n.title\n          button press=remove(n.id) destructive=true\n            text \"Delete\"";
    let compared = app(&format!(
        "list flex=1\n  for n in notes key=n.id\n    if host.platform == \"ios\"\n      row delete=remove(n.id)\n        text n.title\n    else\n      {}",
        button.replace("\n  ", "\n")
    ))
    .replacen("component App\n", "type Host = { platform: string }\ncomponent App\n  resource host = exactPage() as shape Host\n", 1);
    std::fs::write(&path, &compared).unwrap();
    let checked = |host: &'static str| -> Vec<String> {
        let mut session = contract::CompileSession::new();
        let mut report = session.check_path_source_for_target(&path, &compared, Some(host));
        assert!(report.ok, "{host}: {:?}", report.diagnostics);
        let admitted = session.check_target(&path, Some(host), &mut Default::default());
        assert!(admitted.is_ok(), "{host}");
        session.add_target_warnings(&path, &mut report);
        let found = report.diagnostics.into_iter();
        found
            .filter(|d| d.error.id == "lower-row-delete-button")
            .map(|d| d.error.message)
            .collect()
    };
    assert!(checked("ios").is_empty(), "its row says `delete=`");
    assert!(checked("web").is_empty(), "the web refuses `delete=`");
    let found = checked("macos");
    assert!(
        found.len() == 1 && found[0].contains("macOS offers it"),
        "{found:?}"
    );

    let broken = app(&format!(
        "column\n  button \"No\" press=(notes.length > 1 ? remove(\"1\") : remove(\"2\"))\n  list flex=1\n    for n in notes key=n.id\n      {button}"
    ));
    for (host, count) in [("web", 0), ("ios", 1)] {
        let report = contract::CompileSession::new().check_path_source_for_target(
            std::path::Path::new("app.contract"),
            &broken,
            Some(host),
        );
        assert!(!report.ok);
        let found = report.diagnostics.iter();
        let found = found.filter(|d| d.error.id == "lower-row-delete-button");
        assert_eq!(found.count(), count, "{host} {:?}", report.diagnostics);
    }
}

/// A `list` holding a `section` with no `appearance` is neither form, grouped
/// or cells, and draws its rows as written: Duo Notes' list. Each form, an
/// opt-out, a class that says `appearance`, a windowed list of section rows
/// (LLP 1083 D5) and a list that is no cell list for another reason
/// (sideways) are quiet; a component used twice is named once.
#[test]
fn a_sectioned_list_with_no_appearance_is_named() {
    let warned = |list: &str| -> Vec<(u32, String)> {
        let (plan, warnings) = contract::compile_warned(&app(list));
        plan.unwrap_or_else(|e| panic!("{e}"));
        warnings
            .into_iter()
            .filter(|w| w.id == "lower-list-section")
            .map(|w| (w.span.line, w.message))
            .collect()
    };
    let section = "  section\n    for n in notes key=n.id\n      row\n        text n.title";
    let found = warned(&format!("list flex=1\n{section}"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 16);
    assert!(
        found[0].1.contains("write `listStyle=\"inset-grouped\"`")
            && found[0].1.contains("drop the `section`")
            && found[0].1.contains("say `listStyle=\"none\"`")
            && found[0]
                .1
                .contains("put each of its children in a `section`"),
        "{}",
        found[0].1
    );
    // Through a choice, as `cells::rows` reads sections.
    let chosen = "list flex=1\n  if notes.length > 0\n    section\n      for n in notes key=n.id\n        row\n          text n.title";
    assert_eq!(warned(chosen).len(), 1);
    for list in [
        "list listStyle=\"inset-grouped\" flex=1",
        "list listStyle=\"plain\" flex=1",
        "list listStyle=\"none\" flex=1",
    ] {
        assert!(warned(&format!("{list}\n{section}")).is_empty(), "{list}");
    }
    // A class is read as lowering reads it: one that says `appearance` is that form,
    // and a `delete=` in its section is a row's; one of layout alone says nothing.
    // `class` is the list's class and `own` its other attributes, over `style Look`
    // and a `style Plain` of padding alone.
    let listed = |class: &str, own: &str, style: &str| {
        let src = format!(
            "{}\nstyle Look\n  {style}\nstyle Plain\n  padding=4\n",
            app(&format!("list class={class} {own} flex=1\n  section\n    for n in notes key=n.id\n      row delete=remove(n.id)\n        text n.title"))
        );
        let (plan, warnings) = contract::compile_warned(&src);
        plan.unwrap_or_else(|e| panic!("{e}"));
        warnings
            .into_iter()
            .map(|w| w.id)
            .filter(|id| id.contains("list") || id.contains("delete"))
            .collect::<Vec<_>>()
    };
    let classed = |style: &str| listed("Look", "", style);
    // A shared style may choose the list's projection: a grouped list by class alone.
    assert_eq!(classed("listStyle=\"inset-grouped\""), Vec::<String>::new());
    assert_eq!(
        listed("Look", "listStyle=\"inset-grouped\"", "padding=8"),
        Vec::<String>::new()
    );
    // Rows of the author's own drawing are cards, whose `delete=` swipes too.
    assert_eq!(classed("listStyle=\"none\""), Vec::<String>::new());
    assert_eq!(classed("padding=8"), ["lower-list-section"]);
    // A class chosen between two styles is read as lowering reads it (`class::rows`):
    // a row both set alike is that row, and one they set differently is a choice,
    // which says no layout the cell rule can read.
    let chosen = "(opened == \"\" ? Look : Plain)";
    assert_eq!(listed(chosen, "", "padding=8"), ["lower-list-section"]);
    for own in ["listStyle=\"none\"", ""] {
        let style = "display=\"flex\"\n  flex-direction=\"row\"";
        assert_eq!(listed(chosen, own, style), Vec::<String>::new(), "{own}");
    }
    // Two styles that agree on a cell list's layout and differ on the rest: its rows
    // are cells and their `delete=` swipes; two that differ on `display` make no cell
    // list, so no section is named and a row's `delete=` is.
    let pair = |a: &str, b: &str, rows: &str| {
        let src = format!(
            "{}\nstyle A\n  {a}\nstyle B\n  {b}\n",
            app(&format!(
                "list class=(opened == \"\" ? A : B) flex=1\n{rows}"
            ))
        );
        let (plan, warnings) = contract::compile_warned(&src);
        plan.unwrap_or_else(|e| panic!("{e}"));
        warnings
            .into_iter()
            .map(|w| w.id)
            .filter(|id| id.contains("list") || id.contains("delete"))
            .collect::<Vec<_>>()
    };
    let cell_rows = "  for n in notes key=n.id\n    row delete=remove(n.id)\n      text n.title";
    assert_eq!(
        pair(
            "overflow-x=\"auto\"\n  overflow-y=\"hidden\"",
            "overflow-x=\"scroll\"\n  overflow-y=\"hidden\"",
            cell_rows
        ),
        Vec::<String>::new()
    );
    let section_rows = "  section\n    for n in notes key=n.id\n      row delete=remove(n.id)\n        text n.title";
    assert_eq!(
        pair(
            "display=\"block\"\n  flex-direction=\"column\"",
            "display=\"flex\"\n  flex-direction=\"column\"",
            section_rows
        ),
        Vec::<String>::new()
    );
    assert!(
        warned("list flex=1\n  for n in notes key=n.id\n    row\n      text n.title").is_empty()
    );
    let windowed = "list virtualized=true flex=1\n  for n in notes key=n.id\n    section\n      header position=\"sticky\" top=0\n        text n.title\n      row\n        text n.title";
    assert!(
        warned(windowed).is_empty(),
        "section rows of a windowed list"
    );
    let sideways = "list display=\"flex\" flex-direction=\"row\" overflow-x=\"scroll\" overflow-y=\"hidden\" height=120\n  for n in notes key=n.id\n    section width=200\n      text n.title";
    assert!(warned(sideways).is_empty(), "a carousel is no cell list");
    // A component used twice is inlined twice, and named once for its source.
    let twice = "type Note = {\n  id: string,\n  title: string,\n}\n\ncomponent App:\n  state notes = [Note(id=\"1\", title=\"Groceries\")]\n  view:\n    column:\n      Notes(notes=notes)\n      Notes(notes=notes)\n\ncomponent Notes:\n  props:\n    notes: Note[]\n  view:\n    list flex=1:\n      section:\n        for n in notes key=n.id:\n          row:\n            text n.title\n";
    let (plan, warnings) = contract::compile_warned(twice);
    plan.unwrap_or_else(|e| panic!("{e}"));
    let lines: Vec<u32> = warnings
        .iter()
        .filter(|w| w.id == "lower-list-section")
        .map(|w| w.span.line)
        .collect();
    assert_eq!(lines, [17]);
}

#[test]
fn swipe_groups_put_the_first_action_at_each_outer_edge() {
    let row = r#"list listStyle="inset-grouped" flex=1
  section
    scroll swipeContent="word" swipeLeading=SwipeActions(ids=["pin"], allowsFullSwipe=true) swipeTrailing=SwipeActions(ids=["reset", "delete"], allowsFullSwipe=false) direction="ltr" overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory"
      row id="word" testId="word" width="100%" flex-shrink=0 scroll-snap-align="start"
        text "Word"
      button id="delete" testId="delete" press=remove("1") width=72 flex-shrink=0
        text "Delete" text-align="center"
      button id="reset" testId="reset" press=open("2") width=80 flex-shrink=0
        text "Reset" text-align="center"
      button id="pin" testId="pin" press=open("1") width=64 flex-shrink=0
        text "Pin" text-align="center""#;
    for dir in ["ltr", "rtl"] {
        let r = boot(&row.replace("ltr", dir));
        let frame = |t: &str| r.kernel().node(id(&r, t).unwrap()).unwrap().frame;
        let order = if dir == "ltr" {
            ["pin", "word", "delete", "reset"]
        } else {
            ["reset", "delete", "word", "pin"]
        };
        for pair in order.windows(2) {
            let left = frame(pair[0]);
            assert!(
                left.x + left.width == frame(pair[1]).x,
                "{dir} {pair:?} {left:?} {:?}",
                frame(pair[1])
            );
        }
    }
    for bad in [
        "ids=[]",
        "ids=[1]",
        "ids=[\"reset\"]",
        "ids=[\"missing\"]",
        "allowsFullSwipe=true",
    ] {
        let source = app(&row.replace("ids=[\"pin\"]", bad));
        let error = contract::compile(&source).unwrap_err().to_string();
        assert!(error.contains("SwipeActions"), "{error}");
    }
}

/// An authored group closes its row on each press. Other swipes wait for the write.
#[test]
fn only_a_swipe_without_groups_requests_its_closed_offset() {
    for (trailing, requests) in [
        ("\"archive\"", true),
        (
            "SwipeActions(ids=[\"archive\"], allowsFullSwipe=true)",
            false,
        ),
    ] {
        let source = format!(
            r#"component App:
  state cards = ["A", "B"]
  state saved = ""
  action archive(e: ListActionEvent):
    saved = e.keys.join(",")
  view:
    list listStyle="inset-grouped" height=300:
      section:
        for card in cards key=card:
          scroll swipeContent="row" swipeTrailing={trailing} display="flex" flex-direction="row" overflow-x="scroll" overflow-y="hidden" scroll-snap-type="x mandatory":
            row id="row" width="100%" flex-shrink=0 scroll-snap-align="start":
              text card
            button "Archive" id="archive" press=archive flex-shrink=0 scroll-snap-align="start"
"#
        );
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e}"));
        let found = plan
            .bindings
            .iter()
            .any(|b| b.kind == exact_plan::BindingKind::Prop && b.id == PropId::ScrollLeft as u16);
        assert_eq!(found, requests, "{trailing}");
    }
}

/// LLP 1263.004 D14: the scroll of the swipe hears it open and close, not the row inside it.
#[test]
fn a_rows_toggle_belongs_to_its_swipe() {
    use exact_plan::{BindingKind, EventKind};
    let source = |view: &str| {
        format!(
            "component App:\n  state shown = false\n  action go:\n    shown = false\n  action changed(e: ToggleEvent):\n    shown = e.newState == \"open\"\n  view:\n    {view}\n"
        )
    };
    // Whether each element that hears `toggle` is the scroll of a swipe.
    let hears = |view: &str| -> Vec<bool> {
        let plan = contract::compile(&source(view)).unwrap_or_else(|e| panic!("{e}\n{view}"));
        let nodes = plan.nodes.iter().filter(|n| {
            let mut handlers = n.handlers.iter().map(|h| plan.handler(h).event);
            handlers.any(|e| e == EventKind::Toggle)
        });
        let swipe = |n: exact_plan::NodesRow| {
            let mut bindings = n.bindings.iter().map(|b| plan.binding(b));
            bindings.any(|b| b.kind == BindingKind::Prop && b.id == PropId::SwipeContent as u16)
        };
        nodes.map(swipe).collect()
    };
    let row = "delete=go toggle=changed:\n          text \"Row\"";
    for view in [
        format!("list listStyle=\"inset-grouped\":\n      section:\n        row {row}"),
        format!("list:\n        row {row}"),
        format!("column:\n        column {row}"),
    ] {
        assert_eq!(hears(&view), [true], "{view}");
    }
    let group = |edge: &str| {
        format!("scroll swipeContent=\"row\" swipeTrailing={edge} overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-snap-type=\"x mandatory\" toggle=changed:\n        row id=\"row\" width=\"100%\" scroll-snap-align=\"start\":\n          text \"Row\"\n        button \"Go\" id=\"go\" press=go")
    };
    let actions = "SwipeActions(ids=[\"go\"], allowsFullSwipe=false)";
    assert_eq!(hears(&group(actions)), [true]);

    // These open and close by themselves, so their swipe hears nothing.
    let details = "column:\n        details delete=go open=shown toggle=changed:\n          summary \"More\"\n          text \"Row\"";
    assert!(hears(details).is_empty());
    let popover = "column:\n        column id=\"menu\" popover=\"auto\" delete=go toggle=changed:\n          text \"Row\"";
    assert_eq!(hears(popover), [false]);

    for (view, says) in [
        ("row toggle=changed:\n      text \"Row\"", "`delete=`"),
        (&group("\"go\""), "SwipeActions(ids="),
    ] {
        let error = contract::compile(&source(view)).unwrap_err().to_string();
        assert!(
            error.contains("lower-handler-tag") && error.contains(says),
            "{error}"
        );
    }
}

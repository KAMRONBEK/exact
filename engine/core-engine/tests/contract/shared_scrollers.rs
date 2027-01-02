//! A component that scrolls its `children` is compiled once for its calls, and each native host
//! draws and checks the page as it does with a copy of the body at every call (`LLP 1243.002` D4).
use super::*;
use exact_core_plan::{native_tables::NativeTables, AdmissionHost, StyleColumn};
use std::collections::BTreeSet;

/// Four calls of `Feed`. The body has the element around the `children` of each.
fn page(body: &str, first: &str) -> String {
    let nest = |text: &str, by: usize| -> String {
        let lines = text.lines().map(|line| format!("{:by$}{line}\n", ""));
        lines.collect()
    };
    format!(
        r#"component App:
  state end = false
  state items = ["x", "y"]
  state log = ""
  action flip:
    end = !end
    items = items.concat([`n${{items.length}}`])
  action pick(id: string):
    log = `${{log}}${{id}} `
  view:
    column width=300 height=600:
      text `${{log}}${{items.length}}` testId="result"
      button "Flip" press=flip testId="flip" appearance="none"
      Feed(end=end):
{}      Feed(end=!end):
        row testId="set" padding=3:
          text "b"
      Feed(end=true):
        text "c" testId="c"
      Feed(end=false):
        text "d"
component Feed(end: bool):
  slot
  view:
{}"#,
        nest(first, 8),
        nest(body, 4)
    )
}

const LIST: &str = "list height=90:\n  view height=1\n  children";
const ROWS: &str = r#"for item in items key=item:
  row testId=`row-${item}`:
    text item
    button "Pick" press=pick(item) testId=item appearance="none""#;
const SWIPES: &str = r#"scroll swipeContent="body" swipeTrailing=SwipeActions(ids=["keep"]) width=200 height=40 testId="swipe":
  row id="body" testId="body" width="100%" flex-shrink=0:
    text "one"
  button "Keep" id="keep" testId="keep" press=pick("keep") appearance="none""#;
const PLACED: &str = r#"column width="50%" position="relative" testId="half":
  view position="absolute" top=2 right=2 width="25%" height=4
  text "one""#;

/// The boxes, texts and text colours of the page from the top, without the numbers of its nodes.
pub(super) fn shown(scene: &Snapshot) -> Vec<String> {
    let mut nodes = scene.tables().roots;
    nodes.reverse();
    let mut shown = Vec::new();
    while let Some(id) = nodes.pop() {
        let item = scene.item(id).unwrap();
        let n = item.node;
        let text = scene.row::<Text>(id).map(|(_, text)| text.to_string());
        let ink = scene
            .row::<exact_scene::TextColour>(id)
            .map(|(c, _)| c.light);
        shown.push(format!(
            "{:?} {text:?} {ink:?}",
            [n.x, n.y, n.width, n.height]
        ));
        nodes.extend(item.children.iter().rev());
    }
    shown
}

/// Compare every scene row except the numbers assigned to nodes and plan declarations.
/// Two copies of a row have distinct sites where two mounts share one.
pub(super) fn rows(scene: &Snapshot) -> Vec<String> {
    let numbers = |line: &str| {
        let line = line.trim_end_matches([',', '(', ' ', ':']);
        line.parse::<u32>().is_ok()
            || line.starts_with("generation: ")
            || line.starts_with("node: ")
            || line.starts_with("site: ")
    };
    let scene = format!("{scene:#?}");
    let lines = scene.lines().map(str::trim).filter(|line| !numbers(line));
    let mut rows: Vec<_> = lines.map(str::to_owned).collect();
    rows.sort_unstable();
    rows
}

/// The rows whose text a host moves in by the inset of its lists.
fn inset(scene: &Snapshot, engine: &mut exact_core_engine::CoreEngine, id: &str) -> f32 {
    let row = find(engine, id).unwrap();
    let text = scene.item(row).unwrap().children[0];
    scene.item(text).unwrap().node.x
}

/// The page with one body for the calls, and with a copy at each.
pub(super) fn both_forms(source: &str) -> [Plan; 2] {
    [
        contract::ComponentTier::Frames,
        contract::ComponentTier::Inline,
    ]
    .map(|tier| contract::compile_at_tier(source, tier).unwrap())
}

/// What each host refuses in a page.
pub(super) fn missing(plan: &Plan) -> Vec<BTreeSet<String>> {
    let hosts = [
        (StyleColumn::Ios, AdmissionHost::UIKit),
        (StyleColumn::Web, AdmissionHost::AppKit),
        (StyleColumn::Web, AdmissionHost::AndroidCanvas),
        (StyleColumn::Web, AdmissionHost::AndroidHybrid),
        (StyleColumn::Web, AdmissionHost::Gtk),
        (StyleColumn::Web, AdmissionHost::Portable),
    ];
    let refused = hosts.map(|(column, host)| {
        let links = exact_core_link::dynamic_images(column);
        let admission = links.admit_on(host, plan, |_, _| {}).unwrap();
        admission.missing.into_keys().map(|key| key.to_string())
    });
    refused.map(Iterator::collect).into()
}

#[test]
fn a_shared_scroller_draws_its_children_as_a_copied_one_does() {
    let both = |list: &str| {
        format!(
            "if end:\n  {}\nelse:\n  {}",
            LIST.replace('\n', "\n  "),
            list.replace('\n', "\n  ")
        )
    };
    let arms = both("list height=70:\n  children\n  view height=1");
    let scroll = "scroll max-height=90:\n  column:\n    children";
    let delete = r#"for item in items key=item:
  row delete=pick(item) testId=`del-${item}`:
    text item"#;
    for (body, first, cells) in [
        (LIST, delete, true),
        ("scroll height=90:\n  children", delete, false),
        (
            "list height=90 listStyle=\"none\":\n  children",
            delete,
            false,
        ),
        (LIST, ROWS, true),
        (LIST, SWIPES, true),
        (LIST, PLACED, true),
        (scroll, ROWS, false),
        (scroll, SWIPES, false),
        (scroll, PLACED, false),
        (
            "list height=90 listStyle=\"none\":\n  children",
            ROWS,
            false,
        ),
        (&arms, ROWS, true),
    ] {
        let source = page(body, first);
        let [shared, copied] = both_forms(&source);
        assert_eq!(shared.component_uses.len(), 4, "{source}");
        assert_eq!(missing(&shared), missing(&copied), "{source}");
        for (column, native) in [
            (StyleColumn::Ios, &NativeTables::UIKIT_TEST),
            (StyleColumn::Web, &NativeTables::DYNAMIC),
        ] {
            let [ours, theirs] = [&shared, &copied].map(|plan| {
                let mut inputs = host(VIEWPORT);
                inputs.column = column;
                let mut links = exact_core_link::development(plan, column, false);
                links.native = Some(native);
                let mut engine =
                    exact_core_engine::CoreEngine::selected(plan, 1, inputs, links).unwrap();
                engine.open("/").unwrap();
                let mut scene = Snapshot::default();
                present(&mut engine, &mut scene);
                let mut seen = vec![rows(&scene), shown(&scene)];
                for id in ["flip", "x", "keep", "n2", "flip"] {
                    let Some(node) = find(&mut engine, id) else {
                        continue;
                    };
                    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::Accepted);
                    present(&mut engine, &mut scene);
                    seen.push(shown(&scene));
                }
                if first == delete {
                    let node = find(&mut engine, "del-y-delete").unwrap();
                    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::Accepted);
                    present(&mut engine, &mut scene);
                    let result = find(&mut engine, "result").unwrap();
                    assert_eq!(scene.row::<Text>(result).unwrap().1, "y 4");
                    seen.push(shown(&scene));
                }
                if first == ROWS {
                    let x = inset(&scene, &mut engine, "row-n2");
                    assert_eq!(x > 0., cells, "{column:?}\n{source}");
                }
                assert_eq!(inset(&scene, &mut engine, "set"), 3.);
                seen
            });
            for (ours, theirs) in ours.iter().zip(&theirs) {
                let differs = ours.iter().zip(theirs).find(|(a, b)| a != b);
                assert_eq!(differs, None, "{column:?}\n{source}");
                assert_eq!(ours.len(), theirs.len());
            }
            assert_eq!(ours.len(), theirs.len());
        }
    }
}

/// The rules for a list read the elements around its rows and around the list, at each call.
#[test]
fn each_host_refuses_what_it_refuses_in_a_copied_call() {
    let bodies = [
        ("list height=90:\n  children", ""),
        (
            "list height=90 listStyle=\"none\":\n  view height=40:\n    children",
            "",
        ),
        (
            "if end:\n  scroll height=90:\n    children\nelse:\n  scroll height=90 display=\"grid\" grid-template-columns=\"1fr 1fr\":\n    children",
            "",
        ),
        (
            "column:\n  Inner():\n    children",
            "component Inner:\n  slot\n  view:\n    list height=80:\n      children\n",
        ),
    ];
    let rows = [
        "row height=\"100%\":\n  text \"a\"",
        "view height=50:\n  view height=\"50%\"",
        "view:\n  view height=\"50%\"",
        "column height=60:\n  column height=\"100%\"",
        "view padding-top=\"10%\"",
        "view position=\"absolute\" top=2 height=\"10%\"",
        "for item in items key=item:\n  view min-width=20 height=4",
        "for item in items key=item:\n  text item",
    ];
    let mut refused = BTreeSet::new();
    for (body, inner) in bodies {
        for first in rows {
            let column = page(body, first) + inner;
            let call = "      Feed(end=true):\n        text \"c\" testId=\"c\"\n";
            assert!(column.contains(call));
            for child in ["view width=20 height=4", "text \"c\""] {
                let row = format!("      row:\n        Feed(end=true):\n          {child}\n");
                for source in [column.clone(), column.replace(call, &row)] {
                    let [shared, copied] = both_forms(&source);
                    assert!(shared.component_uses.len() >= 4, "{source}");
                    let ours = missing(&shared);
                    assert_eq!(ours, missing(&copied), "{source}");
                    refused.extend(ours.into_iter().flatten());
                }
            }
        }
    }
    let rules = [
        "eager-cross-size",
        "row-percentage-height",
        "row-percentage-inset",
    ];
    assert_eq!(refused, rules.map(|rule| format!("list.{rule}")).into());
}

/// A list with no width of its own in a row needs rows with a width, at each call by itself.
#[test]
fn a_shared_list_has_the_width_that_each_call_gives_it() {
    let list = |rows: &str| format!("component Feed:\n  slot\n  view:\n    list {rows}\n");
    let feed = list("height=90:\n      children");
    let sized = feed
        .replace("Feed:", "Feed(w: number):")
        .replace("90:", "90 width=w:");
    let outer = "component Outer:\n  slot\n  view:\n    row:\n      Feed():\n        children\n";
    let root = "component Outer:\n  slot\n  view:\n    Feed():\n      children\n";
    let sizes = "component Outer(w: number):\n  slot\n  view:\n    row:\n      Feed(w=w):\n        children\n";
    let boxed = list("height=90:\n      view height=40 width=30:\n        children");
    let flex = list("height=90 flex-grow=1 flex-basis=0 min-width=0:\n      children");
    let two = |first: &str, second: &str| format!("    column:\n{first}{second}");
    let row = |call: &str, child: &str| format!("      row:\n        {call}:\n          {child}\n");
    let column = |call: &str| format!("      column:\n        {call}:\n          text \"b\"\n");
    let outers = |child: &str| {
        let call = format!("      Outer():\n        {child}\n");
        two(&call, &call) + "      Feed():\n        text \"c\"\n"
    };
    let panes = "    row width=300 height=600:\n      Feed():\n        text \"a\"\n      Feed():\n        text \"b\"\n";
    let wide = "view width=9 height=4";
    let each = "for item in items key=item:\n            text item";
    for (name, view, components, narrow) in [
        (
            "a call without children",
            two("      row:\n        Feed()\n", &column("Feed()")),
            feed.clone(),
            false,
        ),
        (
            "narrow rows through another component",
            outers("text \"a\""),
            feed.clone() + outer,
            true,
        ),
        (
            "wide rows through another component",
            outers(wide),
            feed.clone() + outer,
            false,
        ),
        (
            "rows in a box with a width",
            two(&row("Feed()", each), &column("Feed()")),
            boxed,
            false,
        ),
        (
            "a component around the list in a row and in a column",
            two(&row("Outer()", wide), &column("Outer()")),
            feed.clone() + root,
            false,
        ),
        (
            "narrow rows in the row only",
            two(&row("Outer()", "text \"a\""), &row("Outer()", wide)),
            feed.clone() + root,
            true,
        ),
        (
            "narrow rows in an arm of the page",
            two(
                "      if items.length > 0:\n        row:\n          Feed():\n            text \"a\"\n",
                &row("Feed()", wide),
            ),
            feed.clone(),
            true,
        ),
        (
            "a width through another component",
            two(&row("Outer(w=100)", "text \"a\""), &row("Outer(w=0)", wide)),
            sized.clone() + sizes,
            false,
        ),
        (
            "no width through another component",
            two(&row("Outer(w=100)", wide), &row("Outer(w=0)", "text \"a\"")),
            sized.clone() + sizes,
            true,
        ),
        (
            "two components that share a row",
            panes.replace("Feed", "Outer"),
            flex.clone() + root,
            false,
        ),
        ("two panes that share a row", panes.into(), flex, false),
        (
            "a width from each call",
            two(&row("Feed(w=100)", "text \"a\""), &column("Feed(w=60)")),
            sized.clone(),
            false,
        ),
        (
            "no width from one call",
            two(&row("Feed(w=100)", "text \"a\""), &column("Feed(w=0)")),
            sized,
            true,
        ),
    ] {
        let source =
            format!("component App:\n  state items = [\"x\"]\n  view:\n{view}{components}");
        let [shared, copied] = both_forms(&source);
        assert!(shared.component_uses.len() >= 2, "{name}");
        assert!(copied.component_uses.is_empty(), "{name}");
        let refused = missing(&shared);
        assert_eq!(refused, missing(&copied), "{name}");
        for host in refused {
            assert_eq!(host.contains("list.eager-cross-size"), narrow, "{name}");
        }
    }
}

/// A host checks an element with a `position` by the boxes around the first place of the
/// `children`, so a call that has one shares only where every place is alike.
#[test]
fn a_child_with_a_position_is_checked_at_each_place() {
    let ends = |look: &str, other: &str| {
        format!("if end:\n  list{look}:\n    children\nelse:\n  {other}:\n    children")
    };
    let outer = "component Outer(end: bool):\n  slot\n  view:\n    column:\n      text \"o\"\n      Feed(end=end):\n        children\n";
    let absolute = "view position=\"absolute\" top=2 width=4 height=4";
    let offset = "view position=\"relative\" top=off height=4";
    let viewport = Some("layout.positioned-viewport-geometry");
    let percent = Some("layout.positioned-percent-block-offset");
    let column =
        "if end:\n  scroll height=90:\n    children\nelse:\n  column:\n    column:\n      children"
            .to_owned();
    for (body, child, shared, refused) in [
        (column.clone(), absolute, false, viewport),
        (column.clone(), "view class=Over height=4", false, viewport),
        (column, "view height=4", true, None),
        (ends(" height=90", "list"), offset, false, percent),
        (ends("", "list"), offset, true, percent),
        (ends("", "list"), absolute, true, None),
    ] {
        let source = page(&body, "text \"a\"")
            .replace("text \"d\"", child)
            .replace("state end", "state off = \"10%\"\n  state end")
            + "style Over:\n  position=\"absolute\"\n";
        for source in [
            source.clone(),
            source.replace("      Feed(end", "      Outer(end") + outer,
        ] {
            let [ours, theirs] = both_forms(&source);
            let feeds = ours.component_uses.iter();
            let feeds = feeds.filter(|call| ours.component_name(call.def) == "Feed");
            assert_eq!(feeds.count() > 0, shared, "{source}");
            let missing_here = missing(&ours);
            assert_eq!(missing_here, missing(&theirs), "{source}");
            let expected: BTreeSet<_> = refused.map(str::to_owned).into_iter().collect();
            assert!(
                missing_here.iter().all(|host| *host == expected),
                "{source}\n{missing_here:?}"
            );
        }
    }
}

#[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
fn check_focus(
    engine: &mut exact_core_engine::CoreEngine,
    scene: &mut Snapshot,
    node: u32,
    id: &str,
) {
    use exact_scene::{NativeEvent, Target};
    let page = find(engine, "page").unwrap();
    let generation = scene.item(page).unwrap().node.generation;
    let event = Event::Native {
        target: Target::new(scene.header.revision, page, generation),
        kind: NativeEvent::Key,
        request: 0,
        value: format!("\n@{node}\na\nKeyA\nfalse\nfalse"),
    };
    assert_eq!(engine.post(event), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(engine, scene);
    let focus = find(engine, "focus").unwrap();
    assert_eq!(scene.row::<Text>(focus).unwrap().1, id);
}

/// Scroll two calls of one body, press and focus in them, and compare each step with copies.
fn scrolls_apart(source: &str) {
    let [shared, copied] = both_forms(source);
    assert_eq!(missing(&shared), missing(&copied));
    let [ours, theirs] = [&shared, &copied].map(|plan| {
        let mut engine = exact_core_engine::CoreEngine::new(plan, 1, host(VIEWPORT)).unwrap();
        #[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
        engine.install_key_receiver();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let mut seen = vec![shown(&scene)];
        for (id, offset) in [("a", 900.), ("b", 1500.), ("a-30", 0.), ("b-50", 0.)] {
            let node = find(&mut engine, id).unwrap_or_else(|| panic!("missing {id}"));
            let event = if offset == 0. {
                Event::Press { node }
            } else {
                Event::Scroll {
                    node,
                    motion: exact_engine_api::ScrollMotion::Offset(offset),
                    position: None,
                }
            };
            assert_eq!(engine.post(event), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            present(&mut engine, &mut scene);
            #[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
            if offset == 0. {
                check_focus(&mut engine, &mut scene, node, id);
            }
            seen.push(shown(&scene));
        }
        seen
    });
    assert_eq!(ours, theirs);
    assert_eq!(shared.component_uses.len(), 2);
}

#[test]
fn shared_virtual_lists_scroll_independently() {
    let source = r#"component App:
  state focus = ""
  action hear(key: string, event: KeyboardEvent):
    focus = event.target
  view:
    column width=300 height=400 testId="page" keydown=hear:
      text focus testId="focus"
      Feed(id="a")
      Feed(id="b")
component Feed(id: string):
  state selected = -1
  action pick(item: number):
    selected = item
  view:
    list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30:
      for item in range(100) key=item:
        button id=`${id}-${item}` press=pick(item) height=30 appearance="none" testId=`${id}-${item}`:
          text `${item} ${selected}`
"#;
    scrolls_apart(source);
}

/// Each call gives the list rows of its own, with their own keys, height and state around them.
#[test]
fn shared_virtual_lists_draw_the_rows_of_each_call() {
    let source = r#"component App:
  state focus = ""
  state picked = ""
  state items = range(60)
  action hear(key: string, event: KeyboardEvent):
    focus = event.target
  action pick(id: string):
    picked = `${picked}${id} `
    items = items.filter((item) => item != 2)
  view:
    column width=300 height=400 testId="page" keydown=hear:
      text focus testId="focus"
      text picked
      Feed(id="a", title="Inbox"):
        for item in range(100) key=`mail-${item}`:
          button id=`a-${item}` press=pick(`a-${item}`) height=30 appearance="none" testId=`a-${item}`:
            text `${item} of ${items.length}`
      Feed(id="b", title="Sent"):
        for item, at in items key=item:
          row height=30 testId=`row-${item}`:
            Label(text=`${at}: ${item}`)
            button id=`b-${item}` press=pick(`b-${item}`) height=24 appearance="none" testId=`b-${item}`:
              text picked
component Label(text: string):
  view:
    text text
component Feed(id: string, title: string):
  slot
  state opened = 0
  action open:
    opened = opened + 1
  view:
    column:
      button press=open appearance="none" testId=`${id}-title`:
        text `${title} ${opened}`
      list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30:
        children
"#;
    scrolls_apart(source);
    for body in [
        "view height=17\n        children",
        "children\n        view height=23",
        "view height=17\n        children\n        view height=23",
    ] {
        scrolls_apart(&source.replace("        children", &format!("        {body}")));
    }
    let filling = source.replace(
        "    column:\n      button press=open",
        "    column height=120:\n      button press=open",
    );
    let filling = filling.replace("testId=id height=90", "testId=id flex=1 min-height=0");
    assert_ne!(filling, source);
    scrolls_apart(&filling);
}

#[test]
fn shared_slot_rows_change_with_the_enclosing_region() {
    let source = r#"component App:
  state open = true
  action flip:
    open = !open
  view:
    column width=340 height=900:
      if true:
        column:
          button (open ? "On" : "Off") press=flip testId="flip"
          Feed(title="A"):
            for d in range(3) key=d:
              text `A ${d}`
          Feed(title="B"):
            for d in range(3) key=d:
              text (open ? "Yes" : "No")
component Feed(title: string):
  slot
  view:
    column:
      list height=144 listStyle="none" virtualized=true estimated-item-height=60:
        children
"#;
    let open = |source: &str| {
        let plan = contract::compile(source).unwrap();
        assert_eq!(plan.component_uses.len(), 2);
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        (engine, scene)
    };
    let (mut engine, mut scene) = open(source);
    let node = find(&mut engine, "flip").unwrap();
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine, &mut scene);
    let (_, expected) = open(&source.replace("open = true", "open = false"));
    assert_eq!(scene.tables(), expected.tables());
}

#[test]
fn a_shared_list_keeps_state_in_the_rows_of_its_caller() {
    let source = r#"component App:
  state focus = ""
  action hear(key: string, event: KeyboardEvent):
    focus = event.target
  view:
    column width=300 height=400 testId="page" keydown=hear:
      text focus testId="focus"
      Feed(id="a"):
        for item in range(100) key=item:
          Counter(id=`a-${item}`)
      Feed(id="b"):
        for item in range(100) key=item:
          column height=30:
            CountLabel(id=`b-${item}`)
component Counter(id: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button id=id testId=id height=30 appearance="none" press=tap:
      text `${id} ${taps}`
component CountLabel(id: string):
  state active = false
  action flip:
    active = !active
  view:
    button id=id testId=id height=30 appearance="none" press=flip:
      text (active ? "On" : "Off")
component Feed(id: string):
  slot
  view:
    list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30:
      children
"#;
    scrolls_apart(source);
}

/// A header above each feed and a composer below it change the height that is left for the feed.
#[test]
fn shared_windows_follow_the_height_that_their_parents_give_them() {
    let list = |size: &str| {
        format!(
            r#"list id=id testId=id {size} listStyle="none" virtualized=true estimated-item-height=30:
  for item in range(100) key=item:
    button testId=`${{id}}-${{item}}` press=pick(item) height=30 appearance="none":
      text `${{item}} ${{selected}}`"#
        )
    };
    let fill = "flex=1 min-height=0";
    let either = format!(
        "if h == \"\":\n  {}\nelse:\n  {}",
        list(fill).replace('\n', "\n  "),
        list("height=h").replace('\n', "\n  ")
    );
    for (body, ty, heights) in [
        (list(fill), "string", [r#""""#; 4]),
        (list("height=\"100%\" min-height=0"), "string", [r#""""#; 4]),
        (list("class=fill"), "string", [r#""""#; 4]),
        (
            list("height=h"),
            "string",
            [r#""""#, r#""90px""#, r#""unset""#, r#""50%""#],
        ),
        (list("height=h"), "number", ["90", "150", "90", "60"]),
        (
            list("height=h"),
            "string",
            [r#""90px""#, r#""50%""#, r#""150px""#, r#""90px""#],
        ),
        (
            either,
            "string",
            [r#""""#, r#""90px""#, r#""""#, r#""50%""#],
        ),
    ] {
        let [a, b, c, d] = heights;
        let body = format!("    {}\n", body.replace('\n', "\n    "));
        let source = format!(
            r#"style fill:
  flex=1
  min-height=0
component App:
  state header = 400
  state composer = 0
  action open:
    header = 40
    composer = 60
  action grow:
    composer = 160
  action close:
    header = 400
  action jump:
    scrollIntoView("b", 70, block="start")
  view:
    column width=300 height=600:
      row height=0:
        button "Open" press=open testId="open" appearance="none"
        button "Grow" press=grow testId="grow" appearance="none"
        button "Close" press=close testId="close" appearance="none"
        button "Jump" press=jump testId="jump" appearance="none"
      row height=400:
        column flex=1 height=400:
          view height=header flex-shrink=0
          Feed(id="a", h={a})
          view height=composer flex-shrink=0
        column flex=1 height=400:
          view height=20 flex-shrink=0
          Feed(id="b", h={b})
          view height=composer flex-shrink=0
      column height=100:
        Feed(id="c", h={c})
      column height=100:
        Feed(id="d", h={d})
component Feed(id: string, h: {ty}):
  state selected = -1
  action pick(item: number):
    selected = item
  view:
{body}"#
        );
        let [shared, copied] = both_forms(&source);
        assert_eq!(shared.component_uses.len(), 4, "{source}");
        assert_eq!(missing(&shared), missing(&copied), "{source}");
        let [ours, theirs] = [&shared, &copied].map(|plan| {
            let mut engine = exact_core_engine::CoreEngine::new(plan, 1, host(VIEWPORT)).unwrap();
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            present(&mut engine, &mut scene);
            let mut seen = vec![(shown(&scene), rows(&scene))];
            for (id, offset) in [
                ("open", None),
                ("a", Some(900.)),
                ("b", Some(1500.)),
                ("grow", None),
                ("b-50", None),
                ("close", None),
                ("open", None),
                ("jump", None),
                ("a", Some(300.)),
            ] {
                let node = find(&mut engine, id).unwrap_or_else(|| panic!("missing {id}"));
                let event = match offset {
                    None => Event::Press { node },
                    Some(offset) => Event::Scroll {
                        node,
                        motion: exact_engine_api::ScrollMotion::Offset(offset),
                        position: None,
                    },
                };
                assert_eq!(engine.post(event), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                if let Some(revision) = engine.take_revision().unwrap() {
                    scene.apply(&revision).unwrap();
                    let ack = receipt(revision.header);
                    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
                }
                seen.push((shown(&scene), rows(&scene)));
            }
            seen
        });
        assert_eq!(ours, theirs, "{source}");
        // Each step but the last few changes what the page shows.
        assert!(ours.windows(2).filter(|pair| pair[0] != pair[1]).count() >= 5);
    }
}

#[test]
fn shared_sections_preserve_row_insets_and_separators() {
    let section = "section:\n          text \"One\"";
    let mixed = page("list height=90:\n  children", "text \"A\"")
        .replace("        text \"c\"", &format!("        {section}"))
        .replace("        text \"d\"", &format!("        {section}"));
    for style in ["none", "grouped", "inset-grouped", "plain"] {
        let grouped = format!(
            r#"component App:
  view:
    column:
      Feed(label="One")
      Feed(label="Two")
component Feed(label: string):
  view:
    list listStyle="{style}" height=120:
      section:
        text label
        text "Last"
"#
        );
        let source = if style == "none" { &mixed } else { &grouped };
        let [shared, copied] = both_forms(source);
        assert_eq!(
            shared.component_uses.len(),
            if style == "none" { 4 } else { 2 }
        );
        assert_eq!(missing(&shared), missing(&copied));
        for column in [StyleColumn::Ios, StyleColumn::Web] {
            let [ours, theirs] = [&shared, &copied].map(|plan| {
                let mut inputs = host(VIEWPORT);
                inputs.column = column;
                let mut engine = exact_core_engine::CoreEngine::new(plan, 1, inputs).unwrap();
                engine.open("/").unwrap();
                let mut scene = Snapshot::default();
                present(&mut engine, &mut scene);
                (shown(&scene), rows(&scene))
            });
            assert_eq!(ours, theirs, "{column:?} {style}");
        }
    }
}

#[test]
#[cfg(exact_native)]
fn a_supplied_loop_uses_the_scroll_policy_of_the_mounted_arm() {
    let calls = ["a", "b", "c", "d"].map(|id| {
        let end = if id == "a" { "tail" } else { "!tail" };
        format!("      Feed(id=\"{id}\", end={end}):\n        for i in range(count) key=i:\n          Counter(id=`${{i}}-{id}`)\n")
    }).concat();
    let source = format!(
        r#"component App:
  state tail = false
  state count = 100
  state focus = ""
  action hear(key: string, event: KeyboardEvent):
    focus = event.target
  action flip:
    tail = !tail
  action add:
    count = count + 1
  view:
    column width=300 height=540 testId="page" keydown=hear:
      text focus testId="focus"
      button "Flip" testId="flip" press=flip
      button "Add" testId="add" press=add
{calls}component Counter(id: string):
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    button id=id testId=id height=30 appearance="none" press=tap:
      text `${{id}} ${{taps}}`
component Feed(id: string, end: bool):
  slot
  view:
    if end:
      list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30 scrollFollowEnd=true:
        children
    else:
      list testId=id height=90 listStyle="none" virtualized=true estimated-item-height=30:
        children
"#
    );
    let [shared, copied] = both_forms(&source);
    assert_eq!(shared.component_uses.len(), 4);
    assert_eq!(shared.component_slots.len(), 2);
    assert_eq!(missing(&shared), missing(&copied));
    let [ours, theirs] = [&shared, &copied].map(|plan| {
        let mut engine = exact_core_engine::CoreEngine::new(plan, 1, host(VIEWPORT)).unwrap();
        #[cfg(all(exact_host_appkit, not(exact_core_no_std)))]
        engine.install_key_receiver();
        engine.set_list_placement(true, 0.5);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let mut seen = vec![];
        for (id, top) in [
            ("a", Some(915.)),
            ("b", Some(1515.)),
            ("30-a", None),
            ("flip", None),
            ("a", Some(2910.)),
            ("b", Some(2910.)),
            ("add", None),
            ("flip", None),
            ("a", Some(915.)),
            ("30-a", None),
        ] {
            let node = find(&mut engine, id).unwrap_or_else(|| panic!("missing {id}"));
            let post = |engine: &mut exact_core_engine::CoreEngine, scene: &mut Snapshot, event| {
                assert_eq!(engine.post(event), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                if let Some(revision) = engine.take_revision().unwrap() {
                    scene.apply(&revision).unwrap();
                    assert_eq!(
                        engine.acknowledge(receipt(revision.header)),
                        Verdict::Accepted
                    );
                }
            };
            if let Some(top) = top {
                // A position without a drag reports layout and cannot pin the end.
                for live in [true, false] {
                    engine.set_scroll_interactive(live);
                    let h = scene.header;
                    let target = exact_scene::Target::new(
                        h.revision,
                        node,
                        scene.item(node).unwrap().node.generation,
                    );
                    let (record, value) = exact_engine_api::scroll_observation(
                        h.session,
                        h.generation,
                        target,
                        top,
                        2910.,
                        false,
                    );
                    post(&mut engine, &mut scene, Event::Observed { record, value });
                }
            } else {
                post(&mut engine, &mut scene, Event::Press { node });
            }
            #[cfg(all(exact_host_appkit, not(exact_core_no_std)))]
            if id == "30-a" && seen.len() == 2 {
                check_focus(&mut engine, &mut scene, node, id);
            }
            let placements = ["a", "b"].map(|id| {
                let list = find(&mut engine, id).unwrap();
                scene
                    .row::<exact_scene::ScrollPlacement>(list)
                    .map(|(p, _)| p.kind)
            });
            let visible = shown(&scene);
            if id == "add" {
                assert_eq!(
                    placements,
                    [Some(0), None],
                    "shared uses: {}",
                    plan.component_uses.len()
                );
            }
            if id == "30-a" {
                assert!(visible.iter().any(|line| line.contains("30-a 1")));
            }
            seen.push((visible, placements));
        }
        seen
    });
    assert_eq!(ours, theirs);
}

#[test]
fn differing_window_eligibility_preserves_the_mounted_rows() {
    let calls = ["end", "!end", "end", "!end"].map(|end|
        format!("      Feed(end={end}):\n        for i in range(100) key=i:\n          text `Row ${{i}}` height=30\n")
    ).concat();
    for (option, other) in [
        ("padding-left=8", ""),
        ("scroll-start=\"end\"", ""),
        ("padding-top=7", ""),
        ("scroll-restoration=\"manual\"", ""),
        ("padding=0 padding-left=8", "padding-left=8 padding=0"),
    ] {
        let source = format!(
            r#"component App:
  state end = true
  view:
    column width=300 height=540:
{calls}component Feed(end: bool):
  slot
  view:
    if end:
      list height=90 listStyle="none" virtualized=true estimated-item-height=30 {option}:
        children
    else:
      list height=90 listStyle="none" virtualized=true estimated-item-height=30 {other}:
        children
"#
        );
        let [shared, copied] = both_forms(&source);
        let [ours, theirs] = [&shared, &copied].map(|plan| {
            let links = exact_core_link::development(plan, StyleColumn::Web, false);
            let mut engine =
                exact_core_engine::CoreEngine::selected(plan, 1, host(VIEWPORT), links).unwrap();
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            present(&mut engine, &mut scene);
            shown(&scene)
        });
        assert_eq!(ours.len(), theirs.len(), "{option}");
        assert_eq!(ours, theirs, "{option}");
    }
}

#[test]
fn fixed_views_keep_their_places_across_first_row_edits() {
    for (head, foot) in [(true, false), (false, true), (true, true)] {
        let source = format!(
            r#"component App:
  state items = ["a", "b"]
  state step = 0
  action edit:
    items = step == 0 ? ["c", "a", "b"] : step == 1 ? ["a", "c", "b"] : ["c", "b"]
    step = step + 1
  view:
    list height=180 listStyle="none" virtualized=true estimated-item-height=30 testId="list":
      {}
      for item in items key=item:
        button item height=30 testId=item press=edit appearance="none"
      {}
"#,
            if head {
                r#"view height=17 testId="head""#
            } else {
                ""
            },
            if foot {
                r#"view height=23 testId="foot""#
            } else {
                ""
            }
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.regions.len(), 1);
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (step, keys) in ["ab", "cab", "acb", "cb"].iter().enumerate() {
            if step != 0 {
                let node = find(&mut engine, "b").unwrap();
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            present(&mut engine, &mut scene);
            let port = find(&mut engine, "list").unwrap();
            let mut expected = Vec::new();
            if head {
                expected.push(find(&mut engine, "head").unwrap());
            }
            for key in keys.split("").filter(|k| !k.is_empty()) {
                let row = find(&mut engine, key).unwrap();
                expected.push(scene.parent(row).unwrap());
            }
            if foot {
                expected.push(find(&mut engine, "foot").unwrap());
            }
            assert_eq!(scene.item(port).unwrap().children.as_slice(), expected);
        }
    }
}

#[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
#[test]
fn a_shared_popover_uses_the_pressed_controls_source() {
    use exact_engine_api::{DialogAction, DialogCommands};
    let source = r##"component App:
  view:
    column:
      Wrapper(value="one")
      Wrapper(value="two")
      column id="menu-one" popover="manual" testId="one":
        text "First"
      column id="menu-two" popover="manual" testId="two":
        text "Second"
component Wrapper(value: string):
  view:
    row:
      Item(name=value)
component Item(name: string):
  state count = 0
  derive panel = `menu-${name}`
  action open:
    count = count + 1
    showPopover(panel, source=`source-${name}`)
  action close:
    hidePopover(panel)
  view:
    column gap=8:
      text `${name} ${count}` color="#123456"
      button "Open" id=`source-${name}` testId=`open-${name}` press=open appearance="none"
      button "Close" testId=`close-${name}` press=close appearance="none"
"##;
    let (calls, rest) = source.split_once("      column id=").unwrap();
    let (_, body) = rest.split_once("component Wrapper").unwrap();
    let inside = format!("{calls}component Wrapper{body}      column id=`menu-${{name}}` popover=\"manual\" testId=name:\n        text name\n");
    for source in [source, &inside] {
        let [shared, copied] = both_forms(source);
        assert_eq!(shared.component_defs.len(), 2);
        assert!(copied.component_defs.is_empty());
        let [one, many] = [shared, copied].map(|plan| {
            let host = host(VIEWPORT);
            let links = exact_core_link::dynamic(host.column);
            let mut engine = exact_core_engine::CoreEngine::selected(plan, 1, host, links).unwrap();
            assert!(engine.select_dialog_commands().unwrap());
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            present(&mut engine, &mut scene);
            let mut states = vec![shown(&scene)];
            let mut open = Vec::new();
            for (button, name) in [
                ("open", "two"),
                ("open", "one"),
                ("close", "two"),
                ("close", "one"),
            ] {
                let node = find(&mut engine, &format!("{button}-{name}")).unwrap();
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                let frame = received(&mut engine, &mut scene);
                states.push(shown(&scene));
                let commands = engine.acknowledge_dialogs(frame).unwrap();
                assert_eq!(commands.len(), 1);
                let target = find(&mut engine, name).unwrap();
                assert_eq!(commands[0].target, target);
                if button == "open" {
                    assert_eq!(commands[0].action, DialogAction::Show);
                    assert_eq!(commands[0].popover.unwrap().source.unwrap().0, node);
                    open.push(target);
                } else {
                    assert_eq!(commands[0].action, DialogAction::Hide);
                    open.retain(|&id| id != target);
                }
                engine.set_presented_dialogs(&open);
            }
            states
        });
        assert_eq!(one, many);
    }
}

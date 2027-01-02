//! Calls that supply the sections of a grouped list act as their copies do (`LLP 1243.002` D4).
use super::shared_scrollers::{both_forms, missing, rows, shown};
use super::*;
use exact_core_plan::{native_tables::NativeTables, StyleColumn};

const ROWS: &str = r#"header:
  text `${name} ${day}`
for meal in meals key=meal:
  row testId=`meal-${name}-${day}-${meal}`:
    text meal
button press=pick(`${name} ${day}`) testId=`pick-${name}-${day}`:
  text "Pick"
footer:
  text "Every day""#;
const SWIPED: &str = r#"for meal in meals key=meal:
  row delete=drop(meal) testId=`del-${name}-${day}-${meal}`:
    text meal
    text `${day}`"#;
const MIXED: &str = r#"header:
  if open:
    text `${name} ${day}`
row:
  image "symbol:calendar" width=20 height=20
  text "Day"
  text `${day}`
link "Open" href="/day"
dl:
  dt:
    text "Meal"
  dd:
    text `${meals.length}`
text "Last" color="red""#;
const BARE: &str = "text `${day}`\nRow(name=name)";
/// A component that has the section at its root, with a state for each day.
const DAY: &str = "Day(name=name, day=day, meals=meals, pick=pick)";

fn nest(text: &str, by: usize) -> String {
    let lines = text.lines().map(|line| format!("{:by$}{line}\n", ""));
    lines.collect()
}

/// Two calls of `Feed`, whose list holds the sections that each call supplies.
fn page(list: &str, section: &str, windowed: bool) -> String {
    let call = |name: &str| {
        let section = section.replace("name", &format!("{name:?}"));
        let section = match section.starts_with("Day(") {
            true => section.replacen(&format!("{name:?}="), "name=", 1),
            false => format!("section:\n{}", nest(&section, 2)),
        };
        let section = section.replace(&format!("Row({name:?}="), "Row(name=");
        let days = if windowed { "range(40)" } else { "range(3)" };
        format!(
            "      Feed(title={name:?}):\n        for day in {days} key=day:\n{}",
            nest(&section, 10)
        )
    };
    let window = if windowed {
        "virtualized=true estimated-item-height=120"
    } else {
        ""
    };
    format!(
        r#"component App:
  state meals = ["Breakfast", "Lunch", "Dinner"]
  state open = true
  state log = ""
  action flip:
    open = !open
  action pick(id: string):
    log = `${{log}}${{id}} `
  action drop(meal: string):
    meals = meals.filter((one) => one != meal)
  view:
    column width=300 height=700:
      text log testId="log"
      button "Flip" press=flip testId="flip" appearance="none"
{}{}component Feed(title: string):
  slot
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button press=tap testId=`tap-${{title}}` appearance="none":
        text `${{title}} ${{taps}}`
      list testId=`list-${{title}}` height=250 {list} {window}:
        children
component Row(name: string):
  state on = false
  action turn:
    on = !on
  view:
    button press=turn testId=`turn-${{name}}`:
      text (on ? "On" : "Off")
component Day(name: string, day: number, meals: string[], pick: action(string)):
  state seen = 0
  action look:
    seen = seen + 1
  view:
    section:
      header:
        text `${{name}} ${{day}}`
      for meal in meals key=meal:
        text meal
      button press=look testId=`look-${{name}}-${{day}}`:
        text `Seen ${{seen}}`
      button press=pick(name) testId=`pick-${{name}}-${{day}}`:
        text "Pick"
"#,
        call("one"),
        call("two")
    )
}

/// The calls of `Feed` in a page share its body, and a host shows after each step what it shows for
/// copies. Returns what it shows last.
fn compare(source: &str, calls: usize, steps: &[(&'static str, Option<f64>)]) -> Vec<String> {
    let mut last = Vec::new();
    let [shared, copied] = both_forms(source);
    let feeds = shared.component_uses.iter();
    let feeds = feeds.filter(|call| shared.component_name(call.def) == "Feed");
    assert_eq!(feeds.count(), calls, "{source}");
    assert!(
        shared.encode().len() < copied.encode().len() + 400,
        "{source}"
    );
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
            let mut seen = vec![("open", shown(&scene), rows(&scene))];
            for &(id, offset) in steps {
                let Some(node) = find(&mut engine, id) else {
                    continue;
                };
                let event = match offset {
                    None => Event::Press { node },
                    Some(offset) => Event::Scroll {
                        node,
                        motion: exact_engine_api::ScrollMotion::Offset(offset),
                        position: None,
                    },
                };
                assert_eq!(engine.post(event), Verdict::Queued, "{id}");
                assert_eq!(engine.run(), Verdict::Accepted, "{id}");
                // A step can change only what is out of view.
                if let Some(revision) = engine.take_revision().unwrap() {
                    scene.apply(&revision).unwrap();
                    let ack = receipt(revision.header);
                    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
                }
                seen.push((id, shown(&scene), rows(&scene)));
            }
            seen
        });
        assert_eq!(ours.len(), theirs.len());
        last.clone_from(&ours.last().unwrap().1);
        assert!(ours.len() > steps.len() / 2, "{source}");
        for (ours, theirs) in ours.iter().zip(&theirs) {
            let differs = |a: &[String], b: &[String]| {
                let found = a.iter().zip(b).find(|(a, b)| a != b);
                found.map(|(a, b)| (a.clone(), b.clone()))
            };
            let step = ours.0;
            assert_eq!(
                differs(&ours.1, &theirs.1),
                None,
                "{column:?} {step}\n{source}"
            );
            assert_eq!(
                differs(&ours.2, &theirs.2),
                None,
                "{column:?} {step}\n{source}"
            );
            assert_eq!(ours.1.len(), theirs.1.len(), "{column:?} {step}\n{source}");
            assert_eq!(ours.2.len(), theirs.2.len(), "{column:?} {step}\n{source}");
        }
    }
    last
}

/// The presses and scrolls that a page can take. A page without an element skips its step.
const STEPS: &[(&str, Option<f64>)] = &[
    ("pick-one-1", None),
    ("look-two-1", None),
    ("turn-two", None),
    ("del-two-1-Lunch-delete", None),
    ("flip", None),
    ("list-two", Some(900.)),
    ("pick-two-7", None),
    ("flip", None),
    ("list-one", Some(1500.)),
    ("tap-one", None),
    ("list-two", Some(0.)),
];

#[test]
fn supplied_sections_take_the_sheet_of_their_list() {
    for style in ["none", "plain readable", "inset-grouped"] {
        for section in [ROWS, SWIPED, MIXED, BARE, DAY] {
            for windowed in [true, false] {
                // A section in a list without a style has no delete button and no links of rows.
                if style == "none" && (section == SWIPED || section == MIXED) {
                    continue;
                }
                // State of a component in a fixed list is kept by the caller, which copies the call.
                if !windowed && (section == DAY || section == BARE) {
                    continue;
                }
                compare(
                    &page(&format!("listStyle={style:?}"), section, windowed),
                    2,
                    STEPS,
                );
            }
        }
    }
}

#[test]
fn each_supplied_loop_sets_its_own_section_margins() {
    let source = r#"component App:
  state open = true
  action flip:
    open = !open
  view:
    column width=340 height=900:
      button (open ? "On" : "Off") press=flip testId="flip"
      Feed():
        for i in range(3) key=i:
          section:
            text `Bare ${i}`
      Feed():
        for i in range(15) key=i:
          section:
            header:
              if open:
                text `Title ${i}`
            text `Row ${i}`
component Feed:
  slot
  view:
    list height=144 listStyle="inset-grouped" virtualized=true estimated-item-height=60:
      children
"#;
    let steps = [("flip", None), ("flip", None)];
    compare(source, 2, &steps);

    let (app, body) = source.split_once("  view:\n").unwrap();
    let (body, feed) = body.split_once("component Feed").unwrap();
    let guarded = format!(
        "{app}  view:\n    column:\n      if true:\n{}component Feed{feed}",
        nest(body, 4)
    );
    compare(&guarded, 2, &steps);
}

/// A feed with sections of its own, called with text, with no text and with a state.
fn own(list: &str, rows: &str, routed: bool) -> String {
    let calls: String = (["\"one\"", "\"\"", "named"].iter())
        .map(|name| format!("Feed(name={name}, items=items, pick=pick)\n"))
        .collect();
    let calls = match routed {
        true => format!(
            "for e in stack(nav) key=e.id:\n  column navigationKey=`${{e.id}}` height=700:\n    Shell():\n{}    Shell():\n      text \"End\"",
            nest(&calls, 6)
        ),
        false => format!("column width=300 height=700:\n{}", nest(&calls, 2)),
    };
    let (routes, state, root) = match routed {
        true => (
            "routes nav:\n  home \"/\"\n",
            "  action follow(url: string):\n    nav = go(nav, url)\n",
            "    column navigationKey=`${top(nav).id}` navigate=follow width=300 height=700:\n",
        ),
        false => ("", "", "    column:\n"),
    };
    format!(
        r#"{routes}component App:
  state named = "three"
  state items = ["a", "b", "c"]
  state log = ""
{state}  action pick(name: string):
    log = `${{log}}${{name}}`
    named = `${{named}}!`
    items = items.slice(1)
  view:
{root}      text log testId="log"
{}component Shell:
  slot
  view:
    column:
      children
component Feed(name: string, items: string[], pick: action(string)):
  state open = false
  action flip:
    open = !open
  view:
    list testId=`list-${{name}}` height=200 {list}:
{}"#,
        nest(&calls, 6),
        nest(rows, 6)
    )
}

const FORM: &str = r#"section:
  header:
    text name
  button "More" press=flip testId=`flip-${name}`
  row:
    image "symbol:calendar" width=20 height=20
    text "Name"
    text name
  if open:
    row:
      text "Open" color="red"
      text `${items.length}`
  button press=pick(name) testId=`pick-${name}`:
    text `Pick ${name}`
  footer:
    text `About ${name}`
section:
  for item in items key=item:
    column:
      text item
      text name font-size=13
  text name"#;
const CHOSEN: &str = r#"if open:
  section:
    row:
      text name
      text "Now"
section:
  header:
    if open:
      text name
  button "Flip" press=flip testId=`flip-${name}`
  link "Home" href="/"
  row:
    column flex-grow=1:
      text name
      if open:
        text "Second line"
    button "Pick" press=pick(name) testId=`pick-${name}`"#;

#[test]
fn a_shared_list_draws_its_own_sections_as_a_copy_does() {
    for style in ["plain", "grouped", "inset-grouped", "inset-grouped compact"] {
        for rows in [FORM, CHOSEN] {
            // A compact list cannot open with a section that a condition draws.
            if style.ends_with("compact") && rows == CHOSEN {
                continue;
            }
            for routed in [false, true] {
                let source = own(&format!("listStyle={style:?}"), rows, routed);
                let steps = [
                    "flip-one",
                    "pick-one",
                    "pick-",
                    "flip-",
                    "pick-three!!",
                    "flip-one",
                ];
                compare(&source, 3, &steps.map(|id| (id, None)));
            }
        }
    }
}

/// Two calls of a windowed list, whose rows can be swiped in the first call or in both.
fn swiped(list: &str, rows: [&str; 2]) -> String {
    let call = |name: &str, rows: &str| {
        let rows = rows.replace("$name", name);
        format!(
            "      Feed(title={name:?}):\n        for day in days key=day:\n{}",
            nest(&rows, 10)
        )
    };
    format!(
        r#"component App:
  state days = range(40)
  state log = ""
  action drop(day: number):
    log = `${{log}}${{day}} `
    days = days.filter((one) => one != day)
  view:
    column width=300 height=700:
      text log testId="log"
{}{}component Feed(title: string):
  slot
  state taps = 0
  action tap:
    taps = taps + 1
  view:
    column:
      button press=tap testId=`tap-${{title}}` appearance="none":
        text `${{title}} ${{taps}}`
      list testId=`list-${{title}}` height=250 virtualized=true estimated-item-height=44 {list}:
        children
component Note(name: string):
  state open = false
  action flip:
    open = !open
  view:
    column:
      button press=flip testId=`flip-${{name}}` appearance="none":
        text `${{name}} ${{open ? "open" : "shut"}}`
      if open:
        text "More"
"#,
        call("one", rows[0]),
        call("two", rows[1])
    )
}

#[test]
fn windowed_rows_that_a_call_supplies_keep_their_swipes() {
    let row = "row delete=drop(day) height=44 testId=`del-$name-${day}`:\n  text `$name ${day}`";
    let card = "column delete=drop(day) min-height=50 border-radius=8 background-color=\"#eeeeee\" testId=`del-$name-${day}`:\n  text `$name ${day}`\n  Note(name=`$name-${day}`)";
    let plain = "row height=44:\n  text `$name ${day}`";
    let steps = [
        ("del-one-2-delete", None),
        ("flip-one-1", None),
        ("list-one", Some(900.)),
        ("list-two", Some(400.)),
        ("del-two-9-delete", None),
        ("list-one", Some(0.)),
        ("del-one-3-delete", None),
        ("tap-two", None),
    ];
    for list in ["listStyle=\"none\"", ""] {
        for rows in [[row, row], [card, card], [row, plain]] {
            let last = compare(&swiped(list, rows), 2, &steps);
            let deleted = match rows[1] == plain {
                true => "\"2 3 \"",
                false => "\"2 9 3 \"",
            };
            assert!(last.iter().any(|line| line.contains(deleted)), "{last:#?}");
        }
    }
}

/// One press changes the region around the calls and the rows in them, which keep their number.
/// `Feed` has no state, so the region visits its list again.
#[test]
fn swiped_rows_in_a_loop_or_a_choice_act_as_their_copies() {
    let steps = [
        ("flip", None),
        ("del-one-2-delete", None),
        ("list-two", Some(400.)),
        ("flip", None),
        ("del-two-9-delete", None),
        ("list-two", Some(0.)),
        ("del-one-3-delete", None),
    ];
    for guard in ["if days.length > 0:", "for left in [1] key=left:"] {
        let call = |name: &str| {
            format!(
                r#"        Feed(title={name:?}):
          for day in days key=day:
            row delete=drop(day) height=44 testId=`del-{name}-${{day}}`:
              text (open ? `Open ${{day}}` : `Shut ${{day}}`)
"#
            )
        };
        let source = format!(
            r#"component App:
  state days = range(40)
  state open = true
  state log = ""
  action flip:
    open = !open
  action drop(day: number):
    log = `${{log}}${{day}} `
    days = days.filter((one) => one != day)
  view:
    column width=300 height=700:
      text log testId="log"
      {guard}
        button (open ? "On" : "Off") press=flip testId="flip"
{}{}component Feed(title: string):
  slot
  view:
    column:
      list testId=`list-${{title}}` height=250 virtualized=true estimated-item-height=44:
        children
"#,
            call("one"),
            call("two")
        );
        let last = compare(&source, 2, &steps);
        assert!(
            last.iter().any(|line| line.contains("\"2 9 3 \"")),
            "{last:#?}"
        );
    }
}

#[test]
fn a_route_uses_the_background_of_the_list_chosen_by_the_call() {
    let source = r#"routes nav:
  home "/"
component App:
  view:
    column navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` height=600:
          Feed(grouped=false)
          Feed(grouped=true)
          Feed(grouped=false)
          Feed(grouped=true)
component Feed(grouped: bool):
  view:
    if grouped:
      list listStyle="inset-grouped" height=120:
        section:
          header:
            text "Title"
          text "Row"
    else:
      list listStyle="none" height=120:
        text "Row"
"#;
    let derived = source.replace(
        "  view:\n    if grouped:",
        "  derive choose = grouped\n  view:\n    if choose:",
    );
    let (app, _) = source.split_once("    if grouped:").unwrap();
    let earlier = format!(
        r#"{app}    column:
      if grouped:
        column height=20 overflow="auto":
          text "Earlier"
      list listStyle="inset-grouped" height=120:
        section:
          text "Later"
"#
    );
    let matched = app
        .replace("grouped: bool", "grouped: string?")
        .replace("grouped=false", "grouped=none")
        .replace("grouped=true", "grouped=some(\"Title\")");
    let matched = format!(
        r#"{matched}    column:
      match grouped:
        some(title):
          list listStyle="inset-grouped" height=120:
            section:
              text title
        none:
          list listStyle="none" height=120:
            text "Row"
"#
    );
    for page in [source, &derived, &earlier, &matched] {
        compare(page, 0, &[]);
    }
}

#[test]
fn a_whole_text_row_keeps_the_padding_of_its_call() {
    let source = r#"component App:
  view:
    column:
      Feed(pad=3)
      Feed(pad=5)
component Feed(pad: number):
  view:
    column:
      list height=120 listStyle="inset-grouped":
        section:
          text "Row" padding-top=pad
"#;
    compare(source, 0, &[]);
}

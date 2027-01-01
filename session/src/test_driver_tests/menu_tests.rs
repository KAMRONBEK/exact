use super::*;
use exact_engine_api::{Engine, MenuAt};

const PICKER: &str = r#"component App:
  state value = ""
  action pick:
    value = "chosen"
  view:
    column:
      button popovertarget="picker" testId="choose":
        text "Choose"
      column id="picker" popover="auto" role="menu":
        button press=pick popovertarget="picker" popovertargetaction="hide" testId="choice":
          text "Item"
"#;

fn check(app: &str, test: &str) {
    let outcome = run_fixture(app, test);
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

#[test]
fn an_authored_tap_opens_a_menu_and_delivers_the_choice() {
    check(
        PICKER,
        r#"test "choose"
  tap "choose"
  tap "choice"
  expect state value == "chosen"
"#,
    );
}

#[test]
fn a_commandfor_menu_keeps_its_choice_pressable() {
    let app = PICKER.replacen(
        r#"popovertarget="picker" testId="choose""#,
        r#"commandfor="picker" command="show-popover" testId="choose""#,
        1,
    );
    check(
        &app,
        r#"test "choose from a command menu":
  tap "choice"
  expect state value == "chosen"
"#,
    );
}

#[test]
fn grouped_radio_items_keep_their_actions_across_menu_opens() {
    check(
        r#"component App:
  state value = ""
  action pick(name: string):
    value = name
  view:
    column:
      button "Sort" popovertarget="order" testId="sort"
      column id="order" popover="auto" role="menu":
        column role="group" aria-label="Order":
          button "Name" role="menuitemradio" aria-checked=(value == "name") press=pick("name") popovertarget="order" popovertargetaction="hide" testId="name"
          hr
          button "Date" role="menuitemradio" aria-checked=(value == "date") press=pick("date") popovertarget="order" popovertargetaction="hide" testId="date"
"#,
        r#"test "sort":
  tap "sort"
  tap "date"
  expect state value == "date"
  tap "sort"
  tap "name"
  expect state value == "name"
"#,
    );
}

fn press(engine: &mut exact_core_engine::CoreEngine, id: &str) -> Verdict {
    let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() }) else {
        panic!("missing {id}");
    };
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    engine.run()
}

#[test]
fn auto_menu_triggers_require_a_live_target_and_an_interactive_button() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state mounted = true
  state count = 0
  action countPress:
    count = count + 1
  action flip:
    mounted = !mounted
  view:
    column:
      button "Show" press=countPress popovertarget="menu" popovertargetaction="show" testId="show"
      button "Remove" press=flip testId="flip"
      button "Disabled" disabled=true popovertarget="menu" testId="disabled"
      column inert=true:
        button "Inert" popovertarget="menu" testId="inert"
      button "Dialog" commandfor="confirm" command="show-modal" testId="dialog"
      dialog id="confirm" aria-label="Confirm":
        button "Close" commandfor="confirm" command="close" testId="close"
      button "Missing" popovertarget="missing" testId="missing"
      button "Only" popovertarget="menu" testId="only"
      button "Plain" popovertarget="plain" testId="plain"
      column id="plain" role="menu"
      button "Manual" popovertarget="manual" testId="manual"
      column id="manual" popover="manual" role="menu"
      button "Other" popovertarget="other" testId="other"
      column id="other" popover="auto"
      if mounted:
        column id="menu" role="menu" popover="auto":
          button "Item" press=countPress testId="item"
"#,
    )
    .unwrap();
    let mut engine = CompileMode::Authored.engine(&dir.0).unwrap();
    engine.open("/").unwrap();
    use Verdict::{Accepted, CommitRefused, Dropped};
    for (id, want) in [
        ("missing", CommitRefused),
        ("plain", CommitRefused),
        ("manual", CommitRefused),
        ("other", CommitRefused),
        ("disabled", Dropped),
        ("inert", Dropped),
        ("dialog", Accepted),
        ("show", Dropped),
        ("close", Accepted),
        ("item", Dropped),
        ("show", Accepted),
        ("item", Accepted),
        ("flip", Accepted),
        ("only", CommitRefused),
        ("show", Accepted),
        ("flip", Accepted),
        ("item", Dropped),
    ] {
        assert_eq!(press(&mut engine, id), want, "{id}");
    }
    assert_eq!(engine.state(&["count".into()]).unwrap(), ["3"]);
}

#[test]
fn menu_visibility_follows_committed_presses_and_replays_at_a_checkpoint() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state n = 0.5
  state value = ""
  action pick:
    value = "chosen"
  action refuse:
    value = range(n).join(",")
  view:
    column:
      button "Toggle" popovertarget="menu" testId="toggle"
      button "Switch" popovertarget="menu" popovertargetaction="toggle" testId="switch"
      button "Show" popovertarget="menu" popovertargetaction="show" testId="show"
      button "Hide" popovertarget="menu" popovertargetaction="hide" testId="hide"
      column id="menu" popover="auto" role="menu":
        button "Refuse" press=refuse popovertarget="menu" popovertargetaction="hide" testId="refuse"
        button "Choose" press=pick popovertarget="menu" popovertargetaction="hide" testId="pick"
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let test = parse(&dir.0, "test \"start\":\n  tap \"toggle\"\n", mode).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let press = |id: &str, want| {
                let node = find(client, id).unwrap().unwrap();
                let answer = call(client, Op::Input(Event::Press { node })).unwrap();
                assert!(
                    matches!(answer, Answer::Verdict(v) if v == want),
                    "{id}: {answer:?}"
                );
            };
            use Verdict::{Accepted, CommitRefused, Dropped};
            let opened = client.checkpoint();
            press("refuse", CommitRefused);
            assert_eq!(client.checkpoint(), opened);
            press("pick", Accepted);
            press("pick", Dropped);
            assert!(matches!(call(client, Op::Reopen(opened))?, Answer::Url(_)));
            press("pick", Accepted);
            press("toggle", Accepted);
            press("toggle", Accepted);
            press("pick", Dropped);
            press("switch", Accepted);
            press("pick", Accepted);
            press("show", Accepted);
            press("show", Accepted);
            press("pick", Accepted);
            press("show", Accepted);
            press("hide", Accepted);
            press("hide", Accepted);
            press("pick", Dropped);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn a_mounted_context_invoker_keeps_its_menu_items_pressable() {
    check(
        r#"component App:
  state value = ""
  action aim:
    value = "aimed"
  action remove:
    value = "removed"
  view:
    column:
      text "Row" contextmenu=aim contextPopover="row-menu"
      column id="row-menu" popover="auto" role="menu":
        button "Remove" press=remove popovertarget="row-menu" popovertargetaction="hide" testId="remove"
"#,
        r#"test "remove a row":
  tap "remove"
  expect state value == "removed"
"#,
    );
}

#[test]
fn ordinary_handlers_run_when_the_popover_target_is_not_an_auto_menu() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state on = false
  state log = ""
  action record(tag: string):
    log = log + tag
  view:
    column:
      button "Tip" press=record("t") popovertarget="tip" testId="tip"
      column id="tip" popover="auto"
      button "Empty" press=record("e") popovertarget="" testId="empty"
      button "Bound" press=record("b") popovertarget=(on ? "m" : "") testId="bound"
      button "Missing" press=record("m") popovertarget="missing" testId="missing"
      button "Alert" press=record("a") popovertarget="alert" testId="alert"
      column id="alert" role="alertdialog" popover="manual" aria-label="Alert":
        button "Confirm" press=record("c") popovertarget="alert" popovertargetaction="hide" testId="confirm"
      column id="m" role="menu" popover="auto"
"#,
    )
    .unwrap();
    let mut engine = CompileMode::Authored.engine(&dir.0).unwrap();
    engine.open("/").unwrap();
    let results =
        ["tip", "empty", "bound", "missing", "alert", "confirm"].map(|id| press(&mut engine, id));
    assert_eq!(results, [Verdict::Accepted; 6]);
    assert_eq!(engine.state(&["log".into()]).unwrap(), [r#""tebmac""#]);
}

#[test]
fn a_context_invoker_only_exempts_its_own_menu_while_mounted() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state active = true
  action remove:
    active = false
  view:
    column:
      if active:
        text "Row" contextPopover="first"
      button "First" popovertarget="first" testId="first"
      column id="first" popover="auto" role="menu":
        button "Remove" press=remove testId="remove"
      button "Second" popovertarget="second" testId="second"
      column id="second" popover="auto" role="menu":
        button "Pick" press=remove testId="pick"
"#,
    )
    .unwrap();
    let mut engine = CompileMode::Authored.engine(&dir.0).unwrap();
    engine.open("/").unwrap();
    use Verdict::{Accepted, Dropped};
    for (id, want) in [
        ("pick", Dropped),
        ("remove", Accepted),
        ("remove", Dropped),
        ("first", Accepted),
        ("second", Accepted),
        ("remove", Dropped),
        ("pick", Accepted),
    ] {
        assert_eq!(press(&mut engine, id), want, "{id}");
    }
}

const CONTEXT: &str = r#"component App:
  state aimed = ""
  state picked = ""
  action aim(key: string):
    aimed = key
  action pick:
    picked = aimed
  action wrong:
    picked = "press"
  view:
    main:
      button "Lake" press=wrong contextmenu=aim("lake") contextPopover="lake-menu" testId="lake"
      button "Hill" press=wrong contextmenu=aim("hill") contextPopover="hill-menu" testId="hill"
      column id="lake-menu" role="menu" popover="auto":
        button "Favorite" press=pick popovertarget="lake-menu" popovertargetaction="hide" testId="lake-pick"
      column id="hill-menu" role="menu" popover="auto":
        button "Favorite" press=pick popovertarget="hill-menu" popovertargetaction="hide" testId="hill-pick"
"#;

#[test]
fn a_context_gesture_selects_the_rows_menu_without_pressing_the_row() {
    check(
        CONTEXT,
        r#"test "choose the right row"
  tap "hill" contextmenu
  expect state aimed == "hill"
  expect state picked == ""
  tap "Favorite"
  expect state picked == "hill"
  tap "lake" contextmenu
  tap "Favorite"
  expect state picked == "lake"
  tap "hill"
  expect state picked == "press"
"#,
    );
}

#[test]
fn a_context_menu_replays_its_target_and_dismisses_on_choice() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("app.contract"), CONTEXT).unwrap();
    let mode = CompileMode::Authored;
    let test = parse(&dir.0, "test \"menu\"\n  tap \"hill\" contextmenu\n", mode).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let opened = client.checkpoint();
            let tap = |target: &str, want| {
                let node = find(client, target).unwrap().unwrap();
                let answer = call(client, Op::Input(Event::Press { node })).unwrap();
                assert!(
                    matches!(answer, Answer::Verdict(v) if v == want),
                    "{target}: {answer:?}"
                );
            };
            for _ in 0..2 {
                let Answer::Record(turns) = call(client, Op::Record(Range::Since(None)))? else {
                    panic!("missing journal")
                };
                assert!(turns
                    .iter()
                    .any(|t| t.input.to_string() == "contextmenu hill"
                        && t.handler.to_string().contains("aim")));
                tap("lake-pick", Verdict::Dropped);
                tap("hill-pick", Verdict::Accepted);
                tap("hill-pick", Verdict::Dropped);
                assert!(matches!(
                    call(client, Op::Reopen(opened.clone()))?,
                    Answer::Url(_)
                ));
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn rows_and_a_button_share_a_menu_in_their_page_or_around_all_pages() {
    let menu = r#"column id="rows" popover="auto" role="menu":
  button "Inbox" press=move popovertarget="rows" popovertargetaction="hide" testId="inbox"
"#;
    let at = |pad: &str| -> String { menu.lines().map(|s| format!("{pad}{s}\n")).collect() };
    // A button with a background is no native button.
    let faced = |s: String| {
        s.replace(
            "testId=\"inbox\"",
            "testId=\"inbox\" background-color=\"red\"",
        )
    };
    let face = " background-color=\"red\"";
    for (page, around, face) in [
        (at("          "), String::new(), ""),
        (String::new(), at("      "), ""),
        (faced(at("          ")), String::new(), face),
    ] {
        let app = format!(
            r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state aimed = "all"
  state last = ""
  action aim(id: string):
    aimed = id
  action move:
    last = `${{aimed}} moved`
  view:
    main navigationKey=`${{top(nav).id}}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          for id in ["A", "B"] key=id:
            link href="/detail" contextmenu=aim(id) contextPopover="rows" testId=id:
              text id
          button "Move" popovertarget="rows" testId="open"{face}
{page}{around}"#
        );
        check(
            &app,
            r#"test "share a menu":
  tap "open"
  tap "inbox"
  expect state last == "all moved"
  tap "B" contextmenu
  tap "inbox"
  expect state last == "B moved"
  tap "inbox" expect refusal
"#,
        );
    }
}

#[test]
fn a_menu_on_the_openers_page_goes_first_and_one_behind_its_dialog_stays_out() {
    let app = r#"component App:
  state last = ""
  action pick(name: string):
    last = name
  view:
    main navigationKey="top":
      column navigationKey="home":
        button "Open" popovertarget="rows" testId="open"
        column id="rows" popover="auto" role="menu":
          button "Near" press=pick("near") popovertarget="rows" popovertargetaction="hide" testId="near"
      button "Ask" commandfor="ask" command="show-modal" testId="ask"
      dialog id="ask" aria-label="Ask":
        button "Open" popovertarget="rows" testId="inside"
      column id="rows" popover="auto" role="menu":
        button "Far" press=pick("far") popovertarget="rows" popovertargetaction="hide" testId="far"
"#;
    for test in [
        r#"test "the page has its own menu":
  tap "open"
  tap "far" expect refusal
  tap "near"
  expect state last == "near"
"#,
        r#"test "the menu is behind the dialog":
  tap "ask"
  tap "inside" expect refusal
"#,
    ] {
        check(app, test);
    }
}

#[test]
fn a_context_gesture_needs_a_reachable_invoker_and_an_unambiguous_menu() {
    let dir = Dir::fresh().unwrap();
    for (modifier, want) in [
        ("disabled=true", Verdict::Dropped),
        ("display=\"none\"", Verdict::Dropped),
        ("inert=true", Verdict::Dropped),
        ("", Verdict::AppRefused),
    ] {
        let mut source =
            CONTEXT.replace(r#"testId="hill""#, &format!("testId=\"hill\" {modifier}"));
        if modifier.is_empty() {
            source = source.replace("hill-menu", "lake-menu");
        }
        std::fs::write(dir.0.join("app.contract"), source).unwrap();
        let mut engine = CompileMode::Authored.engine(&dir.0).unwrap();
        engine.open("/").unwrap();
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find {
            test_id: "hill".into(),
        }) else {
            panic!("missing invoker")
        };
        let at = MenuAt::Middle;
        assert_eq!(
            engine.post(Event::ContextMenu { node, at }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), want, "{modifier}");
    }
}

/// The element that the place falls on is asked, and the closest action and menu answer. An action
/// that takes no event needs no place in the window.
#[test]
fn a_context_gesture_asks_what_is_at_its_place() {
    check(
        r#"component App:
  state log = ""
  action ask(name: string, e: PointerEvent):
    log = `${name} ${e.target} ${e.offsetX},${e.offsetY}`
  action note(name: string):
    log = name
  view:
    column width=300 height=2000 flex-shrink=0:
      box id="card" testId="card" width=100 height=40 flex-shrink=0 contextmenu=ask("card") contextPopover="menu":
        box id="chip" testId="chip" width=40 height=40
      box testId="off" width=100 height=40 flex-shrink=0 contextmenu=note("around"):
        button "Off" disabled=true width=40 height=40
      box height=1500 flex-shrink=0
      box testId="low" height=40 flex-shrink=0 contextmenu=note("low"):
        box height=40 contextmenu=note("in low")
      column id="menu" role="menu" popover="auto":
        button "Pick" press=note("picked") popovertarget="menu" popovertargetaction="hide" testId="pick"
"#,
        r#"test "the closest one":
  tap "chip" contextmenu
  expect state log == "card chip 20,20"
  tap "pick"
  expect state log == "picked"
  tap "card" contextmenu at 70 5
  expect state log == "card card 70,5"
  tap "off" contextmenu at 10 10
  expect state log == "around"
  tap "low" contextmenu
  expect state log == "in low"
"#,
    );
}

#[test]
fn a_context_gesture_says_why_it_has_no_place() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  action ask(e: PointerEvent):
    preventDefault()
  view:
    column width=300 height=2000 flex-shrink=0:
      button "Card" testId="card" width=100 height=40 contextmenu=ask
      box testId="box" height=20 flex-shrink=0 contextmenu=ask
      box height=1500 flex-shrink=0
      box testId="low" height=40 flex-shrink=0 contextmenu=ask
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    for (step, failed, says) in [
        (
            "tap \"card\" contextmenu at 200 5",
            true,
            "not on a visible part",
        ),
        (
            "tap \"box\" contextmenu keyboard",
            true,
            "cannot have the focus",
        ),
        (
            "tap \"low\" contextmenu",
            false,
            "only a browser scrolls the page",
        ),
    ] {
        let test = parse(&dir.0, &format!("test \"t\"\n  {step}\n"), mode).unwrap();
        run(
            &dir.0,
            crate::built_carrier(),
            &test[0],
            mode,
            |_, result| {
                let said = match failed {
                    true => &result.assertions[0].1,
                    false => &result.unknown.as_ref().expect("no answer").1,
                };
                assert!(said.contains(says), "{step}: {said}");
                Ok(())
            },
        )
        .unwrap();
    }
}

/// The turn names the action of the control inside that has the focus.
#[test]
fn a_menu_key_is_recorded_with_the_action_that_it_runs() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state log = ""
  action around():
    log = "around"
  action inside():
    log = "inside"
  view:
    box testId="card" contextmenu=around:
      button "Chip" testId="chip" contextmenu=inside
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    let steps = "test \"key\"\n  tap \"chip\" contextmenu keyboard\n  tap \"card\" contextmenu keyboard\n  expect state log == \"inside\"\n";
    let test = parse(&dir.0, steps, mode).unwrap();
    run(
        &dir.0,
        crate::built_carrier(),
        &test[0],
        mode,
        |client, result| {
            assert!(result.failures.is_empty(), "{result:?}");
            let Answer::Record(turns) = call(client, Op::Record(Range::Since(None)))? else {
                panic!("missing journal")
            };
            let turn = turns
                .iter()
                .find(|t| t.input.to_string() == "contextmenu card keyboard")
                .unwrap();
            assert!(turn.handler.to_string().contains("inside"), "{turn}");
            Ok(())
        },
    )
    .unwrap();
}

/// An ignored style can move the child that a click in the element lands on, also where the element
/// itself keeps its place.
#[test]
fn a_menu_on_content_that_an_ignored_style_moves_is_unknown() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state log = ""
  action ask(e: PointerEvent):
    log = e.pointerType
  action note(name: string):
    log = name
  view:
    column width=300 height=600 align-items="flex-start":
      column testId="asks" width=200 height=160 overflow="hidden" contextmenu=ask:
        textarea value="long" aria-label="Note" field-sizing="content" flex-shrink=0
      column testId="notes" width=200 height=100 overflow="hidden" contextmenu=note("notes"):
        textarea value="long" aria-label="Note" field-sizing="content" flex-shrink=0
        button "Chip" width=200 height=80 flex-shrink=0 contextmenu=note("chip")
      column testId="plain" width=200 height=100 overflow="hidden" contextmenu=note("plain"):
        textarea value="long" aria-label="Note" field-sizing="content" flex-shrink=0
"#,
    )
    .unwrap();
    let mode = CompileMode::Authored;
    for (target, sure) in [("asks", false), ("notes", false), ("plain", true)] {
        let source = format!("test \"t\"\n  tap \"{target}\" contextmenu\n");
        let test = parse(&dir.0, &source, mode).unwrap();
        run(
            &dir.0,
            crate::built_carrier(),
            &test[0],
            mode,
            |_, result| {
                assert!(result.failures.is_empty(), "{target}: {result:?}");
                let said = result.unknown.as_ref().map(|(_, why)| why);
                let found = said.is_none_or(|why| why.contains("`field-sizing`"));
                assert!(said.is_none() == sure && found, "{target}: {said:?}");
                Ok(())
            },
        )
        .unwrap();
    }
}

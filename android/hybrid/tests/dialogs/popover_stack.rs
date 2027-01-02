//! Which open popovers another one hides.

use super::dialog_tests::{boot_popovers, pump_all};

/// The rule of `showPopover()` and `showModal()` in HTML, which sends a hidden popover no `close`.
#[test]
fn opening_hides_the_popovers_that_it_does_not_come_from() {
    let source = r#"component App:
  state closed = 0
  action gone:
    closed = closed + 1
  view:
    main:
      for name in ["auto", "other", "hint", "tip", "manual", "ask"] key=name:
        button name popovertarget=name testId=`open-${name}`
      text `Closed ${closed}` testId="closed"
      dialog id="auto" popover="auto" closedby="none" close=gone aria-label="auto":
        button "In" popovertarget="inner" testId="open-inner"
        button "Next" popovertarget="next" testId="open-next"
        button "Ask" commandfor="ask" command="show-modal" testId="modal"
        column id="inner" popover="auto" aria-label="inner"
      column id="next" popover="auto" aria-label="next":
        button "Last" popovertarget="last" testId="open-last"
      column id="last" popover="AUTO" aria-label="last"
      dialog id="other" popover="" close=gone aria-label="other"
      column id="hint" popover="hint" aria-label="hint"
      column id="tip" popover="hint" aria-label="tip"
      column id="manual" popover="manual" aria-label="manual"
      dialog id="ask" aria-label="ask"
"#;
    for (presses, open) in [
        (&["open-auto", "open-other"][..], &["other"][..]),
        (&["open-other", "open-auto"], &["auto"]),
        (&["open-auto", "open-inner"], &["auto", "inner"]),
        (
            &["open-auto", "open-next", "open-last"],
            &["auto", "next", "last"],
        ),
        (
            &["open-auto", "open-next", "open-inner"],
            &["auto", "inner"],
        ),
        (
            &["open-auto", "open-next", "open-last", "open-other"],
            &["other"],
        ),
        (
            &["open-manual", "open-auto", "open-other"],
            &["manual", "other"],
        ),
        (&["open-auto", "open-manual"], &["auto", "manual"]),
        (&["open-auto", "open-hint", "open-tip"], &["auto", "tip"]),
        (&["open-hint", "open-auto"], &["auto"]),
        (&["open-manual", "open-auto", "modal"], &["manual", "ask"]),
    ] {
        let (mut session, mut scene) = boot_popovers(source);
        for (now, name) in presses.iter().enumerate() {
            let node = scene.any_by_test_id(name)[0];
            let generation = scene.nodes[&node].generation;
            assert!(session.press(scene.revision, node, generation, now as u64));
            pump_all(&mut session, &mut scene);
        }
        let tail = scene.dialogs.as_ref().unwrap();
        let title = |id| {
            let row = tail.dialogs.iter().find(|row| row.node == id).unwrap();
            row.title.as_str()
        };
        let shown: Vec<_> = tail.open_stack.iter().map(|&id| title(id)).collect();
        assert_eq!(shown, open, "{presses:?}");
        let count = scene.any_by_test_id("closed")[0];
        assert_eq!(scene.texts_under(count), ["Closed 0"], "{presses:?}");
    }
}

/// HTML gives each command to the presentation it belongs to, and sends `cancel` and `close` for a
/// modal dialog alone.
#[test]
fn a_command_closes_only_what_it_can_have_opened() {
    let source = r#"component App:
  state log = ""
  action note(what: string):
    log = `${log}${what};`
  action shut:
    close("d")
  view:
    main:
      button "Pop" popovertarget="d" popovertargetaction="show" testId="popover"
      button "Modal" commandfor="d" command="show-modal" testId="modal"
      text log testId="log"
      dialog id="d" popover="auto" toggle=note("toggle") cancel=note("cancel") close=note("close") aria-label="Panel":
        button "Close" commandfor="d" command="close" testId="close"
        button "Request" commandfor="d" command="request-close" testId="request-close"
        button "Script" press=shut testId="close()"
        button "Hide" commandfor="d" command="hide-popover" testId="hide-popover"
        button "Target" popovertarget="d" popovertargetaction="hide" testId="hide"
        button "Toggle" popovertarget="d" testId="toggle"
"#;
    for (opening, command, open, log) in [
        ("popover", "close", true, "toggle;"),
        ("popover", "request-close", true, "toggle;"),
        ("popover", "close()", true, "toggle;"),
        ("popover", "hide-popover", false, "toggle;toggle;"),
        ("popover", "hide", false, "toggle;toggle;"),
        ("popover", "toggle", false, "toggle;toggle;"),
        ("popover", "back", false, "toggle;toggle;"),
        ("modal", "close", false, "toggle;close;toggle;"),
        (
            "modal",
            "request-close",
            false,
            "toggle;cancel;close;toggle;",
        ),
        ("modal", "close()", false, "toggle;close;toggle;"),
        ("modal", "hide-popover", true, "toggle;"),
        ("modal", "hide", true, "toggle;"),
        ("modal", "toggle", true, "toggle;"),
        ("modal", "back", false, "toggle;cancel;close;toggle;"),
    ] {
        let (mut session, mut scene) = boot_popovers(source);
        let mut revisions = 0;
        for (now, name) in (0..).zip([opening, command]) {
            if name == "back" {
                let row = &scene.dialogs.as_ref().unwrap().dialogs[0];
                session.dismiss_dialog(row.node, row.generation, true, now);
            } else {
                let node = scene.any_by_test_id(name)[0];
                let generation = scene.nodes[&node].generation;
                assert!(session.press(scene.revision, node, generation, now));
            }
            revisions = pump_all(&mut session, &mut scene).len();
        }
        if (opening, command) == ("popover", "close()") {
            assert_eq!(revisions, 0, "a command without effect publishes nothing");
        }
        let shown = !scene.dialogs.as_ref().unwrap().open_stack.is_empty();
        let heard = scene.texts_under(scene.any_by_test_id("log")[0]).concat();
        assert_eq!(
            (shown, heard.as_str()),
            (open, log),
            "{command} on a {opening}"
        );
    }
}

/// A native alert is not a popover, but the popover commands close it. A second press on its
/// toggle can arrive before the alert covers the page.
#[test]
fn a_popover_command_closes_a_native_alert() {
    let source = r#"component App:
  state log = ""
  action changed(e: ToggleEvent):
    log = `${log} ${e.newState}`
  view:
    main:
      text log testId="log"
      button "Toggle" popovertarget="d" testId="toggle"
      button "Hide" popovertarget="d" popovertargetaction="hide" testId="hide"
      column id="d" popover="auto" role="alertdialog" aria-label="Saved" toggle=changed:
        text "The file is saved."
        button "OK" popovertarget="d" popovertargetaction="hide"
"#;
    for (presses, open) in [
        (&["toggle"][..], 1),
        (&["toggle", "toggle"], 0),
        (&["toggle", "hide"], 0),
    ] {
        let (mut session, mut scene) = boot_popovers(source);
        for (now, name) in (0..).zip(presses) {
            let node = scene.any_by_test_id(name)[0];
            let generation = scene.nodes[&node].generation;
            assert!(session.press(scene.revision, node, generation, now));
        }
        pump_all(&mut session, &mut scene);
        let tail = scene.dialogs.as_ref().unwrap();
        assert_ne!(tail.dialogs[0].kind, 3, "a native alert");
        assert_eq!(tail.open_stack.len(), open, "{presses:?}");
        let log = scene.texts_under(scene.any_by_test_id("log")[0]).concat();
        assert_eq!(log, if open == 1 { " open" } else { " open closed" });
    }
}

/// An alert reports the ways it closes, and no change of its own rows.
#[test]
fn a_native_alert_reports_when_it_opens_and_closes() {
    let (mut session, mut scene) = boot_popovers(
        r#"component App:
  state log = ""
  state saves = 0
  action note(what: string):
    log = log + what + ";"
  action changed(name: string, e: ToggleEvent):
    log = `${log}${name}:${e.newState};`
  action grow:
    saves = saves + 1
  action shut:
    close("ask")
  action swap:
    close("ask")
    showModal("next")
  view:
    main:
      button "Show" testId="show" commandfor="ask" command="show-modal"
      button "Grow" testId="grow" press=grow
      button "Shut" testId="shut" press=shut
      button "Swap" testId="swap" press=swap
      text log testId="log"
      dialog id="ask" popover="auto" role="alertdialog" closedby="any" aria-label="Save?" toggle=changed("ask") cancel=note("cancel") close=note("close"):
        button "Save" testId="save" press=note("save") commandfor="ask" command="close"
        for n in range(saves) key=n:
          button `Copy ${n}` press=note("copy") commandfor="ask" command="close"
      dialog id="next" popover="auto" role="alertdialog" aria-label="Saved" toggle=changed("next"):
        text "The note is saved."
        button "OK" testId="ok" commandfor="next" command="close"
"#,
    );
    let mut expected = String::new();
    for (now, (name, events)) in (1..).zip([
        ("show", "ask:open;"),
        ("save", "save;close;ask:closed;"),
        ("show", "ask:open;"),
        ("grow", ""),
        ("back", "cancel;close;ask:closed;"),
        ("show", "ask:open;"),
        ("shut", "close;ask:closed;"),
        ("show", "ask:open;"),
        ("swap", "close;ask:closed;next:open;"),
        ("ok", "next:closed;"),
    ]) {
        let dialogs = scene.dialogs.as_ref().unwrap();
        if name == "back" {
            let open = dialogs.open_stack[0];
            let row = dialogs.dialogs.iter().find(|row| row.node == open).unwrap();
            assert!(session.dismiss_dialog(row.node, row.generation, true, now));
        } else {
            let node = scene.any_by_test_id(name)[0];
            let generation = scene.nodes[&node].generation;
            assert!(
                session.press(scene.revision, node, generation, now),
                "{name}"
            );
        }
        pump_all(&mut session, &mut scene);
        expected.push_str(events);
        let log = scene.texts_under(scene.any_by_test_id("log")[0]).concat();
        assert_eq!(log, expected, "{name}");
    }
}

#[test]
fn toggle_reports_each_popover_transition_once() {
    let (mut session, mut scene) = boot_popovers(
        r#"component App:
  state log = ""
  state present = true
  action changed(name: string, e: ToggleEvent):
    log = `${log}${name}:${e.oldState}>${e.newState} `
  action drop:
    present = false
  view:
    main:
      button "Show" testId="show" popovertarget="p" popovertargetaction="show"
      button "Other" testId="other" popovertarget="q"
      text log testId="log"
      if present:
        column id="p" popover="auto" toggle=changed("p"):
          button "Hide" testId="hide" popovertarget="p" popovertargetaction="hide"
          button "Remove" testId="drop" press=drop
      column id="q" popover="auto" toggle=changed("q"):
        text "Other panel"
"#,
    );
    let mut expected = String::new();
    for (now, (name, events)) in (1..).zip([
        ("show", "p:closed>open "),
        ("show", ""),
        ("hide", "p:open>closed "),
        ("show", "p:closed>open "),
        ("other", "p:open>closed q:closed>open "),
        ("back", "q:open>closed "),
        ("show", "p:closed>open "),
        ("outside", "p:open>closed "),
        ("show", "p:closed>open "),
        ("drop", ""),
    ]) {
        if matches!(name, "back" | "outside") {
            let dialogs = scene.dialogs.as_ref().unwrap();
            let row = dialogs
                .dialogs
                .iter()
                .find(|row| dialogs.open_stack.contains(&row.node))
                .unwrap();
            if name == "outside" {
                let outside = scene.any_by_test_id("log")[0];
                assert!(session.dismiss_from_window(row.node, row.generation, outside, now));
            } else {
                assert!(session.dismiss_dialog(row.node, row.generation, true, now));
            }
            assert!(!session.dismiss_dialog(row.node, row.generation, true, now));
        } else {
            let node = scene.any_by_test_id(name)[0];
            assert!(session.press(scene.revision, node, scene.nodes[&node].generation, now));
        }
        pump_all(&mut session, &mut scene);
        expected.push_str(events);
        assert_eq!(
            scene.texts_under(scene.any_by_test_id("log")[0]).concat(),
            expected,
            "{name}"
        );
    }
}

#[test]
fn deferred_popover_open_can_unmount_the_next_target() {
    let (mut session, mut scene) = boot_popovers(
        r#"component App:
  state log = ""
  state present = true
  action first(e: ToggleEvent):
    present = false
    log = log + e.newState
  action second(e: ToggleEvent):
    log = log + "stale"
  view:
    main:
      button "Show" testId="show" popovertarget="p" popovertargetaction="show"
      button "Other" testId="other" popovertarget="q"
      text log testId="log"
      column id="p" popover="auto" toggle=first:
        text "First"
      if present:
        column id="q" popover="auto" toggle=second:
          text "Other panel"
"#,
    );
    for (now, name) in (0..).zip(["show", "other"]) {
        let node = scene.any_by_test_id(name)[0];
        assert!(session.press(scene.revision, node, scene.nodes[&node].generation, now));
    }
    pump_all(&mut session, &mut scene);
    assert_eq!(
        scene.texts_under(scene.any_by_test_id("log")[0]).concat(),
        "open"
    );
    assert_eq!(scene.dialogs.as_ref().unwrap().open_stack.len(), 1);
}

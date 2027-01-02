use super::*;
use crate::failure_tests::{Host, Op};
use exact_scene::Invocation;

#[path = "native_back_tests.rs"]
mod back;

#[test]
fn dialog_rows_follow_published_positions() {
    let numbers = NodeNumbers::default();
    let core = exact_core::CoreSession::new(1);
    let mut rows = PublishedRows::default();
    let mut tables = exact_scene::Tables::default();
    let mut dialogs = Dialogs::default();
    for node in [7, 4] {
        dialogs.roots.insert(
            node,
            DialogRoot {
                id: None,
                label: None,
                kind: 1,
                accepts_modal: true,
                closes: 0,
                detents: String::new(),
                grabber: 0,
                #[cfg(exact_apple_backdrop)]
                backdrop: None,
                #[cfg(exact_popover_side)]
                side: 0,
                popover: false,
                reports_toggle: false,
            },
        );
    }
    for (node, kind, children) in [
        (7, Kind::Box, vec![4, 2, 1]),
        (4, Kind::Box, vec![3]),
        (3, Kind::Text, vec![]),
        (2, Kind::Text, vec![]),
        (1, Kind::Button, vec![]),
    ] {
        rows.insert(numbers.id(node).unwrap(), tables.items.len());
        tables.items.push(exact_scene::Item {
            node: exact_scene::Node::new(node, 0, kind as u32, 0, 0., 0., 0., 0.),
            children,
        });
    }
    insert(&mut tables.sides, exact_scene::Text::new(3), "Inner".into());
    insert(&mut tables.sides, exact_scene::Text::new(2), "Outer".into());
    dialogs
        .publish(&mut tables, None, &numbers, &rows, &core.reader(), &core)
        .unwrap();
    assert_eq!(tables.sides.dialogs[&7].1, "Outer");
    assert_eq!(tables.sides.dialogs[&4].1, "Inner");
    assert_eq!(tables.sides.dialogparts.len(), 3);

    // A splice moved the title. Refuse a stale position pointing at the other dialog.
    let title = numbers.id(2).unwrap();
    rows.place(title, 2);
    assert!(dialogs
        .publish(&mut tables, None, &numbers, &rows, &core.reader(), &core)
        .is_err());
    rows.remove(title);
    assert!(dialogs
        .publish(&mut tables, None, &numbers, &rows, &core.reader(), &core)
        .is_err());
}

fn presented(source: &str) -> Host {
    let mut host = Host::new(&contract::compile(source).unwrap());
    host.engine.select_dialog_commands().unwrap();
    let opened = host.apply(&Op::Open("/"));
    let taken = host.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    host
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
#[test]
fn only_popovers_that_hear_toggle_ask_uikit_to_report_it() {
    let plan = contract::compile(
        r#"component App:
  state open = false
  action changed(e: ToggleEvent):
    open = e.newState == "open"
  action pick:
    open = false
  view:
    column:
      dialog id="plain" role="alertdialog" aria-label="Ready" testId="plain":
        button "OK" press=pick commandfor="plain" command="close"
      dialog id="quiet" popover="auto" role="alertdialog" aria-label="Later" testId="quiet":
        button "OK" press=pick commandfor="quiet" command="close"
      dialog id="ask" popover="auto" role="alertdialog" aria-label="Save?" toggle=changed testId="ask":
        button "OK" press=pick commandfor="ask" command="close"
      button "Sort" popovertarget="sort"
      column id="sort" popover="auto" role="menu" toggle=changed testId="sort":
        button "Name" press=pick popovertarget="sort" popovertargetaction="hide"
      button "Edit" popovertarget="edit"
      column id="edit" popover="auto" role="menu" testId="edit":
        button "Copy" press=pick popovertarget="edit" popovertargetaction="hide"
"#,
    ).unwrap();
    let input = crate::failure_tests::test_host(crate::DEFAULT_VIEWPORT);
    let mut links = exact_core_link::dynamic(input.column);
    links.native = Some(&NativeTables::UIKIT_TEST);
    let mut host = Host {
        engine: crate::CoreEngine::selected(&plan, 1, input, links).unwrap(),
        scene: Default::default(),
        last: None,
    };
    host.apply(&Op::Open("/"));
    assert!(host.apply(&Op::Present).starts_with("taken"));
    for (name, expected) in [
        ("plain", 1),
        ("quiet", 1),
        ("ask", 2),
        ("sort", 2),
        ("edit", 1),
    ] {
        let node = host.node(name);
        let row = host.scene.row::<exact_scene::Dialog>(node).unwrap().0;
        assert_eq!(row.commanded, expected, "{name}");
    }
}

#[test]
fn a_suppression_edit_preserves_the_alert_and_its_actions() {
    use exact_engine_api::{Engine, Event, Verdict};
    use exact_scene::{NativeEvent, Target};
    for reversed in [false, true] {
        let mut host = presented(
            r#"component App:
  state suppress = false
  state saved = false
  action archive:
    saved = suppress
  view:
    column:
      text (saved ? "Always" : "Ask") testId="result"
      dialog id="alert" role="alertdialog" aria-label="Archive?" testId="alert":
        input type="checkbox" bind=suppress aria-label="Do not ask again" testId="box"
        button "Archive" command="close" commandfor="alert" press=archive testId="archive"
        button "Cancel" command="close" commandfor="alert"
"#,
        );
        let alert = host.node("alert");
        let checkbox = host.node("box");
        let generation = host.scene.item(checkbox).unwrap().node.generation;
        assert_eq!(host.scene.parent(checkbox), Some(alert));
        assert_eq!(
            host.scene.name(checkbox).as_deref(),
            Some("Do not ask again")
        );
        let parts = host.scene.rows::<exact_scene::DialogPart>();
        assert_eq!(parts.values().filter(|(p, _)| p.part == 4).count(), 2);
        host.engine
            .view
            .last
            .as_mut()
            .unwrap()
            .dialogs
            .refuse_rebuild = true;
        let target = Target::new(host.scene.header.revision, checkbox, generation);
        let press = Event::Press {
            node: host.node("archive"),
        };
        let edit = |kind| Event::Native {
            target,
            kind,
            value: "true".into(),
            request: 0,
        };
        let mut events = [
            edit(NativeEvent::ControlInput),
            edit(NativeEvent::ControlChange),
            press,
        ];
        if reversed {
            events.rotate_right(1);
        }
        for event in events {
            assert_eq!(host.engine.post(event), Verdict::Queued);
            assert_eq!(host.engine.run(), Verdict::Accepted);
        }
        assert!(host.apply(&Op::Present).starts_with("taken"));
        assert_eq!(
            host.scene.item(checkbox).unwrap().node.generation,
            generation
        );
        assert_eq!(
            host.scene
                .row::<exact_scene::FormControl>(checkbox)
                .unwrap()
                .0
                .flags,
            1
        );
        #[cfg(debug_assertions)]
        crate::work_tests::in_place_equals_rebuild(&mut host.engine);
        let result = host.node("result");
        assert_eq!(
            host.scene.row::<exact_scene::Text>(result).unwrap().1,
            if reversed { "Ask" } else { "Always" }
        );
    }
}

#[test]
fn a_target_without_a_command_leaves_the_press_handler_alone() {
    let mut host = presented(
        r#"component App
  state done = false
  action mark
    done = true
  view
    column
      button "Mark" commandfor="m" testId="mark" press=mark
      column id="m" popover="auto"
        text "Item"
      if done
        text "Done" testId="done"
"#,
    );
    let mark = host.node("mark");
    assert!(host.scene.row::<Invocation>(mark).is_none());
    host.apply(&Op::Press("mark"));
    host.apply(&Op::Present);
    host.node("done");
}

#[test]
fn invocations_follow_a_conditionally_mounted_dialog() {
    let mut host = presented(
        r#"component App
  state mounted = false
  action flip
    mounted = !mounted
  view
    column
      button "Mount" press=flip testId="flip"
      button "Open" commandfor="m" command="show-modal" testId="show"
      button "Close" commandfor="m" command="close" testId="close"
      button "Request" commandfor="m" command="request-close" testId="request"
      if mounted
        dialog id="m" testId="sheet"
          text "Item"
"#,
    );
    for mounted in [false, true, false] {
        let target = mounted.then(|| host.node("sheet"));
        if !mounted {
            assert!(host.apply(&Op::Press("show")).contains("Accepted"));
        }
        for (name, cmd) in [
            ("show", "show-modal"),
            ("close", "close"),
            ("request", "request-close"),
        ] {
            let node = host.node(name);
            assert_eq!(
                host.scene
                    .row::<Invocation>(node)
                    .map(|(i, _)| (i.target, i.command)),
                target.map(|id| (id, exact_scene::native_command(cmd).unwrap()))
            );
        }
        host.apply(&Op::Press("flip"));
        assert!(host.apply(&Op::Present).starts_with("taken"));
    }
}

#[test]
fn popover_commands_publish_the_same_invocations_as_target_actions() {
    let mut host = presented(
        r#"component App
  view
    column
      button "Open" commandfor="m" command="show-popover" testId="show"
      button "Toggle" commandfor="m" command="toggle-popover" testId="toggle"
      column id="m" popover="auto" testId="panel"
        button "Done" commandfor="m" command="hide-popover" testId="hide"
"#,
    );
    let panel = host.node("panel");
    for action in ["show", "toggle", "hide"] {
        let button = host.node(action);
        let inv = host.scene.row::<Invocation>(button).unwrap().0;
        assert_eq!(inv.target, panel);
        assert_eq!(
            inv.command,
            exact_scene::native_command(&format!("{action}-popover")).unwrap()
        );
    }
}

#[cfg(exact_press_detail)]
#[test]
fn counted_activations_leave_declarative_invocations_to_the_host() {
    use exact_engine_api::{Engine, Event, Verdict};
    use exact_scene::{NativeEvent, Target};

    let mut host = presented(
        r#"routes nav:
  home "/"
  next "/next"
component App:
  state count = 0
  action record(e: MouseEvent):
    count = count + e.detail
  view:
    column:
      button "Target" popovertarget="p" testId="target"
      button "Show" command="show-popover" commandfor="p" testId="show"
      button "Hide" command="hide-popover" commandfor="p" testId="hide"
      button "Toggle" command="toggle-popover" commandfor="p" testId="toggle"
      button "Open" command="show-modal" commandfor="m" testId="open"
      button "Close" command="close" commandfor="m" testId="close"
      button "Record" popovertarget="p" press=record testId="record"
      column id="p" popover="auto":
        text "Panel"
      dialog id="m":
        text "Sheet"
      text `count=${count}` testId="result"
      link "Next" href="/next" testId="next"
"#,
    );
    let activate = |host: &mut Host, name: &str, value: &str| {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind: NativeEvent::Activate,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), Verdict::Accepted, "{name} {value}");
    };
    for name in [
        "target", "show", "hide", "toggle", "open", "close", "record",
    ] {
        let node = host.node(name);
        assert!(host.scene.row::<Invocation>(node).is_some(), "{name}");
        let session = host.engine.session.as_mut().unwrap();
        if name == "close" {
            session.open_modal("m");
        }
        let before = session.open_modals().unwrap().to_vec();
        for value in ["", "0,0,0,2"] {
            activate(&mut host, name, value);
            let session = host.engine.session.as_ref().unwrap();
            assert_eq!(session.open_modals().unwrap(), before, "{name} {value}");
        }
    }
    host.apply(&Op::Present);
    let result = host.node("result");
    assert_eq!(
        host.scene.row::<exact_scene::Text>(result).unwrap().1,
        "count=2"
    );
    activate(&mut host, "next", "0,0,0,1");
    assert_eq!(host.engine.url(), "/next");
}

/// A hint of styled runs leaves its siblings where a page without it has them, and keeps the
/// width of its runs for the panel that shows it.
#[cfg(exact_host_appkit)]
#[test]
fn a_hint_of_styled_runs_takes_no_room_closed_or_open() {
    use exact_engine_api::{DialogAction, DialogCommands};
    let page = |hint: &str| {
        presented(&format!(
            r#"component App:
  action show:
    showPopover("tip", source="show")
  action hide:
    hidePopover("tip")
  view:
    column gap=8:
      button "Show" id="show" press=show testId="show"
      button "Hide" press=hide testId="hide"
      text "Before" testId="before"
{hint}
      text "After" testId="after"
      column id="other" popover="auto":
        text "Panel"
"#
        ))
    };
    let frames = |host: &mut Host| {
        ["before", "after"].map(|name| {
            let id = host.node(name);
            let node = host.scene.item(id).unwrap().node;
            [node.x, node.y, node.width, node.height]
        })
    };
    let runs = |name: &str| {
        format!(
            r#"      {name} id="tip" popover="hint" testId="tip":
        text "More " font-weight=700
        text "about this" font-style="italic""#
        )
    };
    let plain = r#"      column id="tip" popover="hint" testId="tip":
        text "More about this""#;
    let without = frames(&mut page(plain));
    for name in ["text", "p"] {
        let mut host = page(&runs(name));
        let tip = host.node("tip");
        for (press, action) in [
            (None, None),
            (Some("show"), Some(DialogAction::Show)),
            (Some("hide"), Some(DialogAction::Hide)),
        ] {
            if let Some(press) = press {
                assert!(host.apply(&Op::Press(press)).contains("Accepted"));
                host.apply(&Op::Take);
                let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
                let sent: Vec<_> = commands.iter().map(|c| (c.target, c.action)).collect();
                assert_eq!(sent, [(tip, action.unwrap())], "{name}");
                let open = if press == "show" { &[tip][..] } else { &[] };
                host.engine.set_presented_dialogs(open);
            }
            assert_eq!(frames(&mut host), without, "{name} {press:?}");
            // 15 characters at half of 16 points.
            assert_eq!(host.scene.item(tip).unwrap().node.width, 120., "{name}");
        }
    }
}

#[test]
fn repeated_targets_belong_to_the_invoking_row() {
    let mut host = presented(
        r#"component App
  view
    column
      for id in ["A", "B"] key=id
        column
          button "Open" popovertarget="m" testId=id
          button "Details" commandfor="sheet" command="show-modal" testId=`show-${id}`
          if id == "B"
            dialog id="sheet" testId="sheet-B"
              text "B"
          column id="m" popover="auto" testId=`menu-${id}`
            button "Done" commandfor="m" command="hide-popover" testId=`done-${id}`
"#,
    );
    let a = host.node("show-A");
    let b = host.node("show-B");
    let sheet = host.node("sheet-B");
    assert_eq!(host.scene.row::<Invocation>(a).unwrap().0.target, sheet);
    assert_eq!(host.scene.row::<Invocation>(b).unwrap().0.target, sheet);
    for (row, done, menu) in [("A", "done-A", "menu-A"), ("B", "done-B", "menu-B")] {
        let target = host.node(menu);
        for name in [row, done] {
            let button = host.node(name);
            assert_eq!(
                host.scene.row::<Invocation>(button).unwrap().0.target,
                target
            );
        }
    }
}

#[test]
fn a_press_opens_its_newly_mounted_target_once() {
    use exact_engine_api::{DialogAction, DialogCommands, Engine};
    for (button, target, action) in [
        #[cfg(exact_interest)]
        (
            r#"commandfor="m" command="show-modal" interestfor="tip""#,
            "dialog",
            DialogAction::ShowModal,
        ),
        (
            r#"commandfor="m" command="show-modal""#,
            "dialog",
            DialogAction::ShowModal,
        ),
        (
            r#"commandfor="m" command="show-modal""#,
            r#"dialog popover="manual""#,
            DialogAction::ShowModal,
        ),
        (
            r#"commandfor="m" command="toggle-popover""#,
            r#"column popover="auto""#,
            DialogAction::Show,
        ),
        (
            r#"popovertarget="m""#,
            r#"column popover="auto""#,
            DialogAction::Show,
        ),
    ] {
        // UIKit refuses a hint that no control names.
        let tip = if button.contains("interestfor") {
            r#"text "Help" id="tip" popover="hint""#
        } else {
            r#"text "Help""#
        };
        let mut host = presented(&format!(
            r#"component App
  state mounted = false
  action mount
    mounted = true
  view
    column
      button "Open" press=mount {button} testId="show"
      {tip}
      if mounted
        {target} id="m" testId="sheet"
          text "Item"
"#
        ));
        host.apply(&Op::Press("show"));
        host.apply(&Op::Take);
        let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
        assert_eq!(commands.len(), 1, "{button} on {target}");
        assert_eq!(commands[0].target, host.node("sheet"));
        assert_eq!(commands[0].action, action);
        if action == DialogAction::Show {
            assert_eq!(
                commands[0].popover.unwrap().source.unwrap().0,
                host.node("show")
            );
        }
        host.apply(&Op::Press("show"));
        assert!(host.engine.take_revision().unwrap().is_none());
    }
}

#[test]
fn unique_dialog_ids_work_across_rows() {
    let mut host = presented(
        r#"component App:
  view:
    main:
      list:
        for i in ["A","B"] key=i:
          row:
            button i commandfor="B" command="show-modal" testId=i
            dialog id=i testId=`dialog-${i}`:
              button `One${i}` commandfor=i command="close"
"#,
    );
    let button = host.node("A");
    let target = host.node("dialog-B");
    assert_eq!(
        host.scene.row::<Invocation>(button).unwrap().0.target,
        target
    );
}

#[test]
fn outside_buttons_resolve_repeated_ids_in_tree_order() {
    for (button, target) in [
        (r#"commandfor="m" command="show-modal""#, "dialog"),
        (r#"popovertarget="m""#, r#"column popover="auto""#),
    ] {
        let mut host = presented(&format!(
            r#"component App:
  view:
    main:
      button "Go" {button} testId="go"
      list:
        for i in ["A","B"] key=i:
          row:
            {target} id="m" testId=i:
              text `One${{i}}`
"#
        ));
        let go = host.node("go");
        let first = host.node("A");
        assert_eq!(host.scene.row::<Invocation>(go).unwrap().0.target, first);
    }
}

#[test]
fn an_alert_cancel_with_a_press_keeps_the_cancel_style() {
    let mut host = presented(
        r#"component App:
  state answer = ""
  action leave:
    answer = "Cancelled"
  action save:
    answer = "Saved"
  view:
    dialog id="edit" role="alertdialog" aria-label="Rename":
      input aria-label="Name"
      button "Save" press=save commandfor="edit" command="close" testId="save"
      button "Keep name" press=leave -exact-button-role="cancel" commandfor="edit" command="close" testId="keep"
"#,
    );
    for (name, style) in [("save", 0), ("keep", 1)] {
        let node = host.node(name);
        let part = host.scene.row::<exact_scene::DialogPart>(node).unwrap().0;
        assert_eq!((part.part, part.style), (4, style));
    }
}

#[test]
fn the_default_action_keeps_its_alert_style() {
    let mut host = presented(
        r#"component App:
  state deleted = false
  action remove:
    deleted = true
  view:
    dialog id="discard" role="alertdialog":
      text "Discard edits?"
      button "Delete" press=remove destructive=true commandfor="discard" command="close" testId="delete"
      button "Keep Editing" commandfor="discard" command="close" testId="keep" -exact-return-presses="default"
"#,
    );
    for (name, expected) in [("delete", (2, 0)), ("keep", (1, 1))] {
        let node = host.node(name);
        let part = host.scene.row::<exact_scene::DialogPart>(node).unwrap().0;
        assert_eq!((part.style, part.preferred), expected);
    }
}

#[test]
fn a_styled_button_stays_an_action_of_its_alert() {
    const STYLE: &str =
        " padding=\"8px 14px\" border-radius=11 border-width=0 background-color=\"#e3ece8\"";
    for (root, close) in [
        ("dialog", "commandfor=\"ask\" command=\"close\""),
        (
            "column popover=\"auto\"",
            "popovertarget=\"ask\" popovertargetaction=\"hide\"",
        ),
    ] {
        for style in ["", STYLE] {
            let mut host = presented(&format!(
                r#"component App:
  state deleted = false
  action remove:
    deleted = true
  view:
    column:
      {root} id="ask" testId="ask" role="alertdialog" aria-label="Delete the note?":
        text "This can't be undone." testId="message"
        button "Delete" press=remove destructive=true {close} testId="delete"{style}
        button "Cancel" {close} testId="cancel"{style}
"#
            ));
            let ask = host.node("ask");
            let row = |part: &exact_scene::DialogPart| (part.owner, part.part, part.style);
            for (name, expected) in [("delete", (ask, 4, 2)), ("cancel", (ask, 4, 1))] {
                let node = host.node(name);
                let part = host.scene.row::<exact_scene::DialogPart>(node).unwrap().0;
                assert_eq!(row(&part), expected, "{root}{style}");
            }
            // The words of a button are no part of the message.
            for (part, _) in host.scene.rows::<exact_scene::DialogPart>().values() {
                let text = host.scene.row::<exact_scene::Text>(part.node);
                let word = text.is_some_and(|(_, s)| s == "Delete" || s == "Cancel");
                assert!(part.part != 2 || !word, "{root}{style}");
            }
        }
    }
}

#[test]
fn close_on_a_popover_is_not_a_cancel_button() {
    let mut host = presented(
        r#"component App:
  view:
    main:
      button "Go" popovertarget="m"
      column id="m" popover="auto":
        button "Done" commandfor="m" command="close" testId="done"
"#,
    );
    let done = host.node("done");
    assert_eq!(
        host.scene
            .row::<exact_scene::DialogPart>(done)
            .unwrap()
            .0
            .style,
        0
    );
}

#[test]
fn an_alert_popover_accepts_a_modal_command() {
    let mut host = presented(
        r#"component App:
  view:
    main:
      button "Open" commandfor="m" command="show-modal" testId="open"
      column id="m" role="alertdialog" popover="auto" aria-label="Notice" testId="alert":
        text "Update complete"
        button "OK" popovertarget="m" popovertargetaction="hide" testId="ok" -exact-return-presses="default"
"#,
    );
    let open = host.node("open");
    let alert = host.node("alert");
    assert_eq!(host.scene.row::<Invocation>(open).unwrap().0.target, alert);
    let ok = host.node("ok");
    let part = host.scene.row::<exact_scene::DialogPart>(ok).unwrap().0;
    assert_eq!((part.style, part.preferred), (1, 1));
}

#[test]
fn commands_require_the_right_target_kind_on_mount_and_afterwards() {
    use exact_engine_api::DialogCommands;
    let menu = if cfg!(any(exact_host_appkit, exact_android_canvas)) {
        r#"column popover="auto" role="menu""#
    } else {
        r#"column popover="auto""#
    };
    for (command, target) in [
        ("show-modal", menu),
        ("show-modal", r#"column role="alertdialog""#),
        ("close", menu),
        ("request-close", menu),
        ("show-popover", "dialog"),
        ("toggle-popover", "dialog"),
        ("hide-popover", "dialog"),
    ] {
        let mut host = presented(&format!(
            r#"component App:
  state on = false
  action mount:
    on = true
  view:
    main:
      button "Mount" press=mount commandfor="m" command="{command}" testId="mount"
      button "Go" commandfor="m" command="{command}" testId="go"
      if on:
        {target} id="m":
          text "Content"
"#
        ));
        assert!(host.apply(&Op::Press("mount")).contains("Accepted"));
        assert!(host.apply(&Op::Take).starts_with("taken"));
        let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
        assert!(commands.is_empty(), "{command} on {target}: {commands:?}");
        let go = host.node("go");
        assert!(host.scene.row::<Invocation>(go).is_none(), "{command}");
        assert!(host.apply(&Op::Press("go")).contains("Accepted"));
    }
}

#[test]
#[cfg(exact_interest)]
fn interestfor_keeps_the_component_and_branch_of_the_button() {
    let mut host = presented(include_str!("../tests/fixtures/interest-copies.contract"));
    for name in ["First", "Second", "Third", "Fourth"] {
        let button = host.node(name);
        let tip = host.node(&format!("tip{name}"));
        assert_eq!(
            host.scene.row::<Invocation>(button).unwrap().0.interest,
            tip,
            "{name}"
        );
    }
}

#[test]
#[cfg(exact_invokers)]
fn element_actions_follow_the_buttons_that_are_mounted() {
    use exact_scene::AccessActions;
    let mut host = presented(
        r#"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column:
      Row(name="first", step=step)
      Row(name="second", step=step)
      for name in ["third", "fourth"] key=name:
        Row(name=name, step=(name == "third" ? 0 : step))
      button "Next" press=next testId="next"
component Row(name: string, step: number):
  state plays = 0
  action play:
    plays = plays + 1
  view:
    column:
      text name width="100%" aria-actions="listen share" testId=name
      if step == 0:
        button "Listen" id="listen" press=play testId=`listen-${name}`
      elif step == 2:
        button "Listen" id="listen" press=play testId=`again-${name}`
      button "Share" id="share" press=play testId=`share-${name}`
"#,
    );
    let mut heard = BTreeSet::new();
    for (listen, width) in [(Some("listen"), 460.), (None, 440.), (Some("again"), 420.)] {
        // A layout change alone keeps the rows.
        host.apply(&Op::Resize(width));
        assert!(host.apply(&Op::Present).starts_with("taken"));
        for name in ["first", "second", "third", "fourth"] {
            // The third row keeps the button that the fourth loses.
            let listen = if name == "third" {
                Some("listen")
            } else {
                listen
            };
            let owner = host.node(name);
            let share = host.node(&format!("share-{name}"));
            let button = listen.map(|listen| host.node(&format!("{listen}-{name}")));
            let expected = button
                .into_iter()
                .chain([share])
                .map(|node| node.to_string());
            let (_, targets) = host.scene.row::<AccessActions>(owner).unwrap();
            assert_eq!(
                *targets,
                expected.collect::<Vec<_>>().join(" "),
                "{name} {listen:?}"
            );
            heard.extend(button);
        }
        host.apply(&Op::Press("next"));
        host.apply(&Op::Present);
    }
    assert_eq!(heard.len(), 7, "a remounted button is another node");
}

#[test]
#[cfg(exact_invokers)]
fn element_details_follow_the_list_of_their_row() {
    use exact_scene::{state, AccessDetails, Authored};
    let mut host = presented(
        r#"component App:
  state old = false
  state years = [2026]
  action more:
    years = [2025, 2026]
    old = true
  action change:
    years = [2026, 2024]
  view:
    column:
      button "More" press=more testId="more"
      button "Change" press=change testId="change"
      for word in ["cat", "dog"] key=word:
        column role="group" a11y-merge=true aria-details="history" testId=word:
          text word
          if word == "cat" || old:
            dl id="history" data-word=word testId=`list-${word}`:
              dt testId=`seen-${word}`:
                text "Seen"
              dt testId=`read-${word}`:
                text "Read"
              dd testId=`times-${word}`:
                text "Twice"
              for year in years key=year:
                row:
                  dt testId=`${word}-${year}`:
                    text `${year}`
                  dd testId=`${word}-in-${year}`:
                    text "Once"
"#,
    );
    let check = |host: &mut Host, word: &str, years: &[u32]| {
        let mut node = |name: String| host.node(&name);
        let mut items = vec![format!(
            "{},{}:{}",
            node(format!("seen-{word}")),
            node(format!("read-{word}")),
            node(format!("times-{word}"))
        )];
        for year in years {
            let (term, about) = (format!("{word}-{year}"), format!("{word}-in-{year}"));
            items.push(format!("{}:{}", node(term), node(about)));
        }
        let (card, list) = (node(word.into()), node(format!("list-{word}")));
        // The list remains a named target. Its data column needs no dialog part.
        let dialogs = &host.engine.view.last.as_ref().unwrap().dialogs;
        assert_eq!(dialogs.ids[&list], "history");
        assert!(!dialogs.parts.contains_key(&list));
        let (_, details) = host.scene.row::<AccessDetails>(card).unwrap();
        assert_eq!(*details, items.join(" "), "{word}");
        assert_eq!(host.scene.name(card).unwrap(), word);
        let (list, _) = host.scene.row::<Authored>(list).unwrap();
        assert_ne!(
            list.state & state::HIDDEN,
            0,
            "a reader reaches the list as well"
        );
    };
    check(&mut host, "cat", &[2026]);
    let dog = host.node("dog");
    assert!(host.scene.row::<AccessDetails>(dog).is_none());
    host.apply(&Op::Press("more"));
    host.apply(&Op::Present);
    for word in ["cat", "dog"] {
        check(&mut host, word, &[2025, 2026]);
    }
    host.apply(&Op::Press("change"));
    host.apply(&Op::Present);
    for word in ["cat", "dog"] {
        check(&mut host, word, &[2026, 2024]);
    }
}

#[test]
#[cfg(exact_invokers)]
fn a_merged_element_hides_only_the_list_that_it_offers() {
    use exact_scene::{state, AccessDetails, Authored};
    let mut host = presented(
        r#"component App:
  state away = false
  action turn:
    away = !away
  view:
    column role="group" a11y-merge=true aria-details="history" testId="card":
      text "Cat"
      button "Turn" press=turn testId="turn"
      dl id="history" aria-hidden=away testId="list":
        dt testId="term":
          text "Seen"
        dd testId="value":
          text "Twice"
      Note()
component Note:
  view:
    dl id="history" testId="other":
      dt:
        text "Note"
      dd:
        text "Mine"
"#,
    );
    for turn in 0..3 {
        for (list, hidden) in [("list", true), ("other", false)] {
            let node = host.node(list);
            let state = host.scene.row::<Authored>(node).map_or(0, |(a, _)| a.state);
            assert_eq!(state & state::HIDDEN != 0, hidden, "{list} {turn}");
        }
        host.apply(&Op::Press("turn"));
        host.apply(&Op::Present);
    }
    let (card, term, value) = (host.node("card"), host.node("term"), host.node("value"));
    let (_, details) = host.scene.row::<AccessDetails>(card).unwrap();
    assert_eq!(*details, format!("{term}:{value}"));
}

#[test]
fn only_modal_dialogs_interrupt_inert_inheritance() {
    use exact_engine_api::DialogCommands;
    let mut host = presented(
        r#"component App:
  state locked = false
  action lock:
    locked = true
  view:
    column inert=locked:
      button "Behind" press=lock testId="behind"
      dialog id="editor" testId="editor":
        button "Lock" press=lock testId="lock"
        column inert=true:
          button "Disabled" press=lock testId="disabled"
      dialog id="blocked" inert=true:
        button "Blocked" press=lock testId="blocked"
      column id="menu" popover="manual":
        button "Item" press=lock testId="item"
"#,
    );
    let editor = host.node("editor");
    host.engine.set_presented_dialogs(&[editor]);
    host.apply(&Op::Press("lock"));
    assert!(host.apply(&Op::Present).starts_with("taken"));
    let order = host.scene.reading_order();
    for name in ["editor", "lock", "behind", "disabled", "blocked", "item"] {
        let node = host.node(name);
        let live = matches!(name, "editor" | "lock");
        assert_eq!(!host.scene.inert(node), live, "{name}");
        assert_eq!(order.contains(&node), live, "{name}");
    }
}

#[cfg(all(exact_host_appkit, debug_assertions))]
#[test]
fn resizing_a_window_keeps_dialog_rows_in_place() {
    let mut host = presented(&format!(
        r#"component App:
  view:
    column width=600 height=1200:
      column id="menu" popover="auto" testId="menu" width=100%:
        text "Draft"
        button "Close" popovertarget="menu" popovertargetaction="hide"
      dialog id="settings" testId="settings" width=100%:
        text "Settings"
{}
"#,
        "      text \"retained\"\n".repeat(32)
    ));
    let [menu, settings] = ["menu", "settings"].map(|id| host.node(id));
    let before = host.engine.table_work().unwrap();
    host.apply(&Op::Resize(460.));
    assert!(host.apply(&Op::Present).starts_with("taken"));
    let after = host.engine.table_work().unwrap();
    for node in [menu, settings] {
        assert_eq!(host.scene.item(node).unwrap().node.width, 460.);
    }
    let bytes = after.bytes_copied - before.bytes_copied;
    assert_eq!(after.sites_projected - before.sites_projected, 5);
    crate::work_tests::in_place_equals_rebuild(&mut host.engine);
    assert_eq!(bytes, 4 * 4, "only the four child numbers move");
}

#[cfg(all(exact_host_appkit, debug_assertions))]
#[test]
fn a_reverted_action_survives_a_late_popover_target() {
    use exact_engine_api::Engine;
    let mut host = presented(
        r#"component App:
  state hide = false
  state named = false
  action turn:
    hide = !hide
  action name:
    named = true
  view:
    column:
      button "Open" testId="open" popovertarget="menu" popovertargetaction=(hide ? "hide" : "show")
      column id=(named ? "menu" : "other") popover="auto":
        text "Options"
"#,
    );
    for _ in 0..2 {
        host.engine.act_by_name("turn", &[]).unwrap();
        assert!(host.engine.take_revision().unwrap().is_none());
    }
    host.engine.act_by_name("name", &[]).unwrap();
    assert!(host.apply(&Op::Present).starts_with("taken"));
    let node = host.node("open");
    assert_eq!(
        host.scene.row::<Invocation>(node).unwrap().0.command,
        exact_scene::native_command("show-popover").unwrap()
    );
}

#[cfg(all(exact_host_appkit, debug_assertions))]
#[test]
fn a_dialog_command_settles_an_action_whose_popover_comes_later() {
    use exact_engine_api::Engine;
    let mut host = presented(
        r#"component App:
  state hide = false
  state named = false
  action turn:
    hide = true
    showModal("note")
  action name:
    named = true
  view:
    column:
      button "Open" testId="open" popovertarget="menu" popovertargetaction=(hide ? "hide" : "show")
      column id=(named ? "menu" : "other") popover="auto":
        text "Options"
      dialog id="note":
        text "Note"
"#,
    );
    host.engine.select_dialog_commands().unwrap();
    for action in ["turn", "name"] {
        host.engine.act_by_name(action, &[]).unwrap();
        assert!(host.apply(&Op::Present).starts_with("taken"));
    }
    let node = host.node("open");
    assert_eq!(
        host.scene.row::<Invocation>(node).unwrap().0.command,
        exact_scene::native_command("hide-popover").unwrap()
    );
}

#[cfg(all(exact_host_appkit, debug_assertions))]
#[test]
fn dialog_edits_match_a_full_projection_across_refused_and_delayed_revisions() {
    use exact_engine_api::{Engine, Verdict};
    use exact_scene::Acknowledgement;

    const FLIPS: u32 = 20;
    let states: String = (0..FLIPS)
        .map(|i| {
            format!(
                "  state s{i} = {}\n  action f{i}\n    s{i} = !s{i}\n",
                i % 2 == 0
            )
        })
        .collect();
    let source = format!(
        r#"component App
{states}  state rows = ["a", "b", "c"]
  state aimed = 0
  action turn
    rows = rows.slice(1).concat(rows.slice(0, 1))
  action drop
    rows = rows.length > 2 ? rows.slice(1) : ["c", "a", "b"]
  action aim
    aimed = aimed + 1
  view
    column width=600 height=400
      button popovertarget=(s0 ? "menu-a" : "menu-b") popovertargetaction=(s1 ? "hide" : "show")
        text "First"
      button popovertarget="menu-a" width=(s2 ? 80 : 60)
        text (s2 ? "One" : "Two")
      column width=(s3 ? 260 : 0) inert=(!s3)
        column id="menu-a" popover="auto" width=(s5 ? 220 : 180) aria-label=(s6 ? "Label" : "")
          text (s7 ? "Draft" : "")
          text (s4 ? "Body" : "Other body") width=(s5 ? 90 : 70)
          button popovertarget="menu-a" popovertargetaction=(s8 ? "hide" : "show") disabled=s14
            text "Close"
      column id=(s9 ? "menu-b" : "menu-c") popover="auto" contextmenu=aim contextPopover=(s10 ? "menu-a" : "menu-b") position="relative" z-index=(s12 ? 2 : 1)
        text (s13 ? "Beta" : "Gamma")
      list virtualized=true width=200 height=60 testId="list"
        for i in range(60) key=i
          row height=20
            button popovertarget=`q-${{i}}` width=(s2 ? 30 : 40)
              text `Row ${{i}}`
            column id=`q-${{i}}` popover="auto" width=(s5 ? 60 : 50)
              text (s18 ? `In ${{i}}` : "In")
      dialog id="help" closedby=(s14 ? "any" : "closerequest") role=(s11 ? "alertdialog" : "") width=(s5 ? 420 : 380) aria-label=(s15 ? "Help" : "")
        text (s16 ? "Title" : "")
        text (s4 ? "Help body" : "Help text")
        column id="inner" popover="auto" width=(s13 ? 100 : 140)
          text (s7 ? "Inner" : "Nested")
        button command="close" commandfor="help" width=(s8 ? 50 : 40)
          text (s6 ? "Done" : "OK")
      if s1
        row anchor-name="--field"
          text "Page field"
      if s17
        column id="late" popover="auto" position-anchor="--field" width=(s2 ? 120 : 110)
          text (s18 ? "Late" : "Later")
          button popovertarget="late" popovertargetaction="hide"
            text "X"
      button popovertarget="late"
        text "Open late"
      for r in rows key=r
        row height=(s19 ? 20 : 30)
          button popovertarget=`p-${{r}}` contextmenu=aim contextPopover=(s10 ? `p-${{r}}` : "menu-a")
            text r
          if s9
            row anchor-name="--field" height=10
              text "Field"
          column id=`p-${{r}}` popover="auto" position-anchor="--field" width=(s2 ? 60 : 50)
            text (s18 ? r : `${{r}}!`)
{}
"#,
        "      text \"retained\"\n".repeat(32)
    );
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e}"));
    for seed in 0..60u64 {
        let mut at = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut roll = |n: u64| {
            at = at
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (at >> 33) % n
        };
        let mut host = Host::new(&plan);
        host.apply(&Op::Open("/"));
        assert!(host.apply(&Op::Present).starts_with("taken"));
        let mut trail = Vec::new();
        for _ in 0..14 {
            let mut names = Vec::new();
            for _ in 0..=roll(3) {
                let name = match roll(u64::from(FLIPS) + 2) {
                    20 => "turn".to_owned(),
                    21 => "drop".to_owned(),
                    i => format!("f{i}"),
                };
                host.engine.act_by_name(&name, &[]).unwrap();
                names.push(name);
            }
            if roll(8) == 0 {
                names.push("scroll".to_owned());
                host.apply(&Op::Scroll("list"));
            }
            // 0: the next revision joins these changes. 1: the host refuses this one.
            let fate = roll(6);
            trail.push((names, fate));
            if fate == 0 {
                continue;
            }
            if fate == 1 {
                if let Some(revision) = host.engine.take_revision().unwrap() {
                    let h = revision.header;
                    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
                    assert_eq!(host.engine.refuse(ack), Verdict::Accepted);
                }
                continue;
            }
            // 2: more changes come while the host holds this revision.
            if fate == 2 {
                host.apply(&Op::Take);
                let more = format!("f{}", roll(u64::from(FLIPS)));
                host.engine.act_by_name(&more, &[]).unwrap();
                trail.push((vec![more], fate));
                if let Some(held) = host.last.take() {
                    assert!(host.engine.take_revision().unwrap().is_none());
                    assert_eq!(host.engine.acknowledge(held), Verdict::Accepted);
                }
            }
            host.apply(&Op::Present);
            crate::work_tests::in_place_equals_rebuild(&mut host.engine);
            assert_eq!(
                host.scene.tables(),
                host.engine.view.last.as_ref().unwrap().tables,
                "seed {seed} {trail:?}"
            );
        }
    }
}

#[cfg(exact_popover_side)]
#[test]
fn logical_area_tracks_the_containing_direction() {
    let mut host = presented(
        r#"component App:
  state rtl = false
  action turn:
    rtl = !rtl
  view:
    column direction=(rtl ? "rtl" : "ltr"):
      button "Open" direction="ltr" popovertarget="panel"
      column id="panel" testId="panel" popover="auto" position-area="inline-end" direction="ltr":
        button "Turn" direction="ltr" testId="turn" press=turn
"#,
    );
    let id = host.node("panel");
    for side in [4, 3, 4] {
        assert_eq!(
            host.scene.row::<exact_scene::Dialog>(id).unwrap().0.side,
            side
        );
        host.apply(&Op::Press("turn"));
        host.apply(&Op::Present);
    }
}

#[cfg(exact_popover_anchor)]
fn anchor(host: &mut Host, popover: &str) -> Option<u32> {
    let id = host.node(popover);
    let part = host.scene.row::<exact_scene::DialogPart>(id)?;
    assert_eq!(part.0.part, 5);
    Some(part.0.owner)
}

#[cfg(exact_popover_anchor)]
#[test]
fn a_popover_stands_at_the_named_box_of_its_own_row_or_of_a_row_around_it() {
    let mut host = presented(
        r#"component App:
  state away = false
  state more = false
  action leave:
    away = true
  action grow:
    more = !more
  view:
    column:
      row anchor-name="--page" testId="page":
        button "Open" popovertarget="free"
      column id="free" testId="free" popover="auto" position-anchor="--field":
        text "No field stands outside the rows"
      for id in ["A", "B"] key=id:
        column:
          if !(away && id == "A"):
            row anchor-name="--field" testId=`field-${id}`:
              text id
          if more && id == "B":
            row anchor-name="--field" testId="last":
              text "Later in the tree"
          button "Choose" popovertarget="m"
          column id="m" testId=`panel-${id}` popover="auto" position-anchor="--field":
            text "Hidden with its popover" anchor-name="--field"
          for part in ["x"] key=part:
            column:
              button "Inner" popovertarget="n"
              column id="n" testId=`inner-${id}` popover="auto" position-anchor="--field":
                text "Around it"
              column id="o" testId=`outer-${id}` popover="auto" position-anchor="--page":
                text "Outside"
"#,
    );
    let page = host.node("page");
    #[cfg(exact_host_appkit)]
    {
        // A placement can depend on the name alone, outside any dialog.
        let dialogs = &host.engine.view.last.as_ref().unwrap().dialogs;
        let changed = DialogEntry {
            root: None,
            id: None,
            part: None,
            names: None,
        };
        assert!(!dialogs.keeps_dialog(&host.scene, page, &changed));
    }
    let [a, b] = ["field-A", "field-B"].map(|n| host.node(n));
    let anchors = |host: &mut Host| {
        [
            "panel-A", "inner-A", "panel-B", "inner-B", "outer-A", "free",
        ]
        .map(|p| anchor(host, p))
    };
    let first = [Some(a), Some(a), Some(b), Some(b), Some(page), None];
    assert_eq!(anchors(&mut host), first);

    host.engine.act_by_name("grow", &[]).unwrap();
    host.apply(&Op::Present);
    let last = Some(host.node("last"));
    assert_eq!(anchors(&mut host)[2..4], [last, last]);
    host.engine.act_by_name("grow", &[]).unwrap();
    host.apply(&Op::Present);
    assert_eq!(anchors(&mut host), first);

    host.engine.act_by_name("leave", &[]).unwrap();
    host.apply(&Op::Present);
    assert_eq!(anchors(&mut host)[..4], [None, None, Some(b), Some(b)]);
    crate::work_tests::in_place_equals_rebuild(&mut host.engine);
}

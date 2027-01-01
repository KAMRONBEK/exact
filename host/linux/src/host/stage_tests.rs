use super::*;

#[test]
fn seeded_image_result_must_match_the_mounted_source() {
    let plan = contract::compile(
        r#"component App:
  state status = "waiting"
  action loaded:
    status = "ready"
  action failed(reason: string):
    status = reason
  view:
    column:
      image "assets/current.png" width=40 height=20 load=loaded error=failed
      text status testId="status"
"#,
    )
    .unwrap();
    let mut host: Host = Host::boot_product(
        plan,
        "/",
        (),
        (),
        (360, 240),
        exact_linux_api::desktop_links(),
    )
    .unwrap();
    host.frame().unwrap();
    let row = host.engine.image_and_vector_rows().unwrap().0.remove(0);
    assert!(row.observes_result);
    let generation = host.engine.node_generation(row.node).unwrap();
    let mut stale = row.clone();
    stale.source = "assets/old.png".into();
    host.engine
        .terminal_image_result(&stale, generation, Ok((40., 20.)))
        .unwrap();
    host.engine
        .terminal_image_result(&row, generation.wrapping_add(1), Err("error"))
        .unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("waiting"));
    host.engine
        .terminal_image_result(&row, generation, Err("error"))
        .unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("error"));
}

// A field posts its whole value on each edit, even before the next frame.
#[test]
fn edits_keep_only_the_last_turn_while_a_frame_waits() {
    use exact_engine_api::Engine;
    let source = r#"component App
  state name = ""
  action rename(v: string)
    name = v
  view
    column
      input value=name input=rename testId="name" aria-label="Name"
      text name testId="shown"
"#;
    let mut host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (250, 200)).unwrap();
    host.frame().unwrap();
    let field = host.find("name").unwrap();
    for text in ["A", "A🦊", "A🦊B", "A🦊"] {
        let before = host.engine.next_turn_index();
        host.enter(field, text.into()).unwrap();
        assert!(host.engine.next_turn_index() > before);
        assert_eq!(host.engine.turns(0).len(), 1);
        assert_eq!(host.field_text(field), text);
    }
    assert_eq!(host.text("shown").as_deref(), Some("A"));
    host.frame().unwrap();
    assert_eq!(host.text("shown").as_deref(), Some("A🦊"));
}

#[test]
fn split_hidden_column_does_not_paint_or_take_clicks_in_the_hinge() {
    let source = r##"routes nav:
  home "/" split Left width=240:
    middle "/mid" split Mid width=300:
      right "/mid/right" Right
component App:
  view:
    main width="100%" height="100%":
      outlet
component Left:
  action open:
    nav = push(nav, "/mid")
  view:
    column position="absolute" inset=0 background-color="#aa2200":
      scroll width="100%" height=120:
        button "Left" testId="left" press=open width="100%" height=44
        text "More" height=240
component Mid:
  view:
    column position="absolute" inset=0 background-color="#003399"
component Right:
  view:
    column position="absolute" inset=0 background-color="#00aa00"
"##;
    let plan = contract::compile(source).unwrap();
    let mut host = Host::boot(plan, "/mid/right", (), (), (1024, 200)).unwrap();
    host.frame().unwrap();
    host.engine.set_fold_geometry(true, 480, 32);
    host.settle().unwrap();
    let frame = host.frame().unwrap();
    assert_eq!(frame.pixel(500, 150), Some(0xffffffff));
    assert_eq!(frame.pixel(479, 150), Some(0xff003399));
    assert_eq!(frame.pixel(512, 150), Some(0xff00aa00));
    host.pointer_down(500., 20.).unwrap();
    assert_eq!(host.focus(), None);
    host.pointer_up(500., 20.).unwrap();
    host.frame().unwrap();
    assert_eq!(host.url(), "/mid/right");

    let left = host.find("left").unwrap();
    host.stroke("Tab", Default::default(), false).unwrap();
    host.frame().unwrap();
    assert_eq!(host.focus(), None);
    assert!(!host.snapshot().reading_order().contains(&left));
    assert!(host.presented().unwrap().scrollers.is_empty());
    host.wheel(500., 80., 30.).unwrap();
    host.frame().unwrap();

    host.engine.set_fold_geometry(false, 0, 0);
    host.settle().unwrap();
    assert_eq!(host.frame().unwrap().pixel(100, 150), Some(0xffaa2200));
    assert_eq!(host.presented().unwrap().scrollers[0].offset, 0.);
    assert!(host.snapshot().reading_order().contains(&left));
    host.stroke("Tab", Default::default(), false).unwrap();
    assert_eq!(host.focus(), Some(left));

    // Removing the hinge and collapsing in one frame leaves the detail on top.
    host.engine.set_fold_geometry(true, 480, 32);
    host.settle().unwrap();
    host.frame().unwrap();
    host.engine.set_fold_geometry(false, 0, 0);
    host.resize((599, 200)).unwrap();
    assert_eq!(host.frame().unwrap().pixel(100, 150), Some(0xff00aa00));
    assert!(host.snapshot().inert(left));
}

#[cfg(feature = "list-seek")]
#[test]
fn seeded_measured_seek_retires_when_the_reader_moves() {
    let plan = contract::compile(
        r#"component Feed:
  view:
    column:
      button "Exit" id="exit" height=32
      list id="feed" virtualized=true estimated-item-height=40 width=200 height=120:
        for row in [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20] key=`item-${row}`:
          button `Row ${row}` id=`item-${row}` height=40
"#,
    )
    .unwrap();
    let mut host = Host::boot(plan, "/", (), (), (240, 240)).unwrap();
    host.frame().unwrap();
    let feed = host.find("feed").unwrap();
    let args = [
        Value::str("feed"),
        Value::str("item-18"),
        Value::str("start"),
        Value::Option(None),
        Value::Option(None),
        Value::Option(None),
        Value::Number(0.),
    ];
    let mut nearby = args.clone();
    nearby[1] = Value::str("item-2");
    let row = host.find("item-2").unwrap();
    let (lo, hi) = host.scroll_quiet_interval(feed).unwrap();
    assert!((lo..hi).contains(&40.));
    host.command("scrollIntoView", &nearby);
    host.command("focus", &nearby[1..2]);
    host.apply_aims();
    assert_eq!(host.offset(feed), 40.);
    assert_eq!(host.focus(), Some(row));
    assert!(host.aimed.is_empty());
    host.set_focus(None);

    let reveal = |host: &mut Host, id: &str| {
        assert!(host.find("item-18").is_none());
        host.command("scrollIntoView", &args);
        host.command("focus", &[Value::str(id)]);
        host.apply_aims();
    };
    reveal(&mut host, "item-18");
    assert_eq!(host.offset(feed), 680.);
    assert_eq!(host.aimed.len(), 1);
    host.user_scroll(feed, 120., 680.);
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.offset(feed), 120.);
    assert!(host.aimed.is_empty());
    assert!(host.focus().is_none());

    let exit = host.find("exit").unwrap();
    for (id, other_focus) in [("item-19", None), ("item-18", Some(exit))] {
        reveal(&mut host, id);
        host.set_focus(other_focus);
        host.settle().unwrap();
        host.frame().unwrap();
        assert!(host.find(id).is_some());
        assert_eq!(host.focus(), other_focus);
        host.user_scroll(feed, 0., 680.);
        host.settle().unwrap();
        host.frame().unwrap();
    }
    reveal(&mut host, "item-18");
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.focus(), Some(host.find("item-18").unwrap()));
    assert!(host.aimed.is_empty());
}

#[test]
fn undimmed_sheet_keeps_the_blocking_route_below_it() {
    let source = r#"routes nav:
  home "/" Home:
    edit "/edit" modal Edit:
      find "/edit/find" modal detents="100 large" undimmed="100" Find
component App:
  view:
    column width="100%" height="100%":
      main flex=1:
        outlet
      button "Side" testId="side" height=40
component Home:
  view:
    button "Home" testId="home"
component Edit:
  view:
    button "Edit" testId="edit"
component Find:
  view:
    column testId="find-page":
      button "Find" testId="find"
"#;
    let plan = contract::compile(source).unwrap();
    let mut host = Host::boot(plan, "/edit/find", (), (), (300, 200)).unwrap();
    host.frame().unwrap();
    let (root, visit) = {
        let entries = host.snapshot().entries();
        let (top, _) = entries.last().unwrap();
        (top.node, top.visit)
    };
    let owner = exact_engine_api::ContentOwnerId {
        node: root,
        generation: host.engine.node_generation(root).unwrap(),
    };
    host.engine.set_sheet_interaction(visit, owner, true);
    host.settle().unwrap();
    host.frame().unwrap();
    assert!(host.snapshot().entries().last().unwrap().0.presenter_live());
    let inert = ["home", "side", "edit", "find"].map(|id| host.inert(host.find(id).unwrap()));
    assert_eq!(inert, [true, true, false, false]);
}

#[test]
fn modal_route_blocks_the_page_below_before_its_node_mounts() {
    let source = r#"routes nav:
  home "/" Page:
    edit "/edit" modal Page
component App:
  state signedIn = true
  state ready = false
  action show:
    ready = true
  view:
    column width="100%" height="100%":
      if signedIn:
        for entry in stack(nav) key=entry.id:
          if entry.name == "home" || ready:
            column navigationKey=`${entry.id}`:
              button "Load" press=show testId=entry.name height=40
      button "Side" testId="side" height=40
component Page:
  view:
    text "Page"
"#;
    let boot = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let mut host = Host::boot(plan, "/edit", (), (), (300, 200)).unwrap();
        host.frame().unwrap();
        host
    };
    let inert = |host: &Host, id| host.inert(host.find(id).unwrap());
    let mut host = boot(source);
    let entries = host.snapshot().entries();
    assert_eq!(entries.last().unwrap().0.node, 0);
    assert!(inert(&host, "home") && inert(&host, "side"));

    let home = host.find("home").unwrap();
    host.engine.post(Event::Press { node: home });
    host.settle().unwrap();
    host.frame().unwrap();
    assert!(!inert(&host, "edit") && inert(&host, "side"));

    // A gate that shows no page keeps its own controls.
    let host = boot(&source.replace("signedIn = true", "signedIn = false"));
    assert!(!inert(&host, "side"));
}

#[test]
fn the_page_takes_presses_again_once_an_open_dialog_is_gone() {
    let source = r#"component App:
  state kept = true
  state count = 0
  action drop:
    kept = false
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add testId="add"
      text `Count ${count}` testId="count"
      if kept:
        button "Open" commandfor="card" command="show-modal" testId="open"
        dialog id="card" width=200:
          button "Remove" press=drop testId="remove"
"#;
    let plan = contract::compile(source).unwrap();
    let mut host = Host::boot(plan, "/", (), (), (300, 200)).unwrap();
    host.frame().unwrap();
    for button in ["open", "remove", "add"] {
        host.press(host.find(button).unwrap()).unwrap();
        host.frame().unwrap();
    }
    assert!(host.companion.open_modals.is_empty());
    assert_eq!(host.text("count").as_deref(), Some("Count 1"));
}

#[test]
fn a_box_around_a_modal_route_stays_enabled_in_a_dialog_over_an_inert_page() {
    let source = r#"routes nav:
  home "/":
    edit "/edit" modal
component App:
  state locked = false
  action open:
    showModal("card")
  action edit:
    locked = true
    nav = push(nav, "/edit")
  view:
    column inert=locked testId="page":
      button "Open" press=open testId="open"
      dialog id="card" width=200:
        column testId="box":
          for entry in stack(nav) key=entry.id:
            column navigationKey=`${entry.id}`:
              button "Edit" press=edit testId=entry.name
"#;
    let plan = contract::compile(source).unwrap();
    let mut host = Host::boot(plan, "/", (), (), (300, 200)).unwrap();
    host.frame().unwrap();
    for button in ["open", "home"] {
        host.press(host.find(button).unwrap()).unwrap();
        host.frame().unwrap();
    }
    let holds = |id| {
        let node = host.find(id).unwrap();
        host.navigation
            .holds_modal(&host.snapshot, &host.companion, node)
    };
    assert!(holds("box"));
    assert!(!holds("page"), "the page is inert");
    assert!(!host.inert(host.find("edit").unwrap()));
}

fn actions_host(plan: exact_plan::Plan) -> Host {
    let links = exact_linux_api::desktop_links();
    let mut host = Host::boot_product(plan, "/", (), (), (300, 300), links).unwrap();
    host.frame().unwrap();
    host
}

#[test]
fn actions_move_a_scroller_and_read_where_it_is() {
    let source = include_str!("../../tests/desktop/scroll.contract");
    let plan = contract::compile(source).unwrap();
    let mut host = actions_host(plan);
    let press = |host: &mut Host, name: &str| {
        let controls = &host.presented().unwrap().controls;
        let named = |node: &u32| host.snapshot().content_name(*node).as_deref() == Some(name);
        let node = controls.iter().map(|c| c.node).find(named).unwrap();
        host.press(node).unwrap();
        host.frame().unwrap();
    };
    let shows = |host: &Host, text: &str| {
        let id = if text.starts_with("Saw") {
            "seen"
        } else {
            "heard"
        };
        assert_eq!(host.text(id).as_deref(), Some(text));
    };
    press(&mut host, "Look outer");
    shows(&host, "Saw 0,0 200x550 200x100");
    press(&mut host, "Grow");
    press(&mut host, "Look outer");
    shows(&host, "Saw 0,0 200x1050 200x100");
    press(&mut host, "Page");
    shows(&host, "Heard 0,120 200x1050 200x100");
    press(&mut host, "Look outer");
    shows(&host, "Saw 0,120 200x1050 200x100");
    press(&mut host, "Down");
    shows(&host, "Heard 0,320 200x1050 200x100");
    press(&mut host, "Page end");
    shows(&host, "Heard 0,950 200x1050 200x100");
    press(&mut host, "Up");
    shows(&host, "Heard 0,0 200x1050 200x100");
    press(&mut host, "Look inner");
    shows(&host, "Saw 0,0 200x400 200x50");
}

/// A screen under the open one stays mounted with the same ids.
#[test]
fn scroll_by_moves_the_page_in_front() {
    let plan = contract::compile(
        r#"
routes nav
  home "/"
    bare "/bare"
    item "/i/:id"
  notfound
component App
  state document = true
  action deeper
    nav = push(nav, path("item", "1"))
  action bare
    nav = push(nav, path("bare"))
  action down
    scrollBy(0, 40)
  action named
    scrollBy("feed", 0, 5)
  action unnamed(id: string)
    scrollBy(id, 0, 5)
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          button "Deeper" press=deeper testId=`deeper-${e.id}`
          scroll document=(e.name != "bare") id="feed" testId=`feed-${e.id}` height=100
            column height=500
"#,
    )
    .unwrap();
    let mut host = actions_host(plan);
    let mut act = |name: &str| {
        let empty = [Value::from("")];
        let args = if name == "unnamed" { &empty[..] } else { &[] };
        host.engine.act_by_name(name, args).unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        let nodes = host.companion.nodes.iter();
        let mut feeds: Vec<_> = nodes
            .filter(|(_, m)| m.id.as_deref() == Some("feed"))
            .map(|(&node, m)| (m.test_id.clone().unwrap(), host.offset(node)))
            .collect();
        feeds.sort_by(|a, b| a.0.cmp(&b.0));
        feeds.into_iter().map(|(_, at)| at).collect::<Vec<_>>()
    };
    assert_eq!(act("down"), [40.]);
    // An empty id names nothing.
    assert_eq!(act("unnamed"), [40.]);
    assert_eq!(act("deeper"), [40., 0.]);
    assert_eq!(act("down"), [40., 40.]);
    assert_eq!(act("named"), [40., 45.]);
    // This page has a scroller, but not one that is its own scroll.
    assert_eq!(act("bare"), [40., 45., 0.]);
    assert_eq!(act("down"), [40., 45., 0.]);
}

/// A page behind a dialog still moves, as in a browser.
#[test]
fn scroll_by_leaves_an_inert_or_covered_scroller() {
    let source = r#"
routes nav
  home "/"
    item "/item"
    edit "/edit" modal
component App
  state locked = false
  action lock
    locked = true
  action dialog
    showModal("card")
  action deeper
    nav = push(nav, "/item")
  action sheet
    nav = push(nav, "/edit")
  action page
    scrollBy(0, 40)
  action named
    scrollBy("feed", 0, 5)
  view
    column width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          if e.name == "home"
            column inert=locked
              scroll document id="feed" height=100
                column height=500
      dialog id="card" width=200
        text "Card"
"#;
    let moves = |before: &str| {
        let mut host = actions_host(contract::compile(source).unwrap());
        ["page", "named"].map(|name| {
            for action in [before, name] {
                host.engine.act_by_name(action, &[]).unwrap();
                host.settle().unwrap();
                host.frame().unwrap();
            }
            host.offset(host.find("feed").unwrap())
        })
    };
    assert_eq!(moves("dialog"), [40., 45.]);
    for behind in ["lock", "deeper", "sheet"] {
        assert_eq!(moves(behind), [0., 0.], "{behind}");
    }
}

#[test]
fn covered_ancestors_hide_fixed_and_dialog_controls() {
    let source = r#"component App:
  action show:
    showModal("card")
  view:
    column:
      column testId="group":
        button "Open" testId="open" press=show
        button "Fixed" testId="pinned" position="fixed" right=0 bottom=0
        dialog id="card" width=220:
          button "Confirm" testId="confirm"
"#;
    let mut host = actions_host(contract::compile(source).unwrap());
    let group = host.find("group").unwrap();
    for target in ["pinned", "confirm"] {
        let node = host.find(target).unwrap();
        assert!(host.stage().controls.iter().any(|c| c.node == node));
        host.navigation.hidden.insert(group);
        assert!(host.stage().controls.is_empty(), "{target}");
        host.navigation.hidden.remove(&group);
        if target == "pinned" {
            host.press(host.find("open").unwrap()).unwrap();
            host.frame().unwrap();
        }
    }
}

#[test]
fn what_the_page_does_not_show_is_apart_from_it() {
    let source = r#"component App:
  action show:
    showModal("card")
  view:
    column:
      button "Notes" testId="placed" -exact-menu="status" popovertarget="tools"
      column id="tools" testId="tools" popover="auto" role="menu":
        button "Mute" press=show
      button "More" testId="more" popovertarget="list"
      column id="list" testId="list" popover="auto" role="menu":
        button "Open" press=show
      dialog id="card" testId="card" width=220:
        text "Confirm"
"#;
    let host = actions_host(contract::compile(source).unwrap());
    let apart = host.apart();
    let is_apart = |name| apart.contains(&host.find(name).unwrap());
    assert!(["tools", "list", "card"].into_iter().all(is_apart));
    assert!(!is_apart("more"));
    assert_eq!(is_apart("placed"), cfg!(feature = "status-item"));
}

#[test]
fn a_native_key_cancels_only_its_own_default() {
    let source = include_str!("../../tests/desktop/keys.contract");
    let plan = contract::compile(source).unwrap();
    let mut host = actions_host(plan);
    let field = host.find("draft").unwrap();
    for (key, repeat, prevented, log) in [
        ("j", false, true, "Keys j"),
        ("PageDown", true, false, "Keys jrepeat P"),
        ("x", false, false, "Keys jrepeat P"),
    ] {
        let held = Held {
            control: true,
            ..Default::default()
        };
        assert_eq!(
            host.dispatch_key(Some(field), key, held, repeat, 0),
            Ok(prevented),
            "{key}"
        );
        assert_eq!(host.text("log").as_deref(), Some(log));
        host.frame().unwrap();
    }
}

/// What changes while a frame waits for its paint is taken as soon as that frame shows. The
/// window must hear first of the motion that the shown frame starts.
#[cfg(feature = "desktop")]
#[test]
fn a_change_before_the_paint_does_not_hold_back_an_awaited_motion() {
    let source = r#"component App
  state away = false
  state marks = 0
  state ended = 0
  action go
    away = true
    motion("card", then=count)
  action undo
    away = false
  action mark
    marks = marks + 1
  action count
    ended = ended + 1
  view
    column
      button "Go" testId="go" press=go
      button "Undo" testId="undo" press=undo
      button "Mark" testId="mark" press=mark
      text `${marks}`
      text `${ended}` testId="ended"
      column id="card" width=9 height=9 opacity=(away ? 0 : 1) transition="opacity 1s linear"
"#;
    for (between, ended) in [("mark", "1"), ("undo", "0")] {
        let plan = contract::compile(source).unwrap();
        let links = exact_linux_api::desktop_links();
        let mut host: Host = Host::boot_product(plan, "/", (), (), (250, 200), links).unwrap();
        host.frame().unwrap();
        host.press(host.find("go").unwrap()).unwrap();
        let frame = host.stage();
        host.hold_presentation();
        let shown = host.snapshot().header.revision;
        host.press(host.find(between).unwrap()).unwrap();
        assert!(host.engine.take_awaited_motions().is_empty());
        host.present(frame).unwrap();
        assert!(host.stale(), "the change is the next frame");
        let motions = host.engine.take_awaited_motions();
        let [(ticket, 1..)] = motions[..] else {
            panic!("{between}: {motions:?}");
        };
        host.frame().unwrap();
        assert!(host.engine.take_awaited_motions().is_empty());
        host.engine.post(Event::MotionEnd {
            revision: shown,
            ticket,
            finished: true,
        });
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("ended").as_deref(), Some(ended), "{between}");
    }
}

/// The desktop can end a motion early, as when its animations go off. The action then runs, unless
/// a later update changed the element.
#[cfg(feature = "desktop")]
#[test]
fn an_update_that_only_moves_a_box_is_no_later_change_of_its_own_motion() {
    let source = r#"component App
  state away = false
  state marks = 0
  state ended = 0
  action go
    away = true
    motion("card", then=count)
  action mark
    marks = marks + 1
  action undo
    away = false
  action count
    ended = ended + 1
  view
    column
      button "Go" testId="go" press=go
      button "Mark" testId="mark" press=mark
      button "Undo" testId="undo" press=undo
      text `${marks}`
      text `${ended}` testId="ended"
      column id="card" width=9 height=9 STYLE
"#;
    for style in [
        r#"opacity=(away ? 0 : 1) transition="opacity 1s linear""#,
        r#"translate=(away ? "9px 0px" : "0px 0px") transition="translate 1s linear""#,
    ] {
        for (later, ended) in [("", "1"), ("mark", "1"), ("undo", "0")] {
            let plan = contract::compile(&source.replace("STYLE", style)).unwrap();
            let links = exact_linux_api::desktop_links();
            let mut host: Host = Host::boot_product(plan, "/", (), (), (250, 200), links).unwrap();
            host.frame().unwrap();
            host.press(host.find("go").unwrap()).unwrap();
            host.frame().unwrap();
            let motions = host.engine.take_awaited_motions();
            let [(ticket, 1..)] = motions[..] else {
                panic!("{later} {style}: {motions:?}");
            };
            if !later.is_empty() {
                host.press(host.find(later).unwrap()).unwrap();
                host.frame().unwrap();
            }
            host.engine.post(Event::MotionEnd {
                revision: host.snapshot().header.revision,
                ticket,
                finished: false,
            });
            host.settle().unwrap();
            host.frame().unwrap();
            assert_eq!(
                host.text("ended").as_deref(),
                Some(ended),
                "{later} {style}"
            );
        }
    }
}

#[cfg(feature = "list-seek")]
#[test]
fn a_keyed_reveal_keeps_scroll_padding_and_scroll_margin_clear() {
    let none = || Value::Option(None);
    // The place of a row in a list of 100 pixels. A list of this style draws the row 52 high.
    for (padding, block, offset, wanted) in [
        ("20px 0 10px", "start", none(), 20. + 5.),
        ("20px 0 10px", "end", none(), 100. - 10. - 3. - 52.),
        ("20px 0 10px", "center", none(), (25. + 35.) / 2.),
        ("20px 0 10px", "nearest", none(), 35.),
        // An offset counts from the row itself.
        ("20px 0 10px", "end", Value::Number(7.), -7.),
        // The row and its margin leave 40 pixels for 120 of padding.
        ("90px 0 30px", "start", none(), 30. + 5.),
    ] {
        let source = format!(
            r#"component App
  view
    list id="rows" virtualized=true listStyle="plain" width=200 height=100 scroll-padding="{padding}"
      for g in range(2) key=`group-${{g}}`
        section
          for n in range(10) key=(g * 10 + n)
            text `Row ${{n}}` id=`row-${{g * 10 + n}}` height=30 scroll-margin-top=5 scroll-margin-bottom=3
"#
        );
        let plan = contract::compile(&source).unwrap();
        let links = exact_linux_api::desktop_links();
        let mut host: Host = Host::boot_product(plan, "/", (), (), (240, 240), links).unwrap();
        // A window with a scroller of its own takes the requests.
        host.take_native_aim();
        host.frame().unwrap();
        let args = [
            Value::str("rows"),
            Value::Number(13.),
            Value::str(block),
            none(),
            none(),
            none(),
            offset,
        ];
        host.command("scrollIntoView", &args);
        host.settle().unwrap();
        host.frame().unwrap();
        host.settle().unwrap();
        let list = host.find("rows").unwrap();
        let aims = host.take_native_aim();
        let [(node, Aimed::ScrollWithin(aim))] = aims[..] else {
            panic!("no request: {}", aims.len());
        };
        assert_eq!(node, list);
        let [least, greatest] = aim.within.map(f64::from_bits);
        let top = |node| f64::from(host.snapshot().window_frame(node).unwrap().1);
        let place = top(host.find("row-13").unwrap()) - top(list) - 0f64.clamp(least, greatest);
        let height = host
            .snapshot()
            .window_frame(host.find("row-13").unwrap())
            .unwrap()
            .3;
        assert_eq!((place, height), (wanted, 52.), "{block} {padding}");
    }
}

/// The margin is on the row that the app wrote, inside the box that the list puts around it.
#[cfg(feature = "list-seek")]
#[test]
fn a_keyed_reveal_keeps_the_scroll_margin_of_a_row_without_a_section_clear() {
    let source = r#"component App
  view
    list id="rows" virtualized=true listStyle="none" estimated-item-height=30 width=200 height=100 scroll-padding="20px 0 10px"
      for n in range(40) key=n
        text `Row ${n}` height=30 scroll-margin-top=5 scroll-margin-bottom=3
"#;
    for (block, wanted) in [("start", 20. + 5.), ("end", 100. - 10. - 3. - 30.)] {
        let plan = contract::compile(source).unwrap();
        let links = exact_linux_api::desktop_links();
        let mut host: Host = Host::boot_product(plan, "/", (), (), (240, 240), links).unwrap();
        host.take_native_aim();
        host.frame().unwrap();
        let none = || Value::Option(None);
        let args = [
            Value::str("rows"),
            Value::Number(20.),
            Value::str(block),
            none(),
            none(),
            none(),
            none(),
        ];
        host.command("scrollIntoView", &args);
        host.settle().unwrap();
        host.frame().unwrap();
        host.settle().unwrap();
        let aims = host.take_native_aim();
        let [(_, Aimed::ScrollWithin(aim))] = aims[..] else {
            panic!("no request: {}", aims.len());
        };
        let [offset, _] = aim.within.map(f64::from_bits);
        assert_eq!(20. * 30. - offset, wanted, "{block}");
    }
}

#[test]
fn scroll_into_view_follows_its_options() {
    let source = r#"component App
  view
    scroll id="page" width=200 height=100
      column height=300 flex-shrink=0
      scroll id="inner" width=200 height=60 flex-shrink=0
        column width=600 flex-shrink=0
          column height=200 flex-shrink=0
          text "Target" id="target" width=100 height=20 flex-shrink=0 margin-left=300
          column height=200 flex-shrink=0
      column height=300 flex-shrink=0
"#;
    let mut host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (200, 100)).unwrap();
    host.frame().unwrap();
    let [page, inner] = ["page", "inner"].map(|id| host.find(id).unwrap());
    let mut show = |options: &[&str]| {
        let mut args = vec![Value::str("target")];
        args.extend(options.iter().map(|&option| Value::str(option)));
        args.resize(4, Value::Option(None));
        host.command("scrollIntoView", &args);
        host.settle().unwrap();
        host.frame().unwrap();
        [host.offset(page), host.offset(inner)]
    };
    // The target is 200 down in a port of 60, which is 300 down in a port of 100.
    assert_eq!(show(&["nearest"]), [260., 160.]);
    assert_eq!(show(&[]), [300., 200.]);
    assert_eq!(show(&["end"]), [260., 160.]);
    assert_eq!(show(&["center"]), [280., 180.]);
    // In view, it stays.
    assert_eq!(show(&["nearest"]), [280., 180.]);
    #[cfg(feature = "pointing")]
    for (inline, across) in [
        ("start", 300.),
        ("end", 200.),
        ("center", 250.),
        ("nearest", 250.),
    ] {
        let args = ["target", "nearest", inline].map(Value::str);
        host.command("scrollIntoView", &args);
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(host.offset_across(inner), across, "{inline}");
    }
}

/// A screen under the open one stays mounted with the same ids.
#[test]
fn scroll_into_view_takes_the_open_screen() {
    let source = r#"
routes nav
  home "/"
    item "/i/:id"
  notfound
component App
  action deeper
    nav = push(nav, path("item", "1"))
  action element
    scrollIntoView("end")
  action row
    scrollIntoView("rows", 20)
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` position="absolute" inset=0
          scroll testId=`feed-${e.id}` height=60
            column height=200 flex-shrink=0
            text "End" id="end" height=60 flex-shrink=0
          scroll testId=`outer-${e.id}` height=60
            column height=200 flex-shrink=0
            list id="rows" testId=`rows-${e.id}` virtualized=true height=100 flex-shrink=0 estimated-item-height=20
              for n in range(40) key=n
                text `Row ${n}` height=20
"#;
    let mut host = actions_host(contract::compile(source).unwrap());
    let mut act = |name: &str| {
        host.engine.act_by_name(name, &[]).unwrap();
        for _ in 0..3 {
            host.settle().unwrap();
            host.frame().unwrap();
        }
        ["feed-", "outer-", "rows-"].map(|kind| {
            let nodes = host.companion.nodes.iter();
            let mut places: Vec<_> = nodes
                .filter_map(|(&node, m)| Some((m.test_id.clone()?, host.offset(node))))
                .filter(|(id, _)| id.starts_with(kind))
                .collect();
            places.sort_by(|a, b| a.0.cmp(&b.0));
            places.into_iter().map(|(_, at)| at).collect::<Vec<_>>()
        })
    };
    act("deeper");
    assert_eq!(act("element")[0], [0., 200.]);
    #[cfg(feature = "list-seek")]
    {
        let [_, outer, rows] = act("row");
        // The scroller around the list moves to the row too.
        assert_eq!((outer, rows), (vec![0., 200.], vec![0., 400.]));
    }
}

#[test]
fn a_still_update_changes_the_desktop_transition_list_once() {
    use exact_motion::Transitions;
    let source = r#"component App:
  state open = false
  action jump:
    motion(transition="none")
    open = true
  action reset:
    open = false
  view:
    column:
      button "Jump" testId="jump" press=jump
      button "Reset" testId="reset" press=reset
      box testId="card" width=40 height=20 opacity=(open ? 1 : 0) transition="opacity 1s"
"#;
    let plan = contract::compile(source).unwrap();
    let mut host = actions_host(plan);
    let timed = Transitions::parse("opacity 1s").unwrap();
    for (action, expected) in [("jump", Transitions::initial()), ("reset", timed.clone())] {
        let previous = host.companion().revision;
        host.press(host.find(action).unwrap()).unwrap();
        let companion = host.companion();
        let card = companion.node(host.find("card").unwrap()).unwrap();
        let style = card.motion.as_ref().unwrap();
        let declared = Transitions::parse(style.transition.as_deref().unwrap()).unwrap();
        let list = |previous, drawn| {
            crate::desktop_transitions(
                &declared,
                crate::skip_transitions(companion, previous),
                drawn,
            )
        };
        assert_eq!(list(previous, false), (expected.clone(), None), "{action}");
        let restore = (action == "jump").then(|| timed.clone());
        assert_eq!(list(previous, true), (expected, restore), "{action}");
        assert_eq!(list(companion.revision, true), (timed.clone(), None));
        host.frame().unwrap();
    }
}

/// A key can come from an item whose row has left, before the page shows that.
#[cfg(feature = "desktop")]
#[test]
fn a_key_from_a_row_that_left_reaches_its_neighbour_in_that_row() {
    use exact_core_engine::{Reach, RowPlace, Stop};
    let source = include_str!("../../tests/desktop/rows.contract");
    let plan = contract::compile(source).unwrap();
    let links = exact_linux_api::desktop_links();
    let mut host: Host = Host::boot_product(plan, "/", (), (), (360, 700), links).unwrap();
    host.frame().unwrap();
    let named = |host: &Host, name: &str| {
        let mut nodes = host.companion.nodes.iter();
        let node = nodes.find(|(_, meta)| meta.test_id.as_deref() == Some(name));
        node.map(|(&node, _)| node)
    };
    for (from, reach, to) in [
        ("Note 0", Reach::Previous, "Folder 0"),
        ("Folder 0", Reach::Next, "Note 0"),
        ("Note 0", Reach::Next, "Folder 1"),
    ] {
        let stop = |name| Stop {
            node: named(&host, name).unwrap(),
            place: RowPlace::Row(0),
            named: false,
        };
        let stops = ["Folder 0", "Note 0"].map(stop);
        let focused = named(&host, from).unwrap();
        let parents = std::iter::successors(Some(focused), |&id| host.snapshot.parent(id));
        let mut trees =
            parents.filter(|&id| host.snapshot.role(id) == Some(exact_scene::Role::Tree));
        let tree = trees.next().unwrap();
        let quay = Reach::Typed("quay".into());
        host.engine
            .reach_item(tree, focused, &stops, &quay)
            .unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        assert!(named(&host, from).is_none());
        let (reached, _) = host
            .engine
            .reach_item(tree, focused, &stops, &reach)
            .unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(named(&host, to), Some(reached), "{from} {reach:?}");
        host.engine
            .reach_item(tree, focused, &stops, &Reach::First)
            .unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
    }
}

#[cfg(feature = "desktop")]
#[test]
fn a_key_after_the_list_lost_rows_reaches_a_row_that_it_has() {
    use exact_core_engine::{Reach, RowPlace, Stop};
    let source = r#"component App:
  state count = 300
  action fewer:
    count = 100
  view:
    column:
      button "Fewer" id="fewer" height=24 press=fewer
      column role="listbox" id="towns" aria-label="Towns":
        list virtualized=true height=100 estimated-item-height=24:
          for n in range(count) key=n:
            button `Town ${n}` id=`town-${n}` role="option" height=24
        button "Other" id="other" role="option" height=24
"#;
    let plan = contract::compile(source).unwrap();
    let links = exact_linux_api::desktop_links();
    let mut host: Host = Host::boot_product(plan, "/", (), (), (360, 300), links).unwrap();
    host.frame().unwrap();
    let show = |host: &mut Host| {
        host.settle().unwrap();
        host.frame().unwrap();
    };
    let stop = |host: &Host, id: &str, place| Stop {
        node: host.find(id).unwrap(),
        place,
        named: false,
    };
    let towns = host.find("towns").unwrap();
    let other = stop(&host, "other", RowPlace::After);
    let (last, _) = host
        .engine
        .reach_item(towns, other.node, &[other], &Reach::Previous)
        .unwrap();
    show(&mut host);
    assert_eq!(host.find("town-299"), Some(last));
    // The window still has the frame with the last of the 300 rows.
    let stops = [
        stop(&host, "town-298", RowPlace::Row(298)),
        stop(&host, "town-299", RowPlace::Row(299)),
        other,
    ];
    let fewer = host.find("fewer").unwrap();
    host.press(fewer).unwrap();
    show(&mut host);
    assert!(host.find("town-299").is_none());
    for (stops, from, reach, to) in [
        (&stops[..2], last, Reach::Last, "town-99"),
        (&stops[..2], last, Reach::Previous, "town-99"),
        (&stops[..], last, Reach::Next, "other"),
        (&stops[..], other.node, Reach::Previous, "town-99"),
    ] {
        let reached = host.engine.reach_item(towns, from, stops, &reach);
        show(&mut host);
        let reached = reached.map(|(node, _)| node);
        assert_eq!(reached, host.find(to), "{reach:?}");
        assert!(reached.is_some(), "{reach:?}");
    }
}

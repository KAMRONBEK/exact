//! Menus and hints in the window of an app with a canvas drawer (LLP 1231.000 D27, D30).
use super::*;

const MENUS: &str = r#"component App:
  state log = "none"
  state open = "tools"
  state shown = true
  state level = 1
  action say(name: string):
    log = `${log} ${name}`
  action stop:
    log = `${log} stop`
    preventDefault()
  action keep:
    open = "tools"
  action move:
    log = `${log} move`
    open = "other"
  action leave:
    log = `${log} leave`
    shown = false
  action raise:
    log = `${log} raise`
    level = level + 1
  view:
    column width=300 height=400:
      canvas surface=chart(level) width=200 height=40
      row:
        button "Tools" id="show" popovertarget="tools" interestfor="about" width=80 height=30
        button "Both" id="both" popovertarget="tools" press=raise width=80 height=30
      row:
        button "Keep" id="keep" popovertarget="tools" press=keep
        button "Stop" id="stop" popovertarget="tools" press=stop
        button "Move" id="move" popovertarget=(open == "tools" ? "tools" : "other") press=move
        if shown:
          button "Leave" id="leave" popovertarget="tools" press=leave
      text log id="log"
      column id="about" role="tooltip" popover="hint":
        text "About tools"
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Save" id="save" role="menuitem" press=say("save") popovertarget="tools" popovertargetaction="hide"
        button "More" id="more" role="menuitem" popovertarget="deeper"
      column id="deeper" popover="auto" role="menu" position="absolute":
        button "Deep" id="deep" role="menuitem" press=say("deep") popovertarget="tools" popovertargetaction="hide"
      column id="other" popover="auto" role="menu" position="absolute":
        button "Other" id="else" role="menuitem"
"#;

/// Draws an empty list for each canvas.
#[cfg(feature = "context-menus")]
struct Blank;

#[cfg(feature = "context-menus")]
impl DrawingSource for Blank {
    fn canvas_surfaces(&self) -> Vec<(String, usize)> {
        vec![("chart".into(), 1)]
    }

    fn query(
        &mut self,
        source: &str,
        args: &[exact_plan::Value],
    ) -> Result<exact_plan::Value, exact_data_seam::DataError> {
        ().query(source, args)
    }

    fn draw_2d(
        &mut self,
        _: &str,
        _: &[exact_plan::Value],
        _: &exact_canvas::Context2d,
        _: &exact_canvas::Frame,
    ) -> Result<bool, exact_canvas::DrawError> {
        Ok(false)
    }
}

/// Presses, clicks away, keys and hover, in the window of an app that draws a canvas.
#[cfg(feature = "context-menus")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_canvas_window_opens_menus_and_hints() {
    use crate::desktop::layers::tests::{alone, labelled, Hand};
    let plan = contract::compile(MENUS).unwrap();
    alone(
        "canvas::tests::menus::seeded_canvas_window_opens_menus_and_hints",
        async {
            let hand = Hand::opened("Tools").await;
            let hidden = async |text: &str| {
                for _ in 0..250 {
                    if labelled(hand.0.upcast_ref(), text).is_none() {
                        return;
                    }
                    glib::timeout_future(Duration::from_millis(20)).await;
                }
                panic!("the window still shows {text}");
            };
            hidden("Save").await;
            hand.click("1", "Tools").await;
            hand.focused("Save").await;
            hand.key("Escape").await;
            hidden("Save").await;
            hand.focused("Tools").await;
            // The action also changes what the canvas draws.
            hand.click("1", "Both").await;
            hand.shows("none raise").await;
            hand.focused("Save").await;
            hand.click("1", "none raise").await;
            hidden("Save").await;
            hand.click("1", "Both").await;
            hand.shows("none raise raise").await;
            hand.click("1", "More").await;
            hand.focused("Deep").await;
            hand.key("Return").await;
            hand.shows("none raise raise deep").await;
            hidden("Deep").await;
            hidden("Save").await;
            let tools = labelled(hand.0.upcast_ref(), "Tools").unwrap();
            hand.over(&tools, 0.5, &[]).await;
            hand.shows("About tools").await;
            hand.over(&tools, 0.5, &["mousemove_relative", "--", "0", "200"])
                .await;
            hidden("About tools").await;
            hand.0.close();
        },
        |name| show_window(name, plan, Blank),
    );
}

/// The menus and the hint that show, by id, and the log of the app's actions.
fn showing(app: &Session<Motion>) -> (Vec<&str>, String) {
    let menus = app.surface().view.menus;
    let roots = menus.into_iter().flat_map(|m| m.layers()).map(|b| b.root);
    let ids = roots.map(|root| app.display.nodes[&root.node].id.as_deref().unwrap());
    let log = crate::paint::label(&app.scene, named(&app.display, "log"));
    (ids.collect(), log)
}

fn target(app: &Session<Motion>, id: &str) -> Target {
    let node = named(&app.display, id);
    let generation = app.scene.item(node).unwrap().node.generation;
    Target {
        visit: 1,
        node,
        generation,
    }
}

/// Show every frame, and return the menus and hints of each.
fn frames(app: &mut Session<Motion>) -> Vec<Vec<String>> {
    let mut all = Vec::new();
    app.picture(0.).unwrap();
    while app.stale() {
        let menus = showing(app).0;
        all.push(menus.into_iter().map(String::from).collect());
        let painted = crate::paint::paint(&app.surface().view);
        app.hold();
        app.present(painted, &[]).unwrap();
        app.picture(0.).unwrap();
    }
    all
}

fn deliver(app: &mut Session<Motion>, action: Action) {
    app.input(action).unwrap();
    frames(app);
}

fn click(app: &mut Session<Motion>, id: &str) {
    let button = target(app, id);
    let command = layers::Command::read(&app.surface(), button.node).unwrap();
    app.input(Action::Menu(button, command, None)).unwrap();
}

fn press(app: &mut Session<Motion>, id: &str) {
    click(app, id);
    frames(app);
}

#[test]
fn seeded_canvas_menu_opens_in_the_scene_that_its_action_leaves() {
    // No canvas mounts, so nothing has to draw.
    let source = MENUS.replace(
        "canvas surface=chart(level)",
        "if level > 5:\n        canvas surface=chart(level)",
    );
    for (button, menus, log) in [
        ("show", &["tools"][..], "none"),
        ("both", &["tools"], "none raise"),
        // This action changes nothing, so no new scene follows.
        ("keep", &["tools"], "none"),
        ("stop", &[], "none stop"),
        ("move", &[], "none move"),
        ("leave", &[], "none leave"),
    ] {
        // The press can come while the first frame is on its way or after it.
        for shown in [false, true] {
            let (mut app, thread) = mounted(drawing(&source));
            if shown {
                frames(&mut app);
            }
            click(&mut app, button);
            let opened = frames(&mut app).concat();
            assert_eq!(showing(&app), (menus.to_vec(), log.into()), "{button}");
            assert!(opened.iter().all(|id| menus.contains(&&**id)), "{button}");
            drop(app);
            thread.join().unwrap();
        }
    }

    let (mut app, thread) = mounted(drawing(&source));
    press(&mut app, "show");
    press(&mut app, "more");
    assert_eq!(showing(&app).0, ["tools", "deeper"]);
    deliver(&mut app, Action::Dismiss(1, 0, 1));
    assert_eq!(showing(&app).0, ["tools"]);
    press(&mut app, "more");
    press(&mut app, "deep");
    assert_eq!(showing(&app), (vec![], "none deep".into()));

    let button = target(&app, "show");
    deliver(&mut app, Action::Hint(Some(button)));
    assert_eq!(showing(&app).0, ["about"]);
    deliver(&mut app, Action::Hint(None));
    assert!(showing(&app).0.is_empty());
    drop(app);
    thread.join().unwrap();
}

#[test]
fn a_canvas_button_that_shows_a_menu_leaves_an_open_one_alone() {
    let source = MENUS
        .replace("canvas surface=chart(level)", "if level > 5:\n        canvas surface=chart(level)")
        .replace(
            "        button \"Keep\"",
            "        button \"Only\" id=\"only\" popovertarget=\"tools\" popovertargetaction=\"show\"\n        button \"Keep\"",
        )
        .replace("press=raise", "press=raise popovertargetaction=\"show\"");
    let (mut app, thread) = mounted(drawing(&source));
    for button in ["only", "only", "both", "show", "only", "keep"] {
        press(&mut app, button);
        let open = !matches!(button, "show" | "keep");
        assert_eq!(!showing(&app).0.is_empty(), open, "{button}");
    }
    drop(app);
    thread.join().unwrap();
}

/// The button and its menu stay beside the pages, so only the navigation closes the menu.
#[test]
fn seeded_canvas_menu_closes_when_the_page_changes() {
    let (mut app, thread) = mounted(drawing(
        r#"routes nav:
  home "/":
    next "/next"
component App:
  action go:
    nav = push(nav, path("next"))
  view:
    column width="100%" height="100%":
      button "Tools" id="show" popovertarget="tools"
      button "Next" id="next" press=go
      text top(nav).name id="log"
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Save" role="menuitem"
      if top(nav).name == "chart":
        canvas surface=chart(1) width=160 height=90
      main navigationBack="back" width="100%" height=200:
        for e in stack(nav) key=e.id:
          column navigationKey=`${e.id}` position="absolute" inset=0 navigationBar="none":
            text e.name
"#,
    ));
    press(&mut app, "show");
    assert_eq!(showing(&app), (vec!["tools"], "home".into()));
    let next = target(&app, "next");
    deliver(&mut app, Action::Press(next));
    assert_eq!(showing(&app), (vec![], "next".into()));
    drop(app);
    thread.join().unwrap();
}

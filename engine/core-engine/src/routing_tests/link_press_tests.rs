use super::*;

#[test]
fn an_invalid_window_url_refuses_the_link_or_the_whole_command_turn() {
    let plan = contract::compile(
        r#"routes nav:
  home "/"
  item "/item/:id" window=reuse
component App:
  state url = "/item/1?a=1&a=2"
  action visit:
    nav = push(nav, "/item/2")
    openWindow(url)
  view:
    column:
      link "Link" href=url window="auto" testId="link"
      button "Command" press=visit testId="command"
"#,
    )
    .unwrap();
    let (mut h, _) = host(&plan);
    for (id, verdict) in [
        ("link", Verdict::AppRefused),
        ("command", Verdict::CommitRefused),
    ] {
        let node = h.node(id);
        assert_eq!(h.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(h.engine.run(), verdict, "{id}");
        assert_eq!(h.engine.url(), "/");
        assert!(h.engine.take_window_intents().is_empty());
    }
}

#[test]
fn pressing_an_internal_link_uses_the_nearest_navigate_handler_or_the_router() {
    let open = |target_id: Option<&str>, reuse| {
        Some(WindowIntent::Open {
            url: "/item/1".into(),
            target_id: target_id.map(str::to_owned),
            reuse,
            issued_epoch: 0,
        })
    };
    let named = |in_place| {
        if cfg!(exact_host_appkit) {
            ("/", open(Some("exact:window:editor"), true))
        } else {
            (in_place, None)
        }
    };
    for (binding, target, (expected, window)) in [
        ("", "", ("/item/1", None)),
        ("navigate=follow", r#"target="_self""#, ("/item/2", None)),
        (
            "navigate=follow",
            r#"target="_blank""#,
            ("/", open(None, false)),
        ),
        ("", r#"target="_TOP""#, ("/item/1", None)),
        ("navigate=follow", r#"target="_parent""#, ("/item/2", None)),
        ("", r#"target="editor""#, named("/item/1")),
        ("navigate=follow", r#"target="editor""#, named("/item/2")),
        ("", "target=editor", named("/item/1")),
        ("", "target=reserved", ("/item/1", None)),
    ] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
  item "/item/:id"
component App:
  state editor = "editor"
  state reserved = "window-2"
  action follow(url: string):
    nav = push(nav, "/item/2")
  view:
    main navigationKey=`${{top(nav).id}}` {binding}:
      link "Item" href="/item/1" testId="item" {target}
"#
        ))
        .unwrap();
        let (mut h, _) = host(&plan);
        let node = h.node("item");
        let case = format!("{binding} {target}");
        assert_eq!(h.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(h.engine.run(), Verdict::Accepted, "{case}");
        assert_eq!(h.engine.url(), expected, "{case}");
        assert_eq!(h.engine.take_window_intents(), window.as_slice(), "{case}");
    }
}

/// A link has no destination while its `href` is empty, whatever its target. A press is
/// dropped, as on a disabled control, unless the control also runs something else.
#[test]
fn pressing_a_link_with_an_empty_href_is_dropped_and_opens_no_window() {
    for navigate in ["", "navigate=follow"] {
        for target in [
            "",
            r#"target="_blank""#,
            r#"target="editor""#,
            r#"window="auto""#,
            r#"window="reuse""#,
            r#"window="new""#,
        ] {
            let plan = contract::compile(&format!(
                r#"routes nav:
  home "/"
  item "/item/:id"
component App:
  state place = ""
  state on = false
  action flip(checked: bool):
    on = checked
  action fill:
    place = "/item/1"
  action follow(url: string):
    nav = push(nav, "/item/2")
  view:
    main navigationKey=`${{top(nav).id}}` {navigate}:
      link "Literal" href="" testId="literal" {target}
      link "Bound" href=place testId="bound" {target}
      button "Ask" href="" commandfor="ask" command="show-modal" target="_blank" testId="ask"
      dialog id="ask" aria-label="Ask":
        text "Sure?"
      input type="checkbox" aria-label="On" href="" checked=on change=flip target="_blank" testId="toggle"
      if on:
        text "On" testId="on"
      button "Fill" press=fill testId="fill"
"#
            ))
            .unwrap();
            let (mut h, _) = host(&plan);
            let press = |h: &mut Host, id| {
                let node = h.node(id);
                assert_eq!(h.engine.post(Event::Press { node }), Verdict::Queued);
                let verdict = h.engine.run();
                let windows = h.engine.take_window_intents().len();
                (verdict, h.engine.url().to_owned(), windows)
            };
            let case = format!("{navigate} {target}");
            let dropped = (Verdict::Dropped, "/".to_owned(), 0);
            assert_eq!(press(&mut h, "literal"), dropped, "literal {case}");
            assert_eq!(press(&mut h, "bound"), dropped, "bound {case}");
            let node = h.node("literal");
            let click = Event::MousePress {
                node,
                release: exact_engine_api::MouseRelease {
                    client: [0., 0.],
                    border: None,
                    modifiers: 0,
                    detail: 1,
                },
            };
            assert_eq!(h.engine.post(click), Verdict::Queued);
            assert_eq!(h.engine.run(), Verdict::Dropped, "click {case}");
            assert!(h.engine.take_window_intents().is_empty(), "click {case}");
            #[cfg(not(exact_native))]
            {
                let toggled = (Verdict::Accepted, "/".to_owned(), 0);
                assert_eq!(press(&mut h, "toggle"), toggled, "toggle {case}");
                h.node("on");
            }
            assert_eq!(press(&mut h, "fill").0, Verdict::Accepted, "fill {case}");
            let (verdict, url, windows) = press(&mut h, "bound");
            assert_eq!(verdict, Verdict::Accepted, "filled {case}");
            assert_eq!(windows, usize::from(url == "/"), "filled {case}");
            assert_eq!(
                press(&mut h, "ask"),
                (Verdict::Accepted, url, 0),
                "ask {case}"
            );
        }
    }
}

/// The build decides from the plan whether this host may open another window. That answer
/// must match what a link does here (LLP 1212.003 D2).
#[cfg(exact_native)]
#[test]
fn a_plan_opens_windows_by_link_only_when_a_followed_link_requests_one() {
    use exact_core_plan::native_tables::{
        plan_uses_named_windows, plan_uses_scene_links, plan_uses_window_links,
    };
    use exact_scene::{NativeEvent, Target};
    let mut opened = 0;
    for navigate in ["", "navigate=follow"] {
        for target in [
            "",
            r#"target="""#,
            r#"target="_self""#,
            r#"target="_PARENT""#,
            r#"target="_top""#,
            r#"target="_blank""#,
            r#"target="_BLANK""#,
            r#"target="editor""#,
            r#"window="auto""#,
            r#"window="reuse""#,
            r#"window="new""#,
        ] {
            let link = format!(r#"link "Item" href="/item/1" testId="item" {target}"#);
            // A component used twice has one declaration, with no parent in the plan.
            for (view, shared) in [
                (link.clone(), String::new()),
                (
                    "Shared()\n      Shared(id=\"item\")".into(),
                    format!(
                        "component Shared(id: string = \"other\"):\n  view:\n    {}\n",
                        link.replace(r#"testId="item""#, "testId=id")
                    ),
                ),
            ] {
                let plan = contract::compile(&format!(
                    r#"routes nav:
  home "/"
  item "/item/:id"
component App:
  action follow(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=`${{top(nav).id}}` {navigate}:
      {view}
{shared}"#
                ))
                .unwrap();
                let (mut h, _) = host(&plan);
                let node = h.node("item");
                let generation = h.scene.item(node).unwrap().node.generation;
                let event = Event::Native {
                    target: Target::new(h.scene.header.revision, node, generation),
                    kind: NativeEvent::Navigate,
                    request: 0,
                    value: "/item/1".into(),
                };
                let case = format!("{navigate} {target} {view}");
                assert_eq!(h.engine.post(event), Verdict::Queued, "{case}");
                assert_eq!(h.engine.run(), Verdict::Accepted, "{case}");
                let intents = h.engine.take_window_intents();
                let opens = !intents.is_empty();
                let named = intents.iter().any(|intent| {
                    matches!(intent, WindowIntent::Open { target_id: Some(id), .. }
                        if id.starts_with("exact:window:"))
                });
                assert!(
                    !cfg!(exact_host_appkit) || plan_uses_named_windows(&plan) == named,
                    "{case}"
                );
                let predicted = if cfg!(exact_host_appkit) {
                    plan_uses_window_links(&plan)
                } else {
                    plan_uses_scene_links(&plan)
                };
                assert_eq!(predicted, opens, "{case}");
                opened += usize::from(opens);
            }
        }
    }
    assert!(opened > 0);
}

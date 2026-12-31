//! The pane of `apps/custom-sidebar` in a real window, whose page says what its controls did.
use super::super::layers::tests::{alone, in_app, in_window, labelled, Hand};
use super::*;
use exact_module_schema::local::linux_providers;
use sha2::{Digest, Sha256};
use std::time::Duration;

fn source(press: &str) -> String {
    include_str!("../../../../apps/custom-sidebar/app.contract")
        .replace(
            "    pressed = pressed\n",
            &format!("    pressed = pressed + 1\n{press}"),
        )
        .replace(
            "      scroll flex=1",
            "      text `Pressed ${pressed}`\n      text `Sought ${search}`\n      scroll flex=1",
        )
}

fn plan() -> exact_plan::Plan {
    contract::compile(&source("")).unwrap()
}

/// GTK can allocate the window again while its session opens.
#[cfg(feature = "origin")]
#[test]
fn seeded_the_first_frame_leaves_room_for_the_pane() {
    use super::super::{
        origin::tests::{channels, wait_for},
        screen::tests::facts::font,
    };
    let (channels, mut pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    );
    let input = channels.input.clone();
    for width in [860, 900] {
        let pane = SidebarHost {
            width: 221,
            height: 480,
            separated: true,
        };
        input.send(Action::Sidebar(pane)).unwrap();
        input.send(Action::Size(width, 480)).unwrap();
    }
    let work = worker::work::<false, _, ()>(plan(), false, Default::default(), |_| {
        Ok((Default::default(), (), ()))
    });
    let worker = std::thread::spawn(move || work(font(), channels));
    let first = wait_for(&input, &mut pages, |_| true);
    input.send(Action::End).unwrap();
    worker.join().unwrap().unwrap();
    assert_eq!(first.size.0, 679);
}

/// Press and type in the pane, which holds its controls from the first frame on.
async fn use_the_pane() {
    let pane = loop {
        glib::timeout_future(Duration::from_millis(1)).await;
        let window = Window::list_toplevels().pop().and_downcast::<Window>();
        if let Some(home) = window.and_then(|w| labelled(w.upcast_ref(), "Home")) {
            let split = home.ancestor(gtk4::Paned::static_type());
            let split = split.expect("the first frame draws the aside in the page");
            break split.downcast::<gtk4::Paned>().unwrap();
        }
    };
    let hand = Hand::opened("Pressed 0").await;
    let home = labelled(hand.0.upcast_ref(), "Home").unwrap();
    assert!(home.is_ancestor(&pane.start_child().unwrap()));
    let (tx, rx) = std::sync::mpsc::channel();
    report(&pane, &tx, pane.end_child().unwrap().width(), pane.height());
    let sent: Vec<_> = rx.try_iter().collect();
    assert!(matches!(sent[..], [Action::Sidebar(_), Action::Size(..)]));
    hand.click("1", "Home").await;
    hand.shows("Pressed 1").await;
    // The empty text of the field is the only one in the window.
    hand.click("1", "").await;
    hand.run(&["type", "tea"]).await;
    hand.shows("Sought tea").await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_the_pane_takes_input_from_its_first_frame() {
    let name = "sidebar::tests::seeded_the_pane_takes_input_from_its_first_frame";
    in_window(name, plan(), use_the_pane());
}

#[cfg(feature = "commands")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_window_with_commands_opens_the_pane() {
    let name = "sidebar::tests::seeded_a_window_with_commands_opens_the_pane";
    in_app(name, plan(), use_the_pane(), |app, plan| {
        windows::run::<false, _>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

/// A Rust snapshot and live Rust queries open the same window.
#[cfg(feature = "facts")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_window_with_rust_data_opens_the_pane() {
    let name = "sidebar::tests::seeded_a_window_with_rust_data_opens_the_pane";
    in_app(name, plan(), use_the_pane(), |app, plan| {
        let catalogue = vector::decode(&app)?;
        facts::resource_window(app, plan, LaunchUrl::default(), false, catalogue, ())
    });
}

/// The build compiles such a window for an app with native modules or `copyText`.
#[cfg(all(feature = "providers", feature = "clipboard"))]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_window_with_modules_opens_the_pane() {
    let name = "sidebar::tests::seeded_a_window_with_modules_opens_the_pane";
    alone(name, use_the_pane(), |_| {
        let root = tempfile::tempdir().unwrap();
        let manifest =
            r#"{"app":{"id":"org.example.side","name":"Side"},"grants":["clipboard.write"]}"#;
        std::fs::write(root.path().join("app.json"), manifest).unwrap();
        let file = root.path().join("app.contract");
        std::fs::write(&file, source("    copyText(search)\n")).unwrap();
        let plan = contract::compile_path(&file).unwrap();
        let (release, _) = linux_providers(root.path(), &plan, b"", |_| None).unwrap();
        let app = api::providers::Linked::default().describe(root.path(), &plan, false)?;
        let bundle = api::encode(&app, &plan)?;
        present_providers(Embedded {
            bundle: &bundle,
            identity: Sha256::digest(&bundle).into(),
            release: &serde_json::to_vec(&release).unwrap(),
            packages: vec![],
            factories: &[],
            entry: LaunchUrl::default(),
            folder: root.path(),
            size: None,
        })
    });
}

#[cfg(feature = "activities")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_window_with_activities_opens_the_pane() {
    let name = "sidebar::tests::seeded_a_window_with_activities_opens_the_pane";
    in_app(name, plan(), use_the_pane(), |app, plan| {
        let local = api::activity::Local {
            id: app.id,
            dev: false,
            images: app.images,
            name: app.name,
            hint_delays: app.hint_delays,
            plan,
            placements: Vec::new(),
            installed: None,
            #[cfg(feature = "page-activities")]
            page: None,
            #[cfg(feature = "app-code")]
            app_code: None,
        };
        activity::show(local, LaunchUrl::default(), false, ())
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn custom_sidebar_hands_the_controls_back_to_the_page() {
    let plan = contract::compile(
        r#"component App:
  state first = false
  action swap:
    first = !first
  view:
    row width="100%" height="100%":
      aside toolbarPlacement="sidebar" display=(first ? "flex" : "none"):
        button "First" press=swap
      aside id="second" toolbarPlacement="sidebar" width="9rem":
        button "Second" press=swap
      button "Swap" press=swap
"#,
    )
    .unwrap();
    in_window(
        "sidebar::tests::custom_sidebar_hands_the_controls_back_to_the_page",
        plan,
        async {
            let hand = Hand::opened("Swap").await;
            let button =
                |name| labelled(hand.0.upcast_ref(), name)?.ancestor(Button::static_type());
            hand.shows("Second").await;
            let second = button("Second").unwrap();
            let split = second
                .ancestor(gtk4::Paned::static_type())
                .unwrap()
                .downcast::<gtk4::Paned>()
                .unwrap();
            let pane = split.start_child().unwrap();
            let page = split.end_child().unwrap();
            let mounted = |widget: &Widget, side: &Widget| {
                widget
                    .parent()
                    .is_some_and(|p| p.is::<Fixed>() && p.is_ancestor(side))
                    && widget.is_mapped()
                    && widget.width() > 0
            };
            hand.eventually(|_| mounted(&second, &pane)).await;
            assert!(pane.has_css_class("navigation-sidebar"));
            assert!(mounted(&button("Swap").unwrap(), &page));
            hand.click("1", "Swap").await;
            hand.eventually(|_| {
                mounted(&second, &page)
                    && button("First").is_some_and(|first| mounted(&first, &pane))
            })
            .await;
            hand.click("1", "Swap").await;
            hand.eventually(|_| mounted(&second, &pane) && button("First").is_none())
                .await;
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pane_that_returns_has_the_height_of_its_window() {
    let plan = contract::compile(
        r#"component App:
  state open = true
  action swap:
    open = !open
  view:
    row width="100%" height="100%":
      aside toolbarPlacement="sidebar" height="100%" justify-content="flex-end" display=(open ? "flex" : "none"):
        button "Last" press=swap
      button "Swap" press=swap
"#,
    )
    .unwrap();
    in_window(
        "sidebar::tests::seeded_a_pane_that_returns_has_the_height_of_its_window",
        plan,
        async {
            let hand = Hand::opened("Swap").await;
            hand.shows("Last").await;
            let last = labelled(hand.0.upcast_ref(), "Last").unwrap();
            let split = last.ancestor(gtk4::Paned::static_type()).unwrap();
            let ground = last.ancestor(gtk4::Overlay::static_type()).unwrap();
            let ground = ground.downcast::<gtk4::Overlay>().unwrap().child().unwrap();
            let before = split.height();
            hand.eventually(|_| ground.height_request() == before).await;
            hand.click("1", "Swap").await;
            hand.eventually(|_| !ground.is_mapped()).await;
            hand.0
                .set_default_size(hand.0.width(), hand.0.height() - 120);
            hand.eventually(|_| split.height() == before - 120).await;
            // The bottom of the last control in every frame that shows the pane.
            let ends = Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen = ends.clone();
            ground
                .connect_height_request_notify(move |g| seen.borrow_mut().push(g.height_request()));
            hand.click("1", "Swap").await;
            hand.eventually(|_| ground.is_mapped() && ground.height_request() == before - 120)
                .await;
            assert_eq!(ends.borrow()[..], [before - 120]);
            hand.0.close();
        },
    );
}

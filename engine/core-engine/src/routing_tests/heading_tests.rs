use super::{host, Host, Op};
use exact_engine_api::Engine;

fn uikit_host(plan: &exact_plan::Plan) -> Host {
    let mut inputs = crate::failure_tests::test_host(exact_engine_api::Viewport {
        width: 320.,
        height: 640.,
        font: 16.,
    });
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut links = exact_core_link::dynamic(inputs.column);
    links.native = Some(&exact_core_plan::native_tables::NativeTables::UIKIT_TEST);
    Host {
        engine: crate::CoreEngine::selected(plan, 1, inputs, links).unwrap(),
        scene: Default::default(),
        last: None,
    }
}

#[test]
fn plain_dialog_header_stays_in_the_sheet_beside_a_projected_route_header() {
    use exact_scene::{Chrome, Covered, TextStyle};

    let plan = contract::compile(
        r#"routes nav:
  home "/"
component App:
  view:
    main navigationBack="back" width="100%" height="100%":
      column navigationKey="1" navigationBar="auto":
        header testId="bar":
          text "Home" role="heading"
        button "Open" command="show-modal" commandfor="sheet"
        dialog id="sheet" width="100%":
          header testId="header":
            text "Details" role="heading" testId="title"
"#,
    )
    .unwrap();
    let mut h = uikit_host(&plan);
    h.engine.open("/").unwrap();
    h.apply(&Op::Present);
    let (bar, header, title) = (h.node("bar"), h.node("header"), h.node("title"));
    let (chrome, name) = h
        .scene
        .all_reading_order()
        .into_iter()
        .find_map(|id| h.scene.row::<Chrome>(id))
        .unwrap();
    assert_eq!(name, "Home");
    assert_eq!(chrome.header, bar);
    assert!(h.scene.row::<Covered>(header).is_none());
    assert_eq!(h.scene.row::<TextStyle>(title).unwrap().0.alignment, 2);
}

#[test]
fn projected_header_keeps_the_authored_weight_and_first_subtitle() {
    let source = r#"routes nav:
  home "/"

component App:
  state phase = 0
  action advance:
    phase = (phase == 2 ? 0 : phase + 1)
  view:
    main navigationBack="back" width="100%" height="100%":
      column navigationKey="1" navigationBar="auto":
        header font-weight=800 text-align="start":
          button press=advance:
            text "Before"
          if phase < 2:
            text "Build" role="heading" aria-level=2 text-align=(phase == 0 ? "start" : "center") font-weight=(phase == 0 ? 500 : 700)
          else:
            text "Build" role="heading" aria-level=2
          button press=advance:
            text "Menu"
          text "State" role="status"
          text "Hidden" display="none"
          if phase < 2:
            column:
              Reserved()
              text "Notice" role="alert"
              Reserved()
              text (phase == 0 ? "Running" : "Ready") href=""
              text "Extra"
        button "Advance" testId="next" press=advance
component Reserved:
  view:
    text "Space" visibility="hidden"
"#;
    let plan = contract::compile(source).unwrap();
    let (mut h, _) = host(&plan);
    for (step, weight, subtitle) in [
        (0, 500, Some("Running")),
        (1, 700, Some("Ready")),
        (2, 0, None),
        (3, 500, Some("Running")),
    ] {
        if step != 0 {
            h.apply(&Op::Press("next"));
            assert!(h.apply(&Op::Take).starts_with("taken"));
            assert!(h.apply(&Op::Present).contains("Accepted"));
        }
        let (chrome, title) = h
            .scene
            .all_reading_order()
            .into_iter()
            .find_map(|id| h.scene.row::<exact_scene::Chrome>(id))
            .expect("header");
        assert_eq!(title, "Build");
        assert_eq!(chrome.title_weight, weight);
        let leading = step % 3 == 0 && !cfg!(any(exact_host_appkit, exact_android_canvas));
        assert_eq!(chrome.title_mode, if leading { 2 } else { 0 });
        assert_eq!(chrome.subtitle == 0, subtitle.is_none());
        assert_eq!(
            h.scene
                .row::<exact_scene::Text>(chrome.subtitle)
                .map(|(_, value)| value.as_str()),
            subtitle
        );
    }
    assert_eq!(plan.component_uses.len(), 2);
}

#[test]
fn a_linked_row_keeps_its_text_out_of_the_subtitle() {
    for (attr, subtitle) in [
        (r#"href="/""#, "Running"),
        (r#"role="link""#, "Running"),
        (r#"href="""#, "Details"),
    ] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
component App:
  view:
    main navigationBack="back" width="100%" height="100%":
      column navigationKey="1" navigationBar="auto":
        header:
          h2 "Build"
          view height=4 visibility="hidden"
          row {attr}:
            text "Space" visibility="hidden"
            text "Details"
          text "Running"
"#
        ))
        .unwrap();
        let (h, _) = host(&plan);
        let (chrome, title) = h
            .scene
            .all_reading_order()
            .into_iter()
            .find_map(|id| h.scene.row::<exact_scene::Chrome>(id))
            .unwrap();
        assert_eq!(title, "Build");
        assert_eq!(
            h.scene.row::<exact_scene::Text>(chrome.subtitle).unwrap().1,
            subtitle,
            "{attr}"
        );
    }
}

#[cfg(exact_scene_admission)]
#[test]
fn metadata_preserves_the_native_header_and_primary_scroll() {
    let source = r#"routes nav:
  home "/"
component App:
  view:
    main navigationBack="back" width="100%" height="100%":
      column navigationKey="1" navigationScroll="rows":
        head title="History"
        head description="Section list"
        header:
          text "Sections" role="heading" aria-level=1
        scroll id="rows" flex=1 min-height=0:
          text "Places"
"#;
    for (before, projects) in [("", true), ("view height=10", false)] {
        let plan = contract::compile(&source.replace(
            "        header:",
            &format!("        {before}\n        header:"),
        ))
        .unwrap();
        let (h, _) = host(&plan);
        let (chrome, title) = h
            .scene
            .all_reading_order()
            .into_iter()
            .find_map(|id| h.scene.row::<exact_scene::Chrome>(id))
            .expect("route");
        assert_ne!(chrome.scroll, 0);
        assert_eq!(chrome.header != 0, projects, "{before}");
        if projects {
            assert_eq!(title, "Sections");
            assert_eq!(chrome.title_mode, 1);
            assert!(h.scene.row::<exact_scene::Covered>(chrome.header).is_some());
        }
    }
}

/// A host that draws no native bar keeps a route's header and the root tablist where they
/// are authored, and a host with a bar has both covered. Built without canvas images, as an
/// app that shows none is. Seed: the tab bar covering the tablist whenever an app shows no
/// images leaves the tablist covered for a host that draws it.
#[test]
fn a_host_that_draws_its_bars_keeps_the_header_and_tablist_uncovered() {
    let source = r#"routes nav:
  tab chats "/"
  tab settings "/settings"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%":
      column flex=1 navigationKey=`${top(nav).id}` navigationBar="auto":
        header testId="header":
          text "Chats" role="heading" aria-level=1
        text "body"
      row role="tablist" testId="tabs" height=56:
        button role="tab" aria-selected=(nav.tab == "chats") press=pick("chats") flex=1:
          image "symbol:home" width=22 height=22
          text "Chats"
        button role="tab" aria-selected=(nav.tab == "settings") press=pick("settings") flex=1:
          image "symbol:gear" width=22 height=22
          text "Settings"
"#;
    let plan = contract::compile(source).unwrap();
    for drawn in [false, true] {
        let mut h = crate::failure_tests::Host::new(&plan);
        h.engine.set_drawn_bars(drawn);
        h.engine.open("/").unwrap();
        h.apply(&Op::Present);
        for name in ["header", "tabs"] {
            let node = h.node(name);
            let covered = h.scene.row::<exact_scene::Covered>(node).is_some();
            // AppKit draws the authored tabs, and a toolbar in place of the header.
            let replaced = !drawn && !(name == "tabs" && cfg!(exact_host_appkit));
            assert_eq!(covered, replaced, "{name} with drawn bars {drawn}");
        }
    }
}

#[test]
// AppKit keeps the title of a window where the system puts it, and the Android bar does not
// read the title's alignment.
#[cfg(not(any(exact_host_appkit, exact_android_canvas)))]
fn leading_title_requires_the_heading_to_supply_its_own_alignment() {
    let plan = contract::compile(
        r#"routes nav:
  home "/"
component App:
  state own = false
  action toggle:
    own = !own
  view:
    main:
      column navigationKey="1":
        header text-align="start":
          h2 "Build" text-align=(own ? "start" : none)
        button "Change" press=toggle testId="toggle"
"#,
    )
    .unwrap();
    let (mut h, _) = host(&plan);
    for (step, mode) in [0, 2, 0].into_iter().enumerate() {
        if step > 0 {
            h.apply(&Op::Press("toggle"));
            h.apply(&Op::Take);
            h.apply(&Op::Present);
        }
        let (chrome, _) = h
            .scene
            .all_reading_order()
            .into_iter()
            .find_map(|id| h.scene.row::<exact_scene::Chrome>(id))
            .unwrap();
        assert_eq!(chrome.title_mode, mode, "step {step}");
    }
}

// The Android bar has no title segments.
#[cfg(not(exact_android_canvas))]
#[test]
fn a_header_publishes_its_tabs_as_title_segments() {
    let plan = contract::compile(
        r#"routes nav:
  home "/"
component App:
  state tab = "deck"
  action show(name: string):
    tab = name
  view:
    main:
      column navigationKey="1":
        header:
          h2 "Kanji"
          row role="tablist" testId="list":
            button "Deck" role="tab" aria-selected=(tab == "deck") press=show("deck") testId="deck"
            text "New" role="status"
            button "Old" role="tab" display="none" press=show("old") testId="old"
            button "Cards" role="tab" aria-selected=(tab == "cards") press=show("cards") testId="cards"
            button "Add" press=show("cards") testId="add"
          button "Edit" press=show("deck") testId="edit"
        row role="tablist":
          button "Due" role="tab" press=show("deck") testId="due"
"#,
    )
    .unwrap();
    let (mut h, _) = host(&plan);
    let list = h.node("list");
    let flags = |h: &mut super::Host, name: &str| {
        let id = h.node(name);
        let row = h.scene.row::<exact_scene::ChromeItem>(id);
        row.map(|(item, _)| (item.flags, item.ordinal, item.results))
    };
    const SEGMENT: u32 = 1 << 17;
    const SELECTED: u32 = 1 << 9;
    for (deck, cards) in [(SELECTED, 0), (0, SELECTED)] {
        assert_eq!(flags(&mut h, "deck"), Some((SEGMENT | deck, 0, list)));
        assert_eq!(flags(&mut h, "cards"), Some((SEGMENT | cards, 1, list)));
        // The page no longer shows the header, so a button in the list stays within reach.
        assert_eq!(flags(&mut h, "add"), Some((SEGMENT, 2, list)));
        assert_eq!(flags(&mut h, "edit"), Some((1, 0, 0)));
        assert_eq!((flags(&mut h, "old"), flags(&mut h, "due")), (None, None));
        h.apply(&Op::Press("cards"));
        h.apply(&Op::Take);
        h.apply(&Op::Present);
    }
}

/// The navigation root can carry the key of its top page. It has no bar of its own.
#[test]
fn only_a_page_gives_its_header_and_toolbar_to_a_bar() {
    use exact_scene::{Chrome, ChromeItem, Covered};
    let source = r#"routes nav:
  home "/"
  item "/item"

component App:
  state count = 0
  action add:
    count = count + 1
  action open:
    nav = push(nav, "/item")
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%":
      header testId="shared":
        h2 `Shared ${count}`
        button "Add" press=add testId="shared-add"
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header testId=`page-${e.name}`:
            h2 e.name
            button "Open" press=open testId=`open-${e.name}`
      row role="toolbar" toolbarPlacement="bottom" testId="shared-tools":
        button "Count" press=add testId="shared-count"
"#;
    let plan = contract::compile(source).unwrap();
    let (mut h, _) = host(&plan);
    let check = |h: &mut Host, top: &str| {
        let shared = h.node("shared");
        for id in [shared, h.node("shared-tools")] {
            let covered = h.scene.row::<Covered>(id);
            assert!(
                covered.is_none(),
                "the page draws the shared box over {top}"
            );
        }
        for id in [h.node("shared-add"), h.node("shared-count")] {
            assert!(h.scene.row::<ChromeItem>(id).is_none());
            assert!(
                !h.scene.inert(id),
                "a shared button takes a press over {top}"
            );
        }
        let root = h.scene.parent(shared).unwrap();
        let (bar, _) = h.scene.row::<Chrome>(root).unwrap();
        assert_eq!((bar.bar, bar.header), (2, 0));
        let (page, open) = (
            h.node(&format!("page-{top}")),
            h.node(&format!("open-{top}")),
        );
        assert!(h.scene.row::<Covered>(page).is_some());
        assert!(h.scene.row::<ChromeItem>(open).is_some());
    };
    check(&mut h, "home");
    for (press, top) in [("shared-add", "home"), ("open-home", "item")] {
        h.apply(&Op::Press(press));
        h.apply(&Op::Present);
        check(&mut h, top);
    }
}

/// A Mac window shows this header in its toolbar.
#[test]
fn a_root_without_pages_draws_its_header_on_ios() {
    let source = r#"routes nav:
  home "/"

component App:
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      header testId="header":
        h2 "Only screen"
      text "Body"
"#;
    let (mut h, _) = host(&contract::compile(source).unwrap());
    let header = h.node("header");
    let covered = h.scene.row::<exact_scene::Covered>(header).is_some();
    assert_eq!(covered, cfg!(exact_host_appkit));
}

#[test]
fn every_look_of_the_bar_reaches_the_scene_and_can_change() {
    use exact_scene::Chrome;
    let source = r#"routes nav:
  home "/"

component App:
  state look = "auto"
  action to(value: string):
    look = value
  view:
    main navigationBack="back" width="100%" height="100%":
      column navigationKey="1" navigationBar=look:
        header:
          text "Home" role="heading"
        for word in ["none", "transparent", "clear", "opaque", "auto"] key=word:
          button word press=to(word) testId=word
"#;
    let (mut h, _) = host(&contract::compile(source).unwrap());
    let read = |h: &Host| {
        let ids = h.scene.all_reading_order();
        ids.into_iter()
            .find_map(|id| h.scene.row::<Chrome>(id))
            .map(|(bar, _)| (bar.bar == 2, bar.mode))
            .unwrap()
    };
    let first = read(&h);
    assert_eq!(first.1, 0);
    for (word, mode) in [
        ("none", 1),
        ("transparent", 2),
        ("clear", 3),
        ("opaque", 4),
        ("auto", 0),
    ] {
        h.apply(&Op::Press(word));
        h.apply(&Op::Present);
        assert_eq!(read(&h), (mode == 1 || first.0, mode), "{word}");
    }
}

#[test]
fn a_tab_publishes_a_remote_image_as_its_icon() {
    use exact_engine_api::{Event, Verdict};
    use exact_scene::{Covered, NativeEvent, Paint, TabBarItem, Target};
    let app = r#"routes nav
  tab chats "/"
  tab profile "/profile"
component App
  state avatar = "https://example.org/a"
  state events = 0
  action loaded
    events = events + 1
  action failed(message: string)
    events = events - 1
  action change(url: string)
    avatar = url
  action pick(name: string)
    nav = select(nav, name)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%"
      column flex=1 navigationKey=`${top(nav).id}` navigationBar="auto"
        text "Source" input=change testId="url"
        text `Count ${events}` testId="count"
      row role="tablist" height=56 testId="bar" display=(events == 1 ? "none" : "flex")
        button role="tab" press=pick("chats")
          image "symbol:home" width=22 height=22
          text "Chats"
        button role="tab" aria-label="Your profile" disabled=true press=pick("profile") testId="profile"
          image avatar testId="avatar" width=22 height=22 border-radius=(events == 0 ? "50%" : "0%") load=loaded error=failed
          text "Me"
"#;
    let open = |plan: &exact_plan::Plan, drawn| {
        let mut inputs = crate::failure_tests::test_host(crate::DEFAULT_VIEWPORT);
        inputs.column = exact_core_plan::StyleColumn::Ios;
        let mut h = crate::failure_tests::Host {
            engine: crate::CoreEngine::new(plan, 7, inputs).unwrap(),
            scene: Default::default(),
            last: None,
        };
        h.engine.set_drawn_bars(drawn);
        h.engine.open("/").unwrap();
        h.apply(&Op::Present);
        h
    };
    let plan = contract::compile(app).unwrap();
    let mut h = open(&plan, false);
    let (tab, image, count) = (h.node("profile"), h.node("avatar"), h.node("count"));
    assert!(exact_core_link::native_tabs(&plan, true).remote_icons);
    assert_eq!(h.scene.name(tab).as_deref(), Some("Your profile"));
    if cfg!(exact_tab_images) {
        let row = h.scene.row::<TabBarItem>(tab).unwrap();
        assert_eq!(row.1, "2:Me21:https://example.org/a0:");
        for (kind, text) in [
            (NativeEvent::Load, "Count 1"),
            (NativeEvent::ImageError, "Count 0"),
        ] {
            let paint = h.scene.row::<Paint>(image);
            let radius = if kind == NativeEvent::Load { 11. } else { 0. };
            assert_eq!(paint.map_or(0., |(p, _)| p.top_left_x), radius);
            let revision = h.scene.header.revision;
            let generation = h.scene.item(image).unwrap().node.generation;
            let target = Target::new(revision, image, generation);
            assert!(h.engine.navigable(target, NativeEvent::Activate).is_none());
            let input = Box::new(Event::Native {
                target,
                kind,
                request: 0,
                value: String::new(),
            });
            let shown = Event::Shown {
                revision,
                generation,
                input,
            };
            let input = h.engine.admit_shown_input(shown, true).unwrap();
            assert_eq!(h.engine.post(input), Verdict::Queued);
            assert_eq!(h.engine.run(), Verdict::Accepted);
            h.apply(&Op::Present);
            assert_eq!(h.scene.row::<exact_scene::Text>(count).unwrap().1, text);
        }
        #[cfg(exact_engine_development)]
        {
            h.engine.replace_design_plan(&plan.encode()).unwrap();
            h.apply(&Op::Present);
            assert!(h.scene.row::<Covered>(image).is_some());
            assert!(h.scene.row::<TabBarItem>(tab).is_some());
        }
    } else {
        assert!(h.scene.row::<TabBarItem>(tab).is_none());
        assert!(h.scene.row::<Covered>(image).is_none());
    }
    for (src, native) in [
        ("symbol:person", true),
        ("symbol:sf/https://example.org/a", true),
        ("assets/https.png", true),
        ("https://-é.example/avatar.png", false),
        ("https://a..é/avatar.png", false),
        ("https://é.example/a.png", false),
        ("https://xn--9ca.example/a.png", true),
        ("https://example.org/é", false),
        ("https://example.org/%C3%A9", true),
        ("https://example.org/a%2Eb?%41", true),
        ("https://a-b.example:443/~a_b-9?q", true),
        ("https://example.org/u/1?v=4&s=64", true),
        ("https://example.org/!$&'()*+,;=:@/a?/b?c=d+e@f", true),
        ("https://example.org/a#b", false),
        ("https://example.org/%", false),
        ("https://example.org/%0x", false),
        ("https://example.org/a[b]", false),
        ("https://example.org:65536/", false),
        ("https://example.org:/", false),
        ("https://user@host:443/a", false),
        ("https://[::1]/a", false),
        ("https://host./a", false),
        ("https://a..b/a", false),
        ("https://-a/a", false),
        ("https://a-/a", false),
        ("https://", false),
        ("https:///x", false),
        ("https://:443/a", false),
        ("HTTPS://host", false),
        ("http://host", false),
        ("//host/x", false),
        ("data:,x", false),
        ("", false),
        (" https://host", false),
        ("https://host/x ", false),
        ("https://bad host", false),
        ("https://host:bad", false),
        ("https://%zz", false),
        ("https://{bad}/a.png", false),
        ("https://[broken@host/a.png", false),
        ("https://example.org/b", true),
    ] {
        let literal = app.replace("image avatar", &format!("image {src:?}"));
        let plan = contract::compile(&literal).unwrap();
        let tabs = exact_core_link::native_tabs(&plan, true);
        assert_eq!(tabs.bar, native, "{src:?}");
        let remote = native && src.starts_with("https:");
        assert_eq!(tabs.remote_icons, remote);
        let native = native && (!remote || cfg!(exact_tab_images));
        let literal = open(&plan, false);
        h.apply(&Op::Type("url", src.into()));
        h.apply(&Op::Present);
        for scene in [&literal.scene, &h.scene] {
            assert_eq!(scene.row::<TabBarItem>(tab).is_some(), native, "{src:?}");
            assert_eq!(
                scene.row::<Covered>(image).is_some(),
                remote && native,
                "{src:?}"
            );
        }
        if remote {
            let canvas = open(&plan, true);
            assert!(canvas.scene.row::<TabBarItem>(tab).is_none());
            assert!(canvas.scene.row::<Covered>(image).is_none());
        }
    }
    if cfg!(exact_tab_images) {
        let row = h.scene.row::<TabBarItem>(tab).unwrap();
        assert_eq!(row.1, "2:Me21:https://example.org/b0:");
    }
    // The bar would fetch a picture that may only come from the cache.
    let cached = app.replace("image avatar", r#"image avatar loading="only-if-cached""#);
    let cached = open(&contract::compile(&cached).unwrap(), false);
    assert!(cached.scene.row::<TabBarItem>(tab).is_none());
    assert!(cached.scene.row::<Covered>(image).is_none());
}

#[test]
fn the_first_shown_list_is_the_native_bar() {
    use exact_scene::TabBar;
    let source = r#"routes nav
  tab home "/"
  tab saved "/saved"
component App
  state wide = false
  action pick(name: string)
    nav = select(nav, name)
  action turn
    wide = !wide
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      column flex=1 navigationKey=`${top(nav).id}` navigationBar="auto"
        button "Turn" press=turn testId="turn"
      column display=(wide ? "flex" : "none")
        row role="tablist" height=56 testId="top"
          button role="tab" press=pick("home")
            image "ICON" width=22 height=22
            text "Home"
          button role="tab" press=pick("saved")
            image "symbol:star" width=22 height=22
            text "Saved"
      row role="tablist" height=56 testId="bottom" display=(wide ? "none" : "flex")
        button role="tab" press=pick("home")
          image "symbol:house" width=22 height=22
          text "Home"
        button role="tab" press=pick("saved")
          image "symbol:star" width=22 height=22
          text "Saved"
"#;
    for (icon, eligible) in [
        ("symbol:house", true),
        ("https://example.org/me.png", cfg!(exact_tab_images)),
    ] {
        let plan = contract::compile(&source.replace("ICON", icon)).unwrap();
        let (mut h, _) = host(&plan);
        let bar = |h: &crate::failure_tests::Host| {
            let (id, row) = h
                .scene
                .all_reading_order()
                .into_iter()
                .find_map(|id| Some((id, h.scene.row::<TabBar>(id)?)))
                .unwrap();
            (id, row.0.hidden)
        };
        let (top, bottom) = (h.node("top"), h.node("bottom"));
        for wide in [false, true, false] {
            let shown = if wide && eligible { top } else { bottom };
            assert_eq!(bar(&h), (shown, u32::from(wide && !eligible)), "{icon}");
            h.apply(&Op::Press("turn"));
            h.apply(&Op::Take);
            h.apply(&Op::Present);
        }
    }
}

#[test]
fn a_tab_publishes_the_icon_of_a_shared_component() {
    let source = r#"routes nav:
  tab home "/"
  tab saved "/saved"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}`:
      column flex=1 navigationKey=`${top(nav).id}`:
        text "Page"
      row role="tablist" height=56:
        button role="tab" appearance="none" press=pick("home") testId="home":
          Icon(src="assets/home.png")
          text "Home"
        button role="tab" appearance="none" press=pick("saved") testId="saved":
          Icon(src="assets/saved.png")
          text "Saved"
component Icon(src: string):
  derive url = src
  view:
    image url alt="" width=22 height=22
"#;
    for (folder, bundled) in [("assets/", true), ("https://example.com/", false)] {
        let plan = contract::compile(&source.replace("assets/", folder)).unwrap();
        assert_eq!(plan.component_uses.len(), 2);
        assert!(exact_core_link::native_tabs(&plan, true).bar);
        assert_eq!(exact_core_link::plan_uses_native_tab_bar(&plan), bundled);
        if !bundled && cfg!(not(exact_tab_images)) {
            continue;
        }
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        h.apply(&Op::Present);
        for (id, title) in [("home", "4:Home"), ("saved", "5:Saved")] {
            let tab = h.node(id);
            let (_, spec) = h.scene.row::<exact_scene::TabBarItem>(tab).unwrap();
            let src = format!("{folder}{id}.png");
            assert_eq!(*spec, format!("{title}{}:{src}0:", src.len()));
        }
    }
}

#[test]
fn only_the_marked_search_tab_stands_apart() {
    let source = r#"routes nav:
  tab home "/"
  tab find "/find"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}`:
      column flex=1 navigationKey=`${top(nav).id}`:
        text "Page"
      row role="tablist" height=56:
        button role="tab" press=pick("home") testId="home":
          image "symbol:home"
          text "Home"
        button role="tab" rel="search" tabPlacement="separate" press=pick("find") testId="find":
          image "symbol:search"
          text "Find"
"#;
    for (source, apart) in [
        (source.to_owned(), true),
        (source.replace(r#" tabPlacement="separate""#, ""), false),
    ] {
        let mut h = Host::new(&contract::compile(&source).unwrap());
        h.apply(&Op::Open("/"));
        h.apply(&Op::Present);
        let flags = ["home", "find"].map(|id| {
            let tab = h.node(id);
            let row = h.scene.row::<exact_scene::TabBarItem>(tab);
            row.unwrap().0.flags & (1 << 2 | 1 << 5)
        });
        assert_eq!(flags, [0, 1 << 2 | u32::from(apart) << 5]);
    }
}

#[test]
fn sidebar_favorites_keep_the_deck_visit() {
    use exact_scene::TabBarItem;
    let plan =
        contract::compile(include_str!("../../../../apps/duo-lab/favorites.contract")).unwrap();
    let mut h = if cfg!(exact_host_appkit) {
        Host::new(&plan)
    } else {
        uikit_host(&plan)
    };
    h.apply(&Op::Open("/review"));
    h.apply(&Op::Present);
    let link = h.node("deck-42");
    let new = h.node("new");
    for (name, flag) in [("profile", 1024), ("sync", 2048), ("pinned", 4096)] {
        let node = h.node(name);
        let item = h.scene.row::<TabBarItem>(node).unwrap().0;
        assert_eq!(item.flags, flag);
        assert_eq!(item.bar, h.scene.row::<TabBarItem>(link).unwrap().0.bar);
        assert!(!h.scene.inert(node));
    }
    let visit = |h: &Host| {
        h.scene
            .entries()
            .into_iter()
            .filter(|(e, _)| e.presented_stack != 0 && e.modal_group == 0)
            .map(|(e, _)| e.visit)
            .max()
            .unwrap()
    };
    let pinned = h.node("pinned");
    let owner = exact_engine_api::ContentOwnerId {
        node: pinned,
        generation: h.scene.item(pinned).unwrap().node.generation,
    };
    let sample = exact_engine_api::OwnerSample {
        width: 234.,
        height: 456.,
        safe_area: Default::default(),
        cover: 0,
    };
    assert_eq!(
        h.engine.update_owner(owner, Some(sample)),
        Verdict::Accepted
    );
    h.apply(&Op::Take);
    h.apply(&Op::Present);
    let frame = &h.scene.item(pinned).unwrap().node;
    assert_eq!((frame.x, frame.y, frame.width), (0., 0., 234.));
    assert!(frame.height > 0. && frame.height < 456.);
    assert_eq!(h.engine.update_owner(owner, Some(sample)), Verdict::Idle);
    assert!(h.scene.inert(link));
    assert!(h.scene.native_chrome_control_exposed(link));
    use exact_engine_api::{Event, Verdict};
    let generation = h.scene.item(link).unwrap().node.generation;
    let event = Event::Native {
        target: exact_scene::Target::new(h.scene.header.revision, link, generation),
        kind: exact_scene::NativeEvent::Navigate,
        request: 0,
        value: h.scene.row::<exact_scene::Href>(link).unwrap().1.clone(),
    };
    assert_eq!(h.engine.post(event), Verdict::Queued);
    assert_eq!(h.engine.run(), Verdict::Accepted);
    h.apply(&Op::Present);
    assert_eq!(h.engine.url(), "/deck/42");
    let before = visit(&h);
    for action in ["insert", "rename", "new", "cancel"] {
        h.apply(&Op::Press(action));
        h.apply(&Op::Present);
        assert_eq!(h.node("deck-42"), link);
        if action == "new" {
            assert_eq!(h.engine.url(), "/new");
            let count = h.node("count");
            assert_eq!(
                h.scene.row::<exact_scene::Text>(count).unwrap().1,
                "New Deck 1"
            );
            assert!(!h.scene.native_chrome_control_exposed(new));
        } else {
            assert_eq!(h.engine.url(), "/deck/42");
            assert_eq!(visit(&h), before);
            assert!(h.scene.native_chrome_control_exposed(new));
        }
    }
    let (row, spec) = h.scene.row::<TabBarItem>(link).unwrap();
    assert_eq!(row.ordinal, 1);
    assert_eq!(spec, "10:Bird calls8:/deck/420:");
}

#[test]
fn editable_tabs_publish_the_same_keys_after_translation_and_insertion() {
    for (version, source) in [
        (
            "v1",
            include_str!("../../../../apps/apple-tabs/custom-v1.contract"),
        ),
        (
            "v2",
            include_str!("../../../../apps/apple-tabs/custom-v2.contract"),
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut h = Host::new(&plan);
        h.apply(&Op::Open("/"));
        h.apply(&Op::Present);
        for (key, placement) in [
            ("library", "fixed"),
            ("history", ""),
            ("stats", "optional"),
            ("search", ""),
        ] {
            let tab = h.node(&format!("{version}-{key}"));
            let (row, spec) = h.scene.row::<exact_scene::TabBarItem>(tab).unwrap();
            assert!(
                spec.ends_with(&format!(
                    "9:workspace{}:{key}{}:{placement}",
                    key.len(),
                    placement.len()
                )),
                "{spec}"
            );
            assert_eq!(row.flags & 4 != 0, key == "search");
        }
    }
}

#[test]
fn compact_tabs_keep_the_history_visit() {
    use exact_scene::TabBarItem;
    let plan =
        contract::compile(include_str!("../../../../apps/duo-lab/compact.contract")).unwrap();
    for initial in [1000., 390.] {
        let mut h = Host::new(&plan);
        h.apply(&Op::Resize(initial));
        h.apply(&Op::Open("/history/42"));
        let mut visits = None;
        for width in [initial, 390., 1000.] {
            h.apply(&Op::Resize(width));
            h.apply(&Op::Present);
            assert_eq!(h.engine.url(), "/history/42");
            let id = h.node("tab-history");
            let history = h.scene.row::<TabBarItem>(id).unwrap().0;
            assert_eq!(history.flags & 1, 1);
            assert_eq!(history.flags >> 16, 1);
            let stack: Vec<_> = h
                .scene
                .entries()
                .into_iter()
                .filter(|(e, _)| e.presented_stack != 0)
                .map(|(e, _)| e.visit)
                .collect();
            assert_eq!(stack.len(), 2);
            assert_eq!(visits.get_or_insert_with(|| stack.clone()), &stack);
        }
        h.apply(&Op::Back);
        assert_eq!(h.engine.url(), "/history");
        h.apply(&Op::Press("tab-library"));
        assert_eq!(h.engine.url(), "/");
    }
}

#[test]
fn compact_tabs_expose_history_while_library_is_hidden() {
    let source = include_str!("../../../../apps/duo-lab/compact.contract").replace(
        r#"id="library""#,
        r#"id="library" display=(nav.tab == "history" ? "none" : "flex")"#,
    );
    let plan = contract::compile(&source).unwrap();
    let mut h = Host::new(&plan);
    for (url, parent) in [("/history/42", 0), ("/", 1)] {
        h.apply(&Op::Open(url));
        h.apply(&Op::Present);
        let id = h.node("tab-history");
        let row = h.scene.row::<exact_scene::TabBarItem>(id).unwrap().0;
        assert_eq!(row.flags >> 16, parent);
    }
}

#[test]
fn rename_inline_title() {
    use exact_engine_api::{Event, ShownInputs, Verdict};
    use exact_scene::{Chrome, ChromeItem, NativeEvent, Target};
    let source = r#"routes nav:
  home "/"
component App:
  state name = "Alpine"
  action rename(key: string, value: string):
    name = key + value
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` testId="route":
          header:
            input type="text" toolbarPlacement="title" value=name change=rename("A: ") aria-label="Deck name" testId="name"
"#;
    let flags = ["readonly", "disabled"].map(|attr| {
        let locked = source.replace("value=name", &format!("{attr}=true value=name"));
        let plan = contract::compile(&locked).unwrap();
        let (mut h, _) = host(&plan);
        let node = h.node("name");
        h.scene.row::<ChromeItem>(node).unwrap().0.flags
    });
    assert_eq!(flags, [(1 << 25) | 2; 2]);
    let plan = contract::compile(source).unwrap();
    let (mut h, _) = host(&plan);
    let node = h.node("name");
    let route = h.node("route");
    assert_eq!(h.scene.row::<Chrome>(route).unwrap().1, "Alpine");
    assert_eq!(h.scene.row::<ChromeItem>(node).unwrap().0.route, route);
    let target = Target::new(
        h.scene.header.revision,
        node,
        h.scene.item(node).unwrap().node.generation,
    );
    let input = Event::Native {
        target,
        kind: NativeEvent::ControlChange,
        request: 0,
        value: "Summit".into(),
    };
    let shown = h.engine.shown_identity();
    assert_eq!(
        h.engine
            .post_shown_at(shown, target.revision, target.generation, input, 1.),
        Verdict::Queued
    );
    assert_eq!(h.engine.run(), Verdict::Accepted);
    h.apply(&Op::Present);
    assert_eq!(h.scene.row::<Chrome>(route).unwrap().1, "A: Summit");
}

#[test]
fn a_header_select_is_a_bar_item_only_when_the_host_replaces_the_header() {
    use exact_scene::{ChromeItem, Covered, Text};
    let source = r#"routes nav:
  home "/"
component App:
  state mode = "system"
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header testId="header":
            select bind=mode aria-label="Mode" testId="before":
              option "System" value="system"
            h2 "Style"
            row role="group":
              select bind=mode aria-label="Style" testId="after" disabled=true:
                option "System" value="system"
"#;
    let grouped = source.replacen(
        "option ",
        "optgroup label=\"Modes\":\n                option ",
        1,
    );
    for (app, drawn, projected) in [
        (source, false, true),
        (source, true, false),
        (&grouped, false, false),
    ] {
        let mut h = uikit_host(&contract::compile(app).unwrap());
        h.engine.set_drawn_bars(drawn);
        h.engine.open("/").unwrap();
        h.apply(&Op::Present);
        let header = h.node("header");
        assert_eq!(h.scene.row::<Covered>(header).is_some(), projected);
        for (id, flags) in [("before", 0), ("after", 3)] {
            let node = h.node(id);
            assert_eq!(h.scene.row::<Text>(node).unwrap().1, "system");
            assert_eq!(
                h.scene
                    .row::<ChromeItem>(node)
                    .map(|(item, _)| item.flags & 3),
                projected.then_some(flags)
            );
        }
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn only_visible_adaptive_tabs_take_the_pane_from_a_custom_sidebar() {
    use exact_scene::{TabBar, TabBarItem};
    let source = r#"routes nav:
  tab home "/"
  tab find "/find"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}`:
      aside toolbarPlacement="sidebar" testId="aside":
        column aria-label="Filters" testId="filters":
          text "Filter"
      column flex=1 navigationKey=`${top(nav).id}`:
        text "Page"
      row role="tablist" testId="tabs" height=56:
        button role="tab" press=pick("home"):
          image "symbol:home"
          text "Home"
        button role="tab" press=pick("find"):
          image "symbol:search"
          text "Find"
"#;
    for (placement, custom) in [
        ("", true),
        (r#"toolbarPlacement="sidebar-adaptable""#, false),
        (
            r#"toolbarPlacement="sidebar-adaptable" display="none""#,
            true,
        ),
    ] {
        let plan = contract::compile(&source.replace("height=56", placement)).unwrap();
        let (mut h, _) = host(&plan);
        let tabs = h.node("tabs");
        let aside = h.node("aside");
        let filters = h.node("filters");
        assert!(h.scene.row::<TabBar>(tabs).is_some(), "{placement}");
        assert_eq!(
            h.scene.row::<TabBarItem>(aside).is_some(),
            custom,
            "{placement}"
        );
        assert!(h.scene.row::<TabBarItem>(filters).is_none(), "{placement}");
    }
}

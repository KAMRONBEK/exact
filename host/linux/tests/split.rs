#![cfg(debug_assertions)]
use exact_linux::Host;

#[path = "support/panes.rs"]
mod panes;

struct Driver {
    host: Host,
}

impl Driver {
    fn launch(source: &str, url: &str, width: u32) -> Self {
        let plan = contract::compile(source).unwrap();
        let mut d = Self {
            host: Host::boot(plan, url, (), (), (width, 200)).unwrap(),
        };
        d.show();
        d
    }

    fn show(&mut self) {
        self.host.frame().unwrap();
    }

    fn key(&mut self, key: &'static str) {
        self.host.stroke(key, Default::default(), false).unwrap();
        self.show();
    }

    fn click(&mut self, x: i32, y: i32) {
        self.host.pointer_down(x as f32, y as f32).unwrap();
        self.host.pointer_up(x as f32, y as f32).unwrap();
        self.show();
    }

    fn width(&mut self, width: u32) {
        self.host.resize((width, 200)).unwrap();
        self.show();
    }

    fn wheel(&mut self, x: i32, y: i32) {
        self.host.wheel(x as f32, y as f32, 30.).unwrap();
        self.show();
    }
}

#[test]
#[cfg(all(
    any(target_os = "macos", target_os = "linux"),
    target_pointer_width = "64",
    not(any(
        feature = "desktop-audio",
        feature = "loopback",
        feature = "commands",
        feature = "copy-output",
        feature = "text-export",
        feature = "shortcut-menu",
        feature = "follow-end",
        feature = "range-text",
        feature = "pointing",
        feature = "videos"
    ))
))]
fn unsplit_hello_keeps_its_storage() {
    let hello = "component Hello:\n  view:\n    text \"Hello world\"\n";
    let d = Driver::launch(hello, "/", 667);
    assert!(std::mem::size_of_val(d.host.companion()) <= 104);
    // The engine for Linux also caches the sites of repeated rows inline.
    let cache = if cfg!(target_os = "linux") { 32 } else { 0 };
    // Only an app that saves pictures of its Rust canvases links their queue.
    let captures = if cfg!(feature = "surface-snapshots") {
        std::mem::size_of::<Vec<u8>>()
    } else {
        0
    };
    // This build links every optional part of the engine. A product without a kept
    // mutation leaves out its 272 bytes.
    let kept = 272;
    let size = std::mem::size_of_val(&d.host) - cache - captures - kept;
    assert!(size <= 6600, "the host takes {size} bytes inline");
}

#[test]
fn installed_split_checks_the_same_reader_as_source() {
    let mut plan = contract::compile(include_str!("split.contract")).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let app = exact_linux_api::describe(root, &plan, true).unwrap();
    let load = |p: &exact_plan::Plan| {
        let bytes = exact_linux_api::encode(&app, p).unwrap();
        exact_linux_api::decode_desktop::<false, false>(&bytes)
    };
    load(&plan).unwrap();
    panes::break_split_index(&mut plan);
    assert!(load(&plan).unwrap_err().contains("viewport-fields"));
}

impl Driver {
    /// Where the detail starts, by the colours on both sides of that edge.
    fn edge(&mut self) -> u32 {
        let frame = self.host.frame().unwrap();
        let row: Vec<_> = (0..1000).map(|x| frame.pixel(x, 140).unwrap()).collect();
        let edge = row.iter().take_while(|&&p| p == 0xffaa2200).count();
        assert!(row[edge..].iter().all(|&p| p == 0xff003399), "{edge}");
        edge as u32
    }

    fn at(&self, name: &str) -> exact_linux::Rect {
        let node = self.host.find(name).unwrap();
        let controls = &self.host.presented().unwrap().controls;
        controls.iter().find(|c| c.node == node).expect(name).rect
    }
}

#[test]
fn a_pane_moves_its_columns_when_its_width_changes_at_one_url() {
    let source = include_str!("split-live.contract")
        .replace(
            "component App:",
            "type Size = { height: number }\ncomponent App:\n  resource size = exactViewport() as shape Size",
        )
        .replace("closed ?", "closed || size.height < 160 ?");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let plan = contract::compile(&source).unwrap();
    exact_linux_api::describe(root, &plan, true).unwrap();

    let mut d = Driver::launch(&source, "/detail", 1000);
    let mut seen = vec![("open", d.edge())];
    for _ in 0..2 {
        let at = d.at("turn");
        d.click(at.x + 5, at.y + 5);
        seen.push(("press", d.edge()));
    }
    for _ in 0..2 {
        d.key("[");
        seen.push(("shortcut", d.edge()));
    }
    for height in [150, 200] {
        d.host.resize((1000, height)).unwrap();
        d.show();
        seen.push(("window", d.edge()));
    }
    let expected = [
        ("open", 320),
        ("press", 0),
        ("press", 320),
        ("shortcut", 0),
        ("shortcut", 320),
        ("window", 0),
        ("window", 320),
    ];
    assert_eq!(seen, expected);
    assert_eq!(d.host.url(), "/detail");
}

#[test]
fn split_accepts_only_the_literal_placeholder_outside_a_pane() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for value in [
        r#""none""#,
        "320",
        r#"(splitCollapsed(nav, "home") ? "none" : "placeholder")"#,
    ] {
        let source = include_str!("split.contract")
            .replace("main width", &format!("main navigationSplit={value} width"));
        let plan = contract::compile(&source).unwrap();
        let result = exact_linux_api::describe(root, &plan, true);
        assert!(result.is_err(), "{value}");
    }
}

/// Hosts with native bars cover this header and tablist. Linux draws both.
#[test]
fn the_drawn_header_and_tabs_stay_in_reach() {
    let source = r#"routes nav:
  tab chats "/"
  tab settings "/settings"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%" display="flex" flex-direction="column":
      column flex=1 navigationKey=`${top(nav).id}` navigationBar="auto" navigationSource="photo":
        header testId="header":
          text "Chats" role="heading" aria-level=1
        text "body"
      row role="tablist" height=56:
        button role="tab" aria-selected=(nav.tab == "chats") press=pick("chats") testId="chats" flex=1:
          image "symbol:home" width=22 height=22
          text "Chats"
        button role="tab" aria-selected=(nav.tab == "settings") press=pick("settings") testId="settings" flex=1:
          image "symbol:gear" width=22 height=22
          text "Settings"
"#;
    let mut d = Driver::launch(source, "/", 320);
    let header = d.host.find("header").unwrap();
    assert!(!d.host.snapshot().navigation_covered(header));
    for (tab, url) in [("settings", "/settings"), ("chats", "/")] {
        let node = d.host.find(tab).unwrap();
        let controls = &d.host.presented().unwrap().controls;
        let at = controls.iter().find(|c| c.node == node).expect(tab).rect;
        d.click(at.x + at.w / 2, at.y + at.h / 2);
        assert_eq!(d.host.url(), url);
    }
}

#[test]
fn a_route_without_a_navigation_bar_keeps_its_content_header() {
    let source = r#"routes nav:
  inbox "/"
  compose "/compose"
component App:
  action open:
    nav = push(nav, "/compose")
  view:
    main navigationKey=`${top(nav).id}`:
      if top(nav).name == "inbox":
        button "Open editor" press=open
      else:
        column navigationKey=`${top(nav).id}` navigationBar="none":
          header display="flex":
            text "Editor actions"
          text "Editor body"
"#;
    let render = |source: &str| {
        let mut d = Driver::launch(source, "/", 320);
        d.click(5, 5);
        assert_eq!(d.host.url(), "/compose");
        d.host.frame().unwrap().ppm()
    };
    let header = render(source);
    let row = render(&source.replace("header", "row"));
    assert!(header == row, "the content header should paint like a row");
}

#[test]
fn navigation_bar_modes_control_the_header_above_a_named_scroll_view() {
    for (look, drawn) in [
        ("auto", true),
        ("opaque", true),
        ("none", false),
        ("transparent", false),
        ("clear", false),
    ] {
        let source = format!(
            r##"routes nav:
  home "/"
component App:
  view:
    main navigationKey=`${{top(nav).id}}` width="100%" height="100%":
      column navigationKey=`${{top(nav).id}}` navigationBar="{look}" navigationScroll="body" background-color="#ffffff":
        header testId="heading" height=60 background-color="#ff0000":
          text "Reading" role="heading" aria-level=2
        scroll id="body" height=100:
          text "Page"
"##
        );
        let mut d = Driver::launch(&source, "/", 320);
        assert_eq!(
            d.host.hides(d.host.find("heading").unwrap()),
            look == "none"
        );
        let pixel = d.host.frame().unwrap().pixel(300, 50).unwrap();
        assert_eq!(pixel == 0xffff0000, drawn, "{look}: {pixel:x}");
    }
}

#[test]
fn modal_route_keeps_the_tab_bar_out_of_pointer_and_keyboard_reach() {
    let source = r#"routes nav:
  tab home "/" Home:
    edit "/edit" modal Edit
  tab saved "/saved" Home
component App:
  action pick:
    nav = select(nav, "saved")
  view:
    column width="100%" height="100%":
      main flex=1:
        outlet
      row role="tablist" height=44:
        button "Saved" role="tab" press=pick testId="saved" width=100 height=44
component Home:
  view:
    text "Home"
component Edit:
  action close:
    nav = back(nav)
  view:
    button "Close" press=close testId="close"
"#;
    let mut d = Driver::launch(source, "/edit", 320);
    let close = d.host.find("close").unwrap();
    let stops = [(); 3].map(|_| {
        d.key("Tab");
        d.host.focus()
    });
    d.click(50, 180);
    assert_eq!(
        (stops, d.host.url()),
        ([Some(close); 3], "/edit".to_string())
    );
    d.key("BrowserBack");
    d.click(50, 180);
    assert_eq!(d.host.url(), "/saved");
}

/// An app for a Mac too asks for its sidebar only there. Linux draws the row.
#[test]
fn a_sidebar_for_another_host_is_admitted() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let refused = |role: &str, word: &str| {
        let source = format!(
            r#"component App:
  state wide = false
  view:
    row role="{role}" toolbarPlacement=(wide ? "{word}" : ""):
      text "One"
"#
        );
        let plan = contract::compile(&source).unwrap();
        exact_linux_api::describe(root, &plan, true)
            .err()
            .unwrap_or_default()
    };
    assert_eq!(refused("tablist", "sidebar-adaptable"), "");
    assert!(refused("toolbar", "bottom").contains("`toolbarPlacement`"));
}

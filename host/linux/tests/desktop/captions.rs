use super::*;

fn controls<const N: usize>(source: &str, ids: [&str; N]) -> [Control; N] {
    let plan = contract::compile(source).unwrap();
    #[cfg(feature = "reader-trial")]
    let provider = reader::Documents::default();
    #[cfg(not(feature = "reader-trial"))]
    let provider = ();
    let host = Host::boot(plan, "/", (), provider, (240, 240)).unwrap();
    let targets = ids.map(|id| target(&host, id));
    let frames = replies(host, [Action::End]);
    let mut all = frames.into_iter().next().unwrap().controls;
    targets.map(|target| {
        let at = all.iter().position(|c| c.target == target).unwrap();
        all.swap_remove(at)
    })
}

#[test]
fn seeded_hidden_text_gives_a_caption_neither_words_nor_style() {
    let [plain, first, item, strong] = controls(
        r##"component App:
  state n = 0
  action advance:
    n = n + 1
  view:
    column:
      button press=advance testId="plain":
        text "Save"
      button press=advance testId="first":
        text "Cancel" color="#ff0000" display="none"
        text "Save"
      button press=advance role="menuitem" testId="item":
        text "a draft" color="#ff0000" display="none"
        text "Save"
      button press=advance role="menuitem" testId="strong":
        text "a draft" display="none"
        text:
          strong "Sizes"
        text "›" aria-hidden=true
"##,
        ["plain", "first", "item", "strong"],
    );
    let names = [&plain, &first, &item, &strong].map(|c| &*c.name);
    assert_eq!(names, ["Save", "Save", "Save", "Sizes"]);
    assert_eq!((&*item.title, &*plain.title), ("Save", "Save"));
    assert!(item.runs == plain.runs && item.ink == plain.ink);
    assert_eq!(first.ink, plain.ink);
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_button_release_in_a_scrolled_window() {
    let source = r#"component App
  state log = ""
  action pick(e: MouseEvent)
    log = `${e.clientX} ${e.clientY} ${round(e.offsetX)} ${round(e.offsetY)} ${e.shiftKey} ${e.detail}`
  view
    column
      button "Press" testId="pick" appearance="none" width=120 height=60 press=pick
      text log testId="log"
"#;
    let menu = source.replace("press=pick", "press=pick popovertarget=\"menu\"")
        + r#"      column id="menu" popover="auto" role="menu" position="absolute"
        button "Item" role="menuitem" popovertarget="menu" popovertargetaction="hide"
"#;
    for source in [source, &menu] {
        let [c] = controls(source, ["pick"]);
        assert_eq!(c.menu.is_some(), source == menu);
        let mut host: Host =
            Host::boot(contract::compile(source).unwrap(), "/", (), (), (240, 160)).unwrap();
        host.frame().unwrap();
        for (n, action) in (1..).zip(double_click(&c)) {
            Backend::input(&mut host, action).unwrap();
            host.frame().unwrap();
            assert_eq!(host.text("log"), Some(format!("65 50 25 20 true {n}")));
        }
    }
    #[cfg(all(feature = "commands", feature = "origin"))]
    {
        let link = source.replace("button \"Press\"", "link \"Press\" href=\"/\"");
        let [mut c] = controls(&link, ["pick"]);
        c.link = origin::links::Link::read(&c.meta, 1);
        for (n, action) in (1..).zip(double_click(&c)) {
            let Action::Link(_, request) = action else {
                panic!("the link sent another action")
            };
            let release = request.release.expect("the link dropped its release");
            assert_eq!((release.client, release.detail), ([65., 50.], n));
        }
    }
}

/// The actions two Shift clicks send at (25, 20) in the button, in a window scrolled by 80.
fn double_click(c: &Control) -> [Action; 2] {
    let (tx, rx) = mpsc::channel();
    let mut button = Native::bind(
        c,
        tx,
        Rc::new(Cell::new(0)),
        &Default::default(),
        None,
        #[cfg(feature = "providers")]
        &views::Registry::default(),
    )
    .unwrap();
    button.apply(c, 0, &mut Default::default());
    let fixed = Fixed::new();
    fixed.set_size_request(240, 500);
    fixed.put(&button.widget, 40., 110.);
    let body = gtk4::ScrolledWindow::builder().child(&fixed).build();
    let root = gtk4::Overlay::new();
    root.set_child(Some(&body));
    let title = format!("Press-{}", std::process::id());
    let window = Window::builder()
        .title(&title)
        .child(&root)
        .default_width(260)
        .default_height(160)
        .build();
    window.set_titlebar(Some(&gtk4::HeaderBar::new()));
    window.present();
    composition::wait_for_editor_frame(&window);
    body.vadjustment().set_value(80.);
    composition::wait_for_editor_frame(&window);
    let bounds = root.compute_bounds(&window).unwrap();
    let (dx, dy) = window.surface_transform();
    let x = (dx as i32 + bounds.x() as i32 + 65).to_string();
    let y = (dy as i32 + bounds.y() as i32 + 50).to_string();
    assert!(std::process::Command::new("xdotool")
        .args(["search", "--onlyvisible", "--name", &title])
        .args(["mousemove", "--window", "%1", &x, &y])
        .args(["keydown", "Shift"])
        .args(["click", "--repeat", "2", "--delay", "80", "1"])
        .args(["keyup", "Shift"])
        .status()
        .unwrap()
        .success());
    let actions = [1, 2].map(|n| {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(a) = rx.try_recv() {
                break a;
            }
            assert!(Instant::now() < until, "missing click {n}");
            composition::wait_for_editor_frame(&window);
        }
    });
    window.close();
    actions
}

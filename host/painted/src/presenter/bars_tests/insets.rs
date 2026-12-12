use super::*;

const ROUTE: &str = r#"component App
  view
    main navigationKey="home" navigationBack="" width="100%" height="100%" viewport-fit="cover"
      column navigationKey="home" testId="route" position="absolute" inset=0
        header
          text "Title" role="heading" aria-level=2
        scroll flex=1
          column padding=16
            box testId="card" height=80 width="100%"
"#;

#[test]
fn a_covered_routes_content_clears_only_the_sides_it_leaves_to_the_host() {
    for (style, clear_left, clear_right, root_shifts) in [
        ("", true, true, true),
        (
            r#"-exact-safe-area-ignore="container left""#,
            false,
            true,
            true,
        ),
        (
            r#"-exact-safe-area-ignore="container right""#,
            true,
            false,
            true,
        ),
        (
            r#"-exact-safe-area-ignore="container left right" padding-left="var(--exact-safe-area-inset-left)" padding-right="var(--exact-safe-area-inset-right)""#,
            true,
            true,
            false,
        ),
        (r#"navigationBar="none""#, true, true, true),
    ] {
        let source = ROUTE.replace("testId=\"route\"", &format!("testId=\"route\" {style}"));
        let (mut p, _) = barred(&source);
        for (left, right) in [(52., 0.), (0., 52.), (0., 0.)] {
            let window = Window {
                size: (900., 400.),
                cutout: [0., right, 0., left],
                ..WINDOW
            };
            assert_eq!(p.set_window(window), None);
            let frame = |name| p.host().kernel().node(id(&p, name)).unwrap().frame;
            let start = if clear_left { left } else { 0. };
            let end = if clear_right { right } else { 0. };
            if root_shifts {
                assert_eq!(
                    (frame("route").x, frame("route").width),
                    (start, 900. - start - end),
                    "{style}, cutout {:?}",
                    window.cutout
                );
            } else {
                assert_eq!((frame("route").x, frame("route").width), (0., 900.));
            }
            let card = frame("card");
            assert_eq!(
                (card.x, card.width),
                (16. + start, 868. - start - end),
                "{style}, cutout {:?}",
                window.cutout
            );
        }
    }
}

#[test]
fn a_route_only_clears_the_side_band_that_reaches_its_box() {
    let source = ROUTE.replace("inset=0", "inset=0 left=80 right=24");
    let (mut p, _) = barred(&source);
    for (left, right, x, end) in [(52., 0., 96., 860.), (0., 52., 96., 832.)] {
        assert_eq!(
            p.set_window(Window {
                size: (900., 400.),
                cutout: [0., right, 0., left],
                ..WINDOW
            }),
            None
        );
        let card = p.host().kernel().node(id(&p, "card")).unwrap().frame;
        assert_eq!((card.x, card.x + card.width), (x, end));
    }
}

#[test]
fn positioning_a_route_by_its_local_inset_clears_the_band_once() {
    let source = ROUTE.replace(
        "inset=0",
        r#"inset=0 left="var(--exact-safe-area-inset-left)""#,
    );
    let (mut p, _) = barred(&source);
    assert_eq!(
        p.set_window(Window {
            size: (900., 400.),
            cutout: [0., 0., 0., 52.],
            ..WINDOW
        }),
        None
    );
    assert_eq!(p.rect_of(id(&p, "route")).unwrap().0, 52.);
    assert_eq!(p.rect_of(id(&p, "card")).unwrap().0, 68.);
}

#[test]
fn a_centered_intrinsic_route_settles_against_the_cutout() {
    let source = ROUTE
        .replace(
            "viewport-fit=",
            r#"display="flex" flex-direction="column" align-items="center" viewport-fit="#,
        )
        .replace(r#"position="absolute" inset=0"#, r#"width="max-content""#)
        .replace(
            "        scroll flex=1",
            "        box width=820 height=1\n        scroll flex=1",
        )
        .replace("column padding=16", "column");
    let (mut p, _) = barred(&source);
    assert_eq!(
        p.set_window(Window {
            size: (900., 400.),
            cutout: [0., 0., 0., 52.],
            ..WINDOW
        }),
        None
    );
    let x = p.rect_of(id(&p, "card")).unwrap().0;
    assert!((x - 52.).abs() <= 0.5, "card starts at {x}");
}

#[test]
fn a_sheet_clears_only_the_cutout_that_reaches_its_sides() {
    let source = format!("{ROUTE}      column navigationKey=\"sheet\" navigationPresentation=\"modal\" testId=\"sheet\"\n        box testId=\"child\" height=20\n")
        .replacen("navigationKey=\"home\"", "navigationKey=\"sheet\"", 1);
    let (mut p, _) = barred(&source);
    for (width, clearance) in [(600., 52.), (700., 22.), (800., 0.)] {
        assert_eq!(
            p.set_window(Window {
                size: (width, 400.),
                cutout: [0., 0., 0., 52.],
                ..WINDOW
            }),
            None
        );
        let k = p.host().kernel();
        let sheet = id(&p, "sheet");
        assert_eq!(k.owner_band(sheet).unwrap()[3], clearance);
        let child = k.node(id(&p, "child")).unwrap().frame;
        assert_eq!(child.x, clearance);
        assert_eq!(
            p.rect_of(id(&p, "child")).unwrap().0,
            (width - 640.).max(0.) / 2. + clearance
        );
    }
}

#[test]
fn a_rotation_that_only_swaps_the_cutout_repaints_the_idle_route() {
    // Under `auto` the navigation root covers the window with `env()` at 0,
    // so the still must read the cutout from the root's local insets.
    for fit in [r#" viewport-fit="cover""#, ""] {
        let source = ROUTE
            .replace(r#" viewport-fit="cover""#, fit)
            .replace("height=80", r##"background-color="#2468ac" height=80"##);
        rotate_the_cutout(&source);
    }
}

fn rotate_the_cutout(source: &str) {
    let (mut p, _) = barred(source);
    let mut window = Window {
        size: (900., 400.),
        cutout: [0., 0., 0., 52.],
        ..WINDOW
    };
    assert_eq!(p.set_window(window), None);
    let left = p.frame();
    let y = p.rect_of(id(&p, "card")).unwrap().1 as u32 + 8;
    let blue = left.pixel(80, y).unwrap();
    assert_ne!(left.pixel(25, y).unwrap(), blue);
    let before = p.still().expect("the route is idle");
    window.cutout = [0., 52., 0., 0.];
    assert_eq!(p.set_window(window), None);
    assert!(p.dirty(), "a new frame is due without an input or commit");
    assert!(
        p.still().is_some_and(|now| now != before),
        "a scroll-only frame cannot move the cutout"
    );
    assert_eq!(p.frame().pixel(25, y).unwrap(), blue);
}

#[test]
fn a_covered_route_with_no_bar_clears_status_and_gesture_bars_once() {
    let base = r#"routes nav
  home "/"
    page "/page"

component App
  action open
    nav = push(nav, path("page"))
  action back
    nav = back(nav)
  view
    main viewport-fit="cover" navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%" position="relative"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` EXTRA position="absolute" inset=0 display="flex" flex-direction="column" box-sizing="border-box" testId=`route-${e.name}`
          column flex=1 testId=`body-${e.name}`
            text e.name
          button press=open height=48 testId=`bottom-${e.name}`
            text "Action"
"#;
    // Root and pushed routes with navigationBar="none" and credited top padding clear top once and clear the 24 dp bottom bar.
    let source = base.replace(
        "EXTRA",
        r#"navigationBar="none" padding-top="var(--exact-safe-area-inset-top)""#,
    );
    let (mut p, _) = barred(&source);
    let body = p.rect_of(id(&p, "body-home")).unwrap();
    let button = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(body.1, 52., "credited top inset clears status bar once");
    assert_eq!(
        button.1 + button.3,
        916. - 24.,
        "root route clears the bottom gesture bar"
    );
    // Pushed route clears the bottom bar the same way.
    tap(&mut p, "bottom-home").unwrap();
    p.tick(p.host().now() + 1000.);
    let pushed_body = p.rect_of(id(&p, "body-page")).unwrap();
    let pushed_button = p.rect_of(id(&p, "bottom-page")).unwrap();
    assert_eq!(pushed_body.1, 52.);
    assert_eq!(pushed_button.1 + pushed_button.3, 916. - 24.);
    // Keyboard resizing content drops env.bottom to 0 so the button sits directly above the keyboard.
    assert_eq!(
        p.set_window(Window {
            keyboard: [0., 0., 300., 0.],
            ..WINDOW
        }),
        None
    );
    let above_kb = p.rect_of(id(&p, "bottom-page")).unwrap();
    assert_eq!(above_kb.1 + above_kb.3, 916. - 300.);

    // Explicit padding-bottom reading the safe-area inset is credited once, never double-padded.
    let credited = base.replace(
        "EXTRA",
        r#"navigationBar="none" padding-bottom="var(--exact-safe-area-inset-bottom)""#,
    );
    let (mut p, _) = barred(&credited);
    let body = p.rect_of(id(&p, "body-home")).unwrap();
    let button = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(body.1, 52., "uncredited route clears status bar");
    assert_eq!(
        button.1 + button.3,
        916. - 24.,
        "credited bottom clears once"
    );

    // Opting out of safe-area clearance lets content reach the window edges.
    let opt_out = base.replace(
        "EXTRA",
        r#"navigationBar="none" -exact-safe-area-ignore="container""#,
    );
    let (mut p, _) = barred(&opt_out);
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().1, 0.);
    let button = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(button.1 + button.3, 916.);

    // A transparent bar lets content flow to the top while still clearing the bottom bar.
    let transparent = base.replace("EXTRA", r#"navigationBar="transparent""#);
    let (mut p, _) = barred(&transparent);
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().1, 0.);
    let button = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(button.1 + button.3, 916. - 24.);
}

#[test]
fn auto_navigation_root_covers_window_and_route_opts_out_with_safe_area() {
    let base = r#"routes nav
  home "/"
    page "/page"

component App
  action open
    nav = push(nav, path("page"))
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%" position="relative"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` EXTRA position="absolute" inset=0 display="flex" flex-direction="column" box-sizing="border-box" testId=`route-${e.name}`
          HEADER
          column flex=1 testId=`body-${e.name}`
            text e.name
          button press=open height=48 testId=`bottom-${e.name}`
            text "Action"
"#;

    // Default `viewport-fit="auto"` with a navigation root covers the whole window while keeping
    // `env(safe-area-inset-*)` at 0 and exposing the window safe area as `session_band` (LLP 1123 D1).
    let barless = base
        .replace("EXTRA", r#"navigationBar="none""#)
        .replace("          HEADER\n", "");
    let (mut p, _) = barred(&barless);
    assert_eq!(p.viewport(), (412., 916.));
    let env = p.host().kernel().env();
    assert_eq!([env.top, env.right, env.bottom, env.left], [0.; 4]);
    assert_eq!(p.host().kernel().session_band(), [52., 0., 24., 0.]);
    let home = id(&p, "route-home");
    assert_eq!(p.host().kernel().owner_band(home), Some([52., 0., 24., 0.]));
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().1, 52.);
    let bottom = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(bottom.1 + bottom.3, 916. - 24.);

    // Keyboard resize drops bottom safe area to 0 so the footer sits directly on the keyboard.
    assert_eq!(
        p.set_window(Window {
            keyboard: [0., 0., 300., 0.],
            ..WINDOW
        }),
        None
    );
    assert_eq!(p.viewport(), (412., 916. - 300.));
    assert_eq!(p.host().kernel().session_band(), [52., 0., 0., 0.]);
    let above_kb = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(above_kb.1 + above_kb.3, 916. - 300.);

    // Opting out of top and bottom via `-exact-safe-area-ignore` lets a route run behind both system bars
    // while keeping its owner band available to descendants reading `var(--exact-safe-area-inset-*)`.
    let opt_out_tb = base
        .replace(
            "EXTRA",
            r#"navigationBar="none" -exact-safe-area-ignore="container top bottom""#,
        )
        .replace("          HEADER\n", "");
    let (mut p, _) = barred(&opt_out_tb);
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().1, 0.);
    let bottom = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(bottom.1 + bottom.3, 916.);
    assert_eq!(
        p.host().kernel().owner_band(id(&p, "route-home")),
        Some([52., 0., 24., 0.])
    );
    // In landscape with a left cutout, `-exact-safe-area-ignore="container top bottom"` still clears the left cutout,
    // while `-exact-safe-area-ignore="container"` clears none of the four edges.
    let landscape = Window {
        size: (900., 400.),
        bars: [24., 0., 16., 0.],
        cutout: [0., 0., 0., 48.],
        ..WINDOW
    };
    assert_eq!(p.set_window(landscape), None);
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().0, 48.);
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().1, 0.);

    let opt_out_all = base
        .replace(
            "EXTRA",
            r#"navigationBar="none" -exact-safe-area-ignore="container""#,
        )
        .replace("          HEADER\n", "");
    let (mut p, _) = barred(&opt_out_all);
    assert_eq!(p.set_window(landscape), None);
    let body = p.rect_of(id(&p, "body-home")).unwrap();
    assert_eq!((body.0, body.1), (0., 0.));
    let bottom = p.rect_of(id(&p, "bottom-home")).unwrap();
    assert_eq!(bottom.1 + bottom.3, 400.);

    // `navigationBar="transparent"` projects the top bar, leaves content at y = 0, and exposes
    // the full status + bar top inset through the owner's band.
    let transparent = base
        .replace("EXTRA", r#"navigationBar="transparent""#)
        .replace(
            "          HEADER\n",
            "          header\n            text \"Title\" role=\"heading\" aria-level=2\n",
        );
    let (mut p, _) = barred(&transparent);
    assert!(p.bar_plans().0.is_some());
    assert_eq!(p.rect_of(id(&p, "body-home")).unwrap().1, 0.);
    assert_eq!(
        p.host().kernel().owner_band(id(&p, "route-home")),
        Some([52. + top_height(), 0., 24., 0.])
    );
}

#[test]
fn auto_navigation_with_custom_tablist_clears_tablist_and_tabpanel_route_once() {
    let base = r#"routes home
  index "/"

component App
  action back
    home = back(home)
  view
    main navigationKey=`${top(home).id}` navigationBack="back" display="flex" flex-direction="column" width="100%" height="100%"
      box role="tabpanel" id="panel-home" flex=1 position="relative"
        for e in stack(home) key=e.id
          column navigationKey=`${e.id}` EXTRA position="absolute" inset=0 display="flex" flex-direction="column" box-sizing="border-box" testId="route"
            column flex=1 testId="body"
              text "Home"
            box height=20 testId="foot"
      row role="tablist" appearance="none" testId="custom-tabs" height=56 box-sizing="border-box"
        button role="tab" aria-controls="panel-home" aria-selected="true" testId="tab-item" height=32
          text "Home"
"#;
    let (mut p, _) = barred(&base.replace("EXTRA", r#"navigationBar="none""#));
    assert!(
        p.bar_plans().1.is_none(),
        "appearance=none keeps custom tablist in flow"
    );
    let tabs = p.rect_of(id(&p, "custom-tabs")).unwrap();
    let tab_item = p.rect_of(id(&p, "tab-item")).unwrap();
    let body = p.rect_of(id(&p, "body")).unwrap();
    let foot = p.rect_of(id(&p, "foot")).unwrap();
    assert_eq!(body.1, 52., "route clears status bar");
    assert_eq!(
        foot.1 + foot.3,
        tabs.1,
        "route ends flush at custom tablist without duplicate bottom safe-area clearance"
    );
    assert!(
        tab_item.1 + tab_item.3 <= 916. - 24. + 0.5,
        "custom tablist clears the 24 dp bottom gesture bar: {tab_item:?} in {tabs:?}"
    );

    // Route inside tabpanel opting out of top clearance runs behind the status bar to y = 0.
    let (mut p, _) = barred(&base.replace(
        "EXTRA",
        r#"navigationBar="none" -exact-safe-area-ignore="container top""#,
    ));
    assert_eq!(p.rect_of(id(&p, "body")).unwrap().1, 0.);
}

#[test]
fn auto_page_without_navigation_root_stays_inset_in_safe_area() {
    let source = r#"component App
  view
    main width="100%" height="100%"
      box testId="card" height=40
"#;
    let (mut p, _) = barred(source);
    assert_eq!(p.viewport(), (412., 916. - 52. - 24.));
    assert_eq!(p.host().kernel().session_band(), [0.; 4]);
    assert_eq!(p.brush.bands, [52., 0., 24., 0.]);
    assert_eq!(p.rect_of(id(&p, "card")).unwrap().1, 0.);
}

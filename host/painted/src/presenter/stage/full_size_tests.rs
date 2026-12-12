//! Tests for `navigationFullSizeContent="true"` on `navigationPresentation="modal"`
//! routes on Android/painted hosts (LLP 1115.001 D10, expo/exact#2272).
use super::*;

#[test]
fn full_size_modal_reaches_window_top_flushes_unauthored_corners_and_offsets_bar() {
    let source = r##"routes nav
  home "/"
    full "/full"
      inner "/full/inner"
    rounded "/rounded"
    plain "/plain"
    pop "/pop"
component App
  state barHits = 0
  action open(url: string)
    nav = push(nav, url)
  action close
    nav = back(nav)
  action hitBar
    barHits = barHits + 1
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="#ffffff"
            button press=open("/full") testId="open-full" height=40
              text "Full"
            button press=open("/rounded") testId="open-rounded" height=40
              text "Rounded"
            button press=open("/plain") testId="open-plain" height=40
              text "Plain"
            button press=open("/pop") testId="open-pop" height=40
              text "Popover"
        if e.name == "full"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="true" testId="route-full" position="absolute" inset=0 background-color="#ff0000"
            header display="flex" flex-direction="row" align-items="center"
              h1
                text "Full Sheet"
              button press=hitBar testId="bar-action"
                text "Action"
            text `hits=${barHits}` testId="full-body"
            button press=open("/full/inner") testId="open-inner" height=40
              text "Inner"
            button press=close testId="close-full" height=40
              text "Close"
        if e.name == "inner"
          column navigationKey=`${e.id}` testId="route-inner" position="absolute" inset=0 background-color="#00ff00"
            text "Inner Route" testId="inner-body"
            button press=close testId="close-inner" height=40
              text "Back"
        if e.name == "rounded"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="true" navigationGrabber="hidden" border-radius=12 testId="route-rounded" position="absolute" inset=0 background-color="#ff0000"
            button press=close testId="close-rounded" height=40
              text "Close"
        if e.name == "plain"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="false" testId="route-plain" position="absolute" inset=0 background-color="#ff0000"
            text "Plain" testId="plain-body"
            button press=close testId="close-plain" height=40
              text "Close"
        if e.name == "pop"
          column navigationKey=`${e.id}` navigationPresentation="popover" navigationPopoverAnchor="open-pop" navigationFullSizeContent="true" testId="route-pop" position="absolute" inset=0 background-color="#ff0000"
            text "Pop" testId="pop-body"
            button press=close testId="close-pop" height=40
              text "Close"
"##;
    let mut p = phone_source(source);

    // 1. Full-size modal sheet extends to y = 0, flushes unauthored corners to 0,
    //    and offsets grabber + projected top bar by STATUS.
    tap(&mut p, "open-full");
    after(&mut p, 1000.0);
    let (_, frame) = p.top_sheet().unwrap();
    assert!(near(frame.1, 0.0) && near(frame.3, H), "{frame:?}");
    assert_eq!(p.stage.sheets[0].corners, [0.0, 0.0, 0.0, 0.0]);
    assert!(near(p.stage.sheets[0].top_inset, STATUS));
    let px = p.frame().pixel(1, 1).unwrap();
    assert_eq!((px.red(), px.green(), px.blue()), (255, 0, 0));

    let bar_h = crate::presenter::bars::look::top_height();
    let local = p.host().kernel().owner_band(id(&p, "route-full")).unwrap();
    assert!(near(local[0], STATUS + SHEET_HANDLE + bar_h), "{local:?}");
    let body = rect(&mut p, "full-body");
    assert!(near(body.1, STATUS + SHEET_HANDLE + bar_h), "{body:?}");

    // Projected sheet top bar sits below STATUS + SHEET_HANDLE and receives touches there.
    let bar_box = p.bar_box(id(&p, "bar-action")).unwrap();
    assert!(
        bar_box.1 >= STATUS + SHEET_HANDLE - 0.5
            && bar_box.1 + bar_box.3 <= STATUS + SHEET_HANDLE + bar_h + 0.5,
        "{bar_box:?}"
    );
    let cx = bar_box.0 + bar_box.2 / 2.0;
    let cy = bar_box.1 + bar_box.3 / 2.0;
    let t = p.host().now() + 10.0;
    let _ = p.pointer_down(cx, cy, t);
    let _ = p.pointer_up(cx, cy, t + 10.0);
    p.frame();
    assert_eq!(
        p.host()
            .kernel()
            .node(id(&p, "full-body"))
            .unwrap()
            .props
            .str(PropId::Text),
        Some("hits=1")
    );

    // A route pushed inside the full-size modal sheet inherits the full-size top and clearance.
    tap(&mut p, "open-inner");
    after(&mut p, 1000.0);
    let (_, inner_frame) = p.top_sheet().unwrap();
    assert!(near(inner_frame.1, 0.0), "{inner_frame:?}");
    let inner_body = rect(&mut p, "inner-body");
    assert!(near(inner_body.1, STATUS + SHEET_HANDLE), "{inner_body:?}");
    tap(&mut p, "close-inner");
    after(&mut p, 1000.0);
    tap(&mut p, "close-full");
    after(&mut p, 1000.0);

    // 2. Authored border-radius wins even at y = 0.
    tap(&mut p, "open-rounded");
    after(&mut p, 1000.0);
    assert_eq!(p.stage.sheets[0].corners, [12.0, 12.0, 0.0, 0.0]);
    let px = p.frame().pixel(1, 1).unwrap();
    assert_ne!((px.red(), px.green(), px.blue()), (255, 0, 0));
    tap(&mut p, "close-rounded");
    after(&mut p, 1000.0);

    // 3. Explicit `navigationFullSizeContent="false"` stays below STATUS with 28 dp corners.
    tap(&mut p, "open-plain");
    after(&mut p, 1000.0);
    let (_, plain_frame) = p.top_sheet().unwrap();
    assert!(near(plain_frame.1, STATUS), "{plain_frame:?}");
    assert_eq!(p.stage.sheets[0].corners, [28.0, 28.0, 0.0, 0.0]);
    tap(&mut p, "close-plain");
    after(&mut p, 1000.0);

    // 4. Popover route adapted to a sheet ignores `navigationFullSizeContent="true"` (macOS-only).
    tap(&mut p, "open-pop");
    after(&mut p, 1000.0);
    let (_, pop_frame) = p.top_sheet().unwrap();
    assert!(near(pop_frame.1, STATUS), "{pop_frame:?}");
    assert_eq!(p.stage.sheets[0].corners, [28.0, 28.0, 0.0, 0.0]);
    tap(&mut p, "close-pop");
    after(&mut p, 1000.0);

    // 5. Tablet / wide window (not full-width) keeps 28 dp corners even at y = 0.
    let wide = Window {
        size: (900.0, 916.0),
        ..WINDOW
    };
    assert_eq!(p.set_window(wide), None);
    tap(&mut p, "open-full");
    after(&mut p, 1000.0);
    assert!(near(p.top_sheet().unwrap().1 .1, 0.0));
    assert_eq!(p.stage.sheets[0].corners, [28.0, 28.0, 0.0, 0.0]);
}

#[test]
fn full_size_modal_preserves_once_safe_area_clearance_with_and_without_viewport_fit_cover() {
    for cover in [true, false] {
        for pad in [
            "",
            r#"padding-top="var(--exact-safe-area-inset-top)""#,
            r#"-exact-safe-area-ignore="container top" padding-top="var(--exact-safe-area-inset-top)""#,
        ] {
            let vf = if cover { r#"viewport-fit="cover""# } else { "" };
            let source = format!(
                r##"routes nav
  home "/"
    sheet "/sheet"
component App
  action open
    nav = push(nav, "/sheet")
  action back
    nav = back(nav)
  view
    main navigationKey=`${{top(nav).id}}` navigationBack="back" {vf} width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${{e.id}}` position="absolute" inset=0 background-color="#ffffff"
            button press=open testId="open" height=40
              text "Open"
        if e.name == "sheet"
          column navigationKey=`${{e.id}}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="true" navigationGrabber="hidden" {pad} testId="route-sheet" position="absolute" inset=0 background-color="#111111"
            text "Top" testId="body"
"##
            );
            let mut p = phone_source(&source);
            tap(&mut p, "open");
            after(&mut p, 1000.0);
            let page_top = p.chrome().frame[1];
            let (_, frame) = p.top_sheet().unwrap();
            assert!(
                near(page_top + frame.1, 0.0),
                "cover={cover} pad={pad}: page_top={page_top} frame={frame:?}"
            );
            let body = rect(&mut p, "body");
            // In window coordinates, content starts at exactly 1x STATUS (no double inset).
            assert!(
                near(page_top + body.1, STATUS),
                "cover={cover} pad={pad}: page_top={page_top} body={body:?}"
            );
            let local = p.host().kernel().owner_band(id(&p, "route-sheet")).unwrap();
            assert!(
                near(local[0], STATUS),
                "cover={cover} pad={pad}: local={local:?}"
            );
        }
    }
}

#[test]
fn full_size_modal_tracks_status_bar_icon_polarity_and_multi_detent_expansion() {
    let source = r##"routes nav
  home "/"
    darkSheet "/dark"
    lightSheet "/light"
    styledSheet "/styled"
    multiSheet "/multi"
component App
  action open(url: string)
    nav = push(nav, url)
  action close
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="#ffffff" status-bar-style="dark-content"
            button press=open("/dark") testId="open-dark" height=40
              text "Dark"
            button press=open("/light") testId="open-light" height=40
              text "Light"
            button press=open("/styled") testId="open-styled" height=40
              text "Styled"
            button press=open("/multi") testId="open-multi" height=40
              text "Multi"
        if e.name == "darkSheet"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="true" navigationGrabber="hidden" testId="route-dark" position="absolute" inset=0 background-color="#0b0b0c"
            button press=close testId="close-dark" height=40
              text "Close"
        if e.name == "lightSheet"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="true" navigationGrabber="hidden" testId="route-light" position="absolute" inset=0 background-color="#ffffff"
            button press=close testId="close-light" height=40
              text "Close"
        if e.name == "styledSheet"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="large" navigationFullSizeContent="true" navigationGrabber="hidden" status-bar-style="light-content" testId="route-styled" position="absolute" inset=0 background-color="#ffffff"
            button press=close testId="close-styled" height=40
              text "Close"
        if e.name == "multiSheet"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="medium large" navigationFullSizeContent="true" testId="route-multi" position="absolute" inset=0 background-color="#0b0b0c"
            button press=close testId="close-multi" height=40
              text "Close"
"##;
    let mut p = phone_source(source);
    assert!(
        !p.chrome().status_light_icons,
        "light home starts dark icons"
    );

    // 1. Dark full-size sheet in light mode switches to light icons (excluding behind-sheet dark-content).
    tap(&mut p, "open-dark");
    after(&mut p, 1000.0);
    assert!(
        p.chrome().status_light_icons,
        "dark full-size sheet needs light status icons"
    );
    tap(&mut p, "close-dark");
    after(&mut p, 1000.0);
    assert!(
        !p.chrome().status_light_icons,
        "dismissing restores home icons"
    );

    // 2. Light full-size sheet in system dark mode switches to dark icons.
    p.set_system_scheme(true);
    tap(&mut p, "open-light");
    after(&mut p, 1000.0);
    assert!(
        !p.chrome().status_light_icons,
        "light full-size sheet needs dark icons even in dark mode"
    );
    tap(&mut p, "close-light");
    after(&mut p, 1000.0);
    p.set_system_scheme(false);

    // 3. Explicit status-bar-style on the full-size sheet overrides surface polarity.
    tap(&mut p, "open-styled");
    after(&mut p, 1000.0);
    assert!(
        p.chrome().status_light_icons,
        "explicit light-content wins over light surface"
    );
    tap(&mut p, "close-styled");
    after(&mut p, 1000.0);

    // 4. Multi-detent full-size sheet: at `medium` it rests below status bar (rounded corners,
    //    top_inset == 0, page owns status bar); expanding to `large` reaches y = 0, flushes corners,
    //    offsets top_inset by STATUS, and switches status bar polarity to light icons.
    tap(&mut p, "open-multi");
    after(&mut p, 1000.0);
    let mid_top = p.top_sheet().unwrap().1 .1;
    assert!(
        mid_top > STATUS + 100.0,
        "medium rests well below status bar: {mid_top}"
    );
    assert_eq!(p.stage.sheets[0].corners, [28.0, 28.0, 0.0, 0.0]);
    assert!(near(p.stage.sheets[0].top_inset, 0.0));
    assert!(
        !p.chrome().status_light_icons,
        "medium sheet does not cover status bar"
    );

    // Drag up from the grabber to expand to `large`.
    let t = p.host().now() + 10.0;
    let _ = p.pointer_down(206.0, mid_top + 16.0, t);
    let _ = p.pointer_move(206.0, mid_top - 200.0, t + 20.0);
    let _ = p.pointer_move(206.0, 10.0, t + 40.0);
    let _ = p.pointer_up(206.0, 10.0, t + 50.0);
    after(&mut p, 1000.0);
    assert!(near(p.top_sheet().unwrap().1 .1, 0.0));
    assert_eq!(p.stage.sheets[0].corners, [0.0, 0.0, 0.0, 0.0]);
    assert!(near(p.stage.sheets[0].top_inset, STATUS));
    assert!(
        p.chrome().status_light_icons,
        "expanded dark full-size sheet switches status icons"
    );
}

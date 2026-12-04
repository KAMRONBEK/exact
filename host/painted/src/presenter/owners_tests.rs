//! @ref LLP 1123 D2, D17 — the painted hosts' owner updates, as the shell lays the routes out.
use super::super::bars::tests::{barred, tap, Nothing, APP};
use super::super::stage::{sheet_span, SHEET_HANDLE};
use super::super::*;
use exact_kernel::{Keyboard, KeyboardReport, OwnerUpdate};

fn update(p: &Presenter<Nothing>, test_id: &str) -> OwnerUpdate {
    let kernel = p.host().kernel();
    let view = kernel
        .node_by_key(kernel.find_by_test_id(test_id)[0])
        .unwrap()
        .id;
    let found = p.owner_updates().into_iter().find(|(v, _)| *v == view);
    found.unwrap_or_else(|| panic!("no update for {test_id}")).1
}

/// A barred route's band is the room its bars take of it, the local insets its content reads now, with nothing the
/// painted host has no native form of; its map is a translation to where the page shows it; and the kernel takes it.
#[test]
fn a_routes_update_is_the_room_its_bars_take() {
    let (mut p, _) = barred(APP);
    let home = update(&p, "route-home");
    let kernel = p.host().kernel();
    let route = kernel
        .node_by_key(kernel.find_by_test_id("route-home")[0])
        .unwrap()
        .id;
    let [top, _, bottom, _] = home.band.unwrap();
    assert!(top > 0.0 && bottom > 0.0, "{:?}", home.band);
    assert_eq!(
        home.band,
        kernel.local_insets(route),
        "the room the route is inset by"
    );
    assert!(home.contributions.is_empty());
    assert_eq!(home.targets, Default::default(), "no native targets");
    assert_eq!(
        (&home.margins, &home.segments, &home.chrome, &home.regions),
        (&None, &None, &None, &None)
    );
    assert_eq!(
        home.keyboard,
        KeyboardReport::Dismissed,
        "Android's window has a software keyboard, none showing"
    );
    let page = p.page_origin();
    assert_eq!(
        home.window_map.unwrap().0,
        [1.0, 0.0, 0.0, 1.0, page.0, page.1],
        "at the page's origin"
    );
    let kernel = p.host.runner_mut().kernel_mut();
    assert_eq!(
        kernel.update_owner(route, home),
        Ok(false),
        "taken, as the local insets already hold it"
    );
    // Every route of every stack has one: the other tab's, once it has a route, barred too
    tap(&mut p, "tab-other").unwrap();
    assert!(update(&p, "route-other").band.unwrap()[0] > 0.0);
}

/// A shell with no bars gives each route the window's insets, which a desktop shell has none of: a band of 0, not an
/// unavailable one.
#[test]
fn a_shell_without_bars_reports_bands_of_zero() {
    let (p, error) = Presenter::boot_with(
        &crate::test_plan(APP),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let updates = p.owner_updates();
    assert!(!updates.is_empty());
    for (_, u) in &updates {
        assert_eq!(u.band, Some([0.0; 4]));
        assert_eq!(u.window_map.unwrap().0, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
}

/// A route in a sheet reports the sheet's band, its handle and projected bar at the top, and lies
/// where the stage shows the sheet; once the sheet has gone its route has no update.
#[test]
fn a_sheets_route_reports_its_sheet_and_goes_with_it() {
    let (mut p, _) = barred(include_str!("../../../../apps/shelf/app.contract"));
    let expected_top = SHEET_HANDLE + crate::presenter::bars::look::top_height();
    let sheeted = |p: &Presenter<Nothing>| {
        let updates = p.owner_updates();
        updates
            .into_iter()
            .filter(|(_, u)| u.band.unwrap()[0] == expected_top)
            .collect::<Vec<_>>()
    };
    assert!(sheeted(&p).is_empty());
    tap(&mut p, "add-book").unwrap();
    let open = p.host().now() + 1000.;
    p.tick(open);
    let _ = p.frame();
    let found = sheeted(&p);
    assert_eq!(found.len(), 1, "the sheet's route");
    let [_, _, _, _, x, y] = found[0].1.window_map.unwrap().0;
    let (page, key) = (
        p.page_origin(),
        p.host().kernel().node(found[0].0).unwrap().key,
    );
    assert_eq!(
        x,
        page.0 + sheet_span(p.viewport.0).0,
        "at the sheet's left edge"
    );
    assert_eq!(
        y,
        page.1 + p.sheet_origin(key).unwrap().1,
        "at the stage's top for the sheet"
    );
    assert!(y >= page.1 && y < page.1 + p.viewport.1, "in the page: {y}");
    assert!(p.system_back(open));
    let closed = open + 1000.;
    p.tick(closed);
    let _ = p.frame();
    assert!(sheeted(&p).is_empty(), "gone with its sheet");
}

/// A route's configuration holds while nothing changes, and changes with the window.
#[test]
fn a_routes_configuration_follows_the_window() {
    let (mut p, _) = barred(APP);
    let configuration = |p: &Presenter<Nothing>| update(p, "route-home").configuration.unwrap();
    let before = configuration(&p);
    assert_eq!(configuration(&p), before);
    let mut window = *p.window().unwrap();
    window.size = (window.size.1, window.size.0);
    assert_eq!(p.set_window(window), None);
    let _ = p.after_commit();
    assert_ne!(configuration(&p), before);
}

/// A desktop shell's (Linux's, Windows's): with no bars and no window insets, each route's band stays 0 through a
/// resize while its configuration follows the window, and a route that leaves its stack has no update.
#[test]
fn a_desktop_shells_routes_keep_bands_of_zero_and_retire_with_their_stack() {
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(APP),
        Nothing,
        (900., 600.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let home = update(&p, "route-home");
    assert_eq!(home.band, Some([0.0; 4]), "0, not unavailable");
    p.resize(1200., 800.);
    let _ = p.after_commit();
    let resized = update(&p, "route-home");
    assert_eq!(resized.band, Some([0.0; 4]));
    assert_ne!(
        resized.configuration, home.configuration,
        "the page's size is its configuration's"
    );
    tap(&mut p, "open").unwrap();
    let _ = p.after_commit();
    let detail = update(&p, "route-detail");
    assert_eq!(detail.band, Some([0.0; 4]));
    let kernel = p.host.runner_mut().kernel_mut();
    let route = kernel
        .node_by_key(kernel.find_by_test_id("route-detail")[0])
        .unwrap()
        .id;
    assert!(
        kernel.update_owner(route, detail).is_ok(),
        "the kernel takes it"
    );
    tap(&mut p, "back").unwrap();
    let settled = p.host().now() + 2000.;
    p.tick(settled);
    let _ = p.after_commit();
    let kernel = p.host().kernel();
    let gone = kernel
        .find_by_test_id("route-detail")
        .first()
        .and_then(|k| kernel.node_by_key(*k))
        .map(|n| n.id);
    assert!(
        p.owner_updates().iter().all(|(v, _)| Some(*v) != gone),
        "no update once it has left its stack"
    );
}

/// Android's software keyboard is the window's bottom inset, docked across its width, in each owner's space; a desktop
/// shell, which tells no window, leaves it unreported.
#[test]
fn a_routes_keyboard_is_the_windows_in_its_own_space() {
    let (mut p, _) = barred(APP);
    let mut window = *p.window().unwrap();
    window.keyboard = [0., 0., 300., 0.];
    assert_eq!(p.set_window(window), None);
    let _ = p.after_commit();
    let home = update(&p, "route-home");
    let [.., ox, oy] = home.window_map.unwrap().0;
    let (width, height) = window.size;
    let shown = Keyboard {
        frame: [-ox, height - 300. - oy, width, 300.],
        docked: true,
    };
    assert_eq!(home.keyboard, KeyboardReport::Shown(shown));
    let kernel = p.host.runner_mut().kernel_mut();
    let route = kernel
        .node_by_key(kernel.find_by_test_id("route-home")[0])
        .unwrap()
        .id;
    assert!(
        kernel.update_owner(route, home).is_ok(),
        "the kernel takes it"
    );
    let (desktop, error) = Presenter::boot_with(
        &crate::test_plan(APP),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    assert_eq!(
        update(&desktop, "route-home").keyboard,
        KeyboardReport::Unreported
    );
}

/// A route's map is its published frame once, which is already in the page, less the page's scroll: under a
/// navigation root at (20, 30) the route lies at (20, 30), and 10 higher once the page has scrolled 10.
#[test]
fn a_routes_map_is_its_frame_in_the_page_less_the_pages_scroll() {
    let source = APP.replace(
        "    main navigationKey",
        "    main margin-left=20 margin-top=30 navigationKey",
    );
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(&source),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let [.., x, y] = update(&p, "route-home").window_map.unwrap().0;
    assert_eq!((x, y), (20., 30.));
    p.page = (0., 10.);
    let [.., x, y] = update(&p, "route-home").window_map.unwrap().0;
    assert_eq!((x, y), (20., 20.));
}

/// A fold's segments are each route's, clipped to it and in its space: a route across a 12-point hinge has both, and
/// one that lies on one segment has none.
#[test]
fn a_routes_segments_are_the_documents_clipped_to_it() {
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(APP),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let kernel = p.host.runner_mut().kernel_mut();
    let halves = vec![
        exact_kernel::Rect {
            x: 0.,
            y: 0.,
            width: 200.,
            height: 840.,
        },
        exact_kernel::Rect {
            x: 212.,
            y: 0.,
            width: 200.,
            height: 840.,
        },
    ];
    kernel.set_segments(2, 1, halves.clone()).unwrap();
    let home = update(&p, "route-home");
    let grid = home.segments.clone().expect("across the hinge");
    // Clipped to the route, which the tab bar's row leaves short of the page's height
    let h = p
        .host()
        .kernel()
        .node(id_of(&p, "route-home"))
        .unwrap()
        .frame
        .height;
    let clipped: Vec<_> = halves
        .iter()
        .map(|r| exact_kernel::Rect { height: h, ..*r })
        .collect();
    assert!(h < 840.);
    assert_eq!((grid.cols, grid.rows, grid.rects), (2, 1, clipped));
    let route = id_of(&p, "route-home");
    assert!(
        p.host
            .runner_mut()
            .kernel_mut()
            .update_owner(route, home)
            .is_ok(),
        "the kernel takes it"
    );
    let source = APP.replace(
        "    main navigationKey",
        "    main margin-left=220 navigationKey",
    );
    let (mut right, _) = Presenter::boot_with(
        &crate::test_plan(&source),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    let kernel = right.host.runner_mut().kernel_mut();
    kernel
        .set_segments(
            2,
            1,
            vec![
                exact_kernel::Rect {
                    x: 0.,
                    y: 0.,
                    width: 200.,
                    height: 840.,
                },
                exact_kernel::Rect {
                    x: 212.,
                    y: 0.,
                    width: 200.,
                    height: 840.,
                },
            ],
        )
        .unwrap();
    assert_eq!(
        update(&right, "route-home").segments,
        None,
        "on one segment"
    );
}

fn id_of(p: &Presenter<Nothing>, test_id: &str) -> ViewId {
    let kernel = p.host().kernel();
    kernel
        .node_by_key(kernel.find_by_test_id(test_id)[0])
        .unwrap()
        .id
}

/// While the keyboard's inset animation runs, a route's keyboard is its depth now, not the window's inset, which gives
/// only its ends; once it ends, the window's again.
#[test]
fn a_routes_keyboard_follows_the_keyboards_animation() {
    let (mut p, _) = barred(APP);
    let mut window = *p.window().unwrap();
    window.keyboard = [0., 0., 300., 0.];
    assert_eq!(p.set_window(window), None);
    let depth = |p: &Presenter<Nothing>| match update(p, "route-home").keyboard {
        KeyboardReport::Shown(k) => k.frame[3],
        other => panic!("{other:?}"),
    };
    assert_eq!(depth(&p), 300.);
    p.set_keyboard_progress(Some(120.));
    assert_eq!(depth(&p), 120., "halfway up");
    p.set_keyboard_progress(None);
    assert_eq!(depth(&p), 300., "the window's once it ends");
}

/// Under the owner layout every route the page shows is an owner: it takes a block of the page's area and the kernel
/// its update, whose band its content root clears, and no cover pads it (LLP 1123 D2, D3). Its list stays where the
/// cover put it without the owner layout, below the room its bars take.
#[test]
fn under_the_owner_layout_a_route_is_an_owner_its_band_cleared_with_no_cover() {
    let (mut p, _) = barred(APP);
    let id = |p: &Presenter<Nothing>, name: &str| {
        let kernel = p.host().kernel();
        kernel
            .node_by_key(kernel.find_by_test_id(name)[0])
            .unwrap()
            .id
    };
    let (route, list) = (id(&p, "route-home"), id(&p, "list"));
    let cover = |p: &Presenter<Nothing>| {
        let arena = p.host().kernel().arena();
        arena.slot_of(route).and_then(|slot| arena.cover(slot))
    };
    assert!(
        cover(&p).is_some(),
        "without the owner layout a cover pads the route"
    );
    let before = p.rect_of(list).unwrap();
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    assert_eq!(cover(&p), None, "no cover pads an owner");
    assert!(
        p.host().kernel().host_block(route).is_some(),
        "the route has a block of its own"
    );
    assert_eq!(
        p.rect_of(list),
        Some(before),
        "its content root clears the room its bars take"
    );
}

/// Under the owner layout a route's scroller under its bars reaches under them and takes their room as its content
/// inset, D14's band term with no native adjustment, so its content starts where it did and scrolls under the bars
/// (LLP 1123 D13, D14); without the owner layout it has no claim.
#[test]
fn under_the_owner_layout_a_routes_scroller_reaches_under_its_bars_and_is_inset_by_them() {
    let (mut p, _) = barred(APP);
    let kernel = p.host().kernel();
    let list = kernel.find_by_test_id("list")[0];
    assert_eq!(p.host().safe_area.scroll_claim(list), None);
    let before = p.rect_of(kernel.node_by_key(list).unwrap().id).unwrap();
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    let claim = p.host().safe_area.scroll_claim(list).expect("a claim");
    assert!(
        claim.reach[0] > 0.0,
        "it reaches under the top bar: {claim:?}"
    );
    assert_eq!(claim.insets[0], claim.reach[0], "and is inset by as much");
    let id = p.host().kernel().node_by_key(list).unwrap().id;
    assert_eq!(p.rect_of(id), Some(before), "its box stays where it was");
    assert_eq!(
        claim.displacement((0.0, 0.0)),
        (0.0, 0.0),
        "its content starts where it did"
    );
}

fn pixel(frame: &Pixmap, x: u32, y: u32) -> [u8; 3] {
    let p = frame.pixel(x, y).unwrap();
    [p.red(), p.green(), p.blue()]
}

/// Under the owner layout, a page route's computed background colour paints over its whole block
/// once (translucent colours included), outside the root's own effects (opacity, transform,
/// border-radius), while its background gradients paint only in the root's own box; without the
/// owner layout no D3 canvas paints (LLP 1123 D3, "The canvas").
#[test]
fn under_the_owner_layout_a_page_routes_canvas_fills_its_block_once_outside_effects() {
    let make = |route_attrs: &str, owner_layout: bool| {
        let source = format!(
            r##"routes nav
  home "/"
component App
  action back
    nav = back(nav)
  view
    main navigationKey=`${{top(nav).id}}` navigationBack="back" viewport-fit="cover" background-color="#ffffff" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${{e.id}}` testId="route-home" position="absolute" inset=0 {route_attrs}
            column testId="mark" width=40 height=40 background-color="#0000ff"
"##
        );
        let (mut p, error) = Presenter::boot_with(
            &crate::test_plan(&source),
            Nothing,
            (412., 840.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        if owner_layout {
            p.host.runner_mut().kernel_mut().set_owner_layout(true);
        }
        assert_eq!(
            p.set_window(Window {
                size: (412., 840.),
                bars: [52.0, 0.0, 34.0, 0.0],
                cutout: [0.0; 4],
                keyboard: [0.0; 4],
                gestures: [0.0; 4],
            }),
            None
        );
        if owner_layout {
            p.sync_owners();
        }
        p
    };

    // 1. Translucent root background paints ONCE over the whole block (top band, content root,
    // and bottom band all match single-blended rgba(0, 128, 255, 0.5) over #ffffff).
    let mut p = make(r##"background-color="rgba(0, 128, 255, 0.5)""##, true);
    let route = id_of(&p, "route-home");
    assert!((p.rect_of(route).unwrap().1 - 52.0).abs() < 0.5);
    let frame = p.frame();
    let band_top = pixel(&frame, 200, 20);
    let body = pixel(&frame, 200, 200);
    let band_bottom = pixel(&frame, 200, 825);
    assert_eq!(
        band_top, body,
        "translucent colour paints once in both band and content root"
    );
    assert_eq!(band_bottom, body, "and across the bottom band");
    assert_ne!(body, [255, 255, 255], "tinted over white ground");
    // Single 50% blend of (0, 128, 255) over (255, 255, 255) has R around 127..128 (double-blend would be ~64).
    assert!(
        (120..=135).contains(&body[0]),
        "single-blended red channel expected ~128, got {body:?}"
    );

    // 2. Background colour fills the whole block while background-image gradient stays in the root's own box.
    let mut p = make(
        r##"background-color="#00ff00" background-image="linear-gradient(to bottom, #ff0000, #ff0000)""##,
        true,
    );
    let frame = p.frame();
    assert_eq!(
        pixel(&frame, 200, 20),
        [0, 255, 0],
        "top band gets canvas colour only"
    );
    assert_eq!(
        pixel(&frame, 200, 200),
        [255, 0, 0],
        "content root paints its own background image"
    );
    assert_eq!(
        pixel(&frame, 200, 825),
        [0, 255, 0],
        "bottom band gets canvas colour only"
    );

    // 3. Root effects (opacity, transform, border-radius) do not affect the D3 canvas.
    let mut p = make(
        r##"background-color="#00ff00" opacity=0.2 transform="translateX(80px)" border-radius=30"##,
        true,
    );
    let frame = p.frame();
    // (5, 5) is inside the top band, inside the 30px corner radius, and left of the 80px translate.
    assert_eq!(
        pixel(&frame, 5, 5),
        [0, 255, 0],
        "canvas stays full-opacity and square over the block outside root opacity/transform/radius"
    );
    assert_eq!(
        pixel(&frame, 10, 200),
        [0, 255, 0],
        "canvas covers the left strip vacated by root translateX"
    );
    // The blue child mark translated to x = 80..120, y = 52..92 is faded by root opacity=0.2 over green.
    let child_px = pixel(&frame, 95, 70);
    assert!(
        child_px[1] > 150 && child_px[2] > 30 && child_px[2] < 100,
        "child is faded by root opacity=0.2 over green canvas: {child_px:?}"
    );

    // 4. Without the owner layout, no D3 canvas paints outside the root's effects.
    let mut p = make(
        r##"background-color="#00ff00" transform="translateX(80px)""##,
        false,
    );
    let frame = p.frame();
    assert_eq!(
        pixel(&frame, 10, 200),
        [255, 255, 255],
        "legacy layout keeps root background inside root transform"
    );
}

/// Under the owner layout, a sheet route with an authored translucent background colour paints its
/// D3 canvas once across the whole sheet allocation (handle band and content root alike), while a
/// bare sheet route without an authored background keeps the sheet's ground (LLP 1123 D3).
#[test]
fn under_the_owner_layout_a_sheets_canvas_fills_its_block_once() {
    let source = r##"routes nav
  home "/"
    tinted "/tinted"
    bare "/bare"
component App
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="#ffffff"
            button press=open("/tinted") testId="open-tinted" margin-left=120 width=100 height=40
              text "Tinted"
            button press=open("/bare") testId="open-bare" margin-left=120 width=100 height=40
              text "Bare"
        if e.name == "tinted"
          column navigationKey=`${e.id}` navigationPresentation="modal" testId="route-tinted" position="absolute" inset=0 background-color="rgba(0, 128, 255, 0.5)" transform="translateX(80px)"
            button press=back testId="close-tinted" width=100 height=30
              text "Close"
        if e.name == "bare"
          column navigationKey=`${e.id}` navigationPresentation="modal" testId="route-bare" position="absolute" inset=0
            text "Bare body"
"##;
    let (mut p, _) = barred(source);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();

    // Open the tinted sheet and let it settle.
    tap(&mut p, "open-tinted").unwrap();
    let rest = p.host().now() + 1000.0;
    p.tick(rest);
    let frame = p.frame();
    let (_, sheet) = p.top_sheet().expect("tinted sheet is open");
    // Sample at x=30 (vacated by root translateX(80px), clear of home's shifted buttons and the
    // centered grabber pill): above the sheet, inside the handle band, and inside the content root.
    let above_y = (sheet.1 - 10.0).max(0.0) as u32;
    let handle_y = (sheet.1 + SHEET_HANDLE / 2.0) as u32;
    let body_y = (sheet.1 + SHEET_HANDLE + 80.0) as u32;
    let above_px = pixel(&frame, 30, above_y);
    let handle_px = pixel(&frame, 30, handle_y);
    let body_px = pixel(&frame, 30, body_y);
    assert_eq!(
        above_px[0], above_px[2],
        "canvas does not leak above the sheet allocation: {above_px:?}"
    );
    assert_eq!(
        handle_px, body_px,
        "translucent sheet colour paints once over both handle band and content root outside root transform"
    );
    // Single 50% blend of (0, 128, 255) over scrim-dimmed white (~173) has R ~86 (double would be ~43).
    assert!(
        (80..=92).contains(&body_px[0]) && body_px[2] > body_px[0] + 100,
        "single-blended blue tint over dimmed white: {body_px:?}"
    );
    // Also check inside the transformed root box (x=300) to confirm no double-blending there either.
    assert_eq!(
        pixel(&frame, 300, body_y),
        body_px,
        "root box itself paints no second translucent background"
    );

    // Dismiss and open the bare sheet (no authored background): it keeps the sheet's neutral ground.
    tap(&mut p, "close-tinted").unwrap();
    let settled = p.host().now() + 1000.0;
    p.tick(settled);
    tap(&mut p, "open-bare").unwrap();
    let rest = p.host().now() + 1000.0;
    p.tick(rest);
    let frame = p.frame();
    let (_, bare_sheet) = p.top_sheet().expect("bare sheet is open");
    let bare_handle = pixel(&frame, 300, (bare_sheet.1 + SHEET_HANDLE / 2.0) as u32);
    let bare_body = pixel(&frame, 300, (bare_sheet.1 + SHEET_HANDLE + 80.0) as u32);
    assert_eq!(
        bare_handle, bare_body,
        "bare sheet keeps uniform sheet ground"
    );
    let bare_ground = crate::presenter::top::look::Role::SurfaceContainerLow.color(false);
    assert_eq!(
        bare_body,
        [bare_ground[0], bare_ground[1], bare_ground[2]],
        "bare sheet keeps SurfaceContainerLow ground"
    );
}

/// Under the owner layout, a sheet route with CSS `backdrop-filter` keeps its background colour
/// inside its own box over its backdrop blur rather than painting an unblurred tint across the
/// handle band (LLP 1123 D3).
#[test]
fn under_the_owner_layout_a_backdrop_filter_route_keeps_its_tint_inside_its_blur() {
    let source = r##"routes nav
  home "/"
    frosted "/frosted"
component App
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="#ffffff"
            button press=open("/frosted") testId="open-frosted" margin-left=120 width=100 height=40
              text "Frosted"
        if e.name == "frosted"
          column navigationKey=`${e.id}` navigationPresentation="modal" testId="route-frosted" position="absolute" inset=0 background-color="rgba(0, 128, 255, 0.5)" backdrop-filter="blur(12px)"
            text "Frosted body"
"##;
    let (mut p, _) = barred(source);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    tap(&mut p, "open-frosted").unwrap();
    let rest = p.host().now() + 1000.0;
    p.tick(rest);
    let frame = p.frame();
    let (_, sheet) = p.top_sheet().expect("frosted sheet is open");
    let handle_px = pixel(&frame, 30, (sheet.1 + SHEET_HANDLE / 2.0) as u32);
    let body_px = pixel(&frame, 30, (sheet.1 + SHEET_HANDLE + 80.0) as u32);
    assert_eq!(
        handle_px[0], handle_px[2],
        "handle band must not receive unblurred blue canvas tint: {handle_px:?}"
    );
    assert!(
        body_px[2] > body_px[0] + 60,
        "content root keeps its blue tint over its backdrop blur: {body_px:?}"
    );
}

/// Under the owner layout, a split detail route with a D3 canvas keeps its colour inside its
/// column without leaking across the divider, and text edits inside the detail pane still use
/// partial flow damage rather than forcing full-surface repaints (LLP 1123 D3).
#[test]
fn under_the_owner_layout_split_columns_canvas_and_flow_damage() {
    let source = r##"routes nav
  home "/"
    detail "/detail"
component App
  state note = "Initial"
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  action edit
    note = "Updated detail text"
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` navigationSplit="split" position="absolute" inset=0 background-color="rgba(255, 128, 0, 0.5)"
            list testId="list" width="100%" height="100%"
              row testId="row-a" press=open("/detail") height=48
                text "Item A"
        if e.name == "detail"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="rgba(0, 128, 255, 0.5)"
            button press=edit testId="edit" width=100 height=40
              text "Edit"
            text note testId="note" width=260 height=40
"##;
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(source),
        Nothing,
        (1200., 800.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    let _ = p.after_commit();
    tap(&mut p, "row-a").unwrap();
    p.pointer = None;
    p.blur();
    let first = p.frame();
    let list_px = pixel(&first, 80, 400);
    let detail_px = pixel(&first, 600, 400);
    assert!(
        list_px[0] > list_px[2] + 80 && (120..=136).contains(&list_px[2]),
        "list column keeps its own single-blended orange canvas: {list_px:?}"
    );
    assert!(
        detail_px[2] > detail_px[0] + 80 && (120..=136).contains(&detail_px[0]),
        "detail column paints its single-blended blue canvas: {detail_px:?}"
    );
    // Editing text in the detail pane keeps partial flow damage enabled (non-empty damage_rects
    // confined to the detail column) and matches a full repaint.
    let receipt = p.host.runner_mut().act("edit", vec![]).unwrap();
    let at_ms = p.host.now();
    assert_eq!(
        p.host
            .commit(&[exact_runner::Timed { at_ms, receipt }], None),
        None
    );
    assert_eq!(p.after_commit(), None);
    let partial = p.frame();
    let damage = p.damage_rects().to_vec();
    assert!(
        !damage.is_empty(),
        "owner canvas must not disable flow damage on text edits"
    );
    assert!(
        damage
            .iter()
            .all(|&(x, _, w, _)| x >= 319.0 && x + w <= 1200.0),
        "damage stays inside the detail column: {damage:?}"
    );
    p.brush.colors_changed();
    p.dirty = true;
    assert_eq!(
        partial.data(),
        p.frame().data(),
        "partial repaint matches full repaint"
    );
}

/// Under the owner layout, a route pushed inside a sheet paints its D3 canvas across the sheet's
/// handle band and content root alike, and a leaving page route keeps its canvas in its top band
/// during its exit crossing (LLP 1123 D3).
#[test]
fn under_the_owner_layout_inner_sheet_and_leaving_route_keep_their_canvas() {
    let source = r##"routes nav
  home "/"
    page "/page"
    sheet "/sheet"
      inner "/sheet/inner"
component App
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="#ffffff"
            button press=open("/page") testId="open-page" margin-left=120 width=100 height=40
              text "Page"
            button press=open("/sheet") testId="open-sheet" margin-left=120 width=100 height=40
              text "Sheet"
        if e.name == "page"
          column navigationKey=`${e.id}` testId="route-page" position="absolute" inset=0 background-color="rgba(0, 128, 255, 0.5)"
            button press=back testId="pop-page" margin-left=120 width=100 height=40
              text "Back"
        if e.name == "sheet"
          column navigationKey=`${e.id}` navigationPresentation="modal" testId="route-sheet" position="absolute" inset=0 background-color="#ffffff"
            button press=open("/sheet/inner") testId="open-inner" margin-left=120 width=100 height=40
              text "Inner"
        if e.name == "inner"
          column navigationKey=`${e.id}` testId="route-inner" position="absolute" inset=0 background-color="rgba(0, 128, 255, 0.5)" transform="translateX(80px)"
            text "Inner body"
"##;
    let (mut p, _) = barred(source);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();

    // 1. Leaving page route keeps its translucent canvas in its top band mid-pop crossing.
    tap(&mut p, "open-page").unwrap();
    let settled = p.host().now() + 1000.0;
    p.tick(settled);
    p.frame();
    tap(&mut p, "pop-page").unwrap();
    let mid = p.host().now() + 30.0;
    p.tick(mid);
    let crossing = p.frame();
    // Sample inside the leaving route's top band where the status/bar band sits (right side so
    // it stays inside both right-sliding and fading exit crossings).
    let band_px = pixel(&crossing, crossing.width() - 30, 10);
    assert!(
        u16::from(band_px[2]) > u16::from(band_px[0]) + 20,
        "leaving route keeps its blue canvas in the top band mid-crossing: {band_px:?}"
    );
    let done = p.host().now() + 1000.0;
    p.tick(done);
    p.frame();

    // 2. Inner route pushed inside a sheet paints its D3 canvas across the sheet's handle band.
    tap(&mut p, "open-sheet").unwrap();
    let rest = p.host().now() + 1000.0;
    p.tick(rest);
    p.frame();
    tap(&mut p, "open-inner").unwrap();
    let rest2 = p.host().now() + 1000.0;
    p.tick(rest2);
    let frame = p.frame();
    let (_, sheet) = p.top_sheet().expect("sheet is open");
    let handle_px = pixel(&frame, 30, (sheet.1 + SHEET_HANDLE / 2.0) as u32);
    let body_px = pixel(&frame, 30, (sheet.1 + SHEET_HANDLE + 80.0) as u32);
    assert_eq!(
        handle_px, body_px,
        "inner pushed sheet route paints its D3 canvas over both handle band and body: {handle_px:?} vs {body_px:?}"
    );
    assert!(
        body_px[2] > body_px[0] + 100,
        "inner pushed sheet route canvas is blue: {body_px:?}"
    );
}

/// Under the owner layout, rounded crossings — `navigationSource` container transforms and
/// predictive-Back previews — pose and clip in the owner's full block so the container never
/// protrudes above its source card at `t = 0` and preserves the D3 canvas in both top and bottom
/// bands through container push, kept-route return, and rounded predictive-Back preview (LLP 1123 D3).
#[test]
fn under_the_owner_layout_container_transform_and_predictive_back_keep_canvas() {
    let source = r##"routes nav
  home "/"
    detail "/detail"
    plain "/plain"
component App
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="#ffffff"
            button id="card" press=open("/detail") testId="open-card" position="absolute" left=40 top=180 width=160 height=80 background-color="#eeeeee"
              text "Card"
            button press=open("/plain") testId="open-plain" position="absolute" left=40 top=300 width=160 height=48
              text "Plain"
        if e.name == "detail"
          column navigationKey=`${e.id}` navigationSource="card" testId="route-detail" background-color="rgba(0, 128, 255, 0.5)" height=60
            text "Detail body"
        if e.name == "plain"
          column navigationKey=`${e.id}` testId="route-plain" position="absolute" inset=0 background-color="rgba(0, 128, 255, 0.5)"
            text "Plain body"
"##;
    let (mut p, _) = barred(source);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    p.frame();
    let card_id = {
        let k = p.host().kernel();
        k.node_by_key(k.find_by_test_id("open-card")[0]).unwrap().id
    };
    let card = p.rect_of(card_id).unwrap();

    // 1. Container transform push: at t = 0, no Canvas or blue banner protrudes above the source card.
    tap(&mut p, "open-card").unwrap();
    let start = p.frame();
    let above_card = pixel(&start, (card.0 + 40.0) as u32, (card.1 - 12.0) as u32);
    assert_eq!(
        above_card,
        [255, 255, 255],
        "container transform must not protrude above its source card at t=0: {above_card:?}"
    );
    // Near the end of the 400ms push (t = 0.95, still mid-container-transform), both top and
    // bottom bands carry the destination canvas.
    let near_end = p.host().now() + 380.0;
    p.tick(near_end);
    let growing = p.frame();
    let top_px = pixel(&growing, 200, 10);
    let bottom_px = pixel(&growing, 200, growing.height() - 10);
    assert!(
        u16::from(top_px[2]) > u16::from(top_px[0]) + 40,
        "container transform paints D3 canvas in top band near t=1: {top_px:?}"
    );
    assert!(
        u16::from(bottom_px[2]) > u16::from(bottom_px[0]) + 40,
        "container transform paints D3 canvas in bottom band near t=1: {bottom_px:?}"
    );

    // Settle detail route, then pop via system Back (KeptRoute replay through container return).
    let settled = p.host().now() + 1000.0;
    p.tick(settled);
    p.frame();
    let now = p.host().now();
    assert!(p.system_back(now));
    p.tick(now + 40.0);
    let returning = p.frame();
    let ret_px = pixel(&returning, (card.0 + 40.0) as u32, (card.1 + 40.0) as u32);
    assert!(
        u16::from(ret_px[2]) > u16::from(ret_px[0]) + 20,
        "kept-route container return keeps its canvas mid-flight: {ret_px:?}"
    );
    p.tick(now + 1200.0);
    let home = p.frame();
    assert_eq!(pixel(&home, 200, 10), [255, 255, 255]);

    // 2. Plain route predictive-Back preview (`cross.height.is_none() && cross.radius > 0`):
    //    rounded clip in owner-block space keeps D3 canvas in both top and bottom bands.
    tap(&mut p, "open-plain").unwrap();
    let rest = p.host().now() + 1000.0;
    p.tick(rest);
    p.frame();
    let pnow = p.host().now();
    assert!(p.back_progress(0, 0.0, 0, pnow));
    assert!(p.back_progress(1, 0.5, 0, pnow + 16.0));
    let preview = p.frame();
    // At progress=0.5, scale=0.95 about center: top edge is at 0.025*H (~23px), bottom at 0.975*H (~893px).
    // Sample inside the shrunk top band (~32px < 52px status/bar) and bottom band (~886px > H-34).
    let top_y = (preview.height() as f32 * 0.025 + 10.0) as u32;
    let bot_y = (preview.height() as f32 * 0.975 - 10.0) as u32;
    let pv_top = pixel(&preview, preview.width() / 2, top_y);
    let pv_bottom = pixel(&preview, preview.width() / 2, bot_y);
    assert!(
        u16::from(pv_top[2]) > u16::from(pv_top[0]) + 40,
        "predictive-Back rounded clip keeps D3 canvas in top band (y={top_y}): {pv_top:?}"
    );
    assert!(
        u16::from(pv_bottom[2]) > u16::from(pv_bottom[0]) + 40,
        "predictive-Back rounded clip keeps D3 canvas in bottom band (y={bot_y}): {pv_bottom:?}"
    );
}

/// Under the owner layout, `set_keyboard_progress` delivers owner updates immediately without
/// waiting for a commit: readers of `--exact-keyboard-inset-bottom` and scroller keyboard insets
/// move step by step through the animation and return to the window's inset once it ends (LLP 1123 D7).
#[test]
fn under_the_owner_layout_keyboard_progress_updates_owners_immediately() {
    let source = |policy: &str| {
        format!(
            r##"routes nav
  home "/"
component App
  action back
    nav = back(nav)
  view
    main navigationKey=`${{top(nav).id}}` navigationBack="back" viewport-fit="cover" interactive-widget="{policy}" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${{e.id}}` testId="route-home" position="absolute" inset=0
            column testId="list" flex-grow=1 overflow-y="scroll"
              column height=1500 flex-shrink=0
            column testId="probe" flex-shrink=0 padding-bottom="var(--exact-keyboard-inset-bottom, 5px)"
              column height=20 flex-shrink=0
"##
        )
    };

    // Under overlays-content: `--exact-keyboard-inset-bottom` and keyboard facts update live at
    // each progress step without waiting for a commit. `WINDOW` has a 24pt bottom bar, so the
    // content root ends 24pt above the window's bottom; a keyboard of depth `d` overlaps `probe`
    // by `d - 24`.
    let (mut p, _) = barred(&source("overlays-content"));
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    let probe = id_of(&p, "probe");
    assert!((p.rect_of(probe).unwrap().3 - 20.0).abs() < 0.5);
    assert!(!p.host().kernel().keyboard_facts(probe).unwrap().docked);
    p.dirty = false;
    p.set_keyboard_progress(Some(120.0));
    assert!(p.dirty, "progress step marks the presenter dirty");
    assert!(
        (p.rect_of(probe).unwrap().3 - 116.0).abs() < 0.5,
        "probe height with 120pt keyboard over 24pt bar: {:?}",
        p.rect_of(probe)
    );
    assert_eq!(
        p.host().kernel().keyboard_facts(probe).unwrap().occupancy[3],
        120.0
    );
    p.set_keyboard_progress(Some(240.0));
    assert!(
        (p.rect_of(probe).unwrap().3 - 236.0).abs() < 0.5,
        "probe height with 240pt keyboard over 24pt bar: {:?}",
        p.rect_of(probe)
    );
    p.set_keyboard_progress(None);
    assert!(
        (p.rect_of(probe).unwrap().3 - 20.0).abs() < 0.5,
        "probe returns once progress ends: {:?}",
        p.rect_of(probe)
    );

    // Under resizes-visual: a scroller filling the route takes the keyboard inset live at each
    // progress step and restores its base inset when progress clears.
    let scroller_source = r##"routes nav
  home "/"
component App
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" interactive-widget="resizes-visual" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` testId="route-home" position="absolute" inset=0
            column testId="list" flex-grow=1 overflow-y="scroll"
              column height=1500 flex-shrink=0
"##;
    let (mut p, _) = barred(scroller_source);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    let list_key = p.host().kernel().find_by_test_id("list")[0];
    let base_bottom = p
        .host()
        .safe_area
        .scroll_claim(list_key)
        .map_or(0.0, |c| c.insets[2]);
    p.set_keyboard_progress(Some(180.0));
    let during = p
        .host()
        .safe_area
        .scroll_claim(list_key)
        .expect("scroller claim during keyboard progress");
    assert!(
        (during.insets[2] - 180.0).abs() < 0.5,
        "scroller bottom inset follows progress: {during:?}"
    );
    p.set_keyboard_progress(None);
    let after = p
        .host()
        .safe_area
        .scroll_claim(list_key)
        .map_or(0.0, |c| c.insets[2]);
    assert!(
        (after - base_bottom).abs() < 0.5,
        "{after} vs {base_bottom}"
    );
}

/// Under the owner layout, a first `set_window` whose size and zero insets leave the page frame
/// unchanged (so `fit_view` lays nothing out) and a later `overlays-content` keyboard change still
/// deliver owner updates immediately without waiting for a commit (LLP 1123 D7).
#[test]
fn under_the_owner_layout_a_first_window_at_the_same_size_delivers_owner_updates() {
    let source = r##"routes nav
  home "/"
component App
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" interactive-widget="overlays-content" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` testId="route-home" position="absolute" inset=0 justify-content="flex-end"
            column testId="probe" flex-shrink=0 padding-bottom="var(--exact-keyboard-inset-bottom, 5px)"
              column height=20 flex-shrink=0
"##;
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(source),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    let _ = p.after_commit();
    let probe = id_of(&p, "probe");
    // No window told yet: keyboard is unreported so D6 keyboard facts are None.
    assert_eq!(
        p.host().kernel().keyboard_facts(probe),
        None,
        "before set_window keyboard is unreported"
    );
    // First set_window at the exact same size with zero insets lays nothing out in fit_view.
    let mut window = Window {
        size: (412., 840.),
        bars: [0.0; 4],
        cutout: [0.0; 4],
        keyboard: [0.0; 4],
        gestures: [0.0; 4],
    };
    assert_eq!(p.set_window(window), None);
    let dismissed = p
        .host()
        .kernel()
        .keyboard_facts(probe)
        .expect("first set_window transitions keyboard from unreported to dismissed");
    assert!(!dismissed.docked && dismissed.occupancy[3] == 0.0);
    assert!((p.rect_of(probe).unwrap().3 - 20.0).abs() < 0.5);
    // Raising the keyboard under overlays-content changes neither viewport size nor env insets.
    window.keyboard = [0.0, 0.0, 260.0, 0.0];
    assert_eq!(p.set_window(window), None);
    let shown = p
        .host()
        .kernel()
        .keyboard_facts(probe)
        .expect("overlays-content keyboard facts delivered immediately");
    assert!(shown.docked && (shown.occupancy[3] - 260.0).abs() < 0.5);
    assert!(
        (p.rect_of(probe).unwrap().3 - 280.0).abs() < 0.5,
        "overlays-content keyboard delivers immediately: {:?}",
        p.rect_of(probe)
    );
}

/// Under the owner layout, a fit that changes nothing tells the owners nothing (no per-frame
/// owner-sync work on redraws).
#[test]
fn under_the_owner_layout_a_fit_that_changes_nothing_syncs_no_owners() {
    let (mut p, _) = barred(APP);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    let before = p.window.owner_syncs;
    assert_eq!(p.fit_window(), None);
    assert_eq!(p.fit_window(), None);
    assert_eq!(
        p.window.owner_syncs, before,
        "a no-op fit re-sent the owners' updates"
    );
}

/// Under the owner layout, rooms that `set_bar_rooms` stores without a layout (`Ok(false)`) still
/// reach the owners, whose configurations read them; the same rooms again sync nothing.
#[test]
fn under_the_owner_layout_rooms_stored_without_a_layout_reach_the_owners() {
    let (mut p, _) = barred(APP);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    // Perturb only `subtitled` and `sheet` rooms (not `bars.bands`, since `APP`'s home route has
    // no subtitle and no open sheet): `set_bar_rooms` stores them without a layout (`Ok(false)`),
    // yet owner configurations read them so `fit_bars` must still sync owners once.
    let kept_room = p.host.navigation.bars.room;
    assert_eq!(p.host.set_bar_rooms(kept_room, 0.0, (0.0, 0.0)), Ok(false));
    let _ = p.after_commit();
    let before = p.window.owner_syncs;
    assert_eq!(p.fit_bars(), None);
    assert_eq!(p.window.owner_syncs, before + 1);
    assert_eq!(p.fit_bars(), None);
    assert_eq!(
        p.window.owner_syncs,
        before + 1,
        "unchanged rooms must not re-sync owners"
    );
    // Changing `room` itself changes `bars.bands` and restores the route's top bar band.
    let list = id_of(&p, "list");
    let barred_top = p.rect_of(list).unwrap().1;
    let _ = p.host.set_bar_rooms(Some((0.0, 0.0, 0.0)), 0.0, (0.0, 0.0));
    let _ = p.after_commit();
    assert!(p.rect_of(list).unwrap().1 < barred_top - 10.0);
    assert_eq!(p.fit_bars(), None);
    assert!(
        (p.rect_of(list).unwrap().1 - barred_top).abs() < 0.5,
        "restored bar rooms must reach the route's owner band"
    );
}

/// Under the owner layout and the default `resizes-content`, a route's content root clears the
/// keyboard as its animation shows it where the page does not (dismissal: window inset already 0),
/// clears nothing more where the page already ends at the window's inset (rise: no double
/// clearance), and switching `interactive-widget` on a commit between `resizes-content` and
/// `overlays-content` moves clearance between the content root and `--exact-keyboard-inset-bottom`
/// readers (LLP 1123 D7).
#[test]
fn under_the_owner_layout_resizes_content_follows_progress_without_clearing_twice() {
    let source = r##"routes nav
  home "/"
component App
  state overlays = false
  action back
    nav = back(nav)
  action toggle
    overlays = !overlays
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" interactive-widget=(overlays ? "overlays-content" : "resizes-content") width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` testId="route-home" position="absolute" inset=0
            button press=toggle testId="toggle" height=40 flex-shrink=0
              text "Toggle"
            column testId="list" flex-grow=1 overflow-y="scroll"
              column height=1500 flex-shrink=0
            column testId="probe" height="calc(20px + var(--exact-keyboard-inset-bottom, 0px))" flex-shrink=0
"##;
    let (mut p, _) = barred(source);
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    p.host.project_bars();
    let _ = p.after_commit();
    let probe = id_of(&p, "probe");
    let base_bottom = {
        let r = p.rect_of(probe).unwrap();
        r.1 + r.3
    };
    // 1. Dismissal: window keyboard is already 0 while progress is 200; the content root lifts
    //    above the 200pt keys (replacing the 24pt bottom bar, net rise 176pt).
    p.set_keyboard_progress(Some(200.0));
    let during_dismiss = {
        let r = p.rect_of(probe).unwrap();
        r.1 + r.3
    };
    assert!(
        (during_dismiss - (base_bottom - (200.0 - 24.0))).abs() < 0.5,
        "dismissal lifts content root: {during_dismiss} vs base {base_bottom}"
    );
    // 2. Progress clears: probe returns to base.
    p.set_keyboard_progress(None);
    let restored = {
        let r = p.rect_of(probe).unwrap();
        r.1 + r.3
    };
    assert!(
        (restored - base_bottom).abs() < 0.5,
        "{restored} vs {base_bottom}"
    );
    // 3. Rise: window keyboard is 300 (page frame already shortened by 300), progress 100 then
    //    300: the keys sit at or below the shortened page frame, so no extra clearance is added.
    let base_window = *p.window().unwrap();
    let mut risen = base_window;
    risen.keyboard = [0.0, 0.0, 300.0, 0.0];
    assert_eq!(p.set_window(risen), None);
    let page_bottom = p.viewport.1;
    for progress in [Some(100.0), Some(300.0), None] {
        p.set_keyboard_progress(progress);
        let r = p.rect_of(probe).unwrap();
        assert!(
            ((r.1 + r.3) - page_bottom).abs() < 0.5,
            "rise progress {progress:?} must not double-clear: bottom {} vs page {page_bottom}",
            r.1 + r.3
        );
    }
    // 4. Policy flip on commit: back to window keyboard 0 with progress 180 held, toggling from
    //    `resizes-content` to `overlays-content` returns the content root to base and exposes the
    //    156pt keyboard inset (180 - 24pt bottom bar) to `--exact-keyboard-inset-bottom` readers.
    assert_eq!(p.set_window(base_window), None);
    p.set_keyboard_progress(Some(180.0));
    let lifted = {
        let r = p.rect_of(probe).unwrap();
        r.1 + r.3
    };
    assert!((lifted - (base_bottom - (180.0 - 24.0))).abs() < 0.5);
    let toggle = id_of(&p, "toggle");
    let tr = p.rect_of(toggle).unwrap();
    let _ = p.pointer_down(tr.0 + 10.0, tr.1 + 10.0, 0.0);
    let _ = p.pointer_up(tr.0 + 10.0, tr.1 + 10.0, 0.0);
    let after_flip = p.rect_of(probe).unwrap();
    assert!(
        ((after_flip.1 + after_flip.3) - base_bottom).abs() < 0.5,
        "overlays-content keeps content root at base: {after_flip:?} vs {base_bottom}"
    );
    assert!(
        (after_flip.3 - (20.0 + (180.0 - 24.0))).abs() < 0.5,
        "overlays-content delivers keyboard inset to readers: {after_flip:?}"
    );
}

/// Under `viewport-fit="auto"` with the owner layout on, an authored custom tablist
/// (`appearance="none"`) keeps its non-owner bottom edge cover for the gesture bar while the route
/// inside the tabpanel above it clips the window's bottom safe strip out of its band and ends flush
/// at the custom tablist without duplicate clearance (LLP 1123 D1, D3).
#[test]
fn under_the_owner_layout_custom_tablist_clears_gesture_bar_and_route_above_it_once() {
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
      row role="tablist" appearance="none" testId="custom-tabs" height=40
        button role="tab" aria-controls="panel-home" aria-selected="true" testId="tab-item" height=40
          text "Home"
"#;
    let boot = |extra: &str| {
        let (mut p, _) = barred(&base.replace("EXTRA", extra));
        p.host.runner_mut().kernel_mut().set_owner_layout(true);
        p.host.project_bars();
        let _ = p.after_commit();
        p
    };

    let mut p = boot(r#"navigationBar="none""#);
    let custom_tabs = id_of(&p, "custom-tabs");
    let slot = p.host().kernel().node(custom_tabs).unwrap().key.index;
    assert_eq!(
        p.host().kernel().arena().cover(slot),
        Some(exact_kernel::HostCover::Edges([0., 0., 24., 0.])),
        "custom tablist keeps its non-owner bottom cover under owner layout"
    );
    let tabs = p.rect_of(custom_tabs).unwrap();
    let tab_item = p.rect_of(id_of(&p, "tab-item")).unwrap();
    let body = p.rect_of(id_of(&p, "body")).unwrap();
    let foot = p.rect_of(id_of(&p, "foot")).unwrap();
    assert_eq!(
        tabs.3, 64.,
        "content-box tablist grows by 24 dp bottom cover"
    );
    assert!(
        tab_item.1 + tab_item.3 <= 916. - 24. + 0.5,
        "custom tablist clears the 24 dp bottom gesture bar: {tab_item:?} in {tabs:?}"
    );
    assert_eq!(
        update(&p, "route").band,
        Some([52., 0., 0., 0.]),
        "route above custom tablist clips window bottom safe strip out of its band"
    );
    assert_eq!(body.1, 52., "route clears status bar");
    assert_eq!(
        foot.1 + foot.3,
        tabs.1,
        "route ends flush at custom tablist without duplicate bottom safe-area clearance"
    );

    let mut p = boot(r#"navigationBar="none" -exact-safe-area-ignore="container top""#);
    let tabs = p.rect_of(id_of(&p, "custom-tabs")).unwrap();
    let body = p.rect_of(id_of(&p, "body")).unwrap();
    let foot = p.rect_of(id_of(&p, "foot")).unwrap();
    assert_eq!(
        body.1, 0.,
        "route taking top container region starts at y = 0"
    );
    assert_eq!(
        foot.1 + foot.3,
        tabs.1,
        "route still ends flush at custom tablist"
    );
}

/// Under the owner layout, an in-flow route whose auto-height parent collapses to zero once the
/// route takes a host block falls back to the nearest visible sized ancestor (or the viewport) on
/// both initial sync and subsequent commits, never crushing the route's block to zero height.
#[test]
fn under_the_owner_layout_auto_height_route_parent_does_not_collapse_route_block() {
    let source = r#"component App
  state count = 0
  action bump
    count = count + 1
  view
    main navigationKey="home" navigationBack="back"
      column navigationKey="home" testId="route"
        button press=bump testId="bump" height=40
          text `Count ${count}`
"#;
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(source),
        Nothing,
        (412., 840.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p.host.runner_mut().kernel_mut().set_owner_layout(true);
    let _ = p.after_commit();

    let route = id_of(&p, "route");
    let block = p
        .host()
        .kernel()
        .owner_block(route)
        .expect("route has non-zero owner block after initial sync");
    assert_eq!(
        (block.width, block.height),
        (412., 840.),
        "collapsed auto-height main falls back to viewport height"
    );

    // A second commit must keep the same non-zero block instead of reading the collapsed 0-height parent.
    tap(&mut p, "bump").unwrap();
    let block_after = p
        .host()
        .kernel()
        .owner_block(route)
        .expect("route keeps non-zero owner block after second commit");
    assert_eq!((block_after.width, block_after.height), (412., 840.));
}

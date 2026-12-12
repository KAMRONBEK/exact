//! The split (LLP 1123 D2): its list is a pane in a
//! block of its column beside the detail's pane, and each pane's band takes
//! the window's unsafe sides only where the pane meets them.
use super::regression::{act, after};
use super::*;
use exact_kernel::{BlockAxis, BlockShown};

/// `p` laid out from its next commit on.
fn owners(mut p: Presenter<()>) -> Presenter<()> {
    assert_eq!(p.after_commit(), None);
    p
}

/// A route's block's size, where it has one.
fn block(p: &Presenter<()>, view: ViewId) -> Option<(BlockAxis, BlockAxis)> {
    p.host
        .kernel()
        .host_block(view)
        .map(|b| (b.width, b.height))
}

#[test]
fn the_list_is_a_pane_in_its_columns_block() {
    let mut p = owners(boot(1200., ""));
    let home = id(&p, "route-home");
    let column = Some((BlockAxis::Is(320.), BlockAxis::Is(800.)));
    assert_eq!(block(&p, home), column);
    assert_eq!(cover(&p, home), None, "no cover narrows it");
    assert_eq!(
        p.host.kernel().node(id(&p, "rows")).unwrap().frame.width,
        320.
    );
    assert_eq!(p.box_of(id(&p, "rows")).unwrap().rect.0, 0.);
    assert_eq!(
        p.host.kernel().host_block_shown(home),
        BlockShown::Alongside
    );
    // Live beside the detail, not live under a presentation over both
    tap(&mut p, "a");
    assert!(!p.host.runner().inactive(id(&p, "a")));
    tap(&mut p, "sheet-item");
    assert_eq!(p.host.kernel().host_block_shown(home), BlockShown::Under);
    assert!(p.host.runner().inactive(id(&p, "a")));
    tap(&mut p, "close");
    assert_eq!(
        p.host.kernel().host_block_shown(home),
        BlockShown::Alongside
    );
    // Without the split it is an ordinary route again, in a block of its parent's size
    // Below every host's width for a split
    assert_eq!(p.resize(500., 800.), None);
    assert!(state(&mut p).is_null());
    assert_eq!(
        block(&p, home),
        Some((BlockAxis::Is(500.), BlockAxis::Is(800.)))
    );
    assert_eq!(p.host.kernel().host_block_shown(home), BlockShown::InStack);
    assert_eq!(p.resize(1200., 800.), None);
    assert_eq!(block(&p, home), column);
}

#[test]
fn a_list_is_refused_only_where_its_margin_box_leaves_its_column() {
    // A list that fills its column splits, as does one its margin moves in from the column's start; one its padding
    // widens past it is refused, once
    for (attributes, splits) in [
        (r#"width="100%" height=800"#, true),
        (r#"width=300 margin-left=20 height=800"#, true),
        (
            r#"width="100%" height=800 padding=16 box-sizing="content-box""#,
            false,
        ),
    ] {
        let source =
            (APP.replace("SPLIT", "")).replace("position=\"absolute\" inset=0", attributes);
        // Too narrow to split at boot, so the resize makes its first trial
        let mut p = owners(boot_source(500., &source));
        assert!(state(&mut p).is_null());
        assert_eq!(p.resize(1200., 800.), None);
        assert_eq!(state(&mut p).is_null(), !splits, "{attributes}");
        assert_eq!(p.after_commit(), None);
        assert_eq!(state(&mut p).is_null(), !splits, "{attributes}");
        // Refused, it is an ordinary route again, in a block of its parent's size
        let home = id(&p, "route-home");
        let width = if splits { 320. } else { 1200. };
        assert_eq!(block(&p, home).map(|(w, _)| w), Some(BlockAxis::Is(width)));
        let logs = p.host.agent(r#"{"op":"logs"}"#);
        let refusals = usize::from(!splits);
        assert_eq!(logs.matches("cannot narrow").count(), refusals, "{logs}");
    }
}

#[test]
fn each_pane_clears_only_the_cutout_on_its_outer_edge() {
    let source = APP.replace("SPLIT", "280")
        .replace("main navigationKey", r#"main viewport-fit="cover" navigationKey"#)
        .replace("column navigationKey=", r#"column navigationBar="none" navigationKey="#)
        .replace(r#"            input value=value"#, "            box height=20 width=\"100%\" testId=\"card\"\n            input value=value");
    let mut p = owners(boot_source(1200., &source));
    p.serve_windows(Box::new(SplitSurface));
    assert_eq!(p.serve_bars(Box::new(SplitSurface)), None);
    tap(&mut p, "a");
    p.tick(p.host.now() + 1000.);
    for (left, right) in [(52., 0.), (0., 52.), (0., 930.), (0., 0.)] {
        let window = Window {
            size: (1200., 800.),
            cutout: [0., right, 0., left],
            ..Default::default()
        };
        assert_eq!(p.set_window(window), None);
        p.frame();
        let safe_end = 1200.0_f32 - right;
        for (name, start, end) in [
            ("rows", left, safe_end.min(280.)),
            ("card", 281., safe_end.max(281.)),
        ] {
            let (x, _, w, _) = p.rect_of(id(&p, name)).unwrap();
            assert!(
                (x - start).abs() < 0.01 && (x + w - end).abs() < 0.01,
                "{name} with {left}/{right}: {x} + {w}"
            );
        }
    }
}

/// `APP`'s split, its routes placed by `placement`, in a navigator the owners'
/// pass does not visit: the first is another, which a test op makes so after
/// the plan's checks.
fn in_another_navigator(placement: &str, edit: &dyn Fn(String) -> String) -> Presenter<()> {
    let source = (APP.replace("SPLIT", "")).replace("position=\"absolute\" inset=0", placement)
        .replace("  view\n    main", "  view\n    column navigationBack=\"other-back\"\n      text \"Other navigator\"\n    main")
        .replace("            header", "            button id=\"other-back\" press=back testId=\"wrong-back\"\n              text \"Other Back\"\n            header");
    let source = source
        .replace(" navigate=follow", "")
        .replace(" navigationBack=\"back\"", " testId=\"navigator\"");
    let (head, body) = source.split_once("  view\n").unwrap();
    let source = format!(
        "{head}  view\n    box width=\"100%\" height=\"100%\"\n{}",
        body.lines()
            .map(|line| format!("  {line}\n"))
            .collect::<String>()
    );
    let mut p = owners(boot_source(1200., &edit(source)));
    p.host.apply_test_ops(&[exact_kernel::Op::SetProp {
        id: id(&p, "navigator"),
        prop: PropId::NavigationBack,
        value: exact_kernel::PropValue::Str("back".into()),
    }]);
    assert_eq!(p.host.commit(&[], None), None);
    let home = id(&p, "route-home");
    p.host.navigation.stack = Some(vec![home]);
    assert_eq!(p.after_commit(), None);
    p
}

/// A split in a navigator the owners' pass does not visit still gives its
/// list its column, and its back button the cover the list's stack takes.
#[test]
fn a_split_in_another_navigator_gives_its_list_its_column() {
    let mut p = in_another_navigator("position=\"absolute\" inset=0", &|s| s);
    let home = id(&p, "route-home");
    act(&mut p, "open", vec![exact_runner::Value::str("a")]);
    let item = id(&p, "route-item");
    p.host.navigation.stack = Some(vec![home, item]);
    assert_eq!(p.after_commit(), None);
    assert!(!state(&mut p).is_null(), "it splits");
    assert_eq!(
        block(&p, home),
        Some((BlockAxis::Is(320.), BlockAxis::Is(800.)))
    );
    assert_eq!(cover(&p, id(&p, "back-item")), Some(HostCover::Whole));
    assert_eq!(cover(&p, id(&p, "wrong-back")), None);
    // Its detail's owner update places it in its pane
    let map = p
        .host
        .kernel()
        .window_map(item)
        .expect("the detail's update");
    assert_eq!(map.0[4], split(&p).pane().0);
}

/// A box drawn over the list, after it among the routes' siblings, takes the
/// point over it for the shell and for `elementFromPoint` alike: the list lies
/// in a column of its own, in its place among its siblings.
#[test]
fn a_box_drawn_over_the_list_takes_the_point_over_it() {
    let source = (APP.replace("SPLIT", ""))
        .replace(
            "  state value",
            "  state found = \"\"\n  action probe(x: number, y: number)\n    found = match elementFromPoint(x, y) { case some(id) => id, case none => \"none\" }\n  state value",
        )
        .replace(
            "              text \"Close\"\n",
            "              text \"Close\"\n        if e.name == \"home\"\n          box id=\"over\" position=\"absolute\" left=0 top=200 width=320 height=60 background-color=\"#00ff00\" testId=\"over-list\"\n",
        );
    let mut p = owners(boot_source(1200., &source));
    tap(&mut p, "a");
    assert!(!state(&mut p).is_null(), "it splits");
    let over = id(&p, "over-list");
    assert_eq!(p.hit(100., 230.), Some(over));
    act(
        &mut p,
        "probe",
        vec![
            exact_runner::Value::Number(100.),
            exact_runner::Value::Number(230.),
        ],
    );
    assert_eq!(
        p.host.runner().slot("found"),
        Some(&exact_runner::Value::str("over"))
    );
}

/// `p`'s window, `width` by 800, with a cutout `left` and `right` points deep.
fn cut(p: &mut Presenter<()>, width: f32, left: f32, right: f32) {
    p.serve_windows(Box::new(SplitSurface));
    assert_eq!(p.serve_bars(Box::new(SplitSurface)), None);
    let window = Window {
        size: (width, 800.),
        cutout: [0., right, 0., left],
        ..Default::default()
    };
    assert_eq!(p.set_window(window), None);
    p.frame();
}

/// The list's root as `attributes` place it instead of filling its parent, in
/// a page that covers the window's cutouts, with no bars.
fn rooted(attributes: &str) -> String {
    (APP.replace("SPLIT", ""))
        .replace("position=\"absolute\" inset=0", attributes)
        .replace(
            "main navigationKey",
            r#"main viewport-fit="cover" navigationKey"#,
        )
        .replace(
            "column navigationKey=",
            r#"column navigationBar="none" navigationKey="#,
        )
}

/// The trial lays the list out with its column's band: a cutout on the
/// window's right, which the page's band holds and the column's does not,
/// leaves a list its padding widens past its column refused.
#[test]
fn the_trial_lays_the_list_out_with_its_columns_band() {
    let source = rooted(r#"width="100%" height=800 padding=16 box-sizing="content-box""#);
    // The page's band holds the cutout before the split's trial
    let mut p = owners(boot_source(500., &source));
    cut(&mut p, 500., 0., 52.);
    cut(&mut p, 1200., 0., 52.);
    assert!(
        state(&mut p).is_null(),
        "refused in its column, which the cutout misses"
    );
    // Back in the page, in a block of its parent's size
    let home = id(&p, "route-home");
    let parent = p.host.kernel().node(home).unwrap().parent.unwrap();
    let size = p.host.kernel().node(parent).unwrap().frame;
    let page = (BlockAxis::Is(size.width), BlockAxis::Is(size.height));
    assert_eq!(block(&p, home), Some(page));
}

/// The trial reads the list's margins as its layout resolved them: a
/// percentage of the width its column leaves after the band.
#[test]
fn the_trial_reads_the_lists_resolved_margins() {
    let source = rooted(r#"width="90%" margin-right="10%" height=800"#);
    let mut p = owners(boot_source(500., &source));
    cut(&mut p, 500., 52., 0.);
    cut(&mut p, 1200., 52., 0.);
    assert!(!state(&mut p).is_null(), "it fits its column");
}

/// A split route's owner space starts at its column: the window map puts
/// what the route lays out where the shell draws it.
#[test]
fn a_split_routes_window_map_starts_at_its_column() {
    let source = APP
        .replace("SPLIT", "")
        .replace("main navigationKey", r#"main viewport-fit="cover" navigationKey"#)
        .replace("column navigationKey=", r#"column navigationBar="none" navigationKey="#)
        .replace("list testId=\"rows\"", "list id=\"rows\" testId=\"rows\"")
        .replace("component App", "shape Seen\n  available: bool\n  generation: number\n  frame: option<DOMRect>\ncomponent App")
        .replace(
            "  state value",
            "  resource seen = exactGeometry(\"rows\", \"window\") as shape Seen\n  state seenX = -1\n  action look\n    seenX = match seen.frame { case some(f) => f.x, case none => -1 }\n  state value",
        );
    let mut p = owners(boot_source(1200., &source));
    cut(&mut p, 1200., 52., 0.);
    assert_eq!(p.after_commit(), None);
    let painted = p.box_of(id(&p, "rows")).unwrap().rect.0;
    assert_eq!(painted, 52.);
    act(&mut p, "look", vec![]);
    assert_eq!(
        p.host.runner().slot("seenX"),
        Some(&exact_runner::Value::Number(52.))
    );
}

/// Moving between the page and a pane at one window size changes a route's
/// configuration's identity, so an `observed-max` reader measures afresh.
#[test]
fn a_route_moving_out_of_its_pane_changes_its_configuration() {
    let source = rooted(r#"width=(wide ? 600 : 320) height=800"#).replace(
        "  state value",
        "  state wide = false\n  action widen\n    wide = true\n  state value",
    );
    let mut p = owners(boot_source(1200., &source));
    tap(&mut p, "a");
    assert!(!state(&mut p).is_null());
    let item = id(&p, "route-item");
    let identity = |p: &Presenter<()>| {
        (p.owner_updates().into_iter())
            .find(|(view, _)| *view == item)
            .and_then(|(_, update)| update.configuration)
    };
    let in_pane = identity(&p);
    act(&mut p, "widen", vec![]);
    assert!(
        state(&mut p).is_null(),
        "a list wider than its column ends the split"
    );
    assert_ne!(identity(&p), in_pane);
}

/// Under a full-screen route that shows the split through it and a route
/// pushed over that, which hides the page, the list is hidden as the detail is.
#[test]
fn the_list_is_hidden_where_navigation_hides_the_detail() {
    let source = (APP.replace("SPLIT", ""))
        .replace(r#"(e.name == "sheet" ? "modal" : "push")"#, r#"(e.name == "sheet" ? "fullscreen" : "push")"#)
        .replace(
            "navigationSplit=(e.name == \"home\" ? \"\" : \"\")",
            "navigationSplit=(e.name == \"home\" ? \"\" : \"\") background-color=(e.name == \"sheet\" ? \"#00000040\" : \"#ffffff\")",
        );
    let mut p = owners(boot_source(1200., &source));
    tap(&mut p, "a");
    tap(&mut p, "sheet-item");
    let home = id(&p, "route-home");
    assert_eq!(
        p.host.kernel().host_block_shown(home),
        BlockShown::Under,
        "shown through it"
    );
    act(&mut p, "deeper", vec![]);
    assert_eq!(p.host.kernel().host_block_shown(home), BlockShown::Hidden);
}

/// A split with no detail is hidden under a full-screen route that hides the
/// page and shown again when it goes, as the stacks' projection decides.
#[test]
fn a_list_with_no_detail_follows_a_full_screen_route_over_it() {
    let source = (APP.replace("SPLIT", "")).replace(
        r#"(e.name == "sheet" ? "modal" : "push")"#,
        r#"(e.name == "sheet" ? "fullscreen" : "push")"#,
    );
    let mut p = owners(boot_source(1200., &source));
    let home = id(&p, "route-home");
    assert_eq!(
        p.host.kernel().host_block_shown(home),
        BlockShown::Alongside
    );
    act(&mut p, "sheet", vec![]);
    assert_eq!(p.host.kernel().host_block_shown(home), BlockShown::Hidden);
    act(&mut p, "back", vec![]);
    assert_eq!(
        p.host.kernel().host_block_shown(home),
        BlockShown::Alongside
    );
}

/// A split route's window map moves with a scroll of the split's holder, as
/// its pane does.
#[test]
fn a_split_routes_window_map_follows_its_holders_scroll() {
    let source = APP
        .replace("SPLIT", "")
        .replace("main navigationKey", "main overflow=\"auto\" testId=\"parent\" navigationKey")
        .replace("input value=", "input id=\"editor\" value=")
        .replace("component App", "shape Seen\n  available: bool\n  generation: number\n  frame: option<DOMRect>\ncomponent App")
        .replace(
            "  state value",
            "  resource seen = exactGeometry(\"editor\", \"window\") as shape Seen\n  state seenY = -1\n  action look\n    seenY = match seen.frame { case some(f) => f.y, case none => -1 }\n  state value",
        )
        + "      box position=\"absolute\" top=1200 width=1 height=1\n";
    let mut p = owners(boot_source(1200., &source));
    tap(&mut p, "a");
    let parent = id(&p, "parent");
    p.wheel(parent, 0., 100.).unwrap();
    assert_eq!(p.scroll_of(parent).1, 100.);
    let painted = p.box_of(id(&p, "field-item")).unwrap().rect.1;
    act(&mut p, "look", vec![]);
    assert_eq!(
        p.host.runner().slot("seenY"),
        Some(&exact_runner::Value::Number(f64::from(painted)))
    );
}

/// The trial lays the list out with the band of its column, not the page's:
/// widened into a window whose right cutout reaches 50 points into the
/// column, a list its padding widens to 302 points fits.
#[test]
fn the_trial_reads_the_band_its_column_meets() {
    let source = rooted(r#"width="100%" height=800 padding=16 box-sizing="content-box""#);
    let mut p = owners(boot_source(500., &source));
    cut(&mut p, 1200., 0., 930.);
    assert!(
        !state(&mut p).is_null(),
        "it fits the column its cutout narrows"
    );
}

/// A zoom into a detail starts from where the detail lies, in its pane.
#[test]
fn a_zoom_into_a_split_detail_starts_at_its_pane() {
    let source = (APP.replace("SPLIT", "280"))
        .replace("main navigationKey", r#"main viewport-fit="cover" navigationKey"#)
        .replace("column navigationKey=", r#"column navigationBar="none" navigationSource=(e.name == "item" ? "card" : "") navigationKey="#)
        .replace("list testId=\"rows\"", "list id=\"card\" testId=\"rows\"");
    let mut p = owners(boot_source(1200., &source));
    // A cutout the detail's pane meets on its right, there before the detail comes
    cut(&mut p, 1200., 0., 52.);
    tap(&mut p, "a");
    p.frame();
    let pane = split(&p).pane();
    let cleared = (pane.0, pane.2 - 52.);
    let item = p.host.kernel().node(id(&p, "route-item")).unwrap().frame;
    assert_eq!(item.width, cleared.1, "the detail clears it");
    let (bounds, crossing) = p.zoom_bounds();
    assert!(!bounds.is_empty(), "the detail zooms");
    assert_eq!((bounds[0].0, bounds[0].2), (pane.0, pane.2));
    let crossing = crossing.expect("the crossing runs");
    assert_eq!(
        (crossing.0, crossing.2),
        (pane.0, pane.2),
        "and starts at the detail's owner block across its pane"
    );
}

/// A flight into a detail an authored part scales aims at the detail's rest
/// in its pane.
#[test]
fn a_flight_into_a_scaled_split_detail_aims_at_its_pane() {
    let motion = "keyframes grow\n  from scale=\"0.5\"\nstyle Grows\n  ::view-transition-new\n    animation=\"grow 400ms linear both\"\ncomponent App";
    let source = (APP.replace("SPLIT", "").replace("component App", motion))
        .replace(
            "testId=`route-${e.name}`",
            "class=Grows background-color=\"#ffffff\" testId=`route-${e.name}`",
        )
        .replace(
            "            list testId=\"rows\"",
            "            box sharedElement=\"photo\" width=80 height=60 background-color=\"#ff0000\"\n            list testId=\"rows\"",
        )
        .replace(
            "            button press=deeper height=48",
            "            box sharedElement=\"photo\" width=400 height=300 background-color=\"#ff0000\" -exact-layout-transition=\"none\"\n            button press=deeper height=48",
        );
    let (p, error) = Presenter::boot_with_fixture_fonts(
        &crate::test_plan(&source),
        (),
        (1200., 800.),
        1.,
        PathBuf::new(),
        PainterChoice::Canvas,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let mut p = owners(p);
    p.host_mut().flights.enabled = true;
    after(&mut p, 16.);
    tap(&mut p, "a");
    after(&mut p, 200.);
    let view = id(&p, "route-item");
    let posed = (p.boxes().iter()).rfind(|b| b.id == view).unwrap().rect;
    let rest = p.pane_frame(view).unwrap();
    assert!(posed.2 < rest.width - 1.0, "{posed:?} is scaled");
    let [sx, sy, x, y] = p.brush.shared.frames[0].unpose;
    let aimed = (posed.0 * sx + x, posed.1 * sy + y);
    assert!(
        (aimed.0 - rest.x).abs() < 0.5 && (aimed.1 - rest.y).abs() < 0.5,
        "{aimed:?} {rest:?}"
    );
}

/// `rooted(attributes)` whose split waits for the `enable` action, with a
/// window whose left cutout of 52 points has gone, at one size: a reader under
/// `observed-max` in the page holds the 52 points it had.
fn held(attributes: &str, reader: &str) -> Presenter<()> {
    let source = rooted(attributes)
        .replace(
            "navigationSplit=(e.name == \"home\" ? \"\" : \"\")",
            "navigationSplit=(e.name == \"home\" ? (split ? \"\" : \"none\") : \"\")",
        )
        .replace(
            "  state value",
            "  state split = false\n  action enable\n    split = true\n  state value",
        )
        .replace(
            "            list testId=\"rows\"",
            &format!("{reader}            list testId=\"rows\""),
        );
    let mut p = owners(boot_source(1200., &source));
    cut(&mut p, 1200., 52., 0.);
    let gone = Window {
        size: (1200., 800.),
        ..Default::default()
    };
    assert_eq!(p.set_window(gone), None);
    p.frame();
    p
}

/// The trial lays the list out with the largest band of its column's
/// configuration, which starts from the column's own: a list the page's
/// held band would narrow to fit is refused, as it would overflow once shown.
#[test]
fn the_trial_measures_a_tracked_reader_in_its_columns_configuration() {
    let mut p = held(
        r#"width="calc(100% - var(--exact-layout-margins-inset-left))" height=800 padding=16 box-sizing="content-box" -exact-safe-area-track="observed-max""#,
        "",
    );
    act(&mut p, "enable", vec![]);
    assert!(state(&mut p).is_null(), "refused");
}

/// A refused trial leaves the largest band the list held in the page.
#[test]
fn a_refused_trial_keeps_the_pages_largest_band() {
    let mut p = held(
        r#"width=600 height=800"#,
        "            box testId=\"reader\" height=10 padding-top=\"var(--exact-layout-margins-inset-left)\" -exact-safe-area-track=\"observed-max\"\n",
    );
    let reader = p.host.kernel().node(id(&p, "reader")).unwrap().key;
    let top = |p: &Presenter<()>| p.host.kernel().resolved_padding(reader).unwrap().1;
    assert_eq!(top(&p), 52., "the band it held");
    act(&mut p, "enable", vec![]);
    assert!(state(&mut p).is_null(), "refused");
    assert_eq!(top(&p), 52., "and holds after the trial");
}

/// The window's frame of the box `id` as `exactGeometry` reads it, by the
/// action `look` into `seenY`, in `source`'s component `App`.
fn watching(source: &str, id: &str) -> String {
    let watch = format!(
        "shape Seen\n  available: bool\n  generation: number\n  frame: option<DOMRect>\ncomponent App\n  resource seen = exactGeometry(\"{id}\", \"window\") as shape Seen\n  state seenY = -1\n  action look\n    seenY = match seen.frame {{ case some(f) => f.y, case none => -1 }}\n"
    );
    source.replacen("component App\n", &watch, 1)
}

/// `p`'s window fact of the box it watches (`watching`) against where it is
/// painted, the box `painted` names.
fn seen_where_painted(p: &mut Presenter<()>, painted: &str) {
    let y = p.box_of(id(p, painted)).unwrap().rect.1;
    act(p, "look", vec![]);
    assert_eq!(
        p.host.runner().slot("seenY"),
        Some(&exact_runner::Value::Number(f64::from(y)))
    );
}

/// A page route's window map follows a scroll of its navigator, as its paint
/// does.
#[test]
fn a_page_routes_window_map_follows_its_navigators_scroll() {
    let source = APP
        .replace("SPLIT", "")
        .replace(
            "main navigationKey",
            "main overflow=\"auto\" testId=\"parent\" navigationKey",
        )
        .replace("list testId=\"rows\"", "list id=\"rows\" testId=\"rows\"")
        + "      box position=\"absolute\" top=1200 width=1 height=1\n";
    let mut p = owners(boot_source(500., &watching(&source, "rows")));
    let parent = id(&p, "parent");
    p.wheel(parent, 0., 100.).unwrap();
    assert_eq!(p.scroll_of(parent).1, 100.);
    seen_where_painted(&mut p, "rows");
}

/// A split detail's window map follows a scroll of a box its split's holder
/// lies in, as its paint does: the split in a tab's panel, the panels in a
/// scroller.
#[test]
fn a_split_routes_window_map_follows_a_scroll_above_its_holder() {
    let source = r#"routes nav
  tab home "/"
    item "/item"
  tab other "/other"
component App
  action tab(name: string)
    nav = select(nav, name)
  action follow(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%" display="flex" flex-direction="column"
      column flex=1 min-height=0 position="relative" overflow="auto" testId="scroller"
        box height=2000 width=1 flex-shrink=0
        for t in nav.tabs key=t.name
          column role="tabpanel" id=`panel-${t.name}` position="absolute" top=0 left=0 right=0 height=800
            for e in t.stack key=e.id
              column navigationKey=`${e.id}` position="absolute" inset=0 testId=`route-${e.name}`
                if e.name == "home"
                  list testId="rows"
                    link href="/item" height=48 testId="linked"
                      text "Item"
                if e.name == "item"
                  box height=300 width=1 flex-shrink=0
                  box id="body" height=40 width=100 testId="body-item"
                if e.name == "other"
                  text "Other"
      row role="tablist" height=60 flex-shrink=0
        for t in nav.tabs key=t.name
          button role="tab" aria-controls=`panel-${t.name}` aria-selected=(nav.tab == t.name) press=tab(t.name)
            text t.name
"#;
    let mut p = owners(boot_source(1200., &watching(source, "body")));
    tap(&mut p, "linked");
    assert!(!state(&mut p).is_null());
    let scroller = id(&p, "scroller");
    p.wheel(scroller, 0., 100.).unwrap();
    assert_eq!(p.scroll_of(scroller).1, 100.);
    seen_where_painted(&mut p, "body-item");
}

/// A split's holder claimed with a leading reach displaces its panes at a CSS
/// offset of zero: the runner's frames and the window map follow the paint.
#[test]
fn a_claimed_holder_moves_its_panes_frames_and_window_maps() {
    let source = APP
        .replace("SPLIT", "")
        .replace("main navigationKey", "main overflow=\"auto\" testId=\"parent\" navigationKey")
        .replace("  state value", "  state bounds = []\n  action probe\n    bounds = [frame(\"editor\").x, frame(\"editor\").y]\n  state value")
        .replace("input value=", "input id=\"editor\" value=")
        + "      box position=\"absolute\" top=1200 width=1 height=1\n";
    let mut p = owners(boot_source(1200., &source));
    tap(&mut p, "a");
    let parent = id(&p, "parent");
    let item = id(&p, "route-item");
    assert!(p.set_scroll_claim(parent, Some(([30., 0., 0., 0.], [0.; 4]))));
    p.publish_scroll();
    p.frame();
    let field = p.box_of(id(&p, "field-item")).unwrap().rect;
    let root = p.box_of(item).unwrap().rect;
    let map = p.host.kernel().window_map(item).unwrap();
    assert_eq!((map.0[4], map.0[5]), (root.0, root.1), "the window map");
    p.host.runner_mut().act("probe", vec![]).unwrap();
    assert_eq!(
        p.host.runner().slot("bounds"),
        Some(&exact_runner::Value::list(vec![
            exact_runner::Value::Number(f64::from(field.0)),
            exact_runner::Value::Number(f64::from(field.1))
        ])),
        "the runner's frame"
    );
}

/// A split's placeholder takes the band of the detail's pane: it keeps clear
/// of a cutout reaching into the pane before any detail opens.
#[test]
fn a_placeholder_clears_the_cutout_its_pane_meets() {
    let source = (APP.replace("SPLIT", "")).replace(
        "main navigationKey",
        r#"main viewport-fit="cover" navigationKey"#,
    );
    let mut p = owners(boot_source(1200., &source));
    cut(&mut p, 1200., 0., 200.);
    assert!(!state(&mut p).is_null());
    assert_eq!(split(&p).pane().2, 879., "the pane meets the cutout");
    let empty = p.box_of(id(&p, "empty")).unwrap().rect;
    assert!(empty.0 + empty.2 <= 1000.5, "{empty:?}");
}

/// A page route's window map follows the document's own scroll, as its paint
/// does.
#[test]
fn a_page_routes_window_map_follows_the_documents_scroll() {
    let source = (APP.replace("SPLIT", ""))
        .replace("list testId=\"rows\"", "list id=\"rows\" testId=\"rows\"")
        .replace(
            r#"navigate=follow width="100%" height="100%""#,
            r#"navigate=follow width="100%" height=1200"#,
        );
    let mut p = owners(boot_source(500., &watching(&source, "rows")));
    p.wheel_at(250., 700., 0., 100.);
    assert_eq!(p.page.1, 100., "the document scrolls");
    seen_where_painted(&mut p, "rows");
}

/// A list a split's candidate covers the chevron of, so its widest row fits
/// its column, is weighed with that cover: it splits.
#[test]
fn a_list_is_weighed_with_the_covers_its_split_gives() {
    let source = rooted(r#"width="max-content" height=800"#)
        .replace(
            r#"link href=path("item", "linked") height=48 testId="linked""#,
            r#"link href=path("item", "linked") height=48 display="flex" flex-direction="row" testId="linked""#,
        )
        // 280 points and the row's padding fit the 320-point column; its 16-point chevron would not
        .replace("                text \"Linked\"", "                box width=280 height=20 flex-shrink=0");
    // Too narrow to split at boot, so the resize weighs it first
    let mut p = owners(boot_source(500., &source));
    assert_eq!(p.resize(1200., 800.), None);
    assert!(!state(&mut p).is_null(), "its chevron covered, it fits");
    assert_eq!(cover(&p, id(&p, "chevron")), Some(HostCover::Whole));
}

/// A list refused for a column is weighed for it again only once something
/// a weighing reads has moved, and a kept split's list is read from its own
/// layout.
#[test]
fn a_list_is_weighed_once_for_each_column() {
    let source = APP
        .replace("\"SPLIT\"", "column")
        .replace("  state value = \"\"", "  state value = \"\"\n  state column = \"split\"")
        .replace(
            "  action back\n",
            "  action narrower\n    column = \"250\"\n  action default\n    column = \"split\"\n  action back\n",
        )
        .replace(
            "position=\"absolute\" inset=0 testId",
            "position=\"absolute\" inset=0 min-width=400 testId",
        )
        .replace("main navigationKey", "main overflow=\"auto\" testId=\"holder\" navigationKey")
        + "      box position=\"absolute\" top=2000 width=1 height=1\n";
    let mut p = owners(boot_source(1200., &source));
    let weighed = |p: &Presenter<()>| p.host.navigation.split.weighings;
    p.sync_split();
    let first = weighed(&p);
    assert!(state(&mut p).is_null() && first > 0, "refused for 320");
    p.sync_split();
    p.sync_split();
    assert_eq!(
        weighed(&p),
        first,
        "not again while nothing it read has moved"
    );
    // A scroll that moves only where the window shows it lays nothing out, and weighs nothing
    let holder = id(&p, "holder");
    p.wheel(holder, 0., 100.).unwrap();
    assert_eq!(p.scroll_of(holder).1, 100.);
    assert_eq!(weighed(&p), first, "nor for a scroll");
    act(&mut p, "narrower", vec![]);
    let narrower = weighed(&p);
    assert!(narrower > first, "weighed for 250");
    p.sync_split();
    assert_eq!(weighed(&p), narrower, "and once");
    // Kept, it is read from its own layout
    let mut p = owners(boot(1200., ""));
    assert!(!state(&mut p).is_null());
    let kept = weighed(&p);
    for _ in 0..3 {
        act(&mut p, "change", vec![exact_runner::Value::str("x")]);
    }
    assert_eq!(weighed(&p), kept, "a kept split is not weighed again");
}

/// A split's placeholder below its navigator's top margin, in a page that
/// covers the window, takes none of a top cutout it lies below.
#[test]
fn a_placeholder_below_its_navigators_margin_takes_no_top_cutout() {
    let source = (APP.replace("SPLIT", ""))
        .replace(
            "main navigationKey",
            r#"main viewport-fit="cover" margin-top=80 navigationKey"#,
        )
        .replace(
            r#"width="100%" height="100%""#,
            r#"width="100%" height=720"#,
        )
        .replace(
            "column navigationKey=",
            r#"column navigationBar="none" navigationKey="#,
        );
    let mut p = owners(boot_source(1200., &source));
    p.serve_windows(Box::new(SplitSurface));
    assert_eq!(p.serve_bars(Box::new(SplitSurface)), None);
    let window = Window {
        size: (1200., 800.),
        cutout: [52., 0., 0., 0.],
        ..Default::default()
    };
    assert_eq!(p.set_window(window), None);
    p.frame();
    assert!(!state(&mut p).is_null());
    assert_eq!(split(&p).pane().1, 80., "the pane lies below the cutout");
    let empty = p.box_of(id(&p, "empty")).unwrap().rect;
    assert_eq!(empty.1, 80., "{empty:?}");
    // Nor do its routes, which have no bars: the list, and a detail pushed
    let top = |p: &Presenter<()>, route: &str| p.host.kernel().node(id(p, route)).unwrap().frame.y;
    assert_eq!(top(&p, "route-home"), 0.);
    tap(&mut p, "a");
    assert_eq!(top(&p, "route-item"), 0.);
}

/// A list refused when it held no block keeps none: it was weighed in a copy
/// of the layout, so its navigator's layout is as it was.
#[test]
fn a_list_refused_from_no_block_keeps_none() {
    let mut p = in_another_navigator("width=600 height=400", &|s| s);
    let home = id(&p, "route-home");
    assert!(state(&mut p).is_null(), "refused");
    assert_eq!(block(&p, home), None);
    assert!(p.host.agent(r#"{"op":"logs"}"#).contains("cannot narrow"));
}

/// A split whose covered chevron a commit removes is weighed again without
/// it, the cover gone with the box.
#[test]
fn a_split_follows_a_covered_chevron_a_commit_removes() {
    let source = (APP.replace("SPLIT", ""))
        .replace(
            "                image \"symbol:forward-chevron\" width=16 height=16 testId=\"chevron\"",
            "                if chevron\n                  image \"symbol:forward-chevron\" width=16 height=16 testId=\"chevron\"",
        )
        .replace(
            "  state value",
            "  state chevron = true\n  action drop\n    chevron = false\n  state value",
        );
    let mut p = owners(boot_source(1200., &source));
    assert!(!split(&p).chevrons.is_empty());
    act(&mut p, "drop", vec![]);
    assert!(!state(&mut p).is_null());
    assert!(split(&p).chevrons.is_empty(), "the split without it");
}

/// A list refused while its row ended in a plain symbol is weighed again
/// once the symbol becomes a chevron its split covers, and fits.
#[test]
fn a_refusal_goes_once_its_list_could_fit() {
    let source = rooted(r#"width="max-content" height=800"#)
        .replace(
            r#"link href=path("item", "linked") height=48 testId="linked""#,
            r#"link href=path("item", "linked") height=48 display="flex" flex-direction="row" testId="linked""#,
        )
        .replace("                text \"Linked\"", "                box width=280 height=20 flex-shrink=0")
        .replace(r#"image "symbol:forward-chevron""#, r#"image (chevron ? "symbol:forward-chevron" : "symbol:star")"#)
        .replace(
            "  state value",
            "  state chevron = false\n  action shape\n    chevron = true\n  state value",
        );
    let mut p = owners(boot_source(500., &source));
    assert_eq!(p.resize(1200., 800.), None);
    assert!(
        state(&mut p).is_null(),
        "a plain symbol takes room: refused"
    );
    act(&mut p, "shape", vec![]);
    assert!(!state(&mut p).is_null(), "a chevron takes none: it fits");
}

/// A list refused while a row's box was too wide, said with the edge past its
/// column, is weighed again once the box narrows, though its root, its column,
/// its update and its covers stay as they were, and fits.
#[test]
fn a_refusal_goes_once_a_descendant_narrows() {
    let source = rooted(r#"width="max-content" height=800"#)
        .replace(
            r#"link href=path("item", "linked") height=48 testId="linked""#,
            r#"link href=path("item", "linked") height=48 display="flex" flex-direction="row" testId="linked""#,
        )
        .replace(
            "                text \"Linked\"",
            "                box width=(wide ? 400 : 280) height=20 flex-shrink=0",
        )
        .replace(
            "  state value",
            "  state wide = true\n  action narrow\n    wide = false\n  state value",
        );
    let mut p = owners(boot_source(500., &source));
    assert_eq!(p.resize(1200., 800.), None);
    assert!(state(&mut p).is_null(), "a 400 px box: refused");
    let logs = p.host.agent(r#"{"op":"logs"}"#);
    let said = "its margin box spans 0 to 432 px of the column's 0 to 320 px: its end lies past the column";
    assert!(logs.contains(said), "{logs}");
    act(&mut p, "narrow", vec![]);
    assert!(!state(&mut p).is_null(), "a 280 px box: it fits");
}

/// A refusal names each edge of the list's margin box that lies outside its
/// column.
#[test]
fn a_refusal_names_the_edges_outside_the_column() {
    let said = |start, end| outside_column(start, end, 320.);
    assert_eq!(said(0., 320.), None);
    assert!(said(-20., 280.).is_some_and(|s| s.ends_with("its start lies before the column")));
    assert!(
        said(-20., 340.).is_some_and(|s| s.ends_with("both of its edges lie outside the column"))
    );
}

/// Under `viewport-fit="auto"` with shell bars (LLP 1123 D1), the navigation
/// document covers the whole window, so a split's detail placeholder clears
/// only the cutouts reaching its pane edges (top here, not the list column's
/// left cutout).
#[test]
fn a_fitted_pages_split_takes_no_band_from_its_cutouts() {
    let mut p = owners(boot(1200., ""));
    p.serve_windows(Box::new(SplitSurface));
    assert_eq!(p.serve_bars(Box::new(SplitSurface)), None);
    let window = Window {
        size: (1200., 800.),
        cutout: [52., 0., 0., 52.],
        ..Default::default()
    };
    assert_eq!(p.set_window(window), None);
    p.frame();
    assert!(!state(&mut p).is_null());
    let pane = split(&p).pane();
    let empty = p.box_of(id(&p, "empty")).unwrap().rect;
    assert_eq!(
        empty,
        (pane.0, 52., pane.2, pane.3 - 52.),
        "{empty:?} {pane:?}"
    );
}

/// A list that fits its column only by the band of a cutout its column meets
/// is weighed again when its holder's scroll moves the column out of the
/// cutout, and refused, standing in its page block again at once; scrolled
/// back, it splits again.
#[test]
fn a_scroll_that_moves_a_list_out_of_its_cutout_weighs_it_again() {
    let source = rooted(r#"width="100%" height=800 padding=16 box-sizing="content-box""#).replace(
        "main viewport-fit=",
        r#"main overflow-x="auto" -exact-safe-area-ignore="container" testId="holder" viewport-fit="#,
    ) + "      box position=\"absolute\" left=2000 width=1 height=1\n";
    let mut p = owners(boot_source(500., &source));
    cut(&mut p, 1200., 0., 930.);
    assert!(
        !state(&mut p).is_null(),
        "the column's 50-point band lets it fit"
    );
    let holder = id(&p, "holder");
    p.wheel(holder, 100., 0.).unwrap();
    assert_eq!(p.scroll_of(holder).0, 100.);
    assert!(state(&mut p).is_null(), "out of the cutout it does not");
    let home = id(&p, "route-home");
    assert_eq!(
        block(&p, home).map(|(w, _)| w),
        Some(BlockAxis::Is(1200.)),
        "its page block"
    );
    p.wheel(holder, -100., 0.).unwrap();
    assert_eq!(p.scroll_of(holder).0, 0.);
    assert!(
        !state(&mut p).is_null(),
        "back over the cutout it fits again"
    );
}

/// A list column scrolled past the window's edge into a left cutout clears
/// the strip from its inner edge: its content stays clear of the cutout.
#[test]
fn a_list_scrolled_into_a_cutout_clears_it_from_its_inner_edge() {
    let source = rooted(r#"width="100%" height=800"#).replace(
        "main viewport-fit=",
        r#"main overflow-x="auto" -exact-safe-area-ignore="container" testId="holder" viewport-fit="#,
    ) + "      box position=\"absolute\" left=2000 width=1 height=1\n";
    let mut p = owners(boot_source(500., &source));
    cut(&mut p, 1200., 52., 0.);
    assert!(!state(&mut p).is_null());
    assert_eq!(p.box_of(id(&p, "rows")).unwrap().rect.0, 52.);
    let holder = id(&p, "holder");
    p.wheel(holder, 20., 0.).unwrap();
    assert_eq!(p.scroll_of(holder).0, 20.);
    p.frame();
    assert_eq!(
        p.box_of(id(&p, "rows")).unwrap().rect.0,
        52.,
        "still clear of the cutout"
    );
}

/// A split in a navigator the owners' pass does not visit, refused when its
/// holder's scroll moves its list out of the cutout whose band let it fit, is
/// offered again when scrolled back.
#[test]
fn another_navigators_split_is_offered_again_when_scrolled_back() {
    let wide = |s: String| {
        s.replace(
            "    box width=\"100%\" height=\"100%\"\n",
            "    box viewport-fit=\"cover\" width=\"100%\" height=\"100%\"\n",
        )
        .replace(
            "testId=\"navigator\"",
            "testId=\"navigator\" overflow-x=\"auto\"",
        ) + "        box position=\"absolute\" left=2000 width=1 height=1\n"
    };
    let mut p = in_another_navigator(
        r#"width="100%" height=400 padding=16 box-sizing="content-box""#,
        &wide,
    );
    cut(&mut p, 1200., 0., 930.);
    assert_eq!(p.after_commit(), None);
    assert!(!state(&mut p).is_null(), "its column's band lets it fit");
    let navigator = id(&p, "navigator");
    p.wheel(navigator, 100., 0.).unwrap();
    assert!(state(&mut p).is_null(), "out of the cutout it does not");
    p.wheel(navigator, -100., 0.).unwrap();
    assert_eq!(p.scroll_of(navigator).0, 0.);
    assert!(!state(&mut p).is_null(), "back over it, it fits again");
}

/// A kept split whose holder's scroll moves its list's band settles what its
/// boxes reach with it: the host's reach is the kernel's.
#[test]
fn a_scroll_that_moves_a_kept_lists_band_settles_its_reach() {
    let source = rooted(r#"width="100%" height=800"#)
        .replace("main viewport-fit=", r#"main overflow-x="auto" testId="holder" viewport-fit="#)
        .replace(
            "            list testId=\"rows\"",
            "            box testId=\"reacher\" height=10 -exact-safe-area-reach=\"left\"\n            list testId=\"rows\"",
        )
        + "      box position=\"absolute\" left=2000 width=1 height=1\n";
    let mut p = owners(boot_source(500., &source));
    cut(&mut p, 1200., 52., 0.);
    assert!(!state(&mut p).is_null());
    let reacher = p.host.kernel().node(id(&p, "reacher")).unwrap().key;
    let reach = |p: &Presenter<()>| {
        (
            p.host.kernel().box_reach(reacher),
            p.host.safe_area.reach(reacher),
        )
    };
    let (before, host) = reach(&p);
    assert_eq!(before.unwrap_or_default(), host);
    p.wheel(id(&p, "holder"), 20., 0.).unwrap();
    assert!(!state(&mut p).is_null());
    let (after, host) = reach(&p);
    assert_ne!(after, before, "the scroll moved the kernel's reach");
    assert_eq!(after.unwrap_or_default(), host);
}

/// A list column scrolled wholly past the window's left edge takes none of
/// the cutouts there or at its top, and their strips again once scrolled back.
#[test]
fn a_list_scrolled_off_the_window_takes_no_band() {
    let source = rooted(r#"width="100%" height=800"#).replace(
        "main viewport-fit=",
        r#"main overflow-x="auto" -exact-safe-area-ignore="container" testId="holder" viewport-fit="#,
    ) + "      box position=\"absolute\" left=2000 width=1 height=1\n";
    let mut p = owners(boot_source(500., &source));
    p.serve_windows(Box::new(SplitSurface));
    assert_eq!(p.serve_bars(Box::new(SplitSurface)), None);
    let window = Window {
        size: (1200., 800.),
        cutout: [30., 0., 0., 52.],
        ..Default::default()
    };
    assert_eq!(p.set_window(window), None);
    p.frame();
    let (home, holder) = (id(&p, "route-home"), id(&p, "holder"));
    let left = |p: &Presenter<()>| {
        let updates = p.owner_updates();
        let update = updates
            .iter()
            .find(|(v, _)| *v == home)
            .map(|(_, u)| u.clone());
        update.and_then(|u| u.band).map(|b| (b[0], b[3]))
    };
    p.wheel(holder, 400., 0.).unwrap();
    assert_eq!(
        left(&p),
        Some((0., 0.)),
        "wholly off the window, on either edge"
    );
    p.wheel(holder, -380., 0.).unwrap();
    assert_eq!(p.scroll_of(holder).0, 20.);
    assert_eq!(
        left(&p),
        Some((30., 72.)),
        "20 past the edge, the cutout's strip from its inner edge"
    );
}

/// A split that stands lays out with its owners' new updates when its placeholder's receipt commits: the list's
/// keyboard facts tell a keyboard that rose meanwhile, with nothing left for a later layout.
#[test]
fn a_kept_splits_placeholder_receipt_lays_out_with_its_new_updates() {
    let mut p = owners(boot(1200., ""));
    cut(&mut p, 1200., 0., 0.);
    assert!(!state(&mut p).is_null());
    let (rows, empty) = (id(&p, "rows"), id(&p, "empty"));
    let docked = |p: &Presenter<()>| p.host.kernel().keyboard_facts(rows).map(|k| k.docked);
    assert_ne!(docked(&p), Some(true));
    // A placeholder its split no longer shapes, so that the split's next pass commits a receipt for it
    let mut patch = exact_kernel::StyleProps::default().with_rows(|rows| {
        rows.width = exact_kernel::Dimension::Points(10.);
    });
    patch.mask.set(exact_kernel::StyleId::Width);
    p.host.apply_test_ops(&[exact_kernel::Op::SetStyle {
        id: empty,
        patch: Box::new(patch),
    }]);
    p.host.layout().unwrap();
    let before = split(&p).pane();
    p.set_keyboard_progress(Some(100.));
    p.sync_split();
    assert_eq!(split(&p).pane(), before, "the same split");
    assert_eq!(
        docked(&p),
        Some(true),
        "laid out with the list's new update"
    );
    assert!(!p.host.kernel().facts_await_layout());
}

/// A claim that moves where the window shows a split's holder at a fixed offset settles the owners again once every
/// claim is set: a content inset of 20 on the holder moves its content, the list's column with it, 20 to the right,
/// and the list's window map and band follow.
#[test]
fn a_claim_that_moves_a_splits_holder_settles_its_owners_again() {
    let source = rooted(r#"width="100%" height=800"#).replace(
        "main viewport-fit=",
        r#"main overflow-x="auto" -exact-safe-area-ignore="container" testId="holder" viewport-fit="#,
    ) + "      box position=\"absolute\" left=2000 width=1 height=1\n";
    let mut p = owners(boot_source(500., &source));
    p.serve_windows(Box::new(SplitSurface));
    assert_eq!(p.serve_bars(Box::new(SplitSurface)), None);
    let window = Window {
        size: (1200., 800.),
        cutout: [0., 0., 0., 52.],
        ..Default::default()
    };
    assert_eq!(p.set_window(window), None);
    p.frame();
    let (home, holder) = (id(&p, "route-home"), id(&p, "holder"));
    let map_x = |p: &Presenter<()>| p.host.kernel().window_map(home).map(|m| m.0[4]);
    let (shown, mapped) = (p.shown_scroll(holder), map_x(&p));
    let mut patch = exact_kernel::StyleProps::default().with_rows(|rows| {
        rows.rare.scroll_content_inset_left = exact_kernel::Dimension::Points(20.);
    });
    patch
        .mask
        .set(exact_kernel::StyleId::ScrollContentInsetLeft);
    p.host.apply_test_ops(&[exact_kernel::Op::SetStyle {
        id: holder,
        patch: Box::new(patch),
    }]);
    p.host.layout().unwrap();
    p.sync_owners();
    assert_eq!(p.scroll_of(holder), (0., 0.), "the CSS offset stays");
    assert_eq!(p.shown_scroll(holder), (shown.0 - 20., shown.1));
    assert_eq!(map_x(&p), mapped.map(|x| x + 20.), "the list's window map");
    // Its column 20 in, the list clears the cutout's remaining 32 points and is painted where it was
    assert_eq!(p.box_of(id(&p, "rows")).unwrap().rect.0, 52.);
}

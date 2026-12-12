//! LLP 1075.003 §9.11 & LLP 1123 D7: a route whose `navigationDetent` names `fit-content`
//! carries a natural height for the detent alongside its scroll extent.
//! Under Stage 5, fitted sheets measure on demand via `Kernel::fit_content_height` /
//! `Host::step_owner_fit` (not via per-layout `content` ops), and the natural height
//! follows the rows, not the box the sheet gives the route.

use crate::host::{count, view, NoData};
use exact_apple::Host;
use exact_kernel::{BlockAxis, FitCandidate, HostBlock, HostCover, MonospaceMeasurer, OwnerUpdate};
use exact_runner::Event;

/// The route's on-demand natural height (`Kernel::fit_content_height`).
fn fit_height(host: &mut Host<NoData>, id: u32) -> f32 {
    let k = host.runner_mut().kernel_mut();
    let key = k.node(id).unwrap().key;
    k.fit_content_height(key).unwrap()
}

/// Fitted-sheet natural detent height under an owner safe-area `band`, leaving out UIKit's
/// bottom safe area (`below`) as `Host::step_owner_fit` (LLP 1123 D7) does.
fn fit_with_band(host: &mut Host<NoData>, id: u32, width: f32, band: [f32; 4]) -> f32 {
    let candidate = FitCandidate {
        block: HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Is(width),
            height: BlockAxis::Is(844.0),
        },
        update: OwnerUpdate {
            band: Some(band),
            ..Default::default()
        },
        covers: vec![],
        below: band[2],
    };
    host.step_owner_fit(id, 844.0, 844.0, false, true, candidate)
        .unwrap()
        .natural
}

#[test]
fn a_scrolling_fit_content_route_measures_shrinkable_rows_alone() {
    let plan = contract::compile(
        r#"component Menu
  state rows = [0, 1]
  action more
    rows = rows.concat([rows.length])
  view
    column width="100%" height="100%" position="relative"
      column testId="sheet" navigationDetent="fit-content large" overflow-y="auto" position="absolute" inset=0 display="flex" flex-direction="column" padding=16
        button testId="more" press=more height=44
          text "More"
        for i in rows key=i
          row height=44
"#,
    )
    .unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        100.0,
    )
    .unwrap();
    let sheet = view(&host, "sheet");
    let check = |host: &mut Host<NoData>, batch: &str, natural: f32| {
        let json: serde_json::Value = serde_json::from_str(batch).unwrap();
        if let Some(content) = json["ops"]
            .as_array()
            .unwrap()
            .iter()
            .rfind(|op| op["op"] == "content" && op["id"] == sheet)
        {
            assert!(content.get("fitHeight").is_none(), "{batch}");
            assert!(
                content["h"].as_f64().unwrap() < f64::from(natural),
                "{batch}"
            );
        }
        assert_eq!(fit_height(host, sheet), natural, "{batch}");
    };
    check(&mut host, &first, 164.0);
    let b = host.resize(390.0, 80.0);
    check(&mut host, &b, 164.0);
    let grown = host.dispatch_at(view(&host, "more"), Event::Press, 0.0);
    check(&mut host, &grown, 208.0);
    assert_eq!(
        fit_with_band(&mut host, sheet, 390.0, [0.0, 0.0, 34.0, 0.0]),
        208.0
    );
    let b = host.resize(390.0, 120.0);
    check(&mut host, &b, 208.0);
}

/// The `content` ops for `id`, in order.
fn heights(batch: &str, id: u32) -> Vec<f32> {
    let marker = format!("\"op\":\"content\",\"id\":{id},");
    batch
        .match_indices(marker.as_str())
        .map(|(at, _)| {
            let rest = &batch[at..];
            let h = &rest[rest.find("\"h\":").unwrap() + 4..];
            h.split([',', '}']).next().unwrap().parse().unwrap()
        })
        .collect()
}

#[test]
fn a_fit_content_route_reports_its_rows_and_not_its_box() {
    let src = r##"component Menu
  state rows = [0, 1]
  action more
    rows = rows.concat([rows.length])
  view
    column position="relative" width="100%" height="100%"
      column testId="plain" position="absolute" top=0 right=0 bottom=0 left=0
        text "Behind"
      column testId="sheet" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0 display="flex" flex-direction="column" padding=16
        button press=more testId="more" height=44
          text "More"
        for i in rows key=i
          row height=44
            text `Row ${i}`
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let sheet = view(&host, "sheet");
    // Only the root publishes a `content` op; non-scrolling fitted routes measure on demand.
    assert!(heights(&first, sheet).is_empty(), "{first}");
    assert!(heights(&first, view(&host, "plain")).is_empty());
    assert_eq!(count(&first, "content"), 1, "{first}");
    // The handle's row and two more, inside 16 points of padding; the box
    // is the whole viewport.
    assert_eq!(fit_height(&mut host, sheet), 16.0 + 3.0 * 44.0 + 16.0);
    let more = view(&host, "more");
    let _grown = host.dispatch_at(more, Event::Press, 0.0);
    assert_eq!(fit_height(&mut host, sheet), 16.0 + 4.0 * 44.0 + 16.0);
    // The sheet's own height is the viewport the route lays out in: a
    // shorter one leaves the extent alone, so the detent cannot feed back.
    let _shorter = host.resize(390.0, 300.0);
    assert_eq!(fit_height(&mut host, sheet), 16.0 + 4.0 * 44.0 + 16.0);
    // Under a tab bar the route's container covers the sheet's safe area at
    // the bottom, which UIKit adds below the detent itself: not counted. A
    // bar over the top is, as the rows move down under it.
    assert_eq!(
        fit_with_band(&mut host, sheet, 390.0, [0.0, 0.0, 34.0, 0.0]),
        16.0 + 4.0 * 44.0 + 16.0
    );
    assert_eq!(
        fit_with_band(&mut host, sheet, 390.0, [56.0, 0.0, 34.0, 0.0]),
        56.0 + 16.0 + 4.0 * 44.0 + 16.0
    );
}

#[test]
fn an_empty_route_measures_its_padding_and_a_scrolling_one_its_scroll_extent() {
    let src = r##"component Menu
  view
    column position="relative" width="100%" height="100%"
      column testId="empty" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0 padding-top=12 padding-bottom=20
      column testId="clips" navigationDetent="fit-content" overflow="hidden" position="absolute" top=0 right=0 bottom=0 left=0 padding=16
        row height=44
          text "Row"
      column testId="scrolls" navigationDetent="fit-content large" overflow-y="auto" position="absolute" top=0 right=0 bottom=0 left=0 padding=16
        row height=500 flex-shrink=0
          text "Long"
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        300.0,
    )
    .unwrap();
    // Laid out empty is measured, not unmeasured: the sheet does not open
    // at its maximum for a menu with no rows.
    let empty = view(&host, "empty");
    assert_eq!(fit_height(&mut host, empty), 32.0);
    // A route that scrolls itself keeps the extent its scroller needs.
    let scrolls = view(&host, "scrolls");
    assert_eq!(heights(&first, scrolls), [16.0 + 500.0 + 16.0]);
    assert_eq!(fit_height(&mut host, scrolls), 16.0 + 500.0 + 16.0);
    let covered = host.set_covers(&[(scrolls, Some(HostCover::Edges([0.0, 0.0, 34.0, 0.0])))]);
    // Its scroller needs the bottom cover in that extent. The independent
    // detent height leaves UIKit's bottom band out, since UIKit adds the band itself.
    assert_eq!(heights(&covered, scrolls), [16.0 + 500.0 + 16.0 + 34.0]);
    assert_eq!(
        fit_with_band(&mut host, scrolls, 390.0, [0.0, 0.0, 34.0, 0.0]),
        16.0 + 500.0 + 16.0
    );
    // One that only clips is measured as one that does not: no bottom band.
    let clips = view(&host, "clips");
    assert_eq!(fit_height(&mut host, clips), 16.0 + 44.0 + 16.0);
    assert_eq!(
        fit_with_band(&mut host, clips, 390.0, [0.0, 0.0, 34.0, 0.0]),
        16.0 + 44.0 + 16.0
    );
}

/// Astra's regression: rows that may shrink (CSS's default `flex-shrink:
/// 1`) in a sheet already at the content's height. The fourth row is
/// measured as asked for, not squeezed into the sheet's box; so are a
/// child that grows and one at a percentage of the route's height.
#[test]
fn rows_that_may_shrink_still_grow_the_extent() {
    let src = r##"component Menu
  state rows = [0, 1]
  action more
    rows = rows.concat([rows.length])
  view
    column position="relative" width="100%" height="100%"
      column testId="sheet" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0 display="flex" flex-direction="column" padding=16
        button press=more testId="more" height=44
          text "More"
        for i in rows key=i
          row height=44
            text `Row ${i}`
      column testId="grows" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0 display="flex" flex-direction="column"
        row height=44
          text "Row"
        box flex-grow=1
        box height="50%"
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let sheet = view(&host, "sheet");
    assert_eq!(fit_height(&mut host, sheet), 16.0 + 3.0 * 44.0 + 16.0);
    // Neither the spare height nor half of it is the content's.
    let grows = view(&host, "grows");
    assert_eq!(fit_height(&mut host, grows), 44.0);
    // The sheet at the content's height, as UIKit sets it.
    let _fitted = host.resize(390.0, 164.0);
    assert_eq!(fit_height(&mut host, sheet), 164.0);
    assert_eq!(fit_height(&mut host, grows), 44.0);
    let more = view(&host, "more");
    let _grown = host.dispatch_at(more, Event::Press, 0.0);
    assert_eq!(fit_height(&mut host, sheet), 16.0 + 4.0 * 44.0 + 16.0);
}

/// A percentage padding is of the containing block's width (CSS Box Model
/// §3), not the route's: a 200-point route in a 400-point block pads 10% as
/// 40 points, whether it clips, scrolls or neither.
#[test]
fn percentage_padding_is_of_the_containing_block() {
    let src = r##"component Menu
  view
    column position="relative" width=400 height="100%"
      column testId="visible" navigationDetent="fit-content" position="absolute" top=0 left=0 bottom=0 width=200 display="flex" flex-direction="column" padding-bottom="10%"
        row height=44 flex-shrink=0
          text "Row"
      column testId="hidden" navigationDetent="fit-content" overflow="hidden" position="absolute" top=0 left=0 bottom=0 width=200 display="flex" flex-direction="column" padding-bottom="10%"
        row height=44 flex-shrink=0
          text "Row"
      column testId="flex-scrolls" navigationDetent="fit-content large" overflow-y="auto" position="absolute" top=0 left=0 bottom=0 width=200 display="flex" flex-direction="column" padding-bottom="10%"
        row height=44 flex-shrink=0
          text "Row"
      column testId="block-scrolls" navigationDetent="fit-content large" overflow-y="auto" position="absolute" top=0 left=0 bottom=0 width=200 display="block" padding-bottom="10%"
        row height=44
          text "Row"
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    for id in ["visible", "hidden", "flex-scrolls", "block-scrolls"] {
        let vid = view(&host, id);
        assert_eq!(fit_height(&mut host, vid), 44.0 + 40.0, "{id}");
    }
}

/// Grok's r4: a block route's percentage padding changes with its
/// containing block while its own box, its children and its extent stay
/// where they are, so nothing under it is laid out anew: it refits on its
/// resolved padding.
#[test]
fn a_block_routes_padding_change_alone_refits() {
    let src = r##"component Menu
  state wide = false
  action widen
    wide = true
  view
    column width="100%" height="100%"
      button press=widen testId="widen" height=44
        text "Widen"
      column position="relative" width=(wide ? 800 : 400) flex=1
        column testId="sheet" navigationDetent="fit-content" display="block" position="absolute" top=0 left=0 bottom=0 width=200 padding-bottom="10%"
          row height=44
            text "Row"
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let sheet = view(&host, "sheet");
    assert_eq!(fit_height(&mut host, sheet), 44.0 + 40.0);
    let widen = view(&host, "widen");
    let _wide = host.dispatch_at(widen, Event::Press, 0.0);
    assert_eq!(fit_height(&mut host, sheet), 44.0 + 80.0);
}

/// A scroller inside the route: one sized by its rows in the trial (`flex:
/// 1` has no space to grow into there) grows the extent as rows arrive;
/// one of a fixed height holds them, and the route is not measured again.
#[test]
fn a_nested_scroller_grows_the_extent_unless_its_height_is_fixed() {
    let src = r##"component Menu
  state rows = [0]
  action more
    rows = rows.concat([rows.length])
  view
    column position="relative" width="100%" height="100%"
      button press=more testId="more" height=44
        text "More"
      column testId="flexed" navigationDetent="fit-content" position="absolute" top=44 right=0 bottom=0 left=0
        scroll flex=1 min-height=0
          for i in rows key=i
            row height=44 flex-shrink=0
              text `Row ${i}`
      column testId="fixed" navigationDetent="fit-content" position="absolute" top=44 right=0 bottom=0 left=0
        scroll height=100
          for i in rows key=i
            row height=44 flex-shrink=0
              text `Row ${i}`
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let (flexed, fixed) = (view(&host, "flexed"), view(&host, "fixed"));
    assert_eq!(fit_height(&mut host, flexed), 44.0);
    assert_eq!(fit_height(&mut host, fixed), 100.0);
    let more = view(&host, "more");
    let _grown = host.dispatch_at(more, Event::Press, 0.0);
    assert_eq!(fit_height(&mut host, flexed), 88.0);
    assert_eq!(fit_height(&mut host, fixed), 100.0);
}

/// The routes of `src`, booted at 390 × 844 with that screen set as a
/// fit-content sheet's host sets it (LLP 1075.003 §9.11): each route's
/// first extent is `routes`' height; none moves as the sheet
/// resizes (844, 44, 200, 844, 44, 200); and the sheet laid out at a
/// route's extent lays that route's content out at exactly that height —
/// the measure and the layout agree.
fn settles_and_agrees(src: &str, routes: &[(&str, f32)]) {
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let mut extent = Vec::new();
    for &(id, h) in routes {
        let vid = view(&host, id);
        let sent = fit_height(&mut host, vid);
        assert!((sent - h).abs() < 0.01, "{id}: {sent}, not {h}");
        extent.push(sent);
    }
    // The screen, as `ExactViewIOS.fit` sends it before the sheet's
    // resize: the boot's viewport, so nothing moves.
    let _screened = host.set_screen(Some((390.0, 844.0)));
    for (&(id, _), &expected) in routes.iter().zip(&extent) {
        let vid = view(&host, id);
        let got = fit_height(&mut host, vid);
        assert!((got - expected).abs() < 0.01, "{id}: {got} != {expected}");
    }
    for h in [44.0, 200.0, 844.0, 44.0, 200.0] {
        let _resized = host.resize(390.0, h);
        for (&(id, _), &expected) in routes.iter().zip(&extent) {
            let vid = view(&host, id);
            let got = fit_height(&mut host, vid);
            assert!(
                (got - expected).abs() < 0.01,
                "{id} at {h}: {got} != {expected}"
            );
        }
    }
    // Each child's height in a sheet as tall as the screen, where none
    // is squeezed.
    let sizes = |host: &Host<NoData>, id: &str| {
        let k = host.runner().kernel();
        let route = k.node(view(host, id)).unwrap();
        let (_, _, _, pad) = k.resolved_padding(route.key).unwrap();
        let children: Vec<_> = route
            .children()
            .into_iter()
            .filter_map(|c| k.node(c))
            .map(|c| (c.frame.height, c.frame.y + c.frame.height - route.frame.y))
            .collect();
        (route.frame.height, pad, children)
    };
    host.resize(390.0, 844.0);
    let tall: Vec<_> = routes.iter().map(|&(id, _)| sizes(&host, id).2).collect();
    for ((&(id, _), &h), tall) in routes.iter().zip(&extent).zip(tall) {
        host.resize(390.0, h);
        let (laid, pad, children) = sizes(&host, id);
        assert!(
            (laid - h).abs() < 0.01,
            "{id}: laid out {laid}, measured {h}"
        );
        let heights: Vec<_> = children.iter().map(|c| c.0).collect();
        assert_eq!(
            heights,
            tall.iter().map(|c| c.0).collect::<Vec<_>>(),
            "{id}: squeezed"
        );
        let bottom = children.iter().map(|c| c.1).fold(0.0_f32, f32::max);
        assert!(
            bottom + pad <= h + 0.01,
            "{id}: content {} past {h}",
            bottom + pad
        );
    }
}

/// `r` as a route that fills the sheet, with `rest` on it.
fn route(id: &str, rest: &str) -> String {
    format!(
        r#"column testId="{id}" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0 {rest}"#
    )
}

/// LLP 1075.003 §9.11, the lead's option (b) after the r4–r6 reviews: in a
/// fit-content sheet `vh` and its kin are the screen's, so a comparison,
/// a cap, a floor, a `vmax` and a floor of a route all settle, each at
/// what it is against the 844-point screen, and the layout agrees.
#[test]
fn viewport_lengths_are_the_screens_and_settle() {
    let src = format!(
        r##"component Menu
  view
    column position="relative" width="100%" height="100%"
      {}
        row height=44
          text "Row"
      {}
        row height=44
          text "Row"
      {}
        box height="min(80vh, 300px)"
      {}
        box height="clamp(10vh, 200px, 40vh)"
      {}
        column height="100vmax"
          row height=44
            text "Row"
      {}
        row height=44
          text "Row"
        box height="50vh"
      {}
        row height=44
          text "One"
        row height=44 margin-top="max(-40px, -10vh)"
          text "Two"
"##,
        route("max", r#"min-height="max(200px, 80vh)""#),
        route("cap", r#"max-height="min(80vh, 300px)""#),
        route("min", ""),
        route("clamp", ""),
        route("vmax", ""),
        route("floor", r#"min-height="100vh""#),
        route("margins", ""),
    );
    settles_and_agrees(
        &src,
        &[
            ("max", 0.8 * 844.0),
            ("cap", 44.0),
            ("min", 300.0),
            ("clamp", 200.0),
            ("vmax", 844.0),
            ("floor", 844.0),
            ("margins", 48.0),
        ],
    );
}

/// The same for padding, a flex basis, a native field's floor and widths
/// in a height unit (through an aspect ratio, and the route's own width),
/// the cases of Astra's and Grok's r6.
#[test]
fn padding_bases_fields_and_widths_in_viewport_lengths_settle() {
    let src = format!(
        r##"component Menu
  view
    column position="relative" width="100%" height="100%"
      {}
        row height=44
          text "Row"
        box flex-basis="10vh" flex-shrink=0
      {}
        input min-height="100vh" flex-shrink=0
      {}
        box width=300 max-width="max(100px, calc(-100vh + 400px))" aspect-ratio=1
      {}
        box width="100%" max-width="50vh" aspect-ratio=1
      {}
        text "Twenty-six letters wrap at each width the route is given, so its height follows that width exactly."
"##,
        route("padding", r#"padding-bottom="50vh""#),
        route("field", ""),
        route("floor", r#"display="block""#),
        route("ratio", ""),
        route("own", r#"max-width="50vh" padding-left="10vh""#),
    );
    // `own`'s text is four lines in the 305.6 points its padding leaves; in
    // the route's 390 it would be three. It says no size, so their pitch is
    // the platform's: UIKit's body leading in iOS's column, 21 points at the
    // 16-point root (LLP 1115.000 D12.2), and the measurer's `normal` line,
    // 1.2 em, in the Mac's, which the host says only for a macOS target.
    let line = if cfg!(target_os = "macos") {
        19.2
    } else {
        21.0
    };
    settles_and_agrees(
        &src,
        &[
            ("padding", 44.0 + 84.4 + 422.0),
            ("field", 844.0),
            ("floor", 100.0),
            ("ratio", 390.0),
            ("own", 4.0 * line),
        ],
    );
}

/// The lead's rule after the option (b) reviews: the viewport height units
/// are the window's for the whole session, every sheet and any detent. In
/// an 800-point window with a 400-point sheet up, a medium route's `50vh`
/// and a fit-content route's are both 400, in either order, and a
/// fit-content route that appears then measures 400 from its first extent.
#[test]
fn the_window_is_every_sheets() {
    for fit_first in [true, false] {
        let fit = r#"      column testId="fit" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0
        box testId="fit-half" height="50vh" flex-shrink=0
"#;
        let medium = r#"      column testId="medium" navigationDetent="medium" position="absolute" top=0 right=0 bottom=0 left=0
        box testId="medium-half" height="50vh" flex-shrink=0
"#;
        let src = format!(
            r##"component Menu
  state shown = false
  action show
    shown = true
  view
    column position="relative" width="100%" height="100%"
      button press=show testId="show" height=44
        text "Show"
{}{}      if shown
        column testId="late" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0
          box height="50vh" flex-shrink=0
"##,
            if fit_first { fit } else { medium },
            if fit_first { medium } else { fit },
        );
        let plan = contract::compile(&src).unwrap();
        let (mut host, _) = Host::boot(
            &plan.encode(),
            NoData,
            Box::new(MonospaceMeasurer::default()),
            390.0,
            800.0,
        )
        .unwrap();
        host.set_screen(Some((390.0, 800.0)));
        host.resize(390.0, 400.0);
        let height = |host: &Host<NoData>, id: &str| {
            let k = host.runner().kernel();
            k.node(view(host, id)).unwrap().frame.height
        };
        assert_eq!(height(&host, "fit-half"), 400.0, "fit first: {fit_first}");
        assert_eq!(
            height(&host, "medium-half"),
            400.0,
            "fit first: {fit_first}"
        );
        let show = view(&host, "show");
        let _shown = host.dispatch_at(show, Event::Press, 0.0);
        let late = view(&host, "late");
        assert_eq!(fit_height(&mut host, late), 400.0);
    }
}

/// Astra's review of option (b): a route whose width follows the sheet
/// through a percentage of its height and a ratio (100, 300, 100, … when
/// the trial took its published width) is measured with its width derived
/// as the layout derives it, its block size indefinite: it settles.
#[test]
fn a_width_through_a_percentage_height_does_not_cycle() {
    let src = r##"component Menu
  view
    column position="relative" width="100%" height="100%"
      column testId="ratio" navigationDetent="fit-content" position="absolute" top=0 left=0 height="calc(400px - 100%)" aspect-ratio=1 min-width=100 max-width=300
        row height=44
          text "Row"
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    host.set_screen(Some((390.0, 844.0)));
    let ratio = view(&host, "ratio");
    let mut last = fit_height(&mut host, ratio);
    for h in [100.0, 300.0, 100.0, 300.0, 100.0] {
        let _resized = host.resize(390.0, h);
        last = fit_height(&mut host, ratio);
        let _ = host.resize(390.0, last);
        assert_eq!(
            fit_height(&mut host, ratio),
            last,
            "at {last}: the next measure moved"
        );
    }
    assert_eq!(last, 100.0);
}

/// Grok's review of aff8ce152: a parent's horizontal padding in a viewport
/// unit is the window's, in the layout and so in the edges the trial
/// copies, so the wrap width and the extent hold as the sheet resizes.
#[test]
fn a_parents_viewport_padding_is_the_screens_in_the_measure() {
    // A border box at the sheet's width, a content box of 100%, and a
    // plain column whose width fills (auto, content-box: its border box
    // stays, the padding comes out of its content; Grok's round-3 case).
    for sizing in [
        r#"width="100%" box-sizing="border-box""#,
        r#"width="100%" box-sizing="content-box""#,
        r#"align-self="stretch""#,
    ] {
        let src = format!(
            r##"component Menu
  view
    column testId="page" {sizing} height="100%" padding-left="10vh"
      column testId="menu" navigationDetent="fit-content" flex=1
        text "Twenty-six letters wrap at each width the route is given, and a long sentence wraps into more lines where the column is narrower, so its height follows that width exactly."
"##
        );
        let plan = contract::compile(&src).unwrap();
        let (mut host, _first) = Host::boot(
            &plan.encode(),
            NoData,
            Box::new(MonospaceMeasurer::default()),
            390.0,
            844.0,
        )
        .unwrap();
        host.set_screen(Some((390.0, 844.0)));
        let menu = view(&host, "menu");
        let initial = fit_height(&mut host, menu);
        assert!(initial > 0.0, "{sizing}: {initial}");
        for h in [44.0, 200.0, 844.0, 44.0] {
            let _resized = host.resize(390.0, h);
            assert_eq!(fit_height(&mut host, menu), initial, "{sizing} at {h}");
        }
    }
}

/// Grok's and Astra's round-3 case: a fixed sibling in a flex row sets the
/// `flex: 1` route's width, 200 of the row's 400, in the measure as in the
/// layout; the route's text wraps at 200. The sibling is 300 tall: it sets
/// the width alone, never the route's height (their review of 1a9b86776).
#[test]
fn a_rows_siblings_set_the_routes_width_in_the_measure() {
    let src = r##"component Menu
  view
    row testId="row" width=400 height="100%"
      column width=200 height=300 flex-shrink=0
      column testId="menu" navigationDetent="fit-content" flex=1 min-width=0
        text "Twenty-six letters wrap at each width the route is given, so its height follows that width."
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    host.set_screen(Some((390.0, 844.0)));
    let menu = view(&host, "menu");
    let laid = {
        let k = host.runner().kernel();
        let node = k.node(menu).unwrap();
        assert_eq!(node.frame.width, 200.0);
        // The text's laid-out height at that width is the extent.
        let text = node.children()[0];
        k.node(text).unwrap().frame.height
    };
    assert_eq!(fit_height(&mut host, menu), laid);
    for h in [44.0, 200.0, 844.0] {
        let _resized = host.resize(390.0, h);
        assert_eq!(fit_height(&mut host, menu), laid, "at {h}");
    }
}

/// Grok's review of 1a9b86776: the segment variables are the window's grid
/// for every sheet. The host is told the window's segments (an 800-point
/// window folded into two 400-point rows); with a 400-point sheet up, a
/// medium route and a fit-content route both read 400, not a division of
/// the sheet.
#[test]
fn segments_are_the_windows_in_every_sheet() {
    let src = r##"component Menu
  view
    column position="relative" width="100%" height="100%"
      column testId="medium" navigationDetent="medium" position="absolute" top=0 right=0 bottom=0 left=0
        box testId="medium-pane" height="env(viewport-segment-height 0 0)" flex-shrink=0
      column testId="fit" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0
        box testId="fit-pane" height="env(viewport-segment-height 0 0)" flex-shrink=0
"##;
    exact_kernel::link_segments();
    let plan = contract::compile(src).unwrap();
    let (mut host, _) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        800.0,
    )
    .unwrap();
    host.set_screen(Some((390.0, 800.0)));
    let rects = vec![
        exact_kernel::Rect::new(0.0, 0.0, 390.0, 400.0),
        exact_kernel::Rect::new(0.0, 400.0, 390.0, 400.0),
    ];
    host.set_segments(1, 1, 2, rects);
    let _first = host.resize(390.0, 400.0);
    let k = host.runner().kernel();
    for id in ["medium-pane", "fit-pane"] {
        assert_eq!(k.node(view(&host, id)).unwrap().frame.height, 400.0, "{id}");
    }
    let fit = view(&host, "fit");
    assert_eq!(fit_height(&mut host, fit), 400.0);
    // And the sheet resizing moves neither, nor the fit-content extent.
    let _resized = host.resize(390.0, 200.0);
    assert_eq!(fit_height(&mut host, fit), 400.0);
    let k = host.runner().kernel();
    assert_eq!(
        k.node(view(&host, "medium-pane")).unwrap().frame.height,
        400.0
    );
}

/// A root's extent is the document's (the iOS and Mac presenters scroll what
/// overflows it): its box and the boxes below it, down to one that clips. The
/// root's padding is not added past them, as the viewport, not the root, is
/// the scroll container (CSS Overflow 3 §2.2), and an empty box adds nothing.
#[test]
fn a_roots_extent_is_its_box_and_what_overflows_it_down_to_a_clip() {
    let src = r##"component Page
  state tall = false
  action grow
    tall = true
  view
    main width="100%" height="100%" box-sizing="border-box" padding-bottom=34
      button press=grow testId="grow" height=44
        text "Grow"
      if tall
        column height=1200 flex-shrink=0
      column position="absolute" left=0 right=0 bottom=0 height=8
      column height=10 overflow="hidden"
        column height=5000 flex-shrink=0
      column position="absolute" top=3000 left=0 width=0 height=0
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        402.0,
        874.0,
    )
    .unwrap();
    assert_eq!(heights(&first, 1), [874.0], "{first}");
    let grown = host.dispatch_at(view(&host, "grow"), Event::Press, 0.0);
    assert_eq!(heights(&grown, 1), [44.0 + 1200.0 + 10.0], "{grown}");
}

/// A `text` that is a flex container draws its lines as CSS's anonymous
/// flex item (Flexbox §4): centred down a 52-point row by `align-items`,
/// as a grouped section's bare text row is, not from its top; its padding
/// is not counted as lines, and `wrap-reverse` swaps its cross ends.
#[test]
fn a_flex_texts_lines_are_placed_as_its_anonymous_item() {
    let src = r##"component Row
  view
    main width="100%" height="100%"
      text "Flour" testId="centred" display="flex" align-items="center" height=52
      text "Flour" testId="padded" display="flex" align-items="center" height=52 padding=10 box-sizing="border-box"
      text "Flour" testId="reversed" display="flex" flex-wrap="wrap-reverse" align-items="flex-end" height=52
      text "Sugar" testId="top" display="flex" height=52
      text "Flour" testId="clipped" display="flex" align-items="center" height=52 padding=10 box-sizing="border-box" overflow="hidden"
      text "Flour" testId="logical" display="flex" flex-wrap="wrap-reverse" align-items="start" height=52
      text "Flour" testId="line" display="flex" flex-wrap="wrap" align-content="flex-start" align-items="center" height=52
"##;
    let plan = contract::compile(src).unwrap();
    let (host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        402.0,
        874.0,
    )
    .unwrap();
    let offset = |id: u32| -> Option<f32> {
        let marker = format!("\"op\":\"props\",\"id\":{id},");
        let at = first.find(&marker)?;
        let rest = &first[at..];
        let key = "\"textOffset\":\"";
        let v = &rest[rest.find(key)? + key.len()..];
        v[..v.find('"')?].parse().ok()
    };
    let line = 52.0
        - 2.0
            * offset(view(&host, "centred"))
                .expect("a centred text says how far down its lines go");
    assert!(line > 0.0 && line < 52.0, "{line}");
    assert_eq!(
        offset(view(&host, "padded")),
        Some((32.0 - line) / 2.0),
        "inside its padding, which is not lines"
    );
    assert_eq!(
        offset(view(&host, "reversed")),
        None,
        "under wrap-reverse flex-end is the top"
    );
    assert_eq!(
        offset(view(&host, "top")),
        None,
        "a text stretched down its row draws from its top, as before"
    );
    assert_eq!(
        offset(view(&host, "clipped")),
        Some((32.0 - line) / 2.0),
        "a box that clips counts its bottom padding too"
    );
    assert_eq!(
        offset(view(&host, "logical")),
        None,
        "`start` is the writing mode's, not flipped by wrap-reverse"
    );
    assert_eq!(
        offset(view(&host, "line")),
        None,
        "a wrapping box's one line is placed by align-content"
    );
}

/// Astra's round-1 finding on the bottom edge's chain: a fitted sheet whose
/// last child is a scroller UIKit insets at the bottom. Its route keeps its
/// bottom cover and pads nothing of it (`cover::scroller_insets_bottom`), so
/// the extent takes nothing off for it: the rows' height, as uncovered.
#[test]
fn a_fitted_sheet_whose_scroller_takes_the_bottom_cover_keeps_its_extent() {
    let src = r##"component Menu
  view
    column position="relative" width="100%" height="100%"
      column testId="sheet" navigationDetent="fit-content" position="absolute" top=0 right=0 bottom=0 left=0 display="flex" flex-direction="column" padding-top=16
        row height=44 flex-shrink=0
          text "Title"
        column testId="list" flex=1 min-height=0 overflow-y="auto"
          row height=300 flex-shrink=0
            text "Rows"
"##;
    let plan = contract::compile(src).unwrap();
    let (mut host, _first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        390.0,
        844.0,
    )
    .unwrap();
    let sheet = view(&host, "sheet");
    assert_eq!(fit_height(&mut host, sheet), 16.0 + 44.0 + 300.0);
    assert_eq!(
        fit_with_band(&mut host, sheet, 390.0, [0.0, 0.0, 34.0, 0.0]),
        16.0 + 44.0 + 300.0
    );
}

#[test]
fn anonymous_grid_text_publishes_its_width_position_and_signed_offset() {
    let plan = contract::compile(r#"component App
  state track = "50px"
  action widen
    track = "100px"
  view
    column
      button testId="widen" press=widen
        text "Widen"
      text "XXXX XXXX" testId="wrapped" display="grid" width=100 height=100 line-height="20px" grid-template-columns=track justify-content="center" align-items="center"
      text "X" testId="negative" display="grid" width=100 height=100 line-height="20px" grid-template-rows="10px" align-items="center"
"#).unwrap();
    let (mut host, first) = Host::boot(
        &plan.encode(),
        NoData,
        Box::new(MonospaceMeasurer::default()),
        400.,
        600.,
    )
    .unwrap();
    let values = |batch: &str, id: u32| {
        let batch: serde_json::Value = serde_json::from_str(batch).unwrap();
        let mut props = std::collections::BTreeMap::new();
        for op in batch["ops"].as_array().unwrap() {
            if op["op"] == "props" && op["id"] == id {
                for (key, value) in op["set"].as_object().unwrap() {
                    props.insert(key.clone(), value.as_str().unwrap().to_owned());
                }
            }
        }
        props
    };
    let wrapped = view(&host, "wrapped");
    let props = values(&first, wrapped);
    assert_eq!(props["textLeft"], "25");
    assert_eq!(props["textWidth"], "50");
    assert_eq!(props["textOffset"], "30");
    assert_eq!(values(&first, view(&host, "negative"))["textOffset"], "-5");
    let widened = host.dispatch_at(view(&host, "widen"), Event::Press, 0.);
    let props = values(&widened, wrapped);
    assert_eq!(props["textLeft"], "0");
    assert_eq!(props["textWidth"], "100");
    assert_eq!(props["textOffset"], "40");
}

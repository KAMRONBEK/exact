//! A windowed list whose items follow each other from left to right (LLP 1070).
use super::*;
use exact_core::layout_seam::Constraints;

fn admit(source: &str) -> (exact_plan::Plan, crate::Links) {
    let plan = contract::compile(source).unwrap();
    let mut links = crate::DYNAMIC;
    links.regions.as_mut().unwrap().hostless_lists = true;
    (plan, links)
}

fn boot(source: &str) -> Session {
    let (plan, links) = admit(source);
    let space = Constraints::new(390 * 64, 800 * 64);
    crate::boot_selected(&plan, 1, space, "/", 0., links).unwrap()
}

/// A strip of `count` items 390 points wide, with the attributes and the body of an item.
fn strip(count: usize, attributes: &str, item: &str) -> String {
    format!(
        r#"component App
  state count = {count}
  state gap = 8
  state hidden = -1
  action space(n: number)
    gap = n
  action hide(n: number)
    hidden = n
  view
    list id="strip" testId="strip" listStyle="none" virtualized=true display="flex" width=390 {attributes}
      for i in range(count) key=i
        {item}
"#
    )
}

const SQUARE: &str = "view width=96 height=96";
const FIXED: &str = "height=96 gap=8 estimated-item-width=96";

fn settle(s: &mut Session, id: SlotId, mut at: f64) -> f64 {
    for _ in 0..20 {
        let f = s.report_window(id, at).unwrap();
        if f.measured && f.offset == at {
            return at;
        }
        at = f.offset;
    }
    panic!("items did not settle");
}

/// The mounted items with their left edge and width in the list's content.
fn items(s: &Session, id: SlotId) -> Vec<(usize, f64, f64)> {
    let mounted = &s.list(id).unwrap().mounted;
    let rows = mounted.iter().filter_map(|m| match m.child {
        Child::Row(row) => Some((row, m.slot?)),
        Child::Space(..) => None,
    });
    rows.map(|(row, slot)| {
        let [x, _, width, _] = s.core.reader_frame(slot).unwrap().map(f64::from);
        (row, x, width)
    })
    .collect()
}

#[test]
fn a_strip_mounts_only_the_items_near_the_port() {
    let mut s = boot(&strip(2000, FIXED, SQUARE));
    let id = s.target("strip").unwrap();
    let end = 2000. * 104. - 8. - 390.;
    settle(&mut s, id, 0.);
    assert_eq!(s.window_position(id), Some((0., end)));
    for at in [0., 100_000., end] {
        settle(&mut s, id, at);
        assert_eq!(s.window_position(id), Some((at, end)));
        let items = items(&s, id);
        assert!(items.len() < 20, "{} items at {at}", items.len());
        // Every item stands where a strip that builds them all puts it, and they cover the port.
        assert!(items.iter().all(|&(row, x, _)| x == row as f64 * 104.));
        assert!(items[0].1 <= at && items.last().unwrap().1 + 96. >= at + 390.);
    }
    let port = s.core.scroll_port(id).unwrap();
    assert_eq!((port.horizontal_maximum, port.maximum), (end, 0.));
}

#[test]
fn unequal_items_stay_under_the_finger_on_the_way_back() {
    let item = "view width=(40 + (i * 37) % 160) height=96";
    let mut s = boot(&strip(2000, FIXED, item));
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    let key = Value::Number(1500.);
    assert!(s.seek_window_by_id("strip", &key).unwrap());
    let mut at = s.window_position(id).unwrap().0;
    at = settle(&mut s, id, at);
    let on_screen = |s: &Session, row, at| {
        let (_, x, _) = items(s, id).into_iter().find(|item| item.0 == row)?;
        Some(x - at)
    };
    assert_eq!(on_screen(&s, 1500, at), Some(0.));
    for _ in 0..13 {
        let finger = items(&s, id);
        let (row, x, _) = *finger.iter().find(|(_, x, w)| x + w > at).unwrap();
        let before = x - at;
        settle_near(&mut s, id, at - 30.);
        at = s.window_position(id).unwrap().0;
        let after = on_screen(&s, row, at).expect("the item under the finger stays");
        assert!(
            (after - before - 30.).abs() <= 0.5,
            "item {row} jumped to {after}"
        );
    }
}

/// Report as a host does while a finger drags: the corrected offset is where the next drag starts.
fn settle_near(s: &mut Session, id: SlotId, at: f64) {
    let mut frame = s.report_window(id, at).unwrap();
    while !frame.measured {
        frame = s.report_window(id, frame.offset).unwrap();
    }
}

#[test]
fn the_gap_follows_its_value_and_leaves_out_hidden_items() {
    let item = r#"view width=(i == 23 ? 0 : 96) height=96 display=(i == hidden ? "none" : "flex")"#;
    let mut s = boot(&strip(40, "height=96 gap=gap", item));
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    // The default estimate of 32 is corrected on the way.
    s.seek_window_by_id("strip", &Value::Number(20.)).unwrap();
    let start = s.window_position(id).unwrap().0;
    settle(&mut s, id, start + 5.);
    let item = |s: &Session, row| items(s, id).into_iter().find(|i| i.0 == row).unwrap();
    let before = item(&s, 20).1 - s.window_position(id).unwrap().0;
    s.action(exact_plan::ActionsId(0), &[Value::Number(20.)])
        .unwrap();
    let at = s.window_position(id).unwrap().0;
    settle(&mut s, id, at);
    assert_eq!(item(&s, 21).1 - item(&s, 20).1, 116.);
    // Without a width it keeps its gap, as in CSS.
    assert_eq!(item(&s, 24).1 - item(&s, 22).1, 136.);
    assert_eq!(item(&s, 20).1 - s.window_position(id).unwrap().0, before);
    s.action(exact_plan::ActionsId(1), &[Value::Number(21.)])
        .unwrap();
    let at = s.window_position(id).unwrap().0;
    settle(&mut s, id, at);
    assert_eq!(item(&s, 22).1 - item(&s, 20).1, 116.);
}

#[test]
fn a_new_gap_follows_an_item_without_width_out_of_view() {
    let item = r#"view width=(i == 1 ? 0 : 96) height=96 display=(i == 2 ? "none" : "flex")"#;
    let attributes = "height=96 gap=(gap - 8) estimated-item-width=96";
    let mut s = boot(&strip(60, attributes, item));
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    settle(&mut s, id, 3000.);
    s.action(exact_plan::ActionsId(0), &[Value::Number(28.)])
        .unwrap();
    let at = s.window_position(id).unwrap().0;
    settle(&mut s, id, at);
    assert!(items(&s, id)[0].0 > 3);
    // 58 items of 96 and the gap after each displayed item but the last.
    let end = 58. * 96. + 58. * 20. - 390.;
    assert_eq!(s.window_position(id).unwrap().1, end);
}

#[test]
fn a_strip_whose_items_set_their_order_builds_them_all() {
    for (item, windowed) in [
        (
            "view width=96 height=96 order=(i == hidden ? -1 : 0)",
            false,
        ),
        (SQUARE, true),
    ] {
        // `exact test` boots with these links.
        let (plan, mut links) = admit(&strip(40, FIXED, item));
        links.theme.as_mut().unwrap().contextual = true;
        let space = Constraints::new(390 * 64, 800 * 64);
        let s = crate::boot_selected(&plan, 1, space, "/", 0., links).unwrap();
        let id = s.target("strip").unwrap();
        assert_eq!(s.list(id).is_some(), windowed, "{item}");
        let built = s.core.reader().child_order(id).len();
        assert_eq!(built == 40, !windowed, "{built} for {item}");
    }
}

#[test]
fn an_item_stands_across_the_strip_as_in_a_flex_row() {
    let height = |attributes: &str, item: &str| {
        let mut s = boot(&strip(40, attributes, item));
        let id = s.target("strip").unwrap();
        settle(&mut s, id, 0.);
        let row = s.list(id).unwrap().mounted[0].slot.unwrap();
        let item = s.core.reader().child_order(row).get(0).unwrap();
        let [_, y, _, h] = s.core.reader_frame(item).unwrap();
        let [_, top, _, _] = s.core.reader_frame(row).unwrap();
        (top + y, h)
    };
    assert_eq!(height("height=120", "view width=96"), (0., 120.));
    assert_eq!(
        height("height=120", r#"view width=96 height="100%""#),
        (0., 120.)
    );
    assert_eq!(height("height=120", "view width=96 height=40"), (0., 40.));
    let center = r#"height=120 align-items="center""#;
    assert_eq!(height(center, "view width=96 height=40"), (40., 40.));
    let count = "height=(gap * 10)";
    assert_eq!(height(count, "view width=96"), (0., 80.));
}

#[test]
fn a_page_takes_the_width_of_the_strip() {
    let page = r#"view width="100%" height=96"#;
    let mut s = boot(&strip(
        500,
        r#"height=96 box-sizing="border-box" padding-inline=20 gap=8"#,
        page,
    ));
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    assert_eq!(items(&s, id)[..2], [(0, 20., 350.), (1, 378., 350.)]);
    s.seek_window_by_id("strip", &Value::Number(300.)).unwrap();
    let at = s.window_position(id).unwrap().0;
    settle(&mut s, id, at);
    assert!(items(&s, id).len() < 20);
}

#[test]
fn a_strip_names_the_width_it_cannot_measure() {
    let missing = |attributes: &str, item: &str| {
        let (plan, links) = admit(&strip(40, attributes, item));
        let missing = links.admit(&plan).unwrap().missing;
        missing.into_keys().collect::<Vec<_>>()
    };
    assert!(missing(FIXED, SQUARE).is_empty());
    assert!(missing("height=96 estimated-item-width=count", SQUARE).is_empty());
    let half = r#"view width="50%" height=96"#;
    assert_eq!(missing("height=96", half), ["list.row-percentage-width"]);
}

#[test]
fn a_changed_estimate_resizes_offscreen_cards_and_keeps_the_reading_card() {
    let source = strip(
        2000,
        "height=(w * 1.3) gap=14 estimated-item-width=w",
        "view width=w",
    )
    .replace("state gap = 8", "state gap = 100\n  derive w = gap");
    let mut s = boot(&source);
    let id = s.target("strip").unwrap();
    assert_eq!(items(&s, id).len(), 6);
    assert_eq!(s.list(id).unwrap().index.borrow().height(1999), Some(100.));
    settle(&mut s, id, 0.);
    assert_eq!(s.window_position(id), Some((0., 2000. * 114. - 404.)));
    settle(&mut s, id, 1500. * 114. + 5.);
    s.action(exact_plan::ActionsId(0), &[Value::Number(150.)])
        .unwrap();
    let at = s.window_position(id).unwrap().0;
    settle(&mut s, id, at);
    assert_eq!(
        s.window_position(id),
        Some((1500. * 164. + 5., 2000. * 164. - 404.))
    );
    let cards = items(&s, id);
    assert!(cards.len() < 20);
    assert!(cards.contains(&(1500, 1500. * 164., 150.)));
    assert!(s
        .action(exact_plan::ActionsId(0), &[Value::Number(0.)])
        .is_err());
    assert_eq!(items(&s, id), cards);
}

#[test]
fn changing_only_the_estimate_keeps_measured_cards_and_the_visible_key() {
    let source = strip(
        2000,
        "height=96 gap=8 estimated-item-width=gap",
        "view width=(i == 0 ? 120 : 96) height=96",
    )
    .replace("state gap = 8", "state gap = 96");
    let mut s = boot(&source);
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    settle(&mut s, id, 31. * 104. + 24. + 5.);
    let before = items(&s, id);
    let left = before.iter().find(|r| r.0 == 31).unwrap().1;
    let offset = s.window_position(id).unwrap().0;
    s.action(exact_plan::ActionsId(0), &[Value::Number(150.)])
        .unwrap();
    let (at, target) = s.window_preparation(id).unwrap();
    let frame = s.measure_window(id, at, target).unwrap();
    let after = settle(&mut s, id, frame.offset);
    let index = s.list(id).unwrap().index.borrow();
    assert_eq!(index.height(0), Some(120.));
    assert_eq!(index.height(1999), Some(150.));
    assert_eq!(index.prefix(31).unwrap() - after, left - offset);
}

#[test]
fn a_collapsed_card_returns_with_the_new_estimate() {
    let source = strip(
        100,
        "height=96 estimated-item-width=gap",
        "view width=(i == 0 && gap == 96 ? 0 : gap) height=96",
    )
    .replace("state gap = 8", "state gap = 96");
    let mut s = boot(&source);
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    assert_eq!(s.list(id).unwrap().index.borrow().height(0), Some(0.));
    s.action(exact_plan::ActionsId(0), &[Value::Number(150.)])
        .unwrap();
    assert_eq!(s.list(id).unwrap().index.borrow().height(0), Some(150.));
}

/// The items as distances from the edge where the first one stands.
fn from_start(s: &Session, id: SlotId, leftward: bool) -> Vec<(usize, f64, f64)> {
    let port = s.core.scroll_port(id).unwrap();
    let content = port.horizontal_maximum + f64::from(port.width);
    let mirror = |(row, x, width)| (row, if leftward { content - x - width } else { x }, width);
    items(s, id).into_iter().map(mirror).collect()
}

/// The strip in a full-width box with this direction.
fn turned(source: &str, direction: &str) -> String {
    let (head, list) = source.split_once("  view\n").unwrap();
    let list = list.replace("\n    ", "\n      ");
    format!("{head}  view\n    column width=390 direction={direction}\n  {list}")
}

/// Every step of a strip from left to right has a mirrored one from right to left.
#[test]
fn a_strip_from_the_right_mirrors_one_from_the_left() {
    let item = "view width=(40 + (i * 37) % 160) height=96";
    let run = |direction: &str| {
        let leftward = direction == "rtl";
        let attributes = format!(r#"{FIXED} box-sizing="border-box" padding-inline-start=20"#);
        let source = strip(2000, &attributes, item);
        let mut s = boot(&turned(&source, &format!("{direction:?}")));
        let id = s.target("strip").unwrap();
        assert_eq!(s.strip_leftward(id), leftward);
        let mut seen = Vec::new();
        let mut note = |s: &Session| {
            let cards = from_start(s, id, leftward);
            assert!(cards.len() < 20, "{} items {direction}", cards.len());
            seen.push((s.window_position(id).unwrap(), cards));
        };
        settle(&mut s, id, 0.);
        note(&s);
        for at in [100_000., 99_900., 1e9, 0.] {
            let end = s.window_position(id).unwrap().1;
            settle(&mut s, id, f64::min(at, end));
            note(&s);
        }
        let key = Value::Number(1500.);
        assert!(s.seek_window_by_id("strip", &key).unwrap());
        let at = s.window_position(id).unwrap().0;
        settle(&mut s, id, at);
        note(&s);
        s.action(exact_plan::ActionsId(0), &[Value::Number(20.)])
            .unwrap();
        let at = s.window_position(id).unwrap().0;
        settle(&mut s, id, at);
        note(&s);
        seen
    };
    let forward = run("ltr");
    assert_eq!(forward[0].1[0].1, 20.);
    assert_eq!(forward, run("rtl"));
}

#[test]
fn a_change_of_direction_keeps_the_first_visible_item() {
    let source = strip(2000, "height=96 gap=8 estimated-item-width=96", SQUARE);
    let mut s = boot(&turned(&source, r#"(gap == 8 ? "ltr" : "rtl")"#));
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    settle(&mut s, id, 1500. * 104. + 5.);
    for (gap, leftward) in [(9., true), (8., false)] {
        s.action(exact_plan::ActionsId(0), &[Value::Number(gap)])
            .unwrap();
        assert_eq!(s.strip_leftward(id), leftward);
        let at = s.window_position(id).unwrap().0;
        assert_eq!(settle(&mut s, id, at), 1500. * 104. + 5.);
        let cards = from_start(&s, id, leftward);
        assert!(cards.len() < 20 && cards.contains(&(1500, 1500. * 104., 96.)));
    }
}

fn fitted_strip(padding: usize) -> Session {
    let source = strip(
        500,
        &format!(r#"height=96 gap=(gap + 2) estimated-item-width="fit(3)" padding-inline={padding} box-sizing="border-box""#),
        r#"view width="100%" height=96"#,
    ).replace("width=390", r#"width="100%""#);
    boot(&source)
}

fn resize(s: &mut Session, width: i32, at: f64) -> f64 {
    let id = s.target("strip").unwrap();
    s.resize_roots(&[id], Constraints::new(width * 64, 250 * 64))
        .unwrap();
    settle(s, id, at)
}

#[test]
fn three_cards_fit_the_content_width_and_keep_the_reading_key() {
    let mut s = fitted_strip(10);
    let id = s.target("strip").unwrap();
    resize(&mut s, 340, 0.);
    assert_eq!(
        items(&s, id)[..3],
        [(0, 10., 100.), (1, 120., 100.), (2, 230., 100.)]
    );
    let at = settle(&mut s, id, 22035.);
    assert_eq!(at, 22035.);
    let at = resize(&mut s, 400, at);
    assert_eq!(at, 26035.);
    assert_eq!(s.window_position(id), Some((at, 497. * 130.)));
    let cards = items(&s, id);
    assert!(cards.len() < 20);
    assert!(cards.contains(&(200, 26010., 120.)));
    let at = settle(&mut s, id, at + 90.);
    let at = resize(&mut s, 340, at);
    assert!(
        (22010. ..22110.).contains(&at),
        "card 200 left the port at {at}"
    );
}

#[test]
fn shrinking_from_a_gap_keeps_the_next_card_in_view() {
    let mut s = fitted_strip(0);
    let id = s.target("strip").unwrap();
    resize(&mut s, 380, 0.);
    let at = settle(&mut s, id, 26125.);
    let at = resize(&mut s, 80, at);
    assert_eq!(at, 201. * 30. - 5.);
    s.action(exact_plan::ActionsId(0), &[Value::Number(2.)])
        .unwrap();
    assert_eq!(settle(&mut s, id, at), 201. * 28. - 4.);
}

#[test]
fn fitted_resizes_before_publication_move_the_clip_once() {
    let mut s = fitted_strip(0);
    let id = s.target("strip").unwrap();
    resize(&mut s, 380, 0.);
    s.publish_list(id, 0.5, false);
    let start = 26115.;
    let at = s.report_list(id, start, 497. * 130., false, 0.5);
    settle(&mut s, id, at);
    let prepare = |s: &mut Session, width| {
        s.resize_roots(&[id], Constraints::new(width * 64, 250 * 64))
            .unwrap();
        let (at, target) = s.window_preparation(id).unwrap();
        let at = s.measure_window(id, at, target).unwrap().offset;
        settle(s, id, at)
    };
    let at = prepare(&mut s, 440);
    assert_eq!(at, 30115.);
    let at = prepare(&mut s, 320);
    assert_eq!(at, 22000.);
    s.publish_list(id, 0.5, false);
    let exact_scroll_placement::Payload::Delta { total, .. } = s.list_request(id).unwrap().payload
    else {
        panic!("expected a clip displacement");
    };
    assert_eq!(total, at - start);
}

#[test]
fn fitted_slots_keep_their_share_when_the_child_is_hidden_or_narrow() {
    let mut s = boot(
        &strip(
            50,
            r#"height=96 gap=gap estimated-item-width="fit(3)""#,
            r#"view width=15 height=96 display=(i == 1 ? "none" : "flex")"#,
        )
        .replace("width=390", "width=112"),
    );
    let id = s.target("strip").unwrap();
    settle(&mut s, id, 0.);
    assert_eq!(
        items(&s, id)[..3],
        [(0, 0., 32.), (1, 40., 32.), (2, 80., 32.)]
    );
    s.action(exact_plan::ActionsId(0), &[Value::Number(11.)])
        .unwrap();
    settle(&mut s, id, 0.);
    assert_eq!(
        items(&s, id)[..3],
        [(0, 0., 30.), (1, 41., 30.), (2, 82., 30.)]
    );
}

#[test]
fn a_reveal_in_a_wide_card_counts_from_the_start_of_the_card() {
    for direction in ["ltr", "rtl"] {
        let source = strip(
            100,
            "height=96 estimated-item-width=1200",
            r#"view width=1200 height=96
          view width=40 height=40 testId=`target-${i}`"#,
        );
        let mut s = boot(&turned(&source, &format!("{direction:?}")));
        let id = s.target("strip").unwrap();
        settle(&mut s, id, 0.);
        let target = s.target("target-0").unwrap();
        s.prepare_reveal(target, ["start"; 2], false).unwrap();
        assert_eq!(s.window_position(id).unwrap().0, 0., "{direction}");
    }
}

fn boot_reveal(source: &str) -> Session {
    let (plan, mut links) = admit(source);
    links.native = Some(&crate::native_tables::NativeTables::APPKIT_TEST);
    let space = Constraints::new(390 * 64, 800 * 64);
    crate::boot_selected(&plan, 1, space, "/", 0., links).unwrap()
}

#[test]
fn keyed_reveals_match_the_item_border_box() {
    for case in include_str!("reveal.csv").lines().skip(1) {
        let fields: Vec<_> = case.split(',').collect();
        let [axis, dir, m, n, a, b, padding, expected @ ..] = fields.as_slice() else {
            unreachable!()
        };
        let (flow, near, far, size, d) = if *axis == "x" {
            ("display=\"flex\"", "left", "right", "width", 0)
        } else {
            ("", "top", "bottom", "height", 1)
        };
        let source = format!(
            r#"component App:
  action jump:
    scrollIntoView("feed", 700, block="start", inline="start")
  view:
    column width=300:
      list id="feed" testId="feed" direction="{dir}" virtualized=true listStyle="none" {flow} width=300 height=300 estimated-item-{size}=108 scroll-padding="{padding}":
        for i in range(1000) key=i:
          view width=100 height=100 margin-{near}={m} margin-{far}={n} scroll-margin-{near}={a} scroll-margin-{far}={b}
"#
        );
        let mut s = boot_reveal(&source);
        let id = s.target("feed").unwrap();
        let key = Value::Number(700.);
        // Reaching the row before the first scroll report must give the same
        // position as the host that measures and reveals it below.
        s.action(exact_plan::ActionsId(0), &[]).unwrap();
        s.place_authored_lists().unwrap();
        let opening = s.window_position(id).unwrap().0;
        let mut seen = Vec::new();
        for edge in ["nearest", "start", "center", "end"] {
            settle(&mut s, id, 0.);
            let (row, _) = s
                .reveal_row("feed", &key, [edge; 2], None, None, false)
                .unwrap()
                .unwrap();
            let at = s.window_position(id).unwrap().0;
            if edge == "start" {
                assert_eq!(opening, at, "{case}");
            }
            let outer = s.core.reader_frame(row).unwrap();
            let inner = s
                .core
                .reader_frame(s.core.reader().child_order(row).get(0).unwrap())
                .unwrap();
            let x = f64::from(outer[d] + inner[d]);
            let offset = if s.strip_leftward(id) {
                s.window_position(id).unwrap().1 - at
            } else {
                at
            };
            seen.push((x - offset).to_string());
            if edge == "start" {
                settle(&mut s, id, 0.);
                s.action(exact_plan::ActionsId(0), &[]).unwrap();
                assert!(s.place_authored_lists().unwrap());
                assert_eq!(s.window_position(id).unwrap().0, at, "{case}");
            }
        }
        assert_eq!(seen, expected, "{case}");
    }
}

#[test]
fn a_strip_distinguishes_a_start_reveal_from_a_saved_position() {
    let mut s = boot_reveal(include_str!("reveal.contract"));
    let id = s.target("shelf").unwrap();
    assert!(s.seek_window_by_id("shelf", &Value::Number(40.)).unwrap());
    assert_eq!(s.window_position(id).unwrap().0, 40. * 120.);
    let mut run = |action, args: &[Value]| {
        s.action(exact_plan::ActionsId(action), args).unwrap();
        s.place_authored_lists().unwrap();
        s.window_position(id).unwrap().0
    };
    for pitch in [120., 170.] {
        if pitch == 170. {
            run(2, &[]);
        }
        let start = 40. * pitch;
        assert_eq!(run(0, &[]), start + 6. - 25.);
        assert_eq!(run(1, &[Value::Number(0.)]), start);
        assert_eq!(run(1, &[Value::Number(7.)]), start + 7.);
    }
}

#[test]
fn vertical_saved_offsets_count_from_the_row_margin() {
    for (height, range) in [
        (r#"display="block" max-height="none""#, 0.),
        ("height=300", 80. * 106. - 300.),
    ] {
        let mut s = boot_reveal(&format!(
            r#"component App:
  state h = 100
  action restore(key: number, by: number):
    scrollIntoView("rows", key, offset=by, behavior="instant")
  view:
    column width=390:
      list id="rows" testId="rows" virtualized=true {height} estimated-item-height=106 scroll-padding-top=20:
        for i in range(80) key=i:
          view height=h margin-top=6 scroll-margin-top=5
"#
        ));
        let id = s.target("rows").unwrap();
        for (key, by) in [(40., 0.), (40., 7.), (40., 300.), (79., 0.)] {
            s.action(
                exact_plan::ActionsId(0),
                &[Value::Number(key), Value::Number(by)],
            )
            .unwrap();
            s.place_authored_lists().unwrap();
            let (at, limit) = s.window_position(id).unwrap();
            // Only the web page scrolls an unbounded list. The engine still
            // maps the saved key to its full position before the host clamps it.
            let (saved, within) = s.reading_row(id, key * 106.).unwrap();
            assert_eq!(within, 0.);
            let raw = s.reading_offset(id, &(saved, by)).unwrap();
            assert_eq!(raw, key * 106. + by);
            assert_eq!((at, limit), (raw.min(range), range), "{height} {key} {by}");
        }
    }
}

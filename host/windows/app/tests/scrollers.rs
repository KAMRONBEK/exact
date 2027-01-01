//! `scrollBy`, `scrollMetrics` and sideways lists on Windows (LLP 1172.002 E7, LLP 1070 H6).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    tree::{Action, Watch},
    Display, Held, Input,
};
use exact_windows_app::Standard;
use exact_windows_editor::draft::Draft;
use support::*;

const PAGE: &str = r#"routes nav:
  home "/":
    next "/next"
component App:
  state seen = "Unread"
  state rows = 10
  action look(id: string):
    seen = (match scrollMetrics(id) { case some(m) => `${m.scrollLeft},${m.scrollTop} ${m.scrollWidth}x${m.scrollHeight} ${m.clientWidth}x${m.clientHeight}`, case none => "none" })
  action by(id: string, x: number, y: number):
    scrollBy(id, x, y)
  action page(y: number):
    scrollBy(0, y)
  action twice:
    scrollBy("feed", 0, 30)
    scrollBy("feed", 0, 30)
  action grow:
    rows = 20
  action deeper:
    nav = push(nav, "/next")
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" inset=0:
          row:
            button "a" press=look("feed") testId=`look-feed-${e.name}`
            button "b" press=look("inner") testId="look-inner"
            button "c" press=look("rail") testId="look-rail"
            button "d" press=look("rows") testId="look-rows"
            button "e" press=look("title") testId="look-title"
          row:
            button "f" press=page(120) testId=`page-${e.name}`
            button "g" press=page(-90000) testId="page-up"
            button "h" press=by("feed", 0, 90000) testId="feed-end"
            button "i" press=twice testId="twice"
            button "j" press=by("rail", 60, 0) testId="rail-by"
            button "n" press=by("rail", 10, 0) testId="rail-nudge"
            button "o" press=by("near", 10, 0) testId="near-nudge"
            button "p" press=by("near", 75, 0) testId="near-by"
            button "q" press=look("near") testId="look-near"
            button "k" press=by("rows", 0, 1200) testId="rows-by"
            button "l" press=grow testId="grow"
            button "m" press=deeper testId="deeper"
          text seen id="title" testId=`seen-${e.name}`
          scroll document id="feed" height=100 width=200:
            scroll id="inner" height=50 width=200 flex-shrink=0:
              column height=400 width=200
            for n in range(rows) key=n:
              column height=50 width=200 flex-shrink=0
          scroll id="rail" height=20 width=100 overflow-x="auto" overflow-y="hidden" scroll-snap-type="x mandatory":
            row:
              for n in range(5) key=n:
                column width=100 height=20 flex-shrink=0 scroll-snap-align="start"
          scroll id="near" height=20 width=100 overflow-x="auto" overflow-y="hidden" scroll-snap-type="x proximity":
            row:
              for n in range(5) key=n:
                column width=100 height=20 flex-shrink=0 scroll-snap-align="start"
          list id="rows" virtualized=true estimated-item-height=20 height=100 width=200:
            for n in range(1000) key=n:
              column height=20
"#;

fn does(display: &mut Display<Standard>, steps: &[&str], shown: &str) {
    for step in steps {
        click(display, step);
    }
    let seen = display.host.text("seen-home").unwrap();
    assert_eq!(seen, shown, "{steps:?}");
}

#[test]
fn actions_move_a_scroller_and_read_where_it_is() {
    let mut display = open(PAGE);
    let look = "look-feed-home";
    does(&mut display, &[look], "0,0 200x550 200x100");
    does(&mut display, &["look-title"], "none");
    // The numbers count rows that arrived since anybody scrolled.
    does(&mut display, &["grow", look], "0,0 200x1050 200x100");
    does(&mut display, &["page-home", look], "0,120 200x1050 200x100");
    does(&mut display, &["twice", look], "0,180 200x1050 200x100");
    does(&mut display, &["feed-end", look], "0,950 200x1050 200x100");
    does(&mut display, &["page-up", look], "0,0 200x1050 200x100");
    does(&mut display, &["look-inner"], "0,0 200x400 200x50");
    // As in Chromium and Firefox, a move goes on to a stop ahead and never falls back.
    let rail = ["rail-by", "look-rail"];
    does(&mut display, &rail, "100,0 500x20 100x20");
    let rail = ["rail-nudge", "look-rail"];
    does(&mut display, &rail, "200,0 500x20 100x20");
    // Out of reach of a `proximity` stop it ends where it was asked to.
    let near = ["near-nudge", "look-near"];
    does(&mut display, &near, "10,0 500x20 100x20");
    let near = ["near-by", "look-near"];
    does(&mut display, &near, "100,0 500x20 100x20");
    let rows = ["rows-by", "look-rows"];
    does(&mut display, &rows, "0,1200 200x20000 200x100");
    // The wheel moves the same offset that an action reads.
    let [x, y, ..] = bounds(&display, "feed");
    send(&mut display, Input::Wheel(x + 100, y + 80, 48.));
    show(&mut display);
    does(&mut display, &[look], "0,48 200x1050 200x100");
}

#[test]
fn the_page_in_front_moves_and_the_one_below_stays() {
    let mut display = open(PAGE);
    for step in [
        "page-home",
        "deeper",
        "page-next",
        "page-next",
        "look-feed-next",
    ] {
        click(&mut display, step);
    }
    let seen = display.host.text("seen-next").unwrap();
    assert_eq!(seen, "0,240 200x550 200x100");
}

const PORT: i32 = 390;

/// Every third card is 40 points wider than the list estimates. `add` puts a card in front.
const STRIP: &str = r#"component App:
  state before = 0
  state w = 100
  action add:
    before = before + 1
  action widen:
    w = 150
  view:
    column width=390:
      row:
        button "Add" press=add testId="add"
        button "Widen" press=widen testId="widen"
      list id="shelf" virtualized=true display="flex" gap=14 height=(w * 1.3) estimated-item-width=w overflow-x="scroll" overflow-y="hidden":
        for i in range(1000 + before) key=i - before:
          button testId=`card-${i - before}` width=((i - before) % 3 == 0 ? w + 40 : w) height="100%" flex-shrink=0:
            text `Card ${i - before}`
"#;

fn stroke(display: &mut Display<Standard>, name: &'static str, shift: bool) {
    let held = Held {
        shift,
        ..Held::default()
    };
    send(display, Input::Stroke(name, held, false));
}

/// The first and last cards in view, and where the first starts in the strip's port. Every card
/// in view must stand 14 points after the one before.
fn cards(display: &Display<Standard>) -> (i32, i32, i32) {
    let shown = display.host.presented().unwrap();
    let nodes = &display.host.view().companion.nodes;
    let number = |id: &str| id.strip_prefix("card-")?.parse::<i32>().ok();
    let mounted = nodes.iter();
    let mounted = mounted.filter_map(|(&node, m)| Some((number(m.test_id.as_deref()?)?, node)));
    let mut mounted: Vec<_> = mounted.collect();
    mounted.sort_unstable();
    assert!(mounted.len() < 30, "{} cards are mounted", mounted.len());
    let place = |node| shown.controls.iter().find(|c| c.node == node);
    let seen = mounted
        .iter()
        .filter_map(|&(n, id)| Some((n, place(id)?.rect)));
    let seen: Vec<_> = seen.filter(|(_, r)| r.x < PORT && r.x + r.w > 0).collect();
    for pair in seen.windows(2) {
        let [(a, left), (b, right)] = pair else {
            unreachable!()
        };
        assert_eq!((a + 1, left.x + left.w + 14), (*b, right.x), "{seen:?}");
    }
    let (first, last) = (seen.first().unwrap(), seen.last().unwrap());
    assert!(
        first.1.x <= 14 && last.1.x + last.1.w >= PORT - 14,
        "{seen:?}"
    );
    (first.0, last.0, first.1.x)
}

/// Press a button as a screen reader does, which leaves the focus where it is.
fn act(display: &mut Display<Standard>, watch: &Watch, name: &str) {
    let tree = watch.tree();
    let button = tree.items.iter().find(|e| e.name == name).unwrap().id;
    let message = display.targets().act(button, Action::Press);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
    show(display);
}

#[test]
fn a_strip_builds_the_cards_near_its_port() {
    let mut display = open(&STRIP.replace("1000", "200"));
    let start = cards(&display);
    assert_eq!((start.0, start.2), (0, 0));

    // The arrows reach the last card, which ends at the edge of the strip.
    let shelf = display.host.find("shelf").unwrap();
    let extent = |d: &Display<Standard>| {
        let axis = exact_linux::bars::Axis::Across;
        d.host.extent(shelf, axis).unwrap()
    };
    let mut before = start;
    while extent(&display).0 < extent(&display).1 {
        stroke(&mut display, "ArrowRight", false);
        let now = cards(&display);
        // A card that proves wider than estimated moves nothing that was in view.
        assert!(
            (now.0, -now.2) > (before.0, -before.2),
            "{before:?} {now:?}"
        );
        before = now;
    }
    assert_eq!(cards(&display).1, 199);
    let last = display.host.find("card-199").unwrap();
    let shown = display.host.presented().unwrap();
    let last = shown.controls.iter().find(|c| c.node == last).unwrap().rect;
    assert_eq!(last.x + last.w, PORT);
    // Each card on the way was measured: 67 wide ones, 133 others and 199 gaps.
    let width = 67. * 140. + 133. * 100. + 199. * 14.;
    assert_eq!(extent(&display).1 + PORT as f32, width);

    while extent(&display).0 > 0. {
        stroke(&mut display, "ArrowLeft", false);
    }
    assert_eq!(cards(&display), start);
}

#[test]
fn a_strip_keeps_its_place_and_its_focused_card() {
    let mut display = open(STRIP);
    // A jump over cards that nobody measured, and small steps back over them.
    send(&mut display, Input::Pan(200, 100, 60_000.));
    let mut before = cards(&display);
    for _ in 0..60 {
        send(&mut display, Input::Pan(200, 100, -48.));
        let now = cards(&display);
        let card = display.host.find(&format!("card-{}", before.0)).unwrap();
        let shown = display.host.presented().unwrap();
        let card = shown.controls.iter().find(|c| c.node == card).unwrap();
        assert!(
            (card.rect.x - before.2 - 48).abs() <= 1,
            "{before:?} {now:?}"
        );
        before = now;
    }

    // Tab goes from card to card, and brings the focused one into view.
    let name = |n: i32| format!("card-{n}");
    let focus = display.host.find(&name(before.0 + 1)).unwrap();
    let (x, y) = middle(&display, &name(before.0 + 1));
    press(&mut display, x, y);
    assert_eq!(display.host.focus(), Some(focus));
    for _ in 0..40 {
        stroke(&mut display, "Tab", false);
    }
    let focused = before.0 + 41;
    let node = display.host.find(&name(focused)).unwrap();
    assert_eq!(display.host.focus(), Some(node));
    let there = cards(&display);
    assert!((there.0..=there.1).contains(&focused));

    // Wider cards leave the first visible card and the focus, and so does a new one in front.
    let watch = display.targets().watch();
    show(&mut display);
    act(&mut display, &watch, "Add");
    assert_eq!(cards(&display), there);
    assert_eq!(display.host.focus(), Some(node));
    act(&mut display, &watch, "Widen");
    let wide = cards(&display);
    assert_eq!(wide.0, there.0);
    assert_eq!(display.host.find(&name(focused)), Some(node));
    assert_eq!(display.host.focus(), Some(node));
}

/// The mounted cards in view as their number and their distances from the edge where the strip starts.
fn from_start(display: &Display<Standard>, leftward: bool) -> Vec<(i32, i32, i32)> {
    let shown = display.host.presented().unwrap();
    let nodes = &display.host.view().companion.nodes;
    let mut mounted = 0;
    let mut cards = Vec::new();
    for (&node, m) in nodes {
        let number = m.test_id.as_deref().and_then(|id| id.strip_prefix("card-"));
        let Some(number) = number.and_then(|n| n.parse::<i32>().ok()) else {
            continue;
        };
        mounted += 1;
        if let Some(c) = shown.controls.iter().find(|c| c.node == node) {
            let (left, right) = (c.rect.x, c.rect.x + c.rect.w);
            if left < PORT && right > 0 {
                let place = if leftward { PORT - right } else { left };
                cards.push((number, place, c.rect.w));
            }
        }
    }
    assert!(mounted < 30, "{mounted} cards are mounted");
    cards.sort_unstable();
    cards
}

#[test]
fn a_strip_from_the_right_mirrors_one_from_the_left() {
    let run = |mut leftward: bool| {
        // The start edge keeps 20 points clear and the end edge 6, and a card 5 and 3 more.
        let (start, end) = if leftward {
            ("right", "left")
        } else {
            ("left", "right")
        };
        let source = STRIP
            .replace("width=390:", "width=390 direction=(leftward ? \"rtl\" : \"ltr\"):")
            .replace(
                "  action add:",
                &format!(
                    r#"  state leftward = {leftward}
  action turn:
    leftward = !leftward
  action seek:
    scrollIntoView("shelf", 700, inline="start")
  action last:
    scrollIntoView("shelf", 700, inline="end")
  action center:
    scrollIntoView("shelf", 700, inline="center")
  action mark:
    scrollIntoView("mark-701", inline="start")
  action add:"#
                ),
            )
            .replace(
                "      list id",
                r#"        button "Turn" press=turn testId="turn"
        button "Seek" press=seek testId="seek"
        button "Last" press=last testId="last"
        button "Center" press=center testId="center"
        button "Mark" press=mark testId="mark"
      list id"#,
            )
            .replace(
                "overflow-x=",
                &format!("scroll-padding-{start}=20 scroll-padding-{end}=6 overflow-x="),
            )
            .replace(
                "flex-shrink=0:\n",
                &format!("flex-shrink=0 scroll-margin-{start}=5 scroll-margin-{end}=3:\n            view id=`mark-${{i - before}}` align-self=\"flex-start\" width=30 height=10\n"),
            );
        let mut display = open(&source);
        let sign = if leftward { -1. } else { 1. };
        let mut seen = vec![from_start(&display, leftward)];
        for by in [60_000., -48., -48., -700., 1e6, -900.] {
            send(&mut display, Input::Pan(200, 100, by * sign));
            seen.push(from_start(&display, leftward));
        }
        assert!(seen[5].last().unwrap().0 == 999, "{:?}", seen[5]);
        let (on, back) = match leftward {
            true => ("ArrowLeft", "ArrowRight"),
            false => ("ArrowRight", "ArrowLeft"),
        };
        let mut at = |display: &mut Display<Standard>, step: &str, leftward| {
            match step {
                "on" => stroke(display, on, false),
                "back" => stroke(display, back, false),
                step => click(display, step),
            }
            seen.push(from_start(display, leftward));
            seen.last().unwrap().clone()
        };
        // The arrows scroll the strip until a button has the focus.
        for step in ["on", "on", "back"] {
            let before = from_start(&display, leftward);
            assert_ne!(at(&mut display, step, leftward), before);
        }
        let place = |cards: &[(i32, i32, i32)]| cards.iter().find(|c| c.0 == 700).unwrap().1;
        assert_eq!(place(&at(&mut display, "seek", leftward)), 20 + 5);
        assert_eq!(
            place(&at(&mut display, "last", leftward)),
            PORT - 6 - 3 - 100
        );
        at(&mut display, "center", leftward);
        at(&mut display, "mark", leftward);
        at(&mut display, "seek", leftward);
        for step in ["add", "widen"] {
            at(&mut display, step, leftward);
        }
        // A change of direction keeps the first visible card where it is from the start edge.
        for _ in 0..2 {
            let before = from_start(&display, leftward)[0];
            leftward = !leftward;
            assert_eq!(at(&mut display, "turn", leftward)[0], before);
        }
        seen
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn a_new_row_in_front_moves_nothing_that_is_being_read() {
    let down = "height=300 estimated-item-height=100";
    let across = r#"display="flex" height=100 estimated-item-width=100"#;
    for (list, sideways) in [(down, false), (across, true)] {
        let mut display = open(&format!(
            r#"component App:
  state before = 0
  action add:
    before = before + 1
  view:
    column width=390:
      button "Add" press=add testId="add"
      list virtualized=true {list}:
        for i in range(1000 + before) key=i - before:
          button testId=`row-${{i - before}}` width=100 height=100 flex-shrink=0:
            text `Row ${{i - before}}`
"#
        ));
        let travel = |display: &mut Display<Standard>, by: f32| {
            let input = match sideways {
                true => Input::Pan(50, 100, by),
                false => Input::Wheel(50, 100, by),
            };
            send(display, input);
        };
        travel(&mut display, 5030.);
        let read = middle(&display, "row-51");
        click(&mut display, "add");
        assert_eq!(middle(&display, "row-51"), read, "{list}");
        // A list at its start shows the new row.
        travel(&mut display, -9000.);
        let start = middle(&display, "row--1");
        click(&mut display, "add");
        assert_eq!(middle(&display, "row--2"), start, "{list}");
    }
}

#[test]
fn a_list_returns_to_its_place_after_a_resize() {
    let across = STRIP.replace("width=390:", r#"width="100%":"#);
    let down = r#"component App:
  view:
    list virtualized=true width="100%" height="100%" estimated-item-height=100:
      for i in range(1000) key=i:
        button testId=`card-${i}` width=100 height=(i % 3 == 0 ? 140 : 100) flex-shrink=0:
          text `Card ${i}`
"#;
    // The start and end of a card on the axis of its list.
    let place = |display: &Display<Standard>, card: &str, sideways: bool| {
        let node = display.host.find(card).unwrap();
        let shown = display.host.presented().unwrap();
        let r = shown.controls.iter().find(|c| c.node == node).unwrap().rect;
        match sideways {
            true => (r.x, r.x + r.w),
            false => (r.y, r.y + r.h),
        }
    };
    // A longer window shows the end of the list, and mounts cards in front that prove longer
    // than estimated.
    for (source, sideways) in [(across.as_str(), true), (down, false)] {
        for back in [0., -300.] {
            let mut display = open(source);
            for by in [200_000., back] {
                let input = match sideways {
                    true => Input::Pan(200, 100, by),
                    false => Input::Wheel(200, 100, by),
                };
                send(&mut display, input);
            }
            let read = place(&display, "card-997", sideways);
            let size = |length| match sideways {
                true => Input::Size(length, 400),
                false => Input::Size(400, length),
            };
            for length in [1200, 800, 1200] {
                send(&mut display, size(length));
            }
            assert_eq!(place(&display, "card-999", sideways).1, 1200);
            send(&mut display, size(400));
            let now = place(&display, "card-997", sideways);
            assert_eq!(now, read, "sideways {sideways}, back {back}");
        }
    }
}

/// Rows of three heights, none of them the estimate.
const LONG: &str = r#"component App:
  action start:
    scrollIntoView("rows", 700, block="start")
  action center:
    scrollIntoView("rows", 700, block="center")
  action end:
    scrollIntoView("rows", 700, block="end")
  action nearest:
    scrollIntoView("rows", 700, block="nearest")
  action last:
    scrollIntoView("rows", 999, block="end")
  view:
    column width=390:
      row:
        button "Start" press=start testId="start"
        button "Center" press=center testId="center"
        button "End" press=end testId="end"
        button "Nearest" press=nearest testId="nearest"
        button "Last" press=last testId="last"
      list id="rows" virtualized=true listStyle="none" height=300 estimated-item-height=40:
        for i in range(1000) key=i:
          button testId=`row-${i}` width="100%" height=(i % 3 == 0 ? 110 : i % 3 == 1 ? 25 : 60) flex-shrink=0:
            text `Row ${i}`
"#;

#[test]
fn a_key_brings_a_row_that_was_never_measured_into_view() {
    // Row 700 is 25 high, in a list of 300.
    for (block, top) in [
        ("start", 0),
        ("center", 137),
        ("end", 275),
        ("nearest", 275),
    ] {
        let mut display = open(LONG);
        assert_eq!(display.host.find("row-700"), None);
        let [_, list, ..] = bounds(&display, "rows");
        click(&mut display, block);
        let (y, _) = within(&display, "row-700", list);
        assert!((y - top).abs() <= 1, "{block}: {y}");
        // From further down, the nearest edge is the top one.
        click(&mut display, "last");
        assert_eq!(within(&display, "row-999", list).1, 300);
        click(&mut display, "nearest");
        assert_eq!(within(&display, "row-700", list).0, 0);
    }
}

#[test]
fn a_key_brings_a_far_card_of_a_strip_into_view() {
    let source = STRIP
        .replace(
            "  action add:",
            "  action seek:\n    scrollIntoView(\"shelf\", 700, inline=\"start\")\n  action add:",
        )
        .replace(
            "      list id",
            "        button \"Seek\" press=seek testId=\"seek\"\n      list id",
        );
    let mut display = open(&source);
    click(&mut display, "seek");
    let (first, _, x) = cards(&display);
    assert_eq!((first, x), (700, 0));
}

#[test]
fn keyed_jumps_use_the_resized_strip_for_percentage_padding() {
    let mut display = open(
        r#"component App:
  action first:
    scrollIntoView("shelf", 700, inline="start")
  action last:
    scrollIntoView("shelf", 700, inline="end")
  view:
    column width="100%":
      row:
        button "First" press=first testId="first"
        button "Last" press=last testId="last"
      list id="shelf" virtualized=true display="flex" height=100 estimated-item-width=106 scroll-padding="0 10%" overflow-x="scroll" overflow-y="hidden":
        for i in range(1000) key=i:
          button testId=`card-${i}` width=100 height=80 margin-left=6 scroll-margin-left=5 scroll-margin-right=3 flex-shrink=0:
            text `Card ${i}`
"#,
    );
    for width in [400, 600, 300] {
        send(&mut display, Input::Size(width, 400));
        let padding = width as i32 / 10;
        for (button, x) in [
            ("first", padding + 5),
            ("last", width as i32 - padding - 3 - 100),
        ] {
            click(&mut display, button);
            let card = display.host.find("card-700").unwrap();
            let frame = display.host.presented().unwrap();
            let shown = frame.controls.iter().find(|c| c.node == card).unwrap();
            assert_eq!(shown.rect.x, x, "{button} at {width}");
        }
    }
}

/// Where a control starts and ends in the port of the list, which is at `list`.
fn within(display: &Display<Standard>, row: &str, list: i32) -> (i32, i32) {
    let node = display.host.find(row).expect("the row is mounted");
    let shown = display.host.presented().unwrap();
    let rect = shown.controls.iter().find(|c| c.node == node).unwrap().rect;
    (rect.y - list, rect.y + rect.h - list)
}

#[test]
fn a_new_last_row_is_shown_by_the_action_that_adds_it() {
    let mut display = open(
        r#"component App:
  state count = 500
  action send:
    let last = count
    count = last + 1
    scrollIntoView("rows", last, block="end")
  view:
    column width=390:
      button "Send" press=send testId="send"
      list id="rows" virtualized=true listStyle="none" height=300 estimated-item-height=40:
        for i in range(count) key=i:
          button testId=`row-${i}` width="100%" height=(i % 3 == 0 ? 110 : 60) flex-shrink=0:
            text `Row ${i}`
"#,
    );
    let [_, list, ..] = bounds(&display, "rows");
    for row in ["row-500", "row-501"] {
        click(&mut display, "send");
        assert_eq!(within(&display, row, list).1, 300, "{row}");
    }
}

#[test]
fn a_key_brings_a_row_of_a_far_section_into_view() {
    let mut display = open(
        r#"component App:
  action go:
    scrollIntoView("rows", "s40-r7", block="start")
  view:
    column width=390:
      button "Go" press=go testId="go"
      list id="rows" virtualized=true listStyle="inset-grouped" height=300 estimated-item-height=600:
        for g in range(60) key=`s${g}`:
          section:
            header:
              text `Group ${g}`
            for r in range(20) key=`s${g}-r${r}`:
              button testId=`s${g}-r${r}` press=go:
                text `Row ${r}`
"#,
    );
    let [_, list, ..] = bounds(&display, "rows");
    click(&mut display, "go");
    let (top, bottom) = within(&display, "s40-r7", list);
    assert!((0..=1).contains(&top) && bottom > 20, "{top} {bottom}");
}

/// `Typed` counts the edits of its own row.
const EDITED: &str = r#"component App:
  state rows: number[] = range(200)
  state editing = -1
  action edit(id: number):
    editing = id
  action add:
    rows = [999].concat(rows)
  action remove:
    rows = rows.filter(n => n != 5)
  view:
    column width=390:
      list virtualized=true listStyle="none" height=240 estimated-item-height=40 KEEP:
        for id in rows key=id:
          Entry(id=id, edit=edit)
      button "Add" press=add testId="add"
      button "Remove" press=remove testId="remove"
component Entry(id: number, edit: action(number)):
  state typed = 0
  action more(value: string):
    typed = typed + 1
    edit(id)
  view:
    row height=40 testId=`row-${id}`:
      input testId=`field-${id}` aria-label=`Field ${id}` width=100 height=30 input=more
      text `Typed ${typed}` testId=`typed-${id}`
"#;

/// Put the focus into the field of row 5 and type.
fn edit(display: &mut Display<Standard>, text: &str) -> u32 {
    let (x, y) = middle(display, "field-5");
    press(display, x, y);
    type_on(display, text)
}

/// Type at the end of the field that has the focus.
fn type_on(display: &mut Display<Standard>, text: &str) -> u32 {
    let active = display.forms().active.expect("a focused field");
    let mut draft = Draft::new(active.face.field, &active.published);
    let end = draft.text().encode_utf16().count();
    let message = display.targets().draft(draft.edit(end..end, text));
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
    display.host.focus().unwrap()
}

fn rows(display: &Display<Standard>) -> usize {
    let nodes = display.host.view().companion.nodes.values();
    let row = |id: &str| id.starts_with("row-");
    nodes
        .filter(|m| m.test_id.as_deref().is_some_and(row))
        .count()
}

#[test]
fn a_kept_row_goes_on_outside_the_port() {
    let mut display = open(&EDITED.replace("KEEP", "keep-mounted=[editing]"));
    let watch = display.targets().watch();
    let field = edit(&mut display, "abc");
    let edited = display.forms().active.unwrap().face.field;
    send(&mut display, Input::Wheel(50, 100, 2200.));
    assert!(display.host.find("row-55").is_some());
    assert_eq!(display.host.find("row-15"), None);
    let shown = display.forms();
    assert_eq!(display.host.focus(), Some(field));
    assert!(shown.mounted.contains(&edited));
    let active = shown.active.unwrap();
    assert_eq!(
        (
            active.face.field,
            active.outer.is_empty(),
            active.clip.is_empty()
        ),
        (edited, true, true),
        "nothing of the field shows"
    );
    assert_eq!(display.host.text("typed-5").unwrap(), "Typed 1");
    type_on(&mut display, "d");
    assert_eq!(display.host.text("typed-5").unwrap(), "Typed 2");
    let revealed = display.forms().active.unwrap();
    assert_eq!(revealed.face.field, edited);
    assert!(!revealed.clip.is_empty(), "typing reveals the field");

    // Rows in front leave the field alone.
    act(&mut display, &watch, "Add");
    assert_eq!(display.host.focus(), Some(field));
    send(&mut display, Input::Wheel(50, 100, -9000.));
    assert_eq!(display.host.find("field-5"), Some(field));
    assert_eq!(display.host.field_text(field), "abcd");
    assert_eq!(display.forms().active.unwrap().face.field, edited);

    // A kept row that the data drops goes, and no other row takes its field or its focus.
    send(&mut display, Input::Wheel(50, 100, 2200.));
    let kept = rows(&display);
    act(&mut display, &watch, "Remove");
    assert_eq!(display.host.find("row-5"), None);
    assert_eq!(rows(&display), kept - 1);
    assert_eq!(display.host.focus(), None);
}

#[test]
fn a_kept_row_beside_its_list_takes_no_press() {
    let short = EDITED.replace("height=240", "height=40");
    let mut display = open(&short.replace("KEEP", "keep-mounted=[8]"));
    assert_eq!(display.host.find("field-7"), None, "row 8 stands apart");
    // The window has room where the row would show below the list.
    let [x, y, w, h] = bounds(&display, "field-8");
    let (x, y) = (x + w / 2, y + h / 2);
    assert!(y < SIZE.1 as i32);
    let empty = pixel(&display, 380, y);
    assert_eq!(
        colours(&display, [0, y - h / 2, 380, h]),
        [(empty, 380 * h as usize)]
    );
    press(&mut display, x, y);
    assert_eq!(display.host.focus(), None);
}

#[test]
fn an_ordinary_row_starts_again() {
    let mut display = open(&EDITED.replace("KEEP", ""));
    edit(&mut display, "abc");
    send(&mut display, Input::Wheel(50, 100, 2200.));
    assert_eq!(display.host.find("row-5"), None);
    assert_eq!(display.host.focus(), None);
    send(&mut display, Input::Wheel(50, 100, -2200.));
    let field = display.host.find("field-5").unwrap();
    assert_eq!(display.host.field_text(field), "");
    assert_eq!(display.host.text("typed-5").unwrap(), "Typed 0");
}

/// Every third message is taller than the estimate.
const CHAT: &str = r#"component App:
  state first = 0
  state last = 500
  state tall = 0
  state more = 0
  state follows = true
  action send:
    last = last + 1
  action older:
    first = first - 20
  action grow:
    tall = 100 - tall
  action clear:
    first = last
  action write:
    more = more + 25
  action hold:
    follows = !follows
  view:
    column width=390:
      row:
        button "Send" press=send testId="send"
        button "Older" press=older testId="older"
        button "Grow" press=grow testId="grow"
        button "Clear" press=clear testId="clear"
        button "Write" press=write testId="write"
        button "Hold" press=hold testId="hold"
      list id="rows" virtualized=true listStyle="none" height=(300 - tall) estimated-item-height=30 END:
        for i in range(last - first) key=i + first:
          button testId=`row-${i + first}` width="100%" height=(((i + first + 900) % 3 == 0 ? 70 : 40) + (i + first == 502 ? more : 0)) flex-shrink=0:
            text `Message ${i + first}`
"#;

const BOTH: &str = r#"scroll-start="end" scrollFollowEnd=true"#;

#[test]
fn a_chat_opens_at_its_newest_message_and_follows_it() {
    let mut display = open(&CHAT.replace("END", BOTH));
    let [_, list, ..] = bounds(&display, "rows");
    // This is the first frame of the window.
    assert_eq!(within(&display, "row-499", list).1, 300);
    assert_eq!(display.host.find("row-400"), None);
    for row in ["row-500", "row-501", "row-502"] {
        click(&mut display, "send");
        assert_eq!(within(&display, row, list).1, 300, "{row}");
    }
    click(&mut display, "older");
    assert_eq!(within(&display, "row-502", list).1, 300);
    for port in [200, 300] {
        click(&mut display, "grow");
        assert_eq!(within(&display, "row-502", list).1, port);
    }
    // The last message grows, as a reply that is still being written does.
    for tall in [65, 90] {
        click(&mut display, "write");
        assert_eq!(within(&display, "row-502", list), (300 - tall, 300));
    }

    // A reader who left the end keeps their place.
    send(&mut display, Input::Wheel(100, list + 50, -400.));
    show(&mut display);
    let place = within(&display, "row-494", list);
    assert!(place.0 >= 0 && place.1 <= 300, "{place:?}");
    for button in ["send", "older", "send"] {
        click(&mut display, button);
        assert_eq!(within(&display, "row-494", list), place, "{button}");
    }

    // The list follows again from its end.
    send(&mut display, Input::Wheel(100, list + 50, 9000.));
    show(&mut display);
    assert_eq!(within(&display, "row-504", list).1, 300);
    click(&mut display, "send");
    assert_eq!(within(&display, "row-505", list).1, 300);

    // An empty chat fills from the top, and follows once it is longer than its box.
    click(&mut display, "clear");
    click(&mut display, "send");
    assert_eq!(within(&display, "row-506", list).0, 0);
    for _ in 0..9 {
        click(&mut display, "send");
    }
    assert_eq!(within(&display, "row-515", list).1, 300);
}

#[test]
fn a_list_can_open_at_its_end_or_follow_it() {
    let mut display = open(&CHAT.replace("END", r#"scroll-start="end""#));
    let [_, list, ..] = bounds(&display, "rows");
    let place = within(&display, "row-499", list);
    assert_eq!(place.1, 300);
    click(&mut display, "send");
    assert_eq!(within(&display, "row-499", list), place);

    let mut display = open(&CHAT.replace("END", "scrollFollowEnd=true"));
    assert_eq!(within(&display, "row-0", list).0, 0);
    click(&mut display, "send");
    assert_eq!(within(&display, "row-0", list).0, 0);
    send(&mut display, Input::Wheel(100, list + 50, 90000.));
    show(&mut display);
    click(&mut display, "send");
    assert_eq!(within(&display, "row-501", list).1, 300);
}

#[test]
fn a_short_list_follows_its_end_once_it_outgrows_its_box() {
    let short = CHAT.replace("last = 500", "last = 1");
    let mut display = open(&short.replace("END", "scrollFollowEnd=true"));
    let [_, list, ..] = bounds(&display, "rows");
    for _ in 0..9 {
        click(&mut display, "send");
    }
    assert_eq!(within(&display, "row-9", list).1, 300);
}

#[test]
fn a_list_follows_its_end_while_an_expression_holds() {
    let end = r#"scroll-start="end" scrollFollowEnd=follows"#;
    let mut display = open(&CHAT.replace("END", end));
    let [_, list, ..] = bounds(&display, "rows");
    click(&mut display, "send");
    let place = within(&display, "row-500", list);
    assert_eq!(place.1, 300);
    click(&mut display, "hold");
    click(&mut display, "send");
    assert_eq!(within(&display, "row-500", list), place);
}

#[test]
fn a_strip_opens_at_its_last_card_and_follows_it() {
    let strip = STRIP
        .replace("1000 + before", "200 + before")
        .replace("i - before", "i")
        .replace("list id", &format!("list {BOTH} id"));
    let mut display = open(&strip);
    let end = |display: &Display<Standard>, card: &str| {
        let node = display.host.find(card).unwrap();
        let shown = display.host.presented().unwrap();
        let card = shown.controls.iter().find(|c| c.node == node).unwrap();
        card.rect.x + card.rect.w
    };
    assert_eq!(end(&display, "card-199"), PORT);
    click(&mut display, "add");
    assert_eq!(end(&display, "card-200"), PORT);
    // A reader who left the end keeps their place.
    let [x, y, ..] = bounds(&display, "shelf");
    send(&mut display, Input::Pan(x + 50, y + 50, -300.));
    show(&mut display);
    let place = cards(&display);
    assert!(end(&display, "card-200") > PORT);
    click(&mut display, "add");
    assert_eq!(cards(&display), place);
}

#[test]
fn a_sideways_scroll_opens_at_its_end_each_time_its_content_outgrows_it() {
    let page = r#"component App:
  state count = 0
  state at = "none"
  action set(n: number):
    count = n
  action look:
    at = (match scrollMetrics("weeks") { case some(m) => `${m.scrollLeft}`, case none => "none" })
  view:
    column width=390:
      row:
        button "None" press=set(0) testId="set-0"
        button "Few" press=set(2) testId="set-2"
        button "Ten" press=set(10) testId="set-10"
        button "More" press=set(12) testId="set-12"
        button "Look" press=look testId="look"
      text at testId="at"
      scroll id="weeks" overflow-x="scroll" overflow-y="hidden" scroll-start="end" direction="DIRECTION" width=300 height=60:
        row:
          for i in range(count) key=i:
            button `Week ${i}` testId=`week-${i}` width=100 height=40 flex-shrink=0
"#;
    // Where week 9 and the port start, and `scrollLeft` with 10 and 12 weeks.
    for (direction, x, left) in [("ltr", 200, ["700", "700"]), ("rtl", 0, ["-700", "-700"])] {
        let mut display = open(&page.replace("DIRECTION", direction));
        let place = |display: &Display<Standard>| {
            let node = display.host.find("week-9").unwrap();
            let shown = display.host.presented().unwrap();
            shown
                .controls
                .iter()
                .find(|c| c.node == node)
                .unwrap()
                .rect
                .x
        };
        let look = |display: &mut Display<Standard>| {
            click(display, "look");
            display.host.text("at").unwrap()
        };
        for few in ["set-0", "set-2"] {
            click(&mut display, few);
            click(&mut display, "set-10");
            assert_eq!(place(&display), x, "{direction}");
            assert_eq!(look(&mut display), left[0]);
            // Later content leaves the reader in place.
            click(&mut display, "set-12");
            assert_eq!(place(&display), x, "{direction}");
            assert_eq!(look(&mut display), left[1]);
        }
    }
}

#[test]
fn an_empty_list_that_follows_its_end_fills_there() {
    let page = CHAT
        .replace("last = 500", "last = 0")
        .replace("last = last + 1", "last = last + 30");
    let mut display = open(&page.replace("END", "scrollFollowEnd=true"));
    let [_, list, ..] = bounds(&display, "rows");
    click(&mut display, "send");
    assert_eq!(within(&display, "row-29", list).1, 300);
    click(&mut display, "clear");
    click(&mut display, "send");
    assert_eq!(within(&display, "row-59", list).1, 300);
}

/// The rows on screen have the estimated height, and those that arrive below them do not.
#[test]
fn a_list_follows_its_end_past_rows_that_it_has_not_shown() {
    let page = r#"component App:
  state count = 100
  action send:
    count = count + 100
  view:
    column width=390:
      button "Send" press=send testId="send"
      list id="rows" virtualized=true listStyle="none" height=300 estimated-item-height=30 scroll-start="end" scrollFollowEnd=true:
        for i in range(count) key=i:
          button `Message ${i}` testId=`row-${i}` width="100%" height=(i < 120 ? 30 : 70) flex-shrink=0
"#;
    let mut display = open(page);
    let [_, list, ..] = bounds(&display, "rows");
    assert_eq!(within(&display, "row-99", list).1, 300);
    click(&mut display, "send");
    assert_eq!(within(&display, "row-199", list).1, 300);
}

#[test]
fn a_sideways_scroll_that_nothing_reads_opens_at_its_end() {
    let page = r#"component App:
  state count = 10
  action set(n: number):
    count = n
  view:
    column width=390:
      row:
        button "Few" press=set(2) testId="few"
        button "Twelve" press=set(12) testId="twelve"
      scroll overflow-x="scroll" overflow-y="hidden" scroll-start="end" direction="DIRECTION" width=300 height=60:
        row:
          for i in range(count) key=i:
            button `Week ${i}` testId=`week-${i}` width=100 height=40 flex-shrink=0
"#;
    for (direction, x) in [("ltr", 200), ("rtl", 0)] {
        let mut display = open(&page.replace("DIRECTION", direction));
        let place = |display: &Display<Standard>, week: &str| {
            let node = display.host.find(week).unwrap();
            let shown = display.host.presented().unwrap();
            let week = shown.controls.iter().find(|c| c.node == node).unwrap();
            week.rect.x
        };
        assert_eq!(place(&display, "week-9"), x, "{direction}");
        // Content that fits and then outgrows the box opens at its new end.
        click(&mut display, "few");
        click(&mut display, "twelve");
        assert_eq!(place(&display, "week-11"), x, "{direction}");
    }
}

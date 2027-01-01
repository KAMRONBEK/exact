//! A virtualized list that scrolls sideways in a real window (LLP 1070 H6).
use super::keyed_tests::{port_of, press};
use super::*;
use crate::desktop::layers::{
    bounds,
    tests::{in_window, labelled, Hand},
};

const PORT: i32 = 390;
const GAP: i32 = 14;

/// Card 40 holds a field. `add` puts a card in front, and `widen` changes the width of every card.
const PAGE: &str = r#"component App
  state before = 0
  state w = 100
  state heard = 0
  action add
    before = before + 1
  action widen
    w = 150
  action start
    scrollIntoView("shelf", 1500, inline="start")
  action center
    scrollIntoView("shelf", 700, inline="center")
  action end
    scrollIntoView("shelf", 1200, inline="end")
  action near
    scrollIntoView("shelf", 1201)
  action offset
    scrollIntoView("shelf", 300, inline="start", offset=-20)
  action enter
    scrollIntoView("shelf", 40, inline="center")
    focus("field")
  action moved(x: number, y: number)
    heard = x
  view
    column width=390
      row
        button "Add" press=add
        button "Widen" press=widen
        button "Start" press=start
        button "Center" press=center
      row
        button "End" press=end
        button "Near" press=near
        button "Offset" press=offset
        button "Enter" press=enter
      text `Heard ${heard}`
      list id="shelf" virtualized=true listStyle="none" display="flex" gap=14 height=(w * 1.3) estimated-item-width=w overflow-x="scroll" overflow-y="hidden" OPTIONS
        for i in range(2000 + before) key=i - before
          view width=w height="100%" scroll-snap-align="start"
            text `Card ${i - before}`
            if i - before == 40
              input value="Field" id="field" aria-label="Field" width=80
"#;

fn page(options: &str) -> exact_plan::Plan {
    contract::compile(&PAGE.replace("OPTIONS", options)).unwrap()
}

/// The page whose strip starts at the right, until `turn`.
fn leftward(options: &str) -> exact_plan::Plan {
    contract::compile(&mirrored(&PAGE.replace("OPTIONS", options))).unwrap()
}

fn mirrored(source: &str) -> String {
    source
        .replace(
            "  action add\n",
            "  state leftward = true\n  action turn\n    leftward = !leftward\n  action add\n",
        )
        .replace(
            "column width=390\n",
            "column width=390 direction=(leftward ? \"rtl\" : \"ltr\")\n      button \"Turn\" press=turn\n",
        )
}

/// Whether the first card of the strip stands at the right edge now.
fn from_right(port: &ScrolledWindow) -> bool {
    port.child().unwrap().direction() == gtk4::TextDirection::Rtl
}

/// The offset of the strip from the edge where it starts, or the one of GTK for such an offset.
fn turned(port: &ScrolledWindow, offset: f64) -> f64 {
    let axis = port.hadjustment();
    if from_right(port) {
        axis.upper() - axis.page_size() - offset
    } else {
        offset
    }
}

fn travelled(port: &ScrolledWindow) -> f64 {
    turned(port, port.hadjustment().value())
}

fn go(port: &ScrolledWindow, offset: f64) {
    port.hadjustment().set_value(turned(port, offset));
}

/// The numbers of the cards that have widgets.
fn built(widget: &Widget) -> Vec<i32> {
    let own = widget.downcast_ref::<gtk4::Label>();
    let number = own.and_then(|l| l.text().strip_prefix("Card ")?.parse().ok());
    let below = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
    let mut all: Vec<_> = number
        .into_iter()
        .chain(below.flat_map(|w| built(&w)))
        .collect();
    all.sort();
    all
}

/// How far a card stands from the edge where the strip starts.
fn place(hand: &Hand, port: &ScrolledWindow, card: i32) -> Option<i32> {
    let label = labelled(port.upcast_ref(), &format!("Card {card}"))?;
    let [x, _, w, _] = bounds(&label, &hand.0)?;
    let [left, _, width, _] = bounds(port.upcast_ref(), &hand.0)?;
    Some(if from_right(port) {
        left + width - x - w
    } else {
        x - left
    })
}

/// Wait until a card rests at a place, with cards of this width all over the strip and few others.
async fn rests(hand: &Hand, port: &ScrolledWindow, card: i32, at: i32, width: i32) {
    let stride = width + GAP;
    let covered = || {
        let cards = built(port.upcast_ref());
        let first = card - (at + GAP).div_euclid(stride);
        let last = (card + (PORT - 1 - at).div_euclid(stride)).min(1999);
        cards.len() < 20
            && (first..=last).all(|n| {
                cards.contains(&n) && place(hand, port, n) == Some(at + (n - card) * stride)
            })
    };
    let mut still = 0;
    for _ in 0..150 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
        still = if covered() { still + 1 } else { 0 };
        if still == 5 {
            return;
        }
    }
    panic!(
        "card {card} is at {:?}, not {at}, among {:?}",
        place(hand, port, card),
        built(port.upcast_ref())
    );
}

async fn use_a_strip(hears: bool) {
    let hand = Hand::opened("Card 0").await;
    let port = port_of(&hand, "Card 0");
    let axis = port.hadjustment();
    let press = |text: &str| press(&hand, text);
    rests(&hand, &port, 0, 0, 100).await;
    assert_eq!(port.height(), 130);
    assert_eq!(axis.upper(), 2000. * 114. - 14., "no gap after the last");
    // A jump of the scroll bar, small steps on, and both ends.
    go(&port, 100_000.);
    // The cards that are built stay in view until the next ones arrive.
    let layer = labelled(port.upcast_ref(), "Card 0").unwrap();
    let layer = layer.ancestor(Layer::static_type()).unwrap();
    let rows = layer.downcast::<Layer>().unwrap().imp().rows.clone();
    let (start, end) = rows.bounds.get().unwrap().bounds;
    let shown = rows.visible(&axis, true);
    assert!(f64::from(start) <= shown && shown + f64::from(PORT) <= f64::from(end));
    rests(&hand, &port, 877, -22, 100).await;
    for step in 1..=12 {
        go(&port, 100_000. + f64::from(step) * 40.);
        glib::timeout_future(std::time::Duration::from_millis(5)).await;
    }
    rests(&hand, &port, 881, -46, 100).await;
    if hears {
        let sign = if from_right(&port) { "-" } else { "" };
        hand.shows(&format!("Heard {sign}100480")).await;
    }
    go(&port, axis.upper());
    rests(&hand, &port, 1999, PORT - 100, 100).await;
    go(&port, 0.);
    rests(&hand, &port, 0, 0, 100).await;
    press("Start");
    rests(&hand, &port, 1500, 0, 100).await;
    press("Center");
    rests(&hand, &port, 700, (PORT - 100) / 2, 100).await;
    press("End");
    rests(&hand, &port, 1200, PORT - 100, 100).await;
    press("Near");
    rests(&hand, &port, 1201, PORT - 100, 100).await;
    press("Offset");
    rests(&hand, &port, 300, 20, 100).await;
    // The field keeps the focus and its place while cards arrive in front and all get wider.
    press("Enter");
    rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
    hand.focused("Field").await;
    let field = gtk4::prelude::GtkWindowExt::focus(&hand.0).unwrap();
    let before = travelled(&port);
    for n in 1..=3 {
        press("Add");
        hand.eventually(|_| travelled(&port) == before + f64::from(n * 114))
            .await;
        rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
    }
    assert_eq!(axis.upper(), 2003. * 114. - 14.);
    assert_eq!(gtk4::prelude::GtkWindowExt::focus(&hand.0), Some(field));
    // The first card in view keeps its place.
    press("Widen");
    let first = 40 - (145 + 99) / 114;
    rests(&hand, &port, first, 145 - (40 - first) * 114, 150).await;
    hand.focused("Field").await;
    assert_eq!(port.height(), 195);
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_builds_the_cards_near_its_port() {
    in_window(
        "scroll::strip_tests::seeded_a_strip_builds_the_cards_near_its_port",
        page(""),
        use_a_strip(false),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_tells_a_scroll_action_how_far_it_moved() {
    in_window(
        "scroll::strip_tests::seeded_a_strip_tells_a_scroll_action_how_far_it_moved",
        page("scroll=moved"),
        use_a_strip(true),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_strip_from_the_right_mirrors_one_from_the_left() {
    in_window(
        "scroll::strip_tests::a_strip_from_the_right_mirrors_one_from_the_left",
        leftward(""),
        use_a_strip(false),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_strip_from_the_right_tells_a_scroll_action_how_far_it_moved() {
    in_window(
        "scroll::strip_tests::a_strip_from_the_right_tells_a_scroll_action_how_far_it_moved",
        leftward("scroll=moved"),
        use_a_strip(true),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_change_of_direction_keeps_the_first_card_in_view() {
    in_window(
        "scroll::strip_tests::a_change_of_direction_keeps_the_first_card_in_view",
        leftward(""),
        async {
            let hand = Hand::opened("Card 0").await;
            let port = port_of(&hand, "Card 0");
            rests(&hand, &port, 0, 0, 100).await;
            go(&port, 100_000.);
            rests(&hand, &port, 877, -22, 100).await;
            for right in [false, true] {
                press(&hand, "Turn");
                hand.eventually(|_| from_right(&port) == right).await;
                rests(&hand, &port, 877, -22, 100).await;
            }
            // The first cards take their new width in the other direction too.
            press(&hand, "Turn");
            press(&hand, "Widen");
            hand.eventually(|_| !from_right(&port)).await;
            rests(&hand, &port, 877, -22, 150).await;
            hand.0.close();
        },
    );
}

/// One press turns the strip, puts a card in front and widens every card.
fn turn_and_widen(options: &str, name: &str) {
    let source = mirrored(&PAGE.replace("OPTIONS", options)).replace(
        "  action widen\n",
        "  action widen\n    leftward = !leftward\n    before = before + 1\n",
    );
    in_window(name, contract::compile(&source).unwrap(), async {
        let hand = Hand::opened("Card 0").await;
        let port = port_of(&hand, "Card 0");
        rests(&hand, &port, 0, 0, 100).await;
        go(&port, 877. * 114.);
        rests(&hand, &port, 877, 0, 100).await;
        press(&hand, "Widen");
        hand.eventually(|_| !from_right(&port)).await;
        rests(&hand, &port, 877, 0, 150).await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_turn_with_new_cards_keeps_the_first_card_in_view() {
    turn_and_widen(
        "",
        "scroll::strip_tests::a_turn_with_new_cards_keeps_the_first_card_in_view",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_turn_with_new_cards_keeps_the_card_that_a_strip_snapped_to() {
    turn_and_widen(
        r#"scroll-snap-type="x mandatory""#,
        "scroll::strip_tests::a_turn_with_new_cards_keeps_the_card_that_a_strip_snapped_to",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_reveal_keeps_the_padding_of_the_strip_and_the_margin_of_the_card_clear() {
    // Chromium puts the cards at the same places.
    let source = PAGE
        .replace(
            "OPTIONS",
            "scroll-padding-left=20 scroll-padding-right=6 scroll=moved",
        )
        .replace(
            "scroll-snap-align",
            "scroll-margin-left=5 scroll-margin-right=3 scroll-snap-align",
        );
    in_window(
        "scroll::strip_tests::a_reveal_keeps_the_padding_of_the_strip_and_the_margin_of_the_card_clear",
        contract::compile(&mirrored(&source)).unwrap(),
        async {
            let hand = Hand::opened("Card 0").await;
            let port = port_of(&hand, "Card 0");
            rests(&hand, &port, 0, 0, 100).await;
            for right in [true, false] {
                let (start, end) = if right { (9, 25) } else { (25, 9) };
                press(&hand, "Start");
                rests(&hand, &port, 1500, start, 100).await;
                press(&hand, "Center");
                rests(&hand, &port, 700, (start + PORT - 100 - end) / 2, 100).await;
                press(&hand, "End");
                rests(&hand, &port, 1200, PORT - 100 - end, 100).await;
                // An offset counts from the card itself.
                press(&hand, "Offset");
                rests(&hand, &port, 300, 20, 100).await;
                press(&hand, "Turn");
                hand.eventually(|_| from_right(&port) != right).await;
            }
            hand.0.close();
        },
    );
}

async fn stop_at_cards() {
    let hand = Hand::opened("Card 0").await;
    let port = port_of(&hand, "Card 0");
    rests(&hand, &port, 0, 0, 100).await;
    for (to, card) in [(100_000., 877), (100_100., 878), (50., 0)] {
        go(&port, to);
        rests(&hand, &port, card, 0, 100).await;
    }
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_snapping_strip_stops_at_a_card_that_was_not_built() {
    in_window(
        "scroll::strip_tests::seeded_a_snapping_strip_stops_at_a_card_that_was_not_built",
        page(r#"scroll-snap-type="x mandatory""#),
        stop_at_cards(),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_snapping_strip_from_the_right_stops_at_a_card_that_was_not_built() {
    in_window(
        "scroll::strip_tests::a_snapping_strip_from_the_right_stops_at_a_card_that_was_not_built",
        leftward(r#"scroll-snap-type="x mandatory""#),
        stop_at_cards(),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pager_builds_the_pages_near_its_port() {
    let source = PAGE
        .replace("OPTIONS", r#"scroll-snap-type="x mandatory""#)
        .replace("view width=w height", r#"view width="100%" height"#);
    in_window(
        "scroll::strip_tests::seeded_a_pager_builds_the_pages_near_its_port",
        contract::compile(&source).unwrap(),
        async {
            let hand = Hand::opened("Card 0").await;
            let port = port_of(&hand, "Card 0");
            rests(&hand, &port, 0, 0, PORT).await;
            press(&hand, "Start");
            rests(&hand, &port, 1500, 0, PORT).await;
            let axis = port.hadjustment();
            axis.set_value(axis.value() + 250.);
            rests(&hand, &port, 1501, 0, PORT).await;
            hand.0.close();
        },
    );
}

/// A wheel, a fling and `scrollBy` over full-width pages.
fn swipe_a_pager(stop: &'static str, right: bool, name: &'static str) {
    let by = if right { -1200 } else { 1200 };
    let source = PAGE
        .replace("OPTIONS", r#"scroll-snap-type="x mandatory""#)
        .replace("view width=w height", r#"view width="100%" height"#)
        .replace(
            r#"scroll-snap-align="start""#,
            &format!(r#"scroll-snap-align="start" scroll-snap-stop="{stop}""#),
        )
        .replace(
            r#"scrollIntoView("shelf", 700, inline="center")"#,
            &format!(r#"scrollBy("shelf", {by}, 0)"#),
        );
    let source = if right { mirrored(&source) } else { source };
    let always = stop == "always";
    // Button 7 turns the wheel to the right, about 53 pixels each time, and button 6 to the left.
    let (on, off, way) = if right {
        ("6", "7", -1.)
    } else {
        ("7", "6", 1.)
    };
    in_window(name, contract::compile(&source).unwrap(), async move {
        let hand = Hand::opened("Card 0").await;
        let port = port_of(&hand, "Card 0");
        rests(&hand, &port, 0, 0, PORT).await;
        let wheel = ["click", "--repeat", "30", "--delay", "8", on];
        hand.over(port.upcast_ref(), 0.5, &wheel).await;
        let axis = port.hadjustment();
        if always {
            rests(&hand, &port, 1, 0, PORT).await;
        } else {
            glib::timeout_future(std::time::Duration::from_millis(600)).await;
            let at = travelled(&port);
            assert!(at >= f64::from(3 * PORT), "{at}");
        }
        if always {
            // A turn back before the pause is a swipe of its own, from the card that it leaves.
            let resting = axis.value();
            glib::timeout_future(2 * crate::snap::QUIET).await;
            let there = ["click", "--repeat", "10", "--delay", "8", on];
            let back = ["click", "--repeat", "12", "--delay", "8", off];
            hand.over(port.upcast_ref(), 0.5, &[&there[..], &back[..]].concat())
                .await;
            rests(&hand, &port, 1, 0, PORT).await;
            assert_eq!(axis.value(), resting);
        }
        // A turn that ends in momentum, which GTK runs from a speed in turns per second.
        let resting = || {
            let mut cards = built(port.upcast_ref()).into_iter();
            cards.find(|card| place(&hand, &port, *card) == Some(0))
        };
        let from = resting().unwrap();
        // The next turn starts another swipe.
        glib::timeout_future(2 * crate::snap::QUIET).await;
        hand.over(port.upcast_ref(), 0.5, &["click", on]).await;
        let controllers = port.observe_controllers();
        let wheels = controllers.iter::<glib::Object>().flatten();
        let wheel = wheels
            .filter_map(|c| c.downcast::<gtk4::EventControllerScroll>().ok())
            .next()
            .unwrap();
        wheel.emit_by_name::<()>("decelerate", &[&(way * 100f64), &0f64]);
        let (mut last, mut still) = (f64::NAN, 0);
        while still < 15 {
            glib::timeout_future(std::time::Duration::from_millis(20)).await;
            still = if axis.value() == last { still + 1 } else { 0 };
            last = axis.value();
        }
        let page = resting().unwrap();
        if always {
            assert_eq!(page, from + 1);
        } else {
            assert!(page > from + 1, "{from} to {page}");
        }
        rests(&hand, &port, page, 0, PORT).await;
        press(&hand, "Center");
        rests(&hand, &port, page + if always { 1 } else { 3 }, 0, PORT).await;
        // A reveal goes where the app says, past the pages between.
        press(&hand, "Start");
        rests(&hand, &port, 1500, 0, PORT).await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_swipe_ends_at_the_first_page_that_stops_it() {
    swipe_a_pager(
        "always",
        false,
        "scroll::strip_tests::a_swipe_ends_at_the_first_page_that_stops_it",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_swipe_from_the_right_ends_at_the_first_page_that_stops_it() {
    swipe_a_pager(
        "always",
        true,
        "scroll::strip_tests::a_swipe_from_the_right_ends_at_the_first_page_that_stops_it",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_swipe_passes_pages_that_do_not_stop_it() {
    swipe_a_pager(
        "normal",
        false,
        "scroll::strip_tests::a_swipe_passes_pages_that_do_not_stop_it",
    );
}

async fn keep_a_card() {
    let hand = Hand::opened("Card 0").await;
    let port = port_of(&hand, "Card 0");
    rests(&hand, &port, 0, 0, 100).await;
    press(&hand, "Enter");
    rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
    hand.focused("Field").await;
    let field = gtk4::prelude::GtkWindowExt::focus(&hand.0);
    press(&hand, "Start");
    rests(&hand, &port, 1500, 0, 100).await;
    assert!(built(port.upcast_ref()).contains(&40));
    assert_eq!(gtk4::prelude::GtkWindowExt::focus(&hand.0), field);

    // Until the worker supplies the new cards, the strip must still show built cards.
    let card = labelled(port.upcast_ref(), "Card 1500").unwrap();
    let layer = card.ancestor(Layer::static_type()).unwrap();
    let rows = layer.downcast::<Layer>().unwrap().imp().rows.clone();
    let axis = port.hadjustment();
    let stride = f64::from(100 + GAP);
    go(&port, 36. * stride);
    let shown = turned(&port, rows.visible(&axis, true));
    assert!(
        (1480. * stride..=1500. * stride).contains(&shown),
        "{shown}"
    );
    rests(&hand, &port, 36, 0, 100).await;

    // The field now lies just beyond the end of the strip, inside the window.
    let field_widget = field.as_ref().unwrap();
    let [x, y, w, h] = bounds(field_widget, &hand.0).unwrap();
    let (x, y) = (x + w / 2, y + h / 2);
    let [left, ..] = bounds(port.upcast_ref(), &hand.0).unwrap();
    assert!(!(left..left + PORT).contains(&x) && (0..hand.0.width()).contains(&x));
    let hit = hand
        .0
        .pick(x.into(), y.into(), gtk4::PickFlags::DEFAULT)
        .unwrap();
    assert!(!hit.is_ancestor(&port), "{hit:?}");

    press(&hand, "Enter");
    rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
    assert_eq!(gtk4::prelude::GtkWindowExt::focus(&hand.0), field);
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_keeps_the_card_that_it_names() {
    in_window(
        "scroll::strip_tests::seeded_a_strip_keeps_the_card_that_it_names",
        page("keep-mounted=[40]"),
        keep_a_card(),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_strip_from_the_right_keeps_the_card_that_it_names() {
    // The strip stands at the right of the window, with room for the field at its left.
    let source = PAGE.replace("OPTIONS", "keep-mounted=[40]").replace(
        "  view\n",
        "  view\n   row direction=\"ltr\"\n    box width=200 height=10 flex-shrink=0\n",
    );
    in_window(
        "scroll::strip_tests::a_strip_from_the_right_keeps_the_card_that_it_names",
        contract::compile(&mirrored(&source)).unwrap(),
        keep_a_card(),
    );
}

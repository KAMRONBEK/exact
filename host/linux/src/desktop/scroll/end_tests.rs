//! Lists and sideways scrolls that open at their end, in a real window (LLP 1172.002.001).
use super::keyed_tests::{port_of, press, rests};
use super::*;
use crate::desktop::layers::{
    bounds,
    tests::{alone, in_window, labelled, Hand},
};

const PORT: i32 = 300;

/// Every third message is taller than the estimate.
const CHAT: &str = r#"component App
  state first = 0
  state last = 500
  state tall = 0
  state heard = 0
  state more = 0
  action moved(x: number, y: number)
    heard = heard + 1
  action send
    last = last + 1
  action older
    first = first - 20
  action grow
    tall = 90
  action write
    more = more + 25
  action clear
    first = last
  action jump
    scrollIntoView("chat", 250, block="start")
  view
    column width=300
      row
        button "Send" press=send
        button "Older" press=older
        button "Grow" press=grow
        button "Clear" press=clear
        button "Write" press=write
        button "Jump" press=jump
      text `Heard ${heard}`
      list id="chat" virtualized=true listStyle="none" height=(300 - tall) estimated-item-height=30 OPTIONS
        for i in range(last - first) key=i + first
          row height=(((i + first + 900) % 3 == 0 ? 70 : 40) + (i + first == 505 ? more : 0))
            text `Message ${i + first}`
"#;

const BOTH: &str = r#"scroll-start="end" scrollFollowEnd=true"#;

fn chat(options: &str) -> exact_plan::Plan {
    contract::compile(&CHAT.replace("OPTIONS", options)).unwrap()
}

fn height(message: i32) -> i32 {
    match (message + 900) % 3 {
        0 => 70,
        _ => 40,
    }
}

fn scroller_of(window: &Window, text: &str) -> Option<ScrolledWindow> {
    let row = labelled(window.upcast_ref(), text)?;
    let port = row.ancestor(ScrolledWindow::static_type())?;
    port.downcast().ok()
}

/// How far the reader is from each edge, in each frame that shows the scroller around `text`.
async fn frames_of(text: &'static str, across: bool) -> Rc<RefCell<Vec<[f64; 2]>>> {
    let seen = Rc::<RefCell<Vec<[f64; 2]>>>::default();
    let clock = loop {
        let windows = Window::list_toplevels().into_iter();
        let mut windows = windows.filter_map(|w| w.downcast::<Window>().ok());
        if let Some(found) = windows.find_map(|w| Some((w.downgrade(), w.frame_clock()?))) {
            break found;
        }
        glib::timeout_future(std::time::Duration::from_millis(1)).await;
    };
    let (window, clock) = clock;
    let frames = seen.clone();
    clock.connect_after_paint(move |_| {
        let port = window.upgrade().and_then(|w| scroller_of(&w, text));
        if let Some(port) = port.filter(|port| port.is_mapped() && port.height() > 0) {
            let axis = if across {
                port.hadjustment()
            } else {
                port.vadjustment()
            };
            let end = axis.upper() - axis.page_size();
            frames.borrow_mut().push([axis.value(), end - axis.value()]);
        }
    });
    seen
}

async fn use_a_chat(hears: bool) {
    let frames = frames_of("Message 499", false).await;
    let hand = Hand::opened("Message 499").await;
    let press = |text: &str| press(&hand, text);
    let port = port_of(&hand, "Message 499");
    let axis = port.vadjustment();
    let at_end = |n: i32, port: i32| port - height(n);
    rests(&hand, &port, "Message 499", at_end(499, PORT)).await;
    hand.eventually(|_| !frames.borrow().is_empty()).await;
    {
        let frames = frames.borrow();
        assert!(frames.iter().all(|left| left[1] == 0.), "{frames:?}");
    }
    assert!(axis.value() > 14_000.);
    assert!(labelled(port.upcast_ref(), "Message 400").is_none());
    // New rows, one at a time and several in a turn, stay in view.
    for n in 500..503 {
        press("Send");
        hand.shows(&format!("Message {n}")).await;
        rests(&hand, &port, &format!("Message {n}"), at_end(n, PORT)).await;
    }
    if hears {
        // As in a browser, the action runs once for the opening and once for each move.
        hand.shows("Heard 4").await;
    }
    for _ in 0..3 {
        press("Send");
    }
    rests(&hand, &port, "Message 505", at_end(505, PORT)).await;
    // So do older rows in front, and a shorter box.
    press("Older");
    rests(&hand, &port, "Message 505", at_end(505, PORT)).await;
    press("Grow");
    rests(&hand, &port, "Message 505", at_end(505, PORT - 90)).await;
    // The last message grows, as a reply that is still being written does.
    for tall in [65, 90] {
        press("Write");
        rests(&hand, &port, "Message 505", PORT - 90 - tall).await;
    }
    // A reader who left the end keeps their place.
    axis.set_value(axis.value() - 400.);
    hand.eventually(|w| labelled(w.upcast_ref(), "Message 495").is_some())
        .await;
    glib::timeout_future(std::time::Duration::from_millis(200)).await;
    let list = bounds(port.upcast_ref(), &hand.0).unwrap()[1];
    let label = labelled(port.upcast_ref(), "Message 495").unwrap();
    let place = bounds(&label, &hand.0).unwrap()[1] - list;
    let upper = axis.upper();
    press("Send");
    hand.eventually(|_| axis.upper() > upper).await;
    rests(&hand, &port, "Message 495", place).await;
    press("Older");
    rests(&hand, &port, "Message 495", place).await;
    press("Send");
    rests(&hand, &port, "Message 495", place).await;
    // Back at the end, the list follows again.
    axis.set_value(axis.upper());
    rests(&hand, &port, "Message 507", at_end(507, PORT - 90)).await;
    press("Send");
    hand.shows("Message 508").await;
    rests(&hand, &port, "Message 508", at_end(508, PORT - 90)).await;
    // A command leaves the end too.
    press("Jump");
    rests(&hand, &port, "Message 250", 0).await;
    press("Send");
    rests(&hand, &port, "Message 250", 0).await;
    // An empty chat fills, and follows once it is longer than its box.
    press("Clear");
    hand.eventually(|w| labelled(w.upcast_ref(), "Message 250").is_none())
        .await;
    for _ in 0..9 {
        press("Send");
    }
    hand.shows("Message 518").await;
    let port = port_of(&hand, "Message 518");
    rests(&hand, &port, "Message 518", at_end(518, PORT - 90)).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_chat_opens_at_its_end_and_follows_it() {
    in_window(
        "scroll::end_tests::seeded_a_chat_opens_at_its_end_and_follows_it",
        chat(BOTH),
        use_a_chat(false),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_chat_with_a_scroll_action_opens_at_its_end_and_follows_it() {
    in_window(
        "scroll::end_tests::seeded_a_chat_with_a_scroll_action_opens_at_its_end_and_follows_it",
        chat(&format!("{BOTH} scroll=moved")),
        use_a_chat(true),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_each_word_works_alone() {
    let two = CHAT.replace("OPTIONS", r#"scroll-start="end""#)
        + r#"      list id="log" virtualized=true listStyle="none" height=120 estimated-item-height=30 scrollFollowEnd=true
        for i in range(last - first) key=i + first
          row height=40
            text `Line ${i + first}`
"#;
    in_window(
        "scroll::end_tests::seeded_each_word_works_alone",
        contract::compile(&two).unwrap(),
        async {
            let hand = Hand::opened("Message 499").await;
            let chat = port_of(&hand, "Message 499");
            let log = port_of(&hand, "Line 0");
            rests(&hand, &chat, "Message 499", PORT - height(499)).await;
            rests(&hand, &log, "Line 0", 0).await;
            // The chat opened at its end and does not follow it. The log starts at its start.
            let upper = log.vadjustment().upper();
            press(&hand, "Send");
            hand.eventually(|_| log.vadjustment().upper() > upper).await;
            rests(&hand, &chat, "Message 499", PORT - height(499)).await;
            rests(&hand, &log, "Line 0", 0).await;
            // Once at its end, the log follows it.
            log.vadjustment().set_value(log.vadjustment().upper());
            rests(&hand, &log, "Line 500", 80).await;
            press(&hand, "Send");
            hand.shows("Line 501").await;
            rests(&hand, &log, "Line 501", 80).await;
            rests(&hand, &chat, "Message 499", PORT - height(499)).await;
            hand.0.close();
        },
    );
}

/// How far `text` ends from the right edge of its scroller, or starts from the left edge.
fn gaps(hand: &Hand, port: &ScrolledWindow, text: &str) -> Option<[i32; 2]> {
    let [x, _, w, _] = bounds(&labelled(port.upcast_ref(), text)?, &hand.0)?;
    let [left, _, width, _] = bounds(port.upcast_ref(), &hand.0)?;
    Some([x - left, left + width - x - w])
}

fn open_a_strip_at_its_end(direction: &str, name: &str) {
    let page = r#"component App
  state count = 500
  action add
    count = count + 1
  view
    column width=300 direction="DIRECTION"
      button "Add" press=add
      list id="shelf" virtualized=true listStyle="none" display="flex" gap=10 height=60 estimated-item-width=70 overflow-x="scroll" overflow-y="hidden" scroll-start="end" scrollFollowEnd=true
        for i in range(count) key=i
          text `Card ${i}` width=90
"#;
    let leftward = direction == "rtl";
    let edge = usize::from(!leftward);
    in_window(
        name,
        contract::compile(&page.replace("DIRECTION", direction)).unwrap(),
        async move {
            let frames = frames_of("Card 499", true).await;
            let hand = Hand::opened("Card 499").await;
            let port = port_of(&hand, "Card 499");
            let last = |n: i32| {
                let (hand, port) = (&hand, &port);
                let at = if leftward { [0, 210] } else { [210, 0] };
                async move {
                    let card = format!("Card {n}");
                    hand.eventually(|_| gaps(hand, port, &card) == Some(at))
                        .await
                }
            };
            last(499).await;
            hand.eventually(|_| !frames.borrow().is_empty()).await;
            {
                let frames = frames.borrow();
                assert!(frames.iter().all(|left| left[edge] == 0.));
            }
            press(&hand, "Add");
            hand.shows("Card 500").await;
            last(500).await;
            // A reader who has left the end stays at the same card.
            let axis = port.hadjustment();
            let most = || axis.upper() - axis.page_size();
            axis.set_value(if leftward { 250. } else { most() - 250. });
            let at = Some(if leftward { [50, 160] } else { [160, 50] });
            let there = |_: &Window| gaps(&hand, &port, "Card 497") == at;
            hand.eventually(there).await;
            let before = most();
            press(&hand, "Add");
            hand.eventually(|_| most() > before).await;
            glib::timeout_future(std::time::Duration::from_millis(200)).await;
            hand.eventually(there).await;
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_opens_at_its_last_card_and_follows_it() {
    open_a_strip_at_its_end(
        "ltr",
        "scroll::end_tests::seeded_a_strip_opens_at_its_last_card_and_follows_it",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_strip_from_the_right_opens_at_its_last_card_and_follows_it() {
    open_a_strip_at_its_end(
        "rtl",
        "scroll::end_tests::a_strip_from_the_right_opens_at_its_last_card_and_follows_it",
    );
}

/// The chart gets its weeks later, loses them and gets them back.
async fn use_a_chart(leftward: bool) {
    let hand = Hand::opened("Top").await;
    let frames = frames_of("Week 9", true).await;
    press(&hand, "Fill");
    hand.shows("Week 9").await;
    let port = port_of(&hand, "Week 9");
    let axis = port.hadjustment();
    let edge = usize::from(!leftward);
    let at_edge = |text: &'static str| {
        let (hand, port) = (&hand, &port);
        async move {
            hand.eventually(|_| gaps(hand, port, text).is_some_and(|gaps| gaps[edge] == 0))
                .await
        }
    };
    at_edge("Week 9").await;
    // GTK places the row before it paints the frame.
    hand.eventually(|_| !frames.borrow().is_empty()).await;
    assert_eq!(frames.borrow()[0][edge], 0.);
    // Later content leaves the reader in place.
    press(&hand, "More");
    hand.eventually(|_| axis.upper() == 1200.).await;
    at_edge("Week 9").await;
    press(&hand, "Metrics");
    let left = if leftward { -700 } else { 700 };
    hand.shows(&format!("At {left}")).await;
    // Content that fits and then outgrows the box again opens at the end again.
    press(&hand, "Few");
    hand.eventually(|_| axis.upper() == 300.).await;
    press(&hand, "Fill");
    at_edge("Week 9").await;
    hand.0.close();
}

fn chart(direction: &str) -> exact_plan::Plan {
    let page = r#"component App
  state count = 0
  state at = -1
  action fill
    count = 10
  action few
    count = 2
  action more
    count = 12
  action metrics
    at = (match scrollMetrics("chart") { case some(m) => m.scrollLeft, case none => -2 })
  view
    column width=300
      text "Top"
      row
        button "Fill" press=fill
        button "Few" press=few
        button "More" press=more
        button "Metrics" press=metrics
      text `At ${at}`
      scroll id="chart" overflow-x="scroll" overflow-y="hidden" scroll-start="end" width=300 height=60 direction="DIRECTION"
        row
          for i in range(count) key=i
            text `Week ${i}` width=100 flex-shrink=0
"#;
    contract::compile(&page.replace("DIRECTION", direction)).unwrap()
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_sideways_scroll_opens_at_its_end() {
    in_window(
        "scroll::end_tests::seeded_a_sideways_scroll_opens_at_its_end",
        chart("ltr"),
        use_a_chart(false),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_leftward_scroll_opens_at_its_left_edge() {
    in_window(
        "scroll::end_tests::seeded_a_leftward_scroll_opens_at_its_left_edge",
        chart("rtl"),
        use_a_chart(true),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_empty_list_that_follows_its_end_fills_there() {
    let page = r#"component App
  state count = 0
  action fill
    count = 30
  action clear
    count = 0
  view
    column width=300
      row
        button "Fill" press=fill
        button "Clear" press=clear
      list id="log" virtualized=true listStyle="none" height=120 estimated-item-height=30 scrollFollowEnd=true
        for i in range(count) key=i
          row height=40
            text `Line ${i}`
"#;
    in_window(
        "scroll::end_tests::seeded_an_empty_list_that_follows_its_end_fills_there",
        contract::compile(page).unwrap(),
        async {
            let hand = Hand::opened("Fill").await;
            for _ in 0..2 {
                press(&hand, "Fill");
                hand.shows("Line 29").await;
                let port = port_of(&hand, "Line 29");
                rests(&hand, &port, "Line 29", 80).await;
                press(&hand, "Clear");
                hand.eventually(|w| labelled(w.upcast_ref(), "Line 29").is_none())
                    .await;
            }
            hand.0.close();
        },
    );
}

/// A frame that leaves the list as it is must not stop a scroll that has just left the end.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_unrelated_frame_leaves_the_start_of_a_scroll_alone() {
    let page = r#"component App
  state first = 0
  state ticks = 0
  action slide
    first = first + 5
  action tick
    ticks = ticks + 1
  view
    column width=300
      row
        button "Slide" press=slide
        button "Tick" press=tick
      text `Ticks ${ticks}`
      list id="log" virtualized=true listStyle="none" height=120 estimated-item-height=30 scroll-start="end" scrollFollowEnd=true
        for i in range(100) key=i + first
          row height=30
            text `Line ${i + first}`
"#;
    in_window(
        "scroll::end_tests::seeded_an_unrelated_frame_leaves_the_start_of_a_scroll_alone",
        contract::compile(page).unwrap(),
        async {
            let hand = Hand::opened("Line 99").await;
            let port = port_of(&hand, "Line 99");
            rests(&hand, &port, "Line 99", 90).await;
            let axis = port.vadjustment();
            let begun = axis.value() - 0.5;
            axis.set_value(begun);
            press(&hand, "Tick");
            hand.shows("Ticks 1").await;
            assert_eq!(axis.value(), begun);
            // At the end, the list also follows when as many rows leave the start as arrive.
            axis.set_value(axis.upper());
            press(&hand, "Slide");
            hand.shows("Line 104").await;
            rests(&hand, &port, "Line 104", 90).await;
            hand.0.close();
        },
    );
}

/// Nothing in this page reads the offset of a scroll.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_sideways_scroll_that_nothing_reads_opens_at_its_end() {
    let chart = |name: &str, direction: &str| {
        format!(
            r#"      scroll overflow-x="scroll" overflow-y="hidden" scroll-start="end" width=300 height=60 direction="{direction}"
        row
          for i in range(10) key=i
            text `{name} ${{i}}` width=100 flex-shrink=0
"#
        )
    };
    let page = "component App\n  view\n    column width=300\n".to_owned()
        + &chart("Week", "ltr")
        + &chart("Day", "rtl");
    in_window(
        "scroll::end_tests::seeded_a_sideways_scroll_that_nothing_reads_opens_at_its_end",
        contract::compile(&page).unwrap(),
        async {
            let frames = [
                frames_of("Week 9", true).await,
                frames_of("Day 9", true).await,
            ];
            let hand = Hand::opened("Week 9").await;
            for (text, edge) in [("Week 9", 1), ("Day 9", 0)] {
                let port = port_of(&hand, text);
                hand.eventually(|_| gaps(&hand, &port, text).is_some_and(|gaps| gaps[edge] == 0))
                    .await;
                let frames = &frames[1 - edge];
                hand.eventually(|_| !frames.borrow().is_empty()).await;
                let frames = frames.borrow();
                assert!(frames.iter().all(|left| left[edge] == 0.));
            }
            hand.0.close();
        },
    );
}

/// Two frames arrive before GTK measures the strip. The second one has more cards, in front of the
/// reader or behind.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_strip_that_only_follows_its_end_opens_where_it_starts() {
    let page = |extent: i32, shift: f64, leftward: bool, follows: bool| worker::Port {
        extent: (extent, 60),
        hide_bars: false,
        leftward,
        joins_press: false,
        pictured: false,
        quiet: None,
        across: true,
        end: worker::End {
            follows,
            page: 300,
            ..Default::default()
        },
        rows: Some(Box::new(MountedRows {
            bounds: (0, extent),
            shift,
        })),
        program: None,
        snap: Default::default(),
    };
    alone(
        "scroll::end_tests::a_strip_that_only_follows_its_end_opens_where_it_starts",
        async {},
        |_| {
            gtk4::init().unwrap();
            let cases = [(false, true), (true, true), (true, false)];
            let places = cases.map(|(leftward, follows)| {
                [0., 40.].map(|shift| {
                    let (tx, _actions) = std::sync::mpsc::channel();
                    let target = Target {
                        visit: 1,
                        node: 1,
                        generation: 1,
                    };
                    let strip = Scroll::new(target, tx);
                    strip.apply(&page(5000, 0., leftward, follows));
                    strip.apply(&page(6000, shift, leftward, follows));
                    let window = Window::builder().default_width(300).default_height(60);
                    let window = window.child(&strip.window).build();
                    window.present();
                    let axis = strip.window.hadjustment();
                    while axis.page_size() == 0. {
                        glib::MainContext::default().iteration(true);
                    }
                    let most = axis.upper() - axis.page_size();
                    window.destroy();
                    if leftward {
                        most - axis.value()
                    } else {
                        axis.value()
                    }
                })
            });
            assert_eq!(places, [[0., 40.]; 3]);
            while glib::MainContext::default().iteration(false) {}
            Ok(())
        },
    );
}

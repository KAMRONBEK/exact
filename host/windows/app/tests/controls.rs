//! Checkboxes, switches, sliders and padded scrollers (LLP 1271.002 D5, LLP 1172.002 E7).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    tree::{Action, Kind, Watch},
    Display, Held, Input,
};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r##"component App:
  state done = false
  state loud = true
  state level = 25
  state size = "m"
  action check(v: bool):
    done = v
  action turn(v: bool):
    loud = v
  action slide(v: number):
    level = v
  action pick(v: string):
    size = v
  view:
    column gap=8 align-items="start" padding=10:
      input type="checkbox" checked=done change=check aria-label="Done" testId="done"
      input type="checkbox" role="switch" checked=loud change=turn aria-label="Loud" testId="loud"
      input type="range" min=0 max=100 step=5 value=level input=slide aria-label="Level" testId="level"
      input type="checkbox" checked=true disabled=true change=check aria-label="Fixed" testId="fixed"
      select value=size change=pick aria-label="Size" testId="size":
        option "Small" value="s"
        option "Medium" value="m"
        option "Large" value="l" disabled=true
        option "Huge" value="x"
      text size testId="picked"
      progress value=0.25 max=1 aria-label="Quarter" width=200 height=20 testId="quarter"
      progress aria-label="Waiting" width=32 height=32 testId="waiting"
      text `${done} ${loud} ${level}`
"##;
const ACCENT: u32 = 0x0067c0;

#[test]
fn seeded_radio_groups_follow_names_and_report_a_new_value_once() {
    let mut display = open(
        r#"component App:
  state size = "l"
  state changes = 0
  action pick(v: string):
    size = v
    changes = changes + 1
  view:
    column gap=8 align-items="start":
      input type="radio" name="size" value="s" checked=(size == "s") change=pick aria-label="Small" testId="small"
      input type="radio" name="other" checked=true aria-label="Other"
      input type="radio" name="size" value="m" disabled=true change=pick aria-label="Medium"
      label:
        input type="radio" name="size" value="l" checked=(size == "l") change=pick testId="large"
        text "Large" testId="caption"
      text `${size} ${changes}`
"#,
    );
    let watch = read(&mut display);
    let focused = || {
        let tree = watch.tree();
        let radio = tree.items.iter().find(|e| e.focused).unwrap();
        assert_eq!(radio.kind, Kind::Radio);
        assert_ne!(radio.state & exact_scene::state::CHECKED, 0);
        radio.name.clone()
    };
    key(&mut display, "Tab");
    assert_eq!(focused(), "Other");
    key(&mut display, "Tab");
    assert_eq!(focused(), "Large");
    key(&mut display, "ArrowRight");
    assert_eq!(focused(), "Small");
    assert_eq!(said(&watch), "s 1");
    assert_eq!(count(&display, "large", ACCENT), 0);
    key(&mut display, " ");
    assert_eq!(said(&watch), "s 1");
    key(&mut display, "ArrowLeft");
    assert_eq!(said(&watch), "l 2");
    click(&mut display, "small");
    assert_eq!(said(&watch), "s 3");
    assert!(count(&display, "small", ACCENT) > 30);
    let tree = watch.tree();
    let large = tree
        .items
        .iter()
        .find(|e| e.name == "Large" && e.kind == Kind::Radio)
        .unwrap();
    let request = display.targets().act(large.id, Action::Press);
    assert!(display.deliver(request, |frame, _| Ok(frame)).unwrap());
    show(&mut display);
    assert_eq!(said(&watch), "l 4");
    click(&mut display, "small");
    let [x, y, w, h] = bounds(&display, "caption");
    press(&mut display, x + w / 2, y + h / 2);
    assert_eq!(said(&watch), "l 6");
}

fn read(display: &mut Display<Standard>) -> Watch {
    let watch = display.targets().watch();
    send(display, Input::Expose);
    watch
}

fn said(watch: &Watch) -> String {
    let tree = watch.tree();
    let mut all = tree.items.iter().filter(|e| e.kind == Kind::Text);
    all.next_back().unwrap().name.clone()
}

fn key(display: &mut Display<Standard>, name: &'static str) {
    send(display, Input::Stroke(name, Held::default(), false));
    show(display);
}

#[test]
fn radio_group_tracks_a_changed_name_and_skips_the_group_on_tab() {
    let mut display = open(
        r#"component App:
  state picked = ""
  action pick(v: string):
    picked = v
  view:
    column gap=8 align-items="start":
      input type="radio" name="a" value="first" checked=(picked == "first") change=pick aria-label="First"
      input type="radio" name=(picked == "" ? "a" : "b") value="second" checked=(picked == "second") change=pick aria-label="Second"
      input type="radio" name="b" change=pick aria-label="Third"
      text picked
"#,
    );
    let watch = read(&mut display);
    key(&mut display, "Tab");
    key(&mut display, "ArrowDown");
    assert_eq!(said(&watch), "second");
    key(&mut display, "ArrowDown");
    assert_eq!(said(&watch), "on");
    key(&mut display, "Tab");
    key(&mut display, " ");
    assert_eq!(said(&watch), "first");
}

#[test]
fn seeded_a_painted_control_shows_and_changes_its_state() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    assert_eq!(count(&display, "done", ACCENT), 0);
    let on = count(&display, "loud", ACCENT);
    assert!(on > 200, "a switch that is on is filled: {on}");

    click(&mut display, "done");
    click(&mut display, "loud");
    assert_eq!(said(&watch), "true false 25");
    let ticked = count(&display, "done", ACCENT);
    assert!((60..150).contains(&ticked), "a tick covers part: {ticked}");
    assert!(count(&display, "done", 0xffffff) > 5);
    assert_eq!(count(&display, "loud", ACCENT), 0);

    // A quarter of a bar 4 pixels high, and most of a ring.
    let part = count(&display, "quarter", ACCENT);
    assert!((170..=200).contains(&part), "{part} of 200");
    let ring = count(&display, "waiting", ACCENT);
    assert!((60..250).contains(&ring), "{ring} on the ring");

    // A disabled control keeps its state and loses the accent.
    assert_eq!(count(&display, "fixed", ACCENT), 0);
    let [x, y, w, h] = bounds(&display, "fixed");
    press(&mut display, x + w / 2, y + h / 2);
    assert_eq!(said(&watch), "true false 25");
}

/// Only the Mac has a smaller switch in a grouped row.
#[test]
fn a_switch_in_a_grouped_row_is_as_large_as_any_other() {
    let switch = r#"input type="checkbox" switch checked=on change=set"#;
    let source = format!(
        r#"component App:
  state on = true
  action set(v: bool):
    on = v
  view:
    column width=320:
      {switch} aria-label="Alone" align-self="start" testId="alone"
      list listStyle="inset-grouped" height=120:
        section:
          row:
            text "Sound"
            {switch} aria-label="Sound" testId="row"
"#
    );
    let mut display = open(&source);
    let (alone, row) = (bounds(&display, "alone"), bounds(&display, "row"));
    assert_eq!(alone[2..], [38, 22]);
    assert_eq!(row[2..], alone[2..]);
    let on = count(&display, "row", ACCENT);
    assert!(on > 200, "{on}");
    assert_eq!(on, count(&display, "alone", ACCENT));
    click(&mut display, "row");
    assert_eq!(count(&display, "row", ACCENT), 0);
}

#[test]
fn seeded_a_painted_control_follows_the_keyboard() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    key(&mut display, "Tab");
    key(&mut display, " ");
    assert_eq!(said(&watch), "true true 25");
    key(&mut display, "Tab");
    key(&mut display, "Tab");
    key(&mut display, "ArrowRight");
    assert_eq!(said(&watch), "true true 30");
    key(&mut display, "End");
    assert_eq!(said(&watch), "true true 100");
}

#[test]
fn seeded_a_reader_moves_a_slider() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    let slider = |watch: &Watch| {
        let tree = watch.tree();
        let found = tree.items.iter().find(|e| e.kind == Kind::Slider);
        found.expect("a slider").clone()
    };
    let level = slider(&watch);
    assert_eq!(level.name, "Level");
    assert_eq!(level.range, Some([25., 0., 100., 5., 10.]));
    let request = display.targets().act(level.id, Action::Slide(60.));
    assert!(display.deliver(request, |frame, _| Ok(frame)).unwrap());
    show(&mut display);
    assert_eq!(slider(&watch).range.unwrap()[0], 60.);
    assert_eq!(said(&watch), "false true 60");
}

#[test]
fn seeded_only_determinate_progress_has_a_range() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    let tree = watch.tree();
    let progress = |name: &str| {
        tree.items
            .iter()
            .find(|e| e.kind == Kind::Progress && e.name == name)
            .unwrap()
    };
    let [value, min, max, ..] = progress("Quarter").range.unwrap();
    assert_eq!([value, min, max], [25., 0., 100.]);
    assert!(progress("Waiting").range.is_none());
}

#[test]
fn seeded_a_select_opens_and_takes_an_option() {
    let mut display = open(PAGE);
    let watch = read(&mut display);
    let select = |watch: &Watch| {
        let tree = watch.tree();
        let found = tree.items.iter().find(|e| e.kind == Kind::Choice);
        let e = found.unwrap();
        (e.id, e.name.clone(), e.value.clone().unwrap())
    };
    let (id, name, value) = select(&watch);
    assert_eq!((name.as_str(), value.as_str()), ("Size", "Medium"));
    // The options are in the list, not on the page.
    assert!(!watch.tree().items.iter().any(|e| e.name == "Huge"));

    click(&mut display, "size");
    assert_eq!(display.host.take_opened(), Some(id.node));
    assert_eq!(display.host.take_opened(), None);
    let all = display.host.choices(id.node).unwrap();
    assert_eq!((all.options.len(), all.selected), (4, Some(1)));

    // The keys skip a disabled option and stop at the last.
    for _ in 0..2 {
        key(&mut display, "ArrowDown");
        assert_eq!(select(&watch).2, "Huge");
    }
    key(&mut display, " ");
    assert_eq!(display.host.take_opened(), Some(id.node));

    let act = |display: &mut Display<Standard>, action| {
        let message = display.targets().act(id, action);
        display.deliver(message, |frame, _| Ok(frame)).unwrap();
        show(display);
        select(&watch).2
    };
    let choose = |at: usize| Action::Choose(all.options[at].clone());
    assert_eq!(act(&mut display, choose(0)), "Small");
    assert_eq!(act(&mut display, choose(2)), "Small", "disabled");
    let title = |title: &str| Action::Write(title.into());
    assert_eq!(act(&mut display, title("Medium")), "Medium");
    assert_eq!(act(&mut display, title("None")), "Medium");
}

#[test]
fn a_select_with_groups_opens_and_takes_an_option_of_the_second() {
    let mut display = open(
        r#"component App:
  state kind = "basic"
  view:
    column align-items="start":
      select bind=kind aria-label="Type" testId="type":
        optgroup label="Installed":
          option "Basic" value="basic"
        optgroup label="Suggested":
          option value="listening":
            text "Listening"
            text "Audio on front"
          option "Reading" value="reading"
      text kind
"#,
    );
    let watch = read(&mut display);
    let select = |watch: &Watch| {
        let tree = watch.tree();
        let e = tree.items.iter().find(|e| e.kind == Kind::Choice).unwrap();
        (e.id, e.value.clone().unwrap())
    };
    let (id, value) = select(&watch);
    assert_eq!(value, "Basic");
    click(&mut display, "type");
    assert_eq!(display.host.take_opened(), Some(id.node));
    let all = display.host.choices(id.node).unwrap();
    let labels: Vec<_> = all.groups.iter().map(|g| &*g.label).collect();
    assert_eq!(labels, ["Installed", "Suggested"]);
    let choose = Action::Choose(all.options[1].clone());
    let message = display.targets().act(id, choose);
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
    show(&mut display);
    assert_eq!(
        (select(&watch).1.as_str(), &*said(&watch)),
        ("Listening", "listening")
    );
    // The keys walk the options and skip the headings.
    key(&mut display, "ArrowUp");
    assert_eq!(said(&watch), "basic");
    key(&mut display, "End");
    assert_eq!(said(&watch), "reading");
}

#[test]
fn a_setting_title_and_gap_activate_the_painted_checkbox_once() {
    let mut display = open(
        r#"component App:
  state on = false
  view:
    column:
      label width=300 height=50 display="flex" flex-direction="row" gap=120:
        text "Reminders" testId="title"
        input type="checkbox" bind=on testId="box"
      text (on ? "On" : "Off")
"#,
    );
    let watch = read(&mut display);
    let [x, y, w, h] = bounds(&display, "title");
    press(&mut display, x + w / 2, y + h / 2);
    assert_eq!(said(&watch), "On");
    let [left, _, _, _] = bounds(&display, "box");
    assert!(left > x + w);
    press(&mut display, (x + w + left) / 2, y + h / 2);
    assert_eq!(said(&watch), "Off");
    click(&mut display, "box");
    assert_eq!(said(&watch), "On");
}

#[test]
fn seeded_padding_shortens_the_reach_of_a_snap_position() {
    let mut display = open(
        r##"component App:
  view:
    scroll width=200 height=200 scroll-snap-type="y proximity" scroll-padding-top=60:
      column width=200:
        for n in range(4) key=n:
          column width=200 height=200 flex-shrink=0:
            box width=200 height=10 scroll-snap-align="start"
"##,
    );
    // The last position is 540. A third of the 140 pixels under the padding reaches 46 away.
    for (name, offset) in [("End", 600.), ("ArrowUp", 540.), ("ArrowUp", 493.)] {
        send(&mut display, Input::Stroke(name, Held::default(), false));
        let shown = display.host.presented().unwrap();
        assert_eq!(shown.scrollers[0].offset, offset, "{name}");
    }
}

const TURNING: &str = r##"component App:
  state rtl = false
  state level = 25
  state size = "m"
  action turn:
    rtl = !rtl
  action slide(v: number):
    level = v
  action pick(v: string):
    size = v
  view:
    column width=300 gap=8 padding=10:
      button "Turn" press=turn testId="turn"
      column gap=8 align-items="start" direction=(rtl ? "rtl" : "ltr"):
        input type="range" min=0 max=100 step=5 value=level input=slide aria-label="Level" width=224 height=28 testId="level"
        progress value=0.25 max=1 aria-label="Quarter" width=200 height=20 testId="quarter"
        input type="checkbox" role="switch" checked=true aria-label="Loud" testId="loud"
        input type="checkbox" role="switch" checked=true disabled=true aria-label="Fixed" testId="fixed"
        input type="checkbox" checked=true aria-label="Done" testId="done"
        select value=size change=pick aria-label="Size" width=120 height=32 testId="size":
          option "Small" value="s"
          option "Medium" value="m"
      text `${level}`
"##;

#[test]
fn controls_in_right_to_left_text_are_drawn_from_the_right() {
    let mut display = open(TURNING);
    let part = |display: &Display<Standard>, name: &str, from: i32, to: i32| {
        let [x, y, w, h] = bounds(display, name);
        let to = if to == 0 { w } else { to };
        let row = |y| (x + from..x + to).map(move |x| (x, y));
        let rows = (y..y + h).map(|y| row(y).map(|(x, y)| pixel(display, x, y)).collect());
        rows.collect::<Vec<Vec<u32>>>()
    };
    let turned = |mut rows: Vec<Vec<u32>>| {
        rows.iter_mut().for_each(|row| row.reverse());
        rows
    };
    let whole = ["level", "quarter", "loud", "fixed"];
    let left = whole.map(|name| part(&display, name, 0, 0));
    let tick = part(&display, "done", 0, 0);
    let (arrow, words) = (
        part(&display, "size", 100, 120),
        part(&display, "size", 0, 100),
    );
    for _ in 0..2 {
        click(&mut display, "turn");
        for (name, left) in whole.iter().zip(&left) {
            let shown = part(&display, name, 0, 0);
            assert!(shown != *left && shown == turned(left.clone()), "{name}");
        }
        assert!(
            part(&display, "done", 0, 0) == tick,
            "a tick keeps its shape"
        );
        assert!(part(&display, "size", 0, 20) == turned(arrow.clone()));
        // The words end where they began in the other direction, up to the last glyph's edge.
        let shown = part(&display, "size", 20, 120);
        let start = |rows: &[Vec<u32>]| {
            let inked = |x: &usize| rows[8..24].iter().any(|row| row[*x] != rows[8][20]);
            (4..60).find(inked).expect("words")
        };
        let (from, to) = (start(&words), start(&turned(shown)));
        assert!(from.abs_diff(to) <= 2, "{from} and {to}");
        click(&mut display, "turn");
        for (name, left) in whole.iter().zip(&left) {
            assert!(part(&display, name, 0, 0) == *left, "{name} turns back");
        }
    }
}

#[test]
fn a_right_to_left_slider_rises_to_the_left() {
    let mut display = open(TURNING);
    let watch = read(&mut display);
    for (values, left, right) in [(["20", "40"], 15, 25), (["80", "60"], 85, 75)] {
        let [x, y, w, h] = bounds(&display, "level");
        // The track starts 12 pixels inside the control.
        let at = |part: i32| (x + 12 + (w - 24) * part / 100, y + h / 2);
        press(&mut display, at(20).0, at(20).1);
        assert_eq!(said(&watch), values[0]);
        send(&mut display, Input::Down(at(20).0, at(20).1));
        send(&mut display, Input::Drag(at(70).0));
        send(&mut display, Input::Up(at(40).0, at(40).1));
        show(&mut display);
        assert_eq!(said(&watch), values[1]);
        press(&mut display, at(20).0, at(20).1);
        let start = values[0].parse::<i32>().unwrap();
        for (name, value) in [
            ("ArrowLeft", left),
            ("ArrowRight", start),
            ("ArrowRight", right),
            ("ArrowLeft", start),
            ("ArrowUp", start + 5),
            ("ArrowDown", start),
        ] {
            key(&mut display, name);
            assert_eq!(said(&watch), value.to_string(), "{name}");
        }
        click(&mut display, "turn");
    }
}

#[test]
fn a_slider_marks_its_suggestions_below_the_rail() {
    let below = |list: &str| {
        let display = open(&format!(
            "component App:\n  view:\n    column padding=10:\n      input type=\"range\" value=50{list} aria-label=\"Level\" testId=\"level\" width=224 height=40\n      datalist id=\"levels\":\n        option \"10\"\n        option \"90\"\n"
        ));
        let [x, y, w, h] = bounds(&display, "level");
        // The track starts 12 pixels inside the control.
        let at = |part: i32| x + 12 + (w - 24) * part / 100;
        [10, 30, 90].map(|part| pixel(&display, at(part), y + h / 2 + 6))
    };
    let [first, between, last] = below(r#" list="levels""#);
    assert!(first == last && first != between, "{first:x} {between:x}");
    assert_eq!(below(""), [between; 3]);
}

/// DirectWrite places the title on Windows.
#[cfg(not(windows))]
#[test]
fn a_long_title_of_a_right_to_left_select_is_cut_at_its_left() {
    let shown = |title: &str, direction: &str| {
        let page = format!(
            r#"component App:
  view:
    column padding=10 direction="{direction}":
      select value="s" aria-label="Size" width=120 height=32 testId="size":
        option "{title}" value="s"
"#
        );
        let display = open(&page);
        let [x, y, ..] = bounds(&display, "size");
        // The words have 86 pixels, 9 from the edge of the select.
        let left = if direction == "rtl" { x + 25 } else { x + 9 };
        [left, left + 56].map(|from| {
            let dots = (y + 4..y + 28).flat_map(|y| (from..from + 30).map(move |x| (x, y)));
            dots.map(|(x, y)| pixel(&display, x, y)).collect::<Vec<_>>()
        })
    };
    let long = "Small and wider than its select";
    let [blank, end] = shown("select", "rtl");
    let [cut, last] = shown(long, "rtl");
    assert!(last == end, "the title reaches the right edge");
    assert!(cut != blank, "the title goes on to the left edge");
    let ([first, _], [start, _]) = (shown("Small", "ltr"), shown(long, "ltr"));
    assert!(first == start, "the other direction keeps the left edge");
}

#[test]
fn radio_arrows_follow_shortcuts_and_cancelable_keydown() {
    let mut display = open(
        r#"component App:
  state log = ""
  action hear(k: string):
    if k == "ArrowUp":
      log = "kept"
      preventDefault()
    if k == "ArrowDown":
      log = "heard"
  action shortcut:
    log = "shortcut"
  action pick(v: string):
    log = `${log} ${v}`
  view:
    column keydown=hear:
      input type="radio" name="size" checked=true aria-label="Small"
      input type="radio" name="size" value="large" change=pick aria-label="Large"
      button "Next" aria-keyshortcuts="ArrowRight" press=shortcut
      text log
"#,
    );
    let watch = read(&mut display);
    key(&mut display, "Tab");
    let log = ["ArrowRight", "ArrowUp", "ArrowDown"].map(|arrow| {
        key(&mut display, arrow);
        said(&watch)
    });
    assert_eq!(log, ["shortcut", "kept", "heard large"]);
}

#[test]
fn rtl_radio_arrows_send_input_in_reading_order() {
    let mut display = open(
        r#"component App:
  state size = "s"
  action pick(v: string):
    size = v
  view:
    column direction="rtl":
      input type="radio" name="size" value="s" checked=(size == "s") input=pick aria-label="Small"
      input type="radio" name="size" value="m" checked=(size == "m") input=pick aria-label="Medium"
      input type="radio" name="size" value="l" checked=(size == "l") input=pick aria-label="Large"
      text size
"#,
    );
    let watch = read(&mut display);
    key(&mut display, "Tab");
    key(&mut display, "ArrowRight");
    assert_eq!(said(&watch), "l");
    key(&mut display, "ArrowLeft");
    assert_eq!(said(&watch), "s");
}

#[test]
fn sole_enabled_radio_takes_an_arrow_only_to_select_itself() {
    let mut display = open(
        r#"component App:
  state picked = "none"
  action pick(v: string):
    picked = v
  view:
    scroll width=200 height=200:
      column width=200 height=600:
        input type="radio" name="size" checked=(picked == "on") change=pick aria-label="Small"
        input type="radio" name="size" disabled=true aria-label="Large"
        text picked
"#,
    );
    let watch = read(&mut display);
    key(&mut display, "Tab");
    key(&mut display, "ArrowDown");
    assert_eq!(said(&watch), "on");
    assert_eq!(display.host.presented().unwrap().scrollers[0].offset, 0.);
    key(&mut display, "ArrowDown");
    assert!(display.host.presented().unwrap().scrollers[0].offset > 0.);
}

#[test]
fn a_reopened_select_tracks_the_bound_value_and_only_accepts_live_choices() {
    let mut display = open(
        r#"component App:
  state deck = "b"
  state decks = ["a", "b"]
  action reorder:
    decks = ["b", "c"]
  action replace:
    decks = ["d", "e"]
  view:
    column:
      select bind=deck aria-label="Deck" testId="deck":
        for d in decks key=d:
          option d value=d
      button "Reorder" press=reorder testId="reorder"
      button "Replace" press=replace testId="replace"
      text deck
"#,
    );
    let watch = read(&mut display);
    let tree = watch.tree();
    let id = tree
        .items
        .iter()
        .find(|e| e.kind == Kind::Choice)
        .unwrap()
        .id;
    let reopen = |display: &mut Display<Standard>| {
        click(display, "deck");
        assert_eq!(display.host.take_opened(), Some(id.node));
        display.host.choices(id.node).unwrap()
    };
    let first = reopen(&mut display);
    assert_eq!(first.selected, Some(1));
    click(&mut display, "reorder");
    let next = reopen(&mut display);
    assert_eq!(next.selected, Some(0));
    assert_eq!(next.options[1].title, "c");
    click(&mut display, "replace");
    let last = reopen(&mut display);
    assert_eq!(last.selected, None);
    assert_eq!(last.options[0].title, "d");
    let choose = |display: &mut Display<Standard>, action: Action| {
        let message = display.targets().act(id, action);
        display.deliver(message, |frame, _| Ok(frame)).unwrap();
        show(display);
        said(&watch)
    };
    assert_eq!(
        choose(&mut display, Action::Choose(next.options[1].clone())),
        "b"
    );
    key(&mut display, "ArrowDown");
    assert_eq!(said(&watch), "d");
    assert_eq!(
        choose(&mut display, Action::Choose(last.options[1].clone())),
        "e"
    );
}

#[test]
fn reachstart_rearms_only_after_leaving_the_start() {
    let mut display = open(
        r#"component App:
  state visits = 0
  action reach:
    visits = visits + 1
  view:
    column:
      list virtualized=true reachstart=reach estimated-item-height=50 height=100 width=200:
        for n in [1,2,3,4,5,6,7,8,9,10] key=n:
          text `${n}` height=50
      text `${visits}` testId="visits"
"#,
    );
    let visits = |d: &Display<Standard>| d.host.text("visits").unwrap().parse::<u32>().unwrap();
    let initial = visits(&display);
    for count in 1..=2 {
        send(&mut display, Input::Wheel(20, 10, 200.));
        assert_eq!(display.host.presented().unwrap().scrollers[0].offset, 200.);
        assert_eq!(visits(&display), initial + count - 1);
        for _ in 0..2 {
            send(&mut display, Input::Wheel(20, 10, -200.));
            assert_eq!(display.host.presented().unwrap().scrollers[0].offset, 0.);
            assert_eq!(visits(&display), initial + count);
        }
    }
}

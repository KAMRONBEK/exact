//! `showPopover` at a range of a field's text, without a window (LLP 1271.005 D13).
#![cfg(feature = "standard")]
mod support;
use exact_linux::font;
use exact_windows::{forms::Active, tree::Action, Display, Input};
use exact_windows_app::Standard;
use exact_windows_editor::{draft::Draft, Top};
use support::*;

/// Six lines of ten letters in a field that shows three, at (20, 30).
const PAGE: &str = r#"component App:
  state draft = "aaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa"
  state from = 0
  state to = 0
  state said = ""
  action aim(a: number, b: number):
    from = a
    to = b
  action point:
    showPopover("info", source="note", selectionStart=from, selectionEnd=to)
  action write(v: string):
    draft = v
    showPopover("info", source="note", selectionStart=v.length, selectionEnd=v.length)
  action fill:
    draft = "a"
  action told(e: ToggleEvent):
    said = said + e.newState + " "
  view:
    column align-items="start":
      box height=30
      row gap=0:
        box width=20
        textarea id="note" testId="note" aria-label="Note" value=draft input=write appearance="none" padding=0 width=150 height=54
      row:
        button "Point" press=point testId="point" retainFocus=true
        button "Fill" press=fill testId="fill" retainFocus=true
        AIMS
      column id="info" popover="manual" toggle=told width=20 height=10 testId="info":
        text "i"
      text said testId="said"
"#;

/// `PAGE` with a button for each range that a test asks for.
fn page(ranges: &[[i32; 2]]) -> String {
    let aim = |[a, b]: &[i32; 2]| {
        format!("button \"x\" press=aim({a}, {b}) testId=\"{a}-{b}\" retainFocus=true")
    };
    let aims: Vec<_> = ranges.iter().map(aim).collect();
    PAGE.replace("AIMS", &aims.join("\n        "))
}

fn single(source: &str) -> String {
    source
        .replace("textarea id", "input id")
        .replace("width=150 height=54", "width=50 height=18")
        .replace("\\naaaaaaaaaa", "")
}

fn point(d: &mut Display<Standard>, [a, b]: [i32; 2]) {
    click(d, &format!("{a}-{b}"));
    click(d, "point");
}

/// Where the panel stands: at the left of the range and under it.
fn corner(d: &Display<Standard>) -> Option<(i32, i32)> {
    let node = d.host.find("info")?;
    let controls = &d.host.presented()?.controls;
    let rect = controls.iter().find(|c| c.node == node)?.rect;
    Some((rect.x, rect.y))
}

fn menu(source: &str) -> String {
    source
        .replace("popover=\"manual\"", "popover=\"auto\" role=\"menu\"")
        .replace("text \"i\"", "button \"Copy\"")
}

/// Where the system menu stands that the window shows after a frame.
fn menu_corner(d: &mut Display<Standard>) -> Option<(i32, i32)> {
    let menu = d.settle_popover(false).unwrap()?;
    Some((menu.across.0, menu.down.0))
}

fn a() -> i32 {
    font::glyph('a').0 as i32
}

/// The top of the field and this many lines.
fn under(lines: i32) -> i32 {
    30 + lines * font::LINE as i32
}

fn field(d: &Display<Standard>) -> Active {
    d.forms().active.expect("a focused field")
}

/// The editor says that the row with the unit `at` is the first, `hidden` of it above the edge.
fn scroll(d: &mut Display<Standard>, at: usize, hidden: f32) {
    let field = field(d);
    let top = Top { at, hidden };
    let (of, serial) = (field.face.field, field.published.serial);
    let message = d.targets().field_scroll(of, serial, top, None);
    assert!(d.deliver(message, |frame, _| Ok(frame)).unwrap());
    show(d);
}

/// The person changes the text to this.
fn edit(d: &mut Display<Standard>, text: &str) {
    let field = field(d);
    let mut draft = Draft::new(field.face.field, &field.published);
    let end = field.published.text.encode_utf16().count();
    let sent = draft.edit(0..end, text);
    let message = d.targets().draft(sent);
    assert!(d.deliver(message, |frame, _| Ok(frame)).unwrap());
    show(d);
}

const LINES: &str = "aaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa\naaaaaaaaaa";

/// The places are those of Chromium for a textarea with this line height, advance and `scrollTop`.
#[test]
fn a_panel_stands_at_the_first_line_of_a_range_that_shows() {
    let caret = [25, 25];
    let two = [26, 40];
    let first = [2, 5];
    let last = [60, 62];
    let mut d = open(&page(&[caret, two, first, last]));
    click(&mut d, "note");
    // The third line, before the field scrolls and after.
    point(&mut d, caret);
    assert_eq!(corner(&d), Some((20 + 3 * a(), under(3))));
    scroll(&mut d, 11, 4.);
    assert_eq!(corner(&d), Some((20 + 3 * a(), under(2) - 4)));
    // A range over two lines stands at the first, which ends where it is drawn.
    point(&mut d, two);
    assert_eq!(corner(&d), Some((20 + 4 * a(), under(2) - 4)));
    // When that line leaves, the panel goes on to the next.
    scroll(&mut d, 33, 0.);
    assert_eq!(corner(&d), Some((20, under(1))));
    assert_eq!(d.host.text("said").unwrap(), "open ");

    // A range outside the part that shows leaves the open panel where it is.
    point(&mut d, first);
    assert_eq!(corner(&d), Some((20, under(1))));
    point(&mut d, last);
    assert_eq!(corner(&d), Some((20 + 5 * a(), under(3))));
    // One that scrolls out of view closes it.
    scroll(&mut d, 0, 0.);
    assert_eq!(corner(&d), None);
    assert_eq!(d.host.text("said").unwrap(), "open closed ");
    point(&mut d, last);
    assert_eq!(corner(&d), None);
}

/// A line break has a place of its own, also in a line without letters.
#[test]
fn a_range_of_blank_lines_stands_at_the_first_that_shows() {
    // Lines: 1 letters, 2 to 5 blank, 6 letters.
    let (blank, mixed, end) = ([4, 6], [0, 8], [2, 8]);
    let source = page(&[blank, mixed, end]);
    let source = source.replace(LINES.replace('\n', "\\n").as_str(), "aa\\n\\n\\n\\n\\nbb");
    let mut d = open(&source);
    click(&mut d, "note");
    // The third line has the unit 4.
    point(&mut d, blank);
    assert_eq!(corner(&d), Some((20, under(3))));
    scroll(&mut d, 5, 0.);
    assert_eq!(corner(&d), Some((20, under(1))));
    scroll(&mut d, 4, 4.);
    point(&mut d, mixed);
    assert_eq!(corner(&d), Some((20, under(1) - 4)));
    scroll(&mut d, 0, 0.);
    assert_eq!(corner(&d), Some((20, under(1))));
    point(&mut d, end);
    assert_eq!(corner(&d), Some((20 + 2 * a(), under(1))));
}

/// The editor scrolls to a selection after the action that makes it.
#[test]
fn a_panel_opens_at_the_words_that_its_action_selects() {
    let (first, last) = ([2, 5], [60, 62]);
    let select = "setSelectionRange(\"note\", from, to)\n    showPopover(";
    let source = page(&[first, last]).replace(
        "  action point:\n    showPopover(",
        &format!("  action point:\n    {select}"),
    );
    assert!(source.contains(select));
    let mut d = open(&source);
    click(&mut d, "note");
    point(&mut d, last);
    assert_eq!(corner(&d), Some((20 + 5 * a(), under(3))));
    scroll(&mut d, 33, 0.);
    assert_eq!(corner(&d), Some((20 + 5 * a(), under(3))));
    point(&mut d, first);
    assert_eq!(corner(&d), Some((20 + 2 * a(), under(1))));
}

/// The letters around the caret do not say where it is when they are all the same.
#[test]
fn a_repeated_letter_does_not_hide_the_caret() {
    let source = page(&[]).replace(LINES.replace('\n', "\\n").as_str(), "\\n\\n\\n\\n\\n");
    let mut d = open(&source);
    click(&mut d, "note");
    let all = field(&d).published;
    let mut draft = Draft::new(field(&d).face.field, &all);
    let mut change = |d: &mut Display<Standard>, range, text: &str| {
        let message = d.targets().draft(draft.edit(range, text));
        assert!(d.deliver(message, |frame, _| Ok(frame)).unwrap());
        show(d);
    };
    // The last of six lines, and then of seven and six, in a field that shows three.
    change(&mut d, 5..5, "\n");
    assert_eq!(corner(&d), Some((20, under(3))));
    change(&mut d, 5..6, "");
    assert_eq!(corner(&d), Some((20, under(3))));
}

/// The editor puts the caret at the end of a text that the action wrote.
#[test]
fn an_action_that_rewrites_the_text_keeps_the_caret_in_view() {
    let source = page(&[]).replace("draft = v\n", "draft = v + \"!\"\n");
    let source = source.replace("v.length", "v.length + 1");
    let mut d = open(&source);
    click(&mut d, "note");
    scroll(&mut d, 33, 0.);
    edit(&mut d, &format!("{LINES}a"));
    assert_eq!(
        corner(&d),
        Some((20 + 11 * a() + font::glyph('!').0 as i32, under(3)))
    );
}

/// Only the lines around the part that shows are laid out.
#[test]
fn a_range_in_a_long_text_stands_at_its_own_line() {
    let text: String = (0..90).map(|n| format!("é{n}\n")).collect();
    let at = |line: &str| text[..text.find(line).unwrap()].encode_utf16().count() as i32;
    let (long, near, end) = (at("é20"), at("é61"), at("é89") + 4);
    let ranges = [[long, near + 1], [near, near + 1], [end, end], [0, 1]];
    let source = page(&ranges).replace(
        LINES.replace('\n', "\\n").as_str(),
        &text.replace('\n', "\\n"),
    );
    let mut d = open(&source);
    click(&mut d, "note");
    scroll(&mut d, at("é60") as usize, 5.);
    point(&mut d, [long, near + 1]);
    assert_eq!(corner(&d), Some((20, under(1) - 5)));
    point(&mut d, [near, near + 1]);
    assert_eq!(corner(&d), Some((20, under(2) - 5)));
    for out in [[end, end], [0, 1]] {
        point(&mut d, out);
        assert_eq!(corner(&d), Some((20, under(2) - 5)), "{out:?}");
    }
    // The last line is empty.
    scroll(&mut d, at("é88") as usize, 0.);
    point(&mut d, [end, end]);
    assert_eq!(corner(&d), Some((20, under(3))));
}

#[test]
fn typing_moves_the_panel_and_a_full_field_follows_the_caret() {
    let mut d = open(&page(&[]));
    click(&mut d, "fill");
    click(&mut d, "note");
    edit(&mut d, "aa");
    assert_eq!(corner(&d), Some((20 + 2 * a(), under(1))));
    edit(&mut d, "aaa");
    assert_eq!(corner(&d), Some((20 + 3 * a(), under(1))));
    edit(&mut d, "aaa\na");
    assert_eq!(corner(&d), Some((20 + a(), under(2))));
    // The action runs before the editor says that it scrolled to the fourth line.
    edit(&mut d, "a\na\na\naa");
    assert_eq!(corner(&d), Some((20 + 2 * a(), under(3))));
    scroll(&mut d, 2, 0.);
    assert_eq!(corner(&d), Some((20 + 2 * a(), under(3))));
    // Text that the app writes takes the range away.
    click(&mut d, "fill");
    assert_eq!(corner(&d), None);
    assert_eq!(d.host.text("note").unwrap(), "a");
}

#[test]
fn a_single_line_moves_the_panel_as_it_scrolls() {
    let (near, far) = ([1, 3], [8, 9]);
    let mut d = open(&single(&page(&[near, far])));
    click(&mut d, "note");
    let all = 10 * a();
    assert!(field(&d).points && all > 50);
    point(&mut d, near);
    assert_eq!(corner(&d), Some((20 + a(), under(1))));
    // Half of the range is left of the field's edge.
    scroll(&mut d, 0, 2. * a() as f32);
    assert_eq!(corner(&d), Some((20, under(1))));
    scroll(&mut d, 0, (all - 50) as f32);
    point(&mut d, far);
    assert_eq!(corner(&d), Some((20 + 50 - 2 * a(), under(1))));
}

#[test]
fn a_range_that_the_text_does_not_have_opens_nothing() {
    const TEXT: &str = "a\u{1f600}b";
    let bad = [[2, 3], [0, 2], [3, 1], [0, 5], [5, 5], [-1, 1]];
    let good = [[1, 3], [0, 4], [4, 4], [0, 0]];
    let source =
        page(&[&bad[..], &good].concat()).replace(LINES.replace('\n', "\\n").as_str(), TEXT);
    let mut d = open(&source);
    for range in bad {
        point(&mut d, range);
        assert_eq!(corner(&d), None, "{range:?}");
    }
    for range in good {
        let mut d = open(&source);
        point(&mut d, range);
        assert!(corner(&d).is_some(), "{range:?}");
    }
}

/// The page scrolls around a field that shows its whole text.
#[test]
fn a_panel_follows_a_range_as_the_page_scrolls_and_closes_without_it() {
    let source = page(&[[25, 27]]).replace(
        "      row gap=0:\n        box width=20\n        textarea",
        "      scroll height=150 width=200 padding-left=20 padding-right=0:\n        textarea",
    );
    let source = source.replace("width=150 height=54", "width=150 height=400 flex-shrink=0");
    for (source, system) in [(source.clone(), false), (menu(&source), true)] {
        let mut d = open(&source);
        point(&mut d, [25, 27]);
        let place = |d: &mut Display<Standard>| match system {
            true => menu_corner(d),
            false => corner(d),
        };
        assert_eq!(place(&mut d), Some((20 + 3 * a(), under(3))));
        send(&mut d, Input::Wheel(30, 50, 40.));
        show(&mut d);
        assert_eq!(place(&mut d), Some((20 + 3 * a(), under(3) - 40)));
        // The third line leaves, and the field still shows.
        send(&mut d, Input::Wheel(30, 50, 20.));
        show(&mut d);
        assert_eq!(place(&mut d), None);
        assert_eq!(d.host.text("said").unwrap(), "open closed ");
        assert!(d.host.find("note").is_some());
    }
}

/// The app hears it although a system menu is no panel.
#[test]
fn a_system_menu_closes_when_the_field_scrolls_its_range_away() {
    let mut d = open(&menu(&page(&[[2, 5]])));
    click(&mut d, "note");
    point(&mut d, [2, 5]);
    assert_eq!(menu_corner(&mut d), Some((20 + 2 * a(), under(1))));
    scroll(&mut d, 33, 0.);
    assert_eq!(d.host.text("said").unwrap(), "open closed ");
    assert_eq!(menu_corner(&mut d), None);
}

/// The painter of a window measures the text that it draws.
#[cfg(windows)]
#[test]
fn directwrite_finds_the_lines_of_a_range() {
    let source =
        page(&[[22, 24], [26, 40], [60, 62]]).replace("padding=0", "padding=0 line-height=18");
    let mut d = painted(&source, 96);
    point(&mut d, [22, 24]);
    assert_eq!(corner(&d), Some((20, 30 + 54)));
    point(&mut d, [26, 40]);
    let (x, y) = corner(&d).unwrap();
    assert!(x > 20 && y == 30 + 54, "{x} {y}");
    point(&mut d, [60, 62]);
    assert_eq!(corner(&d), Some((x, y)));
}

#[test]
fn a_page_without_ranges_measures_nothing() {
    let source = page(&[]).replace(
        "source=\"note\", selectionStart=v.length, selectionEnd=v.length",
        "source=\"note\"",
    );
    let source = source.replace(
        "source=\"note\", selectionStart=from, selectionEnd=to",
        "source=\"note\"",
    );
    let mut d = open(&source);
    click(&mut d, "note");
    assert!(!field(&d).points);
}

/// A screen reader writes the text, and the editor puts the caret at its end.
#[test]
fn text_that_a_tool_writes_keeps_the_caret_in_view() {
    let mut d = open(&page(&[]));
    click(&mut d, "note");
    let watch = d.targets().watch();
    show(&mut d);
    let tree = watch.tree();
    let note = tree.items.iter().find(|item| item.name == "Note").unwrap();
    for (text, letters) in [(format!("{LINES}aa"), 12), ("\n".repeat(6), 0)] {
        let message = d.targets().act(note.id, Action::Write(text));
        d.deliver(message, |frame, _| Ok(frame)).unwrap();
        show(&mut d);
        assert_eq!(corner(&d), Some((20 + letters * a(), under(3))));
    }
}

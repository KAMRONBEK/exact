//! `gap="-exact-system"`: what a box is and what lies above it give their distance.
use super::super::{find, host, present, sample, Engine, Event, Snapshot, Verdict, Viewport};
use exact_core_engine::CoreEngine;
use exact_kernel_style::style::metrics::Column;

/// A form's header: an image, a headline and a caption.
const HEADER: &str = r#"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column BOX width=300:
      view height=96 testId="image"
      text "Headline" font=(step == 2 ? "-exact-body" : "-exact-headline") testId="title" TITLE
      if step != 1:
        text "Caption" font="-exact-caption1" testId="caption"
      button "Next" press=next testId="button"
"#;

struct Shown {
    engine: CoreEngine,
    scene: Snapshot,
}

/// The width at the text size that iOS calls Large.
fn viewport(width: f32) -> Viewport {
    Viewport {
        font: 17.,
        ..sample(width)
    }
}

impl Shown {
    fn open(source: &str) -> Self {
        Self::open_at(source, 320.)
    }

    fn open_at(source: &str, width: f32) -> Self {
        Self::open_in(source, width, Column::Ios)
    }

    fn open_in(source: &str, width: f32, column: Column) -> Self {
        let plan = contract::compile(source).unwrap();
        let inputs = exact_core_engine::HostInputs {
            column,
            ..host(viewport(width))
        };
        let mut engine = CoreEngine::new(&plan, 1, inputs).unwrap();
        engine.set_display_scale(3.);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        Self { engine, scene }
    }

    /// The points between the lower edge of one box and the upper edge of another.
    fn apart(&mut self, above: &str, below: &str) -> f32 {
        let [above, below] = [above, below].map(|id| {
            let node = find(&mut self.engine, id).unwrap();
            self.scene.item(node).unwrap().node
        });
        below.y - (above.y + above.height)
    }

    fn press(&mut self, id: &str) {
        let node = find(&mut self.engine, id).unwrap();
        assert_eq!(self.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
        present(&mut self.engine, &mut self.scene);
    }
}

fn header(boxes: &str, title: &str) -> Shown {
    Shown::open(&HEADER.replace("BOX", boxes).replace("TITLE", title))
}

/// What SwiftUI puts between the two on a display of three pixels to a point, less the part of
/// each text style's line height that SwiftUI has no space for.
#[track_caller]
fn near(found: f32, swiftui: f32, leading: f32) {
    let expected = swiftui - leading;
    assert!((found - expected).abs() < 0.03, "{found}, not {expected}");
}

const HEADLINE: f32 = (22. - 20.333) / 2.;
const LARGE_TITLE: f32 = (41. - 40.667) / 2.;
const CAPTION: f32 = (16. - 14.333) / 2.;

#[test]
fn a_column_stands_its_boxes_apart_as_swiftui_does() {
    let mut shown = header(r#"gap="-exact-system""#, "");
    near(shown.apart("image", "title"), 6.434, HEADLINE);
    near(shown.apart("title", "caption"), 2., HEADLINE + CAPTION);
    near(shown.apart("caption", "button"), 7.532, CAPTION);
    // Without the caption the button follows the headline.
    shown.press("button");
    near(shown.apart("title", "button"), 10.642, HEADLINE);
    shown.press("button");
    near(shown.apart("title", "caption"), 2., HEADLINE + CAPTION);
    near(shown.apart("caption", "button"), 7.532, CAPTION);
}

/// A trimmed edge has no leading, which SwiftUI's distance does not count either.
#[test]
fn a_trimmed_line_has_no_leading_to_take_off() {
    for (trim, [above, below]) in [
        ("trim-start", [0., HEADLINE]),
        ("trim-end", [HEADLINE, 0.]),
        ("trim-both", [0., 0.]),
    ] {
        let title = format!("text-box-trim=\"{trim}\"");
        let mut shown = header(r#"gap="-exact-system""#, &title);
        near(shown.apart("image", "title"), 6.434, above);
        near(shown.apart("title", "caption"), 2., below + CAPTION);
    }
}

/// A session with server data leaves each line to its font, which SwiftUI's height is.
#[test]
fn text_with_its_fonts_own_line_has_the_same_distances() {
    let source = HEADER
        .replace("BOX", r#"gap="-exact-system""#)
        .replace("TITLE", "");
    let mut shown = Shown::open_in(&source, 320., Column::Web);
    near(shown.apart("image", "title"), 6.434, 0.);
    near(shown.apart("title", "caption"), 2., 0.);
    near(shown.apart("caption", "button"), 7.532, 0.);
}

/// A size of the author's is no text style, and the line height that it inherits is not its own.
#[test]
fn text_with_a_size_of_its_own_stands_directly_below_other_text() {
    let mut shown = Shown::open(
        r#"component App:
  view:
    column gap="-exact-system" font="-exact-body" width=300:
      text "Body" testId="body"
      text "Larger" font-size=18 testId="larger"
      view height=20 testId="image"
"#,
    );
    let ratio = 22. / 17.;
    let [body, larger] = [(22. - 20.333) / 2., (18. * ratio - 21.667) / 2.];
    near(shown.apart("body", "larger"), 0., body + larger);
    near(
        shown.apart("larger", "image"),
        4.342 + 2.333 + 4.456,
        larger,
    );
}

/// A gap is only between boxes, and it adds to what they have: padding inside a button, margins.
#[test]
fn a_column_adds_its_distances_to_margins_and_leaves_padding_alone() {
    let mut plain = header(r#"gap="-exact-system""#, "");
    let (title, button) = (
        plain.apart("image", "title"),
        plain.apart("caption", "button"),
    );
    let mut shown = header(r#"gap="-exact-system""#, "margin-top=5 padding-left=20");
    near(shown.apart("image", "title"), title + 5., 0.);
    near(shown.apart("title", "caption"), 2., HEADLINE + CAPTION);
    let mut shown = Shown::open(
        &HEADER
            .replace("BOX", r#"gap="-exact-system""#)
            .replace("TITLE", "")
            .replace("button \"Next\"", "button \"Next\" padding=6"),
    );
    near(shown.apart("caption", "button"), button, 0.);
}

/// SwiftUI measures from the letters unless a frame gives the text a height or padding holds
/// the letters away from that side.
#[test]
fn text_with_a_height_or_padding_is_a_box() {
    for (title, above, below) in [
        ("max-width=200", true, true),
        ("width=200", true, true),
        ("padding-left=5 padding-right=5", true, true),
        (r#"padding="0% 5%""#, true, true),
        (r#"padding-top="0em""#, true, true),
        ("padding-top=5", false, true),
        ("padding-bottom=5", true, false),
        ("height=40", false, false),
        ("min-height=40", false, false),
        ("max-height=40", false, false),
    ] {
        let mut shown = header(r#"gap="-exact-system""#, title);
        let [image, caption] = [("image", "title"), ("title", "caption")]
            .map(|(upper, lower)| shown.apart(upper, lower));
        match above {
            true => near(image, 6.434, HEADLINE),
            false => near(image, 8., 0.),
        }
        match below {
            true => near(caption, 2., HEADLINE + CAPTION),
            false => near(caption, 4.561, CAPTION),
        }
    }
}

/// The style decides at any time: a number, the system's distance, and a number again.
#[test]
fn a_column_gives_its_space_back() {
    let mut shown = header(r#"gap=(step % 2 == 0 ? 5 : "-exact-system")"#, "");
    assert_eq!(shown.apart("image", "title"), 5.);
    shown.press("button");
    near(shown.apart("image", "title"), 6.434, HEADLINE);
    near(shown.apart("title", "button"), 10.642, HEADLINE);
    shown.press("button");
    assert_eq!(shown.apart("image", "title"), 5.);
    assert_eq!(shown.apart("title", "caption"), 5.);
    assert_eq!(shown.apart("caption", "button"), 5.);
}

/// The neighbors on the screen count, not the ones in the source.
#[test]
fn a_column_spaces_the_boxes_as_they_are_shown() {
    let shown = |column: &str, middle: &str| {
        Shown::open(&format!(
            r#"component App:
  state turned = false
  action turn:
    turned = !turned
  view:
    {column} gap="-exact-system" width=300 height=400:
      view height=20 testId="image"
{middle}
      for n in (turned ? [2, 1] : [1, 2]) key=n:
        text "Text" font=(n == 1 ? "-exact-headline" : "-exact-caption1") testId=(n == 1 ? "title" : "caption")
      button "Next" press=turn margin-top="auto" testId="button"
"#
        ))
    };
    let absolute = "      text \"Text\" position=\"absolute\"";
    let hidden = "      text \"Text\" display=\"none\"";
    for middle in ["", absolute, hidden] {
        let mut shown = shown("column", middle);
        near(shown.apart("image", "title"), 6.434, HEADLINE);
        near(shown.apart("title", "caption"), 2., HEADLINE + CAPTION);
        shown.press("button");
        near(shown.apart("image", "caption"), 4.561, CAPTION);
        near(shown.apart("caption", "title"), 2., HEADLINE + CAPTION);
    }
    let mut reversed = shown("column flex-direction=\"column-reverse\"", "");
    near(reversed.apart("caption", "title"), 2., HEADLINE + CAPTION);
    near(reversed.apart("title", "image"), 10.642, HEADLINE);
}

/// An `auto` margin takes what is left, and the distance stays the least that it takes.
#[test]
fn an_auto_margin_keeps_the_distance() {
    let mut shown = Shown::open(
        r#"component App:
  view:
    column gap="-exact-system" width=300:
      text "Text" font="-exact-headline" testId="title"
      button "Next" margin-top="auto" testId="button"
"#,
    );
    near(shown.apart("title", "button"), 10.642, HEADLINE);
    // Two of them leave the gap of boxes that are not text.
    let mut shown = Shown::open(
        r#"component App:
  view:
    column gap="-exact-system" width=300:
      view height=20 margin-bottom="auto" testId="image"
      button "Next" margin-top="auto" testId="button"
"#,
    );
    assert_eq!(shown.apart("image", "button"), 8.);
}

/// A width that layout refuses leaves the distances of the width before it.
#[test]
fn a_refused_resize_leaves_the_distances() {
    let source = r#"style Title:
  font="-exact-headline"
  margin-left="1vw"
  @media (max-width: 100px):
    font="-exact-large-title"
component App:
  view:
    column gap="-exact-system":
      view height=20 testId="image"
      text "Title" class=Title testId="title"
      text "abcdefghijkl" font-size=3000000
"#;
    let mut shown = Shown::open_at(source, 25_000_000.);
    near(shown.apart("image", "title"), 6.434, HEADLINE);
    assert_eq!(shown.engine.resize(viewport(1.)), Verdict::CommitRefused);
    assert_eq!(
        shown.engine.resize(viewport(24_000_000.)),
        Verdict::Accepted
    );
    present(&mut shown.engine, &mut shown.scene);
    near(shown.apart("image", "title"), 6.434, HEADLINE);
}

/// Each button changes what one binding says, so that nothing else looks at the column again.
#[test]
fn every_edit_spaces_the_column_again() {
    let mut shown = Shown::open(
        r#"component App:
  state tight = true
  state large = false
  state more = false
  action loosen:
    tight = false
  action enlarge:
    large = true
  action extend:
    more = true
  view:
    view:
      button "Loosen" press=loosen testId="loosen"
      button "Enlarge" press=enlarge testId="enlarge"
      button "Extend" press=extend testId="extend"
      column row-gap=(tight ? 5 : "-exact-system"):
        view height=20 testId="image"
        text "Text" font=(large ? "-exact-large-title" : "-exact-headline") testId="title"
        if more:
          text "Text" testId="last"
"#,
    );
    assert_eq!(shown.apart("image", "title"), 5.);
    shown.press("loosen");
    near(shown.apart("image", "title"), 6.434, HEADLINE);
    shown.press("enlarge");
    near(shown.apart("image", "title"), 12.535, LARGE_TITLE);
    shown.press("extend");
    // Text without a text style has no space of its own above it.
    near(shown.apart("title", "last"), 0., LARGE_TITLE);
}

#[test]
fn a_row_stands_its_boxes_eight_points_apart() {
    let mut shown = Shown::open(
        r#"component App:
  view:
    row gap="-exact-system":
      view width=10 height=10 testId="a"
      text "Text" testId="b"
      text "Text" testId="c"
"#,
    );
    let x = |shown: &mut Shown, id: &str| {
        let node = find(&mut shown.engine, id).unwrap();
        let node = shown.scene.item(node).unwrap().node;
        (node.x, node.x + node.width)
    };
    let [a, b, c] = ["a", "b", "c"].map(|id| x(&mut shown, id));
    assert_eq!([b.0 - a.1, c.0 - b.1], [8., 8.]);
}

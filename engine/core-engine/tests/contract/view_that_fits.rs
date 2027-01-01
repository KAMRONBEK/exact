//! `-exact-view-that-fits` shows the first of its children that fits the width of the box.
use super::{find, host, present, VIEWPORT};
use exact_core_engine::CoreEngine;
use exact_engine_api::{Engine, Event, Metrics, StyledPlatform, Verdict};
use exact_scene::{text::AxisOffer, Snapshot};

/// Every text is one line. A character is half its size wide.
struct Lines;
impl StyledPlatform for Lines {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let size = r.runs[0].style.font_size;
        let line = size / 2. * r.runs[0].text.chars().count() as f32;
        let width = match r.width {
            AxisOffer::Definite(width) => line.min(width),
            _ => line,
        };
        Metrics::new(width, size, size * 0.75)
    }
}

/// A character is 8 points wide at 16 points, so this label is 200.
const LABEL: &str = "abcdefghijklmnopqrstuvwxy";

struct App {
    engine: CoreEngine,
    scene: Snapshot,
}

impl App {
    fn open(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        let mut inputs = host(VIEWPORT);
        inputs.platform = Box::new(Lines);
        let mut engine = CoreEngine::new(&plan, 1, inputs).unwrap();
        engine.open("/").unwrap();
        let mut app = App {
            engine,
            scene: Snapshot::default(),
        };
        present(&mut app.engine, &mut app.scene);
        app
    }

    fn node(&mut self, id: &str) -> u32 {
        find(&mut self.engine, id).unwrap()
    }

    fn press(&mut self, id: &str) {
        let node = self.node(id);
        assert_eq!(self.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
        if let Some(revision) = self.engine.take_revision().unwrap() {
            self.scene.apply(&revision).unwrap();
            let ack = super::receipt(revision.header);
            assert_eq!(self.engine.acknowledge(ack), Verdict::Accepted);
        }
    }

    fn width(&mut self, id: &str) -> f32 {
        let node = self.node(id);
        self.scene.item(node).unwrap().node.width
    }

    /// Those of `ids` that are on screen. The others have no box and are hidden from the
    /// accessibility tree and the focus.
    fn shown<'a>(&mut self, ids: &[&'a str]) -> Vec<&'a str> {
        let mut shown = Vec::new();
        for id in ids {
            let node = self.node(id);
            let hidden = self.scene.display_none(node);
            assert_eq!(hidden, self.width(id) == 0., "{id}");
            if !hidden {
                shown.push(*id);
            }
        }
        shown
    }
}

/// The label of the issue, with buttons that change its width, its words and its font.
fn labels() -> String {
    let widths = [120, 190, 199, 200, 220];
    let actions: String = widths
        .iter()
        .map(|w| format!("  action to{w}:\n    wide = {w}\n"))
        .collect();
    let buttons: String = widths
        .iter()
        .map(|w| format!("      button \"{w}\" press=to{w} testId=\"to{w}\"\n"))
        .collect();
    format!(
        r#"component App:
  state wide = 200
  state label = "{LABEL}"
  state size = 16
{actions}  action shorten:
    label = "abcde"
  action lengthen:
    label = "{LABEL}z"
  action larger:
    size = 20
  action smaller:
    size = 8
  action more:
    label = label
  view:
    view:
{buttons}      button "s" press=shorten testId="shorten"
      button "l" press=lengthen testId="lengthen"
      button "L" press=larger testId="larger"
      button "S" press=smaller testId="smaller"
      view width=wide testId="parent":
        view -exact-view-that-fits="horizontal" testId="box":
          text label testId="full" font-size=size white-space="nowrap"
          row testId="short":
            text label testId="cut" font-size=size flex=1 min-width=0 white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
            button "More" press=more testId="more" width=44 height=16
      text "below" testId="below"
"#
    )
}

const VERSIONS: [&str; 2] = ["full", "short"];

#[test]
fn the_first_version_that_fits_is_shown_alone() {
    let mut app = App::open(&labels());
    assert_eq!(app.shown(&VERSIONS), ["full"]);
    // Each pair of widths crosses 200, in both directions.
    for (to, shown) in [
        ("to199", "short"),
        ("to200", "full"),
        ("to120", "short"),
        ("to220", "full"),
        ("to190", "short"),
        ("to199", "short"),
        ("to220", "full"),
    ] {
        app.press(to);
        assert_eq!(app.shown(&VERSIONS), [shown], "{to}");
        let parent = app.width("parent");
        assert_eq!(app.width("box"), parent, "{to}");
        if shown == "short" {
            assert_eq!(app.width("cut"), parent - 44., "{to}");
            assert_eq!(app.width("more"), 44., "{to}");
        }
        let (own, below) = (app.node("box"), app.node("below"));
        let own = app.scene.item(own).unwrap().node;
        assert_eq!(own.height, 16., "{to}");
        let below = app.scene.item(below).unwrap().node;
        let parent = app.node("parent");
        let parent = app.scene.item(parent).unwrap().node;
        assert_eq!(below.y, parent.y + 16., "{to}");
    }
}

#[test]
fn a_changed_text_or_font_chooses_again_while_its_version_is_hidden() {
    let mut app = App::open(&labels());
    for (to, shown) in [
        ("lengthen", "short"),
        ("shorten", "full"),
        ("lengthen", "short"),
        ("smaller", "full"),
        ("larger", "short"),
        ("shorten", "full"),
        ("to120", "full"),
    ] {
        app.press(to);
        assert_eq!(app.shown(&VERSIONS), [shown], "{to}");
    }
}

/// Presses each button of an app and says which of `ids` are shown after it.
fn walk(app: &mut App, ids: &[&str], steps: &[(&str, &[&str])]) {
    for (to, shown) in steps {
        app.press(to);
        assert_eq!(app.shown(ids), *shown, "{to}");
    }
}

#[test]
fn a_change_deep_in_a_version_chooses_again() {
    // The first version is a mark of 20 and a label, 8 for each letter, in a box of 100.
    // Its own padding changes too, also while it is hidden.
    let mut app = App::open(
        r#"component App:
  state label = "abcde"
  state mark = 20
  state second = false
  state edge = 0
  action pad:
    edge = 50
  action unpad:
    edge = 0
  action lengthen:
    label = "abcdefghijkl"
  action shorten:
    label = "abcde"
  action widen:
    mark = 70
  action narrow:
    mark = 20
  action add:
    second = true
  action remove:
    second = false
  view:
    view:
      button "l" press=lengthen testId="lengthen"
      button "s" press=shorten testId="shorten"
      button "w" press=widen testId="widen"
      button "n" press=narrow testId="narrow"
      button "a" press=add testId="add"
      button "r" press=remove testId="remove"
      button "p" press=pad testId="pad"
      button "u" press=unpad testId="unpad"
      view width=100:
        view -exact-view-that-fits="horizontal":
          row testId="full" padding-left=edge:
            view width=mark height=10 flex-shrink=0
            view:
              text label white-space="nowrap"
              if second:
                view width=90 height=10
          view height=10 testId="short"
"#,
    );
    let ids = ["full", "short"];
    assert_eq!(app.shown(&ids), ["full"]);
    let (full, short): (&[_], &[_]) = (&["full"], &["short"]);
    let steps = [
        ("lengthen", short),
        ("shorten", full),
        ("widen", short),
        ("narrow", full),
        ("add", short),
        ("remove", full),
        ("pad", short),
        ("unpad", full),
    ];
    walk(&mut app, &ids, &steps);
}

#[test]
fn a_box_in_a_version_counts_with_its_own_first_version() {
    // The outer first version is 40 and the inner box, 100, wide.
    let mut app = App::open(
        r#"component App:
  state wide = 200
  action to140:
    wide = 140
  action to139:
    wide = 139
  action to99:
    wide = 99
  action to49:
    wide = 49
  view:
    view:
      button "140" press=to140 testId="to140"
      button "139" press=to139 testId="to139"
      button "99" press=to99 testId="to99"
      button "49" press=to49 testId="to49"
      view width=wide:
        view -exact-view-that-fits="horizontal" testId="outer":
          row testId="one":
            view width=40 height=10 flex-shrink=0
            view -exact-view-that-fits="horizontal" testId="inner":
              view width=100 height=10 testId="wide"
              view width=50 height=10 testId="narrow"
          view -exact-view-that-fits="horizontal" testId="two":
            view width=100 height=10 testId="three"
            view width=50 height=10 testId="four"
            view height=10 testId="five"
"#,
    );
    let ids = ["one", "wide", "narrow", "two", "three", "four", "five"];
    let shown = |app: &mut App| {
        let visible = |app: &mut App, id: &&str| {
            let node = app.node(id);
            app.scene.item(node).unwrap().node.width != 0.
        };
        ids.into_iter()
            .filter(|id| visible(app, id))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&mut app), ["one", "wide"]);
    for (to, expected) in [
        ("to139", vec!["two", "three"]),
        ("to140", vec!["one", "wide"]),
        ("to99", vec!["two", "four"]),
        ("to49", vec!["two", "five"]),
        ("to140", vec!["one", "wide"]),
    ] {
        app.press(to);
        assert_eq!(shown(&mut app), expected, "{to}");
    }
}

#[test]
fn a_box_as_wide_as_its_contents_does_not_follow_its_choice() {
    // In a row the box asks for the width of its first version and gives way to its neighbour.
    let mut app = App::open(
        r#"component App:
  state wide = 200
  action to150:
    wide = 150
  action to149:
    wide = 149
  view:
    view:
      button "150" press=to150 testId="to150"
      button "149" press=to149 testId="to149"
      row width=wide:
        view -exact-view-that-fits="horizontal" testId="box":
          view width=100 height=10 margin-left=6 margin-right=4 testId="first"
          view width=20 height=10 testId="last"
        view width=40 height=10 flex-shrink=0
"#,
    );
    assert_eq!(app.width("box"), 110.);
    walk(
        &mut app,
        &["first", "last"],
        &[
            ("to149", &["last"]),
            ("to150", &["first"]),
            ("to149", &["last"]),
        ],
    );
    assert_eq!(app.width("box"), 109.);
}

#[test]
fn versions_can_come_and_go_and_keep_their_state() {
    let mut app = App::open(
        r#"component App:
  state middle = false
  state away = false
  state wide = 100
  action to50:
    wide = 50
  action to100:
    wide = 100
  action insert:
    middle = !middle
  action hide:
    away = !away
  view:
    view:
      button "50" press=to50 testId="to50"
      button "100" press=to100 testId="to100"
      button "m" press=insert testId="insert"
      button "h" press=hide testId="hide"
      view width=wide:
        view -exact-view-that-fits="horizontal":
          column testId="first" display=(away ? "none" : "flex"):
            Counter()
          if middle:
            view width=40 height=10 testId="middle"
          view height=10 testId="last"

component Counter:
  state count = 0
  action add:
    count = count + 1
  view:
    button `${count}` press=add testId="add" width=80 height=10
"#,
    );
    app.press("add");
    let add = app.node("add");
    assert_eq!(app.scene.name(add).unwrap(), "1");
    let ids = ["first", "last"];
    walk(
        &mut app,
        &ids,
        &[("to50", &["last"]), ("to100", &["first"])],
    );
    assert_eq!(app.node("add"), add);
    assert_eq!(app.scene.name(add).unwrap(), "1");
    walk(&mut app, &ids, &[("insert", &["first"]), ("to50", &[])]);
    assert_eq!(app.width("middle"), 40.);
    walk(
        &mut app,
        &ids,
        &[
            ("insert", &["last"]),
            ("hide", &["last"]),
            ("to100", &["last"]),
            ("hide", &["first"]),
        ],
    );
}

#[test]
fn a_box_without_versions_has_no_width_of_its_own() {
    let mut app = App::open(
        r#"component App:
  state both = true
  state one = true
  action toggle:
    both = !both
  action drop:
    one = !one
  action empty:
    both = !both
    one = !one
  view:
    view:
      button "t" press=toggle testId="toggle"
      button "d" press=drop testId="drop"
      button "e" press=empty testId="empty"
      row width=60:
        view -exact-view-that-fits="horizontal" testId="box" flex-shrink=0:
          view width=100 height=10 testId="first" display=(one ? "block" : "none")
          if both:
            view width=20 height=10 testId="second"
"#,
    );
    let shown = |app: &mut App| (app.shown(&["first"]).len(), app.width("box"));
    assert_eq!(shown(&mut app), (1, 100.));
    app.press("empty");
    assert_eq!(shown(&mut app), (0, 0.));
    app.press("empty");
    assert_eq!(shown(&mut app), (1, 100.));
    app.press("toggle");
    assert_eq!(shown(&mut app), (1, 100.));
    app.press("drop");
    assert_eq!(shown(&mut app), (0, 0.));
    app.press("toggle");
    assert_eq!(app.shown(&["first", "second"]), ["second"]);
    assert_eq!(app.width("box"), 20.);
    app.press("toggle");
    app.press("drop");
    assert_eq!(shown(&mut app), (1, 100.));
}

#[test]
fn a_box_with_padding_and_no_room_shows_a_version_without_a_width() {
    let mut app = App::open(
        r#"component App:
  view:
    view:
      view -exact-view-that-fits="horizontal" width=10 padding=10 box-sizing="border-box":
        view width=0 height=10 testId="first"
        view width=20 height=10 testId="second"
"#,
    );
    let node = app.node("first");
    assert!(!app.scene.display_none(node));
}

#[test]
fn a_percentage_does_not_count_for_the_width_of_a_version() {
    // It would be of the box, whose width comes from the version.
    for style in [
        r#"width="100%""#,
        r#"margin-left="100%""#,
        r#"margin-left="-150%""#,
        r#"padding-left="100%""#,
        r#"min-width="150%""#,
        r#"max-width="50%""#,
        r#"max-width="calc(100px - 100%)""#,
        r#"height="100%" aspect-ratio="2""#,
    ] {
        let mut app = App::open(&format!(
            r#"component App:
  view:
    view:
      row width=5000:
        view -exact-view-that-fits="horizontal" testId="box":
          view {style} testId="first":
            view width=100 height=10
          view width=20 height=10 testId="second"
"#
        ));
        assert_eq!(app.width("box"), 100., "{style}");
        assert_eq!(app.shown(&["second"]), [""; 0], "{style}");
    }
}

#[test]
fn a_width_that_follows_its_own_box_is_read_once() {
    // The box is as tall as it is wide, and its version as wide as the height that the box leaves.
    let mut app = App::open(
        r#"component App:
  view:
    view:
      row width=500 align-items="flex-start":
        view -exact-view-that-fits="horizontal" aspect-ratio="1" testId="box":
          view height="calc(100px - 100%)" aspect-ratio="1" testId="first"
          view width=20 height=10 testId="second"
"#,
    );
    assert_eq!(app.width("box"), 100.);
}

#[test]
fn a_version_can_follow_the_last_one() {
    let mut app = App::open(
        r#"component App:
  state more = false
  action add:
    more = !more
  view:
    view:
      button "a" press=add testId="add"
      view width=50:
        view -exact-view-that-fits="horizontal":
          view width=100 height=10 testId="first"
          view width=80 height=10 testId="second"
          if more:
            view width=20 height=10 testId="third"
"#,
    );
    assert_eq!(app.shown(&["first", "second"]), ["second"]);
    app.press("add");
    assert_eq!(app.shown(&["first", "second", "third"]), ["third"]);
    app.press("add");
    assert_eq!(app.shown(&["first", "second"]), ["second"]);
}

#[test]
fn a_box_that_was_away_chooses_when_it_comes_back() {
    let mut app = App::open(
        r#"component App:
  state there = false
  state wide = 200
  action toggle:
    there = !there
  action narrow:
    wide = 50
  view:
    view:
      button "t" press=toggle testId="toggle"
      button "n" press=narrow testId="narrow"
      view width=wide:
        view -exact-view-that-fits="horizontal" display=(there ? "block" : "none"):
          view width=100 height=10 testId="first"
          view width=20 height=10 testId="second"
"#,
    );
    let widths = |app: &mut App| [app.width("first"), app.width("second")];
    assert_eq!(widths(&mut app), [0., 0.]);
    app.press("toggle");
    assert_eq!(widths(&mut app), [100., 0.]);
    app.press("toggle");
    app.press("narrow");
    assert_eq!(widths(&mut app), [0., 0.]);
    app.press("toggle");
    assert_eq!(widths(&mut app), [0., 20.]);
}

#[test]
fn a_box_with_one_version_is_contained_too() {
    let mut app = App::open(
        r#"component App:
  view:
    view:
      row width=60:
        view -exact-view-that-fits="horizontal" testId="box":
          view width=100 height=10 testId="first"
"#,
    );
    assert_eq!(app.shown(&["first"]), ["first"]);
    assert_eq!(app.width("box"), 60.);
}

#[test]
fn a_box_that_does_not_settle_shows_its_last_version() {
    // The square takes its width from the height of the version, so each version leaves less room
    // than it needs, until the one before the last. The number of layouts ends the search.
    let versions: String = (1..30)
        .map(|i| (1210 - 20 * i, 20 * i))
        .chain([(100, 600), (100, 10)])
        .enumerate()
        .map(|(i, (width, height))| {
            format!("          view width={width} height={height} testId=\"v{i}\"\n")
        })
        .collect();
    let mut app = App::open(&format!(
        r#"component App:
  state wide = 2000
  action narrow:
    wide = 1200
  view:
    column:
      button "n" press=narrow testId="narrow"
      view display="grid" grid-template-columns="auto 1fr" width=wide:
        view aspect-ratio=1
        view -exact-view-that-fits="horizontal":
{versions}"#
    ));
    let ids = ["v0", "v1", "v28", "v29", "v30"];
    assert_eq!(app.shown(&ids), ["v0"]);
    app.press("narrow");
    assert_eq!(app.shown(&ids), ["v30"]);
}

#[test]
fn boxes_in_one_another_all_choose() {
    const DEPTH: usize = 12;
    let mut source = String::from("component App:\n  view:\n    view width=100:\n");
    let mut pad = " ".repeat(6);
    for i in 0..DEPTH {
        source += &format!("{pad}view -exact-view-that-fits=\"horizontal\":\n");
        pad += "  ";
        source += &format!("{pad}view width={} height=10 testId=\"v{i}\"\n", 300 - i);
    }
    source += &format!("{pad}view width=60 height=10 testId=\"inside\"\n");
    source += &format!("{pad}view height=10 testId=\"last\"\n");
    let mut app = App::open(&source);
    assert_eq!(app.width("inside"), 60.);
    assert_eq!(app.width("last"), 0.);
}

#[test]
fn a_box_with_a_width_of_its_own_chooses_inside_a_version_at_once() {
    let mut app = App::open(
        r#"component App:
  view:
    view width=200:
      view -exact-view-that-fits="horizontal":
        view -exact-view-that-fits="horizontal" width=100:
          view width=160 height=10 testId="wide"
          view width=80 height=10 testId="fits"
          view height=10 testId="last"
      view height=10 testId="below"
"#,
    );
    assert_eq!(app.shown(&["wide", "fits", "last"]), ["fits"]);
    let below = app.node("below");
    assert_eq!(app.scene.item(below).unwrap().node.y, 10.);
}

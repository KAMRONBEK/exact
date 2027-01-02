use super::*;
use exact_core_plan::StyleColumn;
use exact_engine_api::Event;

fn text_engine(plan: &Plan, viewport: Viewport, column: StyleColumn) -> CoreEngine {
    let mut inputs = host(viewport);
    inputs.column = column;
    if column == StyleColumn::Ios {
        grouped::uikit(plan, inputs)
    } else {
        CoreEngine::new(plan, 1, inputs).unwrap()
    }
}

#[test]
fn accessibility_text_size_follows_the_ios_host_at_boot_and_on_both_resize_paths() {
    let plan = compile(
        r#"type Media = { accessibilityTextSize: bool }
component App:
  resource media = exactViewport() as shape Media
  action pin:
    setRootFontSize(16)
  view:
    column:
      text (media.accessibilityTextSize ? "large" : "standard") testId="size"
      button "Pin" testId="pin" press=pin
"#,
    );
    for column in [StyleColumn::Ios, StyleColumn::Web] {
        let mut sample = sample_at(390., 844.);
        sample.font = 28.;
        let mut engine = text_engine(&plan, sample.viewport(), column);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let large = if column == StyleColumn::Ios {
            "large"
        } else {
            "standard"
        };
        let mut check = |engine: &mut CoreEngine, expected| {
            sync_snapshot(engine, &mut scene);
            assert_eq!(node_text(engine, &scene, "size"), expected);
        };
        check(&mut engine, large);
        let node = node_id(&mut engine, "pin");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        check(&mut engine, large);
        for full in [false, true] {
            for (font, expected) in [
                (23., "standard"),
                (27.99, "standard"),
                (28., large),
                (53., large),
                (17., "standard"),
            ] {
                sample.font = font;
                let result = if full {
                    engine.resize_with_sample(sample)
                } else {
                    engine.resize(sample.viewport())
                };
                assert_eq!(result, Verdict::Accepted);
                check(&mut engine, expected);
            }
        }
    }
}

#[test]
fn a_refused_change_keeps_the_last_dynamic_type_category() {
    // Large text wraps to twelve lines, exceeding the layout coordinate range.
    let plan = compile(
        r#"type Media = { accessibilityTextSize: bool }
component App:
  resource media = exactViewport() as shape Media
  view:
    text (media.accessibilityTextSize ? "abcdefghijkl" : "x") font-size=3000000 testId="size"
"#,
    );
    let mut sample = sample_at(390., 844.);
    let mut engine = grouped::uikit(&plan, host(sample.viewport()));
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_text(&mut engine, &scene, "size"), "x");
    let initial = engine.viewport_sample();
    sample.font = 28.;
    // A stale sample would skip refreshing the resource on the next attempt.
    for full in [false, false, true, true] {
        let verdict = if full {
            engine.resize_with_sample(sample)
        } else {
            engine.resize(sample.viewport())
        };
        assert_eq!(verdict, Verdict::CommitRefused);
        assert_eq!(engine.viewport_sample(), initial);
        assert!(engine.take_revision().unwrap().is_none());
    }
}

const SHEET: &str = r#"component App:
  view:
    column:
      button "Open" command="show-modal" commandfor="sheet" testId="open"
      dialog id="sheet" width="100%" testId="sheet":
        header testId="header":
          text "Another Agent" role="heading" aria-level=2 testId="title"
        column padding=20 testId="body":
          button "Close" command="close" commandfor="sheet" testId="close"
"#;

#[test]
fn plain_dialog_header_centres_its_heading_and_grows_with_text() {
    for detents in [
        "",
        #[cfg(exact_native)]
        "medium large",
        #[cfg(exact_native)]
        "240",
    ] {
        let source = if detents.is_empty() {
            SHEET.to_owned()
        } else {
            SHEET.replace(
                "dialog id",
                &format!("dialog navigationDetent=\"{detents}\" id"),
            )
        };
        let plan = compile(&source);
        let mut engine = grouped::uikit(&plan, host(sample_at(320., 568.).viewport()));
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (width, font) in [(320., 16.), (320., 53.), (280., 40.), (390., 17.)] {
            let mut sample = sample_at(width, 568.);
            sample.font = font;
            if font != 16. {
                assert_eq!(engine.resize(sample.viewport()), Verdict::Accepted);
            }
            sync_snapshot(&mut engine, &mut scene);
            let sheet = node_frame(&mut engine, &scene, "sheet");
            let header = node_frame(&mut engine, &scene, "header");
            let title = node_frame(&mut engine, &scene, "title");
            let body = node_frame(&mut engine, &scene, "body");
            #[cfg(exact_native)]
            if !detents.is_empty() {
                let id = node_id(&mut engine, "sheet");
                let (row, value) = scene.row::<exact_scene::Dialog>(id).unwrap();
                assert_eq!((row.kind, row.has_detents, value.as_str()), (1, 1, detents));
            }
            assert_eq!(header, (0., 0., width, (title.3 + 24.).max(56.)));
            assert_eq!(title.0 * 2. + title.2, width);
            assert_eq!(title.1 * 2. + title.3, header.3);
            assert!(title.0 >= 20.);
            assert_eq!(title.3 > 56., font >= 40.);
            let id = node_id(&mut engine, "title");
            let alignment = scene
                .row::<exact_scene::TextStyle>(id)
                .map(|(s, _)| s.alignment);
            assert_eq!(alignment, Some(2), "centre each line of the heading");
            assert_eq!(body.1, header.3);
            assert_eq!(sheet.3, body.1 + body.3);
        }
    }
}

#[test]
fn plain_dialog_header_survives_remount_and_respects_authored_layout() {
    let plan = compile(
        r#"style Custom:
  padding=7
component App:
  state visible = true
  action toggle:
    visible = !visible
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      if visible:
        dialog id="plain" width="100%":
          header:
            text "Title" role="heading" testId="plain"
        dialog id="custom" width="100%":
          header class=Custom:
            text "Title" role="heading" testId="custom"
        dialog id="actions" width="100%":
          header:
            text "Title" role="heading" testId="actions"
            button "Close" command="close" commandfor="actions"
"#,
    );
    for column in [StyleColumn::Ios, StyleColumn::Web] {
        let mut engine = text_engine(&plan, sample_at(320., 568.).viewport(), column);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for step in 0..3 {
            if step > 0 {
                let node = node_id(&mut engine, "toggle");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            sync_snapshot(&mut engine, &mut scene);
            if step == 1 {
                let title = engine
                    .sync(Question::Find {
                        test_id: "plain".into(),
                    })
                    .unwrap();
                assert!(matches!(title, Answered::Node(None)));
            } else {
                let mut frame = |name| node_frame(&mut engine, &scene, name);
                assert_eq!(frame("custom").0, 7.);
                assert_eq!(frame("actions").0, 0.);
                assert_eq!(frame("plain").0 >= 20., column == StyleColumn::Ios);
            }
        }
    }
}

/// UIKit's value cell puts the value beside the title where both fit, and below it where they do
/// not and at every accessibility text size. A view before the title keeps its width.
#[test]
fn a_grouped_value_moves_below_its_title_as_in_a_value_cell() {
    let title = "text \"Language\" testId=\"title\"";
    let value = "text \"English\" testId=\"value\"";
    let symbol = "image \"symbol:settings\" testId=\"lead\"";
    let tile = "column width=30 height=30 testId=\"lead\":\n            image \"symbol:settings\"";
    let long = "text \"Saturday, October 17, 2026 at 7:30 PM\" testId=\"value\"";
    let long_title = r#"text "A title that needs more than the whole line" testId="title""#;
    let cut =
        format!(r#"{long_title} white-space="nowrap" overflow="hidden" text-overflow="ellipsis""#);
    let clamped = format!("{long_title} line-clamp=1");
    let chosen = "if true:\n            text \"English\" testId=\"value\"";
    for (parts, lead, fits) in [
        (vec![title, value], None, true),
        (vec![symbol, title, value], Some(24.), true),
        (vec![tile, title, value], Some(30.), true),
        (vec![title, long], None, false),
        (vec![title, chosen], None, true),
        (vec![&format!("{cut} flex=1"), value], None, true),
        (vec![symbol, &cut, value], Some(24.), true),
        (vec![symbol, &clamped, value], Some(24.), true),
    ] {
        let parts = parts.join("\n          ");
        let plan = compile(&format!(
            "component App:\n  view:\n    list listStyle=\"inset-grouped\":\n      section:\n        row requires=\"value-row\" testId=\"row\":\n          {parts}\n"
        ));
        for font in [17., 28., 53.] {
            let mut sample = sample_at(390., 844.);
            sample.font = font;
            let mut engine = text_engine(&plan, sample.viewport(), StyleColumn::Ios);
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            sync_snapshot(&mut engine, &mut scene);
            let title = node_frame(&mut engine, &scene, "title");
            let value = node_frame(&mut engine, &scene, "value");
            if fits && font == 17. {
                assert!(
                    value.0 >= title.0 + title.2,
                    "beside at {font}: {parts} {title:?} {value:?}"
                );
            } else {
                assert!(
                    value.1 >= title.1 + title.3,
                    "below at {font}: {parts} {title:?} {value:?}"
                );
                assert_eq!(value.0, 0., "{parts}");
            }
            if let Some(width) = lead {
                let lead = node_frame(&mut engine, &scene, "lead");
                assert!(lead.2 >= width, "{lead:?} at {font}: {parts}");
            }
        }
    }
}

/// The frames of the title and the value in a grouped row. `parts` are the row's lines.
fn grouped_pair(
    attrs: &str,
    parts: &[&str],
    column: StyleColumn,
    font: f32,
) -> ((f32, f32, f32, f32), (f32, f32, f32, f32)) {
    let parts = parts.join("\n          ");
    let plan = compile(&format!(
        "style Lined:\n  align-items=\"flex-start\"\nstyle Boxy:\n  display=\"grid\"\nstyle Grow:\n  flex=1\nstyle Cut:\n  white-space=\"nowrap\"\ncomponent App:\n  state on = true\n  action flip:\n    on = !on\n  view:\n    list listStyle=\"inset-grouped\":\n      section:\n        row{attrs}:\n          {parts}\n"
    ));
    let mut sample = sample_at(390., 844.);
    sample.font = font;
    let mut engine = text_engine(&plan, sample.viewport(), column);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    (
        node_frame(&mut engine, &scene, "title"),
        node_frame(&mut engine, &scene, "value"),
    )
}

const TITLE: &str = "text \"Title\" testId=\"title\"";
const VALUE: &str = "text \"Value\" testId=\"value\"";

/// Two texts in the author's own columns stay in them, the row's direction, gap and alignment hold,
/// and the Mac keeps a value beside its title.
#[test]
fn a_grouped_row_keeps_the_layout_its_author_gave_it() {
    let ios = StyleColumn::Ios;
    let (title, value) = (
        |more: &str| format!("{TITLE}{more}"),
        |more: &str| format!("{VALUE}{more}"),
    );
    for font in [17., 28.] {
        let sometimes = format!("if on:\n            {}", value(" flex=1"));
        for value in [value(" flex=1"), value(" class=Grow"), sometimes] {
            let (title, value) = grouped_pair("", &[&title(" flex=1"), &value], ios, font);
            assert_eq!((title.2, title.1), (value.2, value.1), "halves at {font}");
        }
        let field = "input aria-label=\"Name\"";
        let (title, value) = grouped_pair("", &[TITLE, VALUE, field], ios, font);
        assert!(value.0 > title.0 && value.1 == title.1, "labels at {font}");
        let (title, value) = grouped_pair(" class=Boxy", &[TITLE, VALUE], ios, font);
        assert_eq!((title.2, title.0), (value.2, value.0), "a grid at {font}");
        let (title, value) = grouped_pair(
            " flex-direction=\"row-reverse\"",
            &[TITLE, VALUE],
            ios,
            font,
        );
        assert!(
            value.0 < title.0 && value.1 == title.1,
            "reversed at {font}"
        );
    }
    let snug = title(" flex-grow=0");
    let (title_, value_) = grouped_pair(" gap=20", &[&snug, VALUE], ios, 17.);
    assert_eq!(value_.0, title_.0 + title_.2 + 20.);
    let (title_, value_) =
        grouped_pair(" class=Lined", &[&title(" font-size=34"), VALUE], ios, 17.);
    assert!(
        value_.0 > title_.0 && value_.1 == title_.1,
        "{title_:?} {value_:?}"
    );
    let (title_, value_) = grouped_pair("", &[TITLE, &value(" width=300")], StyleColumn::Mac, 17.);
    assert!(value_.0 >= title_.0 + title_.2, "{title_:?} {value_:?}");
}

/// Where an author sizes a title or hides something beside it, the pair still stacks.
#[test]
fn a_grouped_value_moves_below_a_title_with_a_size_of_its_own() {
    let long = "text \"A title that needs more than the line\" testId=\"title\"";
    let title = |more: &str| format!("{long}{more}");
    let chosen = format!(
        "if on:\n            {}\n          else:\n            text \"Other\"",
        title(" flex=1")
    );
    for (parts, name) in [
        (vec![title(" flex=1"), VALUE.into()], "flex"),
        (
            vec![title(" class=Grow"), VALUE.into()],
            "a class with flex",
        ),
        (
            vec![title(" class=Cut white-space=\"normal\""), VALUE.into()],
            "a cut taken back",
        ),
        (
            vec![title(" flex=1"), format!("{VALUE} flex=\"none\"")],
            "a fixed value",
        ),
        (
            vec![title(" flex=1"), format!("{VALUE} width=60")],
            "a wide value",
        ),
        (
            vec![
                title(""),
                "text \"No\" display=\"none\"".into(),
                VALUE.into(),
            ],
            "a hidden text",
        ),
        (vec![chosen, VALUE.into()], "a chosen title"),
    ] {
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        for font in [17., 28.] {
            let attrs = " requires=\"value-row\"";
            let (title, value) = grouped_pair(attrs, &parts, StyleColumn::Ios, font);
            assert!(
                value.1 >= title.1 + title.3,
                "{name} at {font}: {title:?} {value:?}"
            );
        }
    }
}

/// A value that grows takes the room its title leaves, as a `LabeledContent` value does. With less
/// than 5rem left it moves below the title, except on the Mac.
#[test]
fn a_growing_value_takes_the_room_beside_its_title() {
    use StyleColumn::{Ios, Mac, Material, Web};
    let value = r#"text "us-west-2.internal.example.com/a/long/path/for/every/width" testId="value" white-space="nowrap" overflow="hidden" text-overflow="ellipsis""#;
    let grown = format!("{value} flex=1");
    let titled = |words: &str| format!("text \"{words}\" testId=\"title\"");
    let short = titled("Server");
    let pair = format!(
        "dl:\n            dt testId=\"title\":\n              text \"Server\"\n            dd flex=1 testId=\"value\":\n              {}",
        value.replace(" testId=\"value\"", "")
    );
    let chosen = format!("if true:\n            {grown}\n          else:\n            {grown}");
    let stack = "column testId=\"title\":\n            text \"Server\"\n            text \"Main\"";
    for (parts, letters, fits) in [
        (vec![short.clone(), grown.clone()], 6, true),
        (vec![short.clone(), format!("{grown} min-width=0")], 6, true),
        (vec![short.clone(), format!("{value} class=Grow")], 6, true),
        (
            vec![short.clone(), format!("{value} flex=\"1 1 0\"")],
            6,
            true,
        ),
        (vec![short.clone(), chosen], 6, true),
        (
            vec![format!("{short} flex-shrink=0"), grown.clone()],
            6,
            true,
        ),
        (vec![format!("{short} class=Cut"), grown.clone()], 6, true),
        (
            vec!["image \"symbol:settings\"".into(), short, grown.clone()],
            6,
            true,
        ),
        (vec![stack.into(), grown.clone()], 6, true),
        (vec![pair], 6, true),
        (
            vec![titled("Primary database server"), grown.clone()],
            23,
            true,
        ),
        (
            vec![titled("The primary database server of"), grown.clone()],
            30,
            false,
        ),
        (
            vec![
                titled("The primary database server of"),
                format!("{grown} min-width=0"),
            ],
            30,
            false,
        ),
    ] {
        let plan = compile(&format!(
            "style Grow:\n  flex=1\nstyle Cut:\n  white-space=\"nowrap\"\ncomponent App:\n  view:\n    list listStyle=\"inset-grouped\":\n      section:\n        row:\n          {}\n",
            parts.join("\n          ")
        ));
        for (column, font) in [
            (Ios, 17.),
            (Ios, 53.),
            (Mac, 13.),
            (Material, 16.),
            (Web, 16.),
        ] {
            let mut sample = sample_at(390., 844.);
            sample.font = font;
            let mut engine = text_engine(&plan, sample.viewport(), column);
            engine.open("/").unwrap();
            let mut scene = Snapshot::default();
            sync_snapshot(&mut engine, &mut scene);
            let title = node_frame(&mut engine, &scene, "title");
            let value = node_frame(&mut engine, &scene, "value");
            let node = node_id(&mut engine, "value");
            let line = scene.item(scene.parent(node).unwrap()).unwrap().node.width;
            let at = format!("{column:?} {font} {parts:?}: {title:?} {value:?} in {line}");
            assert!(
                (value.0 + value.2 - line).abs() < 0.1,
                "fills the line: {at}"
            );
            if font == 53. || !fits && column != Mac {
                assert!(value.0 == 0. && value.1 >= title.1 + title.3, "below: {at}");
            } else {
                assert_eq!(title.2, letters as f32 * font / 2., "its words: {at}");
                assert!(value.1 < title.1 + title.3, "beside: {at}");
                assert!(value.2 >= 5. * font, "{at}");
            }
        }
    }
}

/// UICollectionViewListCell with one body label on a 3x phone.
#[test]
fn grouped_row_tracks_the_uikit_cell_at_each_body_size() {
    let plan = compile(
        r#"style Tall:
  height=120
style Plain:
  color="red"
component App:
  state tall = false
  action toggle:
    tall = !tall
  view:
    list listStyle="inset-grouped":
      section:
        row testId="row":
          text "Trail"
        row testId="choice" class=(tall ? Tall : Plain):
          text "Trail"
        column testId="tinted" background-color="red":
          text "Trail" testId="label"
        row testId="custom" min-height=120:
          text "Trail"
        button "Toggle" testId="toggle" press=toggle
"#,
    );
    let at = |font| Viewport {
        width: 402.,
        height: 874.,
        font,
    };
    let mut inputs = grid_host(at(17.), Some(20.33));
    inputs.column = StyleColumn::Ios;
    let mut engine = CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    for (font, height) in [
        (14., 49.),
        (15., 50.),
        (16., 51.),
        (17., 52.),
        (19., 54.),
        (21., 56.),
        (23., 59.),
        (28., 63.667),
        (33., 69.667),
        (40., 78.),
        (47., 86.333),
        (53., 93.333),
    ] {
        assert_eq!(engine.resize(at(font)), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        let row = node_frame(&mut engine, &scene, "row").3;
        assert!((row - height).abs() <= 1. / 3., "{font}: {row} vs {height}");
        assert_eq!(node_frame(&mut engine, &scene, "custom").3, 120.);
        assert_eq!(node_frame(&mut engine, &scene, "choice").3, row);
        let label = node_frame(&mut engine, &scene, "label").3;
        assert_eq!(
            node_frame(&mut engine, &scene, "tinted").3,
            label.max(52.),
            "{font}"
        );
    }
    for expected in [120., node_frame(&mut engine, &scene, "row").3] {
        let node = node_id(&mut engine, "toggle");
        assert_eq!(
            engine.post(exact_engine_api::Event::Press { node }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(node_frame(&mut engine, &scene, "choice").3, expected);
    }
}

#[test]
fn scaled_fonts_remeasure_below_a_fixed_parent_and_keep_their_own_weight() {
    let plan = compile(
        r#"component App:
  view:
    column font-size=12:
      text "東京駅" font-family="serif" lang="ja" font-size="-exact-scaled(20px, -exact-title2)" testId="station"
      text "駅前" font-size="-exact-scaled(21px, -exact-headline)" testId="street"
"#,
    );
    let mut sample = sample_at(390., 844.);
    for column in [StyleColumn::Mac, StyleColumn::Ios] {
        let ios = column == StyleColumn::Ios;
        sample.font = if ios { 17. } else { 13. };
        let mut engine = text_engine(&plan, sample.viewport(), column);
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        // UIFontMetrics.scaledFont, from Large through all twelve categories and back.
        for (body, title, headline) in [
            (17., 20., 21.),
            (14., 17., 18.),
            (15., 18., 19.),
            (16., 19., 20.),
            (19., 21., 23.),
            (21., 23., 25.),
            (23., 24., 28.),
            (28., 29., 32.),
            (33., 34., 38.),
            (40., 37., 46.),
            (47., 42., 49.),
            (53., 47., 59.),
            (17., 20., 21.),
        ] {
            if ios {
                sample.font = body;
                assert_eq!(engine.resize(sample.viewport()), Verdict::Accepted);
            }
            sync_snapshot(&mut engine, &mut scene);
            for (name, points) in [("station", title), ("street", headline)] {
                let id = node_id(&mut engine, name);
                let font = scene
                    .row::<exact_scene::Font>(id)
                    .map(|(f, _)| f.size)
                    .unwrap_or(sample.font);
                assert_eq!(font, points, "{name} at {body}");
                assert_eq!(node_frame(&mut engine, &scene, name).3, points);
                let weight = scene
                    .row::<exact_scene::TextStyle>(id)
                    .map_or(0, |(s, _)| s.weight);
                assert_eq!(weight, 0);
            }
            if !ios {
                break;
            }
        }
    }
}

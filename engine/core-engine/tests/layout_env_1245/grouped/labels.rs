use super::*;
use exact_scene::{Font, Heading, TextStyle};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// The styles that decide where a text's lines break and how high they are.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    size: f32,
    weight: u32,
    #[cfg(exact_typography)]
    typography: Typography,
}
/// The styles only a scene with typography rows carries.
#[cfg(exact_typography)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Typography {
    slant: u32,
    family: u32,
    numeric: u32,
    spacing: f32,
    line_height: Option<f32>,
}

/// Records the styles each text is measured with.
#[derive(Default, Clone)]
struct Measured(Rc<RefCell<BTreeMap<String, Face>>>);
impl exact_engine_api::StyledPlatform for Measured {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> exact_engine_api::Metrics {
        let run = &r.runs[0];
        let face = Face {
            size: run.style.font_size,
            weight: run.style.font_weight.into(),
            #[cfg(exact_typography)]
            typography: Typography {
                slant: run.style.font_style as u32,
                family: run.style.font_family.into(),
                numeric: run.style.font_variant_numeric.into(),
                spacing: run.style.letter_spacing,
                line_height: run.style.line_height,
            },
        };
        self.0.borrow_mut().insert(run.text.to_string(), face);
        exact_engine_api::Metrics::new(60., 20., 16.)
    }
}

/// The styles a host draws `node` with. A text without a size row takes the host's body size,
/// and one without a weight the regular weight.
fn drawn(scene: &Snapshot, node: u32, body: f32) -> Face {
    let heading = scene.row::<Heading>(node).map(|(row, _)| *row);
    let style = scene.row::<TextStyle>(node).map(|(row, _)| *row);
    let style = style.unwrap_or_default();
    let size = scene.row::<Font>(node).map(|(row, _)| row.size);
    let weight = heading.map_or(style.weight, |row| row.weight);
    Face {
        size: heading.map(|row| row.size).or(size).unwrap_or(body),
        weight: if weight == 0 { 400 } else { weight },
        #[cfg(exact_typography)]
        typography: Typography {
            slant: style.slant,
            family: style.family,
            numeric: style.numeric,
            spacing: style.spacing,
            line_height: (style.line_height_set == 1).then_some(style.line_height),
        },
    }
}

/// Every text whose font the compiler's style sheet decides, beside the same text under
/// styles its author wrote.
const TEXTS: &str = r#"
component App:
  state long = false
  action toggle:
    long = !long
  view:
    scroll flex=1:
      list listStyle="inset-grouped" height=900:
        section:
          header:
            text "Header"
          row:
            text "Title"
            text "Value"
          row:
            column:
              text "Lead"
              text "Subtitle"
          column:
            text "Stack lead"
            text "Stack second"
          row:
            text "Chosen"
            image "symbol:checkmark"
          row:
            button "Toggle" testId="toggle" press=toggle
          footer:
            text (long ? "@LONG" : "Footer")
        section:
          header font-size=22 font-weight=500 line-height="30px" letter-spacing=1:
            text "Authored header"
          row font-size=15:
            text "Authored title"
            text "Authored value"
          footer font-size=20 font-style="italic":
            text "Authored footer"
        section font-size=19:
          row:
            text "Title under an author's size"
          footer:
            text "Own size" font-size=11
        section font-size=19:
          row:
            text "Alone"
          footer:
            text "Footer under an author's size"
      h1 "First heading"
      h2 "Second heading"
      h3 "Third heading"
      h4 "Fourth heading"
      h5 "Fifth heading"
      h6 "Sixth heading"
      h2 "Authored heading" font-size=31 font-weight=300
      text "Plain"
      strong "Strong"
      em "Slanted"
      button appearance="none" press=toggle:
        text "Painted button"
      table:
        tr:
          th:
            text "Heading cell"
          td:
            text "Cell"
"#;

const LONG: &str = "Dictation or an emoji will replace your selection.";

#[test]
fn texts_are_drawn_with_the_styles_they_are_measured_with() {
    let plan = compile(&TEXTS.replace("@LONG", LONG));
    for metric in exact_schema::METRICS {
        let of_text = metric.name.ends_with("-font") || metric.name.ends_with("-weight");
        if metric.name.starts_with("grouped-") && of_text {
            let name = format!("-exact-{}", metric.name);
            assert!(
                (0..plan.strings.len()).any(|id| plan.strings[id] == name),
                "no text here shows {name}"
            );
        }
    }
    for (column, body, footer, subtitle) in
        [(Column::Ios, 17., 13., 15.), (Column::Mac, 13., 11., 11.)]
    {
        let at = |font| Viewport {
            width: 402.,
            height: 780.,
            font,
        };
        let measured = Measured::default();
        let mut inputs = host(at(body));
        inputs.column = column;
        inputs.platform = Box::new(measured.clone());
        let mut engine =
            CoreEngine::product(&plan, 1, inputs, exact_core_link::dynamic(column)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        sync_snapshot(&mut engine, &mut scene);
        let size = |text: &str| measured.0.borrow()[text].size;
        let compare = |scene: &Snapshot, body: f32, step: &str| {
            let mut texts = 0;
            for (node, (_, text)) in scene.rows::<Text>().iter() {
                if let Some(face) = measured.0.borrow().get(text) {
                    let drawn = drawn(scene, *node as u32, body);
                    assert_eq!(drawn, *face, "{column:?} {step}: {text}");
                    texts += 1;
                }
            }
            assert_eq!(texts, 30, "{column:?} {step}");
        };
        compare(&scene, body, "at first");
        assert_eq!(size("Footer"), footer, "{column:?}");
        assert_eq!(size("Subtitle"), subtitle, "{column:?}");
        assert_eq!(size("Own size"), 11.);

        // A row's title has the size a host draws by itself: an ordinary list sends none.
        let shows = |scene: &Snapshot, text: &str| {
            let mut rows = scene.rows::<Text>().iter();
            rows.find(|(_, (_, shown))| shown == text)
                .map(|(node, _)| *node as u32)
        };
        for text in ["Title", "Value", "Lead", "Stack lead", "Chosen", "Plain"] {
            let node = shows(&scene, text).unwrap();
            assert!(scene.row::<Font>(node).is_none(), "{column:?}: {text}");
        }

        press_toggle(&mut engine);
        sync_snapshot(&mut engine, &mut scene);
        assert!(shows(&scene, LONG).is_some(), "{column:?}");
        compare(&scene, body, "with a longer footer");
        for larger in [33., body] {
            assert_eq!(engine.resize(at(larger)), Verdict::Accepted);
            sync_snapshot(&mut engine, &mut scene);
            assert_eq!(size("Title"), larger, "{column:?}");
            assert_eq!(size(LONG) == footer, larger == body, "{column:?}");
            compare(&scene, larger, &format!("at a body of {larger}"));
        }
    }
}

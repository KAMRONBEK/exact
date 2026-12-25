//! `lh` is the used line height of the element that a length is written on.
use super::super::{find, host, present, Engine, Event, Snapshot, Verdict, VIEWPORT};

const DEFINITIONS: &str = r#"component App
  state size = SIZE
  state leading = "normal"
  state nothing = ""
  action grow
    size = 30
  action space
    leading = "40px"
  view
    column width=220 font-size=size line-height=leading testId="list"
      text nothing min-height="2lh" line-clamp=2 testId="empty"
      text "Short" min-height="2lh" line-clamp=2 testId="short"
      text "A definition that wraps onto a second line" min-height="2lh" line-clamp=2 testId="wrapped"
      text "A definition that is not clamped takes the lines that it needs, here more than two" min-height="2lh" testId="taller"
      text "Short" min-height="calc(2lh + 4px)" testId="sum"
      view padding-top="1lh" font-size=10 line-height="normal" testId="own"
      button "Grow" testId="grow" press=grow
      button "Space" testId="space" press=space
"#;

fn heights(engine: &mut exact_core_engine::CoreEngine, scene: &Snapshot) -> Vec<f32> {
    ["empty", "short", "wrapped", "taller", "sum", "own"]
        .map(|id| {
            let node = find(engine, id).unwrap_or_else(|| panic!("{id}"));
            scene.item(node).unwrap().node.height
        })
        .to_vec()
}

fn opened(size: u32) -> (exact_core_engine::CoreEngine, Snapshot) {
    let source = DEFINITIONS.replace("SIZE", &size.to_string());
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e}"));
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    (engine, scene)
}

/// The measurer answers one font size for a line, and 11 points for a character of 22.
#[test]
fn a_label_reserves_lines_of_its_own_font() {
    let (mut engine, mut scene) = opened(22);
    assert_eq!(
        heights(&mut engine, &scene),
        [44., 44., 44., 110., 48., 10.]
    );
    // The text stays, and a larger font reserves larger lines.
    let mut press = |engine: &mut exact_core_engine::CoreEngine, id| {
        let node = find(engine, id).unwrap();
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        present(engine, &mut scene);
        heights(engine, &scene)
    };
    let grown = press(&mut engine, "grow");
    assert_eq!(grown[..3], [60.; 3]);
    assert_eq!(grown[4..], [64., 10.]);
    let (mut fresh, scene_of_fresh) = opened(30);
    assert_eq!(grown, heights(&mut fresh, &scene_of_fresh));
    // A declared line height is the element's `lh`.
    let spaced = press(&mut engine, "space");
    assert_eq!([spaced[0], spaced[1], spaced[4]], [80., 80., 84.]);
}

const PLACES: &str = r#"component App
  view
    column align-items="stretch" width=300 line-height="24px"
      row width=300 height=60 position="relative"
        view flex-basis="2lh" flex-grow=0 flex-shrink=0 testId="basis"
        view position="absolute" top="1lh" left="2lh" width=10 height=10 testId="offset"
      view padding-inline="1lh" margin-inline-start="1lh" testId="inline"
        view height=10 testId="inside"
      view height=10 margin-top="calc(space.md + 1lh)" testId="token"
      view height=10 margin-top="space.md" testId="after"
"#;

/// Every property that keeps the unit until layout resolves it there.
#[test]
fn a_line_is_the_elements_own_in_every_place() {
    let plan = contract::compile(PLACES).unwrap_or_else(|e| panic!("{e}"));
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let [basis, offset, inline, inside, token, after] =
        ["basis", "offset", "inline", "inside", "token", "after"].map(|id| {
            let node = find(&mut engine, id).unwrap();
            let node = scene.item(node).unwrap().node;
            [node.x, node.y, node.width]
        });
    assert_eq!(basis[2], 48.);
    assert_eq!(offset[..2], [basis[0] + 48., basis[1] + 24.]);
    assert_eq!([inline[0], inline[2]], [24., 300. - 24.]);
    assert_eq!([inside[0], inside[2]], [24., 300. - 24. - 48.]);
    let token_alone = after[1] - (token[1] + 10.);
    assert_eq!(token[1] - (inline[1] + 10.), token_alone + 24.);
}

/// A platform whose fonts have lines of `line` times the size, and whose editors have chrome.
struct Faces(std::rc::Rc<std::cell::Cell<f32>>);

impl exact_engine_api::StyledPlatform for Faces {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> exact_engine_api::Metrics {
        let size = r.runs[0].style.font_size;
        exact_engine_api::Metrics::new(size, size * self.0.get(), size)
    }
    fn measure_field(&self, r: &exact_scene::text::Measurement<'_>) -> exact_engine_api::Metrics {
        let size = r.runs[0].style.font_size;
        exact_engine_api::Metrics::new(size, size * self.0.get() + 20., size)
    }
}

/// A field's line is its font's, without the editor around it. Lines follow the reader's text
/// size and a face that arrives late.
#[test]
fn a_line_follows_the_font_and_not_the_editor() {
    let source = r#"component App
  view
    column align-items="start"
      input value="" aria-label="Code" font-size=10 width="10lh" testId="field"
      text "Named" font="-exact-body" min-height="3lh" testId="named"
      view font-size=10 padding-left="1lh" testId="box"
"#;
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e}"));
    let line = std::rc::Rc::new(std::cell::Cell::new(1.5));
    let inputs = exact_core_engine::HostInputs {
        platform: Box::new(Faces(line.clone())),
        ..host(VIEWPORT)
    };
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let mut sizes = |engine: &mut exact_core_engine::CoreEngine| {
        present(engine, &mut scene);
        let [field, named] = ["field", "named"].map(|id| {
            let node = find(engine, id).unwrap();
            scene.item(node).unwrap().node
        });
        [field.width, named.height]
    };
    let first = sizes(&mut engine);
    assert_eq!(first[0], 150.);
    let node = find(&mut engine, "box").unwrap();
    assert_eq!(engine.terminal_padding(node), Some([0., 0., 0., 15.]));
    // Layout is current before the next frame. A resize would solve every calculation again.
    line.set(2.);
    engine.set_layout_env_revision(1);
    assert_eq!(engine.terminal_padding(node), Some([0., 0., 0., 20.]));
    let larger = super::super::Viewport {
        font: 2. * VIEWPORT.font,
        ..VIEWPORT
    };
    assert_eq!(engine.resize(larger), Verdict::Accepted);
    let grown = sizes(&mut engine);
    assert_eq!(grown[0], 200.);
    assert!(grown[1] > first[1] / 1.5 * 2., "{first:?} {grown:?}");
}

/// A host that draws a box's inside itself gets the padding that layout resolved. The platform's
/// button does not inherit a line height, so its line is the normal one of its font.
#[test]
fn a_host_reads_the_padding_that_a_line_gives() {
    let source = r#"component App
  state pressed = false
  action press
    pressed = true
  view
    column line-height="20px" padding-left="1lh" padding-top=4 testId="box"
      button "Go" appearance="auto" press=press padding-left="2lh" testId="go"
"#;
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e}"));
    let inputs = exact_core_engine::HostInputs {
        platform: Box::new(Faces(std::rc::Rc::new(std::cell::Cell::new(1.5)))),
        ..host(VIEWPORT)
    };
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let node = find(&mut engine, "box").unwrap();
    assert_eq!(engine.terminal_padding(node), Some([4., 0., 0., 20.]));
    #[cfg(exact_native)]
    {
        let node = find(&mut engine, "go").unwrap();
        let (face, _) = scene.row::<exact_scene::ButtonFace>(node).unwrap();
        assert_eq!((face.inset_left, face.flags & 15), (48., 8));
    }
}

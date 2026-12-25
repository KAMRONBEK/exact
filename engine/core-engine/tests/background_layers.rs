#![cfg(exact_background_layers)]
//! The rows a native host gets for a `background-image` with radial gradients or several layers.

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::StyleColumn;
use exact_engine_api::{Answered, Engine, Event, Question, StyledPlatform, Verdict, Viewport};
use exact_scene::{Acknowledgement, GradientStop, LinearGradient, Metrics, Snapshot};

struct Text;
impl StyledPlatform for Text {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(40., 20., 15.)
    }
}

const APP: &str = r##"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column:
      button "Next" testId="next" press=next
      view testId="panel" width=(step == 0 ? 120 : 200) height=(step == 0 ? 80 : 100) background-image=(step < 2 ? "linear-gradient(45deg, red, blue), radial-gradient(circle at 25% 50%, lime, blue), radial-gradient(circle, white, light-dark(red, black) 70%)" : step == 2 ? "linear-gradient(90deg, red, blue)" : "none")
      view testId="flat" width=40 height=20 background-image="radial-gradient(0px 10px, red, blue)"
"##;

/// The start and end, in points, of a layer in a box.
fn points([x, y, u, v]: [f32; 4], [w, h]: [f32; 2]) -> [f32; 4] {
    [x * w, y * h, u * w, v * h]
}

fn near(got: [f32; 4], want: [f32; 4]) {
    assert!(
        got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3),
        "{got:?} instead of {want:?}"
    );
}

#[test]
fn a_resize_moves_every_layer_and_one_linear_gradient_drops_them() {
    let host = HostInputs {
        column: StyleColumn::Ios,
        platform: Box::new(Text),
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
    };
    let mut engine = CoreEngine::new(contract::compile(APP).unwrap(), 1, host).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let mut publish = |engine: &mut CoreEngine| {
        let revision = engine.take_revision().unwrap().unwrap();
        scene.apply(&revision).unwrap();
        assert_eq!(
            engine.acknowledge(Acknowledgement {
                session: revision.header.session,
                generation: revision.header.generation,
                revision: revision.header.revision,
            }),
            Verdict::Accepted
        );
        scene.clone()
    };
    let first = publish(&mut engine);
    let mut find = |name: &str| match engine.sync(Question::Find {
        test_id: name.into(),
    }) {
        Ok(Answered::Node(Some(id))) => id,
        _ => panic!("missing {name}"),
    };
    let [next, panel, flat] = ["next", "panel", "flat"].map(&mut find);

    // An ellipse without a width paints its last colour across the box.
    let row = first.row::<LinearGradient>(flat).unwrap().0;
    assert_eq!((row.radial, row.above_count), (1, 0));
    near(
        points([row.start_x, row.start_y, row.end_x, row.end_y], [40., 20.]),
        [20., 10., 20.001, 10.001],
    );

    let mut scene = first;
    for size @ [w, h] in [[120., 80.], [200., 100.]] {
        let row = scene.row::<LinearGradient>(panel).unwrap().0;
        // The last declared layer is at the bottom, and the first one paints last.
        assert_eq!((row.radial, row.above_count), (0b011, 2));
        let far = f32::hypot(w / 2., h / 2.);
        near(
            points([row.start_x, row.start_y, row.end_x, row.end_y], size),
            [w / 2., h / 2., w / 2. + far, h / 2. + far],
        );
        assert_eq!(row.light.stops[1], GradientStop::new(0.7, 0xff0000ff));
        assert_eq!(row.dark.stops[1], GradientStop::new(0.7, 0x000000ff));
        let [middle, top, unused] = row.above;
        let far = f32::hypot(w * 0.75, h / 2.);
        near(
            points(
                [middle.start_x, middle.start_y, middle.end_x, middle.end_y],
                size,
            ),
            [w / 4., h / 2., w / 4. + far, h / 2. + far],
        );
        assert_eq!(middle.light.stops[0].rgba, 0x00ff00ff);
        // Both ends are as far from the centre along each axis as `45deg` asks.
        let reach = (w + h) / 4.;
        near(
            points([top.start_x, top.start_y, top.end_x, top.end_y], size),
            [
                w / 2. - reach,
                h / 2. + reach,
                w / 2. + reach,
                h / 2. - reach,
            ],
        );
        assert_eq!(top.light.stops[0].rgba, 0xff0000ff);
        assert_eq!(unused.light.count, 0);
        assert_eq!(engine.post(Event::Press { node: next }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        scene = publish(&mut engine);
    }
    let row = scene.row::<LinearGradient>(panel).unwrap().0;
    assert_eq!((row.radial, row.above_count), (0, 0));
    near(
        [row.start_x, row.start_y, row.end_x, row.end_y],
        [0., 0.5, 1., 0.5],
    );
    assert_eq!(engine.post(Event::Press { node: next }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    assert!(publish(&mut engine).row::<LinearGradient>(panel).is_none());
}

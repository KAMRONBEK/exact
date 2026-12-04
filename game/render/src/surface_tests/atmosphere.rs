//! The ground grid, fog and bloom each change the fixture's picture.
use super::*;
use crate::test_game::{Fixture, Options};
use exact_game::{Actions, Material};

struct Atmosphere;
impl Game for Atmosphere {
    type Args = Options;
    const ID: &'static str = Fixture::ID;
    fn actions() -> Actions {
        Fixture::actions()
    }
    fn setup(w: &mut World, args: &Options) {
        Fixture::setup(w, args);
        w.insert_resource(exact_game::Environment::default());
    }
    fn tick(w: &mut World, input: &Input, args: &Options) {
        Fixture::tick(w, input, args);
    }
}

/// `sim` restored into `surface` and drawn once its programs are compiled: a
/// primitive program's fallback and its specialization can round one byte
/// apart, and which of them a later frame draws depends on the worker's timing.
fn shown(
    gpu: &Gpu,
    surface: &mut WorldSurface<Atmosphere>,
    sim: &Sim<Atmosphere>,
    name: &str,
) -> fixture::Pixels {
    let frame = Frame {
        width: 640.,
        height: 360.,
        ..frame(0.)
    };
    surface
        .restore(&sim.save().unwrap(), Restore::Open)
        .unwrap();
    fixture::render(gpu, surface, &frame).unwrap();
    surface
        .renderer_for_test()
        .unwrap()
        .pipelines
        .wait_specializations();
    let (pixels, _) = fixture::render(gpu, surface, &frame).unwrap();
    assert!(surface.error().is_none(), "{:?}", surface.error());
    pixels.save(name);
    pixels
}

/// Pixels whose red channel differs by more than `by`.
fn differ(a: &fixture::Pixels, b: &fixture::Pixels, by: u8) -> usize {
    a.data
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.data.as_chunks::<4>().0)
        .filter(|(a, b)| a[0].abs_diff(b[0]) > by)
        .count()
}

#[test]
fn fixture_grid_fog_and_bloom() {
    let Some(gpu) = gpu() else { return };
    let mut sim = Sim::<Atmosphere>::new(Options {
        seed: 7,
        paused: false,
        restart: false,
    })
    .unwrap();
    // The r5 consumer leaves its ground unnamed. Identify its plane structurally.
    let ground = sim
        .world()
        .query::<&Mesh>()
        .iter()
        .find_map(|(e, mesh)| matches!(mesh, Mesh::Plane { .. }).then_some(e))
        .expect("fixture ground plane");
    // This render fixture opts into a grid; the consumer's ground is plain.
    sim.world_mut()
        .get_mut::<Material>(ground)
        .unwrap()
        .grid_spacing = 1.0;
    let player = sim.world().named("player").unwrap();
    sim.world_mut()
        .teleport(player, Transform::at(8.0, 0.9, 0.0));
    sim.tap("KeyE");
    sim.run(1000.0);
    let mut surface = WorldSurface::<Atmosphere>::default();
    surface
        .bind(
            &[Value::Number(7.0), Value::Bool(false), Value::Bool(false)],
            None,
        )
        .unwrap();
    let pixels = shown(&gpu, &mut surface, &sim, "beacons-defaults");
    assert!(pixels.data.as_chunks::<4>().0.iter().any(|p| p[0] > 200));
    assert_eq!(
        surface
            .sim()
            .unwrap()
            .world()
            .get::<Material>(ground)
            .unwrap()
            .grid_spacing,
        1.0
    );
    sim.world_mut()
        .get_mut::<Material>(ground)
        .unwrap()
        .grid_spacing = 0.0;
    let plain = shown(&gpu, &mut surface, &sim, "beacons-without-grid");
    let changed = differ(&pixels, &plain, 3);
    assert!(
        changed > 1000,
        "grid must add visible detail: {changed} pixels"
    );
    // At a distance, unresolved lines retain their mean instead of disappearing.
    sim.world_mut()
        .get_mut::<Material>(ground)
        .unwrap()
        .grid_spacing = 0.001;
    let distant = shown(&gpu, &mut surface, &sim, "beacons-distant-grid");
    let brighter = distant
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .zip(plain.data.as_chunks::<4>().0)
        .filter(|(a, b)| i16::from(a[0]) > i16::from(b[0]) + 3)
        .count();
    assert!(
        brighter > 1000,
        "unresolved grid retains its lined mean: {brighter}"
    );
    sim.world_mut()
        .get_mut::<Material>(ground)
        .unwrap()
        .grid_spacing = 0.0;
    sim.world_mut().get_mut::<Material>(ground).unwrap().color[3] = -2.0;
    assert!(
        plain.data == shown(&gpu, &mut surface, &sim, "beacons-negative-alpha").data,
        "negative alpha must not enable a grid"
    );

    sim.world_mut().insert_resource(exact_game::Environment {
        fog: None,
        ..Default::default()
    });
    let clear = shown(&gpu, &mut surface, &sim, "beacons-no-fog");
    assert!(differ(&plain, &clear, 3) > 1000);
    sim.world_mut().insert_resource(exact_game::Environment {
        bloom: None,
        ..Default::default()
    });
    let dark = shown(&gpu, &mut surface, &sim, "beacons-no-bloom");
    assert!(differ(&plain, &dark, 1) > 50);
}

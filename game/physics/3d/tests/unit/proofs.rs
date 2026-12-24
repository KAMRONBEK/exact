//! What a sweep proves of a pair stands until a path of the pair changes, so
//! an event elsewhere takes nothing back, in either order of the pairs
//! (LLP 1188 D4). Each scene is one substep of 1/60 s without gravity.
use crate::*;
use exact_game_core::{Entity, Game, Identity, Input, Registration, Sim, Transform, World};
use exact_game_math::{Pose, Quat};

struct Tank;
impl Game for Tank {
    type Args = ();
    fn registration() -> Registration {
        crate::register(Registration::new().hz(60))
    }
    fn setup(w: &mut World, _: &()) {
        initialize(w, Some(Limits::sized(64, 512, 16)));
        let mut c = w.resource_mut::<PhysicsConfig>();
        (c.substeps, c.contact_hertz) = (1, 12.);
    }
    fn tick(w: &mut World, _: &Input, _: &()) {
        step(w).unwrap();
    }
}
fn at(x: f32, y: f32, z: f32) -> Pose {
    Pose {
        translation: Vec3::new(x, y, z),
        ..Pose::IDENTITY
    }
}
fn ball(w: &mut World, radius: f32, at: Pose, velocity: Vec3) -> Entity {
    let mut d = BodyDef::new(Motion::Dynamic, at);
    d.swept = true;
    d.gravity_scale = 0.;
    d.linear_velocity = velocity;
    d.material.restitution = 0.;
    spawn_body(w, d, &[BodyShape::new(Shape::Sphere { radius })]).unwrap()
}
/// A ball that strikes a fixed one after `reach` of its flight at 60 units a second.
fn strike(w: &mut World, z: f32, reach: f32) {
    ball(w, 0.5, at(0., 0., z), Vec3::X * 60.);
    let d = BodyDef::new(Motion::Static, at(1. + reach, 0., z));
    spawn_body(w, d, &[BodyShape::new(Shape::Sphere { radius: 0.5 })]).unwrap();
}
type Seen = Vec<(Vec3, [f32; 3])>;
/// The bodies of `scene` after one step, alone, before and after `other` was added.
fn seen(scene: impl Fn(&mut World) -> Vec<Entity>, other: impl Fn(&mut World)) -> [Seen; 3] {
    [None, Some(false), Some(true)].map(|first| {
        let mut sim = Sim::new::<Tank>((), 1, Identity::default()).unwrap();
        let bodies = sim.edit(|w| {
            if first == Some(true) {
                other(w);
            }
            let bodies = scene(w);
            if first == Some(false) {
                other(w);
            }
            bodies
        });
        sim.step(1);
        let w = sim.world();
        bodies
            .into_iter()
            .map(|e| {
                let v = w.require::<Velocity3D>(e).linear;
                (w.require::<Transform>(e).0.translation, v)
            })
            .collect()
    })
}

/// The box turns into a parcel it already touches within the slop.
#[test]
fn a_box_turning_into_a_parcel_pushes_it_whatever_happens_elsewhere() {
    for height in [0.7494, 0.7498] {
        let [alone, after, before] = seen(
            |w| {
                let parcel = ball(w, 0.5, at(0., height, 0.), Vec3::ZERO);
                let d = BodyDef::new(Motion::Kinematic, Pose::IDENTITY);
                let half = Vec3::new(1., 0.25, 0.5);
                let block = spawn_body(w, d, &[BodyShape::new(Shape::Box { half })]).unwrap();
                let turned = Pose {
                    rotation: Quat::from_axis_angle(Vec3::Z, 0.1),
                    ..Pose::IDENTITY
                };
                move_kinematic(w, block, KinematicMotion::Pose(turned)).unwrap();
                vec![parcel]
            },
            |w| strike(w, 20., 0.5),
        );
        assert!(alone[0].1[1] > 0.01, "{height}: not pushed, {alone:?}");
        assert_eq!([&after, &before], [&alone; 2], "{height}");
    }
}

/// Two balls that touch within the slop and fly together keep their full
/// flight. A second search at the time of a strike elsewhere would charge the
/// rounding of a longer arc and could stop them.
#[test]
fn balls_flying_together_keep_their_flight_when_others_strike() {
    let pair = |w: &mut World| {
        vec![
            ball(w, 0.5, at(0., 0., 0.), Vec3::X * 120.),
            ball(w, 0.5, at(0.995005, 0., 0.), Vec3::X * 120.),
        ]
    };
    for reaches in [&[0.75][..], &[1., 1.]] {
        let [alone, after, before] = seen(pair, |w| {
            for (i, &reach) in reaches.iter().enumerate() {
                strike(w, 20. * (i + 1) as f32, reach);
            }
        });
        assert!((alone[0].0.x - 2.).abs() < 1e-4, "{alone:?}");
        assert_eq!([&after, &before], [&alone; 2], "{reaches:?}");
    }
}

/// A strike at the very end leaves a pair that must only be stopped there. A
/// strike elsewhere at the same time is still answered.
#[test]
fn a_pair_stopped_at_the_end_does_not_hide_a_strike_at_the_end() {
    let mut sim = Sim::new::<Tank>((), 1, Identity::default()).unwrap();
    sim.edit(|w| {
        ball(w, 0.5, at(0., 0., 0.), Vec3::X * 120.);
        ball(w, 0.5, at(0.995005, 0., 0.), Vec3::X * 120.);
        ball(w, 0.5, at(2., 3., 0.), Vec3::Y * -120.);
        strike(w, 20., 1.);
        strike(w, 40., 1.);
    });
    sim.step(1);
    assert_eq!(sim.world().resource::<Impacts>().len(), 3);
}

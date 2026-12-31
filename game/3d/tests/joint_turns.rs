//! Joint turns over sampled clips, judged by the angles of a two-joint arm.
use crate::{animation_scene, device};
use exact_game_3d::{
    Animate, AnimationState, AtJoint, JointTurn, JointTurns, ModelLook, Solids, Turned,
};
use exact_game_asset::{skeleton::Matrix, Model};
use exact_game_clips::{Clip, ClipId, FrameClips, Library, Mode, Playback, Playing, ONE};
use exact_game_core::math::{Pose, Quat, Vec3};
use exact_game_core::*;
use exact_game_post::ViewPost;
use exact_game_render_core::Renderer;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

/// What the scene's one arm shows. Angles are radians; `clip` seeks or runs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Data)]
struct Control {
    shoulder: f32,
    wrist: f32,
    tilt: f32,
    again: f32,
    weight: f32,
    replaces: bool,
    listed: bool,
    absent: bool,
    /// Every rotation is the quaternion of no length.
    flat: bool,
    clip: bool,
    held: bool,
    /// The clip's place is taken by one the model has no motion for.
    unknown: bool,
    second: bool,
    shadows: bool,
}
components! { resources: [Control] }
struct Scene;
impl Game for Scene {
    type Args = Control;
    fn registration() -> Registration {
        Registration::new()
            .list(list())
            .list(exact_game_clips::list())
            .list(exact_game_3d::list())
            .list(exact_game_3d::animation_list())
            .list(exact_game_3d::joint_list())
            .list(exact_game_3d::socket_list())
    }
    fn setup(w: &mut World, args: &Control) {
        w.insert_resource(*args);
        w.insert_resource(
            Library::new(
                ["turn", "unknown"]
                    .map(|name| Clip::build(name, 1).finish().unwrap())
                    .into(),
                vec![],
            )
            .unwrap(),
        );
        let arm = w.spawn(Transform::default());
        let mut playing = Playing::new(ClipId::of("turn"), Mode::Once);
        if args.held {
            playing.seek(ONE as u32);
            playing.set_rate(0);
        }
        w.insert(arm, playing);
        w.spawn(Transform::default());
    }
    fn tick(w: &mut World, _: &Input, _: &Control) {
        if w.resource::<Control>().unknown {
            let mut playing = Playing::new(ClipId::of("unknown"), Mode::Once);
            playing.set_rate(0);
            w.insert(arm(), playing);
        }
        exact_game_clips::advance_into(w, &mut Vec::new());
    }
    fn present(w: &Read, p: &mut Present, _: &Settings) {
        let c = *w.resource::<Control>();
        let library = w.resource::<Library>();
        p.global(|out| {
            out.instance("sun").look(
                exact_game_3d::Sun::new(Vec3::new(-0.7, -0.3, -1.0), 1000.0).shadows(c.shadows),
            );
            if c.shadows {
                out.instance("receiver").look(exact_game_3d::Solid::new(
                    exact_game_3d::ShapeId(0),
                    exact_game_3d::MaterialId(0),
                ));
            }
        });
        p.each::<Transform>(w, |e, _, out| {
            out.look(ModelLook::of(Model(1 + u64::from(c.second))));
            let Some(playing) = w.get::<Playing>(e) else {
                out.look(AtJoint::new(arm(), "wrist"));
                return;
            };
            if c.clip {
                out.look(Animate(FrameClips::read(
                    &library,
                    Playback::Playing(&playing),
                )));
            }
            if c.listed {
                let make = if c.replaces {
                    JointTurn::replace
                } else {
                    JointTurn::add
                };
                let turn = |joint, axis, angle| {
                    let rotation = if c.flat {
                        Quat {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                            w: 0.0,
                        }
                    } else {
                        Quat::from_axis_angle(axis, angle)
                    };
                    (angle != 0.0).then(|| make(joint, rotation).weight(c.weight))
                };
                out.look(JointTurns(
                    [
                        turn("shoulder", Vec3::Z, c.shoulder),
                        turn("wrist", Vec3::Z, c.wrist),
                        turn("shoulder", Vec3::X, c.tilt),
                        turn("shoulder", Vec3::Z, c.again),
                        c.absent.then(|| JointTurn::add("tail", Quat::IDENTITY)),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                ));
            }
        });
    }
    fn view(_: &Read, v: &mut ViewTick) {
        v.camera(Camera::new(
            Pose {
                translation: Vec3::new(0.0, 0.0, 5.0),
                ..Pose::IDENTITY
            },
            Lens::orthographic(3.0),
        ));
        // Brings the sun into range, so a shadow shows on what it lights.
        v.post(exact_game_post::Grade {
            exposure: -8.0,
            ..Default::default()
        });
    }
}
fn arm() -> Entity {
    Entity {
        index: 0,
        generation: 0,
    }
}

struct Run {
    sim: Sim,
    view: View,
    renderer: Renderer,
    state: AnimationState<Turned>,
    drawn: bool,
}
impl Run {
    fn new(control: Control) -> Self {
        Self::with(control, vec![(1, animation_scene::record())])
    }
    fn with(control: Control, records: Vec<(u64, Vec<u8>)>) -> Self {
        let args = animation_scene::Args {
            shadows: control.shadows,
            ..Default::default()
        };
        let build = |solids: Solids, assets| {
            let (solids, state) = solids.turned_socket_models(assets, 2, 8).unwrap();
            let assets = state.assets().clone();
            (solids, state, assets)
        };
        let (renderer, state, refused) =
            animation_scene::renderer_built(args, records, Some(build), false, false);
        assert!(refused.is_none());
        let size = Size {
            width: 96.0,
            height: 64.0,
        };
        let mut run = Self {
            sim: Sim::new::<Scene>(control, 1, Identity::default()).unwrap(),
            view: View::new(ViewId(0), size, 1.0).lit(),
            renderer,
            state: state.unwrap(),
            drawn: false,
        };
        run.advance(0);
        run
    }
    fn advance(&mut self, ticks: u64) {
        self.renderer.advance(
            &mut self.sim,
            &mut [&mut self.view],
            ticks,
            &Settings::default(),
        );
    }
    /// The next tick shows `change`.
    fn change(&mut self, change: impl FnOnce(&mut Control)) {
        self.sim.edit(|w| change(&mut w.resource_mut::<Control>()));
        self.advance(1);
    }
    fn draw(&mut self, phase: f32) -> exact_gpu_device::Frame {
        let create = !std::mem::replace(&mut self.drawn, true);
        animation_scene::frame(&self.sim, &self.view, &mut self.renderer, phase, create)
    }
    fn node(&self, phase: f32, node: u32) -> Matrix {
        let owner = Owner::Entity(arm());
        self.state
            .node(None, &owner, (self.sim.tick(), phase), node)
            .unwrap()
    }
    /// The angles of the shoulder and of the wrist in the model, about Z.
    fn angles(&self, phase: f32) -> [f32; 2] {
        [0, 1].map(|n| {
            let m = self.node(phase, n).0;
            m[1][0].atan2(m[0][0])
        })
    }
    fn is(&self, phase: f32, expected: [f32; 2]) {
        let angles = self.angles(phase);
        assert!(
            angles
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-3),
            "phase {phase}: {angles:?}, expected {expected:?}"
        );
    }
    fn rejected(&mut self) -> Vec<&'static str> {
        self.renderer
            .report(&self.sim, &self.view, 1.0)
            .rejected
            .iter()
            .filter(|r| r.owner == Owner::Entity(arm()))
            .map(|r| r.reason)
            .collect()
    }
}
fn listed() -> Control {
    Control {
        listed: true,
        weight: 1.0,
        ..Control::default()
    }
}
fn held() -> Control {
    Control {
        clip: true,
        held: true,
        ..listed()
    }
}

#[test]
fn an_added_turn_follows_the_clip_and_a_replacing_one_stands_in_for_it() {
    let mut run = Run::new(Control {
        shoulder: 0.3,
        wrist: 0.2,
        ..held()
    });
    run.is(1.0, [FRAC_PI_2 + 0.3, FRAC_PI_2 + 0.5]);
    run.change(|c| c.replaces = true);
    run.is(1.0, [0.3, 0.5]);
    // Halfway from the clip's rotation to the turn.
    run.change(|c| (c.shoulder, c.wrist, c.weight) = (0.3, 0.0, 0.5));
    run.is(1.0, [(FRAC_PI_2 + 0.3) / 2.0; 2]);
    assert!(run.rejected().is_empty());
}

#[test]
fn an_added_turn_is_about_the_joints_own_axes() {
    let run = Run::new(Control {
        tilt: FRAC_PI_2,
        ..held()
    });
    // The clip turns the arm to +Y; tilting it about its own length lifts its
    // Y axis to the model's Z and leaves the wrist in place.
    let shoulder = run.node(1.0, 0);
    let up = [0, 1, 2].map(|row| shoulder.0[row][1]);
    assert!(up[0].abs() < 1e-3 && up[1].abs() < 1e-3 && (up[2] - 1.0).abs() < 1e-3);
    run.is(1.0, [FRAC_PI_2; 2]);
}

#[test]
fn turns_move_with_a_moving_clip_and_mix_between_ticks() {
    let mut run = Run::new(Control {
        clip: true,
        ..listed()
    });
    run.is(1.0, [0.0; 2]);
    run.change(|c| (c.shoulder, c.wrist) = (0.4, 0.2));
    // The clip is at 45 degrees; each turn is half in.
    run.is(0.5, [FRAC_PI_4 + 0.2, FRAC_PI_4 + 0.3]);
    run.is(0.0, [0.0; 2]);
    run.is(1.0, [FRAC_PI_2 + 0.4, FRAC_PI_2 + 0.6]);
    // A joint no longer named eases back while the other holds.
    run.change(|c| c.wrist = 0.0);
    run.is(0.5, [FRAC_PI_2 + 0.4, FRAC_PI_2 + 0.5]);
}

#[test]
fn turns_of_one_joint_apply_in_order_and_mix_once() {
    let mut run = Run::new(listed());
    run.change(|c| (c.shoulder, c.again) = (0.4, 0.4));
    run.is(0.5, [0.4; 2]);
    run.is(1.0, [0.8; 2]);
}

#[test]
fn turns_of_one_joint_about_different_axes_keep_their_order() {
    let mut run = Run::new(Control {
        tilt: FRAC_PI_2,
        again: FRAC_PI_2,
        ..listed()
    });
    // The second turn is about the axes the first one leaves: it takes the arm to
    // the joint's own +Y, which the tilt has lifted to the model's Z.
    let lifted = |run: &Run, phase| {
        let shoulder = run.node(phase, 0);
        let along = [0, 1, 2].map(|row| shoulder.0[row][0]);
        assert!(
            along[0].abs() < 1e-3 && along[1].abs() < 1e-3 && (along[2] - 1.0).abs() < 1e-3,
            "phase {phase}: {along:?}"
        );
    };
    lifted(&run, 1.0);
    run.change(|c| (c.tilt, c.again) = (0.0, 0.0));
    lifted(&run, 0.0);
}

#[test]
fn a_held_turn_over_a_clip_the_model_lacks_starts_from_rest() {
    for phases in [[0.0, 1.0], [1.0, 0.0]] {
        let mut run = Run::new(Control {
            shoulder: 0.3,
            ..held()
        });
        run.change(|c| c.unknown = true);
        for phase in phases {
            let clip = if phase < 1.0 { FRAC_PI_2 } else { 0.0 };
            run.is(phase, [clip + 0.3; 2]);
        }
        assert_eq!(run.rejected(), ["A-animate-clip"]);
    }
}

#[test]
fn turns_need_no_clip_and_adding_or_removing_the_look_is_a_cut() {
    let mut run = Run::new(Control {
        listed: false,
        shoulder: 0.6,
        ..listed()
    });
    run.is(0.5, [0.0; 2]);
    run.change(|c| c.listed = true);
    for phase in [0.0, 0.5, 1.0] {
        run.is(phase, [0.6; 2]);
    }
    run.change(|c| c.listed = false);
    for phase in [0.0, 0.5, 1.0] {
        run.is(phase, [0.0; 2]);
    }
}

#[test]
fn a_changed_turn_draws_until_its_interval_ends_then_costs_nothing() {
    let mut run = Run::new(listed());
    for _ in 0..3 {
        run.draw(1.0);
    }
    assert!(!run.renderer.wants_frame(&run.sim, &run.view));
    run.change(|c| c.shoulder = 0.6);
    run.draw(0.25);
    #[cfg(debug_assertions)]
    {
        run.state.clear_work();
        run.draw(0.5);
        assert!(run.state.work().written > 0, "a later phase drew old rows");
    }
    assert!(run.renderer.wants_frame(&run.sim, &run.view));
    run.is(0.5, [0.3; 2]);
    run.advance(1);
    run.draw(0.5);
    run.is(0.5, [0.6; 2]);
    run.draw(0.75);
    assert!(!run.renderer.wants_frame(&run.sim, &run.view));
    #[cfg(debug_assertions)]
    {
        run.state.clear_work();
        run.draw(0.25);
        assert_eq!(run.state.work(), Default::default());
    }
}

/// Edits the tick already shown and presents it again.
fn edit(run: &mut Run, change: impl FnOnce(&mut Control)) {
    run.sim.edit(|w| change(&mut w.resource_mut::<Control>()));
    run.advance(0);
}

#[test]
fn an_edit_that_puts_a_turn_back_ends_its_interval() {
    let mut run = Run::new(listed());
    run.change(|c| c.shoulder = 0.6);
    run.draw(0.25);
    edit(&mut run, |c| c.shoulder = 0.0);
    for _ in 0..3 {
        run.draw(0.5);
    }
    assert!(!run.renderer.wants_frame(&run.sim, &run.view));
    // Another edit of the same tick still starts from the last tick's turn.
    edit(&mut run, |c| c.shoulder = 0.8);
    run.is(0.5, [0.4; 2]);
}

#[test]
fn an_edit_of_a_tick_already_drawn_mixes_from_the_last_tick() {
    let mut run = Run::new(listed());
    run.advance(1);
    run.is(0.5, [0.0; 2]);
    edit(&mut run, |c| c.shoulder = 0.6);
    run.is(0.0, [0.0; 2]);
    run.is(0.5, [0.3; 2]);
    // An edit of the tick that added the look stays a cut.
    let mut run = Run::new(listed());
    edit(&mut run, |c| c.shoulder = 0.6);
    run.is(0.0, [0.6; 2]);
}

#[test]
fn a_rolled_back_turn_is_a_cut() {
    let mut run = Run::new(Control {
        shoulder: 0.2,
        ..listed()
    });
    run.sim.hold_confirmation();
    let first = run.sim.checkpoint();
    run.change(|c| c.shoulder = 0.6);
    run.is(0.0, [0.2; 2]);
    // A rollback runs its ticks again before the next present.
    run.sim.restore(&first).unwrap();
    run.sim.edit(|w| w.resource_mut::<Control>().shoulder = 0.9);
    run.sim.step(1);
    run.advance(0);
    for phase in [0.0, 0.5, 1.0] {
        run.is(phase, [0.9; 2]);
    }
}

#[test]
fn a_report_places_the_turned_model() {
    let rect = |shoulder| {
        let run = Run::new(Control {
            shoulder,
            ..listed()
        });
        let report = run.renderer.report(&run.sim, &run.view, 1.0);
        let owner = Owner::Entity(arm());
        let arm = report.seen.iter().find(|s| s.owner == owner).unwrap();
        arm.placed.rect
    };
    assert_ne!(rect(0.0), rect(FRAC_PI_2));
}

#[test]
fn a_socket_follows_a_turned_joint_between_ticks() {
    let mut run = Run::new(listed());
    for _ in 0..3 {
        run.draw(1.0);
    }
    run.change(|c| c.shoulder = 0.8);
    let place = |run: &mut Run, phase, rows| {
        #[cfg(debug_assertions)]
        run.state.clear_work();
        run.draw(phase);
        #[cfg(debug_assertions)]
        assert_eq!(run.state.work().socket_written, rows, "phase {phase}");
        #[cfg(not(debug_assertions))]
        let _ = rows;
        let report = run.renderer.report(&run.sim, &run.view, phase);
        let hand = Owner::Entity(Entity {
            index: 1,
            generation: 0,
        });
        let seen = report.seen.iter().find(|s| s.owner == hand).unwrap();
        seen.placed.rect
    };
    let half = place(&mut run, 0.5, 1);
    let whole = place(&mut run, 1.0, 1);
    assert_ne!(half, whole);
    run.advance(1);
    assert_eq!(place(&mut run, 0.5, 0), whole);
}

#[test]
fn faults_name_their_cause_and_leave_the_other_joints_turning() {
    let mut run = Run::new(Control {
        shoulder: 0.3,
        absent: true,
        ..held()
    });
    assert_eq!(run.rejected(), ["A-joint-name"]);
    run.is(1.0, [FRAC_PI_2 + 0.3; 2]);
    run.change(|c| c.absent = false);
    assert!(run.rejected().is_empty());
    for weight in [-0.1, 1.1, f32::NAN] {
        run.change(|c| c.weight = weight);
        assert_eq!(run.rejected(), ["A-joint-value"]);
        run.is(1.0, [FRAC_PI_2; 2]);
    }
    run.change(|c| (c.weight, c.shoulder) = (1.0, f32::NAN));
    assert_eq!(run.rejected(), ["A-joint-value"]);
    run.is(1.0, [FRAC_PI_2; 2]);
    run.change(|c| c.absent = true);
    assert_eq!(run.rejected(), ["A-joint-name", "A-joint-value"]);
    run.change(|c| (c.absent, c.shoulder, c.flat) = (false, 0.3, true));
    assert_eq!(run.rejected(), ["A-joint-value"]);
    run.is(1.0, [FRAC_PI_2; 2]);
}

#[test]
fn a_replaced_model_finds_the_names_again() {
    let bytes = animation_scene::record();
    let mut renamed = bytes.clone();
    let name = renamed.len() - "shoulderwristturn".len();
    renamed[name..name + 8].copy_from_slice(b"clavicle");
    let mut run = Run::with(
        Control {
            shoulder: 0.3,
            ..listed()
        },
        vec![(1, bytes), (2, renamed)],
    );
    run.is(1.0, [0.3; 2]);
    run.change(|c| c.second = true);
    run.is(1.0, [0.0; 2]);
    assert_eq!(run.rejected(), ["A-joint-name"]);
    run.change(|c| c.second = false);
    run.is(1.0, [0.3; 2]);
}

#[test]
fn a_model_with_no_motion_refuses_turns() {
    let bytes = animation_scene::record();
    let geometry = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let rigid = bytes[40..40 + geometry].to_vec();
    let mut run = Run::with(
        Control {
            shoulder: 0.3,
            ..listed()
        },
        vec![(1, rigid)],
    );
    assert_eq!(run.rejected(), ["A-joint-motion"]);
}

#[test]
fn a_producer_without_joint_turns_ignores_the_look() {
    let mut run = Run::new(Control {
        shoulder: 0.3,
        ..held()
    });
    let records = vec![(1, animation_scene::record())];
    let (mut renderer, state, _) =
        animation_scene::renderer_options::<false, true>(Default::default(), records, true, 2, 8);
    let views = &mut [&mut run.view];
    renderer.advance(&mut run.sim, views, 1, &Settings::default());
    let time = (run.sim.tick(), 1.0);
    let arm = Owner::Entity(arm());
    let shoulder = state.unwrap().node(None, &arm, time, 0).unwrap().0;
    assert!((shoulder[1][0].atan2(shoulder[0][0]) - FRAC_PI_2).abs() < 1e-3);
}

#[test]
fn turned_models_turn_without_sockets() {
    let build = |solids: Solids, assets| {
        let (solids, state) = solids.turned_models(assets, 1, 8).unwrap();
        let assets = state.assets().clone();
        (solids, state, assets)
    };
    let records = vec![(1, animation_scene::record())];
    let mut run = Run::new(Control {
        shoulder: 0.3,
        ..held()
    });
    let (renderer, state, _) =
        animation_scene::renderer_built(Default::default(), records, Some(build), false, false);
    (run.renderer, run.state) = (renderer, state.unwrap());
    run.advance(1);
    run.is(1.0, [FRAC_PI_2 + 0.3; 2]);
}

/// The arm as drawn at the end of its first tick.
fn picture(control: Control) -> Vec<u8> {
    let mut gpu = device::device().expect("animation needs an adapter");
    let frame = Run::new(control).draw(1.0);
    device::draw(&mut gpu, &[frame]).remove(0)
}
fn differs(a: &[u8], b: &[u8], at: usize) -> bool {
    a[at].abs_diff(b[at]) > 2
}

#[test]
#[ignore = "animation device laws run hourly"]
fn a_turned_arm_and_its_shadow_draw_as_the_clip_that_ends_there() {
    let turned = Control {
        shoulder: FRAC_PI_2,
        ..listed()
    };
    let [plain, shadowed] = [false, true].map(|shadows| {
        [listed(), held(), turned].map(|control| picture(Control { shadows, ..control }))
    });
    for [rest, clip, turned] in [&plain, &shadowed] {
        let bytes = 0..rest.len();
        assert!(bytes.clone().filter(|&at| differs(rest, clip, at)).count() > 100);
        assert_eq!(bytes.filter(|&at| differs(turned, clip, at)).count(), 0);
    }
    // Of the receiver that neither pose covers, the turn lights what the arm
    // shadowed at rest.
    let lit = (0..shadowed[0].len())
        .filter(|&at| plain[0][at] == 0 && plain[2][at] == 0)
        .filter(|&at| shadowed[0][at] + 2 < shadowed[2][at])
        .count();
    assert!(lit > 100, "the shadow kept the rest pose: {lit}");
}

mod support;

use exact_game_drift as drift;
use exact_game_durable::{FaultStore, Store};
use exact_game_host::*;
use exact_game_hosted::DeviceEvent;
use exact_game_mount::*;
use exact_game_session::{
    core::{PointerPhase, ViewId},
    At,
};
use exact_gpu_device::{Device, Presentation, Recorder, Reply, ReplyBody, SubmissionId, SurfaceId};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const PERIOD: u64 = 16_666_667;
const FACTS: ViewFacts = ViewFacts {
    points: [144., 128.],
    scale: 1.5,
    safe: [0.; 4],
};
const SLOT: &str = "drift";

struct Recorded {
    recorder: Recorder,
    lose_next: Rc<Cell<bool>>,
    lost: Option<SubmissionId>,
}

impl Device for Recorded {
    fn capabilities(&self) -> exact_gpu_device::Capabilities {
        self.recorder.capabilities()
    }
    fn generation(&self) -> u32 {
        self.recorder.generation()
    }
    fn compiles_source(&self) -> bool {
        self.recorder.compiles_source()
    }
    fn submit(&mut self, id: SubmissionId, frame: &Frame) {
        assert!(
            frame
                .commands
                .iter()
                .filter(|command| matches!(command, exact_gpu_device::Command::Present { .. }))
                .count()
                <= 1
        );
        if self.lose_next.replace(false) {
            self.lost = Some(id);
        } else {
            self.recorder.submit(id, frame);
        }
    }
    fn poll(&mut self) -> Vec<Reply> {
        if let Some(submission) = self.lost.take() {
            return vec![Reply {
                submission,
                generation: self.generation(),
                body: ReplyBody::DeviceLost {
                    generation: self.generation(),
                },
            }];
        }
        let mut replies = self.recorder.poll();
        for r in &mut replies {
            if matches!(r.body, ReplyBody::Presentation(_)) {
                r.body = ReplyBody::Presentation(Presentation::Presented {
                    at: 1_000_000_000_000,
                });
            }
        }
        replies
    }
}

#[derive(Default)]
struct Host {
    now: u64,
    skip: Rc<Cell<u64>>,
    loss: Rc<Cell<bool>>,
    generations: Vec<u32>,
    refusals: Vec<Refusal>,
    inputs: Rc<std::cell::RefCell<Vec<(HostTime, HostTime)>>>,
    store: FaultStore,
    stop_after_update: Cell<Option<exact_game_mount::Handle<DeviceEvent, ()>>>,
}

impl Host {
    fn device(&self, generation: u32) -> Recorded {
        Recorded {
            recorder: Recorder::new(generation, Default::default()),
            lose_next: self.loss.clone(),
            lost: None,
        }
    }
}

impl FrameExecutor<Recorded> for Host {
    type Binding = ();
    fn wait(&mut self, _: &NoticeWake, _: Option<u64>, _: u64) -> Result<Wait<()>, String> {
        if self.now != 0 {
            if let Some(mut handle) = self.stop_after_update.take() {
                handle.unmount(self.wall(), false).unwrap();
                return Ok(Wait::Rest);
            }
        }
        let periods = 1 + self.skip.replace(0);
        self.now += periods * PERIOD;
        Ok(Wait::Update {
            target: self.now + PERIOD,
            period: PERIOD,
            kind: TargetKind::Display,
            binding: (),
        })
    }
    fn updates(&mut self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn poll_by(&self, _: &Recorded) -> Option<u64> {
        None
    }
    fn expires(&self, _: &Recorded, _: SubmissionId, _: u64) -> u64 {
        u64::MAX
    }
    fn visible(&mut self, _: &mut Recorded, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn rate(
        &mut self,
        _: &mut Recorded,
        _: SurfaceId,
        _: std::num::NonZeroU32,
    ) -> Result<(), String> {
        Ok(())
    }
    fn end_generation(&mut self, device: &mut Recorded) -> Vec<Reply> {
        device.poll()
    }
    fn close_retained_generation(&mut self) -> Vec<Reply> {
        Vec::new()
    }
    fn register(&mut self, _: &mut Recorded, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn recover(&mut self, _: Option<Recorded>, generation: u32) -> Result<Recorded, String> {
        Ok(self.device(generation))
    }
}

impl FrameHost<Recorded> for Host {
    type Executor = Self;
    type Window = ();
    fn executor(&mut self) -> &mut Self {
        self
    }
    fn format(&self) -> Format {
        Format::Rgba8Unorm
    }
    fn monotonic(&self) -> HostTime {
        HostTime(self.now)
    }
    fn wall(&self) -> WallTime {
        WallTime(self.now)
    }
    fn attach(&mut self, d: &mut Recorded, _: &(), _: [u32; 2]) -> Result<SurfaceId, Refusal> {
        let surface = SurfaceId(0);
        self.generations.push(d.generation());
        d.recorder.attach(surface);
        Ok(surface)
    }
    fn resize(&mut self, _: &mut Recorded, _: [u32; 2]) -> Result<(), Refusal> {
        Ok(())
    }
    fn fits(&mut self, _: &mut Recorded, _: [u32; 2]) -> bool {
        true
    }
    fn detach(&mut self, _: &mut Recorded) -> Result<Closure, Refusal> {
        Ok(Closure::Released)
    }
    fn close_lost(&mut self, _: &mut Recorded) {}
    fn envelope(&mut self, bytes: &[u8], aside: Option<&Refusal>) -> Result<(), Refusal> {
        let slot = if aside.is_some() { "aside" } else { SLOT };
        self.store
            .put(slot, bytes)
            .map_err(|why| Refusal(why.to_string()))
    }
    fn output(&mut self, out: Output) {
        match out {
            Output::Refused(why) => self.refusals.push(why),
            Output::Reading(Reading::Input { stamp, shown }) => {
                self.inputs.borrow_mut().push((stamp, shown));
            }
            _ => {}
        }
    }
}

type Mounted = Mount<DeviceEvent, Recorded, Host>;

fn open(
    host: Host,
    kept: Option<&[u8]>,
    make: impl FnOnce(&str, Option<&[u8]>, WallTime) -> Result<Made<DeviceEvent>, Refusal>,
) -> (exact_game_mount::Handle<DeviceEvent, ()>, Mounted) {
    let (handle, notices) = channel();
    let device = host.device(1);
    let at = host.wall();
    let mounted = Mount::open(
        host,
        device,
        notices,
        Launch {
            make,
            args: "{}",
            at,
            kept,
            window: (),
            facts: FACTS,
        },
    )
    .unwrap()
    .unwrap();
    (handle, mounted)
}

fn step(mounted: &mut Mounted) -> Turn {
    mounted.turn(Duration::ZERO).unwrap()
}

fn picture(mounted: &mut Mounted) -> FrameAnswer {
    let Turn::Frame(answer) = step(mounted) else {
        panic!("expected display frame")
    };
    assert!(answer.picture.is_some(), "expected a Drift picture");
    answer
}

fn script(handle: &mut exact_game_mount::Handle<DeviceEvent, ()>, index: u64, now: u64) {
    let event = match index {
        5 => DeviceEvent::Pointer(At {
            view: ViewId(0),
            at: [100., 80.],
            origin: [0.; 2],
            ratio: FACTS.scale.into(),
            phase: PointerPhase::Down,
        }),
        6 => DeviceEvent::Pointer(At {
            view: ViewId(0),
            at: [102., 83.],
            origin: [0.; 2],
            ratio: FACTS.scale.into(),
            phase: PointerPhase::Move,
        }),
        7 => DeviceEvent::Pointer(At {
            view: ViewId(0),
            at: [102., 83.],
            origin: [0.; 2],
            ratio: FACTS.scale.into(),
            phase: PointerPhase::Up,
        }),
        10 | 12 => DeviceEvent::Key("Space".into(), index == 10),
        _ => return,
    };
    handle
        .input(Posted::Device {
            at: HostTime(now + PERIOD),
            event,
        })
        .unwrap();
}

fn run(
    make: impl FnOnce(&str, Option<&[u8]>, WallTime) -> Result<Made<DeviceEvent>, Refusal>,
    missed_gust: bool,
) -> (exact_game_mount::Handle<DeviceEvent, ()>, Mounted) {
    let (mut handle, mut mount) = open(Host::default(), None, make);
    picture(&mut mount);
    assert_eq!(handle.take_record().unwrap().text, "{}");
    for index in 1..=60 {
        let now = mount.host().now;
        if index == 25 {
            handle.visible(false, WallTime(now)).unwrap();
            assert!(matches!(step(&mut mount), Turn::Wait(Next::Rest)));
            handle.stop(WallTime(now + 4)).unwrap();
            assert!(matches!(step(&mut mount), Turn::Wait(Next::Rest)));
            handle.visible(true, WallTime(now + 8)).unwrap();
            assert!(matches!(step(&mut mount), Turn::Wait(Next::Rest)));
            handle.start(WallTime(now + 12)).unwrap();
        }
        if index == 35 {
            mount.host().loss.set(true);
        }
        if !(missed_gust && index == 10) {
            script(&mut handle, index, now);
        }
        let answer = picture(&mut mount);
        if index == 36 {
            assert_eq!(answer.picture.unwrap().generation, 2);
        }
    }
    assert_eq!(mount.host().generations, [1, 2]);
    assert!(
        mount.host().refusals.is_empty(),
        "{:?}",
        mount.host().refusals
    );
    assert_eq!(mount.retained_stamps(), 0);
    (handle, mount)
}

fn drive(
    make: impl FnOnce(&str, Option<&[u8]>, WallTime) -> Result<Made<DeviceEvent>, Refusal>,
) -> Vec<u8> {
    let (mut handle, mut mount) = run(make, false);
    handle.unmount(WallTime(mount.host().now), true).unwrap();
    assert!(matches!(step(&mut mount), Turn::Ended));
    mount.host().store.reopen().get(SLOT).unwrap().unwrap()
}

#[test]
fn mount_runs_sixty_frames_and_restores_through_the_durable_store() {
    let save = drive(drift::make_hosted);
    let (mut resumed, mut mount) = open(Host::default(), Some(&save), drift::make_hosted);
    assert!(mount.host().refusals.is_empty());
    assert_eq!(mount.host().store.names().unwrap(), Vec::<String>::new());
    picture(&mut mount);
    assert_eq!(resumed.take_record().unwrap().text, "{}");
    picture(&mut mount);
    resumed.unmount(WallTime(mount.host().now), true).unwrap();
    assert!(matches!(step(&mut mount), Turn::Ended));
    assert_ne!(mount.host().store.get(SLOT).unwrap().unwrap(), save);

    let (mut aborted, mut mount) = open(Host::default(), Some(b"unreadable"), drift::make_hosted);
    assert_eq!(
        mount.host().store.get("aside").unwrap().unwrap(),
        b"unreadable"
    );
    aborted.unmount(WallTime(1), false).unwrap();
    assert!(matches!(step(&mut mount), Turn::Ended));
    assert_eq!(mount.host().store.get(SLOT).unwrap(), None);
}

#[cfg(feature = "dev-observer")]
mod observed {
    use super::*;
    use exact_game_hosted::{HostedWorld, TickSample};
    use exact_game_session::{core, Origin, Renderer, Session};
    use exact_gpu_device::Command;
    use std::{cell::RefCell, time::Instant};

    type Ticks = Rc<RefCell<Vec<TickSample>>>;

    fn hooked(kept: Option<&[u8]>, now: WallTime, ticks: &Ticks) -> Made<DeviceEvent> {
        let mut world = drift::hosted(drift::Args::default()).unwrap();
        let ticks = ticks.clone();
        world.observe([1, 10, 30, 55, 60, 65], move |row| {
            ticks.borrow_mut().push(row)
        });
        world.into_made(kept, now).unwrap()
    }

    fn hashes(ticks: &Ticks) -> Vec<(u64, u64)> {
        ticks
            .borrow()
            .iter()
            .filter_map(|row| row.hash.map(|hash| (row.tick_index, hash)))
            .collect()
    }

    fn replay(seed: bool) -> Result<(), &'static str> {
        let left = Ticks::default();
        let save = drive(|_, kept, now| Ok(hooked(kept, now, &left)));
        let right = Ticks::default();
        let (mut right_handle, mut right_mount) =
            run(|_, kept, now| Ok(hooked(kept, now, &right)), seed);
        let expected = hashes(&left);
        assert!(expected.len() >= 4);
        let actual = hashes(&right);
        if actual != expected {
            return Err("named tick hash differs");
        }
        right_handle
            .unmount(right_mount.host().wall(), true)
            .unwrap();
        assert!(matches!(step(&mut right_mount), Turn::Ended));
        assert_eq!(
            right_mount
                .host()
                .store
                .reopen()
                .get(SLOT)
                .unwrap()
                .unwrap(),
            save
        );
        let last = left.borrow().last().unwrap().tick_index;
        assert!((55..=60).contains(&last));

        // Use the same elapsed schedule on a continuing world and a cold mount.
        let cold = Ticks::default();
        let (_cold_handle, mut restored) = open(Host::default(), Some(&save), |_, kept, now| {
            Ok(hooked(kept, now, &cold))
        });
        let live = Ticks::default();
        let (mut live_handle, mut continuing) =
            run(|_, kept, now| Ok(hooked(kept, now, &live)), false);
        let now = continuing.host().wall();
        live_handle.stop(now).unwrap();
        assert!(matches!(step(&mut continuing), Turn::Wait(Next::Rest)));
        live_handle.start(now).unwrap();
        picture(&mut continuing);
        picture(&mut restored);
        for _ in 0..8 {
            picture(&mut restored);
            picture(&mut continuing);
        }
        assert_eq!(
            hashes(&cold),
            hashes(&live)
                .into_iter()
                .filter(|(tick, _)| *tick > last)
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn named_hashes_are_reproducible_across_runs_and_cold_mount() {
        assert_eq!(replay(false), Ok(()));
    }

    #[test]
    fn seeded_nondeterministic_state_hash() {
        assert_eq!(replay(true), Err("named tick hash differs"));
    }

    #[cfg(debug_assertions)]
    fn frame(world: &mut dyn World<DeviceEvent>, index: u64) -> FrameAnswer {
        let mut out = Frame {
            commands: vec![],
            bytes: vec![],
        };
        let clock = FrameClock {
            began: HostTime(index * PERIOD),
            target: HostTime((index + 1) * PERIOD),
            period: PERIOD,
        };
        world.frame(clock, &mut out).unwrap()
    }

    #[cfg(debug_assertions)]
    fn ready(world: &mut dyn World<DeviceEvent>) {
        world
            .shaders(Format::Rgba8Unorm, 0, &mut |_| Ok(()))
            .unwrap();
        world.view(FACTS).unwrap();
    }

    // The observer's law (W10), per completed tick: one look at its next named
    // request; after a cold restore that skipped requests, one binary search
    // of at most ceil(log2 n) + 1 looks for n requests, never a look for each
    // skipped request. One encode per drawn frame. Counted after restores at
    // 16 and 128 ticks, eightfold apart, with every tick named.
    #[cfg(debug_assertions)]
    fn cost(saved: u64, seed: bool) -> Result<(), &'static str> {
        use exact_game_hosted::WorkCounters;
        let mut first = drift::hosted(drift::Args::default()).unwrap();
        ready(&mut first);
        let mut index = 0;
        while first.session().next_tick().unwrap().0 < saved {
            frame(&mut first, index);
            index += 1;
        }
        let save = first.save(WallTime(1)).unwrap();
        let named = 2 * saved;
        let work = Rc::new(Cell::new(WorkCounters::default()));
        let ticks = Ticks::default();
        let mut cold = drift::hosted(drift::Args::default()).unwrap();
        cold.observe_work(work.clone());
        if seed {
            cold.seed_linear_observer_history();
        }
        let sink = ticks.clone();
        cold.observe(1..=named, move |sample| sink.borrow_mut().push(sample));
        let Made::Ready { mut world, .. } = cold.into_made(Some(&save), WallTime(1)).unwrap()
        else {
            panic!("a valid save set aside");
        };
        ready(world.as_mut());
        let frames = 8;
        let start = Instant::now();
        for index in 0..frames {
            frame(world.as_mut(), index);
        }
        let elapsed = start.elapsed();
        let counters = work.get();
        let observed = ticks.borrow().len() as u64;
        assert!(observed >= 4);
        assert_eq!(ticks.borrow()[0].tick_index, saved + 1);
        assert!(ticks.borrow().iter().all(|sample| sample.hash.is_some()));
        assert_eq!(counters.frame_encodes, frames);
        let search = u64::from(named.next_power_of_two().ilog2()) + 1;
        eprintln!(
            "restored at {saved}: ticks={observed}, encodes={}, observer visits={} \
             (bound {}), elapsed_us={}",
            counters.frame_encodes,
            counters.observer_visits,
            observed + search,
            elapsed.as_micros()
        );
        if counters.observer_visits > observed + search {
            return Err("the observer steps over skipped requests one at a time");
        }
        Ok(())
    }

    #[cfg(debug_assertions)]
    #[test]
    fn observer_work_is_bounded_after_restores_at_sixteen_and_one_hundred_twenty_eight() {
        for saved in [16, 128] {
            assert_eq!(cost(saved, false), Ok(()));
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn seeded_linear_observer_history_is_refused() {
        for saved in [16, 128] {
            assert_eq!(
                cost(saved, true),
                Err("the observer steps over skipped requests one at a time")
            );
        }
    }

    #[test]
    fn hosted_with_bundle_installs_observer_before_into_made() {
        let mut renderer = Renderer::new(Default::default(), 0, 0);
        renderer.record_selections().unwrap();
        drift::interactive::producers(&mut renderer);
        let mut bundle = renderer
            .shader_table(exact_game_render_core::text_key)
            .unwrap()
            .encode();
        bundle.extend(b"drift baked manifest");

        let ticks = Ticks::default();
        let seen = ticks.clone();
        let mut world = drift::hosted_with_bundle(drift::Args::default(), Some(&bundle)).unwrap();
        world.observe([1, 4], move |sample| seen.borrow_mut().push(sample));
        let Made::Ready { mut world, .. } = world.into_made(None, WallTime(0)).unwrap() else {
            panic!("fresh bundled world set a save aside");
        };
        let mut registered = false;
        world
            .shaders(Format::Rgba8Unorm, 0, &mut |manifest| {
                assert_eq!(manifest, b"drift baked manifest");
                registered = true;
                Ok(())
            })
            .unwrap();
        assert!(registered);
        world
            .view(ViewFacts {
                points: [64.; 2],
                scale: 1.,
                safe: [0.; 4],
            })
            .unwrap();
        let mut saw_baked = false;
        for index in 0..=4 {
            let mut frame = Frame {
                commands: vec![],
                bytes: vec![],
            };
            world
                .frame(
                    FrameClock {
                        began: HostTime(index * PERIOD),
                        target: HostTime((index + 1) * PERIOD),
                        period: PERIOD,
                    },
                    &mut frame,
                )
                .unwrap();
            saw_baked |= frame
                .commands
                .iter()
                .any(|c| matches!(c, Command::CreateBakedShaderModule(..)));
            assert!(!frame
                .commands
                .iter()
                .any(|c| matches!(c, Command::CreateShaderModule(..))));
        }
        assert!(saw_baked);
        assert_eq!(ticks.borrow().len(), 4);
        assert_eq!(hashes(&ticks).len(), 2);
        assert_eq!(hashes(&ticks)[0].0, 1);
        assert_eq!(hashes(&ticks)[1].0, 4);
    }

    #[test]
    fn observer_times_simulation_step_excluding_presentation_and_view() {
        #[derive(Clone, Copy, Default, core::Data)]
        struct Steps(u64);
        core::components! { resources: [Steps] }

        struct HeavyPresent;
        impl core::Game for HeavyPresent {
            type Args = ();
            fn registration() -> core::Registration {
                core::Registration::new().list(list())
            }
            fn setup(w: &mut core::World, _: &()) {
                w.insert_resource(Steps(0));
            }
            fn tick(w: &mut core::World, _: &core::Input, _: &()) {
                w.resource_mut::<Steps>().0 += 1;
            }
            fn present(_: &core::Read, _: &mut core::Present, _: &core::Settings) {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            fn view(_: &core::Read, view: &mut core::ViewTick) {
                std::thread::sleep(std::time::Duration::from_millis(15));
                view.camera(core::Camera::new(
                    core::math::Pose::IDENTITY,
                    core::Lens::orthographic(4.0),
                ));
            }
        }

        let mut session = Session::new(0, 0);
        session
            .make(|| {
                Ok(Origin::of::<HeavyPresent>(
                    core::Identity::default(),
                    vec![],
                    0,
                    |_| {},
                ))
            })
            .unwrap();
        let mut world = HostedWorld::new(session, None).unwrap();
        let ticks = Ticks::default();
        let seen = ticks.clone();
        world.observe([1], move |sample| seen.borrow_mut().push(sample));
        world
            .shaders(Format::Rgba8Unorm, 0, &mut |_| Ok(()))
            .unwrap();
        world
            .view(ViewFacts {
                points: [64.; 2],
                scale: 1.,
                safe: [0.; 4],
            })
            .unwrap();
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        // Prime frame 0 (no tick).
        world
            .frame(
                FrameClock {
                    began: HostTime(0),
                    target: HostTime(PERIOD),
                    period: PERIOD,
                },
                &mut frame,
            )
            .unwrap();
        // Tick 1: present() + view() sleep ~30ms; simulation tick itself is sub-millisecond.
        let wall_start = Instant::now();
        world
            .frame(
                FrameClock {
                    began: HostTime(PERIOD),
                    target: HostTime(2 * PERIOD),
                    period: PERIOD,
                },
                &mut frame,
            )
            .unwrap();
        let wall_elapsed = wall_start.elapsed();
        assert!(
            wall_elapsed >= std::time::Duration::from_millis(25),
            "expected presentation/view sleep to run, got {wall_elapsed:?}"
        );
        let samples = ticks.borrow();
        assert_eq!(samples.len(), 1);
        assert!(
            samples[0].duration_ns < 10_000_000,
            "simulation tick duration {}ns should exclude ~30ms presentation/view sleep",
            samples[0].duration_ns
        );
    }
}

#[test]
fn the_platform_clock_drives_the_recording_mount() {
    let host = Forecast::new(std::num::NonZeroU64::new(PERIOD).unwrap()).unwrap();
    let (mut handle, notices) = channel();
    let at = host.wall_time();
    let mut mount = Mount::open(
        host,
        Recorder::new(1, Default::default()),
        notices,
        Launch {
            make: drift::make_hosted,
            args: "{}",
            at,
            kept: None,
            window: (),
            facts: FACTS,
        },
    )
    .unwrap()
    .unwrap();
    let Turn::Frame(answer) = mount.turn(Duration::from_secs(1)).unwrap() else {
        panic!("clock supplied no update")
    };
    assert!(answer.picture.is_some());
    assert_eq!(mount.counts().not_reported, 1);
    handle.unmount(at, false).unwrap();
    assert!(matches!(mount.turn(Duration::ZERO).unwrap(), Turn::Ended));
}

#[test]
fn reversed_arrival_order_on_a_paused_catch_up_frame_measures_the_older_admitted_stamp() {
    use exact_game_greybox as greybox;
    use exact_game_hosted::HostedWorld;
    use exact_game_render_core::Renderer;
    use exact_game_session::{
        core::{data, InputEvent, InputKind, Player, Tick},
        Origin, Session,
    };

    let host = Host::default();
    let skip = host.skip.clone();
    let inputs = host.inputs.clone();
    let make = |_: &str, kept: Option<&[u8]>, at: WallTime| -> Result<Made<DeviceEvent>, Refusal> {
        let mut session = Session::new(0, 0);
        session
            .make_with(
                || {
                    Ok(Origin::of::<greybox::Greybox>(
                        greybox::IDENTITY,
                        data::encode(&greybox::Args::default()),
                        greybox::SEED,
                        greybox::host::producers,
                    ))
                },
                |generation, lifetime| Renderer::for_post(Default::default(), generation, lifetime),
            )
            .map_err(|why| Refusal(why.to_string()))?;
        session
            .devices(greybox::bindings())
            .map_err(|why| Refusal(why.to_string()))?;
        let paused = greybox::Args {
            paused: true,
            ..greybox::Args::default()
        };
        session
            .input(InputEvent {
                at: Tick(5),
                player: Player(0),
                kind: InputKind::Arguments(data::encode(&paused)),
            })
            .map_err(|why| Refusal(why.to_string()))?;
        HostedWorld::new(session, None)?.into_made(kept, at)
    };

    let (mut handle, mut mounted) = open(host, None, make);
    // Prime frame (0 ticks) plus four ticking frames reach Tick(4) so the next
    // tick (Tick(5)) triggers pause. Unchanged frames may omit a picture.
    picture(&mut mounted);
    for _ in 0..4 {
        let Turn::Frame(answer) = step(&mut mounted) else {
            panic!("expected display frame");
        };
        assert_eq!(answer.next, Next::Frame);
    }
    inputs.borrow_mut().clear();

    // Skip two periods on the next frame so it is due three ticks, pausing on its first tick.
    // Host.now is currently 5 * PERIOD; next wait advances by 3 * PERIOD to 8 * PERIOD.
    skip.set(2);
    let began = 8 * PERIOD;
    let newer = HostTime(began);
    let older = HostTime(began - 2 * PERIOD);
    // Deliver newer stamp first, older stamp second (reversed arrival order).
    handle
        .input(Posted::Device {
            at: newer,
            event: DeviceEvent::Key("KeyD".into(), true),
        })
        .unwrap();
    handle
        .input(Posted::Device {
            at: older,
            event: DeviceEvent::Key("KeyW".into(), true),
        })
        .unwrap();

    let answer = picture(&mut mounted);
    assert_eq!(
        answer.inputs.admitted, 1,
        "only the older stamp ran before pause"
    );
    assert_eq!(answer.occupancy.entries, 1, "the newer stamp stays queued");
    assert_eq!(answer.next, Next::Rest);
    assert_eq!(
        mounted.retained_stamps(),
        1,
        "only the unadmitted newer stamp remains retained"
    );
    assert_eq!(
        *inputs.borrow(),
        vec![(older, HostTime(1_000_000_000_000))],
        "presented picture must report the older actually-admitted stamp, not the newer queued one"
    );

    handle.unmount(WallTime(began + PERIOD), false).unwrap();
    assert!(matches!(step(&mut mounted), Turn::Ended));
}

#[test]
fn queued_focus_keeps_startup_uploads_batched() {
    // Two 2 MiB uploads and the first picture fit in one display update.
    fn start(kept: Option<&[u8]>, focus: Option<bool>) -> Mounted {
        let (mut handle, mut mount) = open(Host::default(), kept, |_, kept, now| {
            let made = support::drift_with_large_atlas().into_made(kept, now)?;
            let Made::Ready { occupancy, .. } = &made else {
                panic!("valid focus-loss save set aside");
            };
            assert_eq!(occupancy.entries, usize::from(kept.is_some()));
            Ok(made)
        });
        if let Some(focused) = focus {
            handle.focus(HostTime(0), WallTime(0), focused).unwrap();
        }
        mount.host().stop_after_update.set(Some(handle));
        mount.run(Duration::ZERO).unwrap();
        assert!(mount.host().refusals.is_empty());
        mount
    }

    let quiet = start(None, None);
    let gain = start(None, Some(true));
    let loss = start(None, Some(false));
    let save = loss.host().store.get(SLOT).unwrap().unwrap();
    let restored = start(Some(&save), None);
    assert_eq!(
        [quiet, gain, loss, restored].map(|m| m.counts().presented),
        [1; 4]
    );
}

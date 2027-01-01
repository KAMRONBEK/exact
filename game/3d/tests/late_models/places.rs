//! What an app does with a running world's places, through the session that every
//! host drives: it hands over a bundle, hears how each load ends, and its models
//! outlive the device.

use super::*;
use exact_game_session::{Origin, Session, Uploads};
use exact_gpu_device::PresentTarget;
use exact_gpu_wgpu::WgpuDevice;

fn lit_view(renderer: &mut Renderer) {
    renderer.add(Post::builtins().lit());
    renderer.light(ViewId(0));
}

struct App {
    session: Session,
    uploads: Uploads,
    gpu: WgpuDevice,
    generation: u32,
    submitted: u64,
    /// The animations that the last load to finish answered with.
    clips: Vec<(String, u32)>,
}

impl App {
    fn new(plan: Plan) -> Self {
        let mut session = Session::new(1, 1);
        let origin = Origin::of::<Scene>(Identity::default(), data::encode(&plan), 1, lit_view);
        session.make(|| Ok(origin)).unwrap();
        let empty = catalogue(None, &[]).unwrap();
        let reserved = || ModelAssets::new(Shelf::default(), &empty)?.reserve(room());
        let uploads = if plan.moving {
            session.reserve(|renderer| {
                let solids = Solids::new().morphed_socket_models::<Turned>(reserved()?, 2, 8);
                let (solids, state) = solids.unwrap();
                renderer.add(solids);
                Ok(state)
            })
        } else {
            session.reserve(|renderer| {
                let assets = reserved()?;
                let mut solids = Solids::new();
                solids.cull();
                solids.models(assets.clone());
                renderer.add(solids);
                Ok(assets)
            })
        };
        let uploads = uploads.unwrap();
        session.attach(ViewId(0), [96.0, 64.0], 1.0).unwrap();
        let mut app = Self {
            session,
            uploads,
            gpu: device::device().expect("late models need an adapter"),
            generation: 1,
            submitted: 0,
            clips: Vec::new(),
        };
        // A step writes a part of a picture, so a load takes several frames.
        app.session.layer_bound(BOUND).unwrap();
        app.frame();
        app
    }
    fn load(&mut self, place: &str, model: Converted) -> Result<(), String> {
        let bundle = model.bundle().unwrap();
        let done = self.session.load_model(&mut self.uploads, place, &bundle);
        done.map_err(String::from)
    }
    fn unload(&mut self, place: &str) {
        let done = self.session.unload_model(&mut self.uploads, place);
        done.unwrap();
    }
    fn step(&mut self) -> Result<bool, String> {
        let done = self.session.step_model(&mut self.uploads);
        let clips = done.map_err(String::from)?;
        let shown = clips.is_some();
        self.clips = clips.unwrap_or_default();
        Ok(shown)
    }
    fn draw(&mut self, frame: Frame) -> Vec<Vec<u8>> {
        self.submitted += 1;
        device::draw_after(&mut self.gpu, self.submitted, &[frame])
    }
    /// The next picture, once the device has what the session writes first.
    fn frame(&mut self) -> Vec<u8> {
        while !self.session.arrived() {
            let upload = self.session.upload().unwrap();
            self.draw(upload);
            self.session.advance(0).unwrap();
        }
        let (mut frame, _) = self.session.frame(ViewId(0), 1.0).unwrap();
        let last = frame.commands.pop();
        let Some(Command::Present {
            target: PresentTarget::Surface { texture, .. },
        }) = last
        else {
            panic!("a session's frame ends with its picture");
        };
        frame
            .commands
            .push(Command::ReadTexture { texture, into: 1 });
        self.draw(frame).remove(0)
    }
    /// The steps the oldest load takes, and the picture after its last one.
    fn finish(&mut self) -> (usize, Vec<u8>) {
        for steps in 1.. {
            let done = self.step().unwrap();
            let picture = self.frame();
            if done {
                return (steps, picture);
            }
        }
        unreachable!()
    }
    fn lose_the_device(&mut self) {
        self.gpu.simulate_loss();
        self.gpu.recover().unwrap();
        self.generation += 1;
        self.session.rebuild(self.generation).unwrap();
        while let Some(frame) = self.session.restore_models().unwrap() {
            self.draw(frame);
        }
    }
}

#[test]
fn an_app_fills_replaces_and_empties_a_place() {
    let mut app = App::new(Plan::default());
    app.load(LEFT, painted(LEFT, 0)).unwrap();
    let (steps, first) = app.finish();
    assert!(steps > 1, "the picture takes more than one step");
    same(
        &first,
        &made(Plan::default(), &[painted(LEFT, 0)]),
        "a load",
    );
    assert!(!app.uploads.loading());

    // A refusal says what is short, and the model stays.
    let large = converted(LEFT, &upload(512, 0));
    let refused = app.load(LEFT, large).unwrap_err();
    assert_eq!(
        refused,
        "E0532: the model needs 1 colour layers of 512 pixels, and its place has 0; fix: load a smaller model, or reserve more in `LateModels`"
    );
    let unknown = app.load("uploads/other.glb", plain(LEFT)).unwrap_err();
    assert!(unknown.starts_with("E0530: the game reserves no place"));
    for moves in [arm(LEFT), smiling(LEFT)] {
        let moving = app.load(LEFT, moves).unwrap_err();
        assert!(
            moving.starts_with("E0536: the model has joints"),
            "{moving}"
        );
    }
    let mut damaged = painted(LEFT, 1).bundle().unwrap();
    *damaged.last_mut().unwrap() ^= 1;
    let damaged = app.session.load_model(&mut app.uploads, LEFT, &damaged);
    assert!(String::from(damaged.unwrap_err()).starts_with("E0533: the upload is refused (E08"));
    assert!(!app.uploads.loading());
    same(&app.frame(), &first, "a place whose load was refused");

    // Two loads for one place: the first ends with a refusal, the second is shown.
    app.load(LEFT, painted(LEFT, 1)).unwrap();
    app.load(LEFT, plain(LEFT)).unwrap();
    assert!(app.step().unwrap_err().starts_with("E0534: another load"));
    let (_, second) = app.finish();
    same(
        &second,
        &made(Plan::default(), &[plain(LEFT)]),
        "a replacement",
    );

    app.unload(LEFT);
    assert_eq!(lit(&app.frame()), 0, "an empty place draws nothing");
}

#[test]
fn an_animated_place_takes_models_that_move_and_keeps_them() {
    let plan = Plan {
        moving: true,
        ..Plan::default()
    };
    let mut app = App::new(plan);
    app.load(RIGHT, plain(RIGHT)).unwrap();
    app.finish();
    assert_eq!(app.clips, []);
    for model in [arm(LEFT), smiling(LEFT)] {
        let expected = made(plan, &[model.clone(), plain(RIGHT)]);
        let clips = model
            .clips
            .iter()
            .map(|c| (c.name().to_owned(), c.length()));
        let clips: Vec<_> = clips.collect();
        app.load(LEFT, model).unwrap();
        same(&app.finish().1, &expected, "a model that moves");
        assert_eq!(app.clips, clips);
        app.lose_the_device();
        same(&app.frame(), &expected, "after a lost device");
    }
    app.unload(LEFT);
    assert_eq!(lit(&app.frame()), 0, "what was attached went too");
}

/// The device goes before each step of a load, and after the last.
#[test]
fn models_come_back_after_a_lost_device() {
    let both = made(Plan::default(), &[painted(LEFT, 0), plain(RIGHT)]);
    let mut app = App::new(Plan::default());
    app.load(RIGHT, plain(RIGHT)).unwrap();
    app.finish();
    app.load(LEFT, painted(LEFT, 0)).unwrap();
    let steps = app.finish().0;
    for lost in 0..=steps {
        app.unload(LEFT);
        app.load(LEFT, painted(LEFT, 0)).unwrap();
        for _ in 0..lost {
            app.step().unwrap();
            app.frame();
        }
        app.lose_the_device();
        if app.uploads.loading() {
            app.finish();
        }
        same(
            &app.frame(),
            &both,
            &format!("a device lost after {lost} steps"),
        );
    }
}

#[test]
fn native_world_steps_uploads_and_restores_before_drawing() {
    use exact_game_hosted::{
        exact_game_host::{
            Event, Format, FrameClock, HostTime, Next, ViewFacts, WallTime, World as _,
        },
        HostedWorld,
    };
    let mut session = Session::new(0, 1);
    let origin = Origin::of::<Scene>(
        Identity::default(),
        data::encode(&Plan::default()),
        1,
        lit_view,
    );
    session.make(|| Ok(origin)).unwrap();
    let uploads = session
        .reserve(|renderer| {
            let assets = ModelAssets::new(Shelf::default(), &catalogue(None, &[]).unwrap())?
                .reserve(room())?;
            let (solids, animation) = Solids::new().animated_models(assets, 1, 64).unwrap();
            renderer.add(solids);
            Ok(animation)
        })
        .unwrap();
    session.layer_bound(BOUND).unwrap();
    let mut world = HostedWorld::new(session, None).unwrap();
    let wake = exact_gpu_device::NoticeWake::default();
    let models = world.models(uploads, wake.clone()).unwrap();
    let format = Format::Rgba8Unorm;
    world.shaders(format, 1, &mut |_| Ok(())).unwrap();
    world
        .view(ViewFacts {
            points: [96., 64.],
            scale: 1.,
            safe: [0.; 4],
        })
        .unwrap();
    let mut gpu = device::device().unwrap();
    let mut n = 0;
    let mut draw = |world: &mut HostedWorld, gpu: &mut WgpuDevice| {
        let period = 16_666_667;
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        let answer = world
            .frame(
                FrameClock {
                    began: HostTime(n * period),
                    target: HostTime((n + 1) * period),
                    period,
                },
                &mut frame,
            )
            .unwrap();
        if let Some(texture) = answer.picture {
            frame
                .commands
                .push(Command::ReadTexture { texture, into: 1 });
        }
        let pixels = device::draw_after(gpu, n, &[frame]).pop();
        n += 1;
        (answer.next, pixels)
    };
    let initial = (0..50).find_map(|_| draw(&mut world, &mut gpu).1).unwrap();
    assert_eq!(lit(&initial), 0);
    let load = |model: Converted| models.load_model(LEFT, model.bundle().unwrap()).unwrap();
    let first = load(painted(LEFT, 0));
    assert!(wake.take_draw());
    assert!(models.unload_model(LEFT).is_err());
    assert_eq!(draw(&mut world, &mut gpu).0, Next::Frame);
    assert!(first.try_recv().is_err());
    models.retry_draw();
    assert!(wake.take_draw(), "the upload still needs another frame");
    let second = load(painted(LEFT, 1));
    draw(&mut world, &mut gpu);
    assert!(first.try_recv().unwrap().unwrap_err().starts_with("E0534:"));
    let expected = made(Plan::default(), &[painted(LEFT, 1)]);
    let mut frames = 0;
    loop {
        let (next, picture) = draw(&mut world, &mut gpu);
        if let Ok(result) = second.try_recv() {
            assert_eq!(result, Ok(true));
            same(&picture.unwrap(), &expected, "hosted replacement");
            break;
        }
        assert_eq!(next, Next::Frame);
        frames += 1;
        assert!(frames < 50);
    }
    wake.take_draw();
    models.retry_draw();
    assert!(!wake.draw_requested(), "the replacement has been answered");
    let refused = load(converted(LEFT, &upload(512, 0)));
    draw(&mut world, &mut gpu);
    assert!(refused
        .try_recv()
        .unwrap()
        .unwrap_err()
        .starts_with("E0532: the model needs"));
    world.state(Event::Hide, WallTime(8)).unwrap();
    assert!(draw(&mut world, &mut gpu).1.is_none());
    world.state(Event::Show, WallTime(9)).unwrap();
    same(
        &draw(&mut world, &mut gpu).1.unwrap(),
        &expected,
        "on return",
    );
    world.state(Event::Lose, WallTime(10)).unwrap();
    gpu.simulate_loss();
    gpu.recover().unwrap();
    world.state(Event::Recover, WallTime(11)).unwrap();
    world.shaders(format, 2, &mut |_| Ok(())).unwrap();
    let restored = (0..50).find_map(|_| draw(&mut world, &mut gpu).1).unwrap();
    same(&restored, &expected, "first recovered frame");
    let empty = models.unload_model(LEFT).unwrap();
    assert_eq!(lit(&draw(&mut world, &mut gpu).1.unwrap()), 0);
    assert_eq!(empty.try_recv().unwrap(), Ok(false));
    let mut change = |bytes| {
        let reply = models.change_model(LEFT, bytes).unwrap();
        for _ in 0..50 {
            let (_, picture) = draw(&mut world, &mut gpu);
            if let Ok(result) = reply.try_recv() {
                if result.is_err() {
                    world.state(Event::Hide, WallTime(12)).unwrap();
                    world.state(Event::Show, WallTime(13)).unwrap();
                    return (result, draw(&mut world, &mut gpu).1.unwrap());
                }
                return (result, picture.unwrap());
            }
        }
        panic!("missing model reply")
    };
    let moving = |clips: &[(&str, f32)]| {
        let bytes = models::moving_triangle(clips);
        convert(&bytes, LEFT, 60, &Budget::default())
            .unwrap()
            .bundle()
            .unwrap()
    };
    let (answer, picture) = change(Some(moving(models::THREE)));
    assert_eq!(
        answer,
        Ok(Some(vec![
            ("Left".into(), 0.5),
            ("Look up ↑".into(), 1.25),
            ("Right".into(), 2.)
        ]))
    );
    assert_ne!(lit(&picture), 0);
    let (bad, kept) = change(Some(vec![0]));
    assert!(bad.unwrap_err().starts_with("E0533:"));
    same(&picture, &kept, "the model after a refused replacement");
    assert_eq!(
        change(Some(moving(&[("Down", 3.)]))).0,
        Ok(Some(vec![("Down".into(), 3.)]))
    );
    assert_eq!(
        change(Some(plain(LEFT).bundle().unwrap())).0,
        Ok(Some(vec![]))
    );
    assert_eq!(change(None).0, Ok(None));
    let pending = load(plain(LEFT));
    drop(world);
    assert!(matches!(
        pending.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
    assert!(models.unload_model(LEFT).is_err());
}

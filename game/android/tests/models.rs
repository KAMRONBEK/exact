//! Load and clear a place through the Android world constructor (LLP 1183.007 L6).
use exact_game_android::Registered;
use exact_game_host::{Format, Frame, FrameClock, HostTime, Made, ViewFacts, WallTime};
use exact_game_hosted::{DeviceEvent, Models};
use exact_game_model_preview::{hosted_world, hosted_world_with_assets, places};
use exact_gpu_device::NoticeWake;
use std::io::{self, Read};

#[path = "../../asset-bake/tests/models/mod.rs"]
mod files;

fn mount() -> (Made<DeviceEvent>, Models, NoticeWake) {
    let game = Registered {
        name: "preview",
        hosted: hosted_world,
        hosted_with_assets: Some(hosted_world_with_assets),
        bundle_sha256: None,
    };
    let wake = NoticeWake::default();
    let mut worker = None;
    let make = game.make_with_assets(None, None, Default::default(), None, |world| {
        worker = Some(world.reserve_models(places, wake.clone()));
        assert!(world
            .reserve_models(|_| panic!("reserved twice"), wake.clone())
            .is_err());
    });
    let mounted = make("{}", None, WallTime(0)).unwrap();
    (mounted, worker.unwrap().unwrap(), wake)
}

#[test]
fn the_registered_preview_answers_once_on_each_picture() {
    let (made, models, wake) = mount();
    let Made::Ready { mut world, .. } = made else {
        panic!("fresh preview")
    };
    world
        .shaders(Format::Rgba8Unorm, 1, &mut |_| Ok(()))
        .unwrap();
    world
        .view(ViewFacts {
            points: [96., 64.],
            scale: 1.,
            safe: [0.; 4],
        })
        .unwrap();
    let triangle = exact_game_glb::convert(
        &files::triangle("", ""),
        "triangle.glb",
        60,
        &Default::default(),
    )
    .unwrap()
    .bundle()
    .unwrap();
    #[cfg(feature = "models")]
    let (send, retry) = {
        let port = exact_android_shell::models::ModelPort::default();
        let retry = exact_game_android::publish_models(&port, models);
        (port.worker().unwrap(), retry)
    };
    let mut time = 0;
    for expected in [true, false] {
        #[cfg(feature = "models")]
        let reply = send("stage", expected.then(|| triangle.clone())).unwrap();
        #[cfg(not(feature = "models"))]
        let reply = if expected {
            models
                .read_model("stage", triangle.as_slice(), triangle.len())
                .unwrap()
        } else {
            models.unload_model("stage").unwrap()
        };
        assert!(wake.take_draw());
        #[cfg(feature = "models")]
        {
            retry();
            assert!(wake.take_draw());
        }
        assert_eq!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
        for _ in 0..50 {
            let period = 16_666_667;
            let clock = FrameClock {
                began: HostTime(time),
                target: HostTime(time + period),
                period,
            };
            time += period;
            let mut frame = Frame {
                commands: vec![],
                bytes: vec![],
            };
            let answer = world.frame(clock, &mut frame).unwrap();
            match reply.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                Err(_) => panic!("closed before answering"),
                Ok(result) => {
                    assert!(answer.picture.is_some());
                    assert_eq!(result, Ok(expected));
                    break;
                }
            }
        }
        assert_eq!(
            reply.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        );
    }
}

#[test]
fn closing_the_preview_stops_the_stream_before_the_next_read() {
    let (mounted, models, wake) = mount();
    let mut stream = io::repeat(1).take(20);
    assert!(models.read_model("stage", &mut stream, 8).is_err());
    assert_eq!(stream.limit(), 11);
    assert!(!wake.draw_requested());
    let pending = models.unload_model("stage").unwrap();
    assert!(wake.take_draw());
    struct ClosingStream {
        mounted: Option<Made<DeviceEvent>>,
        reads: usize,
    }
    impl Read for ClosingStream {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            drop(self.mounted.take());
            bytes[0] = 1;
            Ok(1)
        }
    }
    let mut stream = ClosingStream {
        mounted: Some(mounted),
        reads: 0,
    };
    let why = models.read_model("stage", &mut stream, 8).unwrap_err();
    assert_eq!(stream.reads, 1);
    assert!(why.0.contains("closed"));
    assert_eq!(
        pending.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
    assert!(!wake.draw_requested());
}

#[cfg(feature = "models")]
#[test]
fn android_workers_follow_their_own_mount() {
    use exact_android_shell::models::ModelPort;
    let port = ModelPort::default();
    assert!(port.worker().is_none());
    let (made, models, wake) = mount();
    let retry = exact_game_android::publish_models(&port, models);
    retry();
    assert!(!wake.draw_requested());
    let worker = port.worker().unwrap();
    let reply = worker("stage", None).unwrap();
    assert!(wake.take_draw());
    assert_eq!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
    drop(made);
    assert_eq!(
        reply.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    );
    assert!(worker("stage", Some(vec![]))
        .unwrap_err()
        .contains("closed"));
}

#[cfg(feature = "models")]
#[test]
fn a_bad_reservation_stops_world_construction() {
    let game = Registered {
        name: "preview",
        hosted: hosted_world,
        hosted_with_assets: None,
        bundle_sha256: None,
    };
    let make = game.try_make_with_assets(None, None, Default::default(), None, |world| {
        world.reserve_models(
            |_| {
                Err(exact_game_session::Refusal {
                    code: "E0533",
                    sentence: "no preview places".into(),
                })
            },
            NoticeWake::default(),
        )?;
        Ok(())
    });
    let made = make("{}", None, WallTime(0));
    assert!(
        matches!(made, Err(exact_game_host::Refusal(why)) if why.contains("no preview places"))
    );
}

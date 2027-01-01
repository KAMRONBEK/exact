//! Load and clear a place through the Android world constructor (LLP 1183.007 L6).
use exact_game_android::Registered;
use exact_game_animated_preview::{hosted_world, hosted_world_with_assets, places};
use exact_game_host::{Format, Frame, FrameClock, HostTime, Made, ViewFacts, WallTime};
use exact_game_hosted::{DeviceEvent, Models};
use exact_gpu_device::NoticeWake;
use std::io::{self, Read};

#[path = "../../asset-bake/tests/models/mod.rs"]
mod files;

#[cfg(feature = "models")]
#[path = "support/frame_host.rs"]
mod support;

fn mount_with(
    pictures: Option<exact_game_hosted::ModelPictures>,
) -> (Made<DeviceEvent>, Models, NoticeWake) {
    let game = Registered {
        name: "preview",
        hosted: hosted_world,
        hosted_with_assets: Some(hosted_world_with_assets),
        bundle_sha256: None,
    };
    let wake = NoticeWake::default();
    let mut worker = None;
    let make = game.make_with_assets(None, None, Default::default(), None, |world| {
        worker = Some(world.reserve_model_pictures(places, wake.clone(), pictures));
        assert!(world
            .reserve_models(|_| panic!("reserved twice"), wake.clone())
            .is_err());
    });
    let mounted = make("{}", None, WallTime(0)).unwrap();
    (mounted, worker.unwrap().unwrap(), wake)
}

#[test]
fn the_registered_preview_answers_once_on_each_picture() {
    #[cfg(feature = "models")]
    let mut host = exact_game_android::AndroidFrameHost::unsaved(
        exact_game_mount::Forecast::new(std::num::NonZeroU64::new(16_666_667).unwrap()).unwrap(),
        support::NoWindow,
        support::Clocks {
            monotonic: 0,
            boottime: 0,
        },
        exact_android_shell::LaunchClock::start(|| (0, 0)),
    );
    #[cfg(feature = "models")]
    let pictures = Some(host.model_pictures());
    #[cfg(not(feature = "models"))]
    let pictures = None;
    let (made, models, wake) = mount_with(pictures);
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
    let moving = exact_game_glb::convert(
        &files::moving_triangle(files::THREE),
        "moving.glb",
        60,
        &Default::default(),
    )
    .unwrap()
    .bundle()
    .unwrap();
    for (bytes, _animations) in [
        (Some(&moving), files::THREE),
        (Some(&triangle), &[]),
        (None, &[]),
    ] {
        let expected = bytes.is_some();
        #[cfg(feature = "models")]
        let clips = bytes.map(|_| {
            _animations
                .iter()
                .map(|(name, seconds)| (name.to_string(), f64::from(*seconds)))
                .collect()
        });
        #[cfg(feature = "models")]
        let reply = send("stage", bytes.cloned()).unwrap();
        #[cfg(not(feature = "models"))]
        let reply = if let Some(file) = bytes {
            models
                .read_model("stage", file.as_slice(), file.len())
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
            #[cfg(feature = "models")]
            assert_eq!(
                reply.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty),
                "encoding a picture cannot answer an Android model request"
            );
            #[cfg(feature = "models")]
            if answer.picture.is_some() {
                use exact_game_mount::{FrameHost, FrameTiming, Output, Reading, TargetKind};
                use exact_gpu_device::{Presentation, SubmissionId};
                let mut receipt = |began: HostTime, outcome| {
                    host.output(Output::Reading(Reading::Picture {
                        id: SubmissionId(began.0),
                        update: FrameTiming {
                            clock: FrameClock { began, ..clock },
                            kind: TargetKind::Display,
                        },
                        outcome,
                    }));
                };
                receipt(clock.began, Presentation::PresentSkipped);
                let shown = Presentation::Presented { at: time };
                if clock.began.0 > 0 {
                    receipt(HostTime(clock.began.0 - 1), shown.clone());
                }
                assert_eq!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
                if expected {
                    receipt(clock.began, shown);
                } else {
                    receipt(clock.began, Presentation::NotReported);
                    assert_eq!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
                    for later in 1..=3 {
                        let next = FrameClock {
                            began: HostTime(time),
                            target: HostTime(time + period),
                            period,
                        };
                        time += period;
                        assert!(world.frame(next, &mut frame).unwrap().picture.is_some());
                        receipt(next.began, Presentation::NotReported);
                        if later < 3 {
                            assert_eq!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
                        }
                    }
                }
            }
            match reply.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                Err(_) => panic!("closed before answering"),
                Ok(result) => {
                    assert!(answer.picture.is_some());
                    #[cfg(feature = "models")]
                    {
                        assert_eq!(result, Ok(clips));
                        if let Some((name, seconds)) =
                            result.unwrap().and_then(|list| list.into_iter().nth(1))
                        {
                            world
                                .admit(exact_game_host::Input::Post {
                                    at: HostTime(time),
                                    text: &format!("play {seconds} {name}"),
                                })
                                .unwrap();
                        }
                    }
                    #[cfg(not(feature = "models"))]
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
    let (mounted, models, wake) = mount_with(None);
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
    let (made, models, wake) = mount_with(None);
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

//! Read the eight bits drawn into each frame of the silent 30 fps fixture.
//! The painter sees the decoder's pictures without a window or screen capture.
#[cfg(feature = "video-feed")]
#[path = "preview.rs"]
mod preview;

use super::*;
use crate::AudioFile;
use display::VideoPart;
use std::time::Instant;

fn part(start: f64, end: f64, repeat: bool) -> VideoPart {
    VideoPart {
        start: Some(start),
        end: Some(end),
        repeat,
        current: None,
    }
}

fn number(p: &display::Picture) -> u32 {
    let bits = (0..8).fold(0, |bits, i| {
        let x = p.width * (2 * i + 1) / 16;
        let pixel = p.pixels[(p.width * (p.height / 2) + x) as usize];
        bits * 2 + u32::from((pixel >> 16 & 255) > 127)
    });
    bits.checked_sub(1).expect("numbered frame")
}

fn with_clip(run: impl FnOnce(&Playback, AudioTrack, mpsc::Receiver<()>)) {
    play(
        include_bytes!("../../../../web/tests/fixtures/video-part/assets/numbers.mp4"),
        run,
    )
}

fn play(bytes: &[u8], run: impl FnOnce(&Playback, AudioTrack, mpsc::Receiver<()>)) {
    let clip = AudioFile {
        mime: "video/mp4",
        bytes: bytes.into(),
    };
    let files = MediaFiles::Snapshots(Arc::new([("clip".into(), clip)].into()));
    let track = AudioTrack {
        node: 1,
        generation: 1,
        source: "clip".into(),
        paused: false,
    };
    let (tx, rx) = mpsc::channel();
    thread::scope(|scope| {
        let playback = Playback::start(
            scope,
            0,
            files,
            true,
            true,
            #[cfg(feature = "video-feed")]
            Default::default(),
            move || {
                let _ = tx.send(());
            },
            |_| (),
        );
        run(&playback, track, rx);
    });
}

#[test]
#[ignore = "requires a Direct3D 11 device and the H.264 decoder of Windows"]
fn seeded_a_paused_part_shows_its_first_frame_and_clamps_seeks() {
    with_clip(|playback, mut track, rx| {
        track.paused = true;
        let mut pictures = playback.pictures();
        let mut wanted = part(1., 2., false);
        for (time, expected) in [(None, 30), (Some(1.5), 45), (Some(3.), 59), (Some(0.), 30)] {
            wanted.current = time;
            let limit = Instant::now() + Duration::from_secs(10);
            loop {
                let (event, _) = playback.update(
                    Some(&track),
                    Some(0.),
                    None,
                    Some(Video {
                        cuts: None,
                        room: (128, 32),
                        target: Target::Painter,
                        part: Some(wanted),
                        #[cfg(feature = "video-feed")]
                        fit: 0,
                        #[cfg(feature = "video-feed")]
                        best: false,
                    }),
                    false,
                    None,
                    || true,
                );
                assert!(!matches!(
                    event,
                    Some(AudioEvent::Error | AudioEvent::Ended)
                ));
                if let Some(picture) = pictures("clip") {
                    let frame = number(&picture);
                    println!("paused {time:?} frame {frame}");
                    assert!((30..60).contains(&frame));
                    if frame == expected {
                        break;
                    }
                }
                if event.is_none() {
                    rx.recv_timeout(limit.saturating_duration_since(Instant::now()))
                        .expect("paused picture");
                }
            }
        }
    });
}

#[test]
#[ignore = "requires a Direct3D 11 device and the H.264 decoder of Windows"]
fn seeded_touching_parts_play_through_and_a_repeat_stays_inside_its_bounds() {
    with_clip(|playback, track, rx| {
        let (mut pictures, seek) = (playback.pictures(), playback.seeker());
        let mut wanted = part(0., 2.5, false);
        wanted.current = Some(0.);
        let (mut ends, mut wraps) = (0, 0);
        let mut transitions = Vec::new();
        let mut frames = Vec::new();
        let start = Instant::now();
        let limit = start + Duration::from_secs(25);
        loop {
            let (event, _) = playback.update(
                Some(&track),
                Some(0.),
                Some(1.),
                Some(Video {
                    cuts: None,
                    room: (128, 32),
                    target: Target::Painter,
                    part: Some(wanted),
                    #[cfg(feature = "video-feed")]
                    fit: 0,
                    #[cfg(feature = "video-feed")]
                    best: false,
                }),
                false,
                None,
                || true,
            );
            let mut again = event.is_some();
            // The last still can be redrawn while the new seek is in flight.
            let held = |n: &u32| ends == 2 && frames.is_empty() && *n == 119;
            if let Some(n) = pictures("clip").as_ref().map(number).filter(|n| !held(n)) {
                let previous = frames.last().copied();
                if previous != Some(n) {
                    println!("{} ms frame {n}", start.elapsed().as_millis());
                    frames.push(n);
                }
                if ends == 0 && (15..30).contains(&n) && wanted.start == Some(0.) {
                    wanted = part(2.5, 4., false);
                    again = true;
                } else if ends == 2 && wraps < 2 {
                    assert!((30..60).contains(&n), "loop showed {n}");
                    if previous.is_some_and(|last| n < last) {
                        assert_eq!(n, 30);
                        wraps += 1;
                        if wraps == 2 {
                            wanted = part(2.5, 3.5, false);
                            seek(&track, 3.);
                            again = true;
                        }
                    }
                } else if wraps == 2 {
                    assert!((90..105).contains(&n), "fastSeek showed {n}");
                }
            }
            match event {
                Some(AudioEvent::Error | AudioEvent::RateRefused) => panic!("playback failed"),
                Some(AudioEvent::Play) => transitions.push("play"),
                Some(AudioEvent::Playing(_)) => transitions.push("playing"),
                Some(AudioEvent::Pause) => transitions.push("pause"),
                Some(AudioEvent::Seeked) => transitions.push("seeked"),
                Some(AudioEvent::Ended) => {
                    ends += 1;
                    let expected: &[&str] = match ends {
                        1 => &["play", "playing"],
                        2 => &["pause"],
                        _ => &["play", "playing", "seeked", "pause"],
                    };
                    assert_eq!(transitions, expected);
                    transitions.clear();
                    println!("{} ms ended {ends}", start.elapsed().as_millis());
                    match ends {
                        1 => assert!(frames.last().is_some_and(|n| (73..=77).contains(n))),
                        2 => {
                            assert!(frames.windows(2).any(|pair| pair == [74, 75]));
                            assert_eq!(frames.last(), Some(&119));
                            frames.clear();
                            wanted = part(1., 2., true);
                        }
                        _ => {
                            assert_eq!(wraps, 2);
                            assert_eq!(frames.last(), Some(&104));
                            assert!(playback.state.lock().unwrap().take_event(true).is_none());
                            break;
                        }
                    }
                }
                _ => (),
            }
            assert!(Instant::now() < limit);
            if !again {
                rx.recv_timeout(limit.saturating_duration_since(Instant::now()))
                    .expect("next frame or event");
            }
        }
    });
}

#[test]
#[ignore = "requires the H.264 decoder of Windows"]
fn seeded_bounds_after_open_repeat_then_stop_without_a_trailing_tick() {
    with_clip(|playback, track, rx| {
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut part = None;
        let mut pictures = playback.pictures();
        let mut last = 0;
        let mut wrapped = false;
        loop {
            let (event, _) = playback.update(
                Some(&track),
                Some(0.),
                None,
                Some(Video {
                    cuts: None,
                    room: (128, 32),
                    target: Target::Painter,
                    part,
                    #[cfg(feature = "video-feed")]
                    fit: 0,
                    #[cfg(feature = "video-feed")]
                    best: false,
                }),
                false,
                None,
                || true,
            );
            if let Some(frame) = pictures("clip").as_ref().map(number) {
                if part.is_none() && frame >= 4 {
                    part = Some(VideoPart {
                        end: Some(1.),
                        repeat: true,
                        ..Default::default()
                    });
                }
                assert!(frame < 30, "passed the new end at frame {frame}");
                if last >= 25 && frame < 5 {
                    wrapped = true;
                    part.as_mut().unwrap().repeat = false;
                }
                last = frame;
            }
            match event {
                Some(AudioEvent::Ended) => {
                    assert!(wrapped);
                    assert!(playback.state.lock().unwrap().take_event(true).is_none());
                    break;
                }
                Some(AudioEvent::Error) => panic!("decoder failed"),
                None => rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("frame or boundary"),
                _ => (),
            }
        }
    });
}

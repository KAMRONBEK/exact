//! Read the frames and the process audio of the Windows player without a visible window.
#[path = "capture.rs"]
mod capture;
use capture::{apartment, picker, Inbox, Window};

#[path = "../../../../modules/schema/src/local/install/window-capture/audio.rs"]
mod sound;

use super::{number, play, with_clip, AudioEvent, Duration, Instant, Target, Video};

#[test]
#[ignore = "requires Direct3D 11 and the Windows H.264 decoder"]
fn seeded_cuts_seek_in_the_file_and_hold_the_last_picture() {
    with_clip(|player, mut track, rx| {
        track.paused = true;
        let mut pictures = player.pictures();
        let seek = player.seeker();
        for (time, frame, position) in [
            (None, 45, 1.5),
            (Some(2.5), 90, 3.),
            (Some(5.), 104, 3.5),
            (Some(0.), 30, 1.),
        ] {
            if let Some(t) = time {
                seek(&track, t);
            }
            let video = Video {
                cuts: Some("1:2,3:3.5"),
                target: Target::Painter,
                room: (128, 32),
                part: Some(display::VideoPart {
                    current: Some(1.5),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let until = Instant::now() + Duration::from_secs(15);
            let (mut shown, mut told, mut landed) = (false, false, time.is_none());
            while !shown || !told || !landed {
                let (event, _) = player.update(
                    Some(&track),
                    Some(0.),
                    None,
                    Some(video),
                    false,
                    None,
                    || true,
                );
                if let Some(picture) = pictures("clip") {
                    assert_eq!(number(&picture), frame);
                    shown = true;
                }
                match event {
                    Some(AudioEvent::TimeUpdate(t)) => {
                        assert_eq!(t, position);
                        told = true;
                    }
                    Some(AudioEvent::Seeked) => {
                        assert!(!landed);
                        landed = true;
                    }
                    Some(AudioEvent::DurationChange(4.)) => assert!(time.is_none()),
                    Some(_) => panic!("unexpected event at {time:?}"),
                    None if !shown || !told || !landed => {
                        rx.recv_timeout(until.saturating_duration_since(Instant::now()))
                            .expect("picture or seek");
                    }
                    None => (),
                }
            }
        }
    });
}

// numbers.mp4 with a 48 kHz mono AAC track, 500, 700, 900 and 1100 Hz in successive seconds.
#[test]
#[ignore = "requires Windows process loopback, Direct3D 11, H.264 and AAC"]
fn seeded_cuts_join_numbered_frames_and_their_tones() {
    let window = Window::create().unwrap();
    let inbox = std::sync::Arc::new(Inbox::default());
    let (tx, samples) = std::sync::mpsc::channel();
    let _capture = sound::start(&window.0, &inbox, move |packet| {
        let block = match packet.frames {
            sound::Frames::Pcm(data) => data.iter().map(|p| p[0]).collect(),
            sound::Frames::Silence(count) => vec![0; count as usize],
        };
        let _ = tx.send(block);
    })
    .unwrap();
    let wait = Duration::from_secs(15);
    samples
        .recv_timeout(wait)
        .expect("process loopback started");
    play(include_bytes!("tones.mp4"), |player, track, rx| {
        let video = Video {
            cuts: Some("0:1,2:2.5,3:4"),
            room: (128, 32),
            target: Target::Painter,
            ..Default::default()
        };
        let mut pictures = player.pictures();
        let mut frames = Vec::new();
        let mut ends = Vec::new();
        let mut story = Vec::new();
        let mut last = 0.;
        let until = Instant::now() + wait;
        while ends.len() < 3 {
            let (event, _) = player.update(
                Some(&track),
                Some(1.),
                None,
                Some(video),
                false,
                None,
                || true,
            );
            if let Some(frame) = pictures("clip").as_ref().map(number) {
                assert!(
                    frame < 30 || (60..75).contains(&frame) || (90..120).contains(&frame),
                    "frame {frame}"
                );
                if frames.last() != Some(&frame) {
                    frames.push(frame);
                }
            }
            use AudioEvent::*;
            match event {
                Some(DurationChange(t)) => assert!((t - 4.).abs() < 0.025),
                Some(Play) => story.push("play"),
                Some(Playing(_)) => story.push("playing"),
                Some(Pause) => story.push("pause"),
                Some(TimeUpdate(t)) => last = t,
                Some(Ended) => {
                    story.push("end");
                    ends.push(last);
                }
                Some(_) => panic!("unexpected event at {last}"),
                None => rx
                    .recv_timeout(until.saturating_duration_since(Instant::now()))
                    .expect("picture or boundary"),
            }
        }
        assert_eq!(story, ["play", "playing", "end", "end", "pause", "end"]);
        assert_eq!(ends, [1., 2.5, 4.]);
        for pair in [[29, 60], [74, 90]] {
            assert!(frames.windows(2).any(|p| p == pair), "{frames:?}");
        }
        assert_eq!(frames.last(), Some(&119));
    });
    let mut waves: Vec<_> = samples.try_iter().flatten().collect();
    let start = waves
        .iter()
        .position(|x| x.unsigned_abs() > 200)
        .expect("tone");
    let until = Instant::now() + wait;
    while waves.len() < start + 118_400 {
        waves.extend(
            samples
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .expect("last tone"),
        );
    }
    // No silent stretch of a frame at either join. Count waves over 100 ms on both sides.
    let waves = &waves[start..];
    for (join, before, after) in [(48_000, 50, 90), (72_000, 90, 110)] {
        let area = &waves[join - 4800..join + 4800];
        let mut silent = 0;
        for x in area {
            silent = if x.unsigned_abs() < 100 {
                silent + 1
            } else {
                0
            };
            assert!(silent < 1600, "silence at {join}");
        }
        for (part, expected) in [
            (&waves[join - 6400..join - 1600], before),
            (&waves[join + 1600..join + 6400], after),
        ] {
            let cycles = part.windows(2).filter(|p| p[0] < 0 && p[1] >= 0).count();
            assert!(
                cycles.abs_diff(expected) <= 2,
                "{cycles} waves instead of {expected}"
            );
        }
    }
}

//! Use numbered frames and a clock we can advance without a window.
#[path = "../install/window-capture/encoding.rs"]
mod encoding;

#[path = "../install/window-capture/packet.rs"]
mod packet;

#[path = "../install/window-capture/queue.rs"]
mod queue;

#[path = "../install/window-capture/source.rs"]
mod source;

use queue::{Next, Queue};
use std::time::{Duration, Instant};

#[test]
fn the_installed_video_probe_omits_audio_and_encoder_bindings() {
    let files: std::collections::HashMap<_, _> = crate::local::install::files("window-capture")
        .unwrap()
        .into_iter()
        .collect();
    for file in [
        "windows/encoder.rs",
        "windows/encoding.rs",
        "windows/nv12.rs",
        "windows/audio.rs",
        "windows/packet.rs",
    ] {
        assert!(files.contains_key(file), "{file}");
    }
    let manifest: toml::Table = files["windows/Cargo.toml"].parse().unwrap();
    let deps = &manifest["target"]["cfg(windows)"]["dependencies"];
    let video = deps["windows"]["features"].as_array().unwrap();
    let features = &manifest["features"];
    assert!(features["default"].as_array().unwrap().is_empty());
    for (feature, binding) in [
        ("hevc", "Win32_Media_MediaFoundation"),
        ("hevc", "Win32_System_Variant"),
        ("audio", "Win32_Media_Audio"),
    ] {
        assert!(!video.contains(&toml::Value::from(binding)), "{binding}");
        let enabled = features[feature].as_array().unwrap();
        assert!(enabled.contains(&toml::Value::from(format!("windows/{binding}"))));
    }
    assert_eq!(deps["windows-core"]["optional"].as_bool(), Some(true));
    assert!(!files["module.contract"].contains("windowAudioScope"));
}

#[test]
fn audio_keeps_the_video_clock_across_resize_and_silence_until_stop() {
    use packet::{Frames, Sample};
    let mut seen = Vec::new();
    let mut packets = packet::Packets::new(|s: Sample<'_>| {
        let data = match s.frames {
            Frames::Pcm(stereo) => Some(stereo[0]),
            Frames::Silence(n) => {
                assert_eq!(n, 480);
                None
            }
        };
        seen.push((s.capture_time, data, s.discontinuity));
    });
    let mut audio = |video: &Queue<u64>, time, frames, gap| {
        packets.lend(time, frames, gap, video.ended().is_some());
    };
    let mut video = Queue::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let size = (480, 270);
    let large = (640, 360);
    let origin = 6_000_000_000_u64;
    video.start(size, start);
    video.offer(origin, size, start);
    let Next::Frame(first) = video.next(start) else {
        panic!()
    };
    let pcm = || Frames::Pcm(&[[11, -12]; 480]);
    audio(&video, Some(first + 17), pcm(), false);
    video.offer(origin + 100_000, large, at(10));
    assert!(matches!(video.next(at(110)), Next::Resize(_)));
    assert!(matches!(video.next(at(1010)), Next::Pause));
    audio(&video, Some(6_010_100_000), Frames::Silence(480), true);
    // A bad timestamp must not become a packet at time zero.
    audio(&video, None, pcm(), false);
    video.offer(origin + 12_000_000, large, at(1200));
    let Next::Frame(next) = video.next(at(1200)) else {
        panic!()
    };
    audio(&video, Some(next + 17), pcm(), false);
    video.stop("window-closed");
    audio(&video, Some(6_012_100_017), pcm(), false);
    assert_eq!(
        seen,
        [
            (6_000_000_017, Some([11, -12]), false),
            (6_010_100_000, None, true),
            (6_012_000_017, Some([11, -12]), true),
        ]
    );
}

#[test]
fn seeded_a_slow_consumer_gets_the_newest_frame_until_the_window_closes() {
    let now = Instant::now();
    let size = (1920, 1080);
    let mut queue = Queue::default();
    queue.start(size, now);
    queue.offer(1, size, now);
    assert!(matches!(queue.next(now), Next::Frame(1)));
    for n in 2..=31 {
        queue.offer(n, size, now);
    }
    assert!(matches!(queue.next(now), Next::Frame(31)));
    assert_eq!(queue.skipped, 29);

    let later = now + Duration::from_secs(1);
    assert!(matches!(queue.next(later), Next::Pause));
    assert!(matches!(queue.next(later), Next::Wait(left) if left == Duration::from_secs(1)));
    let later = later + Duration::from_secs(1);
    assert!(matches!(queue.next(later), Next::Pause));
    assert_eq!(queue.skipped, 29);
    queue.offer(32, size, later);
    queue.offer(33, (0, 0), later);
    assert!(matches!(queue.next(later), Next::Pause));
    assert_eq!(queue.skipped, 30, "going blank dropped frame 32");

    queue.offer(34, size, later);
    queue.stop("window-closed");
    queue.offer(35, size, later);
    queue.stop("stopped");
    assert_eq!(queue.ended(), Some("window-closed"));
    assert!(matches!(queue.next(later), Next::End));
}

#[test]
fn shutdown_drains_once_and_preserves_consumer_failures() {
    use queue::Failure::{Capture, Consumer};

    for (failure, open, drain, expected) in [
        (Ok(()), false, Ok(()), "window-closed"),
        (Err(Capture), false, Ok(()), "window-closed"),
        (Err(Capture), true, Ok(()), "failed"),
        (Err(Consumer), false, Ok(()), "failed"),
        (Ok(()), false, Err("drain"), "failed"),
    ] {
        let mut queue = Queue::<()>::default();
        if !open {
            queue.stop("window-closed");
        }
        let mut drains = 0;
        let result = queue::finish(
            failure,
            || source::interruption(open, true),
            |reason| queue.stop(reason),
            || {
                drains += 1;
                drain
            },
        );
        queue.stop(if result.is_err() { "failed" } else { "stopped" });
        assert_eq!(drains, 1);
        assert_eq!(queue.ended(), Some(expected));
    }
}

#[test]
fn seeded_only_the_settled_window_size_replaces_the_pool() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut queue = Queue::default();
    queue.start((800, 600), start);
    for n in 1..=9 {
        queue.offer(n, (800 + n, 600), at(10 * n as u64));
        assert!(matches!(queue.next(at(10 * n as u64)), Next::Frame(i) if i == n));
    }
    queue.offer(10, (809, 600), at(150));
    assert!(matches!(queue.next(at(150)), Next::Frame(10)));
    assert!(matches!(queue.next(at(189)), Next::Wait(left) if left == Duration::from_millis(1)));
    assert!(matches!(queue.next(at(190)), Next::Resize((809, 600))));
    queue.offer(11, (900, 700), at(200));
    queue.offer(12, (809, 600), at(201));
    assert!(matches!(queue.next(at(301)), Next::Frame(12)));
    assert_eq!(queue.skipped, 1);

    queue.offer(13, (1024, 768), at(310));
    assert!(matches!(queue.next(at(410)), Next::Resize((1024, 768))));
    assert_eq!(queue.skipped, 2, "recreating the pool discarded frame 13");
    assert!(matches!(queue.next(at(411)), Next::Wait(_)));
}

#[test]
fn a_window_can_change_its_title_while_the_picker_is_open() {
    let row = |hwnd, thread, process, title: &str| source::Window {
        hwnd,
        thread,
        process,
        title: title.encode_utf16().collect(),
    };
    let choice = row(1, 2, 3, "0:01");
    let mut current = row(1, 2, 3, "0:02");
    assert!(choice.matches(&current));
    current.title.clear();
    assert!(choice.matches(&current));
    assert!(!choice.matches(&row(4, 2, 3, "0:01")));
    assert!(!choice.matches(&row(1, 4, 3, "0:01")));
    assert!(!choice.matches(&row(1, 2, 4, "0:01")));
}

#[test]
fn an_idle_source_pauses_only_while_the_window_and_device_survive() {
    assert_eq!(source::interruption(true, true), None);
    assert_eq!(source::interruption(true, false), Some("failed"));
    assert_eq!(source::interruption(false, true), Some("window-closed"));
}

#[test]
fn a_kept_frame_reserves_its_slot_across_resize_and_stop() {
    use std::sync::Arc;
    let mut slots = [None, None];
    let mut keep = |width| {
        let slot = queue::available(&mut slots)?;
        *slot = Some(Arc::new(width));
        slot.clone()
    };
    let first = keep(800).unwrap();
    let second = keep(900).unwrap();
    assert!(keep(1000).is_none());
    drop(second);
    let third = keep(1000).unwrap();
    assert!(keep(1100).is_none());
    assert_eq!(slots[0].as_deref(), Some(&800));
    drop(slots);
    assert_eq!((*first, *third), (800, 1000));
}

#[test]
fn only_a_known_output_time_can_retire_skipped_frames() {
    let mut frames = encoding::Frames::default();
    assert_eq!(frames.output(0), None);
    for time in 1..=13 {
        if frames.admit(time, frames.pending.back().copied()) {
            frames.pending.push_back(time);
        }
    }
    assert_eq!(frames.pending.len(), 8);
    assert_eq!(frames.dropped, 5);
    assert_eq!(frames.output(14), None);
    assert_eq!(frames.dropped, 5);
    assert_eq!(frames.output(3), Some(7));
    assert_eq!(frames.pending.front(), Some(&3));
    assert_eq!(frames.pending.len(), 6);
}

#[test]
fn a_late_success_cannot_undo_a_drain_timeout() {
    let (_send, done) = std::sync::mpsc::channel();
    let mut worker = encoding::Worker {
        handle: Some(std::thread::spawn(|| Ok(()))),
        done,
    };
    assert_eq!(worker.finish(Duration::ZERO, "timeout"), Err("timeout"));
    assert_eq!(worker.join("panic"), Ok(()));
}

#[test]
fn joining_a_failed_worker_during_capture_leaves_finish_failed() {
    let (send, done) = std::sync::mpsc::channel();
    let mut worker = encoding::Worker {
        handle: Some(std::thread::spawn(move || {
            send.send(()).unwrap();
            Err("output")
        })),
        done,
    };
    assert_eq!(worker.join("panic"), Err("output"));
    assert_eq!(worker.finish(Duration::ZERO, "shutdown"), Err("shutdown"));
}

#[test]
fn window_audio_scope_is_a_read_on_both_desktop_providers() {
    use crate::{codegen, local, Target};
    let app = super::App::new();
    let id = "local/window-capture";
    app.file(
        "app.json",
        r#"{"packages":["local/window-capture"],"grants":["device.window-capture"]}"#,
    );
    for (path, mut text) in local::install::files("window-capture").unwrap() {
        if path == "module.contract" {
            text = text
                .replace(
                    "module:",
                    "enum WindowAudioScope = \"application\" | \"process-tree\"\n\nmodule:",
                )
                .replace(
                    "  stream",
                    "  read windowAudioScope() -> WindowAudioScope\n  stream",
                );
        }
        app.file(&format!("modules/window-capture/{path}"), &text);
    }
    let schema = local::load(&app.0, id, Target::Windows).unwrap();
    let scope = schema
        .operations
        .iter()
        .find(|op| op.name == "windowAudioScope")
        .unwrap();
    assert!(scope.read_only && scope.args.is_empty());
    assert!(schema.enums.iter().any(|e| e.name == "WindowAudioScope"));
    let mac = local::load(&app.0, id, Target::Macos).unwrap();
    let swift = codegen::generate_swift6(&mac, "core", "ExactModules").unwrap();
    assert!(swift.content.contains("func windowAudioScope("));
}

#[test]
fn a_closed_window_takes_priority_over_an_audio_error() {
    assert_eq!(packet::audio_error(false), "window-closed");
    assert_eq!(packet::audio_error(true), "audio-unavailable");
}

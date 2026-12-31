//! What the player copies from a paused clip. It opens no window, and the clip has no sound.
//!
//! `lines.mp4` has 30 frames of 1920 by 1080 pixels, ten a second. Five blocks in the upper half
//! are the bits of the frame's number. The lower half has black and white lines, one pixel wide.
use super::*;
use crate::AudioFile;
use display::Picture;
use std::{collections::HashMap, time::Instant};

fn light(picture: &Picture, x: u32, y: u32) -> i32 {
    (picture.pixels[(y * picture.width + x) as usize] >> 16 & 255) as i32
}

pub(super) fn number(picture: &Picture) -> u32 {
    let (block, y) = (picture.width / 5, picture.height / 4);
    let bit = |n| u32::from(light(picture, n * block + block / 2, y) > 127) << n;
    (0..5).map(bit).sum()
}

/// The mean difference of two pixels side by side in the lines.
pub(super) fn contrast(picture: &Picture) -> i32 {
    let (y, last) = (picture.height * 3 / 4, picture.width - 1);
    let step = |x| (light(picture, x, y) - light(picture, x + 1, y)).abs();
    (0..last).map(step).sum::<i32>() / last as i32
}

#[test]
#[ignore = "requires a Direct3D 11 device and the H.264 decoder of Windows"]
fn seeded_a_paused_clip_shows_the_frame_it_sought_as_sharp_as_its_box() {
    let clip = AudioFile {
        mime: "video/mp4",
        bytes: include_bytes!("lines.mp4")[..].into(),
    };
    let files = MediaFiles::Snapshots(Arc::new(HashMap::from([("clip".into(), clip)])));
    let mut track = AudioTrack {
        node: 1,
        generation: 1,
        source: "clip".into(),
        paused: false,
    };
    let (tx, woken) = mpsc::channel();
    let wake = move || {
        let _ = tx.send(());
    };
    thread::scope(|scope| {
        let playback = Playback::start(
            scope,
            0,
            files,
            true,
            true,
            #[cfg(feature = "video-feed")]
            Default::default(),
            wake,
            |_| (),
        );
        let (mut pictures, seek) = (playback.pictures(), playback.seeker());
        let mut duration = false;
        // Take each picture as the window does, until one of them is `right`.
        let mut until = |what, track: &AudioTrack, room, right: &dyn Fn(&Picture) -> bool| {
            let limit = Instant::now() + Duration::from_secs(30);
            loop {
                let (event, _) = playback.update(
                    Some(track),
                    None,
                    None,
                    Some(Video {
                        cuts: None,
                        room,
                        target: Target::Painter,
                        part: None,
                        #[cfg(feature = "video-feed")]
                        fit: 0,
                        #[cfg(feature = "video-feed")]
                        best: false,
                    }),
                    false,
                    None,
                    || true,
                );
                assert!(
                    !matches!(event, Some(AudioEvent::Error)),
                    "{what}: no playback"
                );
                duration |= matches!(event, Some(AudioEvent::DurationChange(_)));
                if let Some(picture) = pictures("clip").filter(|p| duration && right(p)) {
                    return picture;
                }
                let left = limit.saturating_duration_since(Instant::now());
                woken.recv_timeout(left).expect(what);
            }
        };
        let full = (1920, 1080);
        let size = |p: &Picture| (p.width, p.height);
        let playing = until("a playing frame", &track, full, &|_| true);
        assert_eq!(size(&playing), (960, 540));
        assert!(contrast(&playing) < 64);
        track.paused = true;
        let paused = until("the paused frame", &track, full, &|p| size(p) == full);
        assert!(contrast(&paused) > 192);

        for (seconds, frame) in [(2.05, 20), (0.55, 5), (1.25, 12)] {
            seek(&track, seconds);
            let found = until("the frame sought", &track, full, &|p| number(p) == frame);
            assert_eq!(size(&found), full);
        }
        // The box is wider than the picture, then too large to copy for.
        let small = until("a small box", &track, (900, 270), &|_| true);
        assert_eq!((size(&small), number(&small)), ((480, 270), 12));
        let large = until("a large box", &track, (9000, 8000), &|_| true);
        assert_eq!((size(&large), number(&large)), ((3862, 2172), 12));

        // While the clip plays, no picture has the size of the box. Its last one does.
        seek(&track, 2.55);
        until("a frame near the end", &track, full, &|p| number(p) == 25);
        track.paused = false;
        until("the last frame", &track, full, &|p| {
            size(p) == full && number(p) == 29
        });
    });
}

//! Use the numbered 30 fps movie and the same intervals as the GTK player.
use super::audio::{cuts::Timeline, State, SECOND};
use display::{AudioEvent, AudioTrack};

#[test]
fn cuts_put_picture_and_sound_on_the_same_clock() {
    for (list, ranges) in [
        ("0:0.5,1:1.5,3:4", vec![0..15, 30..45, 90..120]),
        (
            "0.5:0.6,1.5:1.6,2.5:2.6,3.5:3.6",
            vec![15..18, 45..48, 75..78, 105..108],
        ),
        ("1:1.001,1.001:1.5", vec![30..45]),
    ] {
        let clock = Timeline::new(list, 4 * SECOND).unwrap();
        let mut played = 0;
        let kept: Vec<_> = clock
            .ranges()
            .flat_map(|(start, end)| start * 30 / SECOND..end * 30 / SECOND)
            .collect();
        assert!(kept.iter().copied().eq(ranges.iter().cloned().flatten()));
        for frame in ranges.into_iter().flatten() {
            for sample in 0..1600 {
                let at = played * SECOND / 48_000;
                let original = (1600 * frame + sample) * SECOND / 48_000;
                assert_eq!(clock.source(at), original, "{list} at {at}");
                assert_eq!(clock.position(original), at);
                played += 1;
            }
        }
        assert_eq!(clock.length(), played * SECOND / 48_000);
    }
}

#[test]
fn cuts_reject_invalid_or_out_of_file_ranges() {
    for list in [
        "", "1", "-1:2", "1:1", "1:3,2:4", "0:2,", "NaN:2", "1:inf", "3:4.5", "4:4.0001",
    ] {
        assert!(Timeline::new(list, 4 * SECOND).is_none(), "{list}");
    }
    assert_eq!(
        Timeline::new("3:4.0001", 4 * SECOND).unwrap().length(),
        SECOND
    );
}

#[test]
fn cuts_keep_each_end_even_if_a_tick_crosses_several() {
    let mut state = State::default();
    state.timed = true;
    state.video = true;
    let track = AudioTrack {
        node: 1,
        generation: 1,
        source: "clip".into(),
        paused: false,
    };
    let list = "0.25:0.5,1:1.5,3:3.75";
    state.select_cuts(Some(list));
    state.update(Some(&track));
    let load = state.load;
    let first = state.install_cuts(Timeline::new(list, 4 * SECOND).unwrap());
    assert_eq!(first.start, Some(0.));
    state.cut_tick(0, true);
    state.running(load, true);
    state.playing(load, 0);
    state.minimized = true;
    state.cut_tick(2 * SECOND, false);
    state.cut_tick(2 * SECOND, false);
    assert!(state.take_event(true).is_none());
    state.minimized = false;
    use AudioEvent::*;
    assert!(matches!(state.take_event(true), Some(DurationChange(4.))));
    assert!(matches!(state.take_event(true), Some(TimeUpdate(0.25))));
    assert!(matches!(state.take_event(true), Some(Play)));
    assert!(matches!(state.take_event(true), Some(Playing(0.25))));
    for end in [0.5, 1.5, 3.75] {
        assert!(matches!(state.take_event(true), Some(TimeUpdate(t)) if t == end));
        if end == 3.75 {
            assert!(matches!(state.take_event(true), Some(Pause)));
        }
        assert!(matches!(state.take_event(true), Some(Ended)));
    }
    assert!(state.take_event(true).is_none());

    // Replay, then seek over both boundaries while playing.
    state.running(load, true);
    state.cut_tick(0, true);
    state.cut_tick(SECOND, true);
    state.cut_tick(2 * SECOND, false);
    assert!(matches!(state.take_event(true), Some(Play)));
    assert!(matches!(state.take_event(true), Some(TimeUpdate(3.25))));
    assert!(matches!(state.take_event(true), Some(TimeUpdate(3.75))));
    assert!(matches!(state.take_event(true), Some(Pause)));
    assert!(matches!(state.take_event(true), Some(Ended)));
    assert!(state.take_event(true).is_none());
}

#[test]
fn cuts_round_a_gap_forward_and_hold_the_last_included_frame() {
    let clock = Timeline::new("1:2,3:3.5", 4 * SECOND).unwrap();
    for (time, shown, told) in [
        (1.5, 45, 1.5),
        (2., 90, 3.),
        (2.5, 90, 3.),
        (5., 104, 3.5),
        (0., 30, 1.),
    ] {
        let source = (time * SECOND as f64) as i64;
        let (picture, resting) = clock.seek(source);
        assert_eq!(resting, time >= 3.5);
        assert_eq!(
            clock.source(clock.position(source)) as f64 / SECOND as f64,
            told
        );
        assert_eq!(clock.source(picture) * 30 / SECOND, shown);
    }
    let short = Timeline::new("0:1,3:3.0001", 4 * SECOND).unwrap();
    assert_eq!(short.seek(4 * SECOND), (SECOND, true));
    assert_eq!(short.seek(3 * SECOND + 1), (SECOND + 1, false));
}

#[test]
fn cuts_honor_a_seek_during_open_and_report_the_pause_between_ticks() {
    use AudioEvent::*;
    let mut state = State::default();
    state.timed = true;
    state.video = true;
    let mut track = AudioTrack {
        node: 1,
        generation: 1,
        source: "clip".into(),
        paused: false,
    };
    state.seekable = true;
    let list = "1:2,3:3.5";
    state.select_cuts(Some(list));
    state.update(Some(&track));
    state.part = Some(display::VideoPart {
        current: Some(1.5),
        ..Default::default()
    });
    state.seek(&track, 2.5);
    let first = state.install_cuts(Timeline::new(list, 4 * SECOND).unwrap());
    assert_eq!(first.start, Some(1.));
    let (source, explicit) = state.part_seek(true, Some(SECOND * 3 / 2));
    let (at, stop) = state.timeline().unwrap().seek(source.unwrap());
    state.part_jump(at, stop, explicit);
    state.cut_tick(at, true);
    state.running(state.load, true);
    track.paused = true;
    state.update(Some(&track));
    state.cut_tick(at + SECOND / 10, false);
    state.running(state.load, false);
    assert!(matches!(state.take_event(true), Some(DurationChange(4.))));
    assert!(matches!(state.take_event(true), Some(Seeked)));
    assert!(matches!(state.take_event(true), Some(TimeUpdate(3.))));
    assert!(matches!(state.take_event(true), Some(Play)));
    assert!(matches!(state.take_event(true), Some(TimeUpdate(3.1))));
    assert!(matches!(state.take_event(true), Some(Pause)));
    assert!(state.take_event(true).is_none());
}

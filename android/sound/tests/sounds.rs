//! LLP 1096 D9 from an app's actions to the samples. The clip, the hits and the limits are those
//! of the web output's test, `web/tests/sounds-browser.test.mjs`.
use exact_android::sounds::{files, Sounds};
use exact_android_sound::mixer::{mixer, Mixer, Remote, END, LOOP, PLAY, SET};
use exact_android_sound::speaker::Speaker;
use exact_android_sound::wav::{self, Clip};
use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::native_tables::NativeTables;
use exact_core_plan::{Links, StyleColumn};
use exact_engine_api::{Acknowledgement, Answered, Engine, Event, Metrics, Question};
use exact_scene::text::{Measurement, StyledPlatform};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};

/// Counts what a thread allocates or frees, which the audio thread must not.
struct Counting;

thread_local!(static HEAP_CALLS: Cell<usize> = const { Cell::new(0) });

// SAFETY: every call goes to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HEAP_CALLS.set(HEAP_CALLS.get() + 1);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        HEAP_CALLS.set(HEAP_CALLS.get() + 1);
        System.dealloc(block, layout)
    }
}

#[global_allocator]
static HEAP: Counting = Counting;

const RATE: u32 = 48_000;
/// The frames of 2 ms, about what a phone asks for at a time.
const BURST: usize = 96;
/// From the callback to the speaker.
const LATENCY: f64 = 10.;

/// What `CLOCK_MONOTONIC` shows when the session starts.
const SHIFT: f64 = 5000.;
const PAD: &str = r#"sound "assets/pulse.wav"
type Hit = { src: string, at: number, gain: number, group: string }
component Pad:
  action hits:
    playSounds([Hit(src="assets/pulse.wav", at=performanceNow() + 100, gain=0.8, group="pad"), Hit(src="assets/pulse.wav", at=performanceNow() + 225, gain=0.8, group="pad"), Hit(src="assets/pulse.wav", at=performanceNow() + 350, gain=0.8, group="pad")])
  action slide:
    setSounds(group="pad", playbackRate=2, pan=1)
  action quiet:
    stopSounds(group="pad")
  action hit:
    playSound("assets/pulse.wav", gain=0.8)
  action loop:
    playSound("assets/pulse.wav", gain=0.8, group="pad", loop=true, session="ambient")
  view:
    column:
      button "Hits" press=hits testId="hits"
      button "Slide" press=slide testId="slide"
      button "Quiet" press=quiet testId="quiet"
      button "Hit" press=hit testId="hit"
      button "Loop" press=loop testId="loop"
"#;

/// One second at 250 Hz, whose neighbouring samples differ by 0.012 at most.
fn pulse() -> Vec<u8> {
    let samples = (0..RATE).map(|i| (12_000. * (f64::from(i) * PI / 96.).cos()).round() as i16);
    let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for word in [RATE, RATE * 2, 0x0010_0002] {
        file.extend(word.to_le_bytes());
    }
    file.extend(b"data");
    file.extend((RATE * 2).to_le_bytes());
    file.extend(samples.flat_map(i16::to_le_bytes));
    file
}

struct NoText;

impl StyledPlatform for NoText {
    fn measure(&self, _: &Measurement<'_>) -> Metrics {
        Metrics::new(0., 0., 0.)
    }
}

/// The app and its mixer on a simulated clock.
struct App {
    engine: CoreEngine,
    sounds: Sounds,
    remote: Remote,
    mixer: Mixer,
    /// Whether Android took the output away since the last press.
    ended: bool,
    /// When the next frame is heard.
    heard: f64,
    /// What was heard since the app opened.
    left: Vec<f32>,
    right: Vec<f32>,
}

impl App {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/pulse.wav"), pulse()).unwrap();
        std::fs::write(dir.path().join("app.contract"), PAD).unwrap();
        let plan = contract::compile_path(&dir.path().join("app.contract")).unwrap();
        assert_eq!(files(&plan), ["assets/pulse.wav"]);
        let host = HostInputs {
            viewport: exact_engine_api::DEFAULT_VIEWPORT,
            platform: Box::new(NoText),
            column: StyleColumn::Web,
        };
        let links = Links {
            native: Some(&NativeTables::COMMAND_OBSERVER),
            ..exact_core_link::dynamic(host.column)
        };
        let mut engine = CoreEngine::selected(&plan, 7, host, links).unwrap();
        engine.open("/").unwrap();
        let shown = engine.take_revision().unwrap().unwrap().header;
        engine.acknowledge(Acknowledgement::new(
            shown.session,
            shown.revision,
            shown.generation,
        ));
        let (remote, mixer) = mixer(vec![wav::read(&pulse()).unwrap()]);
        Self {
            engine,
            sounds: Sounds::default(),
            remote,
            mixer,
            ended: false,
            heard: LATENCY,
            left: vec![0.; LATENCY as usize * 48],
            right: vec![0.; LATENCY as usize * 48],
        }
    }

    /// Presses a button while the app is on the screen or in the background.
    fn press(&mut self, button: &str, visible: bool) {
        let test_id = button.into();
        let Ok(Answered::Node(Some(node))) = self.engine.sync(Question::Find { test_id }) else {
            panic!("no button {button}");
        };
        let by_ms = Some(self.heard - LATENCY - self.engine.now_ms());
        for event in [Event::Clock { by_ms }, Event::Press { node }] {
            self.engine.post(event);
            self.engine.run();
        }
        let shift = visible.then_some(SHIFT);
        let ended = std::mem::take(&mut self.ended);
        let turn = self.sounds.take(&mut self.engine, shift, ended);
        assert_eq!(turn.dropped, [""; 0]);
        assert!(visible || turn.records.is_empty());
        assert!(self.remote.send(&turn.records));
    }

    fn play_until(&mut self, heard: f64) {
        while self.heard < heard {
            let mut out = [0.; BURST * 2];
            let calls = HEAP_CALLS.get();
            let heard = SHIFT + self.heard;
            self.mixer.render(&mut out, RATE, heard, heard - LATENCY);
            assert_eq!(HEAP_CALLS.get(), calls, "the callback used the heap");
            self.left.extend(out.iter().step_by(2));
            self.right.extend(out.iter().skip(1).step_by(2));
            self.heard += BURST as f64 * 1000. / f64::from(RATE);
        }
    }
}

fn range(side: &[f32], from: usize, to: usize) -> &[f32] {
    &side[from * 48..to * 48]
}

/// Where a hit begins: a loud sample after a quiet one.
fn onset(side: &[f32]) -> Option<usize> {
    side.windows(2).position(|x| x[0] < 0.05 && x[1] > 0.18)
}

#[test]
fn three_hits_a_glide_and_a_stop_reach_the_samples() {
    let mut app = App::open();
    app.press("hits", true);
    app.play_until(400.);
    app.press("slide", true);
    app.play_until(600.);
    app.press("quiet", true);
    app.play_until(700.);

    let right = &app.right;
    assert!(range(right, 0, 95).iter().all(|&x| x == 0.));
    for at in [100, 225, 350] {
        let found = onset(range(right, at - 5, at + 5)).expect("a hit") as f64 / 48. - 5.;
        assert!(found.abs() < 0.1, "the hit due at {at} is {found} ms off");
    }
    let cycles = |from, to| {
        let rises = range(right, from, to).windows(2);
        rises.filter(|x| x[0] < 0. && x[1] >= 0.).count()
    };
    assert_eq!([cycles(355, 395), cycles(450, 490)], [10, 20]);
    let steps = range(right, 395, 430).windows(2);
    let step = steps.map(|x| (x[1] - x[0]).abs()).fold(0., f32::max);
    assert!(step < 0.025, "the glide jumps by {step}");
    assert!(range(&app.left, 480, 500).iter().all(|x| x.abs() < 0.001));
    assert!(range(right, 595, 600).iter().any(|x| x.abs() > 0.2));
    for side in [&app.left, right] {
        assert!(side[600 * 48..].iter().all(|&x| x == 0.), "after the stop");
    }
    assert!(!app.remote.busy());
}

#[test]
fn a_loop_of_an_app_outlasts_its_clip() {
    let mut app = App::open();
    app.press("loop", true);
    app.play_until(2500.);
    app.press("quiet", true);
    app.play_until(2600.);
    // A whole number of cycles, so the seam at one second is no larger a step than any other.
    let steps = range(&app.right, 20, 2490).windows(2);
    let step = steps.map(|x| (x[1] - x[0]).abs()).fold(0., f32::max);
    assert!(step < 0.013, "the seam jumps by {step}");
    assert!(range(&app.right, 2480, 2490).iter().any(|&x| x > 0.18));
    assert!(range(&app.right, 2505, 2600).iter().all(|&x| x == 0.));
}

#[test]
fn a_hit_whose_time_passes_while_the_device_opens_starts_at_once_or_is_dropped() {
    // The hits are due at 100, 225 and 350, and each ends the one before it.
    for (opens, dropped, heard) in [
        (205., 0, true),
        (349., 0, true),
        (355., 1, true),
        (605., 3, false),
    ] {
        let mut app = App::open();
        app.press("hits", true);
        app.heard = opens + LATENCY;
        app.right.clear();
        app.play_until(app.heard + 4.);
        assert_eq!(app.remote.take_dropped().late, dropped, "opened at {opens}");
        let loud = app.right.first().is_some_and(|&x| x > 0.18);
        assert_eq!(loud, heard, "opened at {opens}");
        // A hit for now is never late.
        app.press("hit", true);
        app.heard = 2000.;
        app.right.clear();
        app.play_until(2004.);
        assert!(app.right[0] > 0.18, "opened at {opens}");
    }
}

#[test]
fn a_loop_joins_its_ends_and_changes_across_the_seam_until_it_is_stopped() {
    let record = |kind: u64, values: [f64; 5]| {
        let words = [kind, 1].into_iter().chain(values.map(f64::to_bits));
        words.flat_map(u64::to_ne_bytes).collect::<Vec<u8>>()
    };
    // Its first sample is not the silence that lies beyond a clip.
    let samples: Vec<f32> = (0..101)
        .map(|i| ((i * 37 + 50) % 101) as f32 / 101.)
        .collect();
    let centre = (PI / 4.).cos();
    for rate in [1., 1.5] {
        let (mut remote, mut mixer) = mixer(vec![Clip {
            samples: samples.clone(),
            channels: 1,
            rate: f64::from(RATE),
        }]);
        let mut render = |frames: usize, at: f64| {
            let mut out = vec![0.; frames * 2];
            mixer.render(&mut out, RATE, at, at);
            out.into_iter().step_by(2).collect::<Vec<f32>>()
        };
        assert!(remote.send(&record(LOOP, [f64::NEG_INFINITY, 1., rate, 0., 0.])));
        let mut heard = render(480, 0.);
        // The gain halves over 96 frames, and the clip ends on the way.
        assert!(remote.send(&record(SET, [0., 0.5, f64::NAN, f64::NAN, 2.])));
        heard.extend(render(480, 10.));
        for (i, heard) in heard.into_iter().enumerate() {
            let at = i as f64 * rate;
            let sample = |at: f64| f64::from(samples[at as usize % 101]);
            let clip = sample(at) + (sample(at.floor() + 1.) - sample(at)) * at.fract();
            let gain = 1. - i.saturating_sub(480).min(96) as f64 / 192.;
            let due = clip * gain * centre;
            assert!(
                (f64::from(heard) - due).abs() < 1e-5,
                "sample {i} at {rate}: {heard}, not {due}"
            );
        }
        assert!(remote.busy());
        assert!(remote.send(&record(END, [25., 0., 0., 0., 0.])));
        let last = render(480, 20.);
        assert!(last[..240].iter().any(|&x| x > 0.1) && last[240..].iter().all(|&x| x == 0.));
        assert!(!remote.busy());
    }
}

#[test]
fn a_voice_is_busy_from_its_send_to_its_end() {
    let (mut remote, mut mixer) = mixer(vec![wav::read(&pulse()).unwrap()]);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                mixer.render(&mut [0.; 8], RATE, 0., 0.);
            }
        });
        let record = |kind: u64, id: u64, at: f64| {
            let words = [kind, id, at.to_bits(), 1f64.to_bits(), 1f64.to_bits(), 0, 0];
            words.map(u64::to_ne_bytes).concat()
        };
        let mut lost = 0;
        for id in 0..20_000 {
            assert!(remote.send(&record(PLAY, id, 1e6)));
            lost += (0..20).filter(|_| !remote.busy()).count();
            assert!(remote.send(&record(END, id, 0.)));
            while remote.busy() {
                std::hint::spin_loop();
            }
        }
        done.store(true, Ordering::Relaxed);
        assert_eq!(lost, 0);
    });
}

#[test]
fn nothing_pressed_in_the_background_sounds_after_the_return() {
    let mut app = App::open();
    app.press("hits", true);
    app.press("hit", false);
    // The host stops its output in the background.
    app.mixer.clear();
    app.play_until(500.);
    assert!(app.right.iter().all(|&x| x == 0.));
    app.press("hit", true);
    app.play_until(510.);
    assert!(app.right.iter().any(|&x| x > 0.18));
}

#[test]
fn a_change_does_not_reach_the_voices_that_a_lost_output_ended() {
    let mut app = App::open();
    app.press("hits", true);
    app.mixer.clear();
    app.ended = true;
    app.press("slide", true);
    assert!(!app.remote.busy());
    app.press("hit", true);
    assert!(app.remote.busy());
}

#[test]
fn a_clip_of_each_format_keeps_its_samples() {
    let cases = include_str!("../../../contract/lower/tests/fixtures/sounds.json");
    let cases: Vec<serde_json::Value> = serde_json::from_str(cases).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let hex = case["hex"].as_str().unwrap();
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect();
        let clip = wav::read(&bytes);
        let Some(samples) = case["samples"].as_array() else {
            continue;
        };
        let clip = clip.unwrap_or_else(|| panic!("{} is unread", case["name"]));
        let samples: Vec<_> = samples.iter().map(|x| x.as_f64().unwrap() as f32).collect();
        // Both channels of a stereo case have the same samples.
        let heard = clip.samples.chunks_exact(clip.channels);
        assert!(heard
            .clone()
            .all(|frame| frame[0] == frame[frame.len() - 1]));
        assert!(heard.map(|frame| frame[0]).eq(samples), "{}", case["name"]);
        assert_eq!(clip.frames() as u64, case["frames"].as_u64().unwrap());
        assert_eq!(clip.rate, case["rate"].as_f64().unwrap());
    }
}

#[test]
fn the_clock_follows_the_device_and_no_stamp_that_means_nothing() {
    // 48 frames are a millisecond.
    let time =
        |speaker: &mut Speaker, first, now, stamp| speaker.time_of(first, RATE, now, 480, stamp);
    let mut speaker = Speaker::default();
    // Without a stamp, a frame waits for the buffer ahead of it.
    assert_eq!(time(&mut speaker, 0, 100., None), 110.);
    // The first stamp says that this device takes 30 ms.
    assert_eq!(time(&mut speaker, 960, 120., Some((480, 140.))), 150.);
    // Later ones waver by less than the ear or the grid of a sequence minds.
    assert_eq!(time(&mut speaker, 1920, 140., Some((960, 151.))), 170.);
    // A stream that has just opened can stamp a frame with an old or a zero time.
    for stamp in [(0, 0.), (0, -90_000.), (1 << 40, 100.)] {
        let mut opened = Speaker::default();
        assert_eq!(time(&mut opened, 0, 9000., Some(stamp)), 9010.);
        assert_eq!(time(&mut speaker, 2880, 160., Some(stamp)), 190.);
    }
}

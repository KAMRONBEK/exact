//! From a press in a window to what a loudspeaker plays, and when it plays it.
use super::*;
use crate::desktop::{
    close_tests::window_worker,
    origin::tests::{channels, compiled, open_window, target, wait_for, Pages},
    Action, LaunchUrl,
};
use exact_sounds::wav;
use gstreamer_app::{AppSink, AppSinkCallbacks};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{channel, Sender},
        Mutex,
    },
};

const PADS: &str = r#"sound "assets/low.wav"
sound "assets/high.wav"
component Pads:
  state presses = 0
  action both:
    presses = presses + 1
    playSound("assets/low.wav", at=performanceNow() + 300)
    playSound("assets/high.wav", at=performanceNow() + 400)
  action hit:
    presses = presses + 1
    playSound("assets/low.wav")
  action hum:
    presses = presses + 1
    playSound("assets/low.wav", group="hum", loop=true)
  action rise:
    presses = presses + 1
    playSound("assets/high.wav", group="hum", loop=true)
  action half:
    presses = presses + 1
    setSounds(group="hum", gain=0.5, ramp=0)
  action hush:
    presses = presses + 1
    stopSounds(group="hum")
  view:
    column:
      button "Both" press=both
      button "Hit" press=hit
      button "Hum" press=hum
      button "Rise" press=rise
      button "Half" press=half
      button "Hush" press=hush
      text `Pressed ${presses}`
"#;

/// Makes [`PADS`] an app that keeps records, whose window takes its turns another way.
const RECORDS: &str = r#"      list virtualized=true height=96 estimated-item-height=48:
        for note in notes:
          text note.title height=48
type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
"#;

/// The level of each file on each side, since the middle has the power of one side.
const LOW: f32 = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
const HIGH: f32 = 0.5 * std::f32::consts::FRAC_1_SQRT_2;

/// A file that holds one level for 200 ms.
fn level(level: f64) -> Vec<u8> {
    let frames = RATE / 5;
    let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    for word in [RATE, RATE * 2, 0x0010_0002] {
        file.extend(word.to_le_bytes());
    }
    file.extend(b"data");
    file.extend((frames * 2).to_le_bytes());
    let sample = (level * 32768.) as i16;
    file.extend((0..frames).flat_map(|_| sample.to_le_bytes()));
    file
}

fn files(root: &Path) {
    std::fs::create_dir(root.join("assets")).unwrap();
    std::fs::write(root.join("assets/low.wav"), level(0.25)).unwrap();
    std::fs::write(root.join("assets/high.wav"), level(0.5)).unwrap();
}

/// The left samples that the stand-in for the loudspeaker played, and when each buffer began.
#[derive(Default)]
pub(in crate::desktop) struct Heard(Vec<(Instant, ClockTime, Vec<f32>)>);

impl Heard {
    /// The level that played last.
    pub fn level(&self) -> f32 {
        self.0.last().map_or(0., |(.., left)| left[left.len() - 1])
    }

    fn samples(&self) -> Vec<f32> {
        self.0.iter().flat_map(|(.., left)| left.clone()).collect()
    }

    /// When sample `at` played. A thread can be late to note a buffer and never early, so the
    /// earliest note is the best.
    fn time(&self, at: usize) -> Instant {
        let first = self.0[0].1;
        let notes = self
            .0
            .iter()
            .map(|(seen, pts, _)| *seen - Duration::from(*pts - first));
        notes.min().unwrap() + Duration::from_secs_f64(at as f64 / f64::from(RATE))
    }

    /// Where the level of the left side changes, and what it becomes.
    fn steps(&self) -> Vec<(usize, f32)> {
        let samples = self.samples();
        let edges = (1..samples.len()).filter(|&at| (samples[at] - samples[at - 1]).abs() > 0.01);
        edges.map(|at| (at, samples[at])).collect()
    }
}

/// A loudspeaker that plays by the clock, and what it played. It does not open while `refuses`.
pub(in crate::desktop) fn stand_in(
    folder: &Path,
    refuses: impl Fn() -> bool + Send + Sync + 'static,
) -> (Speaker, Arc<Mutex<Heard>>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let played = heard.clone();
    let open = move || {
        if refuses() {
            return Err(glib::bool_error!("no loudspeaker"));
        }
        let played = played.clone();
        let play = move |sink: &AppSink| {
            let (now, sample) = (Instant::now(), sink.pull_sample().unwrap());
            let buffer = sample.buffer().unwrap();
            let bytes = buffer.map_readable().unwrap();
            let samples = bytes.chunks_exact(8);
            let left = samples.map(|both| f32::from_le_bytes(both[..4].try_into().unwrap()));
            let row = (now, buffer.pts().unwrap(), left.collect());
            played.lock().unwrap().0.push(row);
            Ok(gst::FlowSuccess::Ok)
        };
        let sink = AppSink::builder()
            .sync(true)
            .callbacks(AppSinkCallbacks::builder().new_sample(play).build());
        Ok(sink.build().upcast())
    };
    let speaker = Speaker {
        folder: folder.into(),
        open: Arc::new(open),
    };
    (speaker, heard)
}

/// Waits for what the loudspeaker plays.
#[track_caller]
pub(in crate::desktop) fn until(heard: &Mutex<Heard>, done: impl Fn(&Heard) -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !done(&heard.lock().unwrap()) {
        let steps = || heard.lock().unwrap().steps();
        assert!(Instant::now() < limit, "{:?}", steps());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A window on [`PADS`] whose loudspeaker is [`stand_in`].
fn pads(
    records: bool,
    refuses: impl Fn() -> bool + Send + Sync + 'static,
    check: impl FnOnce(&dyn Fn(&str) -> [Instant; 2], &dyn Fn(&dyn Fn(&Heard) -> bool)),
) {
    let root = tempfile::tempdir().unwrap();
    files(root.path());
    let (mut channels, pages) = channels(
        LaunchUrl::default(),
        #[cfg(feature = "commands")]
        false,
    );
    let (speaker, heard) = stand_in(root.path(), refuses);
    channels.speaker = speaker;
    let check = |input: &Sender<Action>, pages: &mut Pages| {
        let frame = wait_for(input, pages, |f| target(f, "Pressed 0").is_some());
        input.send(Action::Presented(frame.receipt.id)).unwrap();
        let state = std::cell::RefCell::new((pages, 0));
        let press = |name: &str| {
            let (pages, presses) = &mut *state.borrow_mut();
            *presses += 1;
            let sent = Instant::now();
            input
                .send(Action::Press(target(&frame, name).unwrap()))
                .unwrap();
            let next = format!("Pressed {presses}");
            let shown = wait_for(input, pages, |f| target(f, &next).is_some());
            let ran = Instant::now();
            input.send(Action::Presented(shown.receipt.id)).unwrap();
            [sent, ran]
        };
        check(&press, &|done| until(&heard, done));
    };
    if records {
        let (app, envelope) = compiled(root.path(), &format!("{PADS}{RECORDS}"));
        let (input, mut pages, window) = open_window(
            root.path(),
            app,
            envelope,
            (channels, pages),
            #[cfg(any(feature = "script", feature = "providers", feature = "app-code"))]
            None,
        );
        check(&input, &mut pages);
        input.send(Action::End).unwrap();
        return window.join().unwrap().unwrap();
    }
    let app = root.path().join("app.contract");
    std::fs::write(&app, PADS).unwrap();
    let plan = contract::compile_path(&app).unwrap();
    window_worker(plan, (channels, pages), check);
}

#[test]
fn seeded_two_sounds_start_at_their_times_and_overlap() {
    pads(
        false,
        || false,
        |press, until| {
            let [sent, ran] = press("Both");
            until(&|heard| heard.steps().len() == 4);
            until(&|heard| {
                let steps = heard.steps();
                let levels = [LOW, LOW + HIGH, HIGH, 0.];
                for ((_, level), due) in steps.iter().zip(levels) {
                    assert!((level - due).abs() < 0.001, "{steps:?}");
                }
                let frames = steps.windows(2).map(|pair| pair[1].0 - pair[0].0);
                let frames: Vec<_> = frames.collect();
                assert!(frames.iter().all(|n| n.abs_diff(4800) <= 1), "{frames:?}");
                // The action ran between the press and its frame.
                let (due, period) = (Duration::from_millis(300), Duration::from_millis(10));
                let played = heard.time(steps[0].0);
                assert!(
                    played + period >= sent + due,
                    "early by {:?}",
                    sent + due - played
                );
                assert!(
                    played <= ran + due + period,
                    "late by {:?}",
                    played - ran - due
                );
                true
            });
        },
    );
}

#[test]
fn seeded_a_press_opens_an_output_again_after_one_that_failed() {
    // The first start on a computer reads every plugin, which takes longer than the pause below.
    gst::init().unwrap();
    let first = AtomicBool::new(true);
    pads(
        false,
        move || first.swap(false, Ordering::Relaxed),
        |press, until| {
            press("Hit");
            std::thread::sleep(Duration::from_millis(100));
            press("Hit");
            until(&|heard| heard.steps().len() == 2);
            until(&|heard| {
                let steps = heard.steps();
                // The sound is whole, though the output opened after its time.
                assert!((steps[1].0 - steps[0].0).abs_diff(9600) <= 1, "{steps:?}");
                true
            });
        },
    );
}

#[test]
fn seeded_a_window_that_keeps_records_plays_its_sounds() {
    pads(
        true,
        || false,
        |press, until| {
            press("Both");
            until(&|heard| heard.steps().len() == 4);
        },
    );
}

#[test]
fn seeded_presses_change_the_voices_of_an_open_output() {
    let opened = Arc::new(AtomicU32::new(0));
    let opens = opened.clone();
    let refuses = move || opens.fetch_add(1, Ordering::Relaxed) > 0;
    pads(false, refuses, |press, until| {
        let mut due = Vec::new();
        for (name, level) in [
            ("Hum", LOW),
            ("Rise", HIGH),
            ("Half", HIGH / 2.),
            ("Hush", 0.),
        ] {
            press(name);
            due.push(level);
            until(&|heard| heard.steps().len() == due.len());
            until(&|heard| {
                for ((_, level), due) in heard.steps().iter().zip(&due) {
                    assert!((level - due).abs() < 0.001, "{:?}", heard.steps());
                }
                true
            });
        }
    });
    assert_eq!(opened.load(Ordering::Relaxed), 1);
}

/// An output can fail long after it was asked for. A loop from that time must not play where no
/// press can stop it.
#[test]
fn seeded_a_failed_output_takes_the_presses_that_waited_for_it() {
    let (fail, failing) = channel::<()>();
    let failing = Mutex::new(Some(failing));
    let refuses = move || {
        let first = failing.lock().unwrap().take();
        first.is_some_and(|failing| failing.recv().is_err())
    };
    pads(false, refuses, |press, until| {
        press("Hum");
        press("Hum");
        drop(fail);
        // A press that comes before the failure is lost too.
        let playing = std::cell::Cell::new(false);
        while !playing.get() {
            press("Hum");
            until(&|heard| {
                playing.set(heard.level() > 0.);
                true
            });
        }
        press("Hush");
        until(&|heard| heard.level() == 0.);
    });
}

/// A period that is due when the player comes to it leaves no time to wait for a press.
#[test]
fn seeded_a_period_that_is_due_has_what_was_asked_before_it() {
    let (speaker, heard) = stand_in(Path::new(""), || false);
    let mut output = Output::open(&speaker).unwrap();
    let play = |output: &mut Output, records: Vec<Vec<u8>>, done: &dyn Fn(&Heard) -> bool| {
        std::thread::scope(|scope| {
            let (send, asked) = channel();
            for record in records {
                send.send((0, record)).unwrap();
            }
            let mut feed = Feed::new(vec![wav::read(&level(0.25)).unwrap()], asked);
            scope.spawn(move || output.play(&mut feed, Instant::now()));
            // The player ends with its sender, also when the wait fails.
            let _send = send;
            until(&heard, done);
        });
    };
    // The loudspeaker runs once it has a period.
    play(&mut output, Vec::new(), &|heard| !heard.0.is_empty());
    std::thread::sleep(Duration::from_millis(30));
    let from = output.time();
    let start = [exact_sounds::mixer::LOOP, 1];
    let values = [0., 1., 1., 0., 0.].map(f64::to_bits);
    let record = start.into_iter().chain(values).flat_map(u64::to_ne_bytes);
    let first = |heard: &Heard| {
        let mut later = heard.0.iter().filter(|(_, pts, _)| *pts >= from);
        later.next().map(|(.., left)| left[0])
    };
    play(&mut output, vec![record.collect()], &|heard| {
        first(heard).is_some()
    });
    let level = first(&heard.lock().unwrap()).unwrap();
    assert!((level - LOW).abs() < 0.001, "{level}");
}

/// Headphones, for example, take longer than the loudspeaker they replace. The player keeps the
/// time it knows until the output can say the new one.
#[test]
fn seeded_an_output_that_changes_its_latency_plays_on_and_is_asked_again() {
    let (speaker, _heard) = stand_in(Path::new(""), || false);
    let mut output = Output::open(&speaker).unwrap();
    let silence = || gst::Buffer::from_slice(vec![0u8; PERIOD * 8]);
    let limit = Instant::now() + Duration::from_secs(20);
    while output.latency.is_none() {
        assert!(Instant::now() < limit, "the output did not start");
        let mut buffer = silence();
        buffer.make_mut().set_pts(output.time());
        output.source.push_buffer(buffer).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        output.follow().unwrap();
    }
    let before = output.latency.unwrap();
    let more = ClockTime::from_mseconds(30);
    let sink = output.pipe.iterate_sinks().next().unwrap().unwrap();
    output.pipe.set_state(gst::State::Paused).unwrap();
    sink.set_property("render-delay", more.nseconds());
    let changed = gst::message::Latency::builder().src(&sink).build();
    output.pipe.bus().unwrap().post(changed).unwrap();
    output.follow().unwrap();
    assert_eq!(output.latency, Some(before));
    output.pipe.set_state(gst::State::Playing).unwrap();
    while output.latency == Some(before) {
        assert!(Instant::now() < limit, "the latency was not asked again");
        std::thread::sleep(Duration::from_millis(5));
        output.follow().unwrap();
    }
    assert_eq!(output.latency, Some(before + more));
}

#[cfg(feature = "signed-updates")]
#[test]
fn seeded_an_update_brings_no_sounds() {
    use crate::desktop::updates::tests::{app, bytes_from_source};
    let root = tempfile::tempdir().unwrap();
    files(root.path());
    let entry = root.path().join("app.contract");
    std::fs::write(&entry, PADS).unwrap();
    let manifest = r#"{"app":{"id":"test.app","name":"Pads"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let described = crate::desktop::api::describe(root.path(), &plan, false).unwrap();
    let update = crate::desktop::api::encode_update(&described, &plan).unwrap();
    let installed = bytes_from_source(
        "test.app",
        "First",
        false,
        "component App:\n  view:\n    text \"First\"\n",
    );
    let (_files, install) = app(crate::desktop::api::Provider::Plain, installed);
    let why = install.validate(&update).unwrap_err();
    assert_eq!(why, crate::desktop::api::sounds::UPDATES);
}

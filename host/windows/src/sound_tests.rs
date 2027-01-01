//! From a press in a window to the samples that its output gets, on a clock that the test moves.
use super::*;
use crate::{Calls, Display, Input, SoundFiles, Sources};
use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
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
  action half:
    presses = presses + 1
    setSounds(group="hum", gain=0.5, ramp=0)
  action hush:
    presses = presses + 1
    stopSounds(group="hum")
  view:
    column:
      button "Both" press=both height=40 width=100
      button "Hit" press=hit height=40 width=100
      button "Hum" press=hum height=40 width=100
      button "Half" press=half height=40 width=100
      button "Hush" press=hush height=40 width=100
"#;
const BUTTONS: [&str; 5] = ["Both", "Hit", "Hum", "Half", "Hush"];

/// The level of each file on each side, since the middle has the power of one side.
const LOW: f32 = 0.25 * std::f32::consts::FRAC_1_SQRT_2;
const HIGH: f32 = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
/// The frames that an output asks for at once, and how many milliseconds later the first is heard.
/// The hits fall inside a period, where a wrong report of the time moves them.
const PERIOD: usize = 480;
const LATENCY: f64 = 45.;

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

/// The compiler reads each declared file.
fn compiled() -> exact_plan::Plan {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    for (name, bytes) in &*files(&["assets/low.wav", "assets/high.wav"]) {
        std::fs::write(root.path().join(name), bytes).unwrap();
    }
    let app = root.path().join("app.contract");
    std::fs::write(&app, PADS).unwrap();
    contract::compile_path(&app).unwrap()
}

struct Pads(SoundFiles);

impl Calls for Pads {
    fn call(&mut self, name: &str, _: &[exact_plan::Value], _: crate::Answer) {
        unreachable!("the page calls no function such as {name}")
    }
}
impl Sources for Pads {
    const NAMES: &'static [&'static str] = &[];
    fn sounds(&self) -> Option<&SoundFiles> {
        Some(&self.0)
    }
}

fn files(names: &[&str]) -> SoundFiles {
    let file = |name: &&str| {
        let loud = if name.contains("low") { 0.25 } else { 0.5 };
        (name.to_string(), level(loud))
    };
    Arc::new(names.iter().map(file).collect())
}

/// An output that asks when the test says so. It is lost once the test drops its end.
struct Double {
    rooms: Receiver<Room>,
    wrote: Sender<Vec<f32>>,
}

impl Output for Double {
    fn room(&mut self) -> Result<Room, String> {
        self.rooms.recv().map_err(|_| "unplugged".into())
    }
    fn write(&mut self, samples: &[f32]) -> Result<(), String> {
        self.wrote.send(samples.to_vec()).map_err(|_| "gone".into())
    }
}

/// The test's end of a [`Double`].
struct Plugged {
    rooms: Sender<Room>,
    wrote: Receiver<Vec<f32>>,
}

/// What each look for an output finds.
type Waiting = Arc<Mutex<VecDeque<Option<Double>>>>;

/// A window on [`PADS`], and the outputs that its player finds.
struct Desk {
    display: Display<Pads>,
    now: Rc<Cell<f64>>,
    waiting: Waiting,
    opened: Arc<AtomicUsize>,
}

const LIMIT: Duration = Duration::from_secs(20);

impl Desk {
    fn new() -> Self {
        let plan = compiled();
        let sounds = files(&["assets/low.wav", "assets/high.wav"]);
        let pads = Pads(sounds.clone());
        let mut display = Display::with_calls(plan.clone(), pads, (400, 400), 96, || ()).unwrap();
        let now = Rc::new(Cell::new(0.));
        let clock = now.clone();
        display
            .host
            .lend_clock(Box::new(move || clock.get()))
            .unwrap();
        let (waiting, opened) = (Waiting::default(), Arc::new(AtomicUsize::new(0)));
        let (found, count) = (waiting.clone(), opened.clone());
        let open = move || {
            let next = found.lock().unwrap().pop_front().flatten();
            count.fetch_add(1, Ordering::SeqCst);
            match next {
                Some(output) => Ok(Box::new(output) as Box<dyn Output>),
                None => Err("no loudspeaker".into()),
            }
        };
        connect(&mut display, sounds, Box::new(open));
        let mut desk = Self {
            display,
            now,
            waiting,
            opened,
        };
        desk.input(Input::Tick);
        desk
    }

    fn plug(&self) -> Plugged {
        let ((rooms, asks), (wrote, heard)) = (channel(), channel());
        let double = Double { rooms: asks, wrote };
        self.waiting.lock().unwrap().push_back(Some(double));
        Plugged {
            rooms,
            wrote: heard,
        }
    }

    fn input(&mut self, input: Input) {
        let message = self.display.targets().capture(input);
        let running = self.display.deliver(message, |frame, _| Ok(frame)).unwrap();
        assert!(running);
    }

    fn press(&mut self, name: &str) {
        let row = BUTTONS.iter().position(|button| *button == name).unwrap();
        let at = (50, row as i32 * 40 + 20);
        self.input(Input::Down(at.0, at.1));
        self.input(Input::Up(at.0, at.1));
    }

    /// Waits until the player has given up on `count` outputs.
    #[track_caller]
    fn lost(&self, count: u32) {
        let since = Instant::now();
        while self.display.host.lost_sound_outputs() < count {
            assert!(since.elapsed() < LIMIT, "no output was lost");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Plays `periods`. `waver` is how wrong each report of the output's time is.
    #[track_caller]
    fn play(&self, output: &Plugged, periods: usize, waver: f64) -> Vec<f32> {
        let mut left = Vec::new();
        for period in 0..periods {
            let now = self.now.get();
            let wrong = [waver, -waver, 0.][period % 3];
            let room = Room {
                frames: PERIOD,
                now,
                heard: Some(now + LATENCY + wrong),
            };
            output.rooms.send(room).unwrap();
            let samples = output.wrote.recv_timeout(LIMIT).unwrap();
            assert_eq!(samples.len(), PERIOD * CHANNELS);
            left.extend(samples.chunks_exact(CHANNELS).map(|both| both[0]));
            self.now.set(now + PERIOD as f64 * 1e3 / f64::from(RATE));
        }
        left
    }
}

/// Where the level changes, and what it becomes.
fn steps(samples: &[f32]) -> Vec<(usize, f32)> {
    let before = std::iter::once(&0.).chain(samples);
    let edges = samples.iter().zip(before).enumerate();
    let edges = edges.filter(|(_, (level, before))| (*level - *before).abs() > 0.01);
    edges.map(|(at, (level, _))| (at, *level)).collect()
}

#[track_caller]
fn assert_levels(steps: &[(usize, f32)], levels: &[f32]) {
    let same = steps.len() == levels.len()
        && (steps.iter().zip(levels)).all(|((_, level), due)| (level - due).abs() < 0.001);
    assert!(same, "{steps:?} instead of {levels:?}");
}

#[test]
fn seeded_two_sounds_start_at_their_times_and_overlap() {
    let mut desk = Desk::new();
    let output = desk.plug();
    desk.now.set(1_000.);
    desk.press("Both");
    let steps = steps(&desk.play(&output, 70, 0.));
    assert_levels(&steps, &[LOW, LOW + HIGH, HIGH, 0.]);
    // The first frame is heard LATENCY after the press.
    let first = (300. - LATENCY) * 48.;
    let due = [0., 4_800., 9_600., 14_400.].map(|later| (first + later) as usize);
    for ((at, _), due) in steps.iter().zip(due) {
        assert!(at.abs_diff(due) <= 1, "{steps:?}");
    }
}

/// An output tells its time within a fraction of a millisecond, which is many samples.
#[test]
fn seeded_an_output_with_a_wavering_clock_keeps_the_distance_of_two_hits() {
    let mut desk = Desk::new();
    let output = desk.plug();
    desk.press("Both");
    let steps = steps(&desk.play(&output, 70, 0.25));
    assert_levels(&steps, &[LOW, LOW + HIGH, HIGH, 0.]);
    assert!((steps[1].0 - steps[0].0).abs_diff(4_800) <= 1, "{steps:?}");
}

#[test]
fn seeded_presses_change_and_stop_a_loop() {
    let mut desk = Desk::new();
    let output = desk.plug();
    desk.press("Hum");
    // Longer than the file.
    assert_levels(&steps(&desk.play(&output, 30, 0.)), &[LOW]);
    desk.press("Half");
    let half = desk.play(&output, 1, 0.);
    assert!((half[PERIOD - 1] - LOW / 2.).abs() < 0.001);
    desk.press("Hush");
    desk.play(&output, 5, 0.);
    assert_levels(&steps(&desk.play(&output, 5, 0.)), &[]);
    assert_eq!(desk.opened.load(Ordering::SeqCst), 1);
}

#[test]
fn seeded_hits_wait_for_an_output_that_has_yet_to_run() {
    let mut desk = Desk::new();
    let output = desk.plug();
    desk.press("Hit");
    for _ in 0..40 {
        let (now, heard) = (desk.now.get(), None);
        let frames = PERIOD;
        output.rooms.send(Room { frames, now, heard }).unwrap();
        let silence = output.wrote.recv_timeout(LIMIT).unwrap();
        assert!(silence.iter().all(|sample| *sample == 0.));
        desk.now.set(now + 10.);
    }
    let steps = steps(&desk.play(&output, 21, 0.));
    assert_levels(&steps, &[LOW, 0.]);
    assert_eq!(steps[1].0 - steps[0].0, 9_600);
}

#[test]
fn seeded_a_sound_goes_on_at_the_output_that_replaces_a_lost_one() {
    let mut desk = Desk::new();
    let first = desk.plug();
    // Windows names the next default a moment later.
    desk.waiting.lock().unwrap().push_back(None);
    let second = desk.plug();
    desk.press("Hit");
    assert_levels(&steps(&desk.play(&first, 5, 0.)), &[LOW]);
    drop(first);
    let rest = steps(&desk.play(&second, 20, 0.));
    assert_levels(&rest, &[LOW, 0.]);
    assert_eq!(rest[1].0, 9_600 - 5 * PERIOD);
    // A press reaches the new output too.
    desk.press("Hit");
    assert_levels(&steps(&desk.play(&second, 5, 0.)), &[LOW]);
}

#[test]
fn seeded_the_only_output_goes_and_a_later_press_finds_another() {
    let mut desk = Desk::new();
    let first = desk.plug();
    desk.press("Hum");
    desk.play(&first, 5, 0.);
    drop(first);
    desk.lost(1);
    let second = desk.plug();
    // The loop ended with its output, so only the new hit sounds.
    desk.press("Hit");
    let steps = steps(&desk.play(&second, 30, 0.));
    assert_levels(&steps, &[LOW, 0.]);
}

#[test]
fn seeded_without_an_output_a_sound_is_lost_and_each_press_looks_again() {
    let mut desk = Desk::new();
    desk.press("Hum");
    desk.lost(1);
    desk.press("Half");
    let output = desk.plug();
    desk.press("Hit");
    let steps = steps(&desk.play(&output, 30, 0.));
    assert_levels(&steps, &[LOW, 0.]);
    assert_eq!(desk.opened.load(Ordering::SeqCst), 2);
}

#[test]
fn seeded_an_output_closes_some_time_after_the_last_sound() {
    let mut desk = Desk::new();
    let (first, second) = (desk.plug(), desk.plug());
    desk.press("Hit");
    desk.play(&first, 21, 0.);
    desk.play(&first, 400, 0.);
    for _ in 0..200 {
        let now = desk.now.get();
        let heard = Some(now + LATENCY);
        let frames = PERIOD;
        if first.rooms.send(Room { frames, now, heard }).is_err() {
            break;
        }
        let _ = first.wrote.recv_timeout(LIMIT);
        desk.now.set(now + 10.);
    }
    assert!(first.wrote.recv_timeout(LIMIT).is_err(), "it stays open");
    desk.press("Hit");
    assert_levels(&steps(&desk.play(&second, 5, 0.)), &[LOW]);
}

#[test]
fn seeded_a_window_that_closes_ends_its_sounds() {
    let mut desk = Desk::new();
    let output = desk.plug();
    desk.press("Hum");
    desk.play(&output, 5, 0.);
    let now = desk.now.get();
    drop(desk);
    let heard = Some(now + LATENCY);
    let frames = PERIOD;
    let _ = output.rooms.send(Room { frames, now, heard });
    // The player lets go of the output, and writes nothing more to it.
    let more = output.wrote.recv_timeout(LIMIT);
    assert!(matches!(more, Err(RecvTimeoutError::Disconnected)));
}

#[test]
fn seeded_a_window_opens_only_with_the_file_of_each_sound() {
    let plan = compiled();
    let open = |names: &[&str]| {
        let pads = Pads(files(names));
        Display::with_calls(plan.clone(), pads, (400, 400), 96, || ()).err()
    };
    assert_eq!(open(&["assets/low.wav", "assets/high.wav"]), None);
    let why = open(&["assets/low.wav"]).unwrap();
    assert!(why.contains("assets/high.wav"), "{why}");
    let why = Display::with_calls(plan.clone(), (), (400, 400), 96, || ()).err();
    assert!(why.unwrap().contains("assets/low.wav"));
}

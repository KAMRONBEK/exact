//! Several players on one page, with a double in place of each decoder.
#[path = "../../src/audio.rs"]
#[allow(dead_code)]
mod audio;
#[path = "../../src/opening.rs"]
mod opening;
#[path = "../../src/players.rs"]
#[allow(dead_code)]
mod players;

#[path = "cuts.rs"]
mod cuts;

use super::*;
use audio::State;
use opening::{gather, Opening};
use players::{Playback, Players};
use std::{
    cell::RefCell,
    future::{pending, poll_fn, ready, Future},
    sync::{mpsc, Arc, Mutex, Weak},
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

struct Feed;

impl Calls for Feed {
    fn call(&mut self, _: &str, _: &[Value], _: Answer) {
        unreachable!()
    }
}

impl Sources for Feed {
    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;
    const COMMAND_BUTTONS: bool = true;
    const VIDEO: bool = true;
    const MEDIA_TIME: bool = true;
    fn media(&self) -> Option<MediaFiles> {
        Some(MediaFiles::Online(Default::default(), Arc::new(|_| true)))
    }
}

/// Makes a double for each player that the page asks for.
fn start(doubles: &RefCell<Vec<Double>>) -> Playback {
    let (signal, rung) = mpsc::sync_channel(1);
    let (state, signal) = (Arc::<Mutex<State>>::default(), Arc::new(signal));
    state.lock().unwrap().timed = true;
    doubles.borrow_mut().push(Double {
        state: state.clone(),
        signal: Arc::downgrade(&signal),
        rung,
    });
    Playback { state, signal }
}

struct Double {
    state: Arc<Mutex<State>>,
    signal: Weak<mpsc::SyncSender<()>>,
    rung: mpsc::Receiver<()>,
}

impl Double {
    fn source(&self) -> Option<String> {
        self.state.lock().unwrap().track.clone().map(|t| t.source)
    }

    fn complete(&self, load: u64, event: AudioEvent) -> bool {
        self.state.lock().unwrap().complete(load, event)
    }

    /// The window holds the only strong sender, so the worker ends with it.
    fn gone(&self) -> bool {
        self.signal.strong_count() == 0 && self.source().is_none()
    }

    /// Hand over a frame, as the decoder does while the clip plays.
    fn show(&self, color: u32) {
        let mut state = self.state.lock().unwrap();
        let load = state.load;
        state.validated(load);
        state.running(load, true);
        state.frames += 1;
        state.frame(
            load,
            display::Picture {
                width: 1,
                height: 1,
                pixels: vec![color],
            },
        );
    }

    fn load(&self) -> u64 {
        self.state.lock().unwrap().load
    }
}

#[test]
fn each_video_has_a_player_and_a_new_source_cancels_only_its_own_open() {
    let source = r#"component App:
  state url = "https://example.com/a.m3u8"
  state both = true
  state told = ""
  action swap:
    url = "https://example.com/b.mp4"
  action alone:
    both = false
  action failed(reason: string):
    told = `${told}first failed.`
  action ended:
    told = `${told}second ended.`
  view:
    column align-items="start":
      video url autoplay=true error=failed width=80 height=40
      if both:
        video "https://example.com/c.mp4" autoplay=true ended=ended width=80 height=40
      button "Swap" press=swap testId="swap"
      button "Alone" press=alone testId="alone"
      text told testId="told"
"#;
    let plan = contract::compile(source).unwrap();
    let mut app = Display::with_calls(plan, Feed, (320, 240), 96, || {}).unwrap();
    let commands = app.targets().watch_buttons();
    app.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
    let players = Players::connect(&mut app, &Feed.media().unwrap());
    let doubles = RefCell::new(Vec::<Double>::new());
    let gate = audio::Admission::default();
    let version = std::sync::atomic::AtomicU64::new(1);
    let accepts = || {
        let id = commands
            .current()
            .iter()
            .find(|b| b.name == "Swap")
            .unwrap()
            .id;
        let command = commands.invoke(id).unwrap();
        let (tx, _rx) = mpsc::sync_channel(1);
        gate.submit(1, &version, || tx.try_send(command).is_ok())
    };
    let turn = |app: &mut Display<Feed>| {
        let changed = players
            .update(app, false, Some(&gate), || start(&doubles), || true)
            .unwrap();
        app.dispatch(Input::Tick, |frame, _| Ok(frame)).unwrap();
        changed
    };
    turn(&mut app);
    let sources = || -> Vec<_> { doubles.borrow().iter().map(Double::source).collect() };
    let site = |name: &str| Some(format!("https://example.com/{name}"));
    assert_eq!(sources(), [site("a.m3u8"), site("c.mp4")]);

    let mut opens = [None, None];
    let asked = [Arc::new(()), Arc::new(())];
    let poll = |open: &mut Option<Opening<()>>, i: usize| {
        let all = doubles.borrow();
        let double = &all[i];
        double.rung.try_recv().unwrap();
        Opening::retire(open, false);
        let held = asked[i].clone();
        let load = double.load();
        let owner = || double.state.lock().unwrap().reader(load);
        Opening::poll(open, owner, &double.signal, || async move {
            let _held = held;
            pending().await
        })
    };
    for (i, open) in opens.iter_mut().enumerate() {
        assert!(poll(open, i).is_none());
    }
    let first = doubles.borrow()[0].load();
    click(&mut app, "swap");
    turn(&mut app);
    assert_eq!(sources(), [site("b.mp4"), site("c.mp4")]);
    for open in &mut opens {
        Opening::retire(open, false);
    }
    assert!(opens[0].is_none() && opens[1].is_some());
    assert_eq!(asked.each_ref().map(Arc::strong_count), [1, 2]);

    {
        let all = doubles.borrow();
        let load = all[0].load();
        let mut state = all[0].state.lock().unwrap();
        assert!(state.sample(load, audio::Sample::Duration(audio::SECOND)));
    }
    assert!(accepts());
    assert!(turn(&mut app));
    assert!(
        !accepts(),
        "the second player is idle but the first changed"
    );
    turn(&mut app);
    assert!(accepts());
    {
        let all = doubles.borrow();
        assert!(!all[0].complete(first, AudioEvent::Ended));
        for (double, event) in all.iter().zip([AudioEvent::Error, AudioEvent::Ended]) {
            assert!(double.complete(double.load(), event));
        }
    }
    assert!(turn(&mut app));
    let told = "first failed.second ended.";
    assert_eq!(app.host.text("told").as_deref(), Some(told));

    click(&mut app, "alone");
    turn(&mut app);
    assert_eq!(sources(), [site("b.mp4"), None]);
    assert_eq!(doubles.borrow().len(), 2);
}

#[test]
fn a_playing_stream_hears_of_each_new_box() {
    let (signal, rung) = mpsc::sync_channel(1);
    let player = Playback {
        state: Arc::default(),
        signal: Arc::new(signal),
    };
    let track = exact_windows::AudioTrack {
        node: 1,
        generation: 1,
        source: "https://example.com/a.m3u8".into(),
        paused: false,
    };
    let show = |room, fit| {
        let video = players::Video {
            room,
            fit,
            target: audio::Target::Painter,
            ..Default::default()
        };
        player.update(Some(&track), None, None, Some(video), false, None, || true);
        rung.try_recv().is_ok()
    };
    assert!(show((640, 360), 2));
    assert!(!show((640, 360), 2));
    assert!(show((1920, 1080), 2));
    assert!(show((1920, 1080), 3));
    let bounds = player.state.lock().unwrap().bounds();
    assert_eq!((bounds.size, bounds.fit), ((1920, 1080), 3));
}

#[test]
fn an_answer_wakes_the_player_that_opened_it() {
    let (signal, rung) = mpsc::sync_channel(1);
    let signal = Arc::new(signal);
    let owner = Arc::new(());
    let answer = Arc::new(Mutex::new((None, None::<Waker>)));
    let reply = answer.clone();
    let mut open = None;
    let mut poll = || {
        let reply = reply.clone();
        let wait = poll_fn(move |cx| {
            let mut reply = reply.lock().unwrap();
            reply.1 = Some(cx.waker().clone());
            reply.0.take().map_or(Poll::Pending, Poll::Ready)
        });
        let owner = || Arc::downgrade(&owner);
        Opening::poll(&mut open, owner, &Arc::downgrade(&signal), || wait)
    };
    assert_eq!(poll(), None);
    assert!(rung.try_recv().is_err());
    let waker = {
        let mut answer = answer.lock().unwrap();
        answer.0 = Some(7);
        answer.1.take().unwrap()
    };
    waker.wake();
    rung.try_recv().unwrap();
    assert_eq!(poll(), Some(7));
    assert!(open.is_none());
}

#[test]
fn a_playlist_that_comes_in_pieces_is_read_to_its_end() {
    let read = |cap| {
        let mut left: &[u8] = b"#EXTM3U\n";
        let mut whole = Box::pin(gather(cap, |most| {
            let (part, rest) = left.split_at(left.len().min(most).min(3));
            left = rest;
            ready(Ok::<_, ()>(part.to_vec()))
        }));
        match whole.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(bytes) => bytes.unwrap(),
            Poll::Pending => unreachable!(),
        }
    };
    assert_eq!(read(100), b"#EXTM3U\n");
    assert_eq!(read(4), b"#EXT");
}

const FILMS: &str = r#"component Clip(name: string):
  view:
    video `https://example.com/${name}.mp4` autoplay=true width=80 height=40
"#;

/// A page whose players are doubles, and a turn of the window's loop.
struct Films {
    app: Display<Feed>,
    players: Players,
    doubles: RefCell<Vec<Double>>,
}

impl Films {
    fn open(page: &str) -> Self {
        let plan = contract::compile(&format!("{page}\n{FILMS}")).unwrap();
        let mut app = Display::with_calls(plan, Feed, (320, 240), 96, || {}).unwrap();
        app.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let players = Players::connect(&mut app, &Feed.media().unwrap());
        let mut films = Self {
            app,
            players,
            doubles: RefCell::default(),
        };
        films.turn();
        films
    }

    fn turn(&mut self) {
        let start = || start(&self.doubles);
        self.players
            .update(&mut self.app, false, None, start, || true)
            .unwrap();
        self.app
            .dispatch(Input::Tick, |frame, _| Ok(frame))
            .unwrap();
    }

    fn click(&mut self, name: &str) {
        click(&mut self.app, name);
        self.turn();
    }

    /// The clips that have a player, in the order in which they got it.
    fn playing(&self) -> Vec<String> {
        let all = self.doubles.borrow();
        let live = all.iter().filter(|double| !double.gone());
        live.map(|double| {
            let source = double.source().unwrap();
            let name = source.strip_prefix("https://example.com/").unwrap();
            name.strip_suffix(".mp4").unwrap().to_owned()
        })
        .collect()
    }

    fn keys(&self) -> Vec<String> {
        let tracks = self.app.host.companion().audio.values();
        tracks.map(display::paint::video_key).collect()
    }

    fn pixel(&self, y: i32) -> u32 {
        let frame = &self.app.host.presented().unwrap().frame;
        frame.pixel(20, y).unwrap() & 0xffffff
    }

    /// Whether the window holds a frame of the video. Asking drops the frame.
    fn holds(&mut self, key: &str) -> bool {
        assert!(!self.app.host.stale());
        self.app.host.forget_picture(key);
        self.app.host.stale()
    }
}

#[test]
fn a_video_in_a_branch_goes_with_its_player_and_starts_again() {
    let mut films = Films::open(
        r#"component App:
  state open = false
  action turn:
    open = !open
  view:
    column align-items="start":
      if open:
        Clip(name="a")
      button "Turn" press=turn testId="turn"
"#,
    );
    assert!(films.doubles.borrow().is_empty());
    films.click("turn");
    assert_eq!(films.playing(), ["a"]);
    films.doubles.borrow()[0].show(0x0000ffff);
    films.turn();
    assert_eq!(films.pixel(20), 0xff);
    let first = films.keys().remove(0);

    films.click("turn");
    assert_eq!(films.playing(), [""; 0]);
    assert!(!films.holds(&first));

    films.click("turn");
    assert_eq!(films.playing(), ["a"]);
    // A new player opens the clip from its start, and no late event of the first reaches it.
    assert_eq!(films.doubles.borrow().len(), 2);
    assert_ne!(films.keys(), [first]);
    assert_ne!(films.pixel(20), 0xff);
}

#[test]
fn the_other_branch_shows_no_frame_of_the_first() {
    let mut films = Films::open(
        r#"component App:
  state first = true
  action turn:
    first = !first
  view:
    column align-items="start":
      if first:
        Clip(name="a")
      else:
        Clip(name="b")
      button "Turn" press=turn testId="turn"
"#,
    );
    assert_eq!(films.playing(), ["a"]);
    films.doubles.borrow()[0].show(0x0000ffff);
    films.turn();
    assert_eq!(films.pixel(20), 0xff);
    films.click("turn");
    assert_eq!(films.playing(), ["b"]);
    assert_ne!(films.pixel(20), 0xff);
}

#[test]
fn two_uses_of_a_component_play_at_once_and_one_can_leave() {
    let mut films = Films::open(
        r#"component App:
  state both = true
  action alone:
    both = false
  view:
    column align-items="start":
      Clip(name="a")
      if both:
        Clip(name="a")
      button "Alone" press=alone testId="alone"
"#,
    );
    assert_eq!(films.playing(), ["a", "a"]);
    for (double, color) in films.doubles.borrow().iter().zip([0x0000ffff, 0x00ff00ff]) {
        double.show(color);
    }
    films.turn();
    assert_eq!([films.pixel(20), films.pixel(60)], [0xff, 0xff00]);
    let keys = films.keys();
    films.click("alone");
    assert_eq!(films.playing(), ["a"]);
    assert!(!films.doubles.borrow()[0].gone());
    assert_eq!(films.pixel(20), 0xff);
    assert!(!films.holds(&keys[1]));
    assert!(films.holds(&keys[0]));
}

#[test]
fn a_pager_plays_the_page_in_view() {
    let mut films = Films::open(
        r#"component App:
  view:
    scroll height=100 width=100 scroll-snap-type="y mandatory" testId="pager":
      column:
        for name in ["a", "b", "c"] key=name:
          box height=100 scroll-snap-align="start":
            Clip(name=name)
"#,
    );
    assert_eq!(films.playing(), ["a"]);
    let deadline = Instant::now() + Duration::from_secs(20);
    for (delta, name) in [(100., "b"), (-100., "a")] {
        films
            .app
            .dispatch(Input::Wheel(50, 50, delta), |frame, _| Ok(frame))
            .unwrap();
        // Both pages are in view while the scroller moves.
        while films.playing() != [name] {
            assert!(Instant::now() < deadline, "{:?}", films.playing());
            std::thread::sleep(Duration::from_millis(5));
            films.turn();
        }
    }
    // The first page starts again, and the third never had a player.
    assert_eq!(films.doubles.borrow().len(), 3);
}

#[test]
fn changing_only_the_cuts_retires_the_old_load() {
    let mut films = Films::open(
        r#"component App:
  state cuts = "1:2,3:3.5"
  action trim:
    cuts = "1:1.5"
  view:
    column:
      video "assets/numbers.mp4" -exact-video-cuts=cuts autoplay=true width=128 height=32
      button "Trim" press=trim testId="trim"
"#,
    );
    let load = films.doubles.borrow()[0].load();
    films.turn();
    assert_eq!(films.doubles.borrow()[0].load(), load);
    films.click("trim");
    let players = films.doubles.borrow();
    assert_eq!(players.len(), 1);
    assert_ne!(players[0].load(), load);
    assert!(!players[0].complete(load, AudioEvent::Error));
}

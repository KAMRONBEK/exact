//! The thread that plays the sounds of a window, and what it keeps between two outputs.
use crate::{
    mixer::{self, starts, Dropped, Mixer, Remote},
    wav::{self, Clip},
    Turn,
};
use exact_plan::Plan;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    mpsc::{channel, Receiver, RecvTimeoutError, Sender},
    Arc,
};
use std::time::{Duration, Instant};

/// The records of a turn, and how many outputs were lost before it.
type Asked = (u32, Vec<u8>);
type Read = dyn Fn(&str) -> Option<Vec<u8>> + Send;
type Play = dyn FnMut(&mut Feed) -> Result<(), String> + Send;

/// The player of one window. Its thread starts with the first sound and ends with the player.
pub struct Player {
    start: Option<(Box<Read>, Box<Play>)>,
    records: Option<Sender<Asked>>,
}

impl Player {
    /// `read` gives the bytes of a declared file. The thread calls `play` with a hit that waits.
    /// It opens an output and plays until the voices are over, and an error says why no output
    /// can play them.
    pub fn new(
        read: impl Fn(&str) -> Option<Vec<u8>> + Send + 'static,
        play: impl FnMut(&mut Feed) -> Result<(), String> + Send + 'static,
    ) -> Self {
        Self {
            start: Some((Box::new(read), Box::new(play))),
            records: None,
        }
    }

    /// Does what a turn asked for that knew of `known` lost outputs. The thread counts them in
    /// `lost`.
    pub fn play(&mut self, turn: Turn, known: u32, plan: &Plan, lost: &Arc<AtomicU32>) {
        for why in turn.dropped {
            dropped(why);
        }
        if turn.records.is_empty() {
            return;
        }
        if let Some((read, mut play)) = self.start.take() {
            let (send, records) = channel();
            let (files, lost) = (crate::files(plan), lost.clone());
            let run = move || {
                let clips = files.iter().map(|name| {
                    let clip = read(name).and_then(|bytes| wav::read(&bytes));
                    clip.unwrap_or_else(|| {
                        eprintln!("exact: cannot read the sound {name}");
                        Clip::default()
                    })
                });
                let mut feed = Feed::new(clips.collect(), records);
                drop(read);
                feed.run(&mut *play, &lost);
            };
            let thread = std::thread::Builder::new().name("exact-sound".into());
            thread.spawn(run).expect("a thread for sounds");
            self.records = Some(send);
        }
        if let Some(records) = &self.records {
            let _ = records.send((known, turn.records));
        }
    }
}

fn dropped(why: &str) {
    eprintln!("exact: a sound was dropped: {why}");
}

/// The voices of a window, for the output that plays them.
pub struct Feed {
    mixer: Mixer,
    remote: Remote,
    records: Receiver<Asked>,
}

impl Feed {
    pub fn new(clips: Vec<Clip>, records: Receiver<Asked>) -> Self {
        let (remote, mixer) = mixer::mixer(clips);
        Self {
            mixer,
            remote,
            records,
        }
    }

    /// Plays until the window drops its end of `records`.
    fn run(&mut self, play: &mut Play, lost: &AtomicU32) {
        while let Ok((known, first)) = self.records.recv() {
            // Without an output no voice is left to change or to end. The session has ended the
            // voices of a turn that came before it knew of a lost output, so nothing could stop
            // them.
            if known != lost.load(Ordering::Relaxed) || !starts(&first) {
                continue;
            }
            self.send(&first);
            if let Err(why) = play(self) {
                eprintln!("exact: no sound: {why}");
                lost.fetch_add(1, Ordering::Release);
                self.mixer.clear();
            }
        }
    }

    fn send(&mut self, records: &[u8]) {
        if !self.remote.send(records) {
            dropped("too many at once");
        }
    }

    /// Takes what the window asks for during `time`, and with no time what waits already. False
    /// once the window is closed.
    pub fn hear(&mut self, time: Duration) -> bool {
        let until = Instant::now() + time;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.records.recv_timeout(left) {
                Ok((_, more)) => self.send(&more),
                Err(RecvTimeoutError::Timeout) => return true,
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
    }

    /// Whether a voice sounds or waits.
    pub fn busy(&self) -> bool {
        self.remote.busy()
    }

    /// Fills `out` as [`Mixer::render`] does, and reports the hits that did not sound.
    pub fn render(&mut self, out: &mut [f32], sample_rate: u32, heard: f64, now: f64) {
        self.mixer.render(out, sample_rate, heard, now);
        let Dropped { late, empty, full } = self.remote.take_dropped();
        for (count, why) in [
            (late, "it was too late"),
            (empty, "its file has no sound that can be read"),
            (full, "too many at once"),
        ] {
            for _ in 0..count {
                dropped(why);
            }
        }
    }
}

//! Plays the declared sounds of an app (LLP 1096 D13). A thread of the window mixes them whenever
//! its output has room. The output is behind [`Output`], so a double can stand in for it on any
//! host.
use exact_sounds::{Feed, Player};
use std::time::{Duration, Instant};

pub(crate) const RATE: u32 = 48_000;
pub(crate) const CHANNELS: usize = 2;
/// The output stays open this long after the last voice, in milliseconds.
const IDLE: f64 = 5_000.;
/// How long an output may take to start, or to ask for more, in milliseconds.
const STILL: f64 = 5_000.;
/// How long to look for another output after one that played is gone.
const AGAIN: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_millis(50);
/// How far the output's report of its time may be from the time that its samples give. Beyond
/// it, in milliseconds, the output has skipped.
const SKIP: f64 = 20.;
/// The part of a smaller difference that each round takes over. A report wavers by more than a
/// sample, and the distance between two hits must not.
const FOLLOW: f64 = 0.01;

/// What an output takes now. Times are milliseconds of the session.
pub(crate) struct Room {
    pub frames: usize,
    pub now: f64,
    /// When the next frame reaches the loudspeaker. None before the loudspeaker runs.
    pub heard: Option<f64>,
}

/// A loudspeaker. An error means that it is gone, or that another one is now the default.
pub(crate) trait Output {
    /// Waits a moment for room, which may not come.
    fn room(&mut self) -> Result<Room, String>;
    /// Takes interleaved stereo for the whole room.
    fn write(&mut self, samples: &[f32]) -> Result<(), String>;
}

pub(crate) type Open = dyn Fn() -> Result<Box<dyn Output>, String> + Send;

/// Plays what `display` asks for from now on. Its clock must be lent already.
pub(crate) fn connect<C: crate::Sources>(
    display: &mut crate::Display<C>,
    files: crate::SoundFiles,
    open: Box<Open>,
) {
    let read = move |name: &str| files.get(name).cloned();
    let mut player = Player::new(read, move |feed| play(feed, &*open));
    display
        .host
        .on_sounds(move |turn, known, plan, lost| player.play(turn, known, plan, lost));
}

/// Plays until the last voice is over for a while, on another output when one goes.
fn play(feed: &mut Feed, open: &Open) -> Result<(), String> {
    let mut output = open()?;
    loop {
        let mut ran = false;
        let Err(why) = stream(feed, &mut *output, &mut ran) else {
            return Ok(());
        };
        // One that never ran would fail again at once.
        if !ran {
            return Err(why);
        }
        drop(output);
        match reopen(feed, open)? {
            Some(next) => output = next,
            None => return Ok(()),
        }
    }
}

/// The default output, which can take a moment to follow one that was unplugged. None if the
/// window closed.
fn reopen(feed: &mut Feed, open: &Open) -> Result<Option<Box<dyn Output>>, String> {
    let since = Instant::now();
    loop {
        match open() {
            Ok(output) => return Ok(Some(output)),
            Err(why) if since.elapsed() > AGAIN => return Err(why),
            Err(_) if !feed.hear(RETRY) => return Ok(None),
            Err(_) => (),
        }
    }
}

fn stream(feed: &mut Feed, output: &mut dyn Output, ran: &mut bool) -> Result<(), String> {
    let mut samples = Vec::new();
    let mut next = None;
    let (mut used, mut moved) = (None, None);
    loop {
        let Room { frames, now, heard } = output.room()?;
        if !feed.hear(Duration::ZERO) {
            return Ok(());
        }
        let moved = moved.get_or_insert(now);
        if heard.is_some() && frames > 0 {
            *moved = now;
        } else if now - *moved > STILL {
            return Err("the output does not play".into());
        }
        if frames > 0 {
            samples.clear();
            samples.resize(frames * CHANNELS, 0.);
            // The hits wait for the loudspeaker, so that none is spent on silence.
            if let Some(told) = heard {
                *ran = true;
                let at = match next {
                    Some(next) if f64::abs(told - next) < SKIP => next + (told - next) * FOLLOW,
                    _ => told,
                };
                feed.render(&mut samples, RATE, at, now);
                next = Some(at + frames as f64 * 1e3 / f64::from(RATE));
            }
            output.write(&samples)?;
        }
        let used = used.get_or_insert(now);
        if feed.busy() {
            *used = now;
        } else if now - *used > IDLE {
            return Ok(());
        }
    }
}

#[cfg(test)]
#[path = "sound_tests.rs"]
mod tests;

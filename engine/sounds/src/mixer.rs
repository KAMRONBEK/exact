//! Mixes voices into interleaved stereo at any sample rate. Times are milliseconds of
//! one clock that the host chooses.
use crate::ring::{ring, Receiver, Sender};
use crate::wav::Clip;
use std::f64::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// One operation as [`crate::Turn`] writes it: a kind with the clip's index above bit 8,
/// the voice, a time, the gain, rate and pan, and a ramp. All but the first two are `f64` bits.
pub type Record = [u64; WORDS];
pub const WORDS: usize = 7;
pub const PLAY: u64 = 1;
pub const SET: u64 = 2;
pub const END: u64 = 3;
/// [`PLAY`], and the clip's first sample follows its last until the voice ends.
pub const LOOP: u64 = 4;

/// The engine bounds a session to 32 sounding and 256 waiting voices. The rest is for voices
/// that the engine counts as over and that the speaker has yet to reach.
const VOICES: usize = 320;
/// A hit whose time passes while the stream opens starts at once, up to this much late
/// (LLP 1096 D9).
const LATE_MS: f64 = 250.;

/// A value that moves linearly for `left` frames.
#[derive(Clone, Copy)]
struct Glide {
    now: f64,
    to: f64,
    step: f64,
    left: u32,
}

impl Glide {
    fn at(value: f64) -> Self {
        Self {
            now: value,
            to: value,
            step: 0.,
            left: 0,
        }
    }

    fn head_for(&mut self, to: f64, frames: f64) {
        if !to.is_nan() {
            self.to = to;
            self.left = frames as u32;
            self.step = (to - self.now) / frames;
            if self.left == 0 {
                self.now = to;
            }
        }
    }

    fn advance(&mut self) {
        if self.left > 0 {
            self.left -= 1;
            self.now = if self.left == 0 {
                self.to
            } else {
                self.now + self.step
            };
        }
    }
}

struct Voice {
    id: u64,
    clip: usize,
    start: f64,
    end: f64,
    started: bool,
    looped: bool,
    /// The next frame of the clip.
    position: f64,
    gain: Glide,
    rate: Glide,
    pan: Glide,
}

/// The counts that the owner of the stream reads.
#[derive(Default)]
struct Counts {
    voices: AtomicU32,
    late: AtomicU32,
    empty: AtomicU32,
    full: AtomicU32,
}

/// How many hits and loops did not sound, by the reason.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    pub late: u32,
    /// Those of a clip without a frame, as one that could not be read.
    pub empty: u32,
    /// Those that came while the mixer held all the voices it can.
    pub full: u32,
}

pub struct Mixer {
    clips: Vec<Clip>,
    voices: Vec<Voice>,
    operations: Receiver,
    counts: Arc<Counts>,
}

/// Sends operations to a mixer that another thread runs.
pub struct Remote {
    operations: Sender,
    counts: Arc<Counts>,
}

/// Whether whole records, as [`Remote::send`] takes them, start a voice.
pub fn starts(bytes: &[u8]) -> bool {
    let mut records = bytes.chunks_exact(WORDS * 8);
    records.any(|record| {
        let kind = u64::from_ne_bytes(record[..8].try_into().unwrap());
        matches!(kind & 0xFF, PLAY | LOOP)
    })
}

pub fn mixer(clips: Vec<Clip>) -> (Remote, Mixer) {
    let (send, receive) = ring();
    let counts = Arc::new(Counts::default());
    let remote = Remote {
        operations: send,
        counts: counts.clone(),
    };
    let mixer = Mixer {
        clips,
        voices: Vec::with_capacity(VOICES),
        operations: receive,
        counts,
    };
    (remote, mixer)
}

impl Remote {
    /// Sends whole records of native-endian words. False if some did not fit.
    pub fn send(&mut self, bytes: &[u8]) -> bool {
        bytes.chunks_exact(WORDS * 8).all(|record| {
            let word = |i: usize| record[i * 8..][..8].try_into().unwrap();
            self.operations
                .send(std::array::from_fn(|i| u64::from_ne_bytes(word(i))))
        })
    }

    /// Whether a voice sounds or waits.
    pub fn busy(&self) -> bool {
        !self.operations.is_empty() || self.counts.voices.load(Ordering::Acquire) > 0
    }

    /// What was dropped since the last call.
    pub fn take_dropped(&self) -> Dropped {
        let take = |count: &AtomicU32| count.swap(0, Ordering::Relaxed);
        Dropped {
            late: take(&self.counts.late),
            empty: take(&self.counts.empty),
            full: take(&self.counts.full),
        }
    }
}

impl Mixer {
    /// Ends every voice. Not for the audio thread.
    pub fn clear(&mut self) {
        while self.operations.receive().is_some() {}
        self.voices.clear();
        self.counts.voices.store(0, Ordering::Release);
    }

    /// Fills `out`. Its first frame reaches the speaker at `heard`, and the clock shows `now`.
    pub fn render(&mut self, out: &mut [f32], sample_rate: u32, heard: f64, now: f64) {
        out.fill(0.);
        let per_ms = f64::from(sample_rate) / 1000.;
        while !self.operations.is_empty() {
            // Before the record leaves the ring, or `busy` could find neither it nor its voice.
            self.counts.voices.store(1, Ordering::Release);
            let record = self.operations.receive().unwrap();
            self.apply(record, per_ms);
        }
        let Self {
            clips,
            voices,
            counts,
            ..
        } = self;
        let frame = |time: f64| ((time - heard) * per_ms).round().clamp(0., 1e9) as usize;
        voices.retain_mut(|voice| {
            // Infinite for a hit without a time, which is never late.
            let waits = !voice.started && !voice.looped;
            if waits && voice.start.is_finite() && voice.start + LATE_MS < now {
                counts.late.fetch_add(1, Ordering::Relaxed);
                return false;
            }
            let first = if voice.started { 0 } else { frame(voice.start) };
            let last = frame(voice.end).min(out.len() / 2);
            // A voice that ends by its start never sounds.
            if frame(voice.end) <= first {
                return false;
            }
            if first >= last {
                return true;
            }
            voice.started = true;
            let clip = &clips[voice.clip];
            voice.mix(clip, &mut out[first * 2..last * 2], f64::from(sample_rate));
            voice.position < clip.frames() as f64 && last * 2 == out.len()
        });
        counts.voices.store(voices.len() as u32, Ordering::Release);
    }

    fn apply(&mut self, record: Record, per_ms: f64) {
        let [kind, id, ..] = record;
        let [at, gain, rate, pan, ramp] = std::array::from_fn(|i| f64::from_bits(record[i + 2]));
        if matches!(kind & 0xFF, PLAY | LOOP) {
            let clip = (kind >> 8) as usize;
            if self.clips.get(clip).map_or(0, Clip::frames) == 0 {
                self.counts.empty.fetch_add(1, Ordering::Relaxed);
                return;
            }
            // The push stays within the capacity, so it does not allocate.
            if self.voices.len() == VOICES {
                self.counts.full.fetch_add(1, Ordering::Relaxed);
                return;
            }
            self.voices.push(Voice {
                id,
                clip,
                start: at,
                end: f64::INFINITY,
                started: false,
                looped: kind & 0xFF == LOOP,
                position: 0.,
                gain: Glide::at(gain),
                rate: Glide::at(rate),
                pan: Glide::at(pan),
            });
            return;
        }
        let Some(voice) = self.voices.iter_mut().find(|voice| voice.id == id) else {
            return;
        };
        if kind == END {
            voice.end = voice.end.min(at);
            return;
        }
        let frames = (ramp * per_ms).round();
        voice.gain.head_for(gain, frames);
        voice.rate.head_for(rate, frames);
        voice.pan.head_for(pan, frames);
    }
}

impl Voice {
    fn mix(&mut self, clip: &Clip, out: &mut [f32], sample_rate: f64) {
        let stereo = clip.channels == 2;
        let frames = clip.frames();
        let sample = |frame: usize, channel: usize| {
            clip.samples
                .get(frame * clip.channels + channel)
                .map_or(0., |&x| f64::from(x))
        };
        let mut sides = place(self.pan.now, stereo);
        for out in out.chunks_exact_mut(2) {
            let (at, part) = (self.position as usize, self.position.fract());
            if at >= frames {
                return;
            }
            let next = if self.looped {
                (at + 1) % frames
            } else {
                at + 1
            };
            let read = |channel| {
                let from = sample(at, channel);
                from + (sample(next, channel) - from) * part
            };
            let left = read(0);
            let right = if stereo { read(1) } else { 0. };
            let [ll, lr, rl, rr] = sides;
            out[0] += ((left * ll + right * rl) * self.gain.now) as f32;
            out[1] += ((left * lr + right * rr) * self.gain.now) as f32;
            self.position += self.rate.now * clip.rate / sample_rate;
            if self.looped {
                self.position %= frames as f64;
            }
            self.gain.advance();
            self.rate.advance();
            if self.pan.left > 0 {
                self.pan.advance();
                sides = place(self.pan.now, stereo);
            }
        }
    }
}

/// How much of the clip's left and right channel each side gets: left to left, left to right,
/// right to left and right to right. The equal-power law of Web Audio's
/// [`StereoPannerNode`](https://webaudio.github.io/web-audio-api/#stereopanner-algorithm).
fn place(pan: f64, stereo: bool) -> [f64; 4] {
    let along = match (stereo, pan <= 0.) {
        (false, _) => (pan + 1.) / 2.,
        (true, true) => pan + 1.,
        (true, false) => pan,
    };
    let (right, left) = (along * FRAC_PI_2).sin_cos();
    match (stereo, pan <= 0.) {
        (false, _) => [left, right, 0., 0.],
        (true, true) => [1., 0., left, right],
        (true, false) => [left, right, 0., 1.],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_only_a_hit_or_a_loop_starts_a_voice() {
        let records = |kinds: &[u64]| {
            let words = kinds.iter().flat_map(|kind| [*kind, 1, 0, 0, 0, 0, 0]);
            words.flat_map(u64::to_ne_bytes).collect::<Vec<_>>()
        };
        assert!(!starts(&records(&[])));
        assert!(!starts(&records(&[SET, END])));
        // The bits above the kind name the clip.
        assert!(starts(&records(&[END, PLAY | 3 << 8])));
        assert!(starts(&records(&[LOOP])));
    }

    #[test]
    fn seeded_each_dropped_hit_is_counted_under_its_reason() {
        let clip = Clip {
            samples: vec![1.; 480],
            channels: 1,
            rate: 48_000.,
        };
        let (mut remote, mut mixer) = mixer(vec![clip, Clip::default()]);
        let mut render = |clip: u64, start: f64, count: usize| {
            let values = [start, 1., 1., 0., 0.].map(f64::to_bits);
            let record = [PLAY | clip << 8, 1].into_iter().chain(values);
            let record: Vec<_> = record.flat_map(u64::to_ne_bytes).collect();
            for _ in 0..count {
                assert!(remote.send(&record));
            }
            mixer.render(&mut [0.; 2], 48_000, 1000., 1000.);
            remote.take_dropped()
        };
        let dropped = |late, empty, full| Dropped { late, empty, full };
        assert_eq!(render(0, 1000. - LATE_MS - 1., 1), dropped(1, 0, 0));
        assert_eq!(render(1, 1000., 2), dropped(0, 2, 0));
        assert_eq!(render(0, 5000., VOICES), dropped(0, 0, 0));
        assert_eq!(render(0, 5000., 3), dropped(0, 0, 3));
    }
}

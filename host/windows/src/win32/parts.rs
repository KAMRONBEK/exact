//! One timeline drives one decoder. It can stop at a part even when the
//! engine is busy. Touching parts extend that timeline without a seek.
use super::{audio::SECOND, *};
use display::VideoPart;
use std::sync::Weak;
use windows::{
    core::Interface,
    Foundation::{IReference, PropertyValue},
    Media::MediaTimelineController,
};

fn ticks(seconds: f64) -> i64 {
    (seconds * SECOND as f64).round() as i64
}

fn time(ticks: i64) -> TimeSpan {
    TimeSpan { Duration: ticks }
}

#[derive(Clone, Copy, PartialEq)]
struct Span {
    start: i64,
    end: i64,
}

impl Span {
    fn of(part: VideoPart, length: i64) -> Self {
        let start = part.start.map_or(0, ticks);
        let end = part.end.map_or(length, ticks).min(length);
        if start < 0 || start >= end {
            return Self {
                start: 0,
                end: length,
            };
        }
        Self { start, end }
    }

    fn last(self) -> i64 {
        (self.end - SECOND / 1000).max(self.start)
    }
}

pub(super) struct Parts {
    clock: MediaTimelineController,
    signal: Weak<mpsc::SyncSender<()>>,
    limit: i64,
    length: i64,
    span: Span,
    next: Option<Span>,
    current: Option<i64>,
    paused: bool,
    resting: bool,
    at_eof: bool,
}

impl Parts {
    fn timeline(signal: Weak<mpsc::SyncSender<()>>, at: i64) -> Result<MediaTimelineController> {
        let clock = MediaTimelineController::new()?;
        clock.Ended(&TypedEventHandler::new(move |_, _| {
            if let Some(tx) = signal.upgrade() {
                let _ = tx.try_send(());
            }
            Ok(())
        }))?;
        clock.SetPosition(time(at))?;
        Ok(clock)
    }

    pub(super) fn attach(
        player: &MediaPlayer,
        part: VideoPart,
        signal: Weak<mpsc::SyncSender<()>>,
    ) -> Result<Self> {
        let span = Span::of(part, i64::MAX);
        let clock = Self::timeline(signal.clone(), span.start)?;
        player.SetTimelineController(&clock)?;
        Ok(Self {
            clock,
            signal,
            span,
            length: 0,
            limit: 0,
            current: None,
            next: None,
            paused: true,
            resting: false,
            at_eof: false,
        })
    }

    pub(super) fn start(&self) -> i64 {
        self.span.start
    }

    pub(super) fn holding_last_frame(&self) -> bool {
        self.at_eof
    }

    pub(super) fn rate(&self, speed: f64) -> bool {
        let matches = || self.clock.ClockRate().ok() == Some(speed);
        matches() || self.clock.SetClockRate(speed).is_ok() && matches()
    }

    fn joined(&self) -> Option<Span> {
        self.next.filter(|n| n.start == self.span.end)
    }

    /// Setting the part again cancels a queued change. A seek into the next
    /// part takes it immediately, even in the turn that selected it.
    fn select(
        &mut self,
        first: bool,
        paused: bool,
        part: VideoPart,
        seek: Option<i64>,
    ) -> Option<i64> {
        let asked = Span::of(part, self.length);
        let mut jump = None;
        if first || asked != self.next.unwrap_or(self.span) {
            self.next = (asked != self.span).then_some(asked);
            if first || self.next.is_some() && (paused || self.resting) {
                self.span = asked;
                self.next = None;
                jump = Some(asked.start);
            }
        }
        if let Some(at) = seek {
            if let Some(next) = self.next.filter(|n| (n.start..n.end).contains(&at)) {
                self.span = next;
                self.next = None;
            }
            return Some(at.clamp(self.span.start, self.span.last()));
        }
        if self.resting && !paused && (self.paused || part.repeat) {
            return Some(self.span.start);
        }
        jump
    }

    pub(super) fn update(
        &mut self,
        player: &MediaPlayer,
        load: u64,
        shared: &Mutex<State>,
        paused: bool,
        wake: &dyn Fn(),
    ) -> Result<()> {
        let first = self.length == 0;
        let (part, seek, explicit, cut_seek) = {
            let mut state = shared.lock().unwrap();
            if state.load != load {
                return Ok(());
            }
            let Some(part) = state.part else {
                return Ok(());
            };
            let current = part.current.map(ticks);
            let changed = current.filter(|_| current != self.current);
            let (seek, explicit) = state.part_seek(first, changed);
            self.current = current;
            #[cfg(feature = "video-feed")]
            if let Some(clock) = state.timeline() {
                self.length = clock.length();
                (part, None, explicit, seek.map(|source| clock.seek(source)))
            } else {
                (part, seek, explicit, None)
            }
            #[cfg(not(feature = "video-feed"))]
            (part, seek, explicit, None)
        };
        if self.length == 0 {
            self.length = player.PlaybackSession()?.NaturalDuration()?.Duration;
            if self.length <= 0 {
                return Err(Error::empty());
            }
        }
        let mut ends = 0;
        let position = self.clock.Position()?.Duration;
        if let Some(next) = self.joined() {
            if position >= self.span.end {
                self.span = next;
                self.next = None;
                ends += 1;
            }
        }
        let mut jump = self.select(first, paused, part, seek);
        let mut stop = false;
        if let Some((at, rest)) = cut_seek {
            jump = Some(at);
            stop = rest;
        }
        if !first && !self.resting && position >= self.limit && jump.is_none() {
            if let Some(next) = self.next.take() {
                self.span = next;
                ends += 1;
                jump = Some(next.start);
            } else if part.repeat {
                jump = Some(self.span.start);
            } else {
                ends += 1;
                if self.span.end == self.length {
                    // The decoder can clear its surface at EOF. Keep the last
                    // presented frame until a new selection or seek arrives.
                    self.resting = true;
                    self.at_eof = true;
                } else {
                    // A clock tick late can show the next part on a resize.
                    jump = Some(self.span.last());
                    stop = true;
                }
            }
        }
        let joined = self.joined();
        let end = joined.unwrap_or(self.span).end;
        if let Some(at) = jump {
            self.resting = stop;
            self.at_eof = false;
            if !first || position != at || explicit {
                // A clock that reached its duration restarts at zero. Position
                // its replacement before the player can deliver another frame.
                self.clock.Pause()?;
                let clock = Self::timeline(self.signal.clone(), at)?;
                clock.SetClockRate(self.clock.ClockRate()?)?;
                player.SetTimelineController(&clock)?;
                let mut state = shared.lock().unwrap();
                if state.load != load {
                    return Ok(());
                }
                state.part_jump(at, stop, explicit);
                drop(state);
                self.clock = clock;
                self.limit = 0;
            }
        }
        if self.limit != end {
            let value = PropertyValue::CreateTimeSpan(time(end))?;
            self.clock
                .SetDuration(&value.cast::<IReference<TimeSpan>>()?)?;
            self.limit = end;
        }
        let mut resumed = false;
        if !self.resting {
            if paused && !self.paused {
                self.clock.Pause()?;
            } else if !paused && (jump.is_some() || self.paused) {
                resumed = State::start(shared, load, || self.clock.Resume())?.unwrap_or(false);
            }
        }
        self.paused = paused;
        let mut state = shared.lock().unwrap();
        if state.load == load {
            state.joined = joined.is_some();
            state.resting = self.resting;
            let changed = ends > 0;
            #[cfg(feature = "video-feed")]
            let changed = if state.cuts.is_some() {
                state.joined = !self.resting;
                let at = if self.resting {
                    self.length
                } else {
                    jump.unwrap_or(position)
                };
                ends = 0;
                state.cut_tick(at, jump.is_some())
            } else {
                changed
            };
            state.boundaries += ends;
            let stopped = (paused || self.resting) && state.running(load, false);
            if state.ready()
                || !state.minimized && (resumed || stopped || changed || jump.is_some())
            {
                drop(state);
                wake();
            }
        }
        Ok(())
    }
}

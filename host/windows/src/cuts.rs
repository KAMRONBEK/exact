//! The decoder runs one continuous clock. The app sees times in the original file.
use super::{AudioEvent, State, SECOND};
use std::sync::Arc;

struct Cut {
    start: i64,
    end: i64,
    /// Exclusive end on the player's clock, in 100 ns ticks.
    until: i64,
}

pub struct Timeline {
    duration: i64,
    cuts: Vec<Cut>,
}

impl Timeline {
    pub fn new(list: &str, duration: i64) -> Option<Self> {
        let mut until = 0;
        let ticks = |t: f64| (t * SECOND as f64).round() as i64;
        let cuts = exact_linux_api::videos::cuts(list, seconds(duration), |a, b| {
            let (start, end) = (ticks(a), ticks(b).min(duration));
            if start >= end {
                return None;
            }
            until += end - start;
            Some(Cut { start, end, until })
        })?;
        Some(Self { duration, cuts })
    }

    /// Touching cuts use one decoder segment even when one is shorter than a frame.
    pub fn ranges(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        self.cuts
            .chunk_by(|a, b| a.end == b.start)
            .map(|range| (range[0].start, range.last().unwrap().end))
    }

    pub fn length(&self) -> i64 {
        self.cuts.last().unwrap().until
    }

    pub fn source(&self, at: i64) -> i64 {
        let i = self.cuts.partition_point(|cut| cut.until <= at);
        match self.cuts.get(i) {
            Some(cut) => cut.end - (cut.until - at.max(0)),
            None => self.cuts.last().unwrap().end,
        }
    }

    pub fn position(&self, source: i64) -> i64 {
        let i = self.cuts.partition_point(|cut| cut.end <= source);
        match self.cuts.get(i) {
            Some(cut) => cut.until - (cut.end - source.max(cut.start)),
            None => self.length(),
        }
    }

    /// Request a picture inside the final cut even for a seek to or beyond EOF.
    pub fn seek(&self, source: i64) -> (i64, bool) {
        let at = self.position(source);
        let last = self.cuts.last().unwrap();
        if at == last.until {
            (at - (SECOND / 1000).min(last.end - last.start), true)
        } else {
            (at, false)
        }
    }
}

fn seconds(ticks: i64) -> f64 {
    ticks as f64 / SECOND as f64
}

pub struct Preview {
    pub list: Arc<str>,
    clock: Option<Timeline>,
    next: usize,
    told: i64,
}

impl State {
    pub fn select_cuts(&mut self, list: Option<&str>) -> bool {
        if self.cuts.as_ref().map(|p| p.list.as_ref()) != list {
            self.update(None);
            self.cuts = list.map(|list| {
                Box::new(Preview {
                    list: list.into(),
                    clock: None,
                    next: 0,
                    told: 0,
                })
            });
            return true;
        }
        false
    }

    /// Position the decoder before it can deliver a frame. A seek queued while
    /// opening takes precedence over currentTime, as it does in part_seek.
    pub fn install_cuts(&mut self, clock: Timeline) -> display::VideoPart {
        let part = self.part.unwrap_or_default();
        let source = self
            .seeks
            .targets
            .front()
            .copied()
            .unwrap_or_else(|| (part.current.unwrap_or(0.) * SECOND as f64).round() as i64);
        let (at, _) = clock.seek(source);
        self.transitions
            .push_back(AudioEvent::DurationChange(seconds(clock.duration)));
        self.cuts.as_mut().unwrap().clock = Some(clock);
        display::VideoPart {
            start: Some(seconds(at)),
            ..part
        }
    }

    pub fn timeline(&self) -> Option<&Timeline> {
        self.cuts.as_ref()?.clock.as_ref()
    }

    /// A jump discards the boundaries it skipped. A late frame reports all it passed.
    pub fn cut_tick(&mut self, at: i64, jump: bool) -> bool {
        let Some(preview) = &mut self.cuts else {
            return false;
        };
        let Some(clock) = &preview.clock else {
            return false;
        };
        let mut changed = false;
        if jump {
            preview.next = clock.cuts.partition_point(|c| c.until <= at);
        } else {
            while let Some(cut) = clock.cuts.get(preview.next).filter(|c| c.until <= at) {
                self.transitions
                    .push_back(AudioEvent::TimeUpdate(seconds(cut.end)));
                preview.next += 1;
                if preview.next == clock.cuts.len() {
                    self.running(self.load, false);
                    self.transitions.push_back(AudioEvent::Ended);
                    return true;
                }
                self.transitions.push_back(AudioEvent::Ended);
                changed = true;
            }
        }
        let pausing = self.running && self.track.as_ref().is_some_and(|t| t.paused);
        if jump || at < clock.length() && (pausing || at - preview.told >= SECOND / 4) {
            let time = AudioEvent::TimeUpdate(seconds(clock.source(at)));
            if matches!(self.transitions.back(), Some(AudioEvent::TimeUpdate(_))) {
                self.transitions.pop_back();
            }
            self.transitions.push_back(time);
            preview.told = at;
            changed = true;
        }
        changed
    }
}

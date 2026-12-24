//! A wait that is not yet satisfied.
use crate::api::{self, Code, Refused};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

/// Woken by each turn, or each record to a host, and refused when its bound passes.
pub(crate) struct Waiting {
    pub seq: u64,
    /// The host it reads; `None` for the engine.
    pub host: Option<String>,
    /// Next observation if no driver or carrier record arrives first.
    pub next: Instant,
    pub until: api::Until,
    pub by: Instant,
    /// A bound of zero asks for one reading, however long it takes.
    pub once: bool,
    pub tell: mpsc::Sender<api::Reply>,
}

/// Read a live host again for its own waits, whose app can now show what a notice brought.
pub(crate) fn recheck(waiting: &mut [Waiting], host: &str) {
    let now = Instant::now();
    for w in waiting {
        if w.host.as_deref() == Some(host) {
            w.next = now;
        }
    }
}

pub(crate) fn missed(last: &str) -> Refused {
    let message = format!("not within the bound; last seen: {last}");
    Refused::new(Code::Missed, message)
}

/// The answer that a live host's first reading gives; `None` while there is time for another.
/// `next` holds when that reading began, and takes the time of the next one.
pub(crate) fn admission_answer(
    first: Result<String, String>,
    once: bool,
    by: Instant,
    next: &mut Instant,
) -> Option<Result<api::Answer, Refused>> {
    let now = Instant::now();
    let late = now > by;
    match first {
        Ok(seen) if once || !late => Some(Ok(api::Answer::Held(seen))),
        Ok(seen) => Some(Err(missed(&format!("{seen}, read after the bound")))),
        Err(last) if once || late => Some(Err(missed(&last))),
        Err(_) => {
            *next = next_live_reading(*next, now, by);
            None
        }
    }
}

/// When to read a live host again after a reading. Its native wakes send no notice, and a
/// reading that ends after the bound is refused, so the readings come closer together as the
/// last moment for one of the same length nears.
pub(crate) fn next_live_reading(began: Instant, ended: Instant, by: Instant) -> Instant {
    let left = by.saturating_duration_since(ended + (ended - began));
    let soon = ended + (left / 2).max(Duration::from_millis(5));
    soon.min((began + Duration::from_millis(50)).max(ended))
        .min(by)
}

#[cfg(test)]
#[test]
fn a_first_reading_counts_only_within_the_bound() {
    let began = Instant::now();
    let passed = began - Duration::from_millis(1);
    let later = began + Duration::from_secs(60);
    let answer = |first: Result<&str, &str>, once, by| {
        let mut next = began;
        let first = first.map(str::to_owned).map_err(str::to_owned);
        let answer = admission_answer(first, once, by, &mut next);
        (answer.map(|answer| answer.map_err(|r| r.message)), next)
    };
    for (once, by) in [(false, later), (true, passed)] {
        let (met, _) = answer(Ok("on"), once, by);
        assert!(matches!(met, Some(Ok(api::Answer::Held(seen))) if seen == "on"));
    }
    let (late, _) = answer(Ok("on"), false, passed);
    assert!(late
        .unwrap()
        .is_err_and(|why| why.ends_with("read after the bound")));
    let (unmet, _) = answer(Err("off"), true, passed);
    assert!(unmet.unwrap().is_err_and(|why| why.ends_with("off")));
    let (pending, next) = answer(Err("off"), false, later);
    assert!(pending.is_none() && next > began);
}

#[cfg(test)]
#[test]
fn a_notice_rechecks_only_the_waits_on_its_host() {
    let later = Instant::now() + Duration::from_secs(60);
    let (tell, _answer) = mpsc::channel();
    let mut waiting = ["ios", "ios#2"].map(|host| Waiting {
        seq: 1,
        host: Some(host.into()),
        next: later,
        until: api::Until::Settled(1),
        by: later,
        once: false,
        tell: tell.clone(),
    });
    recheck(&mut waiting, "ios");
    assert!(waiting[0].next < later);
    assert_eq!(waiting[1].next, later);
}

#[cfg(test)]
#[test]
fn live_readings_come_closer_together_before_the_bound() {
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    let by = after(140);
    let mut at = start;
    let mut readings = vec![];
    while at < by {
        at = next_live_reading(at, at, by);
        readings.push((at - start).as_millis());
    }
    assert_eq!(readings, [50, 95, 117, 128, 134, 139, 140]);
    // A second reading as long as the first must still end within the bound.
    assert_eq!(next_live_reading(start, after(35), after(80)), after(40));
    assert_eq!(
        next_live_reading(start, after(400), after(2000)),
        after(400)
    );
}

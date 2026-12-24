//! The clock of the watch app's timers (LLP 1172.016 E7).
use crate::{Interim, Session};
use exact_engine_api::{Deadlines, Event, Verdict};
use std::ffi::c_void;

/// Milliseconds on a clock that counts the time asleep.
type Now = extern "C" fn() -> f64;

fn now(engine: &mut Interim) -> f64 {
    let read = engine.read_live_now();
    read.unwrap_or_else(|| engine.now_ms())
}

fn wait(session: &mut Session) -> f64 {
    let Ok(loaded) = session.engine() else {
        return f64::INFINITY;
    };
    let deadline = loaded.engine.deadline();
    deadline.map_or(f64::INFINITY, |due| {
        (due.at_ms - now(&mut loaded.engine)).max(0.)
    })
}

/// Read `clock` for the first open and every later turn. A timer that missed ticks fires once.
fn follow(session: &mut Session, clock: impl Fn() -> f64 + 'static) -> bool {
    let result = session.engine().and_then(|loaded| {
        let zero = crate::validate_live_clock_sample(clock())? - loaded.engine.now_ms();
        match loaded.engine.live_clock(Box::new(move || clock() - zero)) {
            Verdict::Accepted => Ok(()),
            verdict => Err(format!("the clock was refused: {verdict:?}")),
        }
    });
    session.record(result)
}

/// # Safety
/// The session is live and exclusive.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_watch_clock(raw: *mut c_void, clock: Now) -> bool {
    follow(&mut *raw.cast::<Session>(), move || clock())
}

/// Answer `exactTime()` with the current Unix time and its offset from UTC in minutes.
///
/// # Safety
/// The session is live and exclusive.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_watch_time(raw: *mut c_void, unix_ms: f64, offset: f64) -> bool {
    let session = &mut *raw.cast::<Session>();
    let settle = session.settler();
    let result = session.engine().and_then(|loaded| {
        let zero = unix_ms - now(&mut loaded.engine);
        match loaded.engine.set_time(zero, offset) {
            Verdict::Accepted | Verdict::Idle => {
                settle(loaded);
                Ok(())
            }
            verdict => Err(format!("the time was refused: {verdict:?}")),
        }
    });
    session.record(result)
}

/// Run the timers that are due.
///
/// # Safety
/// The session is live and exclusive.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_watch_wake(raw: *mut c_void) -> bool {
    let session = &mut *raw.cast::<Session>();
    wait(session) > 0. || session.post(Event::Clock { by_ms: Some(0.) }) && session.run()
}

/// The milliseconds until the next timer is due. Infinite when none is set.
///
/// # Safety
/// The session is live and exclusive.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_watch_wait(raw: *mut c_void) -> f64 {
    wait(&mut *raw.cast::<Session>())
}

#[cfg(test)]
#[path = "watch_clock_tests.rs"]
mod tests;

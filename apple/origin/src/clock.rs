//! Clock open entries selected from the product's plan.
#[path = "../../src/utc_offset.rs"]
mod local;
use exact_engine_api::{Engine, Verdict};
use exact_engine_origin::Collecting;
use exact_origin_state::time::{extending_launch, Launch, Place, WallTime};
use exact_origin_state::MAX_CLOCK_MS;
use local::utc_offset;
use std::time::{SystemTime, UNIX_EPOCH};

fn wall_time(date: SystemTime, elapsed: f64) -> Result<WallTime, String> {
    let epoch = date.duration_since(UNIX_EPOCH).map_err(|error| {
        format!("the system date is before the Unix epoch: {error}; correct it and reopen")
    })?;
    Ok(WallTime {
        epoch_at_zero: epoch.as_secs_f64() * 1_000. - elapsed,
        utc_offset: utc_offset(epoch.as_secs())?,
    })
}

fn seed_wall(
    launch: &mut Launch,
    sample: impl FnOnce() -> (SystemTime, f64),
) -> Result<(), String> {
    if launch.time.is_none() {
        let (date, elapsed) = sample();
        launch.time = Some(wall_time(date, launch.clock.unwrap_or(0.) + elapsed)?);
    }
    launch.place.get_or_insert_with(|| {
        let place = Place::drawn();
        #[cfg(any(target_os = "macos", all(target_os = "ios", exact_localized)))]
        let place = {
            let (time_zone, locales) = exact_apple_session::collection_place();
            let mut place = Place { time_zone, ..place };
            if let Some(pair) = locales {
                (place.locale, place.format_locale, place.preferred_languages) = pair;
            }
            place
        };
        place
    });
    Ok(())
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn refresh_wall(
    engine: &mut Collecting,
    mut date: impl FnMut() -> SystemTime,
    zone: String,
    locales: Option<(String, String, Vec<String>)>,
) -> Result<(), String> {
    let (date, elapsed) = bracket_wall(&mut || engine.sample_elapsed(), &mut date);
    let time = wall_time(date, elapsed)?;
    time.validate().map_err(|_| "invalid wall time")?;
    let sample = exact_origin_state::time::WallSample { time, zone };
    if engine.refresh_wall_and_locale(&sample, locales) != Verdict::Accepted {
        return Err("could not refresh the collection clock".into());
    }
    Ok(())
}

/// Where a launch opens, with the saved answers of its `keep` resources.
#[derive(Clone, Copy)]
pub(super) struct Location<'a> {
    url: &'a str,
    #[cfg_attr(not(feature = "requests"), allow(dead_code))]
    kept: &'a [u8],
}

impl<'a> From<(&'a str, &'a [u8])> for Location<'a> {
    fn from((url, kept): (&'a str, &'a [u8])) -> Self {
        Self { url, kept }
    }
}

#[cfg(test)]
impl<'a> From<&'a str> for Location<'a> {
    fn from(url: &'a str) -> Self {
        Self { url, kept: &[] }
    }
}

pub(super) fn open_location<'a>(
    engine: &mut Collecting,
    at: impl Into<Location<'a>>,
) -> Result<String, String> {
    let at = at.into();
    let url = at.url;
    #[cfg(feature = "requests")]
    let opened = match at.kept {
        [] => engine.open(url),
        kept => engine.open_kept(url, kept),
    };
    #[cfg(not(feature = "requests"))]
    let opened = engine.open(url);
    opened.map_err(|error| format!("unknown location {url}: {error:?}; open exact3:///"))
}

#[inline(never)]
pub(super) fn open_wall<'a>(
    engine: &mut Collecting,
    at: impl Into<Location<'a>>,
    sample: impl FnOnce() -> (SystemTime, f64),
) -> Result<String, String> {
    let at = at.into();
    if engine.is_open() {
        return open_location(engine, at);
    }
    extending_launch(
        |launch| seed_wall(launch, sample),
        || open_location(engine, at),
    )?
}

/// The device's running clock in milliseconds from now: the elapsed sampler of an origin
/// that schedules no timer.
#[cfg(any(test, not(feature = "timer")))]
pub(super) fn monotonic() -> impl FnMut() -> f64 + 'static {
    let zero = exact_apple_session::running_ms();
    move || exact_apple_session::running_ms() - zero
}

/// Read wall time bracketed by elapsed samples, retrying wide intervals to bound
/// pause bias between the two clocks.
fn bracket_wall(
    elapsed: &mut impl FnMut() -> f64,
    wall: &mut impl FnMut() -> SystemTime,
) -> (SystemTime, f64) {
    const MAX_ATTEMPTS: usize = 8;
    const TIGHT_SPAN_MS: f64 = 1.;
    let mut best: Option<(f64, SystemTime, f64)> = None;
    for _ in 0..MAX_ATTEMPTS {
        let before = elapsed();
        let date = wall();
        let after = elapsed();
        let span = (after - before).max(0.);
        let mid = before + span / 2.;
        if best.is_none_or(|(best_span, _, _)| span < best_span) {
            best = Some((span, date, mid));
        }
        if span <= TIGHT_SPAN_MS {
            break;
        }
    }
    let (_, date, mid) = best.expect("at least one bracket attempt");
    (date, mid)
}

/// What a live open returns: the location opened, and the session clock's reading where the
/// sampler reads zero, or `None` when the session was already open on its clock.
pub(super) type Opened = Result<(String, Option<f64>), String>;

/// A fault a kept test seeds through the same opener and presentation entries; the product
/// compiles none of them.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seed {
    /// The boot starts at the supplied clock, not where the live clock reads as it starts.
    BootAtZero,
    /// The live clock adds the boot's reading to a sampler that already counts it.
    DoubleCounted,
    /// The presentation's zero leaves out the supplied clock's offset.
    IgnoredOffset,
    /// A boot clock past the clock range is handed to the boot unchecked.
    UncheckedRange,
    /// A refused arrival drops the arrivals behind it.
    StopAtRefusal,
    /// `clock_to` posts a relative interval and stops at the first refused timer.
    IntervalClock,
}

// Keep the clock choice in the sampler's type so a monotonic open links no wall clock.
pub(super) fn with_wall<W: FnMut() -> SystemTime>(sample: W) -> impl FnOnce() -> Option<W> {
    move || Some(sample)
}

pub(super) fn no_wall() -> Option<fn() -> SystemTime> {
    None
}

/// The boot clock `offset + elapsed`, refused past the runner's clock range: the boot would
/// otherwise drop it and start at zero while the live clock kept the offset.
fn boot_clock(offset: f64, elapsed: f64) -> Result<f64, String> {
    let start = offset + elapsed;
    if start.is_finite() && (0.0..=MAX_CLOCK_MS).contains(&start) {
        return Ok(start);
    }
    Err(format!(
        "the launch clock reads {start} ms as the boot starts, past the clock range of {MAX_CLOCK_MS} ms; launch with a smaller clock"
    ))
}

/// Boot where the live clock reads as the boot starts, then lend the runner that same clock,
/// so what the boot arms (`after(ms)`) is due `ms` from then however long the open ran
/// before it. A clock the host already supplied reads `offset` where `elapsed` reads zero.
#[inline(never)]
pub(super) fn open_live<'a, W: FnMut() -> SystemTime>(
    engine: &mut Collecting,
    at: impl Into<Location<'a>>,
    mut elapsed: impl FnMut() -> f64 + 'static,
    wall: impl FnOnce() -> Option<W>,
    #[cfg(test)] seed: Option<Seed>,
) -> Opened {
    let at = at.into();
    if engine.is_open() {
        return open_location(engine, at).map(|opened| (opened, None));
    }
    let mut offset = 0.;
    #[cfg(test)]
    let mut boot = 0.;
    let opened = extending_launch(
        |launch| {
            offset = launch.clock.unwrap_or(0.);
            if let Some(mut wall) = wall() {
                seed_wall(launch, || bracket_wall(&mut elapsed, &mut wall))?;
            }
            let reading = elapsed();
            #[cfg(test)]
            if seed == Some(Seed::UncheckedRange) {
                launch.clock = Some(offset + reading);
                return Ok(());
            }
            let start = boot_clock(offset, reading)?;
            launch.clock = Some(start);
            #[cfg(test)]
            {
                boot = start;
                if seed == Some(Seed::BootAtZero) {
                    launch.clock = Some(offset);
                }
            }
            Ok(())
        },
        || open_location(engine, at),
    )??;
    #[cfg(test)]
    let live = match seed {
        Some(Seed::DoubleCounted) => offset + boot,
        _ => offset,
    };
    #[cfg(not(test))]
    let live = offset;
    assert_eq!(
        engine.live_clock(Box::new(move || live + elapsed())),
        Verdict::Accepted
    );
    Ok((opened, Some(offset)))
}

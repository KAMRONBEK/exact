//! Reminders with a time, where the system wakes no app for them (LLP 1231.000).
//!
//! A file of the app holds what waits. The package's worker shows what is due while the app runs,
//! and at the start what became due since.
use super::*;
use exact_module_schema::local;
use std::{fs, io::Write, time::Duration};

const DAY: i64 = 86_400_000;
const MINUTE: i64 = 60_000;
const MAX_WAITING: usize = 128;
/// The range of a JavaScript `Date`, in milliseconds.
const MAX_DATE: f64 = 8.64e15;

pub trait Clock: Send {
    /// Epoch milliseconds.
    fn now(&self) -> i64;

    /// How far local time is ahead of UTC at `at`, in milliseconds.
    fn offset(&self, at: i64) -> i64;

    /// The longest wait. A timer does not notice a changed clock or time zone, nor the time that
    /// the computer was suspended.
    fn rest(&self) -> Duration {
        Duration::from_secs(60)
    }
}

/// What a system can show at a time by itself, also while the app is closed.
pub trait System: Send {
    /// How many times of one reminder the system holds. With 0, nothing else here is called.
    fn ahead(&self) -> usize;

    /// Hold `times` for the reminder in place of its earlier ones.
    fn set(&mut self, ctx: &Context, id: &str, args: &Fields, times: &[i64]) -> Result<(), String>;

    /// The time `at`, which the system held, has passed. Take it back, and say whether the app must
    /// show it. `watched` says that the app was running then, though the computer can have slept
    /// until `now`.
    fn take(&mut self, ctx: &Context, id: &str, at: i64, now: i64, watched: bool) -> bool;
}

impl System for () {
    fn ahead(&self) -> usize {
        0
    }

    fn set(&mut self, _: &Context, _: &str, _: &Fields, _: &[i64]) -> Result<(), String> {
        Ok(())
    }

    fn take(&mut self, _: &Context, _: &str, _: i64, _: i64, _: bool) -> bool {
        true
    }
}

impl Package {
    /// Only an app that passes `at` or `daily` links this.
    pub fn with_times(self, system: impl System + 'static, clock: impl Clock + 'static) -> Self {
        let open = self.open;
        Self {
            open: Box::new(move || {
                Box::new(Timed {
                    reminders: open(),
                    system,
                    started: clock.now(),
                    clock,
                    held: BTreeMap::new(),
                    #[cfg(feature = "reminder-clicks")]
                    setters: BTreeMap::new(),
                    reported: None,
                })
            }),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Time {
    At(i64),
    /// Milliseconds after midnight.
    Daily(i64),
}

impl Time {
    fn read(args: &Fields) -> Result<Option<Self>, String> {
        let at = args.get("at").filter(|v| !v.is_null());
        let daily = args.get("daily").filter(|v| !v.is_null());
        match (at, daily) {
            (None, None) => Ok(None),
            (Some(at), None) => {
                let at = at.as_f64().filter(|at| at.abs() <= MAX_DATE);
                let at = at.ok_or("Use epoch milliseconds for at")?;
                Ok(Some(Self::At(at.ceil() as i64)))
            }
            (None, Some(daily)) => {
                let two = |text: &str, end: i64| {
                    let digits = text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit());
                    text.parse().ok().filter(|&n: &i64| digits && n < end)
                };
                let parts = daily.as_str().and_then(|text| text.split_once(':'));
                let time = parts.and_then(|(h, m)| Some(two(h, 24)? * 60 + two(m, 60)?));
                let time = time.ok_or("Use a time from 00:00 to 23:59 for daily")?;
                Ok(Some(Self::Daily(time * MINUTE)))
            }
            _ => Err("Pass at or daily, not both".into()),
        }
    }

    /// The last time after `after` that has passed.
    fn passed(self, after: i64, now: i64, clock: &impl Clock) -> Option<i64> {
        match self {
            Self::At(at) => (at <= now).then_some(at),
            Self::Daily(time) => {
                let today = today(now, clock);
                let times = (today - 2..=today + 1).map(|day| instant(day, time, clock));
                times.filter(|&at| after < at && at <= now).max()
            }
        }
    }

    /// The next times, at most `count`.
    fn next(self, now: i64, count: usize, clock: &impl Clock) -> Vec<i64> {
        match self {
            Self::At(at) => Vec::from_iter((at > now).then_some(at)),
            Self::Daily(time) => {
                let times = (today(now, clock) - 1..).map(|day| instant(day, time, clock));
                times.filter(|&at| at > now).take(count).collect()
            }
        }
    }
}

/// The local date, in days since 1970.
fn today(now: i64, clock: &impl Clock) -> i64 {
    (now + clock.offset(now)).div_euclid(DAY)
}

/// When local clocks show `time` on `day`. Of two such instants it is the first. A time that
/// clocks skip comes as much later as they go forward, so 02:30 comes at 03:30.
fn instant(day: i64, time: i64, clock: &impl Clock) -> i64 {
    let wall = day * DAY + time;
    let [before, after] = [wall - DAY, wall + DAY].map(|at| clock.offset(at));
    let first = wall - before;
    let second = wall - after;
    if clock.offset(first) != before && clock.offset(second) == after {
        second
    } else {
        first
    }
}

/// The arguments of the call, the time up to which the reminder has been shown, and the first and
/// last time that the system holds.
type Row = (Fields, i64, [i64; 2]);
type Rows = BTreeMap<String, Row>;

/// The waiting reminders of the app. Its other processes wait for the lock.
struct Store {
    file: PathBuf,
    rows: Rows,
    saved: Rows,
    _lock: fs::File,
}

impl Store {
    fn path(ctx: &Context) -> Result<PathBuf, String> {
        let folder = ctx.data_dir()?.join("modules").join("notifications");
        Ok(folder.join("reminders.json"))
    }

    /// `None` if the app has never kept a reminder.
    fn existing(ctx: &Context) -> Result<Option<Self>, String> {
        match Self::path(ctx) {
            Ok(file) if file.exists() => Self::open(ctx).map(Some),
            _ => Ok(None),
        }
    }

    fn open(ctx: &Context) -> Result<Self, String> {
        let file = Self::path(ctx)?;
        let failed = |e: std::io::Error| format!("Unavailable: {}: {e}", file.display());
        fs::create_dir_all(file.parent().unwrap()).map_err(failed)?;
        let mut lock = fs::OpenOptions::new();
        // Windows can refuse to truncate a file that another process has locked.
        let lock = lock.create(true).truncate(false).write(true);
        let lock = lock.open(file.with_extension("lock")).map_err(failed)?;
        lock.lock().map_err(failed)?;
        let rows: Rows = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("The waiting reminders cannot be read. {e}");
                Rows::new()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Rows::new(),
            Err(e) => return Err(failed(e)),
        };
        Ok(Self {
            saved: rows.clone(),
            file,
            rows,
            _lock: lock,
        })
    }

    fn save(&mut self) -> Result<(), String> {
        if self.rows == self.saved {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&self.rows).map_err(|e| e.to_string())?;
        let new = self.file.with_extension("new");
        let write = || {
            let mut file = fs::File::create(&new)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&new, &self.file)
        };
        write().map_err(|e| format!("Unavailable: {}: {e}", self.file.display()))?;
        self.saved.clone_from(&self.rows);
        Ok(())
    }
}

struct Timed<S, C> {
    reminders: Box<dyn Service>,
    system: S,
    clock: C,
    started: i64,
    /// What this process gave the system.
    held: BTreeMap<String, Vec<i64>>,
    /// The window that set each reminder in this process.
    #[cfg(feature = "reminder-clicks")]
    setters: BTreeMap<String, Opener>,
    reported: Option<String>,
}

impl<S: System, C: Clock> Timed<S, C> {
    fn keep(&mut self, ctx: &Context, id: &str, args: &Fields, now: i64) -> Result<(), String> {
        let mut store = Store::open(ctx)?;
        if store.rows.len() >= MAX_WAITING && !store.rows.contains_key(id) {
            return Err(format!(
                "Unavailable: {MAX_WAITING} reminders wait for their time. Cancel one first."
            ));
        }
        let mut row = (args.clone(), now, [0; 2]);
        self.held.remove(id);
        // The app can close as soon as the call returns, before the worker wakes again.
        self.hand_over(ctx, id, &mut row, now);
        store.rows.insert(id.into(), row);
        store.save().inspect_err(|_| {
            // The next wake gives the system what the file still has.
            if self.held.remove(id).is_some() {
                let _ = self.system.set(ctx, id, args, &[]);
            }
        })?;
        #[cfg(feature = "reminder-clicks")]
        match &ctx.opener {
            Some(window) => self.setters.insert(id.into(), window.clone()),
            None => self.setters.remove(id),
        };
        Ok(())
    }

    fn forget(&mut self, ctx: &Context, id: &str, args: &Fields) -> Result<(), String> {
        if let Some(mut store) = Store::existing(ctx)? {
            store.rows.remove(id);
            store.save()?;
        }
        self.held.remove(id);
        if self.system.ahead() > 0 {
            self.system.set(ctx, id, args, &[])?;
        }
        Ok(())
    }

    fn report(&mut self, error: String) {
        if self.reported.as_ref() != Some(&error) {
            eprintln!("A reminder waits for another try. {error}");
            self.reported = Some(error);
        }
    }

    /// Show what is due. Return when something is due next.
    fn show_due(&mut self, ctx: &Context, now: i64) -> Result<Option<i64>, String> {
        let Some(mut store) = Store::existing(ctx)? else {
            return Ok(None);
        };
        let mut due = Vec::new();
        store.rows.retain(|id, row| {
            let Ok(Some(time)) = Time::read(&row.0) else {
                return false;
            };
            // The clock was wrong when the reminder was last shown or set.
            if row.1 > now + DAY {
                row.1 = now;
            }
            if let Some(at) = time.passed(row.1, now, &self.clock) {
                due.push((id.clone(), at, row.clone()));
                row.1 = at;
                return matches!(time, Time::Daily(_));
            }
            true
        });
        // Saved first, so that a full disk does not show a reminder again every minute.
        store.save()?;
        let mut failed = false;
        for (id, at, row) in due {
            let held = row.2[0] <= at && at <= row.2[1];
            if held && !self.system.take(ctx, &id, at, now, at >= self.started) {
                continue;
            }
            // A click goes to the window that set the reminder, while that is open.
            #[cfg(feature = "reminder-clicks")]
            let own = self.setters.get(&id).filter(|window| window.live());
            #[cfg(feature = "reminder-clicks")]
            let own = own.map(|window| {
                Context::standing(ctx.folders.clone(), ctx.clicks, Some(window.clone()))
            });
            #[cfg(feature = "reminder-clicks")]
            let ctx = own.as_ref().unwrap_or(ctx);
            match self.reminders.invoke(ctx, local::SCHEDULE, &row.0) {
                Err(e) if !e.starts_with("PermissionDenied") => {
                    self.report(e);
                    store.rows.insert(id, row);
                    failed = true;
                }
                _ => {}
            }
        }
        if !failed {
            self.reported = None;
        }
        self.held.retain(|id, _| store.rows.contains_key(id));
        #[cfg(feature = "reminder-clicks")]
        self.setters.retain(|id, _| store.rows.contains_key(id));
        for (id, row) in &mut store.rows {
            self.hand_over(ctx, id, row, now);
        }
        store.save()?;
        let times = store.rows.values().filter_map(|row| {
            let time = Time::read(&row.0).ok()??;
            time.next(now, 1, &self.clock).first().copied()
        });
        let retry = failed.then(|| now + self.clock.rest().as_millis() as i64);
        Ok(times.chain(retry).min())
    }

    /// Give the system the next times, for when the app is closed.
    fn hand_over(&mut self, ctx: &Context, id: &str, row: &mut Row, now: i64) {
        let ahead = self.system.ahead();
        let Ok(Some(time)) = Time::read(&row.0) else {
            return;
        };
        if ahead == 0 {
            return;
        }
        let times = time.next(now, ahead, &self.clock);
        if self.held.get(id) == Some(&times) {
            return;
        }
        match self.system.set(ctx, id, &row.0, &times) {
            Ok(()) => {
                row.2 = [times.first(), times.last()].map(|at| at.copied().unwrap_or(0));
                self.held.insert(id.into(), times);
            }
            Err(e) => {
                self.report(e);
                self.held.remove(id);
                row.2 = [0; 2];
            }
        }
    }
}

impl<S: System, C: Clock> Service for Timed<S, C> {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        if !matches!(operation, local::SCHEDULE | local::CANCEL) {
            return self.reminders.invoke(ctx, operation, args);
        }
        let id = args.get("id").and_then(Json::as_str);
        let id = id.ok_or("Missing reminder id")?;
        if ctx.cancelled() {
            return Err("Cancelled".into());
        }
        let now = self.clock.now();
        let time = match operation {
            local::SCHEDULE => Time::read(args)?,
            _ => None,
        };
        if time.is_none_or(|time| time.passed(now, now, &self.clock).is_some()) {
            self.forget(ctx, id, args)?;
            return self.reminders.invoke(ctx, operation, args);
        }
        self.keep(ctx, id, args, now)?;
        // What shows under this id gives up its place now.
        let shown = Fields::from([("id".into(), id.into())]);
        if let Err(e) = self.reminders.invoke(ctx, local::CANCEL, &shown) {
            eprintln!("The earlier reminder stays on screen. {e}");
        }
        Ok(Json::Null)
    }

    fn tick(&mut self, ctx: &Context) -> Option<Duration> {
        let now = self.clock.now();
        let rest = self.clock.rest();
        match self.show_due(ctx, now) {
            Ok(next) => next.map(|at| Duration::from_millis((at - now) as u64).min(rest)),
            Err(e) => {
                self.report(e);
                Some(rest)
            }
        }
    }
}

/// The clock and the time zone of the desktop.
#[cfg(feature = "notifications")]
pub struct LocalTime;

#[cfg(feature = "notifications")]
impl Clock for LocalTime {
    fn now(&self) -> i64 {
        gtk4::glib::real_time() / 1000
    }

    fn offset(&self, at: i64) -> i64 {
        gtk4::glib::DateTime::from_unix_local(at.div_euclid(1000))
            .map_or(0, |time| time.utc_offset().as_milliseconds())
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;

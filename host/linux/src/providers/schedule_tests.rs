use super::*;
use std::sync::Mutex;

const HOUR: i64 = 3_600_000;

fn ms(text: &str) -> i64 {
    let (date, time) = text.split_once(' ').unwrap();
    let part = |text: &str, i| -> i64 { text.split(['-', ':']).nth(i).unwrap().parse().unwrap() };
    let (year, month, day) = (part(date, 0), part(date, 1), part(date, 2));
    // <https://howardhinnant.github.io/date_algorithms.html#days_from_civil>
    let year = if month > 2 { year } else { year - 1 };
    let of_era = year % 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = year / 400 * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    days * DAY + part(time, 0) * HOUR + part(time, 1) * MINUTE
}

/// A clock and a time zone that the test sets: the offset in hours, and from an instant another.
#[derive(Clone)]
struct Wall(Arc<Mutex<(i64, i64, i64, i64)>>);

impl Wall {
    /// Central Europe in 2026: an hour ahead of UTC, and two from 29 March to 25 October.
    fn spring(now: &str) -> Self {
        Self::zone(now, 1, "2026-03-29 01:00", 2)
    }

    fn autumn(now: &str) -> Self {
        Self::zone(now, 2, "2026-10-25 01:00", 1)
    }

    /// `now` and `from` are in UTC.
    fn zone(now: &str, before: i64, from: &str, after: i64) -> Self {
        Self(Arc::new(Mutex::new((ms(now), before, ms(from), after))))
    }

    fn set(&self, now: &str) {
        self.0.lock().unwrap().0 = ms(now);
    }

    fn travel(&self, hours: i64) {
        let mut wall = self.0.lock().unwrap();
        (wall.1, wall.3) = (hours, hours);
    }
}

impl Clock for Wall {
    fn now(&self) -> i64 {
        self.0.lock().unwrap().0
    }

    fn offset(&self, at: i64) -> i64 {
        let (_, before, from, after) = *self.0.lock().unwrap();
        HOUR * if at < from { before } else { after }
    }
}

fn daily(time: &str) -> Time {
    let args = Fields::from([("daily".into(), time.into())]);
    Time::read(&args).unwrap().unwrap()
}

#[track_caller]
fn next(clock: &Wall, time: &str, expected: [&str; 3]) {
    let now = clock.now();
    let expected = expected.map(ms).to_vec();
    assert_eq!(daily(time).next(now, 3, clock), expected);
    // The app sees each of these times once.
    for pair in expected.windows(2) {
        assert_eq!(
            daily(time).passed(pair[0] - 1, pair[0], clock),
            Some(pair[0])
        );
        assert_eq!(daily(time).passed(pair[0], pair[1] - 1, clock), None);
    }
}

#[test]
fn a_daily_time_stays_on_the_wall_clock_when_clocks_change() {
    let spring = Wall::spring("2026-03-28 00:00");
    let morning = ["2026-03-28 08:00", "2026-03-29 07:00", "2026-03-30 07:00"];
    next(&spring, "09:00", morning);
    // Clocks skip 02:30, which comes at 03:30.
    let night = ["2026-03-28 01:30", "2026-03-29 01:30", "2026-03-30 00:30"];
    next(&spring, "02:30", night);
    let autumn = Wall::autumn("2026-10-24 00:00");
    let morning = ["2026-10-24 07:00", "2026-10-25 08:00", "2026-10-26 08:00"];
    next(&autumn, "09:00", morning);
    // Clocks show 02:30 twice, and the first counts.
    let night = ["2026-10-24 00:30", "2026-10-25 00:30", "2026-10-26 01:30"];
    next(&autumn, "02:30", night);
    // Around midnight, west of Greenwich and past the date line.
    let west = Wall::zone("2026-06-01 04:00", -5, "2026-06-02 06:00", -4);
    let midnight = ["2026-06-01 05:00", "2026-06-02 05:00", "2026-06-03 04:00"];
    next(&west, "00:00", midnight);
    let east = Wall::zone("2026-06-01 04:00", 14, "2026-01-01 00:00", 14);
    let late = ["2026-06-01 09:59", "2026-06-02 09:59", "2026-06-03 09:59"];
    next(&east, "23:59", late);
}

#[test]
fn a_time_has_two_digits_for_the_hour_and_the_minute() {
    let read = |name: &str, value: Json| Time::read(&Fields::from([(name.into(), value)]));
    for wrong in [
        "24:00", "12:60", "7:30", "07:3", "+7:30", "07:30:00", "", "noon",
    ] {
        assert!(read("daily", wrong.into()).is_err(), "{wrong}");
    }
    assert_eq!(
        read("daily", "23:59".into()),
        Ok(Some(Time::Daily(DAY - MINUTE)))
    );
    assert_eq!(read("at", 1.5.into()), Ok(Some(Time::At(2))));
    assert!(read("at", 9e15.into()).is_err());
    assert_eq!(read("at", Json::Null), Ok(None));
    let both = Fields::from([("at".into(), 1.into()), ("daily".into(), "07:30".into())]);
    assert!(Time::read(&both).is_err());
}

type Log = Arc<Mutex<Vec<String>>>;

/// Lists what the desktop shows, or refuses it.
struct Desktop(Log, Arc<Mutex<Option<&'static str>>>);

impl Service for Desktop {
    fn invoke(&mut self, _: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        let id = args["id"].as_str().unwrap();
        if operation == local::CANCEL {
            self.0.lock().unwrap().push(format!("-{id}"));
            return Ok(Json::Null);
        }
        if let Some(why) = *self.1.lock().unwrap() {
            return Err(why.into());
        }
        let title = args["title"].as_str().unwrap();
        self.0.lock().unwrap().push(format!("+{id}:{title}"));
        Ok(Json::Null)
    }
}

struct App<S = ()> {
    context: Context,
    timed: Timed<S, Wall>,
    log: Log,
    fault: Arc<Mutex<Option<&'static str>>>,
}

impl App {
    fn open(folder: &Path, clock: &Wall) -> Self {
        Self::on((), folder, clock)
    }
}

impl<S: System> App<S> {
    fn on(system: S, folder: &Path, clock: &Wall) -> Self {
        let (log, fault) = (Log::default(), Arc::default());
        let folders = Folders {
            app: folder.into(),
            package: folder.into(),
        };
        let context = Context::standing(
            Some(Arc::new(folders)),
            false,
            #[cfg(feature = "reminder-clicks")]
            None,
        );
        let timed = Timed {
            reminders: Box::new(Desktop(log.clone(), Arc::clone(&fault))),
            system,
            started: clock.now(),
            clock: clock.clone(),
            held: BTreeMap::new(),
            #[cfg(feature = "reminder-clicks")]
            setters: BTreeMap::new(),
            reported: None,
        };
        Self {
            context,
            timed,
            log,
            fault,
        }
    }

    fn post(&mut self, id: &str, time: &str, value: Json) -> Result<(), String> {
        let args = Fields::from([
            ("id".into(), id.into()),
            ("title".into(), value.to_string().into()),
            (time.into(), value),
        ]);
        let posted = self.timed.invoke(&self.context, local::SCHEDULE, &args);
        posted.map(|_| ())
    }

    fn cancel(&mut self, id: &str) {
        let args = Fields::from([("id".into(), id.into())]);
        let cancelled = self.timed.invoke(&self.context, local::CANCEL, &args);
        cancelled.unwrap();
    }

    /// What the desktop is told when the worker wakes.
    fn wakes(&mut self) -> Vec<String> {
        self.log.lock().unwrap().clear();
        self.timed.tick(&self.context);
        self.log.lock().unwrap().clone()
    }
}

fn at(text: &str) -> Json {
    ms(text).into()
}

#[test]
fn each_reminder_shows_once_when_it_is_due() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-28 06:00");
    let mut app = App::open(folder.path(), &clock);
    assert_eq!(app.timed.tick(&app.context), None);
    assert!(fs::read_dir(folder.path()).unwrap().next().is_none());
    app.post("tea", "at", at("2026-03-28 06:30")).unwrap();
    app.post("walk", "daily", "09:00".into()).unwrap();
    app.post("gone", "at", at("2026-03-28 06:30")).unwrap();
    app.cancel("gone");
    assert!(app.wakes().is_empty());
    // A short wait notices a changed clock. A shorter one is exact.
    assert_eq!(app.timed.tick(&app.context), Some(Duration::from_secs(60)));
    clock.0.lock().unwrap().0 = ms("2026-03-28 06:30") - 7;
    assert_eq!(app.timed.tick(&app.context), Some(Duration::from_millis(7)));
    clock.set("2026-03-28 06:30");
    let tea = format!("+tea:{}", at("2026-03-28 06:30"));
    assert_eq!(app.wakes(), [tea]);
    assert!(app.wakes().is_empty());
    let walk = ["+walk:\"09:00\""];
    clock.set("2026-03-28 08:00");
    assert_eq!(app.wakes(), walk);
    assert!(app.wakes().is_empty());
    // The next day has summer time.
    clock.set("2026-03-29 06:59");
    assert!(app.wakes().is_empty());
    clock.set("2026-03-29 07:00");
    assert_eq!(app.wakes(), walk);
    app.cancel("walk");
    clock.set("2026-03-30 09:00");
    assert_eq!(app.timed.tick(&app.context), None);
}

#[test]
fn a_start_shows_once_what_became_due_while_the_app_was_closed() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let mut first = App::open(folder.path(), &clock);
    first.post("once", "at", at("2026-03-02 07:00")).unwrap();
    first.post("each", "daily", "09:00".into()).unwrap();
    first.post("later", "at", at("2026-04-02 07:00")).unwrap();
    drop(first);
    clock.set("2026-03-05 12:00");
    let mut second = App::open(folder.path(), &clock);
    let mut other = App::open(folder.path(), &clock);
    let once = format!("+once:{}", at("2026-03-02 07:00"));
    assert_eq!(second.wakes(), ["+each:\"09:00\"", &once]);
    // Another process of the app, and the next start.
    assert!(other.wakes().is_empty());
    assert!(App::open(folder.path(), &clock).wakes().is_empty());
}

#[test]
fn a_new_call_for_an_id_replaces_what_waits_and_what_shows() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let mut app = App::open(folder.path(), &clock);
    app.post("a", "daily", "09:00".into()).unwrap();
    assert_eq!(*app.log.lock().unwrap(), ["-a"]);
    app.post("a", "at", at("2026-03-01 10:00")).unwrap();
    clock.set("2026-03-01 09:00");
    assert!(app.wakes().is_empty());
    // A time that has passed shows at once, and nothing waits.
    let past = at("2026-03-01 08:59");
    app.post("a", "at", past.clone()).unwrap();
    assert_eq!(app.log.lock().unwrap().last(), Some(&format!("+a:{past}")));
    clock.set("2026-03-02 12:00");
    assert!(app.wakes().is_empty());
    // A call without a time does the same.
    app.post("b", "daily", "15:00".into()).unwrap();
    app.post("b", "body", "Now".into()).unwrap();
    clock.set("2026-03-03 23:00");
    assert!(app.wakes().is_empty());
}

#[test]
fn a_changed_clock_or_time_zone_moves_a_daily_reminder() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let mut app = App::open(folder.path(), &clock);
    app.post("a", "daily", "09:00".into()).unwrap();
    clock.set("2026-03-01 08:00");
    assert_eq!(app.wakes().len(), 1);
    // A clock that steps back a little does not repeat it.
    clock.set("2026-03-01 07:59");
    assert!(app.wakes().is_empty());
    clock.set("2026-03-01 08:00");
    assert!(app.wakes().is_empty());
    // The person flies west, where it is 09:00 later.
    clock.travel(-5);
    clock.set("2026-03-02 13:59");
    assert_eq!(app.wakes().len(), 1, "09:00 of 1 March in the new zone");
    clock.set("2026-03-02 14:00");
    assert_eq!(app.wakes().len(), 1);
    // A clock that was a month ahead does not hold it back.
    clock.set("2026-04-02 14:00");
    assert_eq!(app.wakes().len(), 1);
    clock.set("2026-03-03 13:00");
    assert!(app.wakes().is_empty());
    clock.set("2026-03-03 14:00");
    assert_eq!(app.wakes().len(), 1);
}

#[test]
fn a_reminder_that_the_desktop_cannot_show_yet_waits() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let mut app = App::open(folder.path(), &clock);
    app.post("a", "at", at("2026-03-01 08:00")).unwrap();
    app.post("d", "daily", "09:00".into()).unwrap();
    *app.fault.lock().unwrap() = Some("Unavailable: no portal");
    clock.set("2026-03-01 08:00");
    assert_eq!(app.timed.tick(&app.context), Some(clock.rest()));
    *app.fault.lock().unwrap() = None;
    let mut next = App::open(folder.path(), &clock);
    assert_eq!(next.wakes().len(), 2);
    assert!(app.wakes().is_empty());
    // The person switched reminders off, so this one is over.
    app.post("b", "at", at("2026-03-01 09:00")).unwrap();
    *app.fault.lock().unwrap() = Some("PermissionDenied: off");
    clock.set("2026-03-01 09:00");
    assert!(app.wakes().is_empty());
    *app.fault.lock().unwrap() = None;
    assert!(app.wakes().is_empty());
}

#[test]
fn a_call_is_refused_when_the_file_is_full_or_missing() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let mut app = App::open(folder.path(), &clock);
    for id in 0..MAX_WAITING {
        app.post(&id.to_string(), "daily", "09:00".into()).unwrap();
    }
    let error = app.post("more", "daily", "09:00".into()).unwrap_err();
    assert!(error.starts_with("Unavailable: 128"), "{error}");
    app.post("7", "daily", "10:00".into()).unwrap();
    // A damaged file loses its rows and takes new ones.
    fs::write(
        folder.path().join("modules/notifications/reminders.json"),
        "[",
    )
    .unwrap();
    app.post("more", "daily", "09:00".into()).unwrap();
    clock.set("2026-03-01 08:00");
    assert_eq!(app.wakes(), ["+more:\"09:00\""]);
    app.context.folders = None;
    assert!(app.post("a", "daily", "09:00".into()).is_err());
    assert_eq!(app.timed.tick(&app.context), None);
    app.cancel("a");
}

/// Holds two times of each reminder, as a system does that shows them for a closed app.
struct Holds(Arc<Mutex<BTreeMap<String, Vec<i64>>>>);

impl System for Holds {
    fn ahead(&self) -> usize {
        2
    }

    fn set(&mut self, _: &Context, id: &str, _: &Fields, times: &[i64]) -> Result<(), String> {
        self.0.lock().unwrap().insert(id.into(), times.into());
        Ok(())
    }

    fn take(&mut self, _: &Context, _: &str, _: i64, _: i64, _: bool) -> bool {
        true
    }
}

/// The app can close as soon as the call has its answer.
#[test]
fn the_system_holds_a_reminder_when_its_call_returns() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let held = Arc::default();
    let mut app = App::on(Holds(Arc::clone(&held)), folder.path(), &clock);
    app.post("a", "at", at("2026-03-01 08:00")).unwrap();
    assert_eq!(held.lock().unwrap()["a"], [ms("2026-03-01 08:00")]);
    app.post("a", "daily", "10:00".into()).unwrap();
    let mornings = ["2026-03-01 09:00", "2026-03-02 09:00"].map(ms);
    assert_eq!(held.lock().unwrap()["a"], mornings);
    // A call that fails leaves nothing of its own with the system.
    let blocked = folder.path().join("modules/notifications/reminders.new");
    fs::create_dir(&blocked).unwrap();
    app.post("b", "daily", "10:00".into()).unwrap_err();
    app.post("a", "at", at("2026-03-01 08:00")).unwrap_err();
    assert!(held.lock().unwrap()["b"].is_empty());
    fs::remove_dir(&blocked).unwrap();
    app.wakes();
    assert_eq!(held.lock().unwrap()["a"], mornings);
}

#[test]
fn another_process_waits_until_the_file_is_free() {
    let folder = tempfile::tempdir().unwrap();
    let clock = Wall::spring("2026-03-01 07:00");
    let mut first = App::open(folder.path(), &clock);
    let mut second = App::open(folder.path(), &clock);
    first.post("a", "daily", "10:00".into()).unwrap();
    let store = Store::open(&first.context).unwrap();
    let posting = std::thread::spawn(move || second.post("b", "daily", "10:00".into()));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!posting.is_finished());
    drop(store);
    posting.join().unwrap().unwrap();
    let store = Store::open(&first.context).unwrap();
    assert_eq!(Vec::from_iter(store.rows.keys()), ["a", "b"]);
}

/// The zone of the desktop, in a process that has another one.
#[cfg(feature = "notifications")]
#[test]
fn the_desktop_clock_has_the_offset_of_each_date() {
    const CHILD: &str = "EXACT_TEST_LOCAL_TIME";
    if std::env::var_os(CHILD).is_some() {
        let offsets = ["2026-03-29 00:59", "2026-03-29 01:00", "2026-10-25 01:00"];
        let offsets = offsets.map(|at| LocalTime.offset(ms(at)) / HOUR);
        assert_eq!(offsets, [1, 2, 1]);
        assert!(LocalTime.now() > ms("2026-01-01 00:00"));
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", std::thread::current().name().unwrap()])
        .env(CHILD, "1")
        .env("TZ", "CET-1CEST,M3.5.0,M10.5.0/3")
        .status();
    assert!(status.unwrap().success());
}

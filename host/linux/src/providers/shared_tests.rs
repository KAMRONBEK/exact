use super::*;
use exact_module_schema::local;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(20);

/// Lists what shows, and ends with the last window.
struct Desktop(mpsc::Sender<String>);

impl Service for Desktop {
    fn invoke(&mut self, _: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        let id = args["id"].as_str().unwrap();
        let _ = self.0.send(format!("{operation} {id}"));
        Ok(Json::Null)
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.0.send("end".into());
    }
}

/// A clock that the test moves.
#[derive(Clone)]
struct Clock(Arc<std::sync::atomic::AtomicI64>);

impl schedule::Clock for Clock {
    fn now(&self) -> i64 {
        self.0.load(Ordering::Acquire)
    }

    fn offset(&self, _: i64) -> i64 {
        0
    }

    fn rest(&self) -> Duration {
        Duration::from_millis(5)
    }
}

fn context(dir: &Path) -> Context {
    let folders = Folders {
        app: dir.into(),
        package: dir.into(),
    };
    Context::standing(
        Some(Arc::new(folders)),
        false,
        #[cfg(feature = "reminder-clicks")]
        None,
    )
}

fn reminder(id: &str, at: Option<i64>) -> Fields {
    let mut fields = Fields::from([("id".into(), id.into()), ("title".into(), id.into())]);
    fields.extend(at.map(|at| ("at".into(), at.into())));
    fields
}

#[test]
fn a_window_reaches_what_another_one_set_and_the_clock_outlives_it() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = context(dir.path());
    let clock = Clock(Arc::new(1_000.into()));
    let (log, heard) = mpsc::channel();
    let schema = serde_json::to_vec(&exact_pkg_notifications::schema()).unwrap();
    let package = Package::linked(&schema, move || Box::new(Desktop(log)));
    let shared = package.unwrap().with_times((), clock.clone()).shared();
    let next = || heard.recv_timeout(LIMIT).unwrap();

    let open = || (shared.package().open)();
    let (mut first, mut second) = (open(), open());
    assert_eq!(first.tick(&ctx), None);
    assert_eq!(second.tick(&ctx), None);
    for (id, at) in [("tea", 2_000), ("gone", 2_000), ("walk", 3_000)] {
        let args = reminder(id, Some(at));
        second.invoke(&ctx, local::SCHEDULE, &args).unwrap();
        // A reminder that waits takes the place of one on the screen.
        assert_eq!(next(), format!("cancelLocal {id}"));
    }
    drop(second);
    first
        .invoke(&ctx, local::CANCEL, &reminder("gone", None))
        .unwrap();
    assert_eq!(next(), "cancelLocal gone");
    clock.0.store(2_500, Ordering::Release);
    assert_eq!(next(), "scheduleLocal tea");
    clock.0.store(3_500, Ordering::Release);
    assert_eq!(next(), "scheduleLocal walk");
    // The clock rests without a reminder, until a window sets the next one.
    let args = reminder("late", Some(4_000));
    first.invoke(&ctx, local::SCHEDULE, &args).unwrap();
    assert_eq!(next(), "cancelLocal late");
    clock.0.store(4_500, Ordering::Release);
    assert_eq!(next(), "scheduleLocal late");
    drop((first, shared));
    assert_eq!(next(), "end");
    assert!(heard.recv_timeout(LIMIT).is_err(), "each shows once");
}

#[test]
fn a_panic_retires_the_reminders_of_every_window() {
    struct Fails;
    impl Service for Fails {
        fn invoke(&mut self, _: &Context, _: &str, _: &Fields) -> Result<Json, String> {
            panic!("this provider fails")
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let ctx = context(dir.path());
    let schema = serde_json::to_vec(&exact_pkg_notifications::schema()).unwrap();
    let shared = Package::linked(&schema, || Box::new(Fails))
        .unwrap()
        .shared();
    let args = reminder("tea", None);
    let mut first = (shared.package().open)();
    let call = AssertUnwindSafe(|| first.invoke(&ctx, local::SCHEDULE, &args));
    assert!(catch_unwind(call).is_err());
    let mut second = (shared.package().open)();
    let refused = second.invoke(&ctx, local::SCHEDULE, &args);
    assert_eq!(refused, Err("provider retired".into()));
}

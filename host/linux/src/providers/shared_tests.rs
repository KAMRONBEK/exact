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

#[cfg(feature = "reminder-clicks")]
#[test]
fn a_click_on_what_the_clock_showed_goes_to_a_window_that_is_open() {
    use crate::answer::Mailbox;
    struct Opens;
    impl Service for Opens {
        fn invoke(&mut self, _: &Context, _: &str, _: &Fields) -> Result<Json, String> {
            Ok(Json::Null)
        }

        fn tick(&mut self, ctx: &Context) -> Option<Duration> {
            if let Ok(window) = ctx.opener() {
                window.open(None);
            }
            Some(Duration::from_millis(5))
        }
    }
    let heard = |window: &Mailbox| {
        let end = std::time::Instant::now() + LIMIT;
        while window.take(true).is_empty() {
            assert!(std::time::Instant::now() < end, "no click");
            thread::sleep(Duration::from_millis(5));
        }
    };
    let dir = tempfile::tempdir().unwrap();
    let schema = serde_json::to_vec(&exact_pkg_notifications::schema()).unwrap();
    let shared = Package::linked(&schema, || Box::new(Opens))
        .unwrap()
        .shared();
    let [first, second] = [(); 2].map(|()| Arc::<Mailbox>::default());
    let _services = [&first, &second].map(|window| {
        let mut ctx = context(dir.path());
        ctx.opener = Some(Opener::to(window));
        let mut service = (shared.package().open)();
        service.tick(&ctx);
        service
    });
    heard(&first);
    assert!(second.take(true).is_empty());
    drop(first);
    heard(&second);
}

#[cfg(feature = "reminder-clicks")]
#[test]
fn a_click_on_a_timed_reminder_goes_to_the_window_that_set_it() {
    use crate::answer::Mailbox;
    struct Clicked(mpsc::Sender<()>);
    impl Service for Clicked {
        fn invoke(&mut self, ctx: &Context, operation: &str, _: &Fields) -> Result<Json, String> {
            if operation == local::SCHEDULE {
                ctx.opener()?.open(None);
                let _ = self.0.send(());
            }
            Ok(Json::Null)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock(Arc::new(1_000.into()));
    let (log, shown) = mpsc::channel();
    let schema = serde_json::to_vec(&exact_pkg_notifications::schema()).unwrap();
    let package = Package::linked(&schema, move || Box::new(Clicked(log)));
    let shared = package.unwrap().with_times((), clock.clone()).shared();
    let [first, second] = [(); 2].map(|()| Arc::<Mailbox>::default());
    let [(_one, _), (mut two, ctx)] = [&first, &second].map(|window| {
        let mut ctx = context(dir.path());
        ctx.opener = Some(Opener::to(window));
        let mut service = (shared.package().open)();
        // The worker ticks again after each call.
        for _ in 0..3 {
            service.tick(&ctx);
        }
        (service, ctx)
    });
    assert_eq!(shared.owner.windows.lock().unwrap().len(), 2);
    for (id, at) in [("tea", 2_000), ("walk", 3_000)] {
        let args = reminder(id, Some(at));
        two.invoke(&ctx, local::SCHEDULE, &args).unwrap();
    }
    let clicked = || [&first, &second].map(|window| window.take(true).len());
    clock.0.store(2_500, Ordering::Release);
    shown.recv_timeout(LIMIT).unwrap();
    assert_eq!(clicked(), [0, 1]);
    // Its window has closed, so the click goes to one that is open.
    drop(second);
    clock.0.store(3_500, Ordering::Release);
    shown.recv_timeout(LIMIT).unwrap();
    assert_eq!(first.take(true).len(), 1);
}

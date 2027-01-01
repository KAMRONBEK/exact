use super::AndroidApp;
use crate::{FixedMeasure, Session};
use exact_engine_api::{FailureKind, DEFAULT_VIEWPORT};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const APP: &str = r#"api shop:
  url "http://127.0.0.1:1"
  source buy() -> string:
    post "/orders/{operation}"
    header "Idempotency-Key" "{operation}"
component App:
  state result = ""
  mutation bought as shape string keep 5m
    on failed(e):
      result = e.code
  action buy:
    send bought = shop.buy()
  view:
    column:
      button "Buy" testId="buy" press=buy
      text bought ?? result
"#;

struct Window {
    session: Session,
    wakes: Receiver<()>,
}

impl Window {
    fn open(app: &AndroidApp, id: u64) -> Self {
        let (wake, wakes) = mpsc::channel();
        let session = Session::new_in_app(
            app,
            id,
            id == 1,
            false,
            "/",
            None,
            DEFAULT_VIEWPORT,
            Default::default(),
            FixedMeasure,
            move || {
                let _ = wake.send(());
            },
        )
        .unwrap();
        let mut window = Self { session, wakes };
        window.until(|s| !s.engine.kept_storage_waits());
        window
    }

    fn until(&mut self, mut done: impl FnMut(&mut Session) -> bool) {
        let bound = Instant::now() + Duration::from_secs(10);
        loop {
            self.session.wake_window(0);
            while self.session.take_and_acknowledge_delta().is_some() {}
            if done(&mut self.session) {
                return;
            }
            assert!(
                Instant::now() < bound,
                "kept work did not settle: {}",
                self.session.last_error()
            );
            self.wakes.recv_timeout(Duration::from_millis(50)).ok();
        }
    }

    fn buy(&mut self) {
        fn button(snapshot: &exact_scene::Snapshot, id: u32) -> Option<(u32, u32)> {
            let item = snapshot.item(id)?;
            if item.node.flags & exact_scene::flag::PRESSABLE != 0 {
                return Some((id, item.node.generation));
            }
            item.children.iter().find_map(|id| button(snapshot, *id))
        }
        let (id, generation) = self
            .session
            .roots
            .iter()
            .find_map(|id| button(&self.session.snapshot, *id))
            .unwrap();
        assert!(self
            .session
            .press(self.session.snapshot.header.revision, id, generation, 0));
    }

    fn request(&mut self) -> crate::PendingHttp {
        let mut request = None;
        self.until(|s| {
            request = s.take_http_requests().pop();
            request.is_some()
        });
        request.unwrap()
    }

    fn shows(&mut self, text: &str) {
        self.until(|s| {
            s.snapshot
                .tables()
                .sides
                .texts
                .values()
                .any(|(_, t)| t == text)
        });
    }
}

fn app(folder: &std::path::Path) -> AndroidApp {
    let app = AndroidApp::from_bytes(&contract::compile(APP).unwrap().encode()).unwrap();
    app.set_kept_folder(folder);
    app
}

#[test]
fn kept_windows_share_storage_and_relaunch_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("operations");
    {
        let app = app(&folder);
        let mut first = Window::open(&app, 1);
        let mut second = Window::open(&app, 2);
        first.buy();
        let request = first.request();
        assert!(request.write);
        assert_eq!(request.method, "POST");
        assert_eq!(request.limit, 60_000);
        let id = request
            .headers
            .iter()
            .find(|(k, _)| k == "Idempotency-Key")
            .unwrap()
            .1
            .clone();
        assert!(folder.join(&id).is_file(), "save precedes transport");
        second.session.wake_window(0);
        assert!(second.session.take_http_requests().is_empty());
        first
            .session
            .complete_http(request.id, 200, vec![], br#""order""#.to_vec(), 0);
        first.shows("order");
        second.shows("order");
        first.until(|s| !s.engine.kept_storage_waits());
    }
    let reopened = app(&folder);
    let mut window = Window::open(&reopened, 3);
    window.shows("order");
    assert!(window.session.take_http_requests().is_empty());
}

#[test]
fn kept_waiting_relaunch_uses_the_saved_request_and_id() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("operations");
    let saved = {
        let app = app(&folder);
        let mut window = Window::open(&app, 1);
        window.buy();
        let request = window.request();
        assert!(window.session.fail_http_with(
            request.id,
            FailureKind::Unsent,
            "offline".into(),
            0,
        ));
        window.until(|s| !s.engine.kept_storage_waits());
        request
    };
    let app = app(&folder);
    let mut window = Window::open(&app, 2);
    let retry = window.request();
    assert_eq!(
        (retry.url, retry.headers, retry.body),
        (saved.url, saved.headers, saved.body)
    );
    assert!(retry.write);
}

#[test]
fn kept_bad_folder_and_second_process_fail_storage_without_http() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "not a directory").unwrap();
    let holder = app(&dir.path().join("operations"));
    let _holder = Window::open(&holder, 1);
    for folder in [
        &blocked,
        &dir.path().join("operations"),
        std::path::Path::new(""),
    ] {
        let app = app(folder);
        let mut window = Window::open(&app, 2);
        window.buy();
        window.shows("storage");
        assert!(window.session.take_http_requests().is_empty());
    }
}

#[test]
fn kept_resume_runs_an_overdue_retry_without_an_app_timer() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("operations"));
    let mut window = Window::open(&app, 1);
    window.session.set_test_clock_ms(0.);
    let wall = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(1_800_000_000_000));
    let clock = wall.clone();
    window.session.engine.set_kept_clock(Box::new(move || {
        clock.load(std::sync::atomic::Ordering::Relaxed)
    }));
    window.buy();
    let request = window.request();
    window
        .session
        .fail_http_with(request.id, FailureKind::Unsent, "offline".into(), 0);
    window.until(|s| !s.engine.kept_storage_waits());
    wall.fetch_add(2000, std::sync::atomic::Ordering::Relaxed);
    window.session.set_test_clock_ms(2000.);
    let repeated = window.request();
    assert_eq!(repeated.url, request.url);
    assert!(repeated.write);
}

#[test]
fn kept_plan_requires_its_host_to_install_the_folder() {
    let bytes = contract::compile(APP).unwrap().encode();
    let app = AndroidApp::from_bytes(&bytes).unwrap();
    let open = || {
        Session::new_in_app(
            &app,
            1,
            true,
            false,
            "/",
            None,
            DEFAULT_VIEWPORT,
            Default::default(),
            FixedMeasure,
            || {},
        )
    };
    match open() {
        Err(reason) => assert!(reason.contains("bindKeptMutations"), "{reason}"),
        Ok(_) => panic!("a kept plan opens without its host installing storage"),
    }
    let dir = tempfile::tempdir().unwrap();
    app.set_kept_folder(dir.path().join("operations"));
    assert!(open().is_ok());
}

#[test]
fn refused_update_releases_the_folder_and_recovers_a_waiting_order() {
    for release in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("operations");
        let saved = {
            let app = app(&folder);
            let mut window = Window::open(&app, 1);
            window.buy();
            let request = window.request();
            window
                .session
                .fail_http_with(request.id, FailureKind::Unsent, "offline".into(), 0);
            window.until(|s| !s.engine.kept_storage_waits());
            request
        };
        let refused = app(&folder);
        let retained = refused.clone();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(folder.join("lock"))
            .unwrap();
        let bound = Instant::now() + Duration::from_secs(5);
        loop {
            match lock.try_lock() {
                Err(std::fs::TryLockError::WouldBlock) => break,
                Err(error) => panic!("{error}"),
                Ok(()) => lock.unlock().unwrap(),
            }
            assert!(Instant::now() < bound, "the update never binds the folder");
            std::thread::sleep(Duration::from_millis(50));
        }
        let failed = Session::new_in_app_with_hook(
            &refused,
            2,
            true,
            false,
            "/",
            None,
            Default::default(),
            DEFAULT_VIEWPORT,
            Default::default(),
            FixedMeasure,
            || {},
            |_| Err("cannot open the update".into()),
        );
        assert!(matches!(failed, Err(reason) if reason == "cannot open the update"));
        if release {
            refused.release_kept();
        }
        let recovered = app(&folder);
        let mut window = Window::open(&recovered, 3);
        if release {
            let request = window.request();
            assert_eq!(
                (request.url, request.headers, request.body),
                (saved.url, saved.headers, saved.body)
            );
            window
                .session
                .complete_http(request.id, 200, vec![], br#""order""#.to_vec(), 0);
            window.shows("order");
            let mut old = Window::open(&retained, 4);
            old.buy();
            old.shows("storage");
            assert!(old.session.take_http_requests().is_empty());
        } else {
            assert!(window.session.take_http_requests().is_empty());
            window.buy();
            window.shows("storage");
        }
    }
}

const CLOSING_APP: &str = r#"api shop:
  url "https://shop.example"
  source buy() -> string:
    post "/buy/{operation}"
  source close() -> string?:
    post "/close/{operation}"
component App:
  mutation bought as shape string keep 1s closes shop.close within 1d
  view:
    text bought ?? ""
"#;
fn closing_store(url: &str) -> exact_kept_store::Memory {
    use exact_kept_store::Records;
    let mut memory = exact_kept_store::Memory::new(379);
    let request = serde_json::json!({"version":1,"pointer":"","graphql":false,
        "mutation":"bought","owner":"","source":"shop.close","method":"POST",
        "url":url,"headers":[],"body":"","timeout":60000})
    .to_string();
    let mut record = exact_kept::Record::new(
        "01900000-0000-7000-8000-000000000001".into(),
        "bought".into(),
        "".into(),
        1_800_000_000_000,
        1_800_000_001_000,
        request.clone(),
    );
    record.phase = exact_kept::Phase::Closing;
    record.closing = Some(request);
    record.close_until = 1_800_086_400_000;
    record.may_have = true;
    memory
        .save(&record.id, &exact_kept::encode(&record))
        .unwrap();
    memory
}

#[test]
fn kept_closing_retry_wakes_its_android_window_once() {
    let wall = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(1_800_000_000_000));
    let wall_read = wall.clone();
    let dir = tempfile::tempdir().unwrap();
    let app = AndroidApp::from_bytes(&contract::compile(CLOSING_APP).unwrap().encode()).unwrap();
    app.set_kept_folder(dir.path().join("operations"));
    app.app
        .set_kept_store(Box::new(closing_store("https://shop.example/close")));
    let mut w = Window::open(&app, 1);
    w.session.set_test_clock_ms(0.);
    w.session.engine.set_kept_clock(Box::new(move || {
        wall_read.load(std::sync::atomic::Ordering::SeqCst)
    }));
    let first = w.request();
    assert!(w
        .session
        .fail_http_with(first.id, FailureKind::Network, "lost".into(), 0));
    w.until(|s| !s.engine.kept_storage_waits());
    w.wakes.try_iter().for_each(drop);
    let arm = w.session.next_deadline().unwrap();
    wall.store(
        1_800_000_000_000 + arm.at_ms as i64,
        std::sync::atomic::Ordering::SeqCst,
    );
    w.session.set_test_clock_ms(arm.at_ms);
    w.session.wake_deadline(arm.token, arm.at_ms as u64);
    assert_eq!(
        w.wakes.try_iter().count(),
        1,
        "the timer leaves a request without waking its window"
    );
    let requests = w.session.take_http_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, first.url);
    w.session.wake_window(arm.at_ms as u64);
    w.session.wake_window(arm.at_ms as u64);
    assert_eq!(w.wakes.try_iter().count(), 0);
}

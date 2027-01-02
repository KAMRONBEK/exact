//! Each value arrives only after the previous read. A lost refresh stops the feed.
mod support;

use exact_session::test_driver::{parse, run, CompileMode};

const RUST: &str = r#"use exact_app::{refresher, Error};
use std::cell::OnceCell;
use std::sync::{atomic::{AtomicU64, Ordering::SeqCst}, mpsc, Arc};

exact_app::export!(Feed: latest);

#[derive(Default)]
struct Feed {
    latest: Arc<AtomicU64>,
    read: OnceCell<mpsc::Sender<()>>,
}

impl Feed {
    async fn latest(&self) -> Result<f64, Error> {
        let read = self.read.get_or_init(|| {
            let (read, reads) = mpsc::channel();
            let (latest, wake) = (self.latest.clone(), refresher());
            std::thread::spawn(move || {
                for (n, ()) in (1..=5).zip(reads) {
                    latest.store(n, SeqCst);
                    wake.refresh("latest");
                }
            });
            read
        });
        let value = self.latest.load(SeqCst);
        let _ = read.send(());
        Ok(value as f64)
    }
}
"#;

#[test]
fn a_stream_from_a_thread_reaches_the_view() {
    let scratch = support::Scratch::new("streaming");
    let app = &scratch.0;
    std::fs::write(
        app.join("app.contract"),
        "component App:\n  resource latest = latest() as shape number\n  view:\n    text latest.toString() testId=\"latest\"\n",
    )
    .unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"Feed","app":{"id":"com.example.feed","name":"Feed"}}"#,
    )
    .unwrap();
    std::fs::write(app.join("app.rs"), RUST).unwrap();
    let tests = parse(
        app,
        "test \"the last value\":\n  clock until state latest == 5 within 30000\n  expect text \"latest\" == \"5\"\n",
        CompileMode::Authored,
    )
    .unwrap();
    let failed = run(
        app,
        exact_session::built_carrier(),
        &tests[0],
        CompileMode::Authored,
        |_, result| Ok((result.unknown, result.assertions, result.failures)),
    );
    assert_eq!(failed.unwrap().0, (None, vec![], vec![]));
}

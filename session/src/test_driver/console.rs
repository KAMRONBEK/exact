//! What `app.ts` wrote to its console in one hostless test.
use super::secrets::Secrets;
use exact_js_ibex::ConsoleSink;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The most that a report shows, in bytes.
const LIMIT: usize = 64 * 1024;

/// The newest lines, from every function and across reloads. They go back twice as far as a
/// report, so that a secret is found whose first part comes before the lines of the report.
#[derive(Clone, Default)]
pub(crate) struct Console(Arc<Mutex<Lines>>);

#[derive(Default)]
struct Lines {
    kept: VecDeque<String>,
    bytes: usize,
    dropped: bool,
}

impl Lines {
    fn push(&mut self, line: &str, limit: usize) {
        self.bytes += line.len();
        self.kept.push_back(line.into());
        while self.bytes > limit {
            let oldest = self.kept.pop_front();
            self.bytes -= oldest.expect("the kept lines hold the bytes").len();
            self.dropped = true;
        }
    }
}

impl Console {
    pub fn sink(&self) -> ConsoleSink {
        let lines = self.0.clone();
        Arc::new(move |line| lines.lock().unwrap().push(line, 2 * LIMIT))
    }

    /// The lines for a report, which must show none of the secrets of the test.
    pub fn report(&self, secrets: &Secrets) -> Vec<String> {
        let heard = self.0.lock().unwrap();
        // The note in place of a line can be longer than the line.
        let mut shown = Lines {
            dropped: heard.dropped,
            ..Lines::default()
        };
        let lines: Vec<_> = heard.kept.iter().collect();
        let mut left = heard.bytes;
        for (line, withheld) in lines.iter().zip(secrets.withhold(&lines)) {
            if left <= LIMIT {
                shown.push(&withheld, LIMIT);
            } else {
                shown.dropped = true;
            }
            left -= line.len();
        }
        let dropped = shown
            .dropped
            .then(|| "[earlier console lines left out]".into());
        dropped.into_iter().chain(shown.kept).collect()
    }
}

#[test]
fn a_console_keeps_its_newest_lines_within_the_limit() {
    let console = Console::default();
    let hear = console.sink();
    for n in 0..3 {
        hear(&format!("{n}{}", "x".repeat(LIMIT / 2 - 1)));
    }
    let report = console.report(&Secrets::default());
    let starts: Vec<_> = report.iter().map(|line| &line[..1]).collect();
    assert_eq!(starts, ["[", "1", "2"]);

    let (console, mut secrets) = (Console::default(), Secrets::default());
    secrets.hide("token", "12345678");
    let hear = console.sink();
    (0..LIMIT / 8).for_each(|_| hear("12345678"));
    let report = console.report(&secrets);
    assert_eq!(report[0], "[earlier console lines left out]");
    assert!(report[1].contains("`token`"), "{}", report[1]);
    assert_eq!(
        report[1..].concat().len(),
        LIMIT / report[1].len() * report[1].len()
    );

    // The first half of the secret is older than the lines of the report.
    let (console, mut secrets) = (Console::default(), Secrets::default());
    secrets.hide("token", "12345678");
    let hear = console.sink();
    let pad = "x".repeat(200);
    hear(&format!("{pad}1234"));
    hear(&format!("5678{pad}"));
    hear(&"x".repeat(LIMIT - 300));
    let report = console.report(&secrets);
    assert!(report[1].contains("`token`"), "{}", report[1]);
}

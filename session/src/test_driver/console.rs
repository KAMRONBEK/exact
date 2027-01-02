//! What `app.ts` wrote to its console in one hostless test.
use super::{secrets::Secrets, Faults};
use exact_js_ibex::ConsoleSink;
use std::collections::VecDeque;
use std::sync::Arc;

const LIMIT: usize = 64 * 1024;

/// The newest lines of one test, across calls and reloads.
#[derive(Default)]
pub(crate) struct Console {
    kept: VecDeque<String>,
    bytes: usize,
    dropped: bool,
}

impl Faults {
    pub fn console_sink(&self) -> ConsoleSink {
        let faults = self.clone();
        Arc::new(move |line| {
            let mut table = faults.lock();
            let line = checked(line, &table.secrets);
            table.console.push(line);
        })
    }
}

fn checked(line: &str, secrets: &Secrets) -> String {
    match secrets.disclosure.console_secret(line) {
        Some(name) => {
            format!("[left out: a console line that holds part of the kept secret `{name}`]")
        }
        None => line.into(),
    }
}

impl Console {
    fn push(&mut self, line: String) {
        self.bytes += line.len();
        self.kept.push_back(line);
        while self.bytes > LIMIT {
            let oldest = self.kept.pop_front();
            self.bytes -= oldest.expect("the kept lines hold the bytes").len();
            self.dropped = true;
        }
    }
}

impl crate::test_faults::Table {
    pub fn console_report(&self) -> Vec<String> {
        // A later write can name an earlier line's value. Its replacement can be longer.
        let mut shown = Console {
            dropped: self.console.dropped,
            ..Console::default()
        };
        for line in &self.console.kept {
            shown.push(checked(line, &self.secrets));
        }
        let dropped = shown
            .dropped
            .then(|| "[earlier console lines left out]".into());
        dropped.into_iter().chain(shown.kept).collect()
    }
}

#[test]
fn a_console_keeps_its_newest_lines_within_the_limit() {
    let faults = Faults::default();
    let hear = faults.console_sink();
    for n in 0..3 {
        hear(&format!("{n}{}", "x".repeat(LIMIT / 2 - 1)));
    }
    let lines = faults.lock().console_report();
    let starts: Vec<_> = lines.iter().map(|line| &line[..1]).collect();
    assert_eq!(starts, ["[", "1", "2"]);

    let faults = Faults::default();
    let hear = faults.console_sink();
    (0..LIMIT / 8).for_each(|_| hear("12345678"));
    faults.lock().secrets.seed("token", "12345678");
    let lines = faults.lock().console_report();
    assert_eq!(lines[0], "[earlier console lines left out]");
    assert!(lines[1].contains("`token`"), "{}", lines[1]);
    assert_eq!(
        lines[1..].concat().len(),
        LIMIT / lines[1].len() * lines[1].len()
    );

    let faults = Faults::default();
    faults.lock().secrets.seed("token", "       a");
    let hear = faults.console_sink();
    hear("a harmless line");
    let large = format!("{}       a", "x".repeat(34000));
    for _ in 0..4 {
        hear(&large);
    }
    let lines = faults.lock().console_report();
    assert_eq!(lines[0], "a harmless line");
    assert_eq!(lines.len(), 5);
    assert!(lines[1..].iter().all(|line| line.contains("`token`")));
}

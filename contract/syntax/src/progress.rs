//! Progress of a compile on standard error with `EXACT_FRAMING_CENSUS=progress` (LLP 1243.002 D4).
//!
//! A page whose calls multiply can exhaust memory before the framing census has a plan to
//! describe. These records are written as the work happens, so the last one names what was
//! running when the compile stopped. Each counts one expansion, which a later pass can discard.

use std::fmt::Write as _;
use std::io::Write as _;
use std::time::Instant;

/// How many sites an expansion has at its first count. Each later count waits for twice as many.
pub(crate) const FIRST_COUNT: usize = 1_024;

/// How many components and fills a count names.
pub(crate) const NAMED: usize = 5;

/// The environment variable that asks for a report.
const VARIABLE: &str = "EXACT_FRAMING_CENSUS";

/// The name of the thread that compiles the program for one target while another compiles the
/// whole one. Its records carry this name, since those of both programs mix.
pub const SELECTED: &str = "selected";

/// Ask for a report, as `--progress` does. Call it before the compile starts a thread.
pub fn ask() {
    std::env::set_var(VARIABLE, "progress");
}

/// Whether this compile reports its progress.
pub fn asked() -> bool {
    std::env::var_os(VARIABLE).is_some_and(|v| v == "progress")
}

/// A phase that runs. When it goes out of scope, by an error too, a record gives its time.
#[must_use = "a phase ends when this is dropped"]
pub struct Phase(Option<(&'static str, Instant)>);

/// Report that the phase `name` begins. `counts` is not called when nobody asked.
pub fn phase<const N: usize>(
    name: &'static str,
    counts: impl FnOnce() -> [(&'static str, usize); N],
) -> Phase {
    phase_for(false, name, counts)
}

/// A caller sharing the process can request a phase without changing the environment.
pub fn phase_for<const N: usize>(
    requested: bool,
    name: &'static str,
    counts: impl FnOnce() -> [(&'static str, usize); N],
) -> Phase {
    Phase((requested || asked()).then(|| {
        record("phase", name, &counts(), "");
        (name, Instant::now())
    }))
}

impl Phase {
    /// End the phase with what it counted. `counts` is not called when nobody asked.
    pub fn end<const N: usize>(mut self, counts: impl FnOnce() -> [(&'static str, usize); N]) {
        if let Some(running) = self.0.take() {
            let ms = elapsed(running.1);
            write_end(running.0, ms, &counts());
        }
    }
}

impl Drop for Phase {
    fn drop(&mut self) {
        if let Some((name, began)) = self.0.take() {
            write_end(name, elapsed(began), &[]);
        }
    }
}

fn elapsed(began: Instant) -> usize {
    began.elapsed().as_millis() as usize
}

fn write_end(name: &str, ms: usize, counts: &[(&str, usize)]) {
    record("ended", name, &[&[("ms", ms)], counts].concat(), "");
}

/// Write the record of an event. `rest` holds further JSON fields, each after a comma.
pub(crate) fn record(event: &str, name: &str, counts: &[(&str, usize)], rest: &str) {
    let mut fields = format!("\"{event}\":\"{name}\"");
    for (count, value) in counts {
        let _ = write!(fields, ",\"{count}\":{value}");
    }
    fields.push_str(rest);
    write(&fields);
}

/// Write one line with the JSON fields `fields`, the program that they belong to and the memory
/// that the process holds. A closed standard error does not stop the compile.
pub fn write(fields: &str) {
    let mut line = format!("EXACT_FRAMING_PROGRESS {{\"provisional\":true,{fields}");
    if std::thread::current().name() == Some(SELECTED) {
        let _ = write!(line, ",\"program\":\"{SELECTED}\"");
    }
    if let Some((rss, peak)) = resident_kib() {
        let _ = write!(line, ",\"rss_mib\":{}", rss / 1024);
        if let Some(peak) = peak {
            let _ = write!(line, ",\"peak_rss_mib\":{}", peak.max(rss) / 1024);
        }
    }
    line.push_str("}\n");
    let _ = std::io::stderr().write_all(line.as_bytes());
}

/// Current and peak resident memory of this process, where available.
fn resident_kib() -> Option<(u64, Option<u64>)> {
    let first = |text: &str| text.split_whitespace().next()?.parse().ok();
    if cfg!(target_os = "linux") {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let read = |key: &str| status.lines().find_map(|l| first(l.strip_prefix(key)?));
        Some((read("VmRSS:")?, read("VmHWM:")))
    } else if cfg!(unix) {
        let pid = std::process::id().to_string();
        let ps = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &pid])
            .output();
        let rss = first(&String::from_utf8(ps.ok()?.stdout).ok()?)?;
        #[cfg(target_os = "macos")]
        let peak = {
            use nix::sys::resource::{getrusage, UsageWho};
            // Darwin reports ru_maxrss in bytes.
            getrusage(UsageWho::RUSAGE_SELF)
                .ok()
                .map(|usage| usage.max_rss() as u64 / 1024)
        };
        #[cfg(not(target_os = "macos"))]
        let peak = None;
        Some((rss, peak))
    } else {
        None
    }
}

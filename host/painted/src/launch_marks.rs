//! Startup timestamps for the display path (a headless run reports none).
//!
//! On Linux and Android, marks are seconds on `CLOCK_BOOTTIME`, the clock `/proc/self/stat`
//! counts the process start in (ticks of 1/`CLK_TCK`, usually 10 ms).
//! A suspend during startup therefore counts toward the numbers.
//! DRM flip timestamps are `CLOCK_MONOTONIC` and are converted on read.

#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(unix)]
pub(crate) fn clock(id: libc::clockid_t) -> f64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes the timespec it is given.
    #[allow(unsafe_code)]
    unsafe {
        libc::clock_gettime(id, &mut t);
    }
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// Seconds on `CLOCK_BOOTTIME` on Linux and Android, `CLOCK_MONOTONIC` on other Unix hosts,
/// or a process-local `Instant` origin on non-Unix hosts.
pub fn boottime() -> f64 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        clock(libc::CLOCK_BOOTTIME)
    }
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
    {
        clock(libc::CLOCK_MONOTONIC)
    }
    #[cfg(not(unix))]
    {
        use std::{sync::OnceLock, time::Instant};
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
}

/// Converts a `CLOCK_MONOTONIC` instant, such as a DRM flip's, to BOOTTIME seconds.
#[cfg(target_os = "linux")]
fn monotonic_to_boottime(t: Duration) -> f64 {
    t.as_secs_f64() + (boottime() - clock(libc::CLOCK_MONOTONIC))
}

/// The process start in seconds since boot, and the tick length in ms.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn process_start() -> Option<(f64, f64)> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // Field 22 (starttime). Count from the last ')' since the command name may contain spaces.
    let after = &stat[stat.rfind(')')? + 2..];
    let ticks: f64 = after.split(' ').nth(19)?.parse().ok()?;
    // SAFETY: sysconf reads a constant.
    #[allow(unsafe_code)]
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    (hz > 0.0).then(|| (ticks / hz, 1000.0 / hz))
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn process_start() -> Option<(f64, f64)> {
    None
}

/// The runner's outstanding work as `kind:name` items, named as on the Apple host.
pub fn items(o: &exact_runner::runner::outstanding::Outstanding) -> Vec<String> {
    let mut out = Vec::new();
    for (key, list) in [
        ("requests", &o.requests),
        ("streams", &o.streams),
        ("awaiting", &o.awaiting),
        ("oneShots", &o.one_shots),
        ("busy", &o.busy),
    ] {
        out.extend(list.iter().map(|n| format!("{key}:{n}")));
    }
    if !o.data_ready {
        out.push("activation".into());
    }
    out
}

/// One launch's marks, from process start to time to interactive (TTI).
#[derive(Default)]
pub struct LaunchMarks {
    process: Option<f64>,
    resolution_ms: f64,
    launch_end: Option<f64>,
    commit: Option<f64>,
    present: Option<f64>,
    activated: Option<f64>,
    interactive: Option<f64>,
    outcome: Option<&'static str>,
    /// A frame was submitted since the screen was last presented.
    changed: bool,
    /// The last presented frame was ready when painted, at this time.
    #[cfg(any(target_os = "linux", target_os = "android", test))]
    ready_at: Option<f64>,
    trace: Vec<String>,
    reported: bool,
    /// When [`Self::take_done`] first answered true.
    reported_at: Option<f64>,
}

impl LaunchMarks {
    /// Reads the process start from the kernel.
    pub fn new() -> Self {
        let (process, resolution_ms) = process_start().map_or((None, 0.0), |(p, r)| (Some(p), r));
        LaunchMarks {
            process,
            resolution_ms,
            ..Default::default()
        }
    }

    /// Marks launch end: the display is open and Exact is about to build its first tree.
    pub fn launch_end(&mut self) {
        self.launch_end.get_or_insert_with(boottime);
    }

    /// A frame went to the display. The first frame uses a synchronous
    /// modeset, so it is on screen when submit returns.
    pub fn submitted(&mut self, first: bool) {
        let now = boottime();
        if first && self.present.is_none() {
            self.commit = Some(now);
            self.present = Some(now);
        } else {
            self.changed = true;
        }
    }

    /// A reader recorded a frame whose presentation will be acknowledged separately.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn recorded(&mut self) {
        self.commit.get_or_insert_with(boottime);
        self.changed = true;
    }

    /// A frame reached the screen at `at`, on [`boottime`]'s clock. `ready` is
    /// the frame's readiness; `pending` means a newer frame still awaits presentation.
    #[cfg(any(target_os = "linux", target_os = "android", test))]
    pub(crate) fn presented(&mut self, at: f64, ready: bool, pending: bool) {
        self.present.get_or_insert(at);
        self.changed = pending;
        self.expire(boottime());
        self.ready_at = ready.then_some(at);
    }

    /// After the runner heard a presentation: TTI is the presented frame's
    /// time if it was ready and nothing is outstanding now. A frame's
    /// readiness is read when it is painted, before the runner hears that
    /// it, or an earlier frame, was presented; work that starts then (a
    /// task on `page.presented`) holds TTI, as on Apple.
    #[cfg(any(target_os = "linux", target_os = "android", test))]
    pub(crate) fn settle_presented(&mut self, outstanding: &[String]) {
        let Some(at) = self.ready_at.take() else {
            return;
        };
        if self.outcome.is_none() && outstanding.is_empty() && self.activated.is_some() {
            self.interactive = Some(at);
            self.outcome = Some("settled");
        }
    }

    /// A flip completed at `at` (`CLOCK_MONOTONIC`). If nothing is outstanding
    /// once the runner heard the present, and the data module is active, TTI
    /// is this flip's time.
    #[cfg(target_os = "linux")]
    pub fn flipped(&mut self, at: Duration, outstanding: &[String]) {
        self.presented(monotonic_to_boottime(at), outstanding.is_empty(), false);
        self.settle_presented(outstanding);
    }

    /// The data module is active.
    pub fn activated(&mut self) {
        self.activated.get_or_insert_with(boottime);
    }

    /// The end of a loop turn, with the outstanding work. TTI settles here when
    /// nothing is outstanding and no submitted frame awaits its flip.
    pub fn turn(&mut self, outstanding: &[String]) {
        self.expire(boottime());
        let (None, Some(present)) = (self.outcome, self.present) else {
            return;
        };
        let line = outstanding.join(", ");
        if self.trace.len() < 32
            && self
                .trace
                .last()
                .is_none_or(|l| !l.ends_with(&format!("[{line}]")))
        {
            let at = self.process.map_or(0.0, |p| (boottime() - p) * 1000.0);
            self.trace.push(format!("{at:.1} [{line}]"));
        }
        if outstanding.is_empty() && self.activated.is_some() && !self.changed {
            self.interactive = Some(boottime().max(present));
            self.outcome = Some("settled");
        }
    }

    fn expire(&mut self, now: f64) {
        if self.outcome.is_none()
            && self.present.is_some()
            && self.launch_end.is_some_and(|start| now - start >= 30.0)
        {
            self.outcome = Some("timeout");
        }
    }

    /// Wake the display loop at the startup deadline even when no input arrives.
    pub fn timeout_ms(&self) -> Option<i32> {
        if self.done() || self.present.is_none() {
            return None;
        }
        self.launch_end
            .map(|start| ((start + 30.0 - boottime()).max(0.0) * 1000.0).ceil() as i32)
    }

    /// Whether TTI is decided.
    pub fn done(&self) -> bool {
        self.outcome.is_some()
    }

    /// True once, the first time this is asked after TTI was decided.
    pub fn take_done(&mut self) -> bool {
        let fresh = self.outcome.is_some() && !self.reported;
        self.reported |= fresh;
        if fresh {
            self.reported_at = Some(boottime());
        }
        fresh
    }

    /// Publish settled or timed-out startup once, from a turn or a presentation callback.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn record_done(&mut self) {
        if self.take_done() {
            crate::journal::record("startup", self.report());
        }
    }

    /// The journal's `startup` fields, shaped like ExactKit's `report()`.
    /// Metrics are in seconds: cold launch from process start, TTR and TTI from
    /// launch end. The raw report is cold; the exporter can classify it as warm.
    /// Marks are ms from process start.
    pub fn report(&self) -> serde_json::Map<String, serde_json::Value> {
        use serde_json::{json, Map, Value};
        let mut metrics = Map::new();
        let mut metric = |name: &str, a: Option<f64>, b: Option<f64>| {
            if let Some((a, b)) = a.zip(b) {
                metrics.insert(name.into(), json!(a - b));
            }
        };
        metric("coldLaunchTime", self.launch_end, self.process);
        metric("timeToFirstRender", self.present, self.launch_end);
        metric("timeToInteractive", self.interactive, self.launch_end);
        let mut marks = Map::new();
        if let Some(p) = self.process {
            for (name, at) in [
                ("process", self.process),
                // Linux has one launch-end mark. It fills both Apple mark names.
                ("didFinishLaunching", self.launch_end),
                ("boot", self.launch_end),
                ("commit", self.commit),
                ("present", self.present),
                ("activated", self.activated),
                ("interactive", self.interactive),
                // When it was first taken, so a reader can place each mark in wall time.
                ("reported", self.reported_at),
            ] {
                if let Some(at) = at {
                    marks.insert(name.into(), json!(((at - p) * 10_000.0).round() / 10.0));
                }
            }
        }
        let mut out = Map::new();
        out.insert("metrics".into(), Value::Object(metrics));
        out.insert("marks".into(), Value::Object(marks));
        out.insert("launchType".into(), "cold".into());
        out.insert("bootPath".into(), "display".into());
        out.insert("tti".into(), self.outcome.unwrap_or("pending").into());
        out.insert("trace".into(), json!(self.trace));
        out.insert("processResolutionMs".into(), json!(self.resolution_ms));
        out
    }

    /// A one-line summary for stderr, in ms.
    pub fn line(&self) -> String {
        let ms = |a: Option<f64>, b: Option<f64>| {
            a.zip(b)
                .map(|(a, b)| format!("{:.1}", (a - b) * 1000.0))
                .unwrap_or("?".into())
        };
        format!(
            "{} launchTime {} ms; timeToFirstRender {} ms; timeToInteractive {} ms; process resolution {:.0} ms; ledger {}",
            self.outcome.unwrap_or("pending"),
            ms(self.launch_end, self.process),
            ms(self.present, self.launch_end),
            ms(self.interactive, self.launch_end),
            self.resolution_ms,
            self.trace.join(" → ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_marks_share_a_monotonic_clock_on_every_host() {
        let before = boottime();
        let mut marks = LaunchMarks::new();
        marks.launch_end();
        marks.submitted(true);
        marks.activated();
        marks.turn(&[]);
        let after = boottime();

        let mut previous = before;
        for at in [
            marks.launch_end,
            marks.commit,
            marks.present,
            marks.activated,
            marks.interactive,
            Some(after),
        ] {
            let at = at.unwrap();
            assert!(at.is_finite() && at >= previous);
            previous = at;
        }
        assert_eq!(marks.report()["tti"], "settled");
        assert!(marks.take_done());
        assert!(
            marks.reported_at >= marks.interactive,
            "`reported` is when TTI was taken"
        );
        assert!(!marks.take_done());
        assert_eq!(marks.timeout_ms(), None);

        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            assert_eq!(process_start(), None);
            let report = marks.report();
            assert!(report["marks"].as_object().unwrap().is_empty());
            assert!(report["metrics"].get("coldLaunchTime").is_none());
            assert!(report["metrics"]["timeToFirstRender"].is_number());
            assert!(report["metrics"]["timeToInteractive"].is_number());
        }
    }

    #[test]
    fn pending_activation_and_resources_end_at_the_startup_deadline() {
        let start = boottime() - 31.0;
        let mut marks = LaunchMarks {
            launch_end: Some(start),
            present: Some(start + 0.1),
            ..Default::default()
        };
        assert_eq!(marks.timeout_ms(), Some(0));
        marks.turn(&["requests:forecast".into()]);
        assert!(marks.take_done());
        assert!(!marks.take_done());
        assert_eq!(marks.report()["tti"], "timeout");
        assert!(marks.report()["metrics"].get("timeToInteractive").is_none());
        assert_eq!(marks.timeout_ms(), None);
    }

    #[test]
    fn a_recorded_frame_waits_for_presentation_and_activation() {
        let mut marks = LaunchMarks::new();
        marks.launch_end();
        marks.recorded();
        marks.turn(&[]);
        assert!(!marks.done());
        assert!(marks.report()["metrics"].get("timeToFirstRender").is_none());
        let present = boottime();
        marks.presented(present, false, false);
        assert!(!marks.done(), "the data module has not activated");
        marks.activated();
        marks.recorded();
        marks.turn(&[]);
        assert!(!marks.done(), "activation's frame has not been presented");
        marks.presented(boottime(), false, false);
        assert!(!marks.done(), "a request still holds TTI");
        marks.turn(&[]);
        assert!(marks.take_done());
        assert!(!marks.take_done());
        assert_eq!(marks.present, Some(present));
        assert!(marks.report()["metrics"]["timeToInteractive"].is_number());
    }

    #[test]
    fn work_started_by_a_presentation_holds_tti() {
        let mut marks = LaunchMarks::new();
        marks.launch_end();
        marks.activated();
        let (first, second) = (boottime(), boottime());
        // Both frames were ready when painted; the first one's presentation
        // starts a timer before the second is presented.
        marks.presented(first, true, true);
        marks.settle_presented(&["oneShots:fadeSplash".into()]);
        marks.presented(second, true, false);
        marks.settle_presented(&["oneShots:fadeSplash".into()]);
        assert!(!marks.done(), "the timer holds TTI");
        marks.turn(&[]);
        assert!(marks.take_done());
        assert!(marks.interactive > Some(second));
    }

    #[test]
    fn a_quiet_app_settles_at_its_first_presented_frame() {
        let mut marks = LaunchMarks::new();
        marks.launch_end();
        marks.activated();
        let present = boottime();
        marks.presented(present, true, false);
        marks.settle_presented(&[]);
        assert!(marks.take_done());
        assert_eq!(marks.interactive, Some(present));
    }
}

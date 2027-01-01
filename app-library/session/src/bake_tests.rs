use super::*;
use exact_app::__private::{exports, library, Answering, App, RawTable, Value as AppValue};
use exact_app::{http, Error};
use std::cell::Cell;
use std::rc::Rc;

fn test_library<A: App + 'static>(names: &'static [&'static str]) -> Library {
    let raw = Box::leak(Box::new(library::<A>(exports(names), &[])));
    unsafe { Library::new(raw) }.unwrap()
}

#[test]
fn pure_sources_pass_and_http_even_when_caught_is_refused() {
    #[derive(Default)]
    struct TestApp;
    impl App for TestApp {
        fn call(
            self: Rc<Self>,
            source: &str,
            args: Vec<AppValue>,
            _tables: Vec<RawTable>,
        ) -> Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "pure" => {
                        let s = args
                            .first()
                            .and_then(|v| match v {
                                AppValue::Text(t) => Some(t.as_str()),
                                _ => None,
                            })
                            .unwrap_or("");
                        Ok(AppValue::Text(format!("hello {s}")).into())
                    }
                    "fetches" => {
                        let reply = http::get("https://example.test/api").send().await?;
                        Ok(AppValue::Number(f64::from(reply.status)).into())
                    }
                    "caughtFetch" => {
                        // Even catching the HTTP error must not silently fix a fallback value.
                        let _ = http::get("https://example.test/hidden").send().await;
                        Ok(AppValue::Text("silent fallback".into()).into())
                    }
                    _ => Err(Error::code("E_UNKNOWN", "unknown")),
                }
            })
        }
    }

    let plan = Plan::default();
    let lib = test_library::<TestApp>(&["pure", "fetches", "caughtFetch"]);

    let mut eval = Evaluator::from_library(lib.clone(), &plan);
    let val = eval.evaluate("pure", &[Value::str("world")]).unwrap();
    assert_eq!(val, Value::str("hello world"));
    eval.finish().unwrap();

    let mut eval = Evaluator::from_library(lib.clone(), &plan);
    let err = eval.evaluate("fetches", &[]).unwrap_err();
    assert!(
        matches!(err, BakeError::SendRequest { ref source, ref request }
            if source == "fetches" && request.contains("https://example.test/api")),
        "{err:?}"
    );

    let mut eval = Evaluator::from_library(lib, &plan);
    let err = eval.evaluate("caughtFetch", &[]).unwrap_err();
    assert!(
        matches!(err, BakeError::SendRequest { ref source, ref request }
            if source == "caughtFetch" && request.contains("https://example.test/hidden")),
        "{err:?}"
    );
}

#[test]
fn single_call_and_cross_call_state_are_refused() {
    #[derive(Default)]
    struct StatefulApp {
        hits: Cell<u32>,
        touched: Cell<bool>,
    }
    impl App for StatefulApp {
        fn call(
            self: Rc<Self>,
            source: &str,
            _args: Vec<AppValue>,
            _tables: Vec<RawTable>,
        ) -> Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "counter" => {
                        let next = self.hits.get() + 1;
                        self.hits.set(next);
                        Ok(AppValue::Number(f64::from(next)).into())
                    }
                    "reader" => Ok(AppValue::Bool(self.touched.get()).into()),
                    "mutator" => {
                        self.touched.set(true);
                        Ok(AppValue::Bool(true).into())
                    }
                    _ => Err(Error::code("E_UNKNOWN", "unknown")),
                }
            })
        }
    }

    let plan = Plan::default();
    let lib = test_library::<StatefulApp>(&["counter", "reader", "mutator"]);

    // Single-call stateful source is caught immediately on replay.
    let mut eval = Evaluator::from_library(lib.clone(), &plan);
    let err = eval.evaluate("counter", &[]).unwrap_err();
    assert_eq!(
        err,
        BakeError::Stateful {
            source: "counter".into()
        }
    );

    // A stateful source evaluated after pure sources is still caught.
    let mut eval = Evaluator::from_library(lib.clone(), &plan);
    assert_eq!(eval.evaluate("reader", &[]).unwrap(), Value::Bool(false));
    assert_eq!(eval.evaluate("reader", &[]).unwrap(), Value::Bool(false));
    let err = eval.evaluate("counter", &[]).unwrap_err();
    assert_eq!(
        err,
        BakeError::Stateful {
            source: "counter".into()
        }
    );

    // Cross-call mutation (`mutator` alters `reader` on a retained opening) is caught on replay.
    let mut eval = Evaluator::from_library(lib, &plan);
    assert_eq!(eval.evaluate("reader", &[]).unwrap(), Value::Bool(false));
    let err = eval.evaluate("mutator", &[]).unwrap_err();
    assert_eq!(
        err,
        BakeError::Stateful {
            source: "reader".into()
        }
    );
}

#[test]
fn clock_scanner_catches_real_clock_reads_and_ignores_comments_and_strings() {
    let clean_rust = r##"
        // SystemTime::now() and Instant::now() in a comment are ignored.
        /* nested /* std::time::SystemTime */ comment */
        fn label() -> &'static str { "SystemTime::now() Instant::now()" }
        fn raw() -> &'static str { r#"std::time::Instant::now()"# }
        struct Clock { time: f64 }
    "##;
    assert_eq!(find_clock_symbol("rust", clean_rust), None);

    assert_eq!(
        find_clock_symbol("rust", "fn t() { let _ = SystemTime::now(); }"),
        Some("SystemTime::now")
    );
    assert_eq!(
        find_clock_symbol(
            "rust",
            "use std::time::SystemTime as C; fn t() { C::now(); }"
        ),
        Some("std::time::SystemTime")
    );
    assert_eq!(
        find_clock_symbol("rust", "use std::time::{Duration, Instant}; fn t() {}"),
        Some("std::time::Instant")
    );
    assert_eq!(
        find_clock_symbol("c", "/* time(NULL) */ const char *s = \"gettimeofday(\";"),
        None
    );
    assert_eq!(
        find_clock_symbol("c", "long t() { return (long)time(0); }"),
        Some("time")
    );
    assert_eq!(
        find_clock_symbol("swift", "// Date()\nlet s = \"ContinuousClock\""),
        None
    );
    assert_eq!(
        find_clock_symbol("swift", "func f() -> Date { Date() }"),
        Some("Date")
    );
    for clock in [
        "System.currentTimeMillis()",
        "System.nanoTime()",
        "Clock.System.now()",
        "Instant.now()",
        "TimeSource.Monotonic.markNow()",
    ] {
        assert!(find_clock_symbol("kotlin", clock).is_some(), "{clock}");
    }
    assert_eq!(
        find_clock_symbol(
            "kotlin",
            r#"/* /* clock */ System.nanoTime() */ "Clock.System.now()""#
        ),
        None
    );
}

#[test]
fn clock_reads_in_templates_and_after_multiline_strings() {
    let mut missed = Vec::new();
    for (language, lines) in [
        (
            "kotlin",
            &[
                r#""day ${Clock.System.now().epochSeconds / 86400}""#,
                r#""""quoted " ${run { "now ${System.nanoTime()}" }}""""#,
                r#""""odd " quote""" + LocalDate.now()"#,
                r#""""ends in \""" + System.nanoTime()"#,
                "java.time.LocalDate.now()",
                "LocalDateTime.now()",
                "java.util.Date()",
                "GregorianCalendar()",
                r#""""ends in a quote"""" + System.nanoTime()"#,
                "Calendar.getInstance()",
                "val clock = Clock.System",
                "fun today(c: Clock = Clock.System)",
                "Clock.System.todayIn(zone)",
                "val t = TimeSource.Monotonic",
                "measureTime {}",
                "ExactInstant.now()",
                "nowMs()",
            ][..],
        ),
        (
            "swift",
            &[
                r#""year \(Calendar.current.component(.year, from: Date()))""#,
                r#""""odd " quote""" + Date().description"#,
                r##"#"time \#(Date.now)"#"##,
                "let d: Date = .now",
                "Date.now",
                "Date(timeIntervalSinceNow: 1)",
                "time(nil)",
                "DispatchTime.now()",
                "return .now",
                "mach_absolute_time()",
                "ProcessInfo.processInfo.systemUptime",
                "nowMs()",
                "ExactInstant.now()",
            ][..],
        ),
        ("rust", &["now_ms()", "libc::time(ptr)", "Utc::now()"][..]),
        (
            "c",
            &[
                "exact_clock(rt)",
                "clock()",
                "return time(NULL);",
                "mach_absolute_time()",
            ][..],
        ),
        (
            "cpp",
            &["exact::Instant::now()", "exact::now_ms()", "std::clock()"][..],
        ),
        (
            "zig",
            &[
                "exact.nowMs(rt)",
                "exact.monoNs(rt)",
                "std.posix.gettimeofday()",
                "const s =\n\\\\ an odd \"\n; exact.nowMs(rt)",
            ][..],
        ),
        ("laser", &["clock_now_ms(rt)", "clock_mono_ns(rt)"][..]),
        (
            "blood",
            &["exact.clock_now_ms(rt)", "exact.clock_mono_ns(rt)"][..],
        ),
    ] {
        for line in lines {
            if find_clock_symbol(language, line).is_none() {
                missed.push((language, line));
            }
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn fixed_dates_and_literal_clock_names_are_not_reads() {
    for (language, line) in [
        ("swift", "Date(timeIntervalSince1970: 0)"),
        ("swift", r#""""odd " Date()""""#),
        ("swift", r#""escaped \\(Date())""#),
        ("kotlin", r#""escaped \${LocalDate.now()}""#),
        ("kotlin", r#""""literal " System.nanoTime()\""""#),
        ("kotlin", "java.util.Date(0)"),
        // Names of the app's own.
        ("rust", "fn time(minutes: u32) -> String { stamp.time() }"),
        ("rust", "let time = |id| label(id); time(3)"),
        ("rust", "fn clock(seconds: u32) {}"),
        (
            "swift",
            "func time(_ minutes: Int) -> String { clock(minutes) }",
        ),
        ("swift", "row.clock(at: 3)"),
        ("swift", "args.now + 60"),
        ("swift", "rows[0].now + state.now"),
        (
            "c",
            "static int clock(int seconds) { return row->time(seconds); }",
        ),
        ("cpp", "auto label = stamp.time();"),
        ("laser", "fn clock(seconds: u32):"),
        ("kotlin", "class Monotonic"),
    ] {
        assert_eq!(find_clock_symbol(language, line), None, "{line}");
    }
}

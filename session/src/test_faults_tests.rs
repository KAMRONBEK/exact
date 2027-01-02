use super::*;
use exact_engine_api::FailureKind;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Counts {
    armed: usize,
    lookups: usize,
    pub seed: bool,
}

impl Counts {
    pub fn arm(&mut self) {
        self.armed += 1;
    }

    pub fn lookup(&mut self) {
        self.lookups += 1;
    }
}

fn work(name: &str) -> Work<CapabilityInfo> {
    Work {
        capability: CapabilityInfo {
            session: 1,
            ticket: 1,
            generation: 1,
            owner: 0,
            kind: serde_json::from_str(r#""OneShot""#).unwrap(),
        },
        target: "item".into(),
        method: "GET".into(),
        url: name.into(),
        headers: vec![],
        body: vec![],
        forced: false,
        cacheable: false,
    }
}

fn check_law(lines: usize, calls: bool, seed: bool) -> Result<(), String> {
    let started = Instant::now();
    let mut table = Table::default();
    table.counts.seed = seed;
    for i in 0..lines {
        let kind = if calls {
            Failure::Call(CallFailureKind::Unavailable)
        } else {
            Failure::Fetch(FailureKind::Timeout)
        };
        assert!(table.arm(&kind.step(format!("source/{i}/"))));
    }
    let name = if calls { "source/0/" } else { "source/0/item" };
    let request = work(name);
    let release = if calls {
        Release::Call(name)
    } else {
        Release::Fetch(&request)
    };
    assert!(table.deliver(release, 1, |_, _| Ok(Some(work(name)))));
    assert!(!table.deliver(release, 1, |_, _| panic!("the counted failure ran out")));
    let Counts { armed, lookups, .. } = table.counts;
    let reading = format!(
        "calls={calls}, lines={lines}, armed={armed}, lookups={lookups}, releases=2, elapsed={:?}",
        started.elapsed()
    );
    println!("{reading}");
    if (armed, lookups) != (lines, 2) {
        return Err(reading);
    }
    Ok(())
}

#[test]
fn the_fault_table_writes_one_entry_per_line_and_looks_up_each_release_once() {
    for lines in [1, 64] {
        for calls in [false, true] {
            check_law(lines, calls, false).unwrap();
        }
    }
}

#[test]
fn seeded_an_extra_lookup_breaks_the_fault_table_law() {
    for lines in [1, 64] {
        for calls in [false, true] {
            assert!(check_law(lines, calls, true)
                .unwrap_err()
                .contains("lookups=4"));
        }
    }
}

#[test]
fn a_refused_delivery_leaves_the_count_and_the_longest_live_prefix_wins() {
    let mut table = Table::default();
    let short = Failure::Fetch(FailureKind::Status);
    let long = Failure::Fetch(FailureKind::Decode);
    let name = "https://fixture.example/a";
    assert!(table.arm(&short.step("https://fixture.example/".into())));
    assert!(table.arm(&long.step(name.into())));
    assert!(table.deliver(Release::Fetch(&work(name)), 1, |reply, _| {
        assert_eq!(reply, long.reply(name));
        Err("stale generation".into())
    }));
    assert_eq!(table.unmet().len(), 2);
    assert!(table.hits.is_empty());
    for kind in [long, short] {
        assert!(table.deliver(Release::Fetch(&work(name)), 1, |reply, _| {
            assert_eq!(reply, kind.reply(name));
            Ok(Some(work(name)))
        }));
    }
    assert!(table.unmet().is_empty());
    assert_eq!(table.hits.len(), 2);
}

#[test]
fn passing_a_fetch_clears_each_method_at_that_prefix() {
    let mut table = Table::default();
    let url = "/meals/1";
    for (prefix, method, status) in [
        ("/", None, 500),
        ("/meals", None, 201),
        ("/meals", Some("POST"), 422),
    ] {
        table.arm(&Step::AnswerFetch {
            prefix: prefix.into(),
            method: method.map(String::from),
            request: None,
            status,
            headers: vec![],
            body: String::new(),
            parts: None,
            span: Default::default(),
        });
    }
    let served = |table: &mut Table, method: &str, expected| {
        let mut request = work(url);
        request.method = method.into();
        assert!(table.deliver(Release::Fetch(&request), 1, |reply, _| {
            assert!(matches!(reply, Reply::Response {status, ..} if status == expected));
            Ok(Some(request.clone()))
        }));
    };
    served(&mut table, "POST", 422);
    served(&mut table, "GET", 201);
    table.arm(&Step::PassFetch {
        prefix: "/meals".into(),
        span: Default::default(),
    });
    served(&mut table, "POST", 500);
    served(&mut table, "GET", 500);
}

#[test]
fn a_test_can_name_each_clipboard_call() {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        (
            "app.json",
            include_str!("../../contract/cli/tests/fixtures/standard_modules/clipboard.json"),
        ),
        (
            "app.ts",
            include_str!("../../contract/cli/tests/fixtures/standard_modules/clipboard.ts"),
        ),
        (
            "app.contract",
            include_str!("../../contract/cli/tests/fixtures/standard_modules/clipboard.contract"),
        ),
    ] {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let plan = contract::compile_path(&dir.path().join("app.contract")).unwrap();
    for calls in [
        module_calls(&plan).collect::<BTreeSet<_>>(),
        browser_calls(&plan).collect(),
    ] {
        let calls: Vec<_> = calls.iter().collect();
        assert_eq!(
            calls,
            ["readText", "writeHtml", "writePng", "writeText", "writeUrl"]
        );
    }
}

/// Failed writes name values that the store never holds. They must not push out the one in use.
#[test]
fn the_report_looks_for_a_value_that_was_read_after_failed_writes() {
    use exact_service_secrets::SecretStore;
    let faults = Faults::default();
    faults.lock().secrets.seed("token", "value-in-use");
    let store = KeptSecrets(Some(faults.clone()));
    for n in 0..8 {
        let span = Span::default();
        faults.lock().secret_faults.insert("token".into(), span);
        let value = format!("refused-value-{n}");
        store.write("token", None, Some(&value)).unwrap_err();
    }
    let value = store.read("token").unwrap().unwrap();
    faults.console_sink()(&value);
    let lines = faults.lock().console_report();
    assert!(lines[0].contains("`token`"), "{lines:?}");
}

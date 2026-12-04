use super::*;

#[test]
fn method_specific_answers_share_a_prefix_and_survive_reload() {
    let f = Faults::default();
    let url = "https://goals.example.test/goal";
    for (method, text) in [
        (Some("GET"), "old"),
        (Some("PUT"), "saved"),
        (None, "fallback"),
    ] {
        f.answer_method(
            url,
            method,
            &serde_json::json!({"status":200,"headers":{},"body":text}),
        )
        .unwrap();
    }
    let f = Faults::parse(&f.spec()).unwrap();
    for (method, text) in [("GET", "old"), ("PUT", "saved"), ("POST", "fallback")] {
        let response = f.take_method(url, method, true).unwrap().unwrap();
        assert_eq!(response.body, text.as_bytes());
    }
    assert!(f.pass(url));
    assert!(f.take_method(url, "GET", true).is_none());
}

#[test]
fn failure_counts_survive_replacement_and_reload() {
    let f = Faults::default();
    let prefix = "https://api.test/";
    f.arm(prefix, None).unwrap();
    assert!(f.take(prefix));
    f.answer(
        prefix,
        &serde_json::json!({"status":200,"headers":{},"body":"ok"}),
    )
    .unwrap();
    assert!(f.take_response(prefix, true).is_some());
    let f = Faults::parse(&f.spec()).unwrap();
    {
        let table = f.table();
        assert_eq!((table[0].hits, table[0].failure_hits), (1, 1));
    }
    f.arm(prefix, None).unwrap();
    assert!(f.take(prefix));
    let f = Faults::parse(&f.spec()).unwrap();
    {
        let table = f.table();
        assert_eq!((table[0].hits, table[0].failure_hits), (1, 2));
    }
}

#[test]
fn a_fetch_failure_prefix_with_delimiters_survives_replacement_and_reload() {
    let plan = || contract::compile("component App\n  view\n    text \"feed\"\n").unwrap();
    for prefix in [
        "/feed\rcursor",
        "/feed\tsegment",
        "/feed\nsegment",
        "/feed\r\nsegment",
    ] {
        let runner = Runner::boot(
            plan(),
            (),
            exact_kernel::Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        runner.faults().arm(prefix, Some(2)).unwrap();
        let before = runner.faults().json();
        let spec = runner.faults().spec();
        if prefix == "/feed\rcursor" {
            assert_eq!(spec, "/feed\rcursor\t2\t2\t0\t1\t\t0\n");
        }
        assert_eq!(Faults::parse(&spec).unwrap().json(), before);
        let carried = runner.carry();
        let reloaded = Runner::boot_carrying(
            plan(),
            (),
            exact_kernel::Kernel::with_monospace(),
            &carried,
            Default::default(),
            "/",
        )
        .unwrap();
        assert_eq!(reloaded.faults().json(), before);
        assert!(reloaded.faults().take(&format!("{prefix}/item")));
    }
    assert_eq!(
        Faults::parse("/feed\t-\t-\t0\t1\t{\"prefix\":true}\t0").unwrap_err(),
        "fault entry kind `prefix` is unavailable"
    );
    assert_eq!(
        Faults::parse("\t-\t-\t0\t1\t{\"prefix\":\"/feed\\tsegment\",\"sourceHold\":true}\t0")
            .unwrap_err(),
        "fault entry kind `sourceHold` is unavailable"
    );
    for non_delimiter in [
        "\t-\t-\t0\t1\t{\"prefix\":\"/api\"}\t0",
        "\t-\t-\t0\t1\t{\"prefix\":\"/feed\\rcursor\"}\t0",
    ] {
        assert_eq!(
            Faults::parse(non_delimiter).unwrap_err(),
            "fail fetch: each line names a non-empty prefix"
        );
    }
}

#[test]
fn escaped_prefix_tables_reserve_hit_count_growth_within_the_64_kib_budget() {
    let second = "https://example.test/";
    let probe = Faults::default();
    probe.arm("/a\t", None).unwrap();
    probe.arm(second, None).unwrap();
    let base_bytes = probe.spec().len();

    // Exact 65,536-byte spec with trailing newline leaves no room for two zero-hit rows to grow.
    let full_prefix = format!("/a\t{}", "b".repeat(65536 - base_bytes));
    let full_spec = format!(
        "\t-\t-\t0\t1\t{}\t0\n{second}\t-\t-\t0\t1\t\t0\n",
        serde_json::json!({ "prefix": full_prefix })
    );
    assert_eq!(full_spec.len(), 65536);
    assert_eq!(
        Faults::parse(&full_spec).unwrap_err(),
        "answer fetch: launch fixtures exceed 64 KiB"
    );
    let faults = Faults::default();
    faults.arm(second, None).unwrap();
    let before = faults.json();
    assert_eq!(
        faults.arm(&full_prefix, None).unwrap_err(),
        "answer fetch: launch fixtures exceed 64 KiB"
    );
    assert_eq!(faults.json(), before);

    // Two zero-hit rows reserve 36 growth bytes; 10 hits on the second rule still reload cleanly.
    let fit_prefix = format!("/a\t{}", "b".repeat(65536 - base_bytes - 36));
    let fitting = Faults::default();
    fitting.arm(&fit_prefix, None).unwrap();
    fitting.arm(second, None).unwrap();
    for _ in 0..10 {
        assert!(fitting.take(second));
    }
    let carried = fitting.spec();
    assert!(carried.len() <= 65536);
    assert_eq!(Faults::parse(&carried).unwrap().json(), fitting.json());
}

#[test]
fn a_live_drive_loads_launch_faults_before_boot() {
    const CHILD: &str = "EXACT_FAULT_PARSE_CHILD";
    const PREFIX: &str = "https://api.test/";
    if let Ok(fixture) = std::env::var(CHILD) {
        let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
        builder.node(
            exact_kernel::NodeType::View as u8,
            None,
            None,
            0,
            &[],
            &[],
            None,
        );
        let result = Runner::boot(
            builder.finish().unwrap(),
            (),
            exact_kernel::Kernel::with_monospace(),
            Default::default(),
            "/",
        );
        if fixture == "invalid" {
            assert!(result.is_err(), "invalid launch fixtures must refuse boot");
        } else {
            assert!(result.unwrap().faults().take("https://api.test/first"));
        }
        return;
    }
    for mode in ["1", "live"] {
        for (fixture, spec) in [
            ("valid", PREFIX),
            ("invalid", "https://api.test/\t-\t-\t0\t1\t{"),
        ] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "runner::faults::tests::a_live_drive_loads_launch_faults_before_boot",
                ])
                .env(CHILD, fixture)
                .env("EXACT_AGENT", mode)
                .env("EXACT_AGENT_FAIL_FETCH", spec)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{mode} {fixture}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

#[test]
fn unicode_launch_fixture_has_the_same_byte_budget_as_javascript() {
    let head = "https://api.test/\t-\t-\t0\t1\t";
    let mut body = "\u{2028}".to_string();
    let json = |body: &str| format!("{{\"status\":200,\"headers\":{{}},\"body\":\"{body}\"}}");
    body.push_str(&"a".repeat(65514 - head.len() - json(&body).len()));
    let spec = format!("{head}{}", json(&body));
    assert_eq!(spec.len(), 65514);
    let faults = Faults::parse(&spec).unwrap();
    assert_eq!(faults.spec().len(), 65517);
    assert!(Faults::parse(&faults.spec()).is_ok());
    body.push_str("aa");
    assert!(Faults::parse(&format!("{head}{}", json(&body))).is_err());
}

#[test]
fn response_fixtures_refuse_an_unreloadable_table_without_replacing_it() {
    let faults = Faults::default();
    let response = serde_json::json!({"status":200,"headers":{},"body":"a".repeat(40000)});
    faults.answer("https://api.test/a", &response).unwrap();
    let before = faults.json();
    assert!(faults.answer("https://api.test/b", &response).is_err());
    assert_eq!(faults.json(), before);
    let escaped = serde_json::json!({"status":200,"headers":{},"body":"\n".repeat(40000)});
    assert!(faults.answer("https://api.test/a", &escaped).is_err());
    assert_eq!(faults.json(), before);
    assert!(Faults::parse(&faults.spec()).is_ok());
}

#[test]
fn response_header_limit_is_checked_before_arming() {
    let faults = Faults::default();
    let prefix = "https://api.test/";
    let headers = (0..1024)
        .map(|i| (format!("x-{i}"), serde_json::json!("v")))
        .collect::<serde_json::Map<_, _>>();
    let mut response = serde_json::json!({"status":200,"headers":headers,"body":"ok"});
    faults.answer(prefix, &response).unwrap();
    let before = faults.json();
    response["headers"]["x-excess"] = serde_json::json!("v");
    assert!(faults.answer(prefix, &response).is_err());
    assert_eq!(faults.json(), before);
    assert!(Faults::parse(&format!("{prefix}\t-\t-\t0\t1\t{response}")).is_err());
    assert!(faults.lines.lock().unwrap().is_empty());
}

#[test]
fn response_fixtures_refuse_oversized_bodies_and_preserve_duplicate_set_cookie_headers() {
    let faults = Faults::default();
    let oversized = serde_json::json!({"status":200,"headers":{},"body":"a".repeat(70 * 1024)});
    assert!(
        faults.answer("https://api.test/", &oversized).is_err(),
        "accepted oversized fixture"
    );
    assert!(Faults::parse(&format!("https://api.test/\t-\t-\t0\t1\t{oversized}")).is_err());
    assert!(faults.is_empty());

    let with_cookies = serde_json::json!({
        "status": 200,
        "headers": [
            ["Set-Cookie", "sid=1; HttpOnly"],
            ["Set-Cookie", "csrf=2; SameSite=Strict"],
            ["Set-Cookie2", "old=3"],
            ["Content-Type", "application/json"]
        ],
        "body": "{}"
    });
    faults.answer("https://api.test/", &with_cookies).unwrap();
    let reloaded = Faults::parse(&faults.spec()).unwrap();
    assert_eq!(reloaded.json(), faults.json());
    let answer = reloaded
        .take_response("https://api.test/login", true)
        .unwrap()
        .unwrap();
    assert_eq!(
        answer.headers,
        vec![
            ("set-cookie".into(), "sid=1; HttpOnly".into()),
            ("set-cookie".into(), "csrf=2; SameSite=Strict".into()),
            ("set-cookie2".into(), "old=3".into()),
            ("content-type".into(), "application/json".into()),
        ]
    );
}

#[test]
fn response_fixtures_validate_before_replacing_and_round_trip_at_launch() {
    let faults = Faults::default();
    let response = serde_json::json!({"status": 200, "headers": {"Content-Type": "application/json"}, "body": "{\"text\":\"Hello 🌍\\n\"}"});
    faults.answer("https://api.test/", &response).unwrap();
    assert_eq!(Faults::parse(&faults.spec()).unwrap().json(), faults.json());
    assert!(
        !faults.take("https://api.test/"),
        "long polls leave answers unused"
    );
    for bad in [
        serde_json::json!({"status": 302, "headers": {}, "body": ""}),
        serde_json::json!({"status": 204, "headers": {}, "body": "not empty"}),
        serde_json::json!({"status": 200, "headers": {"x": "one\r\ntwo"}, "body": ""}),
        serde_json::json!({"status": 200, "headers": {}, "body": "x".repeat(1024 * 1024 + 1)}),
    ] {
        assert!(faults.answer("https://api.test/", &bad).is_err());
    }
    let answer = faults
        .take_response("https://api.test/greeting", true)
        .unwrap()
        .unwrap();
    assert_eq!(answer.status, 200);
    assert_eq!(answer.headers[0].0, "content-type");
    faults.arm("https://api.test/", None).unwrap();
    assert!(faults
        .take_response("https://api.test/greeting", true)
        .unwrap()
        .is_none());
}

#[test]
fn poll_attempts_share_live_faults_but_other_streams_do_not_take_them() {
    let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    builder.node(
        exact_kernel::NodeType::View as u8,
        None,
        None,
        0,
        &[],
        &[],
        None,
    );
    let mut runner = Runner::boot(
        builder.finish().unwrap(),
        (),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let fault = runner.fetch_fault();
    let url = "https://api.test/changes?since=0";
    runner.faults().arm("https://api.test/", None).unwrap();
    runner.faults().arm(url, Some(1)).unwrap();
    for kind in 0..5 {
        let mut request = crate::Request::get(url);
        request.stream = true;
        match kind {
            1 => request.bytes = true,
            2 => request.socket = true,
            3 => request.upload_progress = true,
            4 => request = request.long_poll("since", "seq"),
            _ => {}
        }
        let out = RequestOut {
            completion: None,
            ticket: 1,
            target: "live".into(),
            request,
            class: Default::default(),
            forced: false,
        };
        assert!(runner.fault_dispatch(&out).is_none());
    }
    assert!(runner.faults().json().contains("\"left\":1,\"hits\":0"));
    assert!(fault(url).unwrap().contains(url));
    assert!(
        fault(url).is_some(),
        "the spent prefix lets the shorter one decide"
    );
    runner.faults().pass("https://api.test/");
    assert!(fault(url).is_none());
    assert!(fault("https://other.test/").is_none());
    runner.take_requests();
    assert_eq!(
        runner
            .journal()
            .filter(|l| l.contains("fetch failed (driver fault)"))
            .count(),
        2
    );
}

#[test]
fn answers_do_not_hide_shorter_failures_from_polls_or_presence() {
    let faults = Faults::default();
    faults.arm("https://api.test/", Some(2)).unwrap();
    faults
        .answer(
            "https://api.test/items",
            &serde_json::json!({"status": 200, "headers": {}, "body": "fixture"}),
        )
        .unwrap();
    assert!(!faults.holds("https://api.test/items"));
    assert!(faults.take("https://api.test/items/stream"));
    assert!(faults.take("https://api.test/items/stream"));
    assert!(!faults.take("https://api.test/items/stream"));
    let table = faults.table();
    assert_eq!(table[0].hits, 2);
    assert_eq!(table[1].hits, 0);
}

#[test]
fn the_longest_prefix_decides_counts_run_out_and_pass_keeps_hits() {
    let f = Faults::default();
    f.arm("https://api.test/", None).unwrap();
    f.arm("https://api.test/recipes", Some(1)).unwrap();
    assert!(f.take("https://api.test/recipes/3"));
    let json = f.json();
    assert!(
        json.contains("\"prefix\":\"https://api.test/recipes\""),
        "{json}"
    );
    assert!(json.contains("\"left\":0"), "{json}");
    // Its count spent, the shorter prefix decides.
    assert!(f.take("https://api.test/recipes/3"));
    assert!(!f.take("https://other.test/"));
    assert!(f.pass("https://api.test/"));
    assert!(!f.take("https://api.test/x"));
    assert!(
        f.json()
            .contains("\"left\":null,\"hits\":1,\"armed\":false"),
        "{}",
        f.json()
    );
    // Arming again replaces the entry.
    f.arm("https://api.test/", Some(2)).unwrap();
    assert!(f.json().contains("\"left\":2,\"hits\":0"), "{}", f.json());
    assert!(f.arm("", None).is_err());
    assert!(f.arm("x", Some(0)).is_err());
}

#[test]
fn a_reload_carries_the_table_as_it_is() {
    let f = Faults::default();
    f.arm("https://a.test/", Some(1)).unwrap();
    assert!(f.take("https://a.test/1"));
    f.arm("https://b.test/", None).unwrap();
    f.pass("https://b.test/");
    let carried = Faults::parse(&f.spec()).unwrap();
    assert_eq!(carried.json(), f.json());
    assert!(
        !carried.take("https://a.test/2"),
        "a spent count stays spent"
    );
    assert!(
        !carried.take("https://b.test/"),
        "a passed prefix stays passed"
    );
    assert!(Faults::parse("\t2").is_err());
    assert!(Faults::parse("x\t0").is_err());
    assert!(Faults::parse("x\tmany").is_err());
    let launch = Faults::parse("https://c.test/\nhttps://d.test/\t2\n").unwrap();
    assert!(launch
        .json()
        .contains("\"prefix\":\"https://d.test/\",\"times\":2,\"left\":2"));
}

#[test]
fn a_reload_refuses_an_unknown_fault_without_losing_the_live_table() {
    let plan = || contract::compile("component App\n  view\n    text \"feed\"\n").unwrap();
    let runner = Runner::boot(
        plan(),
        (),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    runner
        .faults()
        .arm_source("feedWindow", None, None)
        .unwrap();
    let before = runner.faults().json();
    let mut carried = runner.carry();
    carried
        .faults
        .as_mut()
        .unwrap()
        .push_str("\nfeedWindow\t-\t-\t0\t1\t{\"sourceHold\":true}\t0");
    let replacement = Runner::boot_carrying(
        plan(),
        (),
        exact_kernel::Kernel::with_monospace(),
        &carried,
        Default::default(),
        "/",
    );
    assert!(matches!(replacement,
        Err(super::super::RunnerError::InvalidFaults(message))
            if message == "fault entry kind `sourceHold` is unavailable"));
    assert_eq!(runner.faults().json(), before);
}

#[test]
fn launch_checks_for_unknown_keys_before_selecting_the_fixture_kind() {
    let head = "/feed\t-\t-\t0\t1\t";
    let unknown = format!("{head}{{\"message\":\"waiting\",\"sourceHold\":true}}");
    assert_eq!(
        Faults::parse(&unknown).unwrap_err(),
        "fault entry kind `sourceHold` is unavailable"
    );
    let response = r#""status":201,"headers":{},"body":"ok""#;
    let table = Faults::parse(&format!("{head}{{{response},\"source\":false}}")).unwrap();
    assert_eq!(
        table.json(),
        Faults::parse(&format!("{head}{{{response}}}"))
            .unwrap()
            .json()
    );
}

#[test]
fn source_fault_operation_replies_match_the_wire_snapshots() {
    let plan = contract::compile(
        "component App\n  resource feed = feedWindow() when false as shape string else empty()\n  view\n    text feed\n",
    ).unwrap();
    let runner = Runner::boot(
        plan,
        (),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for (faults, entry) in [
        (
            r#"{"failSource":"feedWindow","times":2,"message":"down"}"#,
            r#"{"prefix":"feedWindow","family":"source","message":"down","times":2,"left":2,"hits":0,"armed":true,"failureHits":0}"#,
        ),
        (
            r#"{"answerSource":"feedWindow","value":"ready"}"#,
            r#"{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":true,"failureHits":0,"hasAnswer":true,"answer":"ready"}"#,
        ),
        (
            r#"{"failSource":"feedWindow"}"#,
            r#"{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":true,"failureHits":0}"#,
        ),
        (
            r#"{"passSource":"feedWindow"}"#,
            r#"{"prefix":"feedWindow","family":"source","times":null,"left":null,"hits":0,"armed":false,"failureHits":0}"#,
        ),
    ] {
        let reply =
            crate::agent::handle(&runner, &format!(r#"{{"op":"prefer","faults":{faults}}}"#));
        assert_eq!(
            reply,
            format!(r#"{{"faults":[{entry}],"generation":1,"epoch":1,"incarnation":1,"clock":0}}"#)
        );
    }
}

#[test]
fn error_status_response_fixtures_count_as_failures_in_both_paths() {
    let mut builder = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    builder.node(
        exact_kernel::NodeType::View as u8,
        None,
        None,
        0,
        &[],
        &[],
        None,
    );
    struct Granted;
    impl DataSource for Granted {
        fn query(
            &mut self,
            source: &str,
            _: &[exact_plan::Value],
        ) -> Result<exact_plan::Value, crate::DataError> {
            Err(crate::DataError::UnknownSource(source.into()))
        }
        fn grants(&self) -> &str {
            "net.fetch https://api.test"
        }
    }
    let mut runner = Runner::boot(
        builder.finish().unwrap(),
        Granted,
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let faults = runner.faults().clone();
    faults
        .answer(
            "https://api.test/ok",
            &serde_json::json!({"status": 200, "headers": {}, "body": "ok"}),
        )
        .unwrap();
    faults
        .answer(
            "https://api.test/missing",
            &serde_json::json!({"status": 404, "headers": {}, "body": "nope"}),
        )
        .unwrap();
    faults
        .answer(
            "https://api.test/broken",
            &serde_json::json!({"status": 500, "headers": {}, "body": "boom"}),
        )
        .unwrap();
    // Path 1: `take_response`.
    assert_eq!(
        faults
            .take_response("https://api.test/ok", true)
            .unwrap()
            .unwrap()
            .status,
        200
    );
    assert_eq!(
        faults
            .take_response("https://api.test/missing", true)
            .unwrap()
            .unwrap()
            .status,
        404
    );
    // Path 2: `Runner::fault_dispatch` (the normal HTTP dispatch closure).
    let out = RequestOut {
        completion: None,
        ticket: 7,
        target: "items".into(),
        request: crate::Request::get("https://api.test/broken"),
        class: Default::default(),
        forced: false,
    };
    let work = runner.fault_dispatch(&out).expect("matched 500 answer");
    match work {
        Dispatch::Run(Work::HttpResponse(run)) => match run() {
            Outcome::Response(response) => assert_eq!(response.status, 500),
            other => panic!("expected Response outcome, got {other:?}"),
        },
        _ => panic!("expected Dispatch::Run(Work::HttpResponse)"),
    }
    let table = faults.table();
    let counts: Vec<_> = table
        .iter()
        .map(|f| (f.prefix.as_str(), f.hits, f.failure_hits))
        .collect();
    assert_eq!(
        counts,
        vec![
            ("https://api.test/ok", 1, 0),
            ("https://api.test/missing", 1, 1),
            ("https://api.test/broken", 1, 1),
        ]
    );
    drop(table);
    let carried = Faults::parse(&faults.spec()).unwrap();
    assert_eq!(carried.json(), faults.json());
}

#[test]
fn hold_fetch_rules_are_orthogonal_to_fetch_rules_and_round_trip_tsv() {
    let faults = Faults::default();
    faults.hold_method("https://api.test/items", None).unwrap();
    faults
        .hold_method("https://api.test/items", Some("post"))
        .unwrap();
    faults
        .answer_method(
            "https://api.test/items",
            Some("POST"),
            &serde_json::json!({"status": 200, "headers": {}, "body": "ok"}),
        )
        .unwrap();

    // Hold namespace matches independently of answer/fail namespace, preferring explicit method.
    assert_eq!(
        faults.match_hold("https://api.test/items/1", "POST"),
        Some(("https://api.test/items".into(), Some("POST".into())))
    );
    assert_eq!(
        faults.match_hold("https://api.test/items/1", "GET"),
        Some(("https://api.test/items".into(), None))
    );
    // Count hit + timeout on POST hold; failureHits increments only on timeout.
    faults.count_hold_hit("https://api.test/items", Some("POST"));
    faults.count_hold_timeout("https://api.test/items", Some("POST"));
    faults.count_hold_hit("https://api.test/items", None);

    let json: serde_json::Value = serde_json::from_str(&faults.json_with_parked(|p, m| {
        if p == "https://api.test/items" && m.is_none() {
            2
        } else {
            0
        }
    }))
    .unwrap();
    let arr = json.as_array().unwrap();
    let get_hold = arr
        .iter()
        .find(|f| f["family"] == "hold" && f.get("method").is_none())
        .unwrap();
    assert_eq!(get_hold["hits"], 1);
    assert_eq!(get_hold["failureHits"], 0);
    assert_eq!(get_hold["parked"], 2);
    let post_hold = arr
        .iter()
        .find(|f| f["family"] == "hold" && f["method"] == "POST")
        .unwrap();
    assert_eq!(post_hold["hits"], 1);
    assert_eq!(post_hold["failureHits"], 1);
    assert_eq!(post_hold["parked"], 0);

    // Exact-method disarm leaves wildcard hold armed; wildcard disarm disarms remaining holds.
    assert!(faults.disarm_hold("https://api.test/items", Some("POST")));
    assert!(!faults.disarm_hold("https://api.test/items", Some("POST")));
    assert_eq!(
        faults.match_hold("https://api.test/items/1", "POST"),
        Some(("https://api.test/items".into(), None))
    );
    assert!(faults.disarm_hold("https://api.test/items", None));
    assert!(faults
        .match_hold("https://api.test/items/1", "GET")
        .is_none());
    // Answer rule on same prefix is untouched.
    assert!(faults
        .take_method("https://api.test/items", "POST", true)
        .is_some());

    // Launch TSV round-trip preserves hold family, method, armed flag, hits, and failureHits.
    let carried = Faults::parse(&faults.spec()).unwrap();
    assert_eq!(carried.json(), faults.json());
}

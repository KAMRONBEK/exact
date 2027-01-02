//! What verify says of the calls an app makes to its own host: failures, order and retired calls.
use super::*;

fn failure_world(held: &Value, hidden: &Value) -> Result<(), String> {
    let script = hidden["counterexample"]["test_contract"].as_str().unwrap_or_default();
    if held["verdict"] == "held"
        && held["evidence"]["kind"] == "tested"
        && held["detail"].as_str().unwrap_or_default().contains("3 app-call failure outcomes")
        && hidden["verdict"] == "false"
        && hidden["detail"].as_str().unwrap_or_default().contains("no active failure presentation")
        && script.contains("fail call \"load\" as unknown-source times 1")
    {
        Ok(())
    } else {
        Err(format!("failure-world receipts: shown={held}; hidden={hidden}"))
    }
}

#[test]
#[ignore = "hourly: builds the fixture carriers"]
fn hourly_app_call_failures_read_the_settled_scene() {
    let good = call_app("call-shown", "call-failure-good");
    let bad = call_app("call-hidden", "call-failure-bad");
    let shown = run(&good.0, &["verify", "--depth", "0"]);
    let hidden = run(&bad.0, &["verify", "--depth", "0"]);
    let (shown, hidden) = (fact(&shown, "requests"), fact(&hidden, "requests"));
    println!("shown={shown}\nhidden={hidden}");
    failure_world(shown, hidden).unwrap();
}

#[test]
#[ignore = "hourly: builds the fixture carrier"]
fn hourly_seeded_app_call_without_a_presentation_check_is_refused() {
    if !cfg!(debug_assertions) || std::env::var_os("EXACT_VERIFY_TEST_BINARY").is_some() {
        return;
    }
    let bad = call_app("call-hidden", "call-failure-seeded");
    let normal = run(&bad.0, &["verify", "--depth", "0"]);
    run_any(&bad.0, &["close"]);
    let seeded =
        run_seeded(&bad.0, &["verify", "--depth", "0"], Some("request-skips-presentation"));
    let (normal, seeded) = (fact(&normal, "requests"), fact(&seeded, "requests"));
    let why = failure_world(seeded, seeded).unwrap_err();
    assert_eq!(normal["verdict"], "false", "{normal}");
    assert_eq!(seeded["verdict"], "held", "{why}");
    assert!(why.contains("3 app-call failure outcomes delivered"), "{why}");
    println!("{why}");
}

fn app_ordering(claim: &Value, coverage: &str) -> Result<(), String> {
    let detail = claim["detail"].as_str().unwrap_or_default();
    if claim["verdict"] == "held"
        && claim["evidence"]["kind"] == "tested"
        && detail.contains("app-call schedules")
        && detail.contains(coverage)
    {
        Ok(())
    } else {
        Err(format!("app-call ordering did not hold with {coverage}: {claim}"))
    }
}

fn assert_retired_call_refused(app: &Path) {
    use exact_core_engine::{Compiled, CoreEngine};
    use exact_engine_api::{Calls, Engine, Verdict};
    use exact_session::{test_driver::SuitePlan, Issued};

    let compiled = Compiled::new(&app.join("app.contract")).unwrap();
    let (_, map) = contract::compile_path_mapped(&app.join("app.contract")).unwrap();
    let suite = SuitePlan::verification(compiled.plan(), map, None, None);
    let answer = suite.module_worker(app).unwrap().unwrap();
    let open = |url| {
        let mut engine = CoreEngine::compiled(&compiled, 1).unwrap();
        engine.open(url).unwrap();
        let [call]: [_; 1] = engine.take_calls().try_into().unwrap();
        (engine, call)
    };
    let (_older, retired) = open("/");
    let (mut restored, current) = open("/next");
    let old = <CoreEngine as Engine>::info(&retired.capability);
    let new = <CoreEngine as Engine>::info(&current.capability);
    assert_eq!((old.session, old.ticket), (new.session, new.ticket));
    assert_ne!(old.generation, new.generation);
    assert_ne!(retired.args, current.args);

    let before = restored.screen().unwrap();
    assert!(before.is_empty(), "{before:?}");
    let turn = restored.turns(0).len() as u64;
    let reply =
        answer(Issued { capability: old, target: retired.target }, retired.source, retired.args)
            .unwrap();
    let mut admissions = 0;
    let verdict = restored.deliver_recorded(&retired.capability, reply, |_| admissions += 1);
    let after = restored.screen().unwrap();
    let new_turns = restored.turns(turn);
    println!(
        "retired app call: {verdict:?}, item {before:?} -> {after:?}, {} new turns",
        new_turns.len()
    );
    assert_eq!(verdict, Err(Verdict::StaleGeneration));
    assert_eq!(after, before);
    assert_eq!(admissions, 0);
    assert!(new_turns.is_empty(), "{new_turns:?}");

    let reply =
        answer(Issued { capability: new, target: current.target }, current.source, current.args)
            .unwrap();
    assert_eq!(restored.deliver(&current.capability, reply), Verdict::Accepted);
    assert_eq!(restored.screen().unwrap(), ["next"]);
    assert_eq!(restored.turns(turn).len(), 1);
}

#[test]
#[ignore = "hourly: builds the fixture carriers"]
fn hourly_app_call_ordering_uses_retired_capabilities() {
    let good = call_app("call-once", "call-once");
    let restored = call_app("call-stale", "call-stale");
    let held = run(&good.0, &["verify", "--depth", "1"]);
    let stale = run(&restored.0, &["verify", "--depth", "1"]);
    assert_retired_call_refused(&restored.0);
    app_ordering(fact(&held, "single-results"), "1 superseded").unwrap();
    app_ordering(fact(&stale, "single-results"), "1 restore pairs").unwrap();
    assert_eq!(run_any(&good.0, &["open", "/"])["exit_code"], 0);
    assert_eq!(run_any(&good.0, &["press", "replace"])["exit_code"], 0);
    let waited = run_any(&good.0, &["wait", "item", "--shows", "Replacement", "--within", "5000"]);
    assert_eq!(waited["exit_code"], 0, "{waited}");
    assert_eq!(
        run_any(&good.0, &["show", "item"])["result"]["texts"],
        serde_json::json!(["Replacement"])
    );
    let before = run_any(&good.0, &["checkpoint"]);
    let receipt = run(&good.0, &["verify", "--depth", "1"]);
    assert_eq!(fact(&receipt, "single-results")["verdict"], "held");
    let after = run_any(&good.0, &["checkpoint"]);
    assert_eq!(before["result"]["checkpoint"], after["result"]["checkpoint"]);
}

#[test]
#[ignore = "hourly: builds the fixture carrier"]
fn hourly_seeded_app_call_duplicate_sent_to_a_live_call_is_refused() {
    if !cfg!(debug_assertions) || std::env::var_os("EXACT_VERIFY_TEST_BINARY").is_some() {
        return;
    }
    let app = call_app("call-once", "call-ordering-seeded");
    let seeded =
        run_seeded(&app.0, &["verify", "--depth", "1"], Some("result-redirects-duplicate"));
    let seeded = fact(&seeded, "single-results");
    let why = app_ordering(seeded, "1 superseded").unwrap_err();
    assert!(why.contains("duplicate app-call reply changed the state"), "{why}");
    assert!(why.contains("(Accepted)"), "{why}");
    println!("{why}");
}

fn all_live_releases_fail(claim: &Value) -> Result<(), String> {
    let detail = claim["detail"].as_str().unwrap_or_default();
    if claim["verdict"] == "held"
        && detail.contains("9 app-call failure outcomes delivered for 3 live app-call releases")
    {
        Ok(())
    } else {
        Err(format!("the earlier release was live when issued: {claim}"))
    }
}

#[test]
#[ignore = "hourly: builds the fixture carrier"]
fn hourly_app_call_failure_covers_a_release_that_a_later_reply_cancels() {
    let app = call_app("call-cancelled-later", "call-cancelled-later");
    let envelope = run(&app.0, &["verify", "--depth", "0"]);
    let claim = fact(&envelope, "requests");
    println!("{claim}");
    all_live_releases_fail(claim).unwrap();
    if cfg!(debug_assertions) && std::env::var_os("EXACT_VERIFY_TEST_BINARY").is_none() {
        run_any(&app.0, &["close"]);
        let seeded =
            run_seeded(&app.0, &["verify", "--depth", "0"], Some("call-skips-later-cancelled"));
        let why = all_live_releases_fail(fact(&seeded, "requests")).unwrap_err();
        assert!(
            why.contains("6 app-call failure outcomes delivered for 2 live app-call releases"),
            "{why}"
        );
        println!("{why}");
    }
}

//! Acceptance for the hostless `exact verify` (LLP 1172.025 A8; LLP 1172.024 V4, V13): a
//! receipt states every fact once, each claim's evidence is no stronger than its walk, and a
//! false claim's counterexample is replayed by a fresh session to the walk's state. Each
//! check is a function; a `seeded_` test runs it on a seeded piece and must see it refuse.
use exact_engine_api::{CallFailureKind, Engine};
use exact_session::cli::{AppBuilder, TypeScriptInput};
use exact_session_verify::api::{
    CoverageOutcome, Evidence, ExecutionOutcome, Fact, Merge, Outcome, Receipt, Walked,
};
use exact_session_verify::{verify, Answers, Options, Refusal, Seed};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn tree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/apps").join(name)
}

fn receipt(app: &Path, options: &Options) -> Receipt {
    verify(app, options, exact_session::built_carrier(), None).expect("verify answers")
}

fn seeded(seed: Seed) -> Options {
    Options { seed: Some(seed), ..Options::default() }
}

fn walk(r: &Receipt, fact: Fact) -> Result<&Walked, String> {
    let evidence = match r.claim(fact).outcome() {
        Outcome::Held { evidence } | Outcome::False { evidence, .. } => evidence,
        other => return Err(format!("{fact:?} has no evidence: {other:?}")),
    };
    match evidence {
        Evidence::Exhaustive(w) | Evidence::Tested(w) => Ok(w),
        other => Err(format!("{fact:?} rests on {}", other.kind())),
    }
}

/// A claim's verdict, and its counterexample's inputs and checkpoint when it has one.
fn said(r: &Receipt, fact: Fact) -> (String, Vec<String>, String) {
    let claim = serde_json::to_value(r.claim(fact)).unwrap();
    let c = &claim["counterexample"];
    let inputs = c["inputs"]
        .as_array()
        .map_or(vec![], |i| i.iter().map(|s| s.as_str().unwrap().to_string()).collect());
    let checkpoint = c["checkpoint"].as_str().unwrap_or_default().to_string();
    (claim["verdict"].as_str().unwrap().to_string(), inputs, checkpoint)
}

/// Every fact once, in V4's order, with hostless scope.
fn states_every_fact(r: &Receipt) -> Result<(), String> {
    let facts: Vec<Fact> = r.claims().iter().map(|c| c.fact()).collect();
    if facts != Fact::ALL {
        return Err(format!("the receipt states {facts:?}"));
    }
    let scope = serde_json::to_value(r).unwrap()["scope"].clone();
    match r.verdict().contains("(hostless)") && scope == "hostless" {
        true => Ok(()),
        false => Err(format!("the receipt does not say hostless: {} ({scope})", r.verdict())),
    }
}

/// A walk that visited its whole budget was cut, and says tested, never exhaustive.
fn cut_walk_says_tested(r: &Receipt, budget: u64) -> Result<(), String> {
    {
        let fact = Fact::Controls;
        let kind = match r.claim(fact).outcome() {
            Outcome::Held { evidence } | Outcome::False { evidence, .. } => evidence.kind(),
            _ => r.claim(fact).verdict(),
        };
        let w = walk(r, fact)?;
        if w.states != budget || kind != "tested" || w.cut == 0 {
            return Err(format!(
                "{fact:?}: {kind} after {} of {budget} states, {} cut",
                w.states, w.cut
            ));
        }
    }
    Ok(())
}

/// The fact is false with this counterexample, replayed by a fresh session.
fn false_and_replayed(r: &Receipt, fact: Fact, inputs: &[&str]) -> Result<String, String> {
    let (verdict, said, checkpoint) = said(r, fact);
    let line = r.claim(fact).to_string();
    match verdict == "false" && said == inputs && line.contains("replayed by a fresh session") {
        true => Ok(checkpoint),
        false => Err(format!("{fact:?} says: {line}")),
    }
}

#[test]
fn hello_holds_every_fact() {
    let r = receipt(&tree().join("apps/hello"), &Options::default());
    states_every_fact(&r).unwrap();
    assert_eq!(r.verdict(), "verified (hostless): 7 held, 0 false, 0 unknown");
    assert_eq!(walk(&r, Fact::Controls).unwrap().states, 1);
}

#[test]
fn notes_reaches_each_route_and_names_each_control() {
    let r = receipt(&tree().join("apps/notes"), &Options::default());
    states_every_fact(&r).unwrap();
    assert_eq!(r.execution(), ExecutionOutcome::ZeroDefects);
    assert_eq!(r.coverage(), CoverageOutcome::Complete);
    assert!(r.exit_ok());
    // The outlet can retain any number of visits, even with a bounded notes reply.
    assert_eq!(r.claim(Fact::Termination).verdict(), "not-proven");
    let held = r.properties().len() + 6;
    assert_eq!(
        r.verdict(),
        format!("verified (hostless): {held} held, 0 false, 0 unknown, 1 not proven")
    );
    let line = r.claim(Fact::Reachability).to_string();
    for route in [
        "notes by `open /`",
        "note by `open /notes/1`",
        "notfound by `open /no-declared-route/x/x`",
    ] {
        assert!(line.contains(route), "{line}");
    }
    let w = walk(&r, Fact::Controls).unwrap();
    assert_eq!((w.merge, w.cut, Evidence::of(w.clone()).kind()), (Merge::Key, 0, "tested"));
}

fn image_routes_are_read(r: &Receipt) -> Result<(), String> {
    let controls = r.claim(Fact::Controls);
    let routes = r.claim(Fact::Reachability);
    let reached = routes.to_string();
    if controls.verdict() != "held"
        || routes.verdict() != "held"
        || !reached.contains("details by `open /details`")
        || walk(r, Fact::Controls)?.states <= 2
    {
        return Err(format!("{controls}\n{routes}"));
    }
    Ok(())
}

#[test]
fn the_scene_walk_reads_an_image_beside_a_named_control_on_two_routes() {
    let r = receipt(&fixture("image-routes"), &Options::default());
    let [names] = r.properties() else { panic!("{r}") };
    assert_eq!(names.verdict(), "held", "{r}");
    image_routes_are_read(&r).unwrap();
    println!("{r}");
}

/// A list whose edge action removes it: the walk scrolls it to its end, which hides it, and no
/// input panics the engine. The scroll reaches a state; it is not refused.
#[test]
fn a_list_whose_edge_action_removes_it_is_walked_without_a_panic() {
    let r = receipt(&fixture("edge"), &Options::default());
    states_every_fact(&r).unwrap();
    let line = r.claim(Fact::NoRuntimeError).to_string();
    assert!(line.contains("held, tested") && !line.contains("were refused by name"), "{line}");
    assert_eq!(
        walk(&r, Fact::NoRuntimeError).unwrap().states,
        2,
        "the list, then hidden by its end"
    );
}

/// The routes fixture names each control, as the compiler requires of a name it can see,
/// so the walk holds the fact; and one of its presses pushes a URL the location table
/// refuses, a turn the engine refuses by name: no input the walk tries panics the engine.
fn routed(options: &Options) -> Receipt {
    let r = receipt(&tree().join("apps/web-fixture/routes"), options);
    states_every_fact(&r).unwrap();
    let controls = r.claim(Fact::Controls).to_string();
    assert_eq!(r.claim(Fact::Controls).verdict(), "held", "{controls}");
    assert!(
        controls.contains("the compiler refuses a control with no name it can see"),
        "{controls}"
    );
    let line = r.claim(Fact::NoRuntimeError).to_string();
    let held = [
        "held, tested",
        "no input the walk tried panicked the engine",
        "were refused by name, first `open /items/1; press node 28`",
        "the location table refuses `/items/b?unread=1` (route `item`)",
    ];
    assert!(held.iter().all(|h| line.contains(h)), "{line}");
    assert_eq!(r.claim(Fact::Reachability).verdict(), "held");
    r
}

#[test]
fn the_routed_fixture_names_each_control() {
    routed(&Options { depth: 2, ..Options::default() });
}

/// The same at the blocking verify's own bound, which takes seconds in a debug build.
#[test]
#[ignore = "hourly: the default bound's walk"]
fn hourly_the_routed_fixture_at_the_default_bound() {
    let r = routed(&Options::default());
    assert_eq!(walk(&r, Fact::Controls).unwrap().states, 293);
}

/// Caltrain's root scenes offer controls and routes once their app calls have answers.
#[test]
fn caltrain_reaches_home_through_its_answers() {
    let mut adapter = exact_engine_carrier::Adapter(caltrain_data::Caltrain);
    let answers: Box<dyn Answers> = Box::new(move |s: &str, a: &[u8]| adapter.answer(s, a));
    let app = tree().join("apps/caltrain");
    let options = Options { depth: 0, ..Options::default() };
    let r = verify(&app, &options, exact_session::built_carrier(), Some(answers)).unwrap();
    caltrain_claims(&r);
}

fn caltrain_claims(r: &Receipt) {
    println!("{r}");
    states_every_fact(r).unwrap();
    assert!(r.to_string().contains("app call answers ("), "{r}");
    let reachability = r.claim(Fact::Reachability).to_string();
    for url in ["/", "/stations", "/web-deck", "/no-declared-route/x"] {
        assert!(reachability.contains(&format!("`open {url}`")), "{reachability}");
    }
    assert_eq!(r.claim(Fact::Reachability).verdict(), "held", "{reachability}");
    let controls = r.claim(Fact::Controls).to_string();
    assert_eq!(r.claim(Fact::Controls).verdict(), "held", "{controls}");
    assert!(controls.contains("34 controls across 4 states"), "{controls}");
    let requests = r.claim(Fact::Requests).to_string();
    assert!(requests.contains("needs a replayable failure-presentation test"), "{requests}");
    assert!(requests.contains("no active failure presentation"), "{requests}");
    assert!(!r.to_string().contains("unread scene"), "{r}");
    assert!(!r.to_string().contains("vm-lowering: unknown"), "{r}");
    for expected in
        ["chooseScheme writes only none", "the clock writes only alertStarted following nowMs"]
    {
        let p = r
            .properties()
            .iter()
            .find(|c| c.to_string().contains(expected))
            .unwrap_or_else(|| panic!("missing caltrain frame property `{expected}`: {r}"));
        assert!(
            matches!(
                p.outcome(),
                Outcome::Held { evidence: Evidence::Checked(v) }
                    if v.validator() == "contract-effect-footprint-frame"
            ),
            "caltrain frame property `{expected}` must earn Checked(frame): {p}"
        );
    }
}

/// A copy of Caltrain, whose `data` is the tree's data crate: building its carrier writes
/// under the app's directory, which must not be the tree's.
fn caltrain_copy(to: &Path) {
    let from = tree().join("apps/caltrain");
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(&from).unwrap().flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        match name.to_str() {
            Some(".exact" | "target") => {}
            Some("data") => {
                std::os::unix::fs::symlink(path.canonicalize().unwrap(), to.join(name)).unwrap()
            }
            _ if path.is_dir() => caltrain_copy_dir(&path, &to.join(name)),
            _ => drop(std::fs::copy(&path, to.join(name)).unwrap()),
        }
    }
}

fn caltrain_copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (path, to) = (entry.path(), to.join(entry.file_name()));
        match path.is_dir() {
            true => caltrain_copy_dir(&path, &to),
            false => drop(std::fs::copy(&path, &to).unwrap()),
        }
    }
}

/// The hourly leg: the same through the carrier `exact-session` builds from the data crate,
/// on a copy of Caltrain.
#[test]
#[ignore = "hourly: builds Caltrain's carrier"]
fn hourly_caltrain_through_its_built_carrier() {
    let copy = std::env::temp_dir().join(format!("exact-verify-caltrain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&copy);
    caltrain_copy(&copy);
    let r = receipt(&copy, &Options { depth: 0, ..Options::default() });
    let _ = std::fs::remove_dir_all(&copy);
    caltrain_claims(&r);
}

/// A control whose name empties in a reachable state is false; the fresh session replays
/// its counterexample, and a session given the same commands stands at the same checkpoint.
#[test]
fn seeded_a_control_whose_name_empties_is_false_and_replays() {
    let app = fixture("unnamed");
    let r = receipt(&app, &Options::default());
    states_every_fact(&r).unwrap();
    let checkpoint = false_and_replayed(&r, Fact::Controls, &["open /", "press clear"]).unwrap();
    let dir = std::env::temp_dir().join(format!("exact-verify-test-{}", std::process::id()));
    let started =
        exact_session::start_app(&dir, &app, Default::default(), exact_session::built_carrier());
    let exact_session::Started::New(handle) = started.unwrap() else { panic!("a fresh session") };
    let mut client = exact_session::client::Client::connect(&dir).unwrap();
    client.open("/").unwrap();
    let find = exact_engine_api::Question::Find { test_id: "clear".into() };
    let Ok(exact_engine_api::Answered::Node(Some(node))) = client.sync(find) else {
        panic!("clear")
    };
    client.call(exact_session::api::Op::Input(exact_engine_api::Event::Press { node })).unwrap();
    let again = client.checkpoint();
    exact_session::close(&dir).unwrap();
    handle.join();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(again, checkpoint);
}

/// The not-found route is opened where no pattern matches; opened at `/no-declared-route`,
/// a one-segment pattern takes it, nothing reaches the route, and the claim is false naming
/// it, with that open as its replayed counterexample.
#[test]
fn seeded_a_declared_route_nothing_reaches_is_false_naming_it() {
    let app = fixture("catchall");
    let held = receipt(&app, &Options::default());
    assert_eq!(held.claim(Fact::Reachability).verdict(), "held", "{held}");
    let r = receipt(&app, &seeded(Seed::ShortUnmatched));
    false_and_replayed(&r, Fact::Reachability, &["open /no-declared-route"]).unwrap();
    let line = r.claim(Fact::Reachability).to_string();
    assert!(
        line.contains("within the bound: notfound; `/no-declared-route` opens page instead"),
        "{line}"
    );
}

/// A route that the walk had no room to open is not one that refuses its address.
#[test]
fn a_route_past_the_state_limit_is_unknown_and_names_the_limit() {
    let notes = tree().join("apps/notes");
    let within = |budget| {
        let options = Options { budget, depth: 0, ..Options::default() };
        receipt(&notes, &options).claim(Fact::Reachability).to_string()
    };
    let cut = within(1);
    // The app's own tests open the other routes.
    let limit =
        "`--states` limit: this walk reached its limit of 1 before `/no-declared-route/x/x`";
    assert!(cut.contains("unknown") && cut.contains(limit), "{cut}");
    assert!(!cut.contains("refused"), "{cut}");
    let whole = within(3);
    assert!(whole.contains("every declared route is reached"), "{whole}");
}

const LOCAL: &str = r#"use ask from "local/desk"
component App:
  state asked = 0
  mutation reply as shape string
  action press:
    asked = asked + 1
    send reply = ask()
  view:
    column:
      button "Ask" press=press testId="ask"
      text `${asked}`
      if failed(reply):
        text "Failed" testId="failed"
      match reply:
        some(answer):
          text answer testId="answer"
        none:
          text "None"
"#;

/// The walk of an app that calls native code, with a test of the reply `json`.
fn native(source: &str, call: &str, json: &str) -> (Receipt, String) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let write = |path: &str, text: &str| std::fs::write(app.join(path), text).unwrap();
    std::fs::create_dir_all(app.join("modules/desk")).unwrap();
    write("app.json", r#"{"app":{"id":"test.desk","name":"Desk"},"packages":["local/desk"]}"#);
    write("modules/desk/module.contract", "module:\n  async ask() -> string\n");
    write("app.contract", source);
    let test = format!("test \"reply\":\n  answer call \"{call}\" with {json}\n  tap \"Ask\"\n");
    write("app.test.contract", &test);
    let r = receipt(app, &Options { depth: 2, ..Options::default() });
    let text = r.to_string();
    (r, text)
}

#[test]
fn an_authored_case_reads_the_sounds_beside_a_sequence() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    let write = |file: &str, bytes: &[u8]| std::fs::write(dir.path().join(file), bytes).unwrap();
    // 100 ms of 16-bit mono silence at 8 kHz.
    let mut wav = b"RIFF\x64\x06\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x40\x06\0\0".to_vec();
    wav.resize(44 + 1600, 0);
    write("assets/beat.wav", &wav);
    write(
        "app.contract",
        br#"sound "assets/beat.wav"
type Step = {
  beat: number, src: string, gain: number, group: string, note: number,
  velocity: number, channel: number, duration: number, haptic: string,
}
type Track = { beats: number, loops: number, offset: number, output: string, steps: Step[] }
component App:
  state playing = false
  derive tracks = [Track(beats=4, loops=0, offset=0, output="", steps=[Step(beat=1, src="assets/beat.wav", gain=1, group="", note=76, velocity=127, channel=9, duration=0.1, haptic="")])]
  action toggle:
    playing = !playing
  sequence click when playing:
    play(tracks, bpm=120)
  view:
    button "Start" press=toggle testId="toggle"
"#,
    );
    write(
        "app.test.contract",
        br#"test "beat":
  tap "toggle"
  expect sound has "assets/beat.wav" at 500 gain 1 by end ends 600
test "wrong gain":
  tap "toggle"
  expect sound has "assets/beat.wav" at 500 gain 0.5
"#,
    );
    let receipt = receipt(dir.path(), &Options { depth: 1, ..Options::default() });
    let outcome = |name: &str| {
        let mut claims = receipt.properties().iter();
        claims.find(|p| p.to_string().starts_with(name)).unwrap().outcome()
    };
    assert!(matches!(outcome("beat"), Outcome::Held { .. }), "{receipt}");
    assert!(matches!(outcome("wrong gain"), Outcome::False { .. }), "{receipt}");
}

/// The lowering check expects the shortcut labels of the walk's own compile on every machine: those
/// of its target, or of a program for no host.
#[test]
fn a_shortcut_label_validates_without_a_host() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"component App:
  state said = ""
  state chord = "Mod+J"
  derive label = formatShortcut("Physical+Mod+[")
  derive back = formatShortcut("Mod+[")
  derive chosen = formatShortcut(chord)
  action say:
    said = formatShortcut("Physical+Mod+S")
    chord = "Mod+L"
  view:
    column direction="rtl":
      text formatShortcut("Mod+[")
      text back
      button "Say" press=say
      text label
      text chosen
      text said
"#;
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let strings = dir.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    for lang in ["ar", "en"] {
        std::fs::write(strings.join(format!("{lang}.json")), r#"{"ok":"OK"}"#).unwrap();
    }
    for platform in [None, Some("ios"), Some("macos"), Some("windows"), Some("linux"), Some("web")]
    {
        let options = Options { platform, strict_lowering: true, ..Options::default() };
        let r = receipt(dir.path(), &options);
        let validated = r.world().iter().any(|line| line.contains("VM lowering validated"));
        assert!(validated, "{platform:?}: {r}");
    }
}

/// No app can answer for native code, so a call to it keeps no claim open, whether an app or
/// Exact owns the package. The failure and ordering checks still run on each call.
#[test]
fn a_native_call_beside_a_state_write_is_walked_for_each_package() {
    let browser = format!("{}/in-app-browser", "@exact");
    let exact = LOCAL
        .replace(
            "use ask from \"local/desk\"",
            &format!("use openBrowser, BrowserResult from \"{browser}\""),
        )
        .replace("as shape string", "as shape BrowserResult")
        .replace("ask()", "openBrowser(url=\"https://example.com\")")
        .replace("text answer ", "text `${answer.dismissed}` ");
    for (source, call, json, package) in [
        (LOCAL, "ask", "\"A\"", "local/desk"),
        (&exact, "openBrowser", "{\"dismissed\":true}", &browser),
    ] {
        let (r, text) = native(source, call, json);
        assert!(r.exit_ok(), "{text}");
        assert!(text.contains(" 0 false, 0 unknown, 2 not proven"), "{text}");
        assert!(text.contains(&format!("left the calls to {call} waiting")), "{text}");
        assert!(text.contains(&format!("an app cannot supply one: {package};")), "{text}");
        let results = r.claim(Fact::SingleResults).to_string();
        let schedules = "2 app-call schedules, 1 late, 2 duplicate, 1 newer-first (1 superseded)";
        assert!(results.contains(schedules), "{results}");
        let requests = r.claim(Fact::Requests).to_string();
        assert!(requests.contains("6 app-call failure outcomes"), "{requests}");
    }
    // A test fails the call of an Exact package to show that the failure view is missing.
    let hidden = exact.replace("if failed(reply)", "if asked > 9:\n        if failed(reply)");
    let hidden = hidden.replace("        text \"Failed\"", "          text \"Failed\"");
    let (r, text) = native(&hidden, "openBrowser", "{\"dismissed\":true}");
    assert_eq!(said(&r, Fact::Requests).0, "false", "{text}");
    // An answer whose failure the app does not show is still an open obligation.
    let (r, text) = native(&LOCAL.replace("if failed(reply)", "if asked > 9"), "ask", "\"A\"");
    assert!(!r.exit_ok(), "{text}");
    assert!(r.claim(Fact::Requests).to_string().contains("declare a named failure view"), "{text}");
}

#[path = "verify/failure_handlers.rs"]
mod failure_handlers;
#[path = "verify/native_model.rs"]
mod native_model;

/// A package operation without an answer has no mutation that `failed` could name.
#[test]
fn a_native_call_that_answers_nothing_asks_for_no_failure_view() {
    let source = r#"use cancelLocal from "{scope}/notifications"
component App:
  state asked = false
  action press:
    asked = true
    cancelLocal(id="a")
  view:
    column:
      button "Ask" press=press testId="ask"
      if asked:
        text "Asked"
"#
    .replace("{scope}", "@exact");
    let (r, text) = native(&source, "cancelLocal", "null");
    assert!(r.exit_ok(), "{text}");
    let requests = r.claim(Fact::Requests).to_string();
    assert!(requests.contains("which no app can show as failed: 1"), "{requests}");
}

/// A walk that merges nothing and is not cut is exhaustive within its depth; cut by its
/// budget, it is tested, and a walk that hides its cut is refused.
#[test]
fn seeded_a_cut_walk_says_tested() {
    let notes = tree().join("apps/notes");
    let whole = Options { merge: Merge::Path, depth: 2, ..Options::default() };
    let r = receipt(&notes, &whole);
    let w = walk(&r, Fact::Controls).unwrap();
    assert_eq!((w.cut, Evidence::of(w.clone()).kind()), (0, "exhaustive"), "{r}");
    let cut = Options { budget: 2, ..whole };
    cut_walk_says_tested(&receipt(&notes, &cut), 2).unwrap();
    let hidden = Options { seed: Some(Seed::CutClaimsWhole), ..cut };
    assert!(cut_walk_says_tested(&receipt(&notes, &hidden), 2).is_err());
}

/// The engine's panic on a refused URL, restored, makes no-runtime-error false: a fresh
/// session replays the inputs before it to the walk's state, and the last ends that session.
#[test]
fn seeded_a_restored_panic_is_false_and_replays() {
    let app = tree().join("apps/web-fixture/routes");
    let options = Options { depth: 2, ..seeded(Seed::RestoresPanic) };
    let r = receipt(&app, &options);
    false_and_replayed(&r, Fact::NoRuntimeError, &["open /items/1", "press node 28"]).unwrap();
    let line = r.claim(Fact::NoRuntimeError).to_string();
    assert!(line.contains("the engine panicked on 5 input sequences, first on `open /items/1; press node 28`: router URL is refused"), "{line}");
}

/// A counterexample that does not replay leaves the claim unknown, naming why.
#[test]
fn seeded_a_counterexample_that_does_not_replay_is_refused() {
    let r = receipt(&fixture("unnamed"), &seeded(Seed::Misplaced));
    assert!(false_and_replayed(&r, Fact::Controls, &["open /", "press clear"]).is_err());
    let line = r.claim(Fact::Controls).to_string();
    assert!(line.contains("unknown; needs a counterexample that replays (the counterexample `open /` does not replay"), "{line}");
}

/// A receipt without one fact's claim is refused, not printed.
#[test]
fn seeded_an_omitted_fact_is_refused() {
    let app = tree().join("apps/hello");
    let refused = verify(&app, &seeded(Seed::OmitsFact), exact_session::built_carrier(), None);
    let Err(exact_session_verify::Refusal::Failed(why)) = refused else {
        panic!("a receipt missing a fact")
    };
    assert!(why.contains("0 claims of `single-results`"), "{why}");
}

#[test]
fn the_receipt_serializes_each_claim_with_its_evidence() {
    let r = receipt(&fixture("unnamed"), &Options::default());
    let json: Value = serde_json::to_value(&r).unwrap();
    assert_eq!(json["scope"], "hostless");
    let controls = &json["claims"][4];
    assert_eq!(
        (controls["fact"].as_str(), controls["verdict"].as_str()),
        (Some("controls"), Some("false"))
    );
    assert_eq!(controls["evidence"]["kind"], "tested");
    assert_eq!(json["claims"][0]["verdict"], "held");
    let termination = &json["claims"][1];
    assert_eq!(termination["fact"], "termination");
    assert_eq!(termination["verdict"], "held");
    assert_eq!(termination["evidence"]["kind"], "checked");
    assert_eq!(termination["evidence"]["walk"]["validator"], "contract-termination");
}

fn refuses_unread_scene(r: &Receipt) -> Result<(), String> {
    let mut failed = vec![];
    for fact in [Fact::Controls, Fact::Reachability, Fact::Requests] {
        let claim = serde_json::to_value(r.claim(fact)).unwrap();
        let named = claim["assumes"].as_array().unwrap().iter().any(|why| {
            why.as_str().is_some_and(|s| s.contains("unsupported colour for background-color"))
        });
        if claim["verdict"] != "unknown" || !named {
            failed.push(format!(
                "{fact} {} without the unread wide-gamut colour record: {claim}",
                claim["verdict"]
            ));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

#[test]
fn an_unread_scene_keeps_its_claims_unknown_even_when_both_routes_were_seen() {
    let r = receipt(&fixture("unread-scene"), &Options::default());
    assert!(walk(&r, Fact::NoRuntimeError).unwrap().states > 2);
    refuses_unread_scene(&r).unwrap();
}

#[test]
fn seeded_skipping_the_unread_scene_is_refused_by_the_same_check() {
    let r = receipt(&fixture("unread-scene"), &seeded(Seed::SceneSkipsUnread));
    let rejected = refuses_unread_scene(&r).unwrap_err();
    for fact in [Fact::Controls, Fact::Reachability, Fact::Requests] {
        assert!(rejected.contains(&format!("{fact} \"held\"")), "{rejected}");
    }
    println!("seed refused: the unread wide-gamut colour record was hidden and three claims reported held");
}

#[test]
fn termination_checks_the_widget_choice_and_activity_state_admitted_by_the_manifest() {
    let cases = [
        (
            include_str!("../../../contract/cli/tests/fixtures/termination/widget.txt"),
            include_str!("../../../contract/cli/tests/fixtures/termination/widget.json"),
            "widget",
            "snapshot_configuration",
        ),
        (
            include_str!("../../../contract/cli/tests/fixtures/termination/activity.txt"),
            r#"{"app":{"id":"example.bounds","name":"Bounds"},
                "live_activities":[{"kind":"bounds","component":"Activity",
                "state":"State","preview":{"items":[1,2]},"push":true}]}"#,
            "activity",
            "snapshot_state",
        ),
    ];
    let mut failures = Vec::new();
    for (source, manifest, kind, input) in cases {
        let app = std::env::temp_dir().join(format!("exact-verify-{kind}-{}", std::process::id()));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("app.contract"), source).unwrap();
        std::fs::write(app.join("app.json"), manifest).unwrap();
        let observed = receipt(&app, &Options::default());
        let capped = match kind {
            "widget" => source
                .replace("range(65535)", "range(min(65535, 1))")
                .replace("mode.split", "mode.slice(0, 1).split"),
            "activity" => source.replace("items.join", "items.slice(0, 1).join"),
            _ => unreachable!(),
        };
        assert_ne!(source, capped);
        std::fs::write(app.join("app.contract"), capped).unwrap();
        let repaired = receipt(&app, &Options::default());
        std::fs::remove_dir_all(&app).unwrap();
        let claim = serde_json::to_value(observed.claim(Fact::Termination)).unwrap();
        let fixed = serde_json::to_value(repaired.claim(Fact::Termination)).unwrap();
        assert_eq!(fixed["verdict"], "held", "{kind}: {fixed}");
        let detail = fixed["detail"].as_str().unwrap();
        assert!(detail.contains("1 main") && detail.contains(&format!("1 {kind}")), "{detail}");
        println!("{kind}: {claim}");
        let obligation = claim["obligation"].as_str().unwrap_or("");
        if claim["verdict"] != "unknown"
            || !obligation.contains(&format!("{kind} `bounds`"))
            || !obligation.contains(input)
            || !obligation.contains("app.contract:")
        {
            failures.push(format!("{kind}: {claim}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn termination_requires_independent_render_body_coverage() {
    let app = fixture("termination-within-bound");
    let normal = receipt(&app, &Options::default());
    let omitted = receipt(&app, &seeded(Seed::TerminationOmitsRender));
    let normal = serde_json::to_value(normal.claim(Fact::Termination)).unwrap();
    let omitted = serde_json::to_value(omitted.claim(Fact::Termination)).unwrap();
    assert_eq!(normal["verdict"], "held", "{normal}");
    assert_eq!(omitted["verdict"], "unknown", "{omitted}");
    let obligation = omitted["obligation"].as_str().unwrap();
    for part in [
        "main entry `app`",
        "app.contract",
        "render bindings (0 of 12 visited)",
        "This is a fault in the analysis, not in the app.",
        "Report this coverage mismatch",
    ] {
        assert!(obligation.contains(part), "missing {part:?}: {omitted}");
    }
    println!("{omitted}");
}

#[test]
fn seeded_unmapped_entry_keeps_termination_open() {
    let app =
        std::env::temp_dir().join(format!("exact-verify-unmapped-entry-{}", std::process::id()));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(
        app.join("app.contract"),
        include_str!("../../../contract/cli/tests/fixtures/termination/widget.txt"),
    )
    .unwrap();
    std::fs::write(
        app.join("app.json"),
        include_str!("../../../contract/cli/tests/fixtures/termination/widget.json"),
    )
    .unwrap();
    let observed = receipt(&app, &seeded(Seed::TerminationUnmappedEntry));
    std::fs::remove_dir_all(&app).unwrap();
    let claim = observed.claim(Fact::Termination);
    let Outcome::Unknown { obligation } = claim.outcome() else {
        panic!("expected unknown for unmapped widget, got {claim}");
    };
    assert!(obligation.contains("widget `bounds`") && obligation.contains("source map"), "{claim}");
    states_every_fact(&observed).unwrap();
}

#[test]
fn a_package_shape_needs_no_provider_but_a_call_does_even_before_the_walk_makes_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let write = |path: &str, text: &str| std::fs::write(app.join(path), text).unwrap();
    std::fs::create_dir_all(app.join("node_modules/meter")).unwrap();
    write("app.json", r#"{"app":{"id":"test.reading","name":"Reading"},"packages":["meter"]}"#);
    write("package.json", r#"{"name":"reading","dependencies":{"meter":"1.0.0"}}"#);
    write("node_modules/meter/package.json", r#"{"name":"meter","exports":"./exact.json"}"#);
    write(
        "node_modules/meter/exact.json",
        r#"{"kind":"interface","name":"meter","shapes":{"Reading":{"label":"string"}},"names":[{"send":"inspect","answers":"Reading"}]}"#,
    );
    let source = r#"use Reading from "meter"
component App:
  state sample: Reading = Reading(label="Ready")
  view:
    text sample.label
"#;
    let opts = Options { depth: 0, ..Options::default() };
    write("app.contract", source);
    let shape = receipt(app, &opts);
    assert!(
        shape.world().iter().any(|s| s.contains("interface `meter` declares names")),
        "{shape}"
    );
    assert!(!shape.to_string().contains("protocol-coverage: not proven"), "{shape}");
    write(
        "app.contract",
        r#"use Reading, inspect from "meter"
component App:
  mutation result as shape Reading
  action read:
    send result = inspect()
  view:
    button "Read" press=read
"#,
    );
    let Err(exact_session_verify::Refusal::Unsupported(why)) =
        verify(app, &opts, exact_session::built_carrier(), None)
    else {
        panic!("the host-only operation must still require a provider")
    };
    assert!(why.contains("call to `inspect` from `meter`"), "{why}");

    std::fs::create_dir_all(app.join("modules/desk")).unwrap();
    write("app.json", r#"{"app":{"id":"test.desk","name":"Desk"},"packages":["local/desk"]}"#);
    write("modules/desk/module.contract", "module:\n  async ask() -> string\n");
    write("app.contract", LOCAL);
    let call = receipt(app, &opts);
    assert!(
        call.world().iter().any(|s| s.contains("not modeled: native module `local/desk`")),
        "{call}"
    );
    assert!(call.to_string().contains("protocol-coverage: not proven"), "{call}");
}

/// Stands in for the TypeScript build of an `app.ts` that exports `quote`.
fn quote(_: TypeScriptInput) -> Result<Vec<u8>, String> {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let script = "function quote() { return \"A\"; }\nexport { quote };";
    let range = script.find("export").unwrap()..script.len();
    let names = [("quote".into(), "quote".into())];
    let bundle = BundleInput::admit(script, range.clone(), &names).unwrap();
    Ok(compile_bundle("app.ts", &bundle, Some(range)).unwrap().bytes)
}

#[test]
fn a_native_read_stays_pending_beside_an_app_source() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let write = |path: &str, text: &str| std::fs::write(app.join(path), text).unwrap();
    std::fs::create_dir_all(app.join("modules/desk")).unwrap();
    write("app.json", r#"{"app":{"id":"test.desk","name":"Desk"},"packages":["local/desk"]}"#);
    write("modules/desk/module.contract", "module:\n  read lookup() -> string\n");
    write("app.ts", "export function quote(): string { return \"A\"; }");
    write(
        "app.contract",
        r#"use lookup from "local/desk"
component App:
  resource account = lookup() as shape string else empty()
  resource title = quote() as shape string else empty()
  state retries = 0
  action retry:
    retries = retries + 1
    refresh account
  view:
    column:
      if failed(title):
        text "No title" testId="no-title"
      else:
        text title
      text `${retries}`
      if failed(account):
        button "Retry" press=retry testId="retry"
"#,
    );
    let build = AppBuilder { typescript: quote, web: |_, _, _| false };
    let r = receipt(app, &Options { depth: 2, build: Some(build), ..Options::default() });
    assert!(r.to_string().contains("left the calls to lookup waiting"), "{r}");
    assert!(r.exit_ok(), "{r}");
}

/// A call, a view, a surface or an import in `app.ts` puts a package in scope. Its types and an
/// operation that nothing calls do not.
#[test]
fn a_schema_package_is_in_scope_only_when_the_app_uses_it() {
    let view = |uses: &str, node: &str| format!("{uses}\ncomponent App:\n  view:\n    {node}\n");
    let ask = "module:\n  async ask() -> string\n";
    let gauge = "module:\n  view desk-gauge:\n    prop level: number\n";
    let notifications = format!("{}/notifications", "@exact");
    let shader = format!("{}/shader", "@exact");
    let desk = "local/desk";
    let cases = [
        (
            &*notifications,
            "",
            view(&format!("use PushSubscription from \"{notifications}\""), "text \"A\""),
            false,
        ),
        (desk, ask, view("use ask from \"local/desk\"", "text \"A\""), false),
        (
            &notifications,
            "",
            format!(
                "use cancelLocal from \"{notifications}\"\ncomponent App:\n  action cancel:\n    cancelLocal(id=\"a\")\n  view:\n    button \"Cancel\" press=cancel\n"
            ),
            true,
        ),
        (
            desk,
            gauge,
            view("use desk-gauge as desk-dial from \"local/desk\"", "desk-dial level=2 width=100 height=100"),
            true,
        ),
        (
            &shader,
            "",
            view(&format!("use ShaderState from \"{shader}\""), "text \"A\""),
            false,
        ),
        (
            &shader,
            "",
            view(
                &format!("use shader as wgsl from \"{shader}\""),
                "canvas surface=wgsl(src=\"assets/fog.wgsl\") width=100 height=100",
            ),
            true,
        ),
        (
            desk,
            ask,
            "component App:\n  resource said = quote() as shape string else empty()\n  view:\n    text said\n"
                .into(),
            true,
        ),
    ];
    for (package, module, source, in_scope) in cases {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path();
        let write = |path: &str, text: &str| std::fs::write(app.join(path), text).unwrap();
        let manifest =
            format!(r#"{{"app":{{"id":"test.desk","name":"Desk"}},"packages":["{package}"]}}"#);
        write("app.json", &manifest);
        if !module.is_empty() {
            std::fs::create_dir_all(app.join("modules/desk")).unwrap();
            write("modules/desk/module.contract", module);
        }
        if source.contains("quote()") {
            write(
                "app.ts",
                "import { ask } from \"local/desk\";\nexport const quote = async (): Promise<string> => await ask();\n",
            );
        }
        write("app.contract", &source);
        let build = AppBuilder { typescript: quote, web: |_, _, _| false };
        let r = receipt(app, &Options { depth: 0, build: Some(build), ..Options::default() });
        let has = |line: String| r.world().iter().any(|s| s.contains(&line));
        assert_eq!(has(format!("not modeled: native module `{package}`")), in_scope, "{source}{r}");
        assert_eq!(has(format!("interface `{package}` declares names")), !in_scope, "{source}{r}");
    }
}

/// Each platform calls its own command, and the Android arm is one that no other host can run.
#[test]
fn a_walk_requires_only_the_calls_that_its_platform_reaches() {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        std::fs::write(app.path().join(name), text.replace("{scope}", "@exact")).unwrap()
    };
    write(
        "app.json",
        r#"{"app":{"id":"test.arms","name":"Arms"},
            "packages":["{scope}/in-app-browser","{scope}/translation"]}"#,
    );
    write(
        "app.contract",
        r#"use { openBrowser, BrowserResult } from "{scope}/in-app-browser"
use { translationStatus } from "{scope}/translation"
type Host = { platform: string }
component App:
  resource host = exactPage() as shape Host
  mutation page as shape BrowserResult
  mutation known as shape string
  state wide = false
  action browse:
    send page = openBrowser(url="https://example.com")
  action find:
    send known = translationStatus(source="en", target="ja")
  action widen:
    wide = !wide
  view:
    column:
      if host.platform == "macos":
        button "Browse" press=browse testId="browse"
      elif host.platform == "ios":
        button "Find" press=find testId="find"
      elif host.platform == "android":
        text "Down" writing-mode="vertical-rl" testId="down"
      if wide:
        text "Wide" testId="wide"
      else:
        text "Narrow" testId="narrow"
      button "Widen" press=widen testId="widen"
"#,
    );
    let ordinary = r#"test "both sides":
  expect tree has "narrow"
  tap "widen"
  expect tree has "wide"
"#;
    const BROWSE: &str = r#"test "browse":
  answer call "openBrowser" with {"dismissed":true}
  tap "browse"
  expect tree has "browse"
"#;
    write("app.test.contract", ordinary);
    let on = |platform| receipt(app.path(), &Options { platform, ..Options::default() });
    for (platform, called) in
        [(Some("macos"), "openBrowser"), (Some("ios"), "translationStatus"), (None, "")]
    {
        let receipt = on(platform);
        let text = receipt.to_string();
        for call in ["openBrowser", "translationStatus"] {
            let named = text.contains(&format!("left the calls to {call} waiting"));
            assert_eq!(named, call == called, "{platform:?}: {text}");
        }
        // The call that waits makes another state of each side.
        let states = if called.is_empty() { 2 } else { 4 };
        assert_eq!(walk(&receipt, Fact::NoRuntimeError).unwrap().states, states, "{text}");
        let both = receipt.properties().iter().find(|p| p.to_string().contains("both sides"));
        assert!(matches!(both.unwrap().outcome(), Outcome::Held { .. }), "{text}");
    }

    // A test answers only the calls that its platform reaches.
    write("app.test.contract", &format!("{ordinary}{BROWSE}"));
    let receipt = on(Some("macos"));
    let browsed = receipt.properties().iter().find(|p| p.to_string().starts_with("browse:"));
    assert!(matches!(browsed.unwrap().outcome(), Outcome::Held { .. }), "{receipt}");
    let ios = Options { platform: Some("ios"), ..Options::default() };
    let refused = verify(app.path(), &ios, exact_session::built_carrier(), None);
    assert!(matches!(refused, Err(Refusal::NoApp(why)) if why.contains("openBrowser")));
}

/// The route's scroller stands in the arm of another platform, so the program is compiled whole.
#[test]
fn a_program_compiled_whole_is_compared_whole() {
    let app = tempfile::tempdir().unwrap();
    let source = r#"routes nav:
  home "/"
type Host = { platform: string }
component App:
  resource host = exactPage() as shape Host
  state count = 0
  action more:
    if host.platform == "macos":
      count = min(count + 1, 2)
    else:
      count = min(count + 2, 4)
  view:
    main navigationKey="root" navigationBack="back" width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=e.id navigationScroll="feed" width="100%" height="100%":
          button "More" press=more testId="more"
          if host.platform == "macos":
            scroll id="feed" flex=1 min-height=0:
              text "Feed"
"#;
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    for platform in [None, Some("ios"), Some("macos")] {
        let receipt = receipt(app.path(), &Options { platform, depth: 2, ..Options::default() });
        let text = receipt.to_string();
        assert!(!text.contains("vm-lowering:"), "{platform:?}: {text}");
    }
}

#[test]
fn a_tool_needs_an_answer_only_when_called() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let write = |name: &str, text: &str| std::fs::write(app.join(name), text).unwrap();
    let source = r#"component App:
  mutation reply as shape string
  derive room = match reply { case some(r) => r, case none => "" }
  tool joinRoom writes "Join a room" = join
    returns room
  action join(name: string):
    send reply = book(name)
  view:
    text room
"#;
    let http = r#"source book(name: string) -> string:
  url "https://example.test/rooms"
  method POST
  body json
"#;
    for (declaration, answer, missing) in [
        (
            http,
            r#"answer fetch "https://example.test/rooms" with 200 "\"Tea\"""#,
            "POST https://example.test/rooms",
        ),
        ("", r#"answer call "book" with "Tea""#, "book"),
    ] {
        write("app.contract", &format!("{declaration}{source}"));
        write(
            "app.test.contract",
            &format!(
                r#"test "book":
  {answer}
  call tool "joinRoom" with {{"name":"Tea"}} returns "Tea"
test "missing":
  call tool "joinRoom" with {{"name":"Tea"}}
"#
            ),
        );
        let carrier = std::sync::Arc::new(|_: &Path| panic!("started a data program"));
        let r = verify(app, &Options::default(), carrier, None).unwrap();
        assert_eq!(r.properties()[0].verdict(), "held", "{r}");
        let Outcome::Unknown { obligation } = r.properties()[1].outcome() else { panic!("{r}") };
        assert!(obligation.contains(missing), "{r}");
    }
}

/// A command that only a host runs leaves one claim open and the rest of the walk whole.
#[test]
fn a_host_command_is_listed_and_does_not_stop_the_walk() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = r#"type Page = {
  platform: string,
}
component App:
  resource page = exactPage() as shape Page
  state count = 0
  action save():
    if count == 0:
      saveFile("doc", text="A", suggestedName="a.txt")
    else:
      share(text="A")
    count = count + 1
  view:
    column:
      text `${count}`
      button "Save" press=save
"#;
    let manifest = r#"{"app":{"id":"test.save","name":"Save"}}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(app.join("app.contract"), source).unwrap();
    let opts = Options { depth: 2, ..Options::default() };
    let r = receipt(app, &opts);
    assert!(r.exit_ok(), "{r}");
    assert!(walk(&r, Fact::NoRuntimeError).unwrap().states > 1, "{r}");
    let text = r.to_string();
    let listed = text.lines().find(|line| line.starts_with("host-commands: not proven"));
    let listed = listed.unwrap_or_else(|| panic!("{r}"));
    assert!(listed.contains("`saveFile`") && listed.contains("`share`"), "{listed}");
    // The branch of another platform leaves its command out.
    let platform = source.replace("if count == 0:", "if page.platform == \"macos\":");
    std::fs::write(app.join("app.contract"), platform).unwrap();
    let r = receipt(app, &Options { platform: Some("macos"), depth: 2, ..Options::default() });
    let text = r.to_string();
    let listed = text.lines().find(|line| line.starts_with("host-commands: not proven"));
    let listed = listed.unwrap_or_else(|| panic!("{r}"));
    assert!(listed.contains("`saveFile`") && !listed.contains("`share`"), "{listed}");
    // Another construct that the walk cannot run still refuses the app.
    let drawn = source.replace("      text `${count}`", "      box -exact-material=\"thin\"");
    std::fs::write(app.join("app.contract"), drawn).unwrap();
    let refused = verify(app, &opts, exact_session::built_carrier(), None);
    assert!(refused.is_err(), "{:?}", refused.map(|r| r.to_string()));
}

/// Every rule is on the receipt, also one with a form that only `contract verify` checks and one
/// that shares its name with another rule.
#[test]
fn every_authored_property_has_a_claim() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = r#"component App:
  state n = 1
  derive half = floor(n / 2)
  action dec:
    n = n - 1
  view:
    column:
      text `${n} ${half}`
      button "Less" press=dec testId="less"
"#;
    let check = |source: &str, rules: &str| {
        std::fs::write(app.join("app.contract"), source).unwrap();
        std::fs::write(app.join("app.test.contract"), rules).unwrap();
        receipt(app, &Options { depth: 2, ..Options::default() })
    };
    let verdicts = |r: &Receipt| {
        let said = r.properties().iter().map(|p| serde_json::to_value(p).unwrap());
        Vec::from_iter(said.map(|p| format!("{}: {}", p["fact"], p["verdict"]).replace('"', "")))
    };

    // None of these rules changes the exit status.
    let r = check(
        source,
        r#"always "bound":
  expect state n >= 1
always "derived":
  expect state half >= 0
never refuses "dec"
after "dec" "focus":
  only writes n
  command focus "less"
  expect state n == old - 1
after "dec" "decrement":
  expect state n == old - 1
  command focus "less"
always "twice":
  expect n <= 1
"#,
    );
    let want = [
        "bound: not-proven",
        "derived: not-proven",
        "dec: not-proven",
        "focus: not-proven",
        "decrement: not-proven",
        "twice: held",
    ];
    assert_eq!(verdicts(&r), want, "{r}");
    assert!(r.exit_ok(), "{r}");
    assert!(r.to_string().contains("does not check `expect state`"), "{r}");
    for claim in &r.properties()[3..5] {
        let Outcome::NotProven { reason } = claim.outcome() else { panic!("{r}") };
        assert!(reason.contains("`command`") && reason.contains("`expect state`"), "{r}");
    }

    // A line that is checked decides the rule when it breaks.
    let r = check(
        source,
        r#"always "twice":
  expect n <= 1
always "twice":
  expect n >= 1
after "dec" "focus":
  expect n >= 1
  command focus "less"
always "no lines":
"#,
    );
    let want = ["twice: held", "twice: false", "focus: false", "no lines: unknown"];
    assert_eq!(verdicts(&r), want, "{r}");

    let r = check(
        source,
        r#"after "dec" "frame":
  writes none
  command focus "less"
"#,
    );
    assert_eq!(verdicts(&r), ["frame: unknown"], "{r}");
    assert!(!r.exit_ok(), "{r}");

    // No command checks these forms inside a component.
    let inline = r#"  never refuses "dec"
  always "bound":
    expect state n >= 1
  after "dec" "focus":
    command focus "less"
  view:
"#;
    let r = check(&source.replace("  view:\n", inline), "");
    assert_eq!(verdicts(&r), ["dec: unknown", "bound: unknown", "focus: unknown"], "{r}");
    assert!(!r.exit_ok(), "{r}");
    for (claim, form) in r.properties().iter().zip(["never refuses", "expect state", "command"]) {
        let Outcome::Unknown { obligation } = claim.outcome() else { panic!("{r}") };
        assert_eq!(
            obligation,
            &format!("move `{form}` to `app.test.contract` and run `contract verify`")
        );
    }
}

#[test]
fn after_lines_agree_together_and_apart() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::write(
        app.join("app.contract"),
        r#"component App:
  state n = 1
  action dec:
    n = n - 1
  view:
    column:
      text `${n}`
      button "Less" press=dec testId="less"
"#,
    )
    .unwrap();
    // A replayed failure decides a conjunction even if another line is unresolved.
    let walked = "expect n * n >= 0";
    let lines = [
        ("only writes n", "held"),
        ("expect n * n >= 1", "false"),
        (walked, "held"),
        ("writes none", "unknown"),
        ("expect floor(n) == n", "unknown"),
        ("expect n == old(n) - 1", "held"),
        ("command focus \"less\"", "not-proven"),
        ("expect state n == old - 1", "not-proven"),
    ];
    let order = ["held", "not-proven", "unknown", "false"];
    let rank = |v: &str| order.iter().position(|&x| x == v).unwrap();
    let mut rules = String::new();
    let mut expected = Vec::new();
    for (i, (line, verdict)) in lines.iter().enumerate() {
        rules.push_str(&format!("after \"dec\" \"single {i}\":\n  {line}\n"));
        expected.push((*verdict, *line == walked));
        for (j, (other, second)) in lines.iter().enumerate() {
            if i != j {
                rules.push_str(&format!("after \"dec\" \"pair {i} {j}\":\n  {line}\n  {other}\n"));
                let want = order[rank(verdict).max(rank(second))];
                expected.push((want, *line == walked || *other == walked));
            }
        }
    }
    std::fs::write(app.join("app.test.contract"), &rules).unwrap();
    let r = receipt(app, &Options { depth: 2, ..Options::default() });
    assert_eq!(r.properties().len(), expected.len(), "{r}");
    for (claim, (want, uses_walk)) in r.properties().iter().zip(expected) {
        assert_eq!(claim.verdict(), want, "{claim:?}");
        if want == "held" && uses_walk {
            assert!(matches!(
                claim.outcome(),
                Outcome::Held { evidence: Evidence::Tested(_) | Evidence::Exhaustive(_) }
            ));
        }
        if want == "false" {
            assert!(claim.detail().contains("n=0"), "{claim:?}");
        }
    }
}

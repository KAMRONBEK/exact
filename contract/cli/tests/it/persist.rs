//! `state … persist` (LLP 1116 D5): a root state the store keeps across
//! launches — restored before the first frame where it still fits its type,
//! written when changed by a commit that stands.

use crate::{
    scratch::Scratch,
    source::{boxed, Source},
};
use exact_kernel::Kernel;
use exact_plan::{PersistScope, Value};
use exact_runner::{Runner, StoreWrite};

const SRC: &str = r#"
component App
  state tipPercent = 18 persist
  state units = "metric" persist
  state seen = none persist
  state recent = [1, 2] persist
  state zero = 0
  action tip(n: number)
    tipPercent = n
  action convert
    units = units == "metric" ? "imperial" : "metric"
    seen = some(units)
  action add
    recent = recent.concat([-1.5])
  action refuse
    tipPercent = 99
    zero = 1 / zero
  view
    column
      text "{tipPercent}% {units}" testId="t"
"#;

#[test]
fn forget_requires_a_persisted_root_state() {
    let src = "component App\n  state theme = \"light\" persist\n  derive color = theme\n  action clear\n    forget theme\n  view\n    button \"Clear\" press=clear\n";
    assert!(
        contract::compile_path_source_all(std::path::Path::new("app.contract"), src, false).is_ok()
    );
    for (input, id, name) in [
        (src.replace(" persist", ""), "type-forget-state", "theme"),
        (
            src.replace("forget theme", "forget color"),
            "type-forget-state",
            "color",
        ),
        (
            format!(
                "component Root\n  view\n    App()\n{}",
                src.replace(" persist", "")
            ),
            "type-forget-state",
            "theme",
        ),
    ] {
        let Err(errors) =
            contract::compile_path_source_all(std::path::Path::new("app.contract"), &input, false)
        else {
            panic!("build accepted {input}")
        };
        assert_eq!(errors.len(), 1, "{errors:?}");
        let error = &errors[0];
        assert_eq!(error.id, id, "{error}");
        assert!(error.message.contains(name), "{error}");
    }
    let child = format!("component Root\n  view\n    App()\n{src}");
    let Err(errors) =
        contract::compile_path_source_all(std::path::Path::new("app.contract"), &child, false)
    else {
        panic!("build accepted {child}")
    };
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().any(|e| e.id == "type-persist-child"));
    let reset = errors.iter().find(|e| e.id == "type-forget-state").unwrap();
    assert!(reset.message.starts_with("`forget theme`"), "{reset}");
}

#[test]
fn forget_targets_state_even_when_a_parameter_has_its_name() {
    let src = "component App\n  state theme = \"light\" persist\n  action pick(next: string)\n    theme = next\n  action clear(theme: string)\n    if theme == \"\"\n      forget theme\n  view\n    button \"Reset\" press=clear(\"\")\n";
    let plan = contract::compile(src).unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.act("pick", vec![Value::str("dark")]).unwrap();
    assert_eq!(r.persisted("theme"), Some(Value::str("dark")));
    r.take_store_writes();
    r.act("clear", vec![Value::str("")]).unwrap();
    assert_eq!(r.slot("theme"), Some(&Value::str("light")));
    assert_eq!(r.persisted("theme"), None);
    assert_eq!(
        r.take_store_writes(),
        vec![StoreWrite {
            durable: false,
            name: "exact.state.theme".into(),
            value: None,
        }]
    );
}

#[test]
fn contract_test_and_gui_builds_accept_forget_and_the_terminal_refuses_it() {
    let dir = Scratch::new(format!("forget-validation-{}", std::process::id()));
    let app = dir.join("app.contract");
    let test = dir.join("app.test.contract");
    std::fs::write(
        &app,
        r#"shape Saved
  ok: bool

component App
  state theme = "system" persist
  mutation save as shape Saved
  action reset
    forget theme
    send save = saveChoice(theme)
  view
    button "Reset" press=reset
"#,
    )
    .unwrap();
    std::fs::write(
        &test,
        "test \"reset\"\n  expect sent saveChoice times == 0\n",
    )
    .unwrap();
    let command = |verb, path: &std::path::Path, args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .arg(verb)
            .arg(path)
            .args(args)
            .output()
            .unwrap()
    };
    let output = command("test", &test, &[]);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for args in [&["--json"][..], &["--surface", "gui", "--json"]] {
        let output = command("build", &app, args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    // The terminal host keeps no store, so a `forget` there would remove nothing.
    let output = command("build", &app, &["--surface", "terminal", "--json"]);
    let said = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{said}");
    assert!(said.contains("lower-forget-host"), "{said}");
}

fn boot(snapshot: Vec<(&str, &str)>) -> Runner<Source> {
    let plan = contract::compile(SRC).unwrap();
    let snapshot = snapshot
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
        .collect();
    Runner::boot_stored(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        snapshot,
        Default::default(),
        "/",
    )
    .unwrap()
}

fn kept(writes: Vec<StoreWrite>) -> Vec<(String, Vec<u8>)> {
    writes
        .into_iter()
        .map(|w| {
            (
                w.name,
                w.value.expect("a persisted state is never forgotten"),
            )
        })
        .collect()
}

fn pair(name: &str, value: &str) -> (String, Vec<u8>) {
    (format!("exact.state.{name}"), value.as_bytes().to_vec())
}

#[test]
fn a_fresh_launch_stores_nothing_until_a_state_changes() {
    let mut r = boot(vec![]);
    assert_eq!(r.slot("tipPercent"), Some(&Value::Number(18.0)));
    assert!(
        r.take_store_writes().is_empty(),
        "an untouched persisted state stays absent from the store"
    );
    assert_eq!(r.persisted("tipPercent"), None);
    assert_eq!(r.persisted("units"), None);
    assert!(!r.journal().any(|l| l.ends_with("store exact.state.units")));

    // Committing the initial value itself leaves it unstored.
    r.act("tip", vec![Value::Number(18.0)]).unwrap();
    assert!(r.take_store_writes().is_empty());
    assert_eq!(r.persisted("tipPercent"), None);

    // Leaving the initial value stores it, and returning to it stores the return.
    r.act("tip", vec![Value::Number(22.0)]).unwrap();
    assert_eq!(kept(r.take_store_writes()), vec![pair("tipPercent", "22")]);
    r.act("tip", vec![Value::Number(18.0)]).unwrap();
    assert_eq!(kept(r.take_store_writes()), vec![pair("tipPercent", "18")]);
    assert_eq!(r.persisted("tipPercent"), Some(Value::Number(18.0)));
    assert_eq!(r.persisted("units"), None);
}

#[test]
fn a_commit_writes_what_changed_and_a_refused_one_writes_nothing() {
    let mut r = boot(vec![]);
    r.take_store_writes();
    r.act("tip", vec![Value::Number(22.0)]).unwrap();
    assert_eq!(kept(r.take_store_writes()), vec![pair("tipPercent", "22")]);
    r.act("tip", vec![Value::Number(22.0)]).unwrap();
    assert!(
        r.take_store_writes().is_empty(),
        "an unchanged value is not written again"
    );
    assert!(r.act("refuse", vec![]).is_err());
    assert!(r.take_store_writes().is_empty());
    assert_eq!(r.persisted("tipPercent"), Some(Value::Number(22.0)));
}

#[test]
fn the_next_launch_reads_back_what_the_last_kept() {
    let mut first = boot(vec![]);
    first.act("tip", vec![Value::Number(-0.0)]).unwrap();
    first.act("convert", vec![]).unwrap();
    first.act("add", vec![]).unwrap();
    let snapshot = first.store().snapshot();
    assert!(snapshot.contains(&pair("tipPercent", "-0")));
    assert!(snapshot.contains(&pair("recent", "[1,2,-1.5]")));
    let plan = contract::compile(SRC).unwrap();
    let second = Runner::boot_stored(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        snapshot,
        Default::default(),
        "/",
    )
    .unwrap();
    let tip = second.slot("tipPercent").unwrap().as_number().unwrap();
    assert!(tip == 0.0 && tip.is_sign_negative(), "{tip}");
    assert_eq!(second.slot("units"), Some(&Value::str("imperial")));
    assert_eq!(
        second.slot("seen"),
        Some(&Value::Option(Some(Value::str("metric").into())))
    );
    assert_eq!(second.persisted("recent"), second.slot("recent").cloned());
}

#[test]
fn window_state_is_restored_only_from_its_window_survives_a_peer_refresh_and_follows_its_tab() {
    let source = SRC.replace("18 persist", "18 persist window");
    let new_window = |snapshot| {
        Runner::boot_stored(
            contract::compile(&source).unwrap().redecode().unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            snapshot,
            Default::default(),
            "/",
        )
        .unwrap()
    };
    let shared = pair("tipPercent", "40");
    let window = pair("#window.tipPercent", "25");
    let mut first = new_window(vec![shared.clone(), window.clone()]);
    let mut second = new_window(vec![shared]);
    assert_eq!(first.slot("tipPercent"), Some(&Value::Number(25.0)));
    assert_eq!(second.slot("tipPercent"), Some(&Value::Number(18.0)));

    second.act("tip", vec![Value::Number(30.0)]).unwrap();
    second.act("convert", vec![]).unwrap();
    first.take_store_writes();
    first.adopt_store(second.store().snapshot()).unwrap();
    assert_eq!(first.slot("units"), Some(&Value::str("imperial")));
    assert_eq!(first.slot("tipPercent"), Some(&Value::Number(25.0)));
    assert!(first.store().snapshot().contains(&window));
    assert!(first.take_store_writes().is_empty());
    first.adopt_store(Vec::new()).unwrap();
    assert_eq!(first.slot("units"), Some(&Value::str("metric")));
    assert_eq!(first.persisted("units"), None);
    assert_eq!(first.persisted("tipPercent"), Some(Value::Number(25.0)));
    assert!(
        first.take_store_writes().is_empty(),
        "a peer removal restores the initial value and never writes it back"
    );

    // The frames of one web tab share its `sessionStorage`: another frame's
    // window values and removals reach this one, and its shared ones do not.
    first
        .store_changed(
            vec![
                pair("#window.tipPercent", "30"),
                pair("units", "\"imperial\""),
            ],
            PersistScope::Window,
            None,
        )
        .unwrap();
    assert_eq!(first.slot("tipPercent"), Some(&Value::Number(30.0)));
    assert_eq!(first.slot("units"), Some(&Value::str("metric")));
    first
        .store_changed(Vec::new(), PersistScope::Window, None)
        .unwrap();
    assert_eq!(first.slot("tipPercent"), Some(&Value::Number(18.0)));
    assert_eq!(first.persisted("tipPercent"), None);
    assert!(first.take_store_writes().is_empty());
}

#[test]
fn a_stored_value_of_another_shape_keeps_the_initial_value_and_says_so() {
    let mut r = boot(vec![
        ("exact.state.tipPercent", "\"eighteen\""),
        ("exact.state.units", "\"imperial\""),
        ("exact.state.recent", "[1,\"x\"]"),
        ("exact.state.seen", "{not json"),
        ("exact.state.gone", "1"),
    ]);
    assert_eq!(r.slot("tipPercent"), Some(&Value::Number(18.0)));
    assert_eq!(r.slot("units"), Some(&Value::str("imperial")));
    assert_eq!(r.slot("seen"), Some(&Value::Option(None)));
    let lines: Vec<&str> = r
        .journal()
        .filter(|l| l.contains("persisted state"))
        .collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].ends_with(
        "persisted state tipPercent: the stored value does not fit number: the initial value stands"
    ));
    assert!(lines[1].contains("seen: the stored value does not fit option<string>"));
    assert!(lines[2].contains("recent: the stored value does not fit number[]"));
    // The store mirrors the state again from the boot on.
    assert_eq!(
        kept(r.take_store_writes()),
        vec![
            pair("tipPercent", "18"),
            pair("seen", "null"),
            pair("recent", "[1,2]")
        ]
    );
}

/// An enum is a string with a vocabulary: it persists, and a stored member
/// a later version dropped falls back to the initializer.
#[test]
fn enum_settings_persist_and_a_dropped_member_keeps_the_initial_value() {
    // The second member is the one `dim` chooses.
    let src = |other: &str| {
        format!(
            r#"
component App
  state mode: enum<"light", "{other}"> = "light" persist
  state chosen: option<enum<"light", "{other}">> = some("light") persist
  state modes: enum<"light", "{other}">[] = ["light"] persist
  action dim
    mode = "{other}"
    chosen = some("{other}")
    modes = ["light", "{other}"]
  view
    text "Settings"
"#
        )
    };
    let boot = |src: &str, snapshot| {
        Runner::boot_stored(
            contract::compile(src).unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            snapshot,
            Default::default(),
            "/",
        )
        .unwrap()
    };
    let mut first = boot(&src("dark"), vec![]);
    first.act("dim", vec![]).unwrap();
    let snapshot = first.store().snapshot();
    assert!(snapshot.contains(&pair("mode", "\"dark\"")));
    assert!(snapshot.contains(&pair("modes", "[\"light\",\"dark\"]")));

    let second = boot(&src("dark"), snapshot.clone());
    assert_eq!(second.slot("mode"), Some(&Value::str("dark")));
    assert_eq!(
        second.slot("chosen"),
        Some(&Value::Option(Some(Value::str("dark").into())))
    );
    assert_eq!(
        second.slot("modes"),
        Some(&Value::list(vec![Value::str("light"), Value::str("dark")]))
    );

    let narrowed = boot(&src("sepia"), snapshot);
    assert_eq!(narrowed.slot("mode"), Some(&Value::str("light")));
    assert_eq!(
        narrowed.slot("chosen"),
        Some(&Value::Option(Some(Value::str("light").into())))
    );
    assert_eq!(
        narrowed.slot("modes"),
        Some(&Value::list(vec![Value::str("light")]))
    );
    let lines: Vec<&str> = narrowed
        .journal()
        .filter(|l| l.contains("persisted state"))
        .collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    let fits = |line: &str, name: &str, ty: &str| {
        assert!(
            line.contains(&format!("{name}: the stored value does not fit {ty}:")),
            "{line}"
        );
    };
    fits(lines[0], "mode", r#"enum<"light", "sepia">"#);
    fits(lines[1], "chosen", r#"option<enum<"light", "sepia">>"#);
    fits(lines[2], "modes", r#"enum<"light", "sepia">[]"#);
}

#[test]
fn an_oversized_value_is_not_kept_and_is_reported_only_when_it_changes() {
    let src = r#"
component App
  state note = "" persist
  state n = 0
  action fill(s: string)
    note = s
  action bump
    n = n + 1
  view
    text `${n}`
"#;
    let plan = contract::compile(src).unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.take_store_writes();
    let oversized = Value::str(&"x".repeat(17_000));
    let reports = |r: &Runner<Source>| {
        r.journal()
            .filter(|l| l.contains("persisted state note:"))
            .count()
    };
    r.act("fill", vec![oversized.clone()]).unwrap();
    assert!(r.take_store_writes().is_empty());
    assert_eq!(r.persisted("note"), None);
    assert!(r
        .journal()
        .any(|l| l.contains("persisted state note: 17002 bytes is over the 16384")));
    assert_eq!(reports(&r), 1);
    for _ in 0..50 {
        r.act("bump", vec![]).unwrap();
    }
    assert_eq!(
        reports(&r),
        1,
        "unrelated commits do not repeat the warning"
    );
    r.act("fill", vec![oversized.clone()]).unwrap();
    assert_eq!(
        reports(&r),
        1,
        "assigning the same value does not warn again"
    );
    assert!(r.take_store_writes().is_empty());

    r.act("fill", vec![Value::str(&"y".repeat(17_000))])
        .unwrap();
    assert_eq!(reports(&r), 2, "a different value of the same size warns");
    r.act("fill", vec![oversized.clone()]).unwrap();
    assert_eq!(
        reports(&r),
        3,
        "returning to a previous oversized value warns"
    );
    assert_eq!(r.persisted("note"), None);
    assert!(r.take_store_writes().is_empty());

    r.act("fill", vec![Value::str("")]).unwrap();
    assert!(r.take_store_writes().is_empty());
    r.act("fill", vec![oversized.clone()]).unwrap();
    assert_eq!(
        reports(&r),
        4,
        "returning through the stored value resets the warning"
    );

    r.act("fill", vec![Value::str("saved")]).unwrap();
    assert_eq!(kept(r.take_store_writes()), vec![pair("note", "\"saved\"")]);
    r.act("fill", vec![oversized]).unwrap();
    assert_eq!(reports(&r), 5);
    assert_eq!(r.persisted("note"), Some(Value::str("saved")));
    assert!(r.take_store_writes().is_empty());
}

#[test]
fn oversized_initial_values_are_reported_once_for_each_slot() {
    let large = "x".repeat(17_000);
    let src = format!(
        r#"
component App
  state first = "{large}" persist
  state second = "{large}" persist
  state n = 0
  action bump
    n = n + 1
  view
    text `${{n}}`
"#
    );
    let plan = contract::compile(&src).unwrap();
    let mut r = Runner::boot(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for _ in 0..3 {
        r.act("bump", vec![]).unwrap();
    }
    for name in ["first", "second"] {
        assert_eq!(r.persisted(name), None);
        assert_eq!(
            r.journal()
                .filter(|l| l.contains(&format!("persisted state {name}:")))
                .count(),
            1,
            "{name}'s initial value is reported once"
        );
    }
    assert!(r.take_store_writes().is_empty());
}

#[test]
fn stored_launch_lines_override_by_name_and_keep_json_text() {
    let src = r#"stored units "F"
stored retired [-0, null, false]
test "upgrade"
  stored units "°C"
  expect state tipPercent == 18
"#;
    let tests = contract::tests(src).unwrap();
    let json: serde_json::Value = serde_json::from_str(&contract::tests_json(&tests)).unwrap();
    let steps = json[0]["steps"].as_array().unwrap();
    let stored: std::collections::BTreeMap<_, _> = steps
        .iter()
        .filter(|s| s["op"] == "stored")
        .map(|s| (s["name"].as_str().unwrap(), s["json"].as_str().unwrap()))
        .collect();
    assert_eq!(steps.len(), 3);
    assert_eq!(stored["units"], r#""°C""#);
    assert_eq!(stored["retired"], "[-0,null,false]");
    for src in [
        "stored a 1\nstored a 2\n",
        "test \"late\"\n  tap \"next\"\n  stored a 1\n",
        "stored exact.secret.token 1\n",
        "stored a missing\n",
    ] {
        assert!(contract::tests(src).is_err(), "{src}");
    }
}

#[test]
fn return_to_initial_wins_over_a_new_release_while_untouched_takes_it() {
    let app = |initial: &str| {
        format!(
            r#"component App
  state theme = "{initial}" persist
  action pick(next: string)
    theme = next
  view
    text theme
"#
        )
    };
    let launch = |initial: &str, snapshot| {
        Runner::boot_stored(
            contract::compile(&app(initial)).unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            snapshot,
            Default::default(),
            "/",
        )
        .unwrap()
    };

    // Untouched: nothing stored, so a new release's initializer reaches the user.
    let untouched = launch("light", vec![]);
    assert!(untouched.store().snapshot().is_empty());
    let upgraded_untouched = launch("system", untouched.store().snapshot());
    assert_eq!(
        upgraded_untouched.slot("theme"),
        Some(&Value::str("system"))
    );
    assert_eq!(upgraded_untouched.persisted("theme"), None);

    // Changed and returned to initial: returning is a choice, so it wins over a new initializer.
    let mut chosen = launch("light", vec![]);
    chosen.act("pick", vec![Value::str("dark")]).unwrap();
    chosen.act("pick", vec![Value::str("light")]).unwrap();
    let snapshot = chosen.store().snapshot();
    assert!(snapshot.contains(&pair("theme", "\"light\"")));
    let upgraded_chosen = launch("system", snapshot);
    assert_eq!(upgraded_chosen.slot("theme"), Some(&Value::str("light")));
    assert_eq!(
        upgraded_chosen.persisted("theme"),
        Some(Value::str("light"))
    );

    // Pre-existing value equal to the old initializer is read and kept as-is.
    let legacy = launch("light", vec![pair("theme", "\"light\"")]);
    assert_eq!(legacy.slot("theme"), Some(&Value::str("light")));
    assert_eq!(legacy.persisted("theme"), Some(Value::str("light")));
    let upgraded_legacy = launch("system", legacy.store().snapshot());
    assert_eq!(upgraded_legacy.slot("theme"), Some(&Value::str("light")));
}

#[test]
fn forget_removes_the_key_restores_captured_initial_and_respects_commit_semantics() {
    let src = r#"component App
  state a = 1
  state b = a persist
  state draft = "blank" persist window
  state zero = 0
  action setA(n: number)
    a = n
  action setB(n: number)
    b = n
  action setDraft(s: string)
    draft = s
  action resetB
    forget b
  action resetDraft
    forget draft
  action forgetThenAssign(n: number)
    forget b
    b = n
  action assignThenForget(n: number)
    b = n
    forget b
  action refusedForget
    forget b
    zero = 1 / zero
  view
    text `${a}:${b}:${draft}`
"#;
    let plan = contract::compile(src).unwrap();
    let mut r = Runner::boot(
        plan.clone(),
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.slot("b"), Some(&Value::Number(1.0)));
    assert!(r.take_store_writes().is_empty());

    // Changing `a` does not recompute `b`'s resting value or store `b`.
    r.act("setA", vec![Value::Number(2.0)]).unwrap();
    assert_eq!(r.slot("a"), Some(&Value::Number(2.0)));
    assert_eq!(r.slot("b"), Some(&Value::Number(1.0)));
    assert_eq!(r.persisted("b"), None);
    assert!(r.take_store_writes().is_empty());

    // Changing `b` stores it; `forget b` removes the key and restores captured `1` (not `a == 2`).
    r.act("setB", vec![Value::Number(5.0)]).unwrap();
    assert_eq!(kept(r.take_store_writes()), vec![pair("b", "5")]);
    assert_eq!(r.persisted("b"), Some(Value::Number(5.0)));

    // A refused commit rolls back `forget` and keeps the stored value.
    assert!(r.act("refusedForget", vec![]).is_err());
    assert_eq!(r.slot("b"), Some(&Value::Number(5.0)));
    assert_eq!(r.persisted("b"), Some(Value::Number(5.0)));
    assert!(r.take_store_writes().is_empty());

    // `forget` then assign in the same commit: assign wins and stores.
    r.act("forgetThenAssign", vec![Value::Number(7.0)]).unwrap();
    assert_eq!(r.slot("b"), Some(&Value::Number(7.0)));
    assert_eq!(kept(r.take_store_writes()), vec![pair("b", "7")]);

    // Assign then `forget` in the same commit: `forget` wins and removes the key.
    r.act("assignThenForget", vec![Value::Number(9.0)]).unwrap();
    assert_eq!(r.slot("b"), Some(&Value::Number(1.0)));
    assert_eq!(r.persisted("b"), None);
    assert_eq!(
        r.take_store_writes(),
        vec![StoreWrite {
            durable: false,
            name: "exact.state.b".into(),
            value: None,
        }]
    );

    // Repeating `forget` on a resting slot removes the key again: another
    // window may have stored one this runner has not heard of.
    r.act("resetB", vec![]).unwrap();
    assert_eq!(
        r.take_store_writes(),
        vec![StoreWrite {
            durable: false,
            name: "exact.state.b".into(),
            value: None,
        }]
    );

    // Returning to initial `1` stores `1`; `forget b` still removes it even though the slot already holds `1`.
    r.act("setB", vec![Value::Number(3.0)]).unwrap();
    r.act("setB", vec![Value::Number(1.0)]).unwrap();
    r.take_store_writes();
    assert_eq!(r.persisted("b"), Some(Value::Number(1.0)));
    r.act("resetB", vec![]).unwrap();
    assert_eq!(r.slot("b"), Some(&Value::Number(1.0)));
    assert_eq!(r.persisted("b"), None);
    assert_eq!(
        r.take_store_writes(),
        vec![StoreWrite {
            durable: false,
            name: "exact.state.b".into(),
            value: None,
        }]
    );

    // `forget` works for `persist window` and clears `window_state()`.
    assert!(r.window_state().is_empty());
    r.act("setDraft", vec![Value::str("notes")]).unwrap();
    assert_eq!(
        kept(r.take_store_writes()),
        vec![pair("#window.draft", "\"notes\"")]
    );
    assert_eq!(r.window_state().get("draft").copied(), Some("\"notes\""));
    r.act("resetDraft", vec![]).unwrap();
    assert_eq!(r.slot("draft"), Some(&Value::str("blank")));
    assert_eq!(r.persisted("draft"), None);
    assert!(r.window_state().is_empty());
    assert_eq!(
        r.take_store_writes(),
        vec![StoreWrite {
            durable: false,
            name: "exact.state.#window.draft".into(),
            value: None,
        }]
    );

    // Peer deletion restores captured `1` (not `a == 2`) without writing back.
    r.act("setB", vec![Value::Number(8.0)]).unwrap();
    r.take_store_writes();
    r.adopt_store(Vec::new()).unwrap();
    assert_eq!(r.slot("b"), Some(&Value::Number(1.0)));
    assert_eq!(r.persisted("b"), None);
    assert!(r.take_store_writes().is_empty());

    // Read-only watch keys cannot be deleted by `forget`.
    let mut watch = Runner::boot_stored(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        vec![pair("b", "4")],
        Default::default(),
        "/",
    )
    .unwrap();
    watch.read_only_store(vec!["exact.state.b".into()]);
    watch.take_store_writes();
    watch.act("resetB", vec![]).unwrap();
    assert!(watch.take_store_writes().is_empty());
    assert_eq!(watch.persisted("b"), Some(Value::Number(4.0)));
}

#[test]
fn a_forget_removes_what_another_window_kept_before_this_one_heard_of_it() {
    let src = r#"component App
  state theme = "light" persist
  action pick(next: string)
    theme = next
  action reset
    forget theme
  view
    text theme
"#;
    let window = || {
        let plan = contract::compile(src).unwrap();
        Runner::boot(
            plan,
            boxed(()),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap()
    };
    // The device's store, which both windows write and read back.
    let mut disk = std::collections::BTreeMap::<String, Vec<u8>>::new();
    let mut land = |r: &mut Runner<Source>| {
        for w in r.take_store_writes() {
            match w.value {
                Some(v) => disk.insert(w.name, v),
                None => disk.remove(&w.name),
            };
        }
        disk.clone().into_iter().collect::<Vec<_>>()
    };
    let (mut a, mut b) = (window(), window());
    a.act("pick", vec![Value::str("dark")]).unwrap();
    assert_eq!(land(&mut a), vec![pair("theme", "\"dark\"")]);
    // `b` resets before it hears of `a`'s choice: the removal still reaches the store.
    b.act("reset", vec![]).unwrap();
    let stored = land(&mut b);
    assert!(stored.is_empty(), "{stored:?}");
    for r in [&mut a, &mut b] {
        r.adopt_store(stored.clone()).unwrap();
        assert_eq!(r.slot("theme"), Some(&Value::str("light")));
        assert_eq!(r.persisted("theme"), None);
        assert!(r.take_store_writes().is_empty());
    }
}

#[test]
fn dev_reload_carries_resting_state_without_recomputing_or_storing_old_default() {
    let app = |initial: &str| {
        format!(
            r#"component App
  state a = 1
  state b = a persist
  state theme = "{initial}" persist
  action setA(n: number)
    a = n
  action setB(n: number)
    b = n
  action resetB
    forget b
  action pick(next: string)
    theme = next
  action reset
    forget theme
  view
    text `${{a}}:${{b}}:${{theme}}`
"#
        )
    };
    let mut first = Runner::boot(
        contract::compile(&app("light")).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    first.act("setA", vec![Value::Number(2.0)]).unwrap();
    let carried = first.carry();
    let mut reloaded = Runner::boot_carrying(
        contract::compile(&app("system")).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        &carried,
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(reloaded.slot("theme"), Some(&Value::str("light")));
    assert_eq!(reloaded.persisted("theme"), None);
    assert_eq!(reloaded.slot("a"), Some(&Value::Number(2.0)));
    assert_eq!(reloaded.slot("b"), Some(&Value::Number(1.0)));
    assert_eq!(reloaded.persisted("b"), None);
    assert!(reloaded.take_store_writes().is_empty());

    // Changing leaves rest and stores; `forget` restores the captured boot initial without recomputing `b = a`.
    reloaded.act("pick", vec![Value::str("dark")]).unwrap();
    reloaded.act("setB", vec![Value::Number(9.0)]).unwrap();
    assert_eq!(
        kept(reloaded.take_store_writes()),
        vec![pair("theme", "\"dark\""), pair("b", "9")]
    );
    reloaded.act("reset", vec![]).unwrap();
    reloaded.act("resetB", vec![]).unwrap();
    assert_eq!(reloaded.slot("theme"), Some(&Value::str("light")));
    assert_eq!(reloaded.persisted("theme"), None);
    assert_eq!(reloaded.slot("b"), Some(&Value::Number(1.0)));
    assert_eq!(reloaded.persisted("b"), None);
    assert_eq!(
        reloaded.take_store_writes(),
        vec![
            StoreWrite {
                durable: false,
                name: "exact.state.theme".into(),
                value: None,
            },
            StoreWrite {
                durable: false,
                name: "exact.state.b".into(),
                value: None,
            },
        ]
    );
}

#[test]
fn a_live_replacement_carries_initial_values_by_scope_and_name_and_rests_what_is_unstored() {
    let boot = |src: &str| {
        Runner::boot(
            contract::compile(src).unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap()
    };
    let replace = |src: &str, old: &Runner<Source>| {
        Runner::boot_carrying(
            contract::compile(src).unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            &old.carry(),
            Default::default(),
            "/",
        )
        .unwrap()
    };
    let removed = |name: &str| StoreWrite {
        durable: false,
        name: format!("exact.state.{name}"),
        value: None,
    };
    let draft = |scope: &str| {
        format!(
            "component App\n  state draft = \"blank\" {scope}\n  action edit(s: string)\n    draft = s\n  action reset\n    forget draft\n  view\n    text draft\n"
        )
    };

    // A window's own value is not published when its state becomes the app's, nor the reverse.
    for (from, to) in [("persist window", "persist"), ("persist", "persist window")] {
        let mut old = boot(&draft(from));
        old.act("edit", vec![Value::str("chosen")]).unwrap();
        let mut new = replace(&draft(to), &old);
        assert_eq!(new.slot("draft"), Some(&Value::str("chosen")));
        assert!(new.take_store_writes().is_empty(), "{from} -> {to}");
        new.act("reset", vec![]).unwrap();
        assert_eq!(
            new.slot("draft"),
            Some(&Value::str("blank")),
            "{from} -> {to}"
        );
    }

    // A carried initial value the new type refuses gives way to the new initializer.
    let theme = |members: &str, initial: &str| {
        format!(
            "component App\n  state theme: enum<{members}> = \"{initial}\" persist\n  action pick(next: enum<{members}>)\n    theme = next\n  action reset\n    forget theme\n  view\n    text theme\n"
        )
    };
    let mut old = boot(&theme("\"light\", \"dark\"", "light"));
    old.act("pick", vec![Value::str("dark")]).unwrap();
    let mut new = replace(&theme("\"system\", \"dark\"", "system"), &old);
    assert_eq!(new.slot("theme"), Some(&Value::str("dark")));
    new.take_store_writes();
    new.act("reset", vec![]).unwrap();
    assert_eq!(new.slot("theme"), Some(&Value::str("system")));
    assert_eq!(new.take_store_writes(), vec![removed("theme")]);

    // A carried initial value that fits stays what `forget` restores, though the choice no longer fits.
    let mut old = boot(&theme("\"light\", \"dark\"", "light"));
    old.act("pick", vec![Value::str("dark")]).unwrap();
    let mut new = replace(&theme("\"light\", \"system\"", "system"), &old);
    assert_eq!(new.slot("theme"), Some(&Value::str("light")));
    new.act("pick", vec![Value::str("system")]).unwrap();
    new.act("reset", vec![]).unwrap();
    assert_eq!(new.slot("theme"), Some(&Value::str("light")));

    // A value too large to keep leaves the slot at rest across a replacement, so a return to where it rested
    // stores nothing.
    let mut old = boot(&draft("persist"));
    old.act("edit", vec![Value::str(&"x".repeat(17 * 1024))])
        .unwrap();
    let mut new = replace(&draft("persist"), &old);
    new.act("edit", vec![Value::str("blank")]).unwrap();
    assert!(new.take_store_writes().is_empty());
    assert_eq!(new.persisted("draft"), None);

    // A state that becomes persisted rests at its value and forgets to its initializer.
    let plain = "component App\n  state theme = \"light\"\n  action pick(next: string)\n    theme = next\n  view\n    text theme\n";
    let mut old = boot(plain);
    old.act("pick", vec![Value::str("dark")]).unwrap();
    let persisted = plain.replace("= \"light\"", "= \"light\" persist").replace(
        "action pick(next: string)\n    theme = next",
        "action reset\n    forget theme",
    );
    let mut new = replace(&persisted, &old);
    assert_eq!(new.slot("theme"), Some(&Value::str("dark")));
    assert!(new.take_store_writes().is_empty());
    new.act("reset", vec![]).unwrap();
    assert_eq!(new.slot("theme"), Some(&Value::str("light")));
}

#[test]
fn a_refused_peer_change_leaves_an_untouched_state_at_rest() {
    let src = r#"component App
  state n = 1 persist
  state other = 0
  derive inverse = 1 / n
  action bump
    other = other + 1
  view
    text `${inverse}:${other}`
"#;
    let mut r = Runner::boot(
        contract::compile(src).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.persisted("n"), None);
    // A peer's 0 makes `1 / n` trap, so the commit that adopts it is refused.
    assert!(r
        .store_changed(vec![pair("n", "0")], PersistScope::App, None)
        .is_err());
    assert_eq!(r.slot("n"), Some(&Value::Number(1.0)));
    assert_eq!(r.persisted("n"), None);
    r.act("bump", vec![]).unwrap();
    assert!(
        r.take_store_writes().is_empty(),
        "the refused commit put `n` back at rest"
    );
}

#[test]
fn a_peer_value_of_another_type_leaves_the_slot_at_rest() {
    let src = r#"component App
  state theme: enum<"light", "dark"> = "light" persist
  state n = 0
  action pick(next: enum<"light", "dark">)
    theme = next
  action bump
    n = n + 1
  view
    text `${theme}:${n}`
"#;
    let boot = || {
        Runner::boot(
            contract::compile(src).unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap()
    };
    // Another release, whose `theme` is a number, stores 2 over a choice and over an untouched slot: each keeps its
    // value and writes nothing back, so neither release undoes the other's write.
    let mut chosen = boot();
    chosen.act("pick", vec![Value::str("dark")]).unwrap();
    chosen.take_store_writes();
    let mut untouched = boot();
    for (r, shown) in [(&mut chosen, "dark"), (&mut untouched, "light")] {
        r.store_changed(vec![pair("theme", "2")], PersistScope::App, None)
            .unwrap();
        assert_eq!(r.slot("theme"), Some(&Value::str(shown)));
        r.act("bump", vec![]).unwrap();
        assert!(r.take_store_writes().is_empty(), "{shown}");
        assert!(r.journal().any(|l| l.ends_with(
            "persisted state theme: the stored value does not fit enum<\"light\", \"dark\">: this window's value stands"
        )));
    }
    // A choice is stored over it.
    untouched.act("pick", vec![Value::str("dark")]).unwrap();
    assert_eq!(
        kept(untouched.take_store_writes()),
        vec![pair("theme", "\"dark\"")]
    );
}

#[test]
fn a_peer_write_to_another_key_leaves_each_other_slot_as_it_is() {
    let src = r#"component App
  state note = "" persist
  state theme = "light" persist
  action fill(s: string)
    note = s
  view
    text theme
"#;
    let boot = |snapshot| {
        let plan = contract::compile(src).unwrap();
        Runner::boot_stored(
            plan,
            boxed(()),
            Kernel::with_monospace(),
            snapshot,
            Default::default(),
            "/",
        )
        .unwrap()
    };
    // A draft too large to store stays on screen over nothing stored and over an older stored value.
    for stored in [vec![], vec![pair("note", "\"a\"")]] {
        let mut r = boot(stored.clone());
        let draft = Value::str(&"x".repeat(17_000));
        r.act("fill", vec![draft.clone()]).unwrap();
        assert!(r.take_store_writes().is_empty());
        let peer = stored
            .into_iter()
            .chain([pair("theme", "\"dark\"")])
            .collect();
        r.store_changed(peer, PersistScope::App, None).unwrap();
        assert_eq!(r.slot("theme"), Some(&Value::str("dark")));
        assert!(r.slot("note") == Some(&draft), "the draft stays on screen");
        let reports = r
            .journal()
            .filter(|l| l.contains("persisted state note:"))
            .count();
        assert_eq!(reports, 1, "the draft is reported once, when it was made");
    }
}

#[test]
fn a_notification_naming_a_key_refreshes_its_slot_even_when_the_bytes_match() {
    let src = r#"component App
  state note = "" persist
  state theme = "light" persist
  action fill(s: string)
    note = s
  view
    text theme
"#;
    let mut r = Runner::boot(
        contract::compile(src).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let draft = Value::str(&"x".repeat(17_000));
    r.act("fill", vec![draft.clone()]).unwrap();
    assert!(r.take_store_writes().is_empty(), "too large to store");
    // A notification for another key leaves the draft as it is, and with nothing changed commits nothing.
    let theme = Some("exact.state.theme");
    assert!(r
        .store_changed(vec![], PersistScope::App, theme)
        .unwrap()
        .is_none());
    assert!(r.slot("note") == Some(&draft));
    // Another tab stored a short note and forgot it before this one heard: both reads find nothing stored, and the
    // notification's key still brings the note back to its initial value.
    let note = Some("exact.state.note");
    assert!(r
        .store_changed(vec![], PersistScope::App, note)
        .unwrap()
        .is_some());
    assert_eq!(r.slot("note"), Some(&Value::str("")));
    assert_eq!(r.persisted("note"), None);
    assert!(r
        .store_changed(vec![], PersistScope::App, note)
        .unwrap()
        .is_none());
    assert!(
        r.take_store_writes().is_empty(),
        "a peer's removal is not written back"
    );
}

#[test]
fn a_peer_value_refused_before_does_not_block_a_later_change() {
    let src = r#"component App
  state top = 1 persist
  state offset = 0 persist
  state theme = "light" persist
  state draft = "" persist window
  derive inverse = 1 / (top - offset)
  action dark
    theme = "dark"
  view
    text `${inverse}:${theme}:${draft}`
"#;
    let mut r = Runner::boot(
        contract::compile(src).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.act("dark", vec![]).unwrap();
    assert_eq!(r.take_store_writes().len(), 1);
    // Another release stores an `offset` that makes `1 / (top - offset)` trap here, then forgets `theme`.
    let offset = pair("offset", "1");
    let refused = vec![pair("theme", "\"dark\""), offset.clone()];
    assert!(r.store_changed(refused, PersistScope::App, None).is_err());
    // Another frame of this tab changes a `persist window` draft in between: the app scope's refused value is kept.
    let window = vec![pair("#window.draft", "\"x\"")];
    r.store_changed(window, PersistScope::Window, None).unwrap();
    assert_eq!(r.slot("draft"), Some(&Value::str("x")));
    r.store_changed(vec![offset.clone()], PersistScope::App, None)
        .unwrap();
    assert_eq!(r.slot("theme"), Some(&Value::str("light")));
    assert_eq!(r.persisted("theme"), None);
    assert_eq!(r.slot("offset"), Some(&Value::Number(0.0)));
    // A later change that lets the refused value stand brings it in.
    r.store_changed(vec![offset, pair("top", "3")], PersistScope::App, None)
        .unwrap();
    assert_eq!(r.slot("top"), Some(&Value::Number(3.0)));
    assert_eq!(r.slot("offset"), Some(&Value::Number(1.0)));
    assert!(
        r.take_store_writes().is_empty(),
        "a peer's values are not written back"
    );
}

#[test]
fn a_refused_peer_change_is_tried_again_at_its_own_notification_and_across_a_replacement() {
    let src = r#"component App
  state offset = 0 persist
  state theme = "light" persist
  state note = "a" persist
  state mode = 0 persist
  state shift = 0
  derive inverse = 1 / (1 - offset)
  derive spread = 1 / (note.length + mode + shift)
  action dark
    theme = "dark"
  action fill(s: string)
    note = s
  action tilt
    shift = -1
  view
    text `${inverse}:${spread}:${theme}`
"#;
    let boot = || {
        let mut r = Runner::boot(
            contract::compile(src).unwrap(),
            boxed(()),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        r.act("dark", vec![]).unwrap();
        r
    };
    let (offset, theme) = (Some("exact.state.offset"), Some("exact.state.theme"));
    // Another release stores an `offset` that makes `1 / (1 - offset)` trap here and forgets `theme`; both are in
    // the store when the first notification arrives, and the second names `theme`.
    let mut r = boot();
    let stored = vec![pair("offset", "1")];
    assert!(r
        .store_changed(stored.clone(), PersistScope::App, offset)
        .is_err());
    r.store_changed(stored.clone(), PersistScope::App, theme)
        .unwrap();
    assert_eq!(r.slot("theme"), Some(&Value::str("light")));
    assert_eq!(r.slot("offset"), Some(&Value::Number(0.0)));

    // A live replacement keeps the record of the refused `offset`, so the later removal stands alone.
    let mut old = boot();
    let both = vec![pair("theme", "\"dark\""), pair("offset", "1")];
    assert!(old.store_changed(both, PersistScope::App, offset).is_err());
    let mut r = Runner::boot_carrying(
        contract::compile(src).unwrap(),
        boxed(()),
        Kernel::with_monospace(),
        &old.carry(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.store_changed(stored, PersistScope::App, theme).unwrap();
    assert_eq!(r.slot("theme"), Some(&Value::str("light")));

    // A refused removal of a slot whose draft is too large to store stands with a later change that lets it.
    let mut r = boot();
    let draft = Value::str(&"x".repeat(17_000));
    r.act("fill", vec![draft.clone()]).unwrap();
    r.act("tilt", vec![]).unwrap();
    let (note, mode) = (Some("exact.state.note"), Some("exact.state.mode"));
    let theirs = vec![pair("theme", "\"dark\"")];
    assert!(r
        .store_changed(theirs.clone(), PersistScope::App, note)
        .is_err());
    assert!(r.slot("note") == Some(&draft));
    let mut moved = theirs.clone();
    moved.push(pair("mode", "2"));
    r.store_changed(moved.clone(), PersistScope::App, mode)
        .unwrap();
    assert_eq!(r.slot("note"), Some(&Value::str("a")));
    assert_eq!(r.slot("mode"), Some(&Value::Number(2.0)));

    // This window's next draft supersedes a removal refused before it.
    let mut r = boot();
    r.act("fill", vec![draft.clone()]).unwrap();
    r.act("tilt", vec![]).unwrap();
    assert!(r
        .store_changed(theirs.clone(), PersistScope::App, note)
        .is_err());
    let newer = Value::str(&"y".repeat(17_000));
    r.act("fill", vec![newer.clone()]).unwrap();
    r.store_changed(moved, PersistScope::App, mode).unwrap();
    assert!(r.slot("note") == Some(&newer));
    assert!(
        r.take_store_writes()
            .iter()
            .all(|w| w.name == "exact.state.theme"),
        "a peer's values are not written back"
    );
}

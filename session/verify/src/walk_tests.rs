use super::*;
use crate::{replay, Seed};
use exact_core_engine::{Compiled, CoreEngine};

fn timer_law(seed: Option<Seed>) -> Result<(), String> {
    let dir = replay::Dir(replay::fresh()?);
    let app = dir.0.join("app.contract");
    std::fs::write(&app, "component Ticks\n  state count = 0\n  action tick\n    count = count + 1\n  task ticker mount\n    every(10, tick)\n  view\n    text `${count}`\n")
        .map_err(|e| e.to_string())?;
    let compiled = Compiled::new(&app)?;
    let plan = compiled.plan();
    let projection = urls::Projection::new(plan)?;
    let journal = Journal::default();
    let context = Context::new("", &journal, &projection, plan);
    let make = || CoreEngine::compiled(&compiled, crate::SESSION);
    let mut errors = vec![];
    for budget in [1, 8] {
        let options = Options { depth: 16, budget, seed, ..Options::default() };
        let start = Instant::now();
        let walked = walk(&make, &mut World::new(None), &["/".into()], &context, &options)?;
        let states = walked.walked.states;
        let steps = walked.timer_steps;
        println!("{states} reached states, {steps} due inputs in {:?}", start.elapsed());
        if states != budget || steps != states {
            errors.push(format!(
                "{states} reached states, {steps} due inputs, expected {budget} each"
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[test]
fn one_due_input_is_offered_for_each_eligible_state() {
    timer_law(None).unwrap();
}

#[test]
fn seeded_extra_timer_input_is_refused_at_both_sizes() {
    assert_eq!(
        timer_law(Some(Seed::TimerExtraInput)).unwrap_err(),
        "1 reached states, 2 due inputs, expected 1 each; 8 reached states, 16 due inputs, expected 8 each"
    );
}

struct StatefulDouble {
    stage: u8,
}

impl crate::world::Answers for StatefulDouble {
    fn answer(&mut self, source: &str, _args: &[u8]) -> exact_engine_api::Reply {
        assert_eq!(source, "check");
        self.stage = self.stage.saturating_add(1);
        let label = if self.stage >= 3 { "settled" } else { "pending" };
        exact_engine_api::Reply::Called(Ok(exact_plan::Value::record(vec![
            exact_plan::Value::str(label),
        ])
        .to_bytes()))
    }

    fn stateful(&self, source: &str) -> bool {
        source == "check"
    }

    fn state_key(&self) -> Option<Vec<u8>> {
        Some(vec![self.stage])
    }

    fn reset(&mut self) {
        self.stage = 0;
    }
}

fn stateful_provider_law(cache_stateful: bool, omit_state_key: bool) -> Result<(), String> {
    let dir = replay::Dir(replay::fresh()?);
    let app = dir.0.join("app.contract");
    std::fs::write(
        &app,
        "type Status = {\n  label: string,\n}\n\ncomponent Probe:\n  mutation status as shape Status\n  derive shown = match status { case some(s) => s.label, case none => \"idle\" }\n  action step:\n    send status = check()\n  view:\n    column:\n      text shown\n      button \"Step\" press=step\n",
    )
    .map_err(|e| e.to_string())?;
    let compiled = Compiled::new(&app)?;
    let plan = compiled.plan();
    let projection = urls::Projection::new(plan)?;
    let journal = Journal::default();
    let context = Context::new("", &journal, &projection, plan);
    let make = || CoreEngine::compiled(&compiled, crate::SESSION);
    let mut world = World::new(Some(Box::new(StatefulDouble { stage: 0 })));
    world.seed_cache_stateful = cache_stateful;
    world.seed_omit_state_key = omit_state_key;
    let options = Options { depth: 4, budget: 16, merge: Merge::Key, ..Options::default() };
    let walked = walk(&make, &mut world, &["/".into()], &context, &options)?;
    // Stages 0 (idle), 1 (pending), 2 (pending with distinct provider state), 3 (settled).
    let keys: BTreeSet<_> = walked.states.iter().map(|s| s.observed.key).collect();
    if walked.states.len() < 4 || keys.len() < 4 {
        return Err(format!(
            "stateful provider collapsed equal-UI states: visited {} distinct states, expected at least 4",
            walked.states.len()
        ));
    }
    let settled = walked.states.iter().any(|s| {
        let mut engine = make().unwrap();
        let Ok(Ok(_)) = drive(&mut engine, &mut world, &s.path) else { return false };
        engine.turns(0).into_iter().flat_map(|t| t.writes).any(|w| w.value.contains("settled"))
    });
    if !settled {
        return Err("stateful provider never reached settled state after 3 calls".into());
    }
    Ok(())
}

#[test]
fn stateful_provider_bypasses_argument_cache_and_splits_state_key() {
    stateful_provider_law(false, false).unwrap();
}

#[test]
fn seeded_stateful_provider_cache_or_key_collapse_hides_settled_state() {
    let cached = stateful_provider_law(true, false).unwrap_err();
    assert!(
        cached.contains("never reached settled") || cached.contains("collapsed"),
        "unexpected cache-seed error: {cached}"
    );
    let collapsed = stateful_provider_law(false, true).unwrap_err();
    assert!(collapsed.contains("collapsed"), "unexpected key-collapse-seed error: {collapsed}");
}

/// The third engine the walk asks for cancels it, and it builds no fourth.
#[test]
fn a_cancelled_walk_builds_no_other_engine() {
    let dir = replay::Dir(replay::fresh().unwrap());
    let app = dir.0.join("app.contract");
    std::fs::write(&app, "component Count:\n  state count = 0\n  action add:\n    count = count + 1\n  view:\n    button `Add ${count}` press=add\n").unwrap();
    let compiled = Compiled::new(&app).unwrap();
    let projection = urls::Projection::new(compiled.plan()).unwrap();
    let journal = Journal::default();
    let context = Context::new("", &journal, &projection, compiled.plan());
    let options = Options::default();
    let built = std::cell::Cell::new(0);
    let make = || {
        built.set(built.get() + 1);
        options.cancelled.store(built.get() == 3, std::sync::atomic::Ordering::Relaxed);
        CoreEngine::compiled(&compiled, crate::SESSION)
    };
    let ended = walk(&make, &mut World::new(None), &["/".into()], &context, &options);
    assert_eq!(ended.err().as_deref(), Some("the walk was cancelled"));
    assert_eq!(built.get(), 3);
}

#[test]
fn after_checks_only_its_components_action() {
    let dir = replay::Dir(replay::fresh().unwrap());
    let source = r#"component App:
  state n = 0
  action flip:
    n = n + 2
  after "flip" "the app adds two":
    expect n == old(n) + 2
  view:
    column:
      Child(step=1)
      button "App" testId="app" press=flip
component Child(step: number):
  state n = 0
  action flip:
    n = n + step
  after "flip" "a child adds one":
    expect n == old(n) + 1
  view:
    button "Child" testId="child" press=flip
"#;
    let twice = source.replace("Child(step=1)", "Child(step=1)\n      Child(step=1)");
    let wrong_child = source.replace("Child(step=1)", "Child(step=3)");
    let wrong_app = source.replace("n + 2\n  after", "n + 1\n  after");
    for (source, expected) in [
        (source, ["held", "held"]),
        (&wrong_child, ["held", "false"]),
        (&wrong_app, ["false", "held"]),
        (&twice, ["held", "unknown"]),
    ] {
        std::fs::write(dir.0.join("app.contract"), source).unwrap();
        let receipt = crate::verify(
            &dir.0,
            &Options { depth: 2, ..Options::default() },
            exact_session::built_carrier(),
            None,
        )
        .unwrap();
        let verdicts: Vec<_> = receipt.properties().iter().map(|p| p.verdict()).collect();
        assert_eq!(verdicts, expected, "{:?}", receipt.properties());
        if source == twice {
            assert!(receipt.properties()[1].detail().contains("`a child adds one`"));
        }
    }
}

#[test]
fn a_property_reads_only_its_components_state() {
    let dir = replay::Dir(replay::fresh().unwrap());
    let source = r#"component App:
  state on = false
  action toggle:
    on = !on
  always "app never on":
    expect !on
  view:
    column:
      Child()
      button "Toggle parent" testId="parent" press=toggle
component Child:
  state on = false
  action flip:
    on = !on
  always "child never on":
    expect !on
  view:
    button "Toggle child" testId="child" press=flip
"#;
    for (action, expected) in [("toggle", ["held", "false"]), ("flip", ["false", "held"])] {
        let app = source.replace(
            &format!("action {action}:\n    on = !on"),
            &format!("action {action}:\n    on = false"),
        );
        std::fs::write(dir.0.join("app.contract"), app).unwrap();
        let receipt = crate::verify(
            &dir.0,
            &Options { depth: 2, ..Options::default() },
            exact_session::built_carrier(),
            None,
        )
        .unwrap();
        let verdicts: Vec<_> = receipt.properties().iter().map(|p| p.verdict()).collect();
        assert_eq!(verdicts, expected, "{:?}", receipt.properties());
    }
}

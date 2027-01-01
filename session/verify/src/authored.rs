//! Run directed examples through the same isolated sessions as `exact test`.
use crate::api::{Claim, Evidence, Merge, Outcome, Replayed, Walked};
use crate::child::Journal;
use contract_syntax::TestDecl;
use exact_session::api::{Handler, Input};
use exact_session::test_driver::{self, messages, CompileMode, TestApp};
use std::path::Path;
use std::time::Instant;

pub fn read(
    app: &Path,
    platform: Option<&'static str>,
    suite: &test_driver::SuitePlan,
) -> Result<Vec<TestDecl>, crate::Refusal> {
    use crate::Refusal;
    let file = Path::new("app.test.contract");
    let refused = |why: String| Refusal::NoApp(format!("app.test.contract: {why}"));
    let text = match std::fs::read_to_string(app.join(file)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(refused(e.to_string())),
    };
    let mode = CompileMode::verification(platform);
    let entry = app.join("app.contract");
    let tests = contract::app_tests(&text, &entry, mode.runs_as()).map_err(|error| {
        if error.pass == "syntax" {
            Refusal::Syntax(Box::new(test_driver::syntax_finding(file, &text, &error)))
        } else {
            refused(error.to_string())
        }
    })?;
    test_driver::check_calls(&tests, app, mode, suite.shared_plan()).map_err(refused)?;
    Ok(tests)
}

fn require_handler(input: &Input, handler: &Handler) -> Result<(), String> {
    if matches!(
        input,
        Input::Press { .. }
            | Input::Type { .. }
            | Input::Paste { .. }
            | Input::Key { .. }
            | Input::Enter { .. }
    ) && !matches!(handler, Handler::Action { .. })
    {
        return Err(format!("{input} did not run its input handler"));
    }
    Ok(())
}

/// The claim, reached URLs, and the recorded run when the test passes.
pub fn check(
    test: &TestDecl,
    app: TestApp<'_>,
    supplied_answers: bool,
    journal: &Journal,
) -> (Claim<String>, Vec<String>, Option<test_driver::TestResult>) {
    let mut reached = Vec::new();
    let mut passed = None;
    let mut checked = || -> Result<(Outcome, String), String> {
        if supplied_answers {
            return Err("the walk's supplied app answers cannot start a fresh test session".into());
        }
        let requests = test_driver::checks_requests(&test.steps);
        let run = || {
            let (result, _) = app.authored(test).map_err(|(_, why)| why)?;
            let incomplete = result.unknown.clone().map(|(_, reason)| reason);
            if let Some(reason) = &incomplete {
                if result.assertions.is_empty() {
                    return Err(reason.clone());
                }
            }
            let checkpoint = result.checkpoint.clone().ok_or("the test has no checkpoint")?;
            let turns = &result.turns;
            if !result.failures.is_empty() {
                return Err(messages(result.failures).join("; "));
            }
            // A tap with no handler can otherwise satisfy a negative request assertion.
            if requests {
                for turn in turns.iter().filter(|t| !t.skipped_action) {
                    require_handler(&turn.input, &turn.handler)?;
                }
            }
            let Some(Input::Open { url }) = turns.first().map(|turn| &turn.input) else {
                return Err("the test did not record its launch".into());
            };
            let root = url.clone();
            let urls: Vec<_> = turns.iter().map(|turn| turn.url.clone()).collect();
            let inputs: Vec<_> = turns.iter().map(|turn| turn.input.to_string()).collect();
            let observed = (
                messages(result.assertions.clone()),
                result.request_mismatches.clone(),
                incomplete,
            );
            Ok((root, inputs, observed, checkpoint, urls, result))
        };

        let start = Instant::now();
        let (root, inputs, observation, _, urls, result) = run()?;
        let depth = (inputs.len() - 1) as u32;
        let states = u64::from(depth) + 1;
        let evidence = Evidence::Tested(Walked {
            roots: vec![root],
            depth,
            budget: states,
            states,
            deepest: depth,
            events: depth.into(),
            cut: 0,
            merge: Merge::Path,
            exact_degraded: vec![],
            varied: vec![],
            fixed: inputs.clone(),
            elapsed_ms: start.elapsed().as_millis() as u64,
        });
        if observation.0.is_empty() {
            reached = urls;
            passed = Some(result);
            return Ok((Outcome::Held { evidence }, "the authored test passed".into()));
        }
        let (_, again, repeated, checkpoint, _, _) = run()?;
        let counterexample =
            Replayed::observed((&inputs, &observation), (again, repeated), checkpoint)?;
        let mut detail = observation.0.join("; ");
        if let Some(reason) = observation.2 {
            detail.push_str(&format!("; test incomplete: {reason}"));
        }
        Ok((Outcome::False { evidence, counterexample }, detail))
    };
    let fork = format!("app.test.contract line {}", test.span.line);
    let checked = match journal.panicked(&fork) {
        Some(message) => Err(format!("the session ended while checking this test: {message}")),
        None => {
            journal.fork(&fork);
            let result = checked();
            journal.done();
            result
        }
    };
    let (outcome, detail) = checked.unwrap_or_else(|obligation| {
        (Outcome::Unknown { obligation }, "authored test unconfirmed".into())
    });
    (Claim::authored(test.name.clone(), outcome, detail), reached, passed)
}

#[cfg(test)]
#[path = "authored_tests.rs"]
mod tests;

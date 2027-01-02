use super::*;

fn key_refusal(target: &str, key: &str, verdict: Verdict) -> String {
    use exact_engine_api::MAX_NATIVE_KEY_BYTES;
    if key == "Enter" {
        return format!("Enter was refused for {target:?}. Use a visible, enabled input with a submit handler and no keydown handler.");
    }
    if verdict == Verdict::Dropped {
        return format!("Key {key:?} needs a focused control with a keydown handler. Check the focus of {target:?}.");
    }
    if key.is_empty() || key.len() > MAX_NATIVE_KEY_BYTES {
        return format!("Use a key of 1 to {MAX_NATIVE_KEY_BYTES} UTF-8 bytes for {target:?}.");
    }
    format!("Key input was refused for {target:?}. Use a keyboard host to test password fields.")
}

fn target(step: &Step) -> Option<&str> {
    match step {
        Step::Pick { target, .. }
        | Step::Tap { target, .. }
        | Step::TapRefusal { target, .. }
        | Step::Clipboard { target, .. }
        | Step::Emit { target, .. }
        | Step::Key { target, .. }
        | Step::Type { target, .. }
        | Step::TypeRefusal { target, .. } => Some(target),
        _ => None,
    }
}

pub(super) fn run(
    client: &Client,
    step: &Step,
    mut case: Option<(&Path, &mut TestResult)>,
    faults: Option<&Faults>,
    requests: bool,
    hint: impl Fn(&str) -> String,
) -> Result<(), String> {
    if requests
        && (target(step).is_some()
            || matches!(
                step,
                Step::Back { .. }
                    | Step::CallTool { .. }
                    | Step::Burst { .. }
                    | Step::Capture { .. }
            ))
    {
        take_requests(client, faults)?;
    }
    let mut send = |input: &Step, wait| {
        let case = case.as_mut().map(|(root, result)| (*root, &mut **result));
        drive(client, input, case, faults, wait).map_err(|err| {
            match target(input).filter(|_| err.contains("found no ")) {
                Some(t) => format!("{err}{}", hint(t)),
                None => err,
            }
        })
    };
    let Step::Burst { steps, .. } = step else {
        return send(step, true);
    };
    if !matches!(
        call(client, Op::TestBurst)?,
        Answer::Verdict(Verdict::Accepted)
    ) {
        return Err("A burst requires an authored test session.".into());
    }
    for input in steps {
        if let Some(faults) = faults {
            faults.lock().active_step = input.span();
        }
        send(input, false)?;
        if faults.is_some_and(|f| f.lock().unpresented_command.is_some()) {
            return Ok(());
        }
    }
    settle(client)
}

pub(super) fn post(client: &Client, step: &Step, event: Event, wait: bool) -> Result<(), String> {
    let refused = || format!("the Contract test's {} was refused", step.kind());
    match (step, call(client, Op::Input(event))?) {
        (Step::TapRefusal { .. } | Step::TypeRefusal { .. }, verdict) => {
            let kind = if matches!(step, Step::TapRefusal { .. }) {
                "Tap"
            } else {
                "Type"
            };
            match verdict {
                Answer::Verdict(Verdict::CommitRefused | Verdict::Dropped) => settle(client),
                Answer::Verdict(Verdict::Accepted) => Err(format!(
                    "the Contract test expected {kind} to be refused, but it was accepted"
                )),
                other => Err(format!(
                    "the Contract test expected {kind} to be refused, got {other:?}"
                )),
            }
        }
        (_, Answer::Verdict(Verdict::Accepted)) if !wait => Ok(()),
        (_, Answer::Verdict(Verdict::Accepted)) => settle(client),
        (
            Step::Key { target, key, .. },
            Answer::Verdict(v @ (Verdict::Dropped | Verdict::AppRefused)),
        ) => Err(key_refusal(target, key, v)),
        (Step::Pick { target, .. }, Answer::Verdict(Verdict::Dropped)) => Err(format!(
            "pick {target:?} needs a visible, enabled file input"
        )),
        (Step::Pick { target, paths, .. }, Answer::Verdict(Verdict::AppRefused))
            if paths.len() > 1 =>
        {
            Err(format!(
                "picking several files on {target:?} requires multiple=true"
            ))
        }
        (Step::Capture { id, path, clip, .. }, Answer::Verdict(Verdict::Dropped)) => Err(format!(
            "No pending captureScreenshot matches {id:?} and {path:?} with clip {clip:?}. Check the element id, its capture handler, the path and the clip."
        )),
        (Step::Emit { .. }, Answer::Verdict(verdict)) => Err(emit::refusal(client, verdict)?),
        (_, Answer::Verdict(Verdict::CommitRefused)) => Err(with_cause(client, refused())?),
        _ => Err(refused()),
    }
}

/// A refused commit ties a recorded cause to its input. No other verdict does.
pub(super) fn with_cause(client: &Client, refused: String) -> Result<String, String> {
    Ok(match refusal_cause(client)? {
        Some(cause) => format!("{refused} ({cause})"),
        None => refused,
    })
}

/// Why the last turn's commit was refused.
pub(super) fn refusal_cause(client: &Client) -> Result<Option<String>, String> {
    Ok(match recorded(client, Range::Last)?.pop() {
        Some(Recorded {
            commit: Commit::Refused { cause },
            ..
        }) => Some(cause.to_string()),
        _ => None,
    })
}

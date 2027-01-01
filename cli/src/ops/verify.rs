//! Authored tests and hostless counterexample replays.
use exact_diag::{Action, Applicability};
use exact_op::{Outcome, Request};
use exact_session::cli::web_test::{Browser, Unpublished};
use serde_json::Value;
use std::path::Path;

pub(super) fn web_test(request: &Request) -> Outcome {
    // A refused case must not need a browser or fetch its tools.
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hook = match signal_hook::flag::register(signal_hook::consts::SIGINT, cancelled.clone()) {
        Ok(hook) => hook,
        Err(e) => return Outcome::refused(vec![crate::internal(&e.to_string(), None)]),
    };
    let launch = move |app: &Path, dir: &Path| {
        if let Some(root) = std::env::var_os("EXACT_TOOLCHAIN_ROOT") {
            crate::install_parts(root.as_ref(), exact_toolchain::Use::Browser, app)
                .map_err(|why| why.to_string())?;
        }
        let web = exact_session_web::Web::launch_test(app, dir, cancelled.clone())?;
        Ok::<Box<dyn Browser>, Unpublished>(Box::new(web))
    };
    let result = exact_session::cli::web_test(request, &launch);
    signal_hook::low_level::unregister(hook);
    result
}

pub fn verify(given: &Request) -> Outcome {
    let request = &match exact_session::cli::in_folder(given) {
        Ok(request) => request,
        Err(refusal) => return Outcome::refused(vec![refusal]),
    };
    let only = request.string("target");
    let refused = super::check::configured(request, "app.contract", false, only)
        .filter(|out| out.result["ok"] != true);
    let mut outcome = match refused {
        Some(mut out) => {
            let entry = request.cwd.join("app.contract");
            super::check::shapes::explain(&request.cwd, &entry, only, &mut out.findings);
            Outcome::refused(out.findings)
        }
        None => with_replays(exact_session::cli::verify(request)),
    };
    if let Some(folder) = &given.target {
        for next in &mut outcome.next {
            next.why += &format!(", from `{folder}`");
        }
        let name = |file: &mut String| {
            if !file.starts_with("exact:") {
                *file = Path::new(folder).join(&*file).display().to_string();
            }
        };
        for finding in &mut outcome.findings {
            finding
                .range
                .iter_mut()
                .for_each(|range| name(&mut range.file));
            for related in &mut finding.related {
                name(&mut related.range.file);
            }
            for fix in &mut finding.fixes {
                if let Action::Edit { files } = &mut fix.action {
                    files.iter_mut().for_each(|edit| name(&mut edit.file));
                }
            }
        }
    }
    outcome
}

pub fn wait(request: &Request) -> Outcome {
    with_replays(exact_session::cli::wait(request))
}

fn with_replays(mut outcome: Outcome) -> Outcome {
    outcome.next.extend(replays(&outcome.result));
    outcome
}

fn replay_argv(input: &str, platform: Option<&str>) -> Option<Vec<String>> {
    let positional =
        |s: &str| (s == "-" || !s.starts_with('-')) && !crate::table::HOSTS.contains(&s);
    if input == "back" {
        return Some(vec!["exact".into(), "back".into()]);
    }
    let (op, arg) = input.split_once(' ')?;
    let mut argv = vec!["exact".into(), op.into()];
    match op {
        "open" if positional(arg) => {
            argv.push(arg.into());
            argv.extend(platform.map(|platform| format!("--target={platform}")));
        }
        "press" if positional(arg) && !arg.starts_with("node ") => argv.push(arg.into()),
        "clock" => {
            let ms: f64 = arg.strip_prefix('+')?.parse().ok()?;
            (ms.is_finite() && ms >= 0.).then_some(())?;
            argv.push(arg.into());
        }
        "type" => {
            // The journal writes the text as a JSON string. A test ID can contain spaces.
            let (target, text) = arg.match_indices(" \"").find_map(|(i, _)| {
                serde_json::from_str::<String>(&arg[i + 1..])
                    .ok()
                    .map(|text| (&arg[..i], text))
            })?;
            let target = positional(target).then_some(target)?;
            argv.extend([target.into(), format!("--text={text}")]);
        }
        _ => return None,
    }
    argv.iter().all(|arg| !arg.contains('\0')).then_some(argv)
}

/// A counterexample gets replay commands only when every input can be repeated by name.
fn replays(result: &Value) -> Vec<exact_op::Next> {
    use exact_session_verify::{PARTIAL_MODEL, TOOLS_SCOPE, UIKIT_MODEL};
    let unpreviewed = |model: &Value| {
        model == UIKIT_MODEL
            || model == PARTIAL_MODEL
            || model.as_str().is_some_and(|s| s.starts_with(TOOLS_SCOPE))
    };
    if result["world"]
        .as_array()
        .is_some_and(|world| world.iter().any(unpreviewed))
    {
        return vec![];
    }
    let claims = ["claims", "properties"]
        .into_iter()
        .flat_map(|k| result[k].as_array().into_iter().flatten());
    let mut next = vec![];
    for claim in claims.filter(|c| c["verdict"] == "false") {
        let inputs = claim["counterexample"]["inputs"]
            .as_array()
            .into_iter()
            .flatten();
        let platform = result["platform"].as_str();
        let commands = inputs.map(|value| replay_argv(value.as_str()?, platform));
        let commands: Option<Vec<_>> = commands.collect();
        let fact = claim["fact"].as_str().unwrap_or_default();
        let why = format!(
            "replays the {fact} counterexample from launch, in a session with no other journal"
        );
        next.extend(commands.into_iter().flatten().map(|argv| exact_op::Next {
            argv,
            why: why.clone(),
            applicability: Applicability::None,
        }));
    }
    next
}

#[cfg(test)]
mod tests {
    use super::replay_argv;

    #[test]
    fn hostless_replays_require_a_positional_target_and_an_os_argument() {
        for input in [
            "press web",
            "press --help",
            r#"type ios "x""#,
            r#"type title "\u0000""#,
        ] {
            assert!(replay_argv(input, None).is_none(), "{input}");
        }
        assert_eq!(
            replay_argv("press -", None).unwrap(),
            ["exact", "press", "-"]
        );
    }
}

//! The dials of the app's design that `dial` and `setDial` name (LLP 1172.020 E3).

use crate::CompileError;
use contract_syntax::scope::{dial_word, expand_dials, Dials, Kind, RuntimeDial, Scope};
use contract_syntax::{Binding, File, Span};

/// Whether a source can use one of the words.
pub(crate) fn named(texts: &[std::sync::Arc<str>]) -> bool {
    texts
        .iter()
        .any(|t| t.contains("dial(") || t.contains("setDial("))
}

/// Whether `design` has a run-time dial, which `dial(…)` reads in a file that
/// declares no `dial`.
pub(crate) fn runtime(design: Option<&str>) -> bool {
    design
        .filter(|text| text.contains("runtime"))
        .and_then(|text| exact_forma::parse(text).ok())
        .is_some_and(|design| design.dials.iter().any(|d| d.runtime))
}

/// Rewrite `dial` and `setDial` in the merged `file`, and give its root the
/// state of each run-time dial of the design. `words` is [`named`]'s answer.
pub(crate) fn expand(
    file: &mut File,
    scopes: &[Scope],
    words: bool,
) -> Result<(), Vec<CompileError>> {
    let design = file.design.as_ref();
    let runtime = design.is_some_and(|d| d.text.contains("runtime"));
    if !runtime && !words {
        return Ok(());
    }
    let word = || "dial".to_owned();
    let has = |name| {
        file.fns.iter().any(|f| f.name == name) || file.shapes.iter().any(|s| s.name == name)
    };
    let declared = has("dial");
    // A program of one file has no names in its scope.
    let one = (scopes.len() == 1 && declared).then(word);
    let mut dials = Dials {
        own: scopes
            .iter()
            .map(|s| one.clone().or(s.names.get(&(Kind::Call, word())).cloned()))
            .collect(),
        declared,
        set_declared: has("setDial"),
        ..Dials::default()
    };
    if let Some(design) = design {
        match exact_forma::parse(&design.text) {
            Err(_) => dials.unreadable = true,
            Ok(parsed) => {
                for d in &parsed.dials {
                    let name = d.name.value.clone();
                    if !d.runtime {
                        dials.fixed.push(name);
                    } else if let Some(line) = d.while_running() {
                        dials.runtime.push(RuntimeDial {
                            name,
                            initial: line.initial,
                            low: line.low,
                            high: line.high,
                            step: line.step,
                            persist: d.persist,
                            span: Span::at(d.name.line, d.name.col, d.name.col, design.source_id),
                        });
                    } else {
                        dials.unreadable = true;
                    }
                }
            }
        }
    }
    expand_dials(file, dials).map_err(|all| all.into_iter().map(CompileError::from).collect())
}

/// Give the root of `sample`, which was made from `app` after [`expand`], what the app's root
/// declares for its dials.
pub(crate) fn preview(app: &File, sample: &mut File) {
    let (Some(app), Some(root)) = (app.components.first(), sample.components.first_mut()) else {
        return;
    };
    let of = |b: &&Binding| dial_word(&b.name);
    root.states.extend(app.states.iter().filter(of).cloned());
    root.derives.extend(app.derives.iter().filter(of).cloned());
    let actions = app.actions.iter().filter(|a| dial_word(&a.name));
    root.actions.extend(actions.cloned());
    root.provides
        .extend(app.provides.iter().filter(of).cloned());
}

/// The plan records which dials need the host. Only the source map can locate them.
pub(crate) fn refusals(
    plan: &exact_plan::Plan,
    host: &str,
    map: Option<&crate::SourceMap>,
) -> Vec<CompileError> {
    if matches!(
        host,
        "web" | "linux" | "android" | "windows" | "ios" | "macos"
    ) || plan.dials.is_empty()
    {
        return Vec::new();
    }
    let design = map.and_then(|map| {
        let sources = map.parts().1;
        let id = sources.app_design_source.unwrap_or_default();
        let parsed = exact_forma::parse(sources.texts.get(id)?).ok()?;
        Some((id, parsed))
    });
    let line = |name: &str| {
        let (id, design) = design.as_ref()?;
        let name = &design.dials.iter().find(|d| d.name.value == name)?.name;
        Some(Span::at(name.line, name.col, name.col, *id as _))
    };
    let refusal = |dial: exact_plan::DialsRow| {
        let name = plan.str(dial.name);
        CompileError::from(contract_lower::LowerError {
            id: "forma-dial-target",
            span: line(name).unwrap_or_default(),
            message: format!("`{name}` changes while the app runs, which {host} does not show yet. Remove `runtime` and `setDial`"),
        })
    };
    plan.dials.iter().cloned().map(refusal).collect()
}

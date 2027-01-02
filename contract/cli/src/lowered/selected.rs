//! The two compiles of a program whose target leaves out arms of `exactPage().platform`
//! conditions (LLP 1258.003 D4).

use super::*;
use crate::cache::SessionCache;
use contract_syntax::Expr;
use std::sync::mpsc;

/// The program for one target, from a whole program that a language check accepted.
pub(crate) struct CheckedSelection {
    target: Option<String>,
    manifest: Vec<u8>,
    whole: File,
    file: Box<File>,
}

/// The largest view with which two compiles still run side by side. A node of a checked view has
/// taken 5 to 10 KiB in large apps, so the second view adds up to about 160 MiB.
const NODES_BESIDE: usize = 16_384;

/// Whether the selected program can compile while the whole one, which has this view, does.
/// A shared fill counts at each of its places, because lowering can give each its own nodes.
pub(super) fn fits_beside(whole: &contract_syntax::Expanded) -> bool {
    let nodes = contract_syntax::Node::walk(&whole.root.view);
    nodes.take(NODES_BESIDE + 1).count() <= NODES_BESIDE
}

type Candidate = (LoweredPlan, Option<SourceMap>, Option<Box<costs::Report>>);
pub(super) type Compiled = Result<Candidate, Vec<CompileError>>;

/// The worker can measure a plan before the other arms pass. Only the chosen plan gets a total.
fn accept(
    (plan, map, report): Candidate,
    refused: &sources::Refused,
) -> Result<(LoweredPlan, Option<SourceMap>), Vec<CompileError>> {
    if let Some(report) = report {
        if refused.errors.is_empty() && refused.data_words.is_empty() {
            report.publish()?;
        }
    }
    Ok((plan, map))
}

/// The compile of the selected program that ran beside the whole one, with what it adds to the
/// context when it counts.
struct Early {
    file: Box<File>,
    result: Compiled,
    warnings: Vec<CompileError>,
    paths: Vec<PathBuf>,
    cache: Option<SessionCache>,
}

/// Run `whole`, and `selected` on another thread from the moment that the whole program has
/// settled the selected one's types. There is no second result when the whole program stops
/// before that or does not [fit beside](fits_beside) it, when no thread can start and when
/// `selected` panics.
fn overlap<'c, T>(
    cx: &mut CompileCx<'c>,
    whole: impl FnOnce(&mut CompileCx<'c>) -> T,
    selected: impl FnOnce(&mut CompileCx<'_>, File, &mut Vec<CompileError>) -> Compiled + Send,
) -> (T, Option<Early>) {
    let inputs = cx.inputs();
    let mut cache = cx.cache.as_deref().map(SessionCache::fork_lowered);
    let observed = cx.observed_paths.is_some();
    let (ready, settled) = mpsc::sync_channel::<Box<File>>(1);
    std::thread::scope(|scope| {
        // As much stack as a main thread has: a thread gets 2 MiB otherwise.
        let builder = std::thread::Builder::new()
            .name(contract_syntax::progress::SELECTED.into())
            .stack_size(8 * 1024 * 1024);
        let worker = builder.spawn_scoped(scope, move || {
            let file = settled.recv().ok()?;
            let (mut warnings, mut paths) = (Vec::new(), Vec::new());
            let mut cx = CompileCx {
                cache: cache.as_mut(),
                observed_paths: observed.then_some(&mut paths),
                ..inputs
            };
            let result = selected(&mut cx, (*file).clone(), &mut warnings);
            drop(cx);
            Some(Early {
                file,
                result,
                warnings,
                paths,
                cache,
            })
        });
        // This frame owns the sender, so a panic in `whole` drops it and ends the worker's wait.
        let mut owned = std::mem::take(cx);
        owned.selected_ready = Some(ready);
        let whole = whole(&mut owned);
        owned.selected_ready = None;
        *cx = owned;
        let early = worker.ok().and_then(|worker| worker.join().ok().flatten());
        (whole, early)
    })
}

/// Compile a loaded program. When its target leaves out some arms, the whole program is compiled
/// first, for no host: that checks every arm as a check without a host does (LLP 1258.003 D4).
/// `exact check` checks and then admits in one session: its check is the compile for no host, and
/// its admission takes the selected program from it. A target that refuses only the selected
/// program compiles the whole one: a route can name a scroller of an arm that is left out.
/// What only the target warns about comes from the admission then.
/// The two compiles of a build overlap ([`overlap`]), unless the view is so large that both would
/// take too much memory: the second then starts when the first has given its view back. The whole
/// program's errors still come first, and the selected program's result counts only when the whole
/// one is accepted.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_loaded_lowered(
    cx: &mut CompileCx<'_>,
    path: &Path,
    app_root: &Path,
    file: File,
    mut sources: sources::Sources,
    target: Target<'_>,
    Outputs {
        mut warned,
        holes: holes_out,
        whole: observe,
    }: Outputs<'_, '_>,
    refused: &mut sources::Refused,
) -> Result<(LoweredPlan, Option<SourceMap>), Vec<CompileError>> {
    let checked = cx.checked.take();
    let admitting = checked.is_some();
    cx.selected = sources.selected.take();
    if cx.selected.is_none() {
        let serving = serving_origin(&file, target.5).map_err(|e| vec![sources.resolve(e.into())]);
        // Another error comes first, as it does when the whole program is compiled.
        let compiled = compile_loaded_once(
            cx, path, app_root, file, sources, target, warned, holes_out, refused,
        )?;
        serving?;
        return accept(compiled, refused);
    }
    let checking = holes_out.is_some();
    let known = checked.filter(|checked| {
        !checking
            && checked.target == cx.page_target
            && checked.manifest == sources.manifest_bytes
            && checked.whole == file
    });
    let warn = warned.is_some() || admitting;
    let compile = |cx: &mut CompileCx<'_>, file, sources, own: &mut Vec<CompileError>| {
        compile_loaded_once(
            cx,
            path,
            app_root,
            file,
            sources,
            target,
            warn.then_some(own),
            None,
            &mut sources::Refused::default(),
        )
    };
    let mut early = None;
    let selected = if let Some(known) = known {
        cx.selected = None;
        known.file
    } else {
        // A check does not compile the selected program, and the design server stops that
        // compile early.
        let serial = checking || cx.retention.is_some();
        #[cfg(test)]
        let serial = serial || cx.serial;
        let (capture, surfaces, profile, port, tier, _) = target;
        let whole = |cx: &mut CompileCx<'_>| {
            // The last plan and the design server's state belong to the selected program.
            let kept = (cx.cache.take(), cx.retention.take());
            let whole = compile_loaded_once(
                cx,
                path,
                app_root,
                file.clone(),
                sources.clone(),
                (capture, surfaces, profile, port, tier, None),
                warned.as_deref_mut(),
                holes_out,
                refused,
            );
            (cx.cache, cx.retention) = kept;
            whole
        };
        let whole = if serial {
            whole(cx)
        } else {
            let sources = sources.clone();
            let (whole, compiled) =
                overlap(cx, whole, |cx, file, own| compile(cx, file, sources, own));
            early = compiled;
            whole
        };
        // The whole program has arms that the target never shows. The compile for the target gives
        // what concerns only some hosts.
        if let Some(warned) = warned.as_deref_mut().filter(|_| cx.page_target.is_some()) {
            warned.retain(|warning| !contract_lower::warning_rank::some_hosts(&warning.id));
        }
        let selected = cx.selected.take().expect("only this function takes it");
        if checking {
            if whole.is_ok() && refused.data_words.is_empty() {
                cx.checked = Some(CheckedSelection {
                    target: cx.page_target.clone(),
                    manifest: sources.manifest_bytes,
                    whole: file,
                    file: selected,
                });
            }
            return accept(whole?, refused);
        }
        let (plan, map, _) = whole?;
        if let Some(observe) = observe {
            let plan = match &plan {
                LoweredPlan::Ordinary(plan) => plan,
                LoweredPlan::Collection(app, _) => app.plan(),
            };
            observe(
                plan,
                &map.expect("a build captures the whole program's source map"),
            );
        }
        selected
    };
    // The whole program can still replace this one below, with the requests of the other arms.
    serving_origin(&selected, target.5).map_err(|e| vec![sources.resolve(e.into())])?;
    let (refuse_whole, mut took_whole) = (cx.refuse_whole, false);
    let mut own = Vec::new();
    // A later try of the whole program can settle more types than the first.
    let first = match early.filter(|early| early.file == selected) {
        Some(early) => {
            if let (Some(cache), Some(fork)) = (cx.cache.as_deref_mut(), early.cache) {
                cache.adopt_lowered(fork);
            }
            if let Some(paths) = &mut cx.observed_paths {
                paths.extend(early.paths);
            }
            #[cfg(test)]
            {
                cx.overlapped += 1;
            }
            own = early.warnings;
            early.result
        }
        None => {
            let _phase = progress::phase(progress::SELECTED, || []);
            compile(cx, *selected, sources.clone(), &mut own)
        }
    };
    let result = first.or_else(|errors| {
        if refuse_whole || errors.iter().any(|e| e.id == crate::budget::ID) {
            return Err(errors);
        }
        own.clear();
        let mut sources = sources;
        sources.select_map_layers(&file);
        let whole = compile(cx, file, sources, &mut own).inspect(|_| took_whole = true);
        whole.map_err(|all| {
            if all.iter().any(|e| e.id == crate::budget::ID) {
                all
            } else {
                errors
            }
        })
    });
    cx.took_whole = took_whole;
    // Leaving out an arm adds no list steps. The compile of the whole program names their limits,
    // and a check groups them by input.
    own.retain(|warning| warning.id != "lower-termination-bound");
    if let Some(warned) = warned {
        own.retain(|warning| !warned.contains(warning));
        warned.append(&mut own);
    } else {
        cx.target_warnings = own;
    }
    accept(result?, refused)
}

/// [`declare_inferred_types`] from the whole program, for a reader that does not lower it.
pub(crate) fn infer_selected_types(
    selected: &mut File,
    whole: &File,
    strings: Option<std::sync::Arc<contract_types::strings::Strings>>,
) {
    let style = contract_lower::tags::style;
    if let Ok(checked) = contract_types::check_all_for_verification(whole, style, strings) {
        declare_inferred_types(selected, &checked);
    }
}

/// Write the types that `checked` inferred into the declarations of `selected` that name none. An
/// arm that is left out can hold the only call or write that settles one.
pub(super) fn declare_inferred_types(selected: &mut File, checked: &contract_types::Checked<'_>) {
    let written = |ty: &contract_types::Ty, span| {
        let ty = Some(ty).filter(|ty| ty.is_complete())?;
        contract_types::stores::written(ty, span)
    };
    // The types of the root follow its expansion, which has the router before its states.
    let root = std::iter::once(&checked.expanded.root);
    let components = root.chain(checked.file.components.iter().skip(1));
    for (component, types) in components.zip(&checked.types.components) {
        let mut owners = selected.components.iter_mut();
        let Some(owner) = owners.find(|c| c.name == component.name) else {
            continue;
        };
        for (action, params) in component.actions.iter().zip(&types.actions) {
            let Some(own) = owner.actions.iter_mut().find(|a| a.name == action.name) else {
                continue;
            };
            for (param, ty) in own.params.iter_mut().zip(params) {
                param.ty = param.ty.take().or_else(|| written(ty, param.span));
            }
        }
        for (state, ty) in component.states.iter().zip(&types.slots) {
            let empty = matches!(&state.expr, Expr::None(_))
                || matches!(&state.expr, Expr::List(items, _) if items.is_empty());
            let own = owner.states.iter_mut().find(|s| s.name == state.name);
            if let (Some(own), Some(ty)) = (own.filter(|_| empty), written(ty, state.span)) {
                own.expr = Expr::Typed(Box::new(state.expr.clone()), ty, state.span);
            }
        }
    }
}

#[cfg(test)]
#[path = "selected_tests.rs"]
mod tests;

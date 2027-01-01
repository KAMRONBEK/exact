//! The turn of a page's script: what surrounds the body of an action.
use super::*;
use crate::active::events;
use exact_plan::EventKind as E;

/// What later stages read about the turn.
pub(super) struct Turn {
    pub locals: bool,
    pub window_pins: bool,
    pub focus_loss: bool,
    pub patch_guard: bool,
    pub after_scroll: bool,
}

pub(super) fn wire(
    plan: &Plan,
    (page, census): (&Page, &Census),
    build: Build,
    kinds: &[E],
    instance_slots: &crate::routes::InstanceSlots,
    adoption_inputs: &crate::viewport_list::Adoption,
    derive_validation: &str,
    mut runtime: String,
) -> Checked<(String, Turn)> {
    let Build {
        development,
        routed,
        route_blur,
        platform,
        delivery,
        data_module,
        instances,
        has_kept,
        viewport_lists,
        cold_patch,
        cooperative,
        retire,
        hover,
        journal,
        late,
        popovers,
        locale,
        ..
    } = build;
    let split = routed && !plan.route_splits.is_empty();
    let finite = pick(
        crate::resource::guarded(plan, None) || plan.facts.expr_finite.get(),
        include_str!("finite.js"),
    );
    let forgets = has_kept && plan.facts.route_options.fresh.is_some();
    let restart = crate::web_persist::declared_values(plan, census);
    let guarded_turn = host::guarded_turn(plan, forgets, &restart)?;
    let mut pairs = vec![
        ("/*finite*/", finite),
        (
            "/*split-push.save*/",
            pick(split, "splitPush:routeSplitPush,"),
        ),
        (
            "/*split-push.restore*/",
            pick(split, "routeSplitPush=saved.splitPush;"),
        ),
        ("/*route.prepare*/", ""),
    ];
    let hooks = guarded_turn.iter();
    pairs.extend(hooks.map(|(hook, code)| (*hook, code.as_str())));
    crate::route_results::wire(plan, &mut runtime)?;
    let mut runtime = host::replace_many(&runtime, &pairs, false).unwrap_or(runtime);
    let locals = instances
        && !cold_patch
        && (page.cold.actions() || page.cold.reader)
        && adoption_inputs.locals;
    if locals {
        crate::viewport_list::undo_early(&mut runtime)?;
    }
    let window_pins = census.mode_children && crate::window_mode::managed_pins(plan);
    let runtime = crate::window_mode::turn(plan, runtime, window_pins, census)?;
    let runtime = crate::leaf_updates::turn(plan, runtime)?;
    let runtime = events::replace_once(&runtime, "/*turn.validate*/", derive_validation)?;
    let mut runtime = if development {
        crate::turn_work::instrument(runtime)?
    } else {
        crate::turn_work::report(plan, runtime)?
    };
    // The cache journal and route publication already guard unrelated turns.
    let focus_loss = events::focus_loss(kinds);
    let patch_guard = !journal
        && !route_blur
        && (focus_loss
            || plan.facts.modules.has_views()
            || kinds
                .iter()
                .any(|k| matches!(k, E::Focus | E::Focusin | E::Toggle | E::Close))
            || kinds.contains(&E::Change) && crate::active::departing_field(plan));
    let dialog = crate::commands::transactional(plan);
    if cooperative {
        runtime.after(
            "function turn(body){",
            "if(turn.boot){turn.boot.push(body);return 'Deferred';}",
        )?;
    }
    if patch_guard {
        // Dialog staging already owns its focus events and discards them on refusal.
        let idle = pick(dialog, "&&!dialogBusy");
        runtime.after(
            "function turn(body){",
            &format!("if(patching{idle}){{queueMicrotask(()=>turn(body));return;}}"),
        )?;
    }
    let blur = retire && focus_loss;
    if !locale {
        crate::texts::commit(plan, &mut runtime)?;
    }
    runtime = events::retirement_turn(runtime, hover, blur, dialog)?;
    runtime = crate::commands::scheme_turn(plan, runtime, census.scheme_cookie.as_ref())?;
    runtime = crate::number_rows::wire(plan, runtime, true)?;
    if delivery {
        runtime = sources::wire(plan, runtime, instance_slots, late, development)?;
        if crate::request_answers::enabled(plan, census) {
            sources::any_number(plan, &mut runtime)?;
        }
        runtime = crate::live_reads::wire(plan, runtime)?;
        if has_kept {
            runtime = crate::web_keep::template(plan, runtime)?;
        }
        sources::attach_pointers(plan, &mut runtime);
    } else if viewport_lists {
        crate::viewport_list::journal(plan, &mut runtime)?;
    }
    let after_scroll = delivery
        && platform
        && (kinds.contains(&E::Scroll) || kinds.contains(&E::Scrollend))
        && sources::order_scroll(plan, &mut runtime)?;
    if cooperative {
        runtime.after(
            "function platformSample(first=false){platformFrame=null;",
            "if(turn.boot)return;",
        )?;
        if !data_module {
            // The start does not pause behind the first-paint guard, which it finds only if the
            // guard is left to the first turn to remove.
            runtime.patch("r._viewportReveal?.();", "")?;
        }
    }
    runtime = crate::commands::wire(
        plan,
        runtime,
        development,
        popovers,
        data_module,
        census.list_windows.enabled(),
    )?;
    runtime = crate::world::wire(plan, runtime)?;
    runtime = crate::media::wire(plan, runtime)?;
    if viewport_lists && !platform {
        runtime.patch(
            "addEventListener('pagehide',event=>{if(event.persisted)return;hidden=true;",
            concat!(
                "function retireRows(event){if(event.persisted||hidden)return;hidden=true;",
                "removeEventListener('pagehide',retireRows);",
                "r.removeEventListener('exact-retire',retireRows);"
            ),
        )?;
        runtime.patch(
            "verdict='Accepted';});",
            concat!(
                "verdict='Accepted';}addEventListener('pagehide',retireRows);",
                "r.addEventListener('exact-retire',retireRows);"
            ),
        )?;
    }
    let turn = Turn {
        locals,
        window_pins,
        focus_loss,
        patch_guard,
        after_scroll,
    };
    Ok((runtime, turn))
}

//! Sends that a mounted game answers: a permission for its shake (LLP 1183.000 F5), and the models
//! of its reserved places (LLP 1183.007 L6).
use crate::share::{each_send, refused_at};
use crate::{CompileError, SourceMap};
use contract_syntax::{Expr, File};
use exact_plan::{ActionsId, Opcode, Plan, StrId};
use exact_plan::{GAME_SENDS, LOADED_MODEL, LOAD_MODEL_SEND, PERMISSION_SEND, UNLOAD_MODEL_SEND};
use exact_plan_analysis::page::skips_command;

/// Tell `requestPermission("accelerometer", "world")`, `loadModel("world", place, url)` and
/// `unloadModel("world", place)` from an app's own sources of those names, which are declared or
/// take other arguments. A function that only app.ts exports is not known here, so it cannot take
/// these.
pub(crate) fn name_sends(file: &mut File) {
    let own = |name: &str| {
        file.modules.iter().any(|m| m.name == name) || file.sources.iter().any(|s| s.name == name)
    };
    let sends = GAME_SENDS.map(|send| (!own(&send[1..])).then_some(send));
    for action in file.components.iter_mut().flat_map(|c| &mut c.actions) {
        each_send(&mut action.body, &mut |source, args, _| {
            let named = match (source.as_str(), args) {
                ("requestPermission", [Expr::Str(what, _), ..]) if what == "accelerometer" => {
                    PERMISSION_SEND
                }
                ("loadModel", [Expr::Str(..), _, _]) => LOAD_MODEL_SEND,
                ("unloadModel", [Expr::Str(..), _]) => UNLOAD_MODEL_SEND,
                _ => return,
            };
            if sends.contains(&Some(named)) {
                *source = named.into();
            }
        });
    }
}

/// Refuse a reachable game request when the target has no host to answer it.
pub(crate) fn refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    if target == "web" {
        return Vec::new();
    }
    let sent = GAME_SENDS.into_iter().filter(|send| {
        let mut sources = plan.sources.iter();
        sources.any(|s| plan.str(s.name) == *send)
    });
    sent.flat_map(|send| refused(plan, target, map, send))
        .collect()
}

fn refused(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    send: &'static str,
) -> Vec<CompileError> {
    let mut calls = Vec::new();
    for (id, action) in plan.actions.iter().enumerate() {
        let body = plan.code_at(action.body);
        let ops: Vec<_> = exact_plan::bytecode::instructions_of(body)
            .flatten()
            .collect();
        calls.extend(ops.iter().enumerate().filter_map(|(at, op)| {
            let sends = op.op == Opcode::Send && plan.str(StrId(op.args[1] as u32)) == send;
            let action = ActionsId(id as u32);
            if !sends || skips_command(plan, &ops, at, target) {
                return None;
            }
            let answers = match target {
                "android" => true,
                "ios" | "macos" => !lists_clips(plan, op.args[0]),
                _ => false,
            };
            if answers && send != PERMISSION_SEND {
                return None;
            }
            if send == PERMISSION_SEND && map.is_some_and(|map| map.motion_game(action, op.pc)) {
                return None;
            }
            Some((action, op.pc))
        }));
    }
    if calls.is_empty() {
        return Vec::new();
    }
    let sites = calls.iter().filter_map(|&(id, pc)| map?.command(id, pc));
    if send == PERMISSION_SEND {
        let message = r#"For `requestPermission("accelerometer", …)`, declare the canvas name under `worlds` in app.json with the game's package."#;
        return refused_at(sites, "permission-target", message);
    }
    if matches!(target, "ios" | "macos") {
        let message = format!(
            r#"`{target}` answers `{}` without the model's animations. Declare the mutation as `shape bool`, or call it only where the `platform` field of `exactPage()` is `"web"` or `"android"`."#,
            &send[1..]
        );
        return refused_at(sites, "model-target", &message);
    }
    let message = format!(
        r#"`{target}` does not answer `{}` yet. Call it only where the `platform` field of `exactPage()` is `"web"`, `"android"`, `"ios"` or `"macos"`."#,
        &send[1..]
    );
    refused_at(sites, "model-target", &message)
}

/// Whether the mutation takes the animations of the model it loads.
fn lists_clips(plan: &Plan, mutation: u64) -> bool {
    let row = &plan.mutations[mutation as usize];
    plan.str(plan.type_(row.ty).name) == LOADED_MODEL
}

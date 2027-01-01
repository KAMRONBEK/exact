//! Property certification and dynamic walk evaluation (`LLP 1196` D3a, D3b).
//!
//! Every inline `Component.properties` entry and every property of `app.test.contract` has a
//! claim:
//! 1. `OnlyWrites` / `writes none` -> static `EffectFootprint` + `contract-certify-validator`
//!    (`Evidence::Checked(Validation::frame())`).
//! 2. `always` / `after` `expect <expr>` -> attempts binary64 linear certification via
//!    `contract-certify` + `contract-certify-validator` (`Evidence::Checked(Validation::linear_cert())`).
//! 3. The walk checks uncertified `always` expressions once per state and `after` expressions
//!    on each matching input, including those merged into a known state. A fresh session
//!    replays each counterexample before the verifier reports `Outcome::False`.
//! 4. `never refuses`, `command` and `expect state` lines are not evaluated. Their observation
//!    format distinguishes `some(1)` from `1` and `-0` from `0`, and the walk's values do not.
use crate::api::{Claim, Counterexample, Evidence, Outcome, Validation};
use crate::facts::Replay;
use crate::walk::{Input, Walk};
use contract_analyze::{check_locality, compute_footprints, expr_read_slots, Locality};
use contract_certify::{certify_property, CertVerdict};
use contract_syntax::{
    BinOp, Component, Expanded, Expr, File, PropertyDecl, PropertyForm, PropertyKind, UnOp,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Read the properties of `app.test.contract`, if present.
pub fn read_sidecar(app: &Path) -> Result<Vec<PropertyDecl>, String> {
    let file = app.join("app.test.contract");
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("app.test.contract: {e}")),
    };
    contract::properties(&text).map_err(|e| format!("app.test.contract: {e}"))
}

pub fn declarations<'a>(
    file: &'a File,
    expanded: &'a Expanded,
    sidecar: &'a [PropertyDecl],
) -> impl Iterator<Item = (&'a Component, &'a PropertyDecl)> {
    std::iter::once(&expanded.root)
        .chain(file.components.iter().filter(|c| c.name != expanded.root.name))
        .flat_map(|comp| comp.properties.iter().map(move |p| (comp, p)))
        .chain(sidecar.iter().map(|p| (&expanded.root, p)))
}

/// Evaluate inline component properties and sidecar properties against `walk`.
pub fn check_all(
    file: &File,
    expanded: &Expanded,
    sidecar: &[PropertyDecl],
    walk: &Walk,
    replay: Replay,
) -> Vec<Claim<String>> {
    let footprints = compute_footprints(file, expanded);
    declarations(file, expanded, sidecar)
        .map(|(comp, prop)| check_one(file, expanded, comp, prop, &footprints, walk, replay))
        .collect()
}

fn unknown(prop: &PropertyDecl, obligation: String, detail: &str) -> Claim<String> {
    Claim::authored(prop.name.clone(), Outcome::Unknown { obligation }, detail.into())
}

fn unchecked_forms(prop: &PropertyDecl) -> Option<&'static str> {
    if prop.kind == PropertyKind::NeverRefuses {
        return Some("`never refuses`");
    }
    let command = prop.lines.iter().any(|l| matches!(l.form, PropertyForm::Command { .. }));
    let state = prop.lines.iter().any(|l| matches!(l.form, PropertyForm::Hold { .. }));
    match (command, state) {
        (true, true) => Some("`command` and `expect state`"),
        (true, false) => Some("`command`"),
        (false, true) => Some("`expect state`"),
        (false, false) => None,
    }
}

fn check_one(
    file: &File,
    expanded: &Expanded,
    comp: &Component,
    prop: &PropertyDecl,
    footprints: &contract_analyze::ProgramFootprints,
    walk: &Walk,
    replay: Replay,
) -> Claim<String> {
    if let Some(forms) = unchecked_forms(prop) {
        let mut rest = prop.clone();
        rest.lines
            .retain(|l| matches!(l.form, PropertyForm::OnlyWrites(_) | PropertyForm::Expr(_)));
        let mut detail = "no line of this property was checked";
        if !rest.lines.is_empty() {
            let claim = check_one(file, expanded, comp, &rest, footprints, walk, replay);
            if !matches!(claim.outcome(), Outcome::Held { .. }) {
                return claim;
            }
            detail = "the other lines of this property held";
        }
        // `contract verify` reads only the properties of `app.test.contract`.
        let inline = comp.properties.iter().any(|p| std::ptr::eq(p, prop));
        let outcome = if inline {
            let obligation =
                format!("move {forms} to `app.test.contract` and run `contract verify`");
            Outcome::Unknown { obligation }
        } else {
            let reason = format!("`exact verify` does not check {forms}. Run `contract verify`");
            Outcome::NotProven { reason }
        };
        return Claim::authored(prop.name.clone(), outcome, detail.into());
    }
    if prop.lines.is_empty() {
        return unknown(
            prop,
            "write a line that states the rule".into(),
            "the property has no lines",
        );
    }
    let all_frame = prop.lines.iter().all(|l| matches!(l.form, PropertyForm::OnlyWrites(_)));

    match certify_property(file, expanded, comp, prop, &BTreeSet::new()) {
        CertVerdict::Checked { certificates, .. }
            if certificates.iter().all(|c| contract_certify_validator::validate(c).is_ok()) =>
        {
            let count = certificates.len();
            let mut assumes = Vec::new();
            let (validation, detail) = if all_frame {
                assumes.push("static call-graph EffectFootprint closure (LLP 1196 D3a)".into());
                (
                    Validation::frame(),
                    format!("statically certified frame property across {count} certificate(s)"),
                )
            } else {
                assumes.push(
                    "binary64 safe-integer linear certificate validated by contract-certify-validator (LLP 1196 D3b)"
                        .into(),
                );
                assumes.extend(locality_note(comp, prop, footprints));
                (
                    Validation::linear_cert(),
                    format!(
                        "inductively certified over all reachable inputs ({count} certificate(s))"
                    ),
                )
            };
            Claim::authored(
                prop.name.clone(),
                Outcome::Held { evidence: Evidence::Checked(validation) },
                detail,
            )
            .assuming(&assumes)
        }
        CertVerdict::Checked { .. } => unknown(
            prop,
            "certificate failed independent contract-certify-validator check".into(),
            "internal validator mismatch",
        ),
        CertVerdict::Unknown { reason, .. } if all_frame => {
            unknown(prop, reason, "static write-frame property could not be certified")
        }
        // A failed joint certificate says nothing about the remaining lines.
        // Keep looking past unresolved lines for a replayable counterexample.
        CertVerdict::Unknown { .. } if prop.lines.len() > 1 => {
            let mut unresolved = None;
            let mut evidence = Evidence::Checked(Validation::linear_cert());
            let mut assumptions = BTreeSet::new();
            for line in &prop.lines {
                let single = PropertyDecl {
                    lines: vec![line.clone()],
                    name: prop.name.clone(),
                    kind: prop.kind.clone(),
                    span: prop.span,
                };
                let claim = check_one(file, expanded, comp, &single, footprints, walk, replay);
                match claim.outcome() {
                    Outcome::False { .. } => return claim,
                    Outcome::Unknown { .. } | Outcome::NotProven { .. } => {
                        unresolved.get_or_insert(claim);
                    }
                    Outcome::Held { evidence: line_evidence } => {
                        assumptions.extend(claim.assumes().iter().cloned());
                        if !matches!(line_evidence, Evidence::Checked(_)) {
                            evidence = line_evidence.clone();
                        }
                    }
                }
            }
            unresolved.unwrap_or_else(|| {
                Claim::authored(
                    prop.name.clone(),
                    Outcome::Held { evidence },
                    format!("all {} lines held when checked separately", prop.lines.len()),
                )
                .assuming(&Vec::from_iter(assumptions))
            })
        }
        CertVerdict::Unknown { reason, .. } => {
            let PropertyForm::Expr(expr) = &prop.lines[0].form else {
                return unknown(prop, reason, "unsupported property form");
            };
            eval_over_walk(expanded, comp, prop, expr, footprints, walk, replay, &reason)
        }
    }
}

fn expressions(prop: &PropertyDecl) -> impl Iterator<Item = &Expr> {
    prop.lines.iter().filter_map(|l| match &l.form {
        PropertyForm::Expr(e) => Some(e),
        _ => None,
    })
}

fn locality_note(
    comp: &Component,
    prop: &PropertyDecl,
    footprints: &contract_analyze::ProgramFootprints,
) -> Option<String> {
    let reads = expressions(prop).flat_map(|expr| expr_read_slots(comp, expr)).collect();
    match check_locality(footprints, &reads) {
        Locality::ComponentLocal { component } => {
            Some(format!("component-local: `{component}` (closed under host props and actions)"))
        }
        Locality::WholeProgram { .. } => None,
    }
}

fn eval_over_walk(
    expanded: &Expanded,
    comp: &Component,
    prop: &PropertyDecl,
    expr: &Expr,
    footprints: &contract_analyze::ProgramFootprints,
    walk: &Walk,
    replay: Replay,
    cert_reason: &str,
) -> Claim<String> {
    let assumes: Vec<_> = locality_note(comp, prop, footprints).into_iter().collect();
    let mut targets: Vec<_> = match prop.kind {
        PropertyKind::Always => walk.states.iter().map(|s| (s, None)).collect(),
        PropertyKind::After(_) | PropertyKind::Clock => walk
            .arrivals
            .iter()
            .filter(|a| a.triggers(&prop.kind))
            .map(|a| (&walk.states[a.to], Some(a)))
            .collect(),
        _ => {
            return unknown(
                prop,
                cert_reason.into(),
                "property kind is not evaluated dynamically by hostless walk",
            )
        }
    };
    let mut scopes = BTreeMap::new();
    for (i, instance) in expanded.instances.iter().enumerate() {
        if instance.component == comp.name {
            scopes.insert(i as u32, Vec::new());
        }
    }
    if scopes.is_empty() {
        return unknown(prop, cert_reason.into(), "no instance of the component was reached");
    }
    if let PropertyKind::After(name) = &prop.kind {
        if scopes.len() > 1 {
            return unknown(
                prop,
                format!(
                    "use `{}` once, or move `after \"{name}\"` to a component that is used once",
                    comp.name
                ),
                &format!(
                    "`{}` checks `after \"{name}\"` in `{}`, which is used {} times. The walk cannot tell which use ran the action",
                    prop.name, comp.name, scopes.len()
                ),
            );
        }
        let shared = format!("{}::{name}", comp.name);
        let own: BTreeSet<_> = expanded
            .component_actions()
            .filter(|(instance, _)| instance.component == comp.name)
            .map(|(_, action)| action)
            .filter(|action| action.split('#').next() == Some(name))
            .chain([shared.as_str()])
            .collect();
        targets
            .retain(|(_, arrival)| arrival.is_some_and(|a| a.ran(|action| own.contains(action))));
    }
    if targets.is_empty() {
        return unknown(
            prop,
            format!(
                "reach the property's triggering transition or certify statically ({cert_reason})"
            ),
            "no reached state triggered this property",
        );
    }
    for (slot, owner) in expanded.root.states.iter().zip(&expanded.state_instances) {
        if let Some(scope) = scopes.get_mut(owner) {
            scope.push(slot.name.as_str());
        }
    }
    for (&(state, arrival), scope) in
        targets.iter().flat_map(|t| scopes.values().map(move |s| (t, s)))
    {
        let cur = slot_env(scope, &state.writes);
        let old = arrival.map(|a| slot_env(scope, &walk.states[a.parent].writes));
        match eval_expr(expr, comp, &cur, old.as_ref(), 0) {
            Ok(Val::Bool(true)) => {}
            Ok(Val::Bool(false)) => {
                let (path, key) = if let Some(a) = arrival {
                    let mut path = walk.states[a.parent].path.clone();
                    path.push(a.input.clone());
                    (path, a.key)
                } else {
                    (state.path.clone(), state.observed.key)
                };
                let counterexample =
                    Counterexample { inputs: path.iter().map(Input::to_string).collect() };
                let detail = format!(
                    "property violated at `{}` (state values: {})",
                    crate::facts::joined(&path),
                    format_env(&cur)
                );
                return match replay(&path, false)
                    .and_then(|r| counterexample.replayed(key, r.key, r.checkpoint, r.inputs))
                {
                    Ok(replayed) => Claim::authored(
                        prop.name.clone(),
                        Outcome::False {
                            evidence: Evidence::of(walk.walked.clone()),
                            counterexample: replayed,
                        },
                        detail,
                    )
                    .assuming(&assumes),
                    Err(why) => {
                        unknown(prop, format!("a counterexample that replays ({why})"), &detail)
                    }
                };
            }
            Ok(other) => {
                return unknown(
                    prop,
                    format!("boolean property expression (evaluated to {other:?})"),
                    "property did not evaluate to a boolean",
                )
            }
            Err(why) => {
                return unknown(
                    prop,
                    format!(
                        "evaluate property expression ({why}); static certifier: {cert_reason}"
                    ),
                    "property expression could not be evaluated on walk state",
                )
            }
        }
    }
    let unit = if prop.kind == PropertyKind::Always { "reached state(s)" } else { "transition(s)" };
    Claim::authored(
        prop.name.clone(),
        Outcome::Held { evidence: Evidence::of(walk.walked.clone()) },
        format!("held across {} {unit}", targets.len()),
    )
    .assuming(&assumes)
}

#[derive(Clone, Debug, PartialEq)]
enum Val {
    Num(f64),
    Bool(bool),
    Str(String),
    None,
}

/// The states the walk has recorded. A property that reads one it has not recorded is
/// unknown, never judged on the initial value.
fn slot_env(scope: &[&str], writes: &BTreeMap<String, String>) -> BTreeMap<String, Val> {
    scope
        .iter()
        .filter_map(|&slot| {
            let raw = writes.get(slot)?;
            let name = slot.split_once('#').map_or(slot, |(name, _)| name);
            Some((name.to_owned(), parse_written(raw)))
        })
        .collect()
}

fn parse_written(raw: &str) -> Val {
    let s = raw.trim();
    if s == "true" {
        return Val::Bool(true);
    }
    if s == "false" {
        return Val::Bool(false);
    }
    if s == "none" || s == "null" || s == "()" {
        return Val::None;
    }
    if let Ok(n) = s.parse::<f64>() {
        return Val::Num(n);
    }
    if let Ok(unquoted) = serde_json::from_str::<String>(s) {
        return Val::Str(unquoted);
    }
    Val::Str(s.to_string())
}

fn format_env(env: &BTreeMap<String, Val>) -> String {
    env.iter()
        .filter(|(k, _)| !k.contains('.'))
        .map(|(k, v)| match v {
            Val::Num(n) => format!("{k}={n}"),
            Val::Bool(b) => format!("{k}={b}"),
            Val::Str(s) => format!("{k}={s:?}"),
            Val::None => format!("{k}=none"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn eval_expr(
    expr: &Expr,
    comp: &Component,
    env: &BTreeMap<String, Val>,
    old: Option<&BTreeMap<String, Val>>,
    depth: usize,
) -> Result<Val, String> {
    if depth > 32 {
        return Err("expression nesting limit".into());
    }
    match expr {
        Expr::Number(n, _) => Ok(Val::Num(*n)),
        Expr::Bool(b, _) => Ok(Val::Bool(*b)),
        Expr::Str(s, _) => Ok(Val::Str(s.clone())),
        Expr::None(_) => Ok(Val::None),
        // The walk holds an enum in the engine's stored form, which no text
        // spelling of the variant equals: say unknown, never a wrong verdict.
        Expr::EnumVariant { .. } => Err("an enum value, which properties do not compare".into()),
        Expr::Typed(inner, ..) => eval_expr(inner, comp, env, old, depth + 1),
        Expr::Ident(name, _) => {
            if let Some(v) = env.get(name) {
                return Ok(v.clone());
            }
            if let Some(d) = comp.derives.iter().find(|d| d.name == *name) {
                return eval_expr(&d.expr, comp, env, old, depth + 1);
            }
            Err(format!("unknown slot `{name}`"))
        }
        Expr::Call(name, args, _) if name == "old" && args.len() == 1 => {
            let old_env = old.ok_or("`old(...)` requires a prior state")?;
            match &args[0] {
                Expr::Ident(slot, _) => {
                    old_env.get(slot).cloned().ok_or_else(|| format!("unknown `old({slot})`"))
                }
                _ => Err("`old(...)` requires a slot identifier".into()),
            }
        }
        Expr::Unary(UnOp::Not, x, _) => match eval_expr(x, comp, env, old, depth + 1)? {
            Val::Bool(b) => Ok(Val::Bool(!b)),
            _ => Err("`!` requires bool".into()),
        },
        Expr::Unary(UnOp::Neg, x, _) => match eval_expr(x, comp, env, old, depth + 1)? {
            Val::Num(n) => Ok(Val::Num(-n)),
            _ => Err("`-` requires number".into()),
        },
        Expr::Binary(op, a, b, _) => {
            if matches!(op, BinOp::And) {
                let Val::Bool(la) = eval_expr(a, comp, env, old, depth + 1)? else {
                    return Err("`&&` requires bool".into());
                };
                if !la {
                    return Ok(Val::Bool(false));
                }
                return eval_expr(b, comp, env, old, depth + 1);
            }
            if matches!(op, BinOp::Or) {
                let Val::Bool(la) = eval_expr(a, comp, env, old, depth + 1)? else {
                    return Err("`||` requires bool".into());
                };
                if la {
                    return Ok(Val::Bool(true));
                }
                return eval_expr(b, comp, env, old, depth + 1);
            }
            let va = eval_expr(a, comp, env, old, depth + 1)?;
            let vb = eval_expr(b, comp, env, old, depth + 1)?;
            match (op, va, vb) {
                (BinOp::Add, Val::Num(x), Val::Num(y)) => Ok(Val::Num(x + y)),
                (BinOp::Add, Val::Str(x), Val::Str(y)) => Ok(Val::Str(x + &y)),
                (BinOp::Sub, Val::Num(x), Val::Num(y)) => Ok(Val::Num(x - y)),
                (BinOp::Mul, Val::Num(x), Val::Num(y)) => Ok(Val::Num(x * y)),
                (BinOp::Div, Val::Num(x), Val::Num(y)) => Ok(Val::Num(x / y)),
                (BinOp::Rem, Val::Num(x), Val::Num(y)) => Ok(Val::Num(x % y)),
                (BinOp::Lt, Val::Num(x), Val::Num(y)) => Ok(Val::Bool(x < y)),
                (BinOp::Le, Val::Num(x), Val::Num(y)) => Ok(Val::Bool(x <= y)),
                (BinOp::Gt, Val::Num(x), Val::Num(y)) => Ok(Val::Bool(x > y)),
                (BinOp::Ge, Val::Num(x), Val::Num(y)) => Ok(Val::Bool(x >= y)),
                (BinOp::Eq, x, y) => Ok(Val::Bool(x == y)),
                (BinOp::Ne, x, y) => Ok(Val::Bool(x != y)),
                _ => Err(format!("unsupported binary op `{op:?}`")),
            }
        }
        Expr::Ternary(cond, then, otherwise, _) => {
            match eval_expr(cond, comp, env, old, depth + 1)? {
                Val::Bool(true) => eval_expr(then, comp, env, old, depth + 1),
                Val::Bool(false) => eval_expr(otherwise, comp, env, old, depth + 1),
                _ => Err("ternary condition requires bool".into()),
            }
        }
        _ => Err("unsupported expression form in dynamic property evaluator".into()),
    }
}

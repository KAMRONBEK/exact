//! A root task's timer row: its schedule and, for a gated task, its gate
//! and key as plan code (LLP 1092 D9), compiled the way a slot's
//! initializer is and evaluated by the runner at each commit.

use crate::{err_one, LowerError, Lowerer};
use contract_syntax::{Expr, Sequence, Task, TaskKind};
use contract_types::Scope;
use exact_plan::{SequencesRow, Value};
use std::collections::{HashMap, HashSet};

/// Apply the same interval rule to literals and to delays resolved at build time.
pub fn timer_interval(t: &Task, ms: f64) -> Result<u32, Vec<LowerError>> {
    if ms.is_finite() && ms.fract() == 0.0 && ms >= 1.0 && ms <= u32::MAX as f64 {
        return Ok(ms as u32);
    }
    let word = if t.kind == TaskKind::Every {
        "every"
    } else {
        "after"
    };
    let hint = match t.kind {
        TaskKind::After if ms < 1.0 => ": write `after(1, …)`, the soonest, which runs a commit after the one that armed it, as the web's `setTimeout(f, 0)` runs after the current task",
        TaskKind::Every if ms < 1.0 => ": a tick each display frame is `every(frame, …)`",
        _ if ms > u32::MAX as f64 => ". Use at most 4,294,967,295 ms",
        _ => "",
    };
    Err(err_one(
        "lower-timer-interval",
        format!("`{word}` needs a whole number of milliseconds, at least 1; given {ms}{hint}"),
        t.timer.2,
    ))
}

/// The literal interval of a task, or the refusal of a schedule that no owner can change.
fn schedule(t: &Task) -> Result<Option<u32>, Vec<LowerError>> {
    match (t.kind, &t.timer.0) {
        (TaskKind::Change, _) if t.key.is_none() || !t.options.is_empty() => Err(err_one(
            "lower-change-task",
            "`change(action)` requires `task NAME [when COND] key=EXPR` and takes no scheduling options",
            t.span,
        )),
        (TaskKind::Every | TaskKind::After, Expr::Number(ms, _)) => {
            timer_interval(t, *ms).map(Some)
        }
        _ => Ok(None),
    }
}

/// Check every declaration, including components that never get a frame. A lifted
/// copy has a qualified name. Its interval may still need checking after substitution.
pub fn declared_schedules(file: &contract_syntax::File) -> Vec<LowerError> {
    file.stores()
        .iter()
        .chain(&file.components)
        .flat_map(|c| &c.tasks)
        .filter(|t| !t.name.contains('.'))
        .filter_map(|t| schedule(t).err())
        .flatten()
        .collect()
}

impl Lowerer<'_> {
    /// Root tasks in declaration order, followed by one row per child use.
    pub(crate) fn timers(&mut self, scope: &Scope) -> Result<(), Vec<LowerError>> {
        let shared = self.share_common_timer_gate_conjuncts(scope);
        let (scope, names) = match &shared {
            Some((scope, names)) => (scope, Some(names)),
            None => (scope, None),
        };
        for t in &self.root.tasks {
            self.task(t, scope, names)?;
        }
        Ok(())
    }

    /// Keep the screen's elements and slots in the visit arm. A private component
    /// frame gives the timers a mount address and inherits that arm's scope.
    pub(crate) fn visit_timers(
        &mut self,
        ex: &contract_syntax::Expanded,
    ) -> Result<(), Vec<LowerError>> {
        use exact_plan::{ComponentUsesRow, RegionKind};
        for (owner, instance, tasks) in &ex.visit_tasks {
            let contract_syntax::Owner::Arm { tag, arm } = *owner else {
                unreachable!()
            };
            let (visit, mut scope) = self.arm_scopes[&(tag, arm)].clone();
            scope.push_none();
            let call = &ex.instances[*instance as usize];
            let unit = self.b.constant(&Value::Unit);
            let body = self
                .b
                .region(RegionKind::When, None, None, 0, unit, unit, 2)
                .1[0];
            let def = self
                .b
                .component_def(&call.component, body, Default::default());
            // Action pruning shifts even an empty range past removed screen actions.
            let actions = exact_plan::ActionsRange {
                start: self.b.plan().actions.len() as u32,
                len: 0,
            };
            // Only a frame with local state survives rendering. Give the timer
            // a mount of its own without moving any authored state out of the visit.
            let ty = self.b.primitive(exact_plan::TypeKind::Unit);
            let mount = self.b.slot(exact_plan::Plan::VISIT_TIMER_SLOT, ty, unit);
            self.b.set_slot_owner(mount, body);
            self.b.component_def_frame(
                def,
                exact_plan::SlotsRange {
                    start: mount.0,
                    len: 1,
                },
                actions,
            );
            let site = self.b.component_use(
                ComponentUsesRow {
                    def,
                    parent: None,
                    arm: Some(visit),
                    order: 0,
                    args: Default::default(),
                },
                &[],
            );
            if let Some(sites) = &mut self.sites {
                sites.region(0, call.call, Some(*instance));
                if sites.capture_uses {
                    sites.component_uses.push((call.call, site));
                }
            }
            self.sharing.arm = Some(visit);
            self.sharing.instance = *instance;
            self.def_timers(def, &ex.framed_tasks[tasks.clone()], &scope)?;
            self.sharing.arm = None;
        }
        Ok(())
    }

    /// Count distinct gates because the plan already interns identical bodies.
    /// Keep candidates in source order so derive IDs are deterministic.
    fn share_common_timer_gate_conjuncts(
        &mut self,
        scope: &Scope,
    ) -> Option<(Scope, HashMap<String, String>)> {
        use contract_types::{Ref, Ty};
        use exact_plan::{asm::Asm, bytecode::instructions, Opcode, TypeKind};

        let gates = self
            .root
            .tasks
            .iter()
            .filter_map(|t| t.gate.as_ref())
            .filter(|e| matches!(e, Expr::Binary(contract_syntax::BinOp::And, ..)));
        gates.clone().nth(1)?;
        let mut seen = HashSet::new();
        let mut counts = HashMap::new();
        let mut candidates = Vec::new();
        for (index, gate) in gates.enumerate() {
            if !seen.insert(strip_spans_key(gate)) {
                continue;
            }
            let mut conjuncts = Vec::new();
            flatten_and_conjuncts(gate, &mut conjuncts);
            for expr in conjuncts {
                let key = strip_spans_key(expr);
                let (count, last_gate) = counts.entry(key.clone()).or_insert_with(|| {
                    candidates.push((key, expr));
                    (0usize, None)
                });
                if *last_gate != Some(index) {
                    *last_gate = Some(index);
                    *count += 1;
                }
            }
        }
        let mut shared = HashMap::new();
        let mut bindings = Vec::new();
        let mut bool_ty = None;
        for (key, expr) in candidates {
            let (count, _) = counts[&key];
            if count < 2 {
                continue;
            }
            let mut asm = Asm::new();
            // A rejected candidate stays in its gates, which intern the same strings and formats.
            if crate::expr::compile(self, &mut asm, expr, scope, &mut 0).is_err() {
                continue;
            }
            let Some(code) = self.b.code_if(asm, |bytes, plan| {
                // Each copy loses its Return and becomes a five-byte LoadDerive.
                // Reserve 48 bytes for the derive row and its indexed name.
                let len = bytes.len();
                len >= 48
                    && count * (len - 6) > len + 48
                    && instructions(bytes).all(|ins| {
                        ins.is_ok_and(|i| match i.op {
                            Opcode::LoadParam
                            | Opcode::LoadItem
                            | Opcode::LoadIndex
                            | Opcode::LoadBound
                            | Opcode::NativeProps => false,
                            Opcode::LoadSlot => plan
                                .slots
                                .get(i.args[0] as usize)
                                .is_some_and(|s| s.owner.is_none() && !s.late),
                            Opcode::LoadDerive => plan
                                .derives
                                .get(i.args[0] as usize)
                                .is_some_and(|d| !d.unsettled),
                            _ => true,
                        })
                    })
            }) else {
                continue;
            };
            let name = format!("@gate:{}", shared.len());
            let bool_ty = *bool_ty.get_or_insert_with(|| self.b.primitive(TypeKind::Bool));
            let row = self.b.derive(&name, bool_ty, code);
            // A preceding guard can protect a trapping read even at boot.
            self.b.set_derive_unsettled(row, None);
            let idx = self.derives.len() as u32;
            self.derives.push(row);
            self.derive_site(name.clone(), expr.span(), 0);
            bindings.push((name.clone(), Ref::Derive(idx), Ty::Bool));
            shared.insert(key, name);
        }
        if bindings.is_empty() {
            return None;
        }
        let mut gate_scope = scope.clone();
        gate_scope.push(bindings);
        Some((gate_scope, shared))
    }

    /// A framed def's own tasks, under its name tables: one row each, run once per
    /// mounted instance in its frame (`component_def_timers`).
    pub(crate) fn def_timers(
        &mut self,
        def: exact_plan::ComponentDefsId,
        tasks: &[Task],
        scope: &Scope,
    ) -> Result<(), Vec<LowerError>> {
        let start = self.b.plan().timers.len() as u32;
        for t in tasks {
            self.task(t, scope, None)?;
        }
        let len = self.b.plan().timers.len() as u32 - start;
        self.b
            .component_def_timers(def, exact_plan::TimersRange { start, len });
        Ok(())
    }

    /// One task's timer row, its action named in the current name tables.
    fn task(
        &mut self,
        t: &Task,
        scope: &Scope,
        shared_gates: Option<&HashMap<String, String>>,
    ) -> Result<(), Vec<LowerError>> {
        {
            let action = self.actions[self.action_names[t.timer.1.as_str()]];
            let mut computed = false;
            let literal = schedule(t)?;
            let id = if t.kind == TaskKind::Change {
                self.b.change_task(action)
            } else if t.kind == TaskKind::Frame {
                self.b.frame_timer(action)
            } else if let Some(ms) = literal {
                self.b.timer(ms, action, t.kind == TaskKind::After)
            } else {
                let delay = self.expr_code(&t.timer.0, scope, 0).map_err(|e| vec![e])?;
                self.cx.delays.push(t.clone());
                computed = true;
                self.b
                    .computed_timer(delay, action, t.kind == TaskKind::After)
            };
            let mut wait = 0;
            let mut maximum = 0;
            let mut tolerance = 0;
            let mut seen = std::collections::HashSet::new();
            for (name, value, span) in &t.options {
                let invalid = || {
                    err_one("lower-timer-wait", "Use one `wait=frame|update|scrollend|idle` with optional `max=1..4294967295` for scrollend or idle, or `tolerance=0..4294967295`. Values must be literal whole milliseconds; specify each option once", *span)
                };
                if !seen.insert(name) {
                    return Err(invalid());
                }
                match (name.as_str(), value) {
                    ("wait", Expr::Ident(word, _)) => {
                        wait = match word.as_str() {
                            "frame" => 1,
                            "update" => 2,
                            "scrollend" => 3,
                            "idle" => 4,
                            _ => return Err(invalid()),
                        };
                    }
                    ("max", Expr::Number(ms, _))
                        if ms.is_finite()
                            && ms.fract() == 0.0
                            && *ms >= 1.0
                            && *ms <= u32::MAX as f64 =>
                    {
                        maximum = *ms as u32
                    }
                    ("tolerance", Expr::Number(ms, _))
                        if ms.is_finite()
                            && ms.fract() == 0.0
                            && *ms >= 0.0
                            && *ms <= u32::MAX as f64 =>
                    {
                        tolerance = *ms as u32
                    }
                    _ => return Err(invalid()),
                }
            }
            if (tolerance != 0 && (wait != 0 || t.kind == TaskKind::Frame))
                || (wait != 0 && t.kind == TaskKind::Frame)
                || (maximum != 0 && wait < 3)
            {
                return Err(err_one(
                    "lower-timer-wait",
                    "Use `wait=` on a millisecond timer and `max=` only with scrollend or idle. Positive `tolerance=` is an alternative to `wait=`, and cannot be used on a frame task",
                    t.timer.2,
                ));
            }
            self.b.set_timer_wait(id, wait, maximum);
            self.b.set_timer_tolerance(id, tolerance);
            self.b.set_timer_name(id, &t.name);
            let code = |l: &mut Self, e: &Option<Expr>| {
                e.as_ref()
                    .map(|e| l.expr_code(e, scope, 0))
                    .transpose()
                    .map_err(|e| vec![e])
            };
            let gate = match (&t.gate, shared_gates) {
                (Some(e @ Expr::Binary(contract_syntax::BinOp::And, ..)), Some(names)) => {
                    code(self, &Some(rewrite_gate_and_expr(e, names)))?
                }
                _ => code(self, &t.gate)?,
            };
            // `key=` alone is `when true key=…` (D7). A mount task whose delay is computed is
            // `when true`, which arms once, so every computed delay is read at one place.
            let gate = gate.or_else(|| {
                (t.key.is_some() || computed)
                    .then(|| self.b.constant(&exact_plan::Value::Bool(true)))
            });
            let key = code(self, &t.key)?;
            self.b.set_timer_gate(id, gate, key);
        }
        Ok(())
    }

    /// Every sequence of the root (LLP 1125 D2), in declaration order: its
    /// gate and key as a task's, and each `play` argument as plan code, an
    /// omitted one a constant: `bpm=` 120, the prior that clock in (`clock=`,
    /// D9) plays at until it has heard enough ticks.
    pub(crate) fn sequences(
        &mut self,
        sequences: &[Sequence],
        scope: &Scope,
    ) -> Result<(), Vec<LowerError>> {
        for q in sequences {
            let code = |l: &mut Self, e: Option<&Expr>, default: Value| match e {
                Some(e) => l.expr_code(e, scope, 0).map_err(|e| vec![e]),
                None => Ok(l.b.constant(&default)),
            };
            let always = Value::Bool(true);
            let gated = q.gate.is_some() || q.key.is_some();
            let gate = code(self, q.gate.as_ref(), always.clone())?;
            let key = code(self, q.key.as_ref(), always)?;
            let tracks = code(self, Some(&q.tracks), Value::Number(0.0))?;
            let bpm = code(self, q.option("bpm"), Value::Number(120.0))?;
            let from = code(self, q.option("from"), Value::Number(0.0))?;
            let count_in = code(self, q.option("countIn"), Value::list(Vec::new()))?;
            let clock = code(self, q.option("clock"), Value::str(""))?;
            let clock_out = code(self, q.option("clockOut"), Value::str(""))?;
            let ended = q.ended.as_ref().map(|(name, _)| {
                self.actions[self
                    .root
                    .actions
                    .iter()
                    .position(|a| &a.name == name)
                    .unwrap()]
            });
            let name = self.b.str(&q.name);
            self.b.sequence(SequencesRow {
                name,
                gated,
                gate,
                keyed: q.key.is_some(),
                key,
                tracks,
                bpm,
                from,
                count_in,
                clock,
                clock_out,
                ended,
            });
        }
        Ok(())
    }
}

fn flatten_and_conjuncts<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    if let Expr::Binary(contract_syntax::BinOp::And, lhs, rhs, _) = expr {
        flatten_and_conjuncts(lhs, out);
        flatten_and_conjuncts(rhs, out);
    } else {
        out.push(expr);
    }
}

fn rewrite_gate_and_expr(e: &Expr, shared: &HashMap<String, String>) -> Expr {
    if let Expr::Binary(contract_syntax::BinOp::And, lhs, rhs, span) = e {
        return Expr::Binary(
            contract_syntax::BinOp::And,
            Box::new(rewrite_gate_and_expr(lhs, shared)),
            Box::new(rewrite_gate_and_expr(rhs, shared)),
            *span,
        );
    }
    let key = strip_spans_key(e);
    if let Some(name) = shared.get(&key) {
        return Expr::Ident(name.clone(), e.span());
    }
    e.clone()
}

/// Deterministic span-erased structural key for grouping identical AST conjuncts without
/// lowering them first.
fn strip_spans_key(expr: &Expr) -> String {
    use contract_syntax::VisitSpans;
    let mut cloned = expr.clone();
    cloned.visit_spans(&mut |span| *span = Default::default());
    format!("{cloned:?}")
}

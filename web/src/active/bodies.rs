//! Decoded instructions belong to the analysis. Each projection keeps its own walk marks.
use super::{resource_inputs, uses_resource};
use crate::plan::Plan;
use exact_plan::{bytecode::Instruction, Code, Opcode};
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) fn walk(plan: &Plan, pending: Vec<Code>) -> Vec<Instruction> {
    let mut result = vec![];
    visit(plan, pending, |ops, _| result.extend_from_slice(ops));
    result
}

#[derive(Default)]
pub(crate) struct Bodies {
    pub(super) walk: u64,
    pub(super) decoded: std::collections::HashMap<Code, (u64, Arc<Body>)>,
}

pub(super) struct Body {
    ops: Box<[Instruction]>,
    inputs: Box<[Code]>,
}

type DecodedBodies = std::collections::HashMap<Code, Arc<Body>>;

#[derive(Default)]
pub(crate) struct Decoded {
    shared: OnceLock<DecodedBodies>,
    later: Mutex<DecodedBodies>,
}

impl Decoded {
    /// Workers read bodies that earlier projections already decoded without taking a lock.
    /// Leave code first reached by another page lazy.
    pub(crate) fn share(&self) {
        if self.shared.get().is_none() {
            let mut bodies = self.later.lock().unwrap();
            if !bodies.is_empty() {
                self.shared.get_or_init(|| std::mem::take(&mut *bodies));
            }
        }
    }

    fn body(&self, plan: &Plan, code: Code) -> Arc<Body> {
        self.body_with_snapshot(plan, code, self.shared.get())
    }

    fn body_with_snapshot(
        &self,
        plan: &Plan,
        code: Code,
        shared: Option<&DecodedBodies>,
    ) -> Arc<Body> {
        if let Some(body) = shared.and_then(|bodies| bodies.get(&code)) {
            return body.clone();
        }
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.decoded_locks);
        let mut later = self.later.lock().unwrap();
        // Another worker may have moved the table while this one waited for the lock.
        if shared.is_none() {
            if let Some(body) = self.shared.get().and_then(|bodies| bodies.get(&code)) {
                return body.clone();
            }
        }
        let body = later.entry(code).or_insert_with(|| {
            let ops: Box<[_]> = exact_plan::bytecode::instructions(plan.code(code))
                .map(Result::unwrap)
                .collect();
            let mut inputs = vec![];
            for i in &ops {
                if i.op == Opcode::LoadDerive {
                    inputs.push(plan.derives[i.args[0] as usize].body);
                }
                inputs.extend(plan.direct_call(i).map(|id| plan.action(id).body));
                if uses_resource(i.op) {
                    inputs.extend(resource_inputs(plan, &plan.resources[i.args[0] as usize]));
                }
            }
            crate::route_results::codes(plan, code, &mut inputs);
            Arc::new(Body {
                ops,
                inputs: inputs.into_boxed_slice(),
            })
        });
        body.clone()
    }
}

pub(crate) fn visit(
    plan: &Plan,
    pending: Vec<Code>,
    mut emit: impl FnMut(&[Instruction], &mut Vec<Code>),
) {
    visit_bodies(plan, pending, |_, ops, inputs, pending| {
        pending.extend_from_slice(inputs);
        emit(ops, pending);
    })
}

// Each projection looks up a body once. Nested walks take their own marks.
pub(crate) fn visit_bodies(
    plan: &Plan,
    mut pending: Vec<Code>,
    mut emit: impl FnMut(Code, &[Instruction], &[Code], &mut Vec<Code>),
) {
    let mut bodies = plan.facts.bodies.take();
    bodies.walk += 1;
    while let Some(code) = pending.pop() {
        let (seen, body) = bodies
            .decoded
            .entry(code)
            .or_insert_with(|| (0, plan.facts.view.analysis.decoded.body(plan, code)));
        if *seen == bodies.walk {
            continue;
        }
        *seen = bodies.walk;
        emit(code, &body.ops, &body.inputs, &mut pending);
    }
    plan.facts.bodies.set(bodies);
}

/// Whether the evaluation of `root` can run `code`.
pub(crate) fn walks_through(plan: &Plan, root: Code, code: Code) -> bool {
    let mut found = false;
    visit_bodies(plan, vec![root], |_, _, inputs, pending| {
        found |= inputs.contains(&code);
        pending.extend_from_slice(inputs);
    });
    found
}

#[test]
fn lookup_rechecks_a_handoff_after_reading_the_snapshot() {
    let raw = contract::compile(
        r#"component App:
  state n = 1
  derive width = n * 2
  view:
    text "Size" width=width
"#,
    )
    .unwrap();
    let page = Plan::new(&raw);
    let decoded = &page.facts.view.analysis.decoded;
    let code = page.derives[0].body;
    let original = decoded.body(&page, code);
    let snapshot = decoded.shared.get();
    assert!(snapshot.is_none());
    decoded.share();
    let resumed = decoded.body_with_snapshot(&page, code, snapshot);
    assert!(Arc::ptr_eq(&original, &resumed));
    assert!(decoded.later.lock().unwrap().is_empty());
}

//! Committed kept sends, machine projections, and ordinary mutation reply turns.
use super::*;

pub enum Intent {
    Send {
        index: usize,
        source: StrId,
        args: Vec<Value>,
    },
    Forget(usize),
}
#[derive(Default)]
pub(super) struct Local {
    pub intents: Vec<(Intent, String)>,
    /// Writes from the records skip mutation assignment, which would clear the last failure.
    pub projected: Option<Vec<(SlotsId, Value)>>,
}

pub(super) fn collect(
    plan: &Plan,
    sends: Vec<exact_core_data::Send>,
    writes: &[(SlotsId, Value)],
    collecting: bool,
    mut ordered: Vec<Intent>,
    owners: &BTreeMap<usize, String>,
    out: &mut Vec<(Intent, String)>,
) -> Vec<exact_core_data::Send> {
    if plan.kept_mutations.is_empty() {
        return sends;
    }
    let traced = !ordered.is_empty();
    let mut ordinary = Vec::new();
    for send in sends {
        if plan
            .kept_mutations
            .iter()
            .any(|r| r.mutation.0 as usize == send.index)
            && !send.kept_reply
        {
            if !traced {
                ordered.push(Intent::Send {
                    index: send.index,
                    source: send.source,
                    args: send.args,
                });
            }
        } else {
            ordinary.push(send);
        }
    }
    if !traced && collecting {
        for row in &plan.kept_mutations {
            let index = row.mutation.0 as usize;
            if writes
                .iter()
                .any(|(id, v)| *id == plan.mutations[index].slot && *v == Value::NONE)
            {
                ordered.push(Intent::Forget(index));
            }
        }
    }
    for intent in ordered {
        let index = match &intent {
            Intent::Send { index, .. } => *index,
            Intent::Forget(index) => *index,
        };
        out.push((intent, owners.get(&index).cloned().unwrap_or_default()));
    }
    ordinary
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub fn take_kept_intents(&mut self) -> Vec<Intent> {
        self.take_owned_kept_intents()
            .into_iter()
            .map(|(intent, _)| intent)
            .collect()
    }
    pub fn take_owned_kept_intents(&mut self) -> Vec<(Intent, String)> {
        core::mem::take(&mut self.kept_mutations.intents)
    }
    pub fn kept_accounts_ready(&self) -> Option<bool> {
        let state = self.state.as_ref()?;
        let data = state.data.as_ref()?;
        let mut ready = None;
        for (index, row) in self.plan.resources.iter().enumerate() {
            if self.plan.str(row.source) == "exactAccount" {
                let cell = data.cell(index, exact_core_eval::ResourcePart::Pending);
                let pending = state.graph.slots[cell].value == Value::Bool(true);
                ready = Some(ready.unwrap_or(true) && !pending);
            }
        }
        ready
    }
    pub fn kept_owner(&self, code: exact_plan::Code) -> String {
        let Some(state) = self.state.as_ref() else {
            return String::new();
        };
        let Some(run) = state.run else {
            return String::new();
        };
        let changes = BTreeMap::new();
        let mut image = Image::<DATA, SELECT>::new(state, &changes);
        let value = exact_core_eval::lower(&self.plan.code_at(code))
            .ok()
            .and_then(|steps| run(&steps, &self.plan, &mut image).ok());
        value
            .and_then(|v| match v {
                Value::Option(Some(inner)) => inner.as_str().map(str::to_owned),
                value => value.as_str().map(str::to_owned),
            })
            .unwrap_or_default()
    }
    pub fn project_kept(
        &mut self,
        writes: Vec<(SlotsId, Value)>,
        flags: Vec<(usize, bool)>,
        resets: Vec<(SlotsId, Value)>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.kept_mutations.projected = Some(writes);
        let result = self.settle_intents(ActionIntents {
            writes: resets,
            kept_flags: flags,
            ..Default::default()
        });
        self.kept_mutations.projected = None;
        result
    }
    pub fn kept_transport(
        &mut self,
        target: Option<crate::WorkTarget>,
        old: Option<crate::WorkCapability>,
    ) -> Result<Option<crate::WorkCapability>, exact_core::CoreVerdict> {
        let data = self
            .state
            .as_mut()
            .and_then(|s| s.data.as_mut())
            .ok_or(exact_core::CoreVerdict::ResourceExhausted)?;
        let core = &mut self.core;
        data.kept_transport(target, old, &mut |old, issue| {
            core.turn(|turn| {
                if let Some(cap) = old {
                    turn.cancel_work(cap)?;
                }
                if issue {
                    turn.issue_work().map(Some)
                } else {
                    Ok(None)
                }
            })
        })
    }
    /// Only `Tell` enters here. Its synthetic call has no transport.
    pub fn tell_kept(
        &mut self,
        index: usize,
        answer: exact_core_data::Answer,
    ) -> Result<data::Delivered, ActionError> {
        let cap = self.prepare_kept_reply(index)?;
        self.deliver_answer_at(cap, answer, None)
    }
    /// Reserve the reply's work before running its turn.
    pub fn prepare_kept_reply(
        &mut self,
        index: usize,
    ) -> Result<crate::WorkCapability, ActionError> {
        let source = self.plan.mutations[index].name;
        self.settle_intents(ActionIntents {
            sends: vec![exact_core_data::Send {
                pc: 0,
                index,
                source,
                args: Vec::new(),
                kept_reply: true,
                #[cfg(exact_send_keys)]
                key: None,
            }],
            ..Default::default()
        })?;
        let target = self.plan.str(source).to_owned();
        let issued = self
            .take_calls_to(&target)
            .pop()
            .ok_or(ActionError::MissingRouter)?;
        Ok(issued.capability)
    }
}

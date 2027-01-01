//! Development observations of app intents and mutation handlers.
use super::*;

#[derive(Clone, Debug)]
pub enum KeptEvent {
    Outcome(Record),
    Send {
        id: String,
        mutation: String,
        owner: String,
        cleared: Vec<String>,
    },
    Clear {
        ids: Vec<String>,
    },
    Handler {
        id: String,
        mutation: String,
        owner: String,
        failure: Option<String>,
        turn: u64,
        record: Option<Record>,
    },
}

#[derive(Default)]
pub(super) struct Verification {
    pub(super) events: Vec<KeptEvent>,
    pub(super) enabled: bool,
    owners: BTreeMap<(u32, u32), String>,
}
impl Runtime {
    pub(super) fn observe_send(&mut self, id: &str, mutation: &str, owner: &str) {
        if !self.verification.enabled {
            return;
        }
        let cleared = self
            .operations()
            .filter(|(r, _)| r.mutation == mutation && r.owner == owner)
            .map(|(r, _)| r.id.clone())
            .collect();
        self.verification.events.push(KeptEvent::Send {
            id: id.into(),
            mutation: mutation.into(),
            owner: owner.into(),
            cleared,
        });
    }
    pub(super) fn observe_clear(&mut self, (mutation, owner): &(String, String)) {
        if !self.verification.enabled {
            return;
        }
        let ids = self
            .operations()
            .filter(|(r, _)| r.mutation == *mutation && r.owner == *owner)
            .map(|(r, _)| r.id.clone())
            .collect();
        self.verification.events.push(KeptEvent::Clear { ids });
    }
    pub(super) fn verification_owner(&self, code: exact_plan::Code, fallback: String) -> String {
        self.verification
            .owners
            .get(&(code.offset, code.len))
            .cloned()
            .unwrap_or(fallback)
    }
}
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub fn kept_verification_release(&mut self, observe: Box<dyn Fn(&Work<Capability>)>) {
        self.kept_mutations.release_observer = Some(observe);
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                runtime.verification.enabled = true;
            }
        }
    }
    pub fn kept_verification_events(&self) -> Vec<KeptEvent> {
        self.kept_app()
            .and_then(|app| {
                app.kept_mutations
                    .0
                    .lock()
                    .unwrap()
                    .as_mut()
                    .map(|r| std::mem::take(&mut r.verification.events))
            })
            .unwrap_or_default()
    }
    /// Replace the value of a kept mutation's owner expression in every window.
    pub fn kept_verification_owner(&mut self, index: usize, owner: Option<String>) {
        let code = self.plan.kept_mutations[index].owner;
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                let key = (code.offset, code.len);
                if let Some(owner) = owner {
                    runtime.verification.owners.insert(key, owner);
                } else {
                    runtime.verification.owners.remove(&key);
                }
            }
        }
    }
    pub(super) fn verified_owner(
        &self,
        intent: &exact_core_plan::kept_mutations::Intent,
        owner: String,
    ) -> String {
        use exact_core_plan::kept_mutations::Intent;
        let (Intent::Send { index, .. } | Intent::Forget(index)) = intent;
        let mut rows = self.plan.kept_mutations.iter();
        let row = rows.find(|r| r.mutation.0 as usize == *index).unwrap();
        self.kept_app()
            .and_then(|app| {
                let runtime = app.kept_mutations.0.lock().unwrap();
                Some(
                    runtime
                        .as_ref()?
                        .verification_owner(row.owner, owner.clone()),
                )
            })
            .unwrap_or(owner)
    }
    pub(super) fn observe_kept_outcome(&self, id: &str) {
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                if !runtime.verification.enabled {
                    return;
                }
                let record = runtime
                    .operations()
                    .find(|(r, _)| r.id == id)
                    .map(|(r, _)| r.clone());
                if let Some(record) = record {
                    runtime.verification.events.push(KeptEvent::Outcome(record));
                }
            }
        }
    }
    pub(super) fn observe_kept_handler(
        &self,
        id: &str,
        index: usize,
        owner: &str,
        failure: Option<String>,
    ) {
        if (failure.is_none() && self.plan.mutations[index].then.is_none())
            || (failure.is_some() && self.plan.failure_action(index).is_none())
        {
            return;
        }
        if let Some(app) = self.kept_app() {
            if let Some(runtime) = app.kept_mutations.0.lock().unwrap().as_mut() {
                if !runtime.verification.enabled {
                    return;
                }
                let record = runtime
                    .operations()
                    .find(|(r, _)| r.id == id)
                    .map(|(r, _)| r.clone());
                runtime.verification.events.push(KeptEvent::Handler {
                    id: id.into(),
                    mutation: self.plan.str(self.plan.mutations[index].name).into(),
                    owner: owner.into(),
                    failure,
                    turn: self.turns(0).last().map_or(0, |t| t.index),
                    record,
                });
            }
        }
    }
}

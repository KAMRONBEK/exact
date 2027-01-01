//! The sends that wait until the app has read its records.
use super::{CoreEngine, Effect, Intent, Key, Outcome, Queued, Runtime, WorkFailure};

impl Queued {
    pub(super) fn sends(&self, mutation: usize, owner: &str) -> bool {
        matches!(self.intent, Intent::Send { index, .. } if index == mutation)
            && self.owner == owner
    }
}
impl Runtime {
    pub(super) fn reject(&mut self, window: u64, id: String, key: Key, cause: WorkFailure) {
        #[cfg(exact_engine_development)]
        self.observe_send(&id, &key.0, &key.1);
        self.rejected.insert(id.clone(), key.0.clone());
        self.tells.insert(id.clone(), key);
        self.events.entry(window).or_default().push(Effect::Tell {
            id,
            outcome: Outcome::Failed(exact_kept::Failure {
                code: cause.code().unwrap_or("error").into(),
                message: cause.message().unwrap_or_default().into(),
                reason: String::new(),
            }),
        });
        self.revision += 1;
    }

    /// An app without a store has no read to wait for, so each send is refused at once.
    pub(super) fn without_store(app: &crate::app::ExactApp) -> Self {
        let mut runtime = Self::new(|| Ok(Box::new(exact_kept_store::Unavailable)), app);
        runtime.load_failed = true;
        runtime
    }
}
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// A send waits, and `none` takes back those before it: nothing of them is saved or sent.
    pub(super) fn hold_kept_intents(&mut self, queued: Vec<Queued>) {
        let held = &mut self.kept_mutations.intents;
        for next in queued {
            match next.intent {
                Intent::Forget(index) => held.retain(|q| !q.sends(index, &next.owner)),
                Intent::Send { .. } => held.push(next),
            }
        }
    }
}

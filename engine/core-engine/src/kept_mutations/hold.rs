//! Sends waiting for the store and failures waiting for earlier sends.
use super::{CoreEngine, Effect, Intent, Key, Outcome, Queued, Runtime, WorkFailure};

impl Queued {
    pub(super) fn sends(&self, mutation: usize, owner: &str) -> bool {
        matches!(self.intent, Intent::Send { index, .. } if index == mutation)
            && self.owner == owner
    }
}
impl Runtime {
    pub(super) fn reject(
        &mut self,
        window: u64,
        id: String,
        key: Key,
        cause: WorkFailure,
        queue: bool,
    ) {
        #[cfg(exact_engine_development)]
        self.observe_send(&id, &key.0, &key.1);
        let effect = Effect::Tell {
            id: id.clone(),
            outcome: Outcome::Failed(exact_kept::Failure {
                code: cause.code().unwrap_or("error").into(),
                message: cause.message().unwrap_or_default().into(),
                reason: String::new(),
            }),
        };
        self.revision += 1;
        if queue {
            #[cfg(exact_servers)]
            if let Some(place) = self.machines.get(&key).and_then(|machine| {
                machine
                    .operations()
                    .filter(|(r, _)| !r.seen)
                    .map(|(r, _)| r.place)
                    .last()
            }) {
                self.rejections.push((key, place, effect));
                return;
            }
        }
        self.tells.insert(id, key);
        self.events.entry(window).or_default().push(effect);
    }

    /// Only take a failure when its window is about to deliver it. The reply
    /// ahead of it can change owners, and no stored record can repeat it.
    #[cfg(exact_servers)]
    pub(super) fn ready_rejection(&self, window: u64) -> Option<usize> {
        let owners = self.window_owners.get(&window)?;
        self.rejections.iter().position(|(key, after, _)| {
            owners.get(&key.0) == Some(&key.1)
                && !self.machines[key]
                    .operations()
                    .any(|(r, _)| !r.seen && r.place <= *after)
        })
    }

    #[cfg(exact_servers)]
    pub(super) fn release_rejection(&mut self, window: u64) {
        if let Some(index) = self.ready_rejection(window) {
            let (key, _, effect) = self.rejections.remove(index);
            let Effect::Tell { id, .. } = &effect else {
                unreachable!()
            };
            self.tells.insert(id.clone(), key);
            self.events.entry(window).or_default().insert(0, effect);
            self.revision += 1;
        }
    }

    /// Whether the app has yet to hear of a send refused for `key`. Such a send has no entry in `ids`.
    #[cfg(exact_servers)]
    pub(super) fn refused(&self, key: &Key) -> bool {
        self.rejections.iter().any(|(owner, ..)| owner == key)
            || self.events.values().flatten().any(|effect| {
                matches!(effect, Effect::Tell { id, .. }
                    if !self.ids.contains_key(id) && self.tells.get(id) == Some(key))
            })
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

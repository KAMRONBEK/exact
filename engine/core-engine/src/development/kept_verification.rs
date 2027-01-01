//! Read-only boundaries for the interruption grid (LLP 1283.000 D5).
use super::*;

impl CoreEngine {
    /// Whether the request of `ticket` belongs to a kept mutation.
    pub fn is_kept_request(&self, ticket: u64) -> bool {
        self.kept_limit(ticket).is_some()
    }

    pub fn kept_verification_sources(&self) -> Vec<String> {
        self.source_map()
            .map(|m| {
                m.compiled_sources()
                    .map(|(_, text)| text.to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn kept_verification_deadline(&self) -> Option<Deadline> {
        self.kept_deadline()
    }

    pub fn kept_verification_plan(&self, plan: Plan) -> Result<Compiled, String> {
        let map = self
            .source_map()
            .ok_or("the engine has no source map for replay")?;
        Compiled::mapped(plan, map, map.compiled_app_root())
    }

    /// The owner, answer, failure and operation that the current app can read.
    pub fn kept_verification_read(&self, index: usize) -> Option<(String, Value, Value, Value)> {
        let session = self.session.as_ref()?;
        let row = self.plan.kept_mutations.get(index)?;
        let mutation = &self.plan.mutations[row.mutation.0 as usize];
        let (_, failure) = session.mutation_snapshot(self.plan.str(mutation.name))?;
        Some((
            self.kept_owner(row.owner),
            session.slot(mutation.slot)?.clone(),
            failure,
            session.slot(row.operation)?.clone(),
        ))
    }
}

//! Settings belong to the standalone app's private preferences domain.
use exact_core_plan::RootSettings;
use exact_plan::{Plan, SlotsId, Value};
use exact_plan_observe::{restore, save};

pub(crate) struct Preferences<F>(pub(crate) F);

impl<F: Fn(&str, Option<&str>) -> Option<String> + Send + Sync> RootSettings for Preferences<F> {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value> {
        let slot = plan.slot(id);
        let text = (self.0)(plan.str(slot.name), None)?;
        restore(plan, slot.ty, text.as_bytes())
    }

    fn save(&self, plan: &Plan, id: SlotsId, value: &Value) {
        let slot = plan.slot(id);
        if let Some(text) = save(plan, slot.ty, value) {
            (self.0)(plan.str(slot.name), Some(&text));
        }
    }
}

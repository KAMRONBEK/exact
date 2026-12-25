//! Which navigation entries have a Back action that the app handles itself.
use super::*;

fn entry_back_guarded(
    reader: &exact_core::scene_delta::ReaderProjection,
    slot_of: &impl Fn(u32) -> Option<SlotId>,
    entry: &Entry,
    guards: impl Fn(SlotId, bool) -> Option<()>,
    shared: &mut BTreeMap<SlotId, bool>,
) -> bool {
    if entry.node == 0 || entry.outlet == 0 {
        return false;
    }
    let (Some(node), Some(outlet)) = (slot_of(entry.node), slot_of(entry.outlet)) else {
        return false;
    };
    let Some(name) = reader
        .get(outlet)
        .and_then(|row| row.properties.string(StringProperty::NavigationBack))
    else {
        return false;
    };
    if name == "" {
        return false;
    }
    let guarded = |root| crate::state::back_control(reader, root, &name, &guards).is_some();
    // Swiping a sheet can bypass Back entirely. Check the shared controls once
    // per outlet, after checking the visit's own controls.
    guarded(node)
        || (entry.modal_group != 0
            && node != outlet
            && *shared.entry(outlet).or_insert_with(|| {
                let inert = reader.ancestor(outlet, |id| {
                    reader
                        .get(id)
                        .and_then(|row| row.properties.flag(PropId::Inert as u16))
                        == Some(true)
                });
                inert.is_none() && guarded(outlet)
            }))
}

impl<const SELECT: u32> Sites<SELECT> {
    pub(crate) fn apply_back_guards(
        &self,
        core: &exact_core::CoreSession,
        slot_of: impl Fn(u32) -> Option<SlotId>,
        #[cfg(exact_native)] _invocations: &Rows<exact_scene::Invocation>,
        entries: &mut Rows<Entry>,
    ) {
        if !self.back_guards || entries.is_empty() {
            return;
        }
        let reader = core.reader();
        let intercepts = |slot, allow_pop: bool| {
            if let Some((_, site)) = self.site(core, slot).filter(|(_, s)| s.press) {
                return !self.uikit || !allow_pop || !site.plain_back(&self.plan);
            }
            #[cfg(all(exact_native, exact_invokers))]
            if self.modal_back {
                return reader
                    .number(slot)
                    .and_then(|n| crate::native::modal_target(_invocations, n))
                    .is_some();
            }
            false
        };
        let mut shared = BTreeMap::new();
        for (&visit, (entry, _)) in entries.iter_mut() {
            if visit & exact_route::PLACEHOLDER_VISIT_BIT != 0 {
                continue;
            }
            // Only a push has a predecessor for the gesture. Sheet and inspector
            // dismissal can remove several visits in one turn.
            let single = entry.stack_order() > 0 && entry.modal_group == 0 && entry.column != 3;
            let guards = |slot, disabled: bool| intercepts(slot, single && !disabled).then_some(());
            let guarded = entry_back_guarded(&reader, &slot_of, entry, guards, &mut shared);
            *entry = entry.with_back_guarded(guarded);
        }
    }
}

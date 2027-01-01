//! The engine of one window, as the start of a collection drives it (LLP 1172.009.001 §2.8).
use super::*;

/// Its tally is present when the store is on another thread.
pub(super) struct Local(
    pub Collecting,
    #[cfg(feature = "collection-windows")]
    pub  Option<exact_origin_home::threads::Tally<CollectionCapability>>,
);
impl Collection for Local {
    type Capability = CollectionCapability;
    fn opening(&mut self) -> Option<CollectionWork<CollectionCapability>> {
        self.0.opening()
    }
    fn take_collection_work(&mut self) -> Vec<CollectionWork<CollectionCapability>> {
        #[cfg(feature = "collection-windows")]
        if let Some(tally) = &mut self.1 {
            if tally.reads_again() {
                self.0.read_again();
            }
            tally.count(self.0.unsaved());
        }
        self.0.take_collection_work()
    }
    fn deliver_collection(
        &mut self,
        capability: &CollectionCapability,
        reply: CollectionReply,
    ) -> Verdict {
        #[cfg(feature = "collection-windows")]
        if let Some(tally) = &mut self.1 {
            tally.settle(&reply);
        }
        self.0.deliver_collection(capability, reply)
    }
    fn close_served(&mut self) {
        self.0.close_served()
    }
    fn unsaved(&self) -> usize {
        self.0.unsaved()
    }
    fn unconfirmed(&self) -> usize {
        self.0.unconfirmed()
    }
    fn rollbacks_owed(&self) -> usize {
        self.0.rollbacks_owed()
    }
    fn unstored_replies(&self) -> usize {
        self.0.unstored_replies()
    }
    fn unshown_refusals(&self) -> usize {
        self.0.unshown_refusals()
    }
}

pub(in crate::desktop) fn open_collecting(
    selection: exact_engine_origin::SelectedCollection,
    id: u64,
    font: &text::Font,
    size: (u32, u32),
    links: exact_core_plan::Links,
    launch: exact_origin_start::Launched,
    #[cfg(test)] inspect: impl FnOnce(&text::Measurer),
) -> Result<Collecting, String> {
    let measure = font.for_plan(selection.plan().plan());
    #[cfg(test)]
    inspect(&measure);
    let mut engine = Collecting::from_styled_selection(
        selection,
        id,
        Box::new(measure),
        viewport(size),
        links,
        Origin {
            app_id: launch.app_id,
            epoch: launch.epoch,
            draws: Draws::Live(Box::new(draw)),
        },
    )?;
    engine.engine_mut().deliver_list_seeks();
    engine.engine_mut().set_native_button_sizing(true);
    #[cfg(feature = "uniform")]
    uniform::measure(engine.engine_mut());
    Ok(engine)
}

//! Whether a header reaches its route's bar, and the site that keeps it out.
use super::{CoreEngine, DataPath, SlotId, StringProperty};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    pub(super) fn inspect_header(&self, id: SlotId) -> Option<Result<(), (u32, String)>> {
        use exact_core::scene_delta::ReaderProjection;
        use exact_schema::bars::{self, Tree};

        struct Live<'a> {
            reader: &'a ReaderProjection,
            facts: &'a dyn Fn(SlotId) -> u32,
        }
        impl Tree for Live<'_> {
            type Node = SlotId;
            fn facts(&self, id: SlotId) -> u32 {
                (self.facts)(id)
            }
            fn children(&self, id: SlotId) -> Vec<SlotId> {
                let order = self.reader.child_order(id);
                (0..order.len()).filter_map(|i| order.get(i)).collect()
            }
        }
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let row = reader.get(id)?;
        if !row
            .properties
            .string(StringProperty::SemanticTag)
            .is_some_and(|s| s == "header")
        {
            return None;
        }
        let site = |id| {
            self.view
                .sites
                .site(session.core(), id)
                .map(|(_, site)| site)
        };
        let read = |id| crate::bar::read(&reader.get(id)?, site(id)?, self.plan()).ok();
        let incomplete = std::cell::Cell::new(false);
        let facts = |id| match read(id) {
            Some(node) => node.facts,
            None => {
                incomplete.set(true);
                0
            }
        };
        let tree = Live {
            reader: &reader,
            facts: &facts,
        };
        // A navigation root can carry the same key as its child. Only the
        // projected entry owns the controller, even before the next frame.
        let pending;
        let (projection, numbers) = match &self.view.last {
            Some(last) if !self.view.status.dirty() => (last, &self.view.numbers),
            _ => {
                pending = self.view.project::<EDITS>(&session.style_reader()).ok()?;
                (&pending.0, &pending.1)
            }
        };
        let entry = |parent| {
            projection.tables.sides.entries.values().any(|(entry, _)| {
                entry.node != 0 && numbers.resolve(&reader, entry.node) == Some(parent)
            })
        };
        let result = match row.layout.and_then(|l| l.parent) {
            Some(parent) if entry(parent) => bars::inspect_header(&tree, parent, id),
            parent => Err((
                parent.unwrap_or(id),
                "put the header directly inside a mounted route",
            )),
        };
        if incomplete.get() {
            return None;
        }
        Some(match result {
            Ok(()) => Ok(()),
            Err((child, why)) => Err((site(child)?.declaration, why.into())),
        })
    }
}

//! Which elements leave with `-exact-exit-animation` (LLP 1063).
use crate::delta::{push_str, push_u32};
use crate::Session;
use exact_scene::motion::anim_flag;
use exact_scene::{Authored, KeyframeAnim, Revision, Role, Snapshot, Table};
use std::collections::BTreeSet;

/// An element that leaves the scene and plays an exit.
pub(crate) struct Leaving {
    /// The outer box leaving its parent. A list wraps each row in an item.
    pub shown: u32,
    /// The element that owns the picture and its animated properties.
    pub own: u32,
    keyframes: String,
}

/// The elements that `change` takes out of `before` and that play an exit. A page plays none, and
/// neither does an element inside another one that goes.
pub(crate) fn leaving(before: &Snapshot, change: &Revision) -> Vec<Leaving> {
    let gone: BTreeSet<u32> = (change.removals.iter())
        .filter(|r| r.table == Table::Node as u32)
        .map(|r| r.key as u32)
        .filter(|id| change.nodes.iter().all(|n| n.node != *id))
        .collect();
    let page = |id| before.entries().iter().any(|(entry, _)| entry.node == id);
    let row =
        |id| (before.row::<Authored>(id)).is_some_and(|(a, _)| a.role == Role::Listitem as u32);
    let exits = |id| {
        let (anim, wire) = before.row::<KeyframeAnim>(id)?;
        (anim.flags & anim_flag::HAS_EXIT != 0).then_some(wire)
    };
    let leaving = gone.iter().filter_map(|&id| {
        let wire = exits(id)?;
        // A list has an item of its own around each row, and it goes with the row.
        let item = (before.parent(id)).filter(|&item| {
            gone.contains(&item)
                && row(item)
                && exits(item).is_none()
                && before.item(item).is_some_and(|i| i.children == [id])
        });
        let shown = item.unwrap_or(id);
        let inside = before
            .parent(shown)
            .is_some_and(|around| gone.contains(&around));
        (!inside && !page(shown)).then(|| Leaving {
            shown,
            own: id,
            keyframes: wire.clone(),
        })
    });
    leaving.collect()
}

impl Session {
    /// The canvas reads these before the removals, while it can still draw the elements.
    pub(crate) fn encode_leaving(&mut self, whole: bool, buf: &mut Vec<u8>) {
        let leaving = std::mem::take(&mut self.leaving);
        if whole || leaving.is_empty() {
            return;
        }
        *buf.last_mut().expect("the kind of the frame") = 3;
        push_u32(buf, leaving.len() as u32);
        for exit in leaving {
            push_u32(buf, exit.shown);
            push_u32(buf, exit.own);
            push_str(buf, &exit.keyframes);
        }
    }
}

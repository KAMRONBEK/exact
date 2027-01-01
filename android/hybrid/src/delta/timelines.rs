//! The drag that each `animation-timeline` follows (LLP 1057.003 D4).
use exact_scene::motion::{
    decode_base64_wire, encode_base64_addressed, names_timeline, WireTimeline,
};
use exact_scene::{KeyframeAnim, Revision, Snapshot, Table};
use std::collections::{BTreeMap, BTreeSet};

/// Whether a revision can change what a follower finds: a box that comes, goes or moves in the
/// tree, or a row that names a timeline.
pub(super) fn may_change(patch: Option<&Revision>) -> bool {
    patch.is_none_or(|rev| {
        !rev.nodes.is_empty()
            || !rev.keyframe_anims.is_empty()
            || (rev.removals.iter())
                .any(|r| r.table == Table::Node as u32 || r.table == Table::KeyframeAnim as u32)
    })
}

/// Whether one of these boxes has a timeline, whose name its row must replace.
pub(super) fn any_follows(snapshot: &Snapshot, keys: &BTreeSet<u32>) -> bool {
    keys.iter()
        .any(|&id| (snapshot.row::<KeyframeAnim>(id)).is_some_and(|(_, wire)| names_timeline(wire)))
}

/// The row of each box that follows a drag, with the source's node in place of the name's id.
/// A name with no single source in its scope leaves the source zero.
pub(super) fn followers(snapshot: &Snapshot) -> BTreeMap<u32, String> {
    let rows: BTreeMap<u32, _> = (snapshot.rows::<KeyframeAnim>().values())
        .filter(|(_, wire)| names_timeline(wire))
        .filter_map(|(row, wire)| {
            let motion = decode_base64_wire(wire).ok()?;
            Some((row.node, motion))
        })
        .collect();
    let timeline = |node: u32| rows.get(&node)?.timeline.as_ref();
    let sets = |node, name| timeline(node).is_some_and(|t| t.source == name);
    let scopes = |node, name| {
        timeline(node).is_some_and(|t| t.scope.first() == Some(&0) || t.scope.contains(&name))
    };
    let source = |node, name| {
        exact_motion::named_drag(
            node,
            |at| snapshot.parent(at),
            |at| sets(at, name),
            |at| scopes(at, name),
            rows.keys().copied().filter(|&at| sets(at, name)),
        )
        .ok()
    };
    (rows.iter())
        .filter_map(|(&node, motion)| {
            let t = motion.timeline.as_ref()?;
            if t.consumer == 0 || motion.enter.is_empty() {
                return None;
            }
            let source = source(node, t.consumer).unwrap_or(0);
            let bound = WireTimeline {
                source,
                horizontal: timeline(source).is_some_and(|t| t.horizontal),
                scope: Vec::new(),
                ..t.clone()
            };
            let wire = encode_base64_addressed(
                &motion.enter,
                &motion.exit,
                Some(&bound),
                motion.exit_address.as_deref(),
            )
            .ok()?;
            Some((node, wire))
        })
        .collect()
}

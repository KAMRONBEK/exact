//! The `MOTN` section: transforms, gesture handles and transition timings.
use super::{push_floats, push_u32, MASK_ALL};
use exact_scene::{Gesture, Revision, Snapshot, Table};
use std::collections::BTreeSet;

// LLP 1215.005.000 D1. A height handle has an empty DSL. Keep its event
// identity and ancestor distance independent of the optional string table.
pub(super) fn encode_motion(
    buf: &mut Vec<u8>,
    snapshot: &Snapshot,
    patch: Option<&Revision>,
    nodes: &[(u32, u8)],
) {
    use exact_scene::{NativeEvent, Transform};

    let mut keys = BTreeSet::new();
    if let Some(rev) = patch {
        keys.extend(rev.transforms.iter().map(|row| row.node));
        keys.extend(rev.gestures.iter().map(|row| row.node));
        for r in &rev.removals {
            if r.table == Table::Transform as u32 || r.table == Table::Gesture as u32 {
                keys.insert(r.key as u32);
            }
        }
    }
    for &(id, mask) in nodes {
        if (patch.is_none() || mask == MASK_ALL)
            && (snapshot.row::<Transform>(id).is_some()
                || snapshot
                    .row::<Gesture>(id)
                    .is_some_and(|(g, _)| g.target_depth > 0))
        {
            keys.insert(id);
        }
    }
    keys.retain(|id| snapshot.item(*id).is_some());
    if keys.is_empty() {
        return;
    }
    buf.extend_from_slice(b"MOTN");
    push_u32(buf, keys.len() as u32);
    for id in keys {
        let (kind, depth) = match snapshot.row::<Gesture>(id) {
            Some((g, spec)) if g.target_depth > 0 => {
                let kind = if spec.is_empty() {
                    NativeEvent::HeightRelease
                } else {
                    NativeEvent::TransformGeometry
                };
                (kind as u32, g.target_depth)
            }
            _ => (0, 0),
        };
        let t = snapshot.row::<Transform>(id).map(|(t, _)| t);
        for word in [id, kind, depth, t.map_or(0, |t| t.touch_action)] {
            push_u32(buf, word);
        }
        push_floats(buf, t.map_or([0., 0., 1.], |t| [t.tx, t.ty, t.scale]));
        let timed = |bit| t.filter(|t| t.transitions & bit != 0);
        let style = |bit| timed(bit).filter(|_| !cfg!(exact_no_gestures));
        // A bound transition keeps its property bits when the selected arm is none.
        let scale = style(1).filter(|t| t.scale_timing.curve != u32::MAX);
        let layout = timed(16).filter(|_| cfg!(exact_layout_motion));
        let opacity = style(2);
        let translate = style(4);
        let rotate = style(128);
        // Untimed observations keep the starting values for the next timed change.
        let flag = |curve, bit| if curve == u32::MAX { bit << 2 } else { bit };
        let flags = u32::from(scale.is_some())
            | (u32::from(layout.is_some()) << 1)
            | opacity.map_or(0, |t| flag(t.opacity_timing.curve, 4))
            | translate.map_or(0, |t| flag(t.translate_timing.curve, 8))
            | rotate.map_or(0, |t| flag(t.rotate_timing.curve, 64));
        push_u32(buf, flags);
        encode_timing(buf, scale.map(|t| t.scale_timing).unwrap_or_default());
        if let Some(t) = layout {
            encode_timing(buf, t.layout_timing);
        }
        if let Some(t) = opacity.filter(|_| flags & 4 != 0) {
            encode_timing(buf, t.opacity_timing);
        }
        if let Some(t) = translate {
            if flags & 8 != 0 {
                encode_timing(buf, t.translate_timing);
            }
            push_floats(buf, [t.tx_pct, t.ty_pct]);
        }
        if let Some(t) = rotate {
            if flags & 64 != 0 {
                encode_timing(buf, t.rotate_timing);
            }
            // The transform section has the angle within one turn. A transition plays every turn.
            push_floats(buf, [if t.axis_z < 0. { -t.angle } else { t.angle }]);
        }
    }
}

fn encode_timing(buf: &mut Vec<u8>, curve: exact_scene::TransitionTiming) {
    push_u32(buf, curve.curve);
    push_floats(buf, [curve.duration, curve.delay]);
    if curve.curve == 6 {
        push_floats(buf, [curve.x1, curve.y1, curve.x2, curve.y2]);
    } else {
        push_floats(buf, [curve.stiffness, curve.damping, curve.mass]);
    }
}

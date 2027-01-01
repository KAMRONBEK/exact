//! The `MOTN` section: transforms, gesture handles and transition timings.
use super::{push_floats, push_str, push_u32, MASK_ALL, MASK_PAINT};
use exact_scene::{motion::anim_flag, Gesture, Revision, Snapshot, Table, Transform};
use std::collections::BTreeSet;

// LLP 1215.005.000 D1. A height handle has an empty DSL. Keep its event
// identity and ancestor distance independent of the optional string table.
pub(super) fn encode_motion(
    buf: &mut Vec<u8>,
    snapshot: &Snapshot,
    patch: Option<&Revision>,
    nodes: &[(u32, u8)],
    #[cfg(any(test, exact_android_animation_start))] origin_ms: u32,
    dark: impl Fn(u32) -> bool,
) {
    use exact_scene::{KeyframeAnim, NativeEvent};
    const KEYFRAMES: bool = cfg!(exact_android_keyframes);
    #[cfg(exact_exit_motion)]
    let mut addresses = std::collections::BTreeMap::new();

    let mut keys = BTreeSet::new();
    if let Some(rev) = patch {
        keys.extend(rev.transforms.iter().map(|row| row.node));
        keys.extend(rev.gestures.iter().map(|row| row.node));
        if KEYFRAMES {
            keys.extend(rev.keyframe_anims.iter().map(|row| row.node));
        }
        for r in &rev.removals {
            if r.table == Table::Transform as u32
                || r.table == Table::Gesture as u32
                || KEYFRAMES && r.table == Table::KeyframeAnim as u32
            {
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
        if (KEYFRAMES || cfg!(exact_exit_motion)) && mask & MASK_PAINT != 0 {
            let Some((row, _wire)) = snapshot.row::<KeyframeAnim>(id) else {
                continue;
            };
            // The colour scheme of a box comes and goes with its paint.
            if KEYFRAMES && row.flags & anim_flag::HAS_ENTER != 0 {
                keys.insert(id);
            }
            // Only a mount in a patch can resume a picture. The canvas already
            // has the exit tracks, so send just the occurrence address.
            #[cfg(exact_exit_motion)]
            if patch.is_some()
                && mask == MASK_ALL
                && row.flags & anim_flag::HAS_EXIT != 0
                && row.flags & anim_flag::HAS_ENTER == 0
            {
                if let Some(address) = exact_scene::motion::decode_base64_wire(_wire)
                    .ok()
                    .and_then(|motion| motion.exit_address)
                {
                    keys.insert(id);
                    addresses.insert(id, address);
                }
            }
        }
    }
    #[cfg(any(test, exact_android_drag_timelines))]
    let followers = {
        let moved = super::timelines::may_change(patch);
        let found = if moved || super::timelines::any_follows(snapshot, &keys) {
            super::timelines::followers(snapshot)
        } else {
            Default::default()
        };
        if KEYFRAMES && moved {
            keys.extend(found.keys());
        }
        found
    };
    #[cfg(not(any(test, exact_android_drag_timelines)))]
    let followers = std::collections::BTreeMap::<u32, String>::new();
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
        let keyframes = (snapshot.row::<KeyframeAnim>(id))
            .filter(|(row, _)| KEYFRAMES && row.flags & anim_flag::HAS_ENTER != 0);
        #[cfg(exact_exit_motion)]
        let address = addresses.get(&id);
        #[cfg(not(exact_exit_motion))]
        let address: Option<&Vec<u8>> = None;
        let transform = snapshot.row::<Transform>(id);
        let t = transform.map(|(t, _)| *t);
        let t = if keyframes.is_some() {
            Some(observed(t.unwrap_or(Transform {
                node: id,
                scale: 1.,
                scale_y: 1.,
                axis_z: 1.,
                ..Default::default()
            })))
        } else {
            t
        };
        for word in [id, kind, depth, t.map_or(0, |t| t.touch_action)] {
            push_u32(buf, word);
        }
        push_floats(
            buf,
            t.map_or([0., 0., 1., 1.], |t| [t.tx, t.ty, t.scale, t.scale_y]),
        );
        let timed = |bit| t.as_ref().filter(|t| t.transitions & bit != 0);
        let style = |bit| timed(bit).filter(|_| !cfg!(exact_no_gestures));
        // A bound transition keeps its property bits when the selected arm is none.
        let scale = style(1).filter(|t| t.scale_timing.curve != u32::MAX);
        let layout = timed(16).filter(|_| cfg!(exact_layout_motion));
        let opacity = style(2);
        let translate = style(4);
        let rotate = style(128);
        // It disables every timing at once. Keyframes also mark values as untimed, without this bit.
        let none = style(1 | 2 | 4 | 128 | 256).filter(|t| t.scale_timing.curve == u32::MAX);
        #[cfg(exact_list_transitions)]
        let list = style(exact_core_plan::presentation::LIST_TRANSITION)
            .and(transform)
            .filter(|(t, _)| {
                t.has_list != 0 && (t.rotate_timing.curve == u32::MAX) == none.is_some()
            });
        #[cfg(not(exact_list_transitions))]
        let list: Option<&(Transform, String)> = None;
        // Untimed observations keep the starting values for the next timed change.
        let flag = |curve, bit| if curve == u32::MAX { bit << 2 } else { bit };
        let flags = u32::from(scale.is_some())
            | (u32::from(layout.is_some()) << 1)
            | opacity.map_or(0, |t| flag(t.opacity_timing.curve, 4))
            | translate.map_or(0, |t| flag(t.translate_timing.curve, 8))
            | rotate.map_or(0, |t| flag(t.rotate_timing.curve, 64))
            | keyframes.map_or(0, |_| 128)
            | address.map_or(0, |_| 2048)
            | none.map_or(0, |_| 512)
            | list.map_or(0, |_| 1024);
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
        if let Some((_row, wire)) = keyframes {
            let wire = followers.get(&id).map_or(wire.as_ref(), String::as_str);
            #[cfg(any(test, exact_android_keyframes))]
            let shaded = shaded(wire, dark(id));
            #[cfg(any(test, exact_android_keyframes))]
            let wire = shaded.as_deref().unwrap_or(wire);
            #[cfg(any(test, exact_android_animation_start))]
            let timed = (_row.flags & anim_flag::HAS_START != 0).then(|| {
                // The canvas reads elapsedRealtime, which starts at device boot.
                let start = origin_ms.wrapping_add(_row.start) as i32;
                format!("@{start}:{wire}")
            });
            #[cfg(any(test, exact_android_animation_start))]
            let wire = timed.as_deref().unwrap_or(wire);
            push_str(buf, wire);
        }
        if let Some(bytes) = address {
            push_u32(buf, bytes.len() as u32);
            buf.extend_from_slice(bytes);
        }
        if let Some((t, functions)) = list {
            if none.is_none() {
                encode_timing(buf, t.rotate_timing);
            }
            push_str(buf, functions);
        }
    }
}

/// The keyframes with the colours of one scheme, if a box in the other one has different ones.
#[cfg(any(test, exact_android_keyframes))]
fn shaded(wire: &str, dark: bool) -> Option<String> {
    use exact_scene::motion::{decode_base64_wire, encode_base64_addressed};
    let mut motion = decode_base64_wire(wire).ok()?;
    let mut differs = false;
    for stop in motion.enter.iter_mut().flat_map(|anim| &mut anim.stops) {
        if let Some(pair) = &mut stop.background {
            differs |= pair[0] != pair[1];
            *pair = [pair[usize::from(dark)]; 2];
        }
    }
    differs
        .then(|| {
            encode_base64_addressed(
                &motion.enter,
                &motion.exit,
                motion.timeline.as_ref(),
                motion.exit_address.as_deref(),
            )
        })?
        .ok()
}

/// Keyframes play over the resting values, so the canvas needs those that no transition brings.
fn observed(mut t: Transform) -> Transform {
    for (bit, timing) in [
        (2, &mut t.opacity_timing),
        (4, &mut t.translate_timing),
        (128, &mut t.rotate_timing),
    ] {
        if t.transitions & bit == 0 {
            t.transitions |= bit;
            timing.curve = u32::MAX;
        }
    }
    t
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

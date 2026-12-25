use super::*;
use exact_scene::NativeEvent;

/// Recheck the mounted branch at action delivery. A queued release can outlive an id or style change.
pub(super) fn height_release_allowed<const DATA: bool, const SELECT: u32>(
    session: &exact_core_plan::Session<DATA, SELECT>,
    handle: exact_core::SlotId,
) -> bool {
    use exact_core::scene_delta::columns::Value;

    let reader = session.reader();
    let Some(row) = reader.get(handle) else {
        return false;
    };
    let columns = row.properties.carried();
    match columns
        .as_ref()
        .and_then(|c| c.get(exact_schema::PropId::HeightDragFor as u16))
    {
        None => true,
        Some(Value::Str(_)) => session.height_owner(handle).is_some(),
        _ => false,
    }
}

fn parse_n(s: &str, expected: usize) -> Option<Vec<f64>> {
    if s.len() > 256 {
        return None;
    }
    let mut out = Vec::with_capacity(expected);
    for part in s.split(',') {
        let v = part.parse::<f64>().ok()?;
        if !v.is_finite() {
            return None;
        }
        out.push(v);
    }
    (out.len() == expected).then_some(out)
}

pub(super) fn mouse(value: &str, edge: [f64; 2]) -> Option<Value> {
    // Four-field samples carry only the window point, modifiers and count.
    let count = if value.matches(',').count() == 3 {
        4
    } else {
        6
    };
    let nums = parse_n(value, count)?;
    let [x, y, flags, detail, ..] = nums[..] else {
        return None;
    };
    let offset = match nums[4..] {
        [u, v] => [u - edge[0], v - edge[1]],
        _ => [0.; 2],
    };
    if ![x, y, offset[0], offset[1]]
        .iter()
        .all(|&n| (n as f32).is_finite())
        || !(0.0..=15.0).contains(&flags)
        || flags.fract() != 0.0
        || detail < 1.0
        || detail != detail as u32 as f64
    {
        return None;
    }
    Some(exact_core_plan::mouse_record(
        flags as u8,
        x,
        y,
        detail,
        offset,
    ))
}

pub(super) fn parse_core_gesture_commit(
    kind: exact_scene::NativeEvent,
    value: &str,
    edge: [f64; 2],
    names_character: bool,
) -> Option<Vec<Value>> {
    use exact_scene::NativeEvent::*;
    let pixel = |v: f64| (v as f32).is_finite();
    let args = match kind {
        #[cfg(exact_host_appkit)]
        Wheel => vec![super::wheel::wheel_record(value)?],
        SwipeRight | SwipeLeft | DoubleTap | LongPress | PanCancel | Contextmenu
            if value.is_empty() =>
        {
            Vec::new()
        }
        #[cfg(any(exact_host_appkit, exact_context_events))]
        PointerDown | PointerMove | PointerUp | Contextmenu => {
            // A host that measures text ends the value with the character's offsets, or -1 twice.
            // The development host always does, also for a plan whose record has no such field.
            let (nums, character) = match parse_n(value, 7) {
                Some(nums) => (nums, None),
                None if !cfg!(any(test, exact_mac_characters, exact_context_events)) => {
                    return None
                }
                None => {
                    let nums = parse_n(value, 9)?;
                    let range = &nums[7..];
                    let named = range[0] >= 0. && range[0] < range[1];
                    if !(named || range == [-1., -1.]) {
                        return None;
                    }
                    let record = || range.iter().copied().map(Value::Number).collect();
                    let character = named.then(|| Value::some(Value::record(record())));
                    let character = character.unwrap_or(Value::NONE);
                    (nums, names_character.then_some(character))
                }
            };
            let [x, y, client_x, client_y, pressure, buttons, flags] = nums[..7] else {
                return None;
            };
            if !nums[..4].iter().copied().all(pixel)
                || !(0.0..=1.0).contains(&pressure)
                || !(0.0..=47.0).contains(&flags)
                || flags.fract() != 0.0
            {
                return None;
            }
            // The modifiers take four bits, and the next two name a pointer without buttons.
            let flags = flags as u8;
            let pointer = ["mouse", "touch", "pen"][usize::from(flags >> 4)];
            let button = match (kind, buttons) {
                (Contextmenu, 0.0) if flags > 15 => -1.0,
                _ if flags > 15 => return None,
                (PointerDown | Contextmenu, 1.0) | (PointerUp, 0.0) => 0.0,
                (PointerMove, 0.0 | 1.0) => -1.0,
                (Contextmenu, 2.0) => 2.0,
                _ => return None,
            };
            let record = super::pointer_record(
                pointer,
                [x, y],
                [client_x, client_y],
                button,
                buttons,
                pressure,
                flags,
                character,
            );
            vec![record]
        }
        _ => {
            let count = match kind {
                DoubleTap | Pan | PanRelease | DetentRelease | HeightRelease => 2,
                TransformGeometry => 4,
                TransformRelease => 6,
                _ => return None,
            };
            let mut nums = parse_n(value, count)?;
            let valid = match kind {
                DoubleTap | Pan => nums.iter().copied().all(pixel),
                PanRelease => true,
                DetentRelease => pixel(nums[0]),
                HeightRelease => (0.0..=f32::MAX as f64).contains(&nums[0]),
                TransformGeometry => nums.iter().all(|&n| pixel(n) && n >= 0.0),
                TransformRelease => nums[..3].iter().copied().all(pixel) && nums[2] as f32 > 0.0,
                _ => unreachable!(),
            };
            if !valid {
                return None;
            }
            if kind == DoubleTap {
                nums[0] -= edge[0];
                nums[1] -= edge[1];
            }
            let values = nums.into_iter().map(Value::Number).collect();
            if kind == DoubleTap {
                vec![Value::record(values)]
            } else {
                values
            }
        }
    };
    Some(args)
}

#[cfg(test)]
#[path = "gesture_commit_tests.rs"]
mod tests;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// A release can follow a movement which covered or disabled its own target
    /// before the canvas received the resulting scene.
    #[cfg(all(exact_native, exact_canvas_pans))]
    pub(crate) fn finishing_pan(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
    ) -> Option<exact_core::SlotId> {
        use exact_scene::NativeEvent as E;
        let (start, slot) = self.receiver.pan?;
        if !matches!(kind, E::PanCancel | E::PanRelease)
            || (start.node, start.generation) != (target.node, target.generation)
            || target.revision < start.revision
        {
            return None;
        }
        self.displayed(target, |scene, t| Self::mounted_item(scene, t).is_some())
            .filter(|id| *id == slot)
    }

    /// Before resolving deferred dialog commands, reject malformed or stale pan input.
    /// Only the original captured lift can become a cancellation when the stack changes.
    #[cfg(all(exact_native, exact_canvas_pans, exact_dialogs))]
    pub fn pan_before_dialog(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
        value: &str,
    ) -> Option<bool> {
        use exact_scene::NativeEvent::{Pan, PanRelease};
        parse_core_gesture_commit(kind, value, [0.; 2], false)?;
        if kind == PanRelease && self.finishing_pan(target, kind).is_some() {
            return Some(true);
        }
        let session = self.session.as_ref()?;
        let id = self.live_native_slot(target, true)?;
        if !matches!(kind, Pan | PanRelease)
            || self.navigable(target, kind) != Some(id)
            || session
                .reader()
                .extended(id)
                .and_then(|ext| ext.interactive)
                == Some(false)
            || (kind == PanRelease && session.handler(id, EventKind::Pan).is_some())
        {
            return None;
        }
        session.handler(id, native_kind(kind)?).map(|_| false)
    }

    pub(super) fn names_character(&self) -> bool {
        cfg!(any(exact_mac_characters, exact_context_events)) && self.plan.names_character()
    }

    pub(super) fn dispatch_gesture(
        &mut self,
        target: Target,
        kind: NativeEvent,
        event_kind: EventKind,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted target");
        let edge = if kind == NativeEvent::DoubleTap && !value.is_empty() {
            self.view.scene.snapshot().padding_edge(target.node)
        } else {
            [0.; 2]
        };
        let Some(args) = parse_core_gesture_commit(kind, value, edge, self.names_character())
        else {
            return Verdict::AppRefused;
        };
        let slot = self.live_native_slot(target, true);
        #[cfg(exact_canvas_pans)]
        let slot = slot.filter(|&id| {
            use exact_scene::NativeEvent::{Pan, PanCancel, PanRelease};
            if !matches!(kind, Pan | PanCancel | PanRelease) {
                return true;
            }
            let reader = session.reader();
            // Host checks precede due work. A timer or the last move can open or
            // close a surface before the corresponding dialog tail is acknowledged.
            #[cfg(all(exact_dialogs, not(exact_core_no_std)))]
            if self.dialog_interrupts_pan(target) {
                return false;
            }
            reader.extended(id).and_then(|ext| ext.interactive) != Some(false)
                && self.navigable(target, kind) == Some(id)
        });
        #[cfg(exact_canvas_pans)]
        if let Some(id) = self.finishing_pan(target, kind) {
            use exact_plan::EventKind::{Pancancel, Panrelease};
            self.receiver.pan = None;
            let (event, values) = if slot.is_some() && event_kind != Pancancel {
                (event_kind, args)
            } else if session.handler(id, Pancancel).is_some() {
                (Pancancel, Vec::new())
            } else {
                (Panrelease, vec![Value::Number(0.); 2])
            };
            return if session.handler(id, event).is_some() {
                self.deliver_action_args(id, event, &values, writes)
            } else {
                Verdict::Accepted
            };
        }
        let Some(id) = slot else {
            return Verdict::Dropped;
        };
        // A gesture program can commit a release on its own. A layout
        // listener can only finish a contact whose movement was accepted.
        #[cfg(exact_canvas_pans)]
        if kind == NativeEvent::PanCancel
            || (kind == NativeEvent::PanRelease
                && session.handler(id, exact_plan::EventKind::Pan).is_some())
        {
            return Verdict::Dropped;
        }
        if session.handler(id, event_kind).is_none()
            || (kind == NativeEvent::HeightRelease && !height_release_allowed(session, id))
        {
            return Verdict::Dropped;
        }
        let result = self.deliver_action_args(id, event_kind, &args, writes);
        #[cfg(exact_canvas_pans)]
        if kind == NativeEvent::Pan && result == Verdict::Accepted {
            self.receiver.pan = Some((target, id));
            #[cfg(all(exact_dialogs, not(exact_core_no_std)))]
            {
                self.view.dialogs.pan_interrupted = false;
            }
        }
        result
    }
}

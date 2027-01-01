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

/// Whether a condition has the layout pan of this element off (LLP 1215.003 D1).
#[cfg(all(exact_native, exact_layout_pan))]
pub(crate) fn pan_off(properties: &exact_core::scene_delta::Properties) -> bool {
    properties.carried().is_some_and(|set| {
        crate::carried::column_text(set.as_ref(), PropId::Dataset)
            .is_some_and(|data| data.with_str(exact_core_plan::presentation::pan_off))
    })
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

/// The record of a press, its flags and its place in the padding box, if the sample has one.
pub(super) fn mouse(value: &str, edge: [f64; 2]) -> Option<(Value, u8, Option<[f64; 2]>)> {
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
        [u, v] => Some([u - edge[0], v - edge[1]]),
        _ => None,
    };
    let [u, v] = offset.unwrap_or_default();
    if ![x, y, u, v].iter().all(|&n| (n as f32).is_finite())
        || !(0.0..=255.0).contains(&flags)
        || flags.fract() != 0.0
        || flags as u8 >> 4 & 3 > 2
        || detail < 1.0
        || detail != detail as u32 as f64
    {
        return None;
    }
    let flags = flags as u8;
    let record = exact_core_plan::mouse_record(flags, x, y, detail, [u, v]);
    Some((record, flags, offset))
}

/// Whether the pointer is over an element, and the `HoverEvent`: the box under the pointer, or
/// zeros once it has left, and whether the pointer is a pen.
pub(super) fn hover_args(entered: bool, value: &str) -> Option<[Value; 2]> {
    let nums = match value {
        "" => vec![0.; 5],
        _ => parse_n(value, 5)?,
    };
    let mut record: Vec<_> = nums[..4].iter().map(|&n| Value::Number(n)).collect();
    record.push(Value::str(if nums[4] == 1. { "pen" } else { "mouse" }));
    Some([Value::Bool(entered), Value::record(record)])
}

/// The touch header gives the position of the last sample. Never append it twice.
#[cfg(all(exact_pointer_samples, exact_pointer_events))]
fn pointer_samples(
    kind: NativeEvent,
    history: &str,
    edge: [f64; 2],
    position: [f64; 2],
) -> Option<Value> {
    let mut points = Vec::new();
    let mut time = 0.;
    let mut last = None;
    for part in history.split(';') {
        if points.len() == 64 || !points.is_empty() && kind != NativeEvent::PointerMove {
            return None;
        }
        let [x, y, t] = parse_n(part, 3)?[..] else {
            return None;
        };
        let at = [x - edge[0], y - edge[1]];
        if t < time || !at.iter().all(|n| (*n as f32).is_finite()) {
            return None;
        }
        points.push(Value::record([at[0], at[1], t].map(Value::Number).into()));
        time = t;
        last = Some(at);
    }
    (last == Some(position)).then(|| Value::list(points))
}

pub(super) fn parse_core_gesture_commit(
    kind: exact_scene::NativeEvent,
    value: &str,
    edge: [f64; 2],
    names: [bool; 3],
) -> Option<Vec<Value>> {
    parse_commit(kind, value, edge, names, false, |_| Vec::new())
}

const ANDROID_FACTS: bool = cfg!(all(exact_android_canvas, exact_android_pointer_facts));

struct PointerFacts {
    hit: Option<[f64; 2]>,
    holder: Option<u32>,
    moved: [f64; 2],
    size: [f64; 2],
    scroll_lock: bool,
    crossed: bool,
    flags: u8,
}

#[cfg(exact_touch_facts)]
impl PointerFacts {
    fn with_touch(mut self, kind: NativeEvent, touch: &str) -> Option<Self> {
        use NativeEvent::{Contextmenu, PointerDown};
        if touch.len() > 256 {
            return None;
        }
        let mut fields = touch
            .split(',')
            .map(|v| v.parse::<f64>().ok().filter(|v| (*v as f32).is_finite()));
        self.size = [fields.next()??; 2];
        self.moved = [fields.next()??, fields.next()??];
        if self.size[0] <= 0. || matches!(kind, PointerDown | Contextmenu) && self.moved != [0.; 2]
        {
            return None;
        }
        // A menu hits its own point. A captured drag has no hit point and names its holder.
        self.hit = match (kind, fields.next()) {
            (Contextmenu, None) => self.hit,
            (Contextmenu, Some(_)) | (PointerDown, None) => return None,
            (_, Some(x)) => Some([x?, fields.next()??]),
            (_, None) => None,
        };
        fields.next().is_none().then_some(self)
    }
}

fn parse_commit(
    kind: NativeEvent,
    value: &str,
    edge: [f64; 2],
    [names_primary, names_character, _names_samples]: [bool; 3],
    _cancelled: bool,
    _extra: impl FnOnce(PointerFacts) -> Vec<Value>,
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
        #[cfg(any(
            exact_host_appkit,
            exact_context_events,
            exact_pointer_events,
            exact_hover_pointer,
            test
        ))]
        PointerDown | PointerMove | PointerUp | PointerCancel | Contextmenu | HoverEnter
        | HoverLeave => {
            let hover = cfg!(any(exact_hover_pointer, exact_android_canvas, test))
                && matches!(kind, HoverEnter | HoverLeave);
            let android_hover = cfg!(exact_android_canvas) && hover;
            if hover && value.contains(';') || android_hover && value.matches(',').count() != 6 {
                return None;
            }
            let mut moved = [0.; 2];
            let mut size = [1.; 2];
            let mut value = value;
            let mut origin = None;
            let mut crossed = false;
            if ANDROID_FACTS && !hover {
                if matches!(kind, PointerMove | PointerUp | PointerCancel) {
                    if let Some((sample, point)) = value.split_once('@') {
                        let point: [f64; 2] = parse_n(point, 2)?.try_into().ok()?;
                        if !point.into_iter().all(pixel) {
                            return None;
                        }
                        origin = Some(point);
                        value = sample;
                    }
                    if let Some(sample) = value.strip_suffix('!') {
                        crossed = true;
                        value = sample;
                    }
                }
                if let Some((sample, contact)) = value.split_once('|') {
                    let [width, height, dx, dy] = parse_n(contact, 4)?.try_into().ok()?;
                    if ![width, height, dx, dy].into_iter().all(pixel)
                        || width <= 0.
                        || height <= 0.
                        || matches!(kind, PointerDown | Contextmenu) && [dx, dy] != [0.; 2]
                    {
                        return None;
                    }
                    size = [width, height];
                    moved = [dx, dy];
                    value = sample;
                }
            }
            let mut holder = None;
            if cfg!(exact_host_appkit) && exact_core_plan::EVENT_FACTS {
                if value.len() > 256 {
                    return None;
                }
                if let Some((sample, node)) = value.split_once('!') {
                    if !matches!(kind, PointerMove | PointerUp | PointerCancel) {
                        return None;
                    }
                    holder = Some(node.parse().ok()?);
                    value = sample;
                }
                if let Some((sample, delta)) = value.split_once(';') {
                    if kind == Contextmenu {
                        return None;
                    }
                    moved = parse_n(delta, 2)?.try_into().ok()?;
                    if !moved.into_iter().all(pixel) || kind == PointerDown && moved != [0.; 2] {
                        return None;
                    }
                    value = sample;
                }
            }
            #[cfg(all(exact_pointer_samples, exact_pointer_events))]
            let (value, history) = value
                .split_once(';')
                .map_or((value, None), |(v, h)| (v, Some(h)));
            // The contact size and travel belong to the batch, before its history.
            #[cfg(exact_touch_facts)]
            let (value, touch) = value
                .split_once('|')
                .map_or((value, None), |(v, t)| (v, Some(t)));
            // A host that measures text ends the value with the character's offsets, or -1 twice.
            // The development host always does, also for a plan whose record has no such field.
            let contact = cfg!(exact_pointer_events)
                && !hover
                && kind != Contextmenu
                && value.matches(',').count() == 7;
            let (nums, character) = match parse_n(value, if contact { 8 } else { 7 }) {
                Some(nums) => (
                    nums,
                    ((contact || hover || cfg!(exact_touch_facts) && kind == Contextmenu)
                        && names_character)
                        .then_some(Value::NONE),
                ),
                None if !hover && !cfg!(any(test, exact_mac_characters, exact_context_events)) => {
                    return None
                }
                None => {
                    let nums = parse_n(value, 9)?;
                    let range = &nums[7..];
                    let named = range[0] >= 0. && range[0] < range[1];
                    if !(named || range == [-1., -1.]) {
                        return None;
                    }
                    let pair = || Value::record(range.iter().copied().map(Value::Number).collect());
                    let character = named.then(pair).map_or(Value::NONE, Value::some);
                    (nums, names_character.then_some(character))
                }
            };
            let id = if contact {
                let id = nums[7];
                if !(1.0..=u32::MAX as f64).contains(&id) || id.fract() != 0. {
                    return None;
                }
                id
            } else {
                1.
            };
            let [x, y, client_x, client_y, pressure, buttons, flags] = nums[..7] else {
                return None;
            };
            let at = if android_hover || cfg!(exact_pointer_samples) && contact {
                [x - edge[0], y - edge[1]]
            } else {
                [x, y]
            };
            // Four modifiers, two device bits, Caps Lock, Num Lock and (on Android) Scroll Lock.
            let max_flags = if ANDROID_FACTS {
                511.
            } else if cfg!(exact_host_appkit) {
                255.
            } else if hover && !android_hover
                || cfg!(exact_touch_facts) && (contact || kind == Contextmenu)
            {
                111.
            } else {
                47.
            };
            if !nums[..4].iter().copied().all(pixel)
                || !(0.0..=1.0).contains(&pressure)
                || !(0.0..=max_flags).contains(&flags)
                || flags.fract() != 0.0
            {
                return None;
            }
            let scroll_lock = flags >= 256.;
            let flags = flags as u16 as u8;
            let device = (flags >> 4) & 3;
            if origin.is_some() && device != 1 {
                return None;
            }
            let pointer = *["mouse", "touch", "pen"].get(usize::from(device))?;
            let button = match (kind, buttons) {
                (HoverEnter | HoverLeave, mask) if device != 1 && mask == mask as u16 as f64 => {
                    -1.0
                }
                (Contextmenu, 0.0) if device != 0 => -1.0,
                (Contextmenu, 2.0) if cfg!(exact_android_canvas) && device == 2 => 2.0,
                _ if device != 0
                    && !(cfg!(exact_host_appkit) && device == 2)
                    && (kind == Contextmenu || !cfg!(exact_pointer_events)) =>
                {
                    return None
                }
                (PointerDown | Contextmenu, 1.0) | (PointerUp | PointerCancel, 0.0) => 0.0,
                (PointerMove, mask) if mask == mask as u16 as f64 => -1.0,
                (Contextmenu, 2.0) => 2.0,
                _ => return None,
            };
            // As in a browser, only a pointer's own events have a primary pointer.
            let primary = names_primary.then_some(Value::Bool(kind != Contextmenu));
            let optional = primary.into_iter().chain(character);
            #[cfg(exact_pointer_samples)]
            let optional = optional.chain(if _names_samples {
                #[cfg(exact_pointer_events)]
                if contact && kind != PointerCancel {
                    // Validate the lift even if the pad became disabled before delivery.
                    let points = pointer_samples(kind, history?, edge, at)?;
                    Some(if _cancelled {
                        Value::list(Vec::new())
                    } else {
                        points
                    })
                } else {
                    if history.is_some() {
                        return None;
                    }
                    Some(Value::list(Vec::new()))
                }
                #[cfg(not(exact_pointer_events))]
                Some(Value::list(Vec::new()))
            } else {
                None
            });
            let facts = PointerFacts {
                hit: (holder.is_none() && !android_hover).then_some(origin.unwrap_or([x, y])),
                crossed,
                holder,
                moved,
                size,
                scroll_lock,
                flags,
            };
            #[cfg(exact_touch_facts)]
            let facts = if let Some(touch) = touch {
                if !contact && kind != Contextmenu {
                    return None;
                }
                facts.with_touch(kind, touch)?
            } else {
                facts
            };
            let optional = optional.chain(_extra(facts));
            vec![super::pointer_record(
                (pointer, id),
                at,
                [client_x, client_y],
                button,
                buttons,
                pressure,
                flags,
                optional,
            )]
        }
        _ => {
            let count = match kind {
                // A gesture program adds the pan's travel and clause to a layout pan's velocity.
                PanRelease if value.matches(',').count() == 4 => 5,
                DoubleTap | Pan | PanRelease | DetentRelease | HeightRelease => 2,
                #[cfg(any(not(exact_core_product), exact_pinch))]
                Pinch | PinchRelease => 3,
                TransformGeometry => 4,
                TransformRelease => 6,
                _ => return None,
            };
            let mut nums = parse_n(value, count)?;
            let valid = match kind {
                DoubleTap | Pan => nums.iter().copied().all(pixel),
                DetentRelease => pixel(nums[0]),
                HeightRelease => (0.0..=f32::MAX as f64).contains(&nums[0]),
                TransformGeometry => nums.iter().all(|&n| pixel(n) && n >= 0.0),
                PanRelease => nums
                    .get(4)
                    .is_none_or(|&n| n >= 0.0 && n == n as u32 as f64),
                #[cfg(any(not(exact_core_product), exact_pinch))]
                Pinch | PinchRelease => nums.iter().copied().all(pixel) && nums[0] as f32 > 0.0,
                TransformRelease => nums[..3].iter().copied().all(pixel) && nums[2] as f32 > 0.0,
                _ => true,
            };
            if !valid {
                return None;
            }
            if kind == DoubleTap {
                nums.iter_mut().zip(edge).for_each(|(n, e)| *n -= e);
            }
            let mut values: Vec<_> = nums.into_iter().map(Value::Number).collect();
            if kind == DoubleTap || count == 5 {
                let record = values.split_off(if count == 5 { 2 } else { 0 });
                values.push(Value::record(record));
            }
            values
        }
    };
    Some(args)
}

#[cfg(test)]
#[path = "gesture_commit_tests.rs"]
mod tests;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Ends the drag that this scroller's start began, even when the page has since covered or
    /// disabled the scroller. `value` holds the velocity on each axis, the offsets where it will
    /// stop and whether it still moves.
    #[cfg(all(exact_native, exact_scroll_drags))]
    pub(super) fn dispatch_scroll_drag_end(
        &mut self,
        target: Target,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(&[vx, vy, left, top, settling]) = parse_n(value, 5).as_deref() else {
            return Verdict::AppRefused;
        };
        if request != 0 || ![0., 1.].contains(&settling) {
            return Verdict::AppRefused;
        }
        let dragged = Some((target.node, target.generation));
        if self
            .receiver
            .scroll_drag
            .take_if(|d| Some(*d) == dragged)
            .is_none()
        {
            return Verdict::Dropped;
        }
        let event = EventKind::Scrolldragend;
        let Some(id) = self.navigable(target, NativeEvent::ScrollDragEnd) else {
            return Verdict::Dropped;
        };
        let offset = |n| Value::some(Value::Number(n));
        let release = Value::record(vec![
            Value::Number(vx),
            Value::Number(vy),
            offset(left),
            offset(top),
            Value::Bool(settling == 1.),
        ]);
        self.deliver_action(id, event, Some(release), writes)
    }

    /// Ends the press that this element's `pointerdown` began, even when the page has since covered
    /// or disabled the element. Such a press ends as a cancelled one does: with `pointercancel`, or
    /// with `pointerup` where nothing hears that.
    #[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
    pub(super) fn dispatch_press_end(
        &mut self,
        target: Target,
        kind: NativeEvent,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        // A finger lifted from a refused frame does not press.
        let cancelled = || {
            kind == NativeEvent::PointerCancel
                || target.revision == submit::GONE
                || self.live_native_slot(target, true).is_none()
        };
        #[cfg(exact_pointer_samples)]
        let cancelled = cancelled();
        #[cfg(exact_pointer_samples)]
        let parsed = parse_commit(
            kind,
            value,
            self.view.scene.snapshot().padding_edge(target.node),
            self.pointer_names(),
            cancelled,
            |facts| self.pointer_fields(target, facts),
        );
        #[cfg(not(exact_pointer_samples))]
        let parsed = self.gesture_args(target, kind, value, [0.; 2]);
        let Some(args) = parsed else {
            return Verdict::AppRefused;
        };
        let Some(id) = self.navigable(target, kind) else {
            return Verdict::Dropped;
        };
        let session = self.session.as_ref().expect("mounted target");
        let hears = |event: &EventKind| session.handler(id, *event).is_some();
        #[cfg(not(exact_pointer_samples))]
        let cancelled = cancelled();
        let ends = [EventKind::Pointercancel, EventKind::Pointerup];
        let Some(event) = ends.into_iter().skip(usize::from(!cancelled)).find(hears) else {
            return Verdict::Dropped;
        };
        self.deliver_action_args(id, event, &args, writes)
    }

    /// A scroller came to rest on other elements. `value` holds the node and the generation of the
    /// one on the block axis and then of the one on the inline axis, or `0,0` for none.
    #[cfg(all(exact_native, exact_snap_changes))]
    pub(super) fn dispatch_snap_change(
        &mut self,
        target: Target,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let mut parts = value.split(',').map(str::parse::<u32>);
        let mut axis = || Some((parts.next()?.ok()?, parts.next()?.ok()?));
        let (Some(block), Some(inline)) = (axis(), axis()) else {
            return Verdict::AppRefused;
        };
        if request != 0 || parts.next().is_some() {
            return Verdict::AppRefused;
        }
        let Some(id) = self.navigable(target, NativeEvent::ScrollSnapChange) else {
            return Verdict::Dropped;
        };
        // An earlier event of this rest can have removed the element.
        let snapped =
            [block, inline].map(|(node, generation)| Some(self.shown_node(node, generation)?.1));
        let event = self.snap_event(snapped);
        self.deliver_action(id, EventKind::Scrollsnapchange, Some(event), writes)
    }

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
        self.unshown_end(target)
            .or_else(|| self.displayed(target, |scene, t| Self::mounted_item(scene, t).is_some()))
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
        parse_core_gesture_commit(kind, value, [0.; 2], [false; 3])?;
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

    /// Optional fields in the order of the pointer record.
    pub(super) fn pointer_names(&self) -> [bool; 3] {
        let sends = cfg!(any(
            exact_host_appkit,
            exact_context_events,
            exact_pointer_events
        )) && self.plan.names_primary();
        let measures = cfg!(any(
            exact_mac_characters,
            exact_hover_pointer,
            exact_context_events,
            exact_touch_facts,
            exact_pointer_samples
        ));
        let samples = cfg!(exact_pointer_samples) && self.plan.names_samples();
        [sends, measures && self.plan.names_character(), samples]
    }

    #[cfg(all(not(exact_host_appkit), any(exact_hover_pointer, test)))]
    pub(super) fn hover_pointer_args(
        &self,
        id: SlotId,
        kind: NativeEvent,
        sample: &str,
    ) -> Option<Vec<Value>> {
        let names = [
            self.plan.names_primary(),
            self.plan.names_character(),
            false,
        ];
        parse_commit(kind, sample, [0.; 2], names, false, |facts| {
            self.crossing_fields(Some(id), facts.flags)
        })
    }

    // Hover can add fields to the shared record even when the app never reads
    // them on a touch or menu. Fill those slots without measuring a contact.
    fn crossing_fields(&self, hover: Option<SlotId>, flags: u8) -> Vec<Value> {
        if !cfg!(any(exact_hover_pointer, test)) || cfg!(exact_host_appkit) {
            return Vec::new();
        }
        let session = self.session.as_ref().expect("mounted target");
        self.plan
            .optional_fields("PointerEvent")
            .filter_map(|name| match name {
                "isPrimary" | "characterRange" => None,
                "samples" => hover.map(|_| Value::list(Vec::new())),
                _ => Some(session.pointer_field(name, || hover, [0.; 2], flags)),
            })
            .collect()
    }

    fn pointer_fields(&self, target: Target, facts: PointerFacts) -> Vec<Value> {
        #[cfg(not(exact_core_no_std))]
        if ANDROID_FACTS
            || cfg!(exact_touch_facts)
            || cfg!(exact_host_appkit) && exact_core_plan::EVENT_FACTS
        {
            let session = self.session.as_ref().expect("mounted target");
            let node = facts.holder.unwrap_or(target.node);
            let inner = || {
                // Only a down, move and end together capture a drag.
                #[cfg(all(exact_native, exact_android_canvas, exact_android_pointer_facts))]
                if facts.crossed
                    && self
                        .view
                        .scene
                        .snapshot()
                        .row::<exact_scene::PointerTarget>(node)
                        .is_some_and(|(row, _)| row.down & row.motion & row.up != 0)
                {
                    return Self::event_target::<false>(&self.view, session, node, None);
                }
                Self::event_target::<ANDROID_FACTS>(&self.view, session, node, facts.hit)
            };
            return self
                .plan
                .optional_fields("PointerEvent")
                .filter_map(|name| match name {
                    "isPrimary" | "characterRange" | "samples" => None,
                    "width" => Some(Value::Number(facts.size[0])),
                    "height" => Some(Value::Number(facts.size[1])),
                    r#"getModifierState("ScrollLock")"# if ANDROID_FACTS => {
                        Some(Value::Bool(facts.scroll_lock))
                    }
                    _ => Some(session.pointer_field(name, inner, facts.moved, facts.flags)),
                })
                .collect();
        }
        let _ = target;
        self.crossing_fields(None, facts.flags)
    }

    pub(super) fn gesture_args(
        &self,
        target: Target,
        kind: NativeEvent,
        value: &str,
        edge: [f64; 2],
    ) -> Option<Vec<Value>> {
        parse_commit(kind, value, edge, self.pointer_names(), false, |facts| {
            self.pointer_fields(target, facts)
        })
    }

    /// Keep the hit and each listener's position from the same frame. An action can
    /// change layout or remove a later listener before its turn.
    #[cfg(all(
        exact_pointer_capture,
        not(exact_core_no_std),
        any(exact_host_appkit, exact_pointer_events)
    ))]
    fn captured_down(
        &mut self,
        target: Target,
        hit: Option<[f64; 2]>,
        args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        use EventKind::{Pointerdown, Pointerdowncapture};
        let [Value::Record(fields)] = args else {
            return None;
        };
        let session = self.session.as_ref()?;
        let client = [fields[7].as_number()?, fields[8].as_number()?];
        let scene = self.view.scene.snapshot();
        let inner = Self::event_target::<{ cfg!(exact_android_canvas) }>(
            &self.view,
            session,
            target.node,
            hit,
        )?;
        let reader = session.reader();
        let mut captures = Vec::new();
        let mut downs = Vec::new();
        reader.ancestor(inner, |slot| {
            let hears = |event| session.handler(slot, event).is_some();
            if hears(Pointerdowncapture) {
                captures.push((slot, Pointerdowncapture));
            }
            // A move-only contact still lets the nearest down listener hear the press.
            if (cfg!(exact_host_appkit) || downs.is_empty()) && hears(Pointerdown) {
                downs.push((slot, Pointerdown));
            }
            self.view.is_active_modal_slot(&reader, slot)
                || self
                    .view
                    .numbers
                    .held(slot)
                    .is_some_and(|n| self.view.dialogs.presented.contains(&n))
        });
        if captures.is_empty() {
            return None;
        }
        let mut route = Vec::new();
        for (slot, event) in captures.into_iter().rev().chain(downs) {
            let Some(generation) = self.slot_generation(slot) else {
                continue;
            };
            let Some(node) = self.view.numbers.held(slot) else {
                continue;
            };
            let Some([x, y]) = scene.press_offset(node, client, |port| {
                self.view
                    .numbers
                    .resolve(&reader, port)
                    .map_or([0.; 2], |id| Self::travel(session, &self.view.numbers, id))
            }) else {
                continue;
            };
            let mut record = fields.to_vec();
            record[0] = Value::Number(x);
            record[1] = Value::Number(y);
            // A down has just one sample, at the listener's offset.
            #[cfg(exact_pointer_samples)]
            for field in &mut record {
                if let Value::List(samples) = field {
                    if let Some(Value::Record(point)) = samples.first() {
                        *field = Value::list(vec![Value::record(vec![
                            Value::Number(x),
                            Value::Number(y),
                            point[2].clone(),
                        ])]);
                    }
                }
            }
            route.push((slot, generation, event, Value::record(record)));
        }
        for (slot, generation, event, record) in route {
            let session = self.session.as_ref()?;
            if self.slot_generation(slot) != Some(generation)
                || self.slot_inert(&session.reader(), slot)
            {
                continue;
            }
            let verdict = self.deliver_action_args(slot, event, &[record], writes);
            if verdict != Verdict::Accepted
                || self.session.as_ref().is_some_and(|s| s.stopped_key())
            {
                return Some(verdict);
            }
        }
        Some(Verdict::Accepted)
    }

    pub(super) fn dispatch_gesture(
        &mut self,
        target: Target,
        kind: NativeEvent,
        event_kind: EventKind,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let local = kind == NativeEvent::DoubleTap && !value.is_empty();
        #[cfg(all(exact_pointer_samples, exact_pointer_events))]
        let local = local || matches!(kind, NativeEvent::PointerDown | NativeEvent::PointerMove);
        let edge = if local {
            self.view.scene.snapshot().padding_edge(target.node)
        } else {
            [0.; 2]
        };
        let mut _hit = None;
        let Some(args) = parse_commit(kind, value, edge, self.pointer_names(), false, |facts| {
            _hit = facts.hit;
            self.pointer_fields(target, facts)
        }) else {
            return Verdict::AppRefused;
        };
        let ends_pinch =
            cfg!(any(not(exact_core_product), exact_pinch)) && kind == NativeEvent::PinchRelease;
        let slot = if ends_pinch {
            self.navigable(target, kind)
        } else {
            self.live_native_slot(target, true)
        };
        #[cfg(all(
            exact_pointer_capture,
            not(exact_core_no_std),
            any(exact_host_appkit, exact_pointer_events)
        ))]
        if kind == NativeEvent::PointerDown
            && self.view.sites.pointer == Some(crate::carried::PointerListeners::Capture)
        {
            if let Some(verdict) =
                slot.and_then(|_| self.captured_down(target, _hit, &args, writes))
            {
                return verdict;
            }
        }
        let session = self.session.as_ref().expect("mounted target");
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
        #[cfg(exact_layout_pan)]
        let off = matches!(kind, NativeEvent::Pan | NativeEvent::PanRelease)
            && slot.is_some_and(|id| {
                let reader = session.reader();
                reader.get(id).is_some_and(|row| pan_off(&row.properties))
            });
        #[cfg(not(exact_layout_pan))]
        let off = false;
        // The release of a refused frame ends the pan as an interruption does.
        let off = off || kind == NativeEvent::PanRelease && target.revision == submit::GONE;
        if off && kind == NativeEvent::Pan {
            return Verdict::Dropped;
        }
        let interruption = |id| match session.handler(id, EventKind::Pancancel) {
            Some(_) => (EventKind::Pancancel, Vec::new()),
            None => (EventKind::Panrelease, vec![Value::Number(0.); 2]),
        };
        #[cfg(exact_canvas_pans)]
        if let Some(id) = self.finishing_pan(target, kind) {
            self.receiver.pan = None;
            let (event, values) = if slot.is_some() && !off && event_kind != EventKind::Pancancel {
                (event_kind, args)
            } else {
                interruption(id)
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
        // The lift came before the host learned that the pan is off.
        let (event_kind, args) = if off {
            interruption(id)
        } else {
            (event_kind, args)
        };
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

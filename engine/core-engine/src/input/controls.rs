use super::*;
use exact_core::{scene_delta::Properties, SlotId};
use exact_core_plan::vocab::PropId;

fn control_event(value: &Value, checked: bool) -> Value {
    exact_core_plan::input_record(value, checked, [0, 0], "none", "", None, false)
}

#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
fn own_value(props: &Properties) -> Value {
    use exact_core::scene_delta::StringProperty;
    // An explicit empty value stays empty. Only an omitted value defaults to "on".
    props
        .string(StringProperty::Value)
        .map_or_else(|| Value::str("on"), |text| text.with_str(Value::str))
}

#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
fn toggle_event(props: &Properties, checked: bool) -> Value {
    control_event(&own_value(props), checked)
}

#[cfg(not(exact_core_product))]
pub(super) const RANGE_TAKES: &str = "a range takes a finite number";

/// Whether the control already shows this value, so choosing it again reports nothing.
/// A control without an authored value keeps none here and always reports.
#[cfg(not(exact_core_product))]
fn shows(kind: Kind, props: &Properties, payload: &Value) -> bool {
    use exact_core::scene_delta::StringProperty;
    let checked = || props.flag(PropId::Checked as u16);
    match kind {
        Kind::Radio => checked() == Some(true),
        Kind::Checkbox | Kind::Switch => checked().map(Value::Bool).as_ref() == Some(payload),
        Kind::Select => props
            .string(StringProperty::Value)
            .zip(payload.as_str())
            .is_some_and(|(value, text)| value == text),
        Kind::Range | Kind::Stepper => props.string(StringProperty::Value).is_some_and(|text| {
            let (min, max, step) = crate::carried::range_bounds_from_props(props);
            let shown = text.with_str(|s| crate::carried::shown_range_value(min, max, step, s));
            Value::Number(shown) == *payload
        }),
        Kind::Date | Kind::Time | Kind::DateTimeLocal => {
            let units = |text: &str| time_units(kind, text);
            // A picker shows a value it cannot read as empty.
            props
                .string(StringProperty::Value)
                .is_some_and(|text| text.with_str(units) == payload.as_str().and_then(units))
        }
        _ => false,
    }
}

#[cfg(any(
    not(exact_core_product),
    exact_native,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn control_args(
    node_kind: Option<Kind>,
    value: &str,
    plan: &exact_plan::Plan,
    properties: impl FnOnce() -> Option<Properties>,
) -> Result<(Value, Value), Verdict> {
    Ok(match node_kind {
        Some(Kind::Checkbox | Kind::Switch) => {
            let value = value.trim();
            let checked = value == "1"
                || value.eq_ignore_ascii_case("true")
                || value.eq_ignore_ascii_case("on");
            (
                Value::Bool(checked),
                toggle_event(&properties().ok_or(Verdict::CommitRefused)?, checked),
            )
        }
        #[cfg(any(
            not(exact_core_product),
            exact_file_input,
            all(feature = "form-controls", not(exact_core_no_std))
        ))]
        Some(Kind::File) => {
            // The open picker holds the count. The input can turn single before the files arrive.
            let files = picked_files(value, true, exact_core_plan::relative_paths(plan))
                .ok_or(Verdict::CommitRefused)?;
            (files, control_event(&Value::str(""), false))
        }
        #[cfg(any(not(exact_core_product), exact_multiple_dates))]
        Some(Kind::Date) => {
            let props = properties();
            let days = props.as_ref().is_some_and(multiple_dates);
            let payload = if days {
                if !valid_settled_text(Kind::Date, value, props.as_ref()) {
                    return Err(Verdict::Dropped);
                }
                day_list(value)
            } else {
                Value::str(value)
            };
            (payload, control_event(&Value::str(value), false))
        }
        Some(Kind::Range | Kind::Stepper) => {
            let parsed = value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(Verdict::CommitRefused)?;
            let sanitized = if let Some(row) = properties() {
                let (min, max, step) = crate::carried::range_bounds_from_props(&row);
                let value = crate::carried::sanitize_range_value(min, max, step, parsed);
                #[cfg(all(exact_native, exact_slider_limits))]
                let value = match crate::carried::slider_limits(&row) {
                    Some((low, high)) if low > high => return Err(Verdict::Dropped),
                    Some((low, high)) => value.clamp(low, high),
                    None => value,
                };
                value
            } else {
                parsed
            };
            let sanitized = if sanitized == 0.0 { 0.0 } else { sanitized };
            let text = Value::str(&format!("{sanitized}"));
            (Value::Number(sanitized), control_event(&text, false))
        }
        _ => {
            let text = Value::str(value);
            let record = control_event(&text, node_kind == Some(Kind::Radio));
            (text, record)
        }
    })
}

/// Keep provider URLs and system errors private.
#[cfg(any(
    not(exact_core_product),
    exact_file_error,
    all(exact_host_appkit, exact_mac_file_drops),
    all(feature = "form-controls", not(exact_core_no_std))
))]
#[cfg_attr(not(feature = "form-controls"), allow(dead_code))]
pub(crate) const COPY_FAILED: &str = "copy-failed";

/// A folder holds too many matching files.
#[cfg(any(
    all(feature = "form-controls", not(exact_core_no_std)),
    all(
        exact_native,
        any(not(exact_core_product), all(exact_file_folders, exact_file_error))
    )
))]
pub const TOO_MANY_FILES: &str = "too-many-files";

/// The failure that a host reports in place of files, whose list has a NUL.
#[cfg(any(
    all(feature = "form-controls", not(exact_core_no_std)),
    all(
        exact_native,
        any(not(exact_core_product), all(exact_file_folders, exact_file_error))
    )
))]
pub(crate) fn import_failure(wire: &str) -> Option<&'static str> {
    match wire {
        "" => Some(COPY_FAILED),
        TOO_MANY_FILES => Some(TOO_MANY_FILES),
        _ => None,
    }
}

// Import URLs stay on the device. Each selected file contributes four UTF-8
// fields. A filename can include newlines but never a NUL. Picked fields
// follow contract/types/src/selection.rs, including absent media metrics. The name of a file from
// a chosen folder is its path from that folder, and `relative` says whether the record keeps it.
#[cfg(any(
    not(exact_core_product),
    exact_file_input,
    feature = "form-controls",
    all(
        exact_native,
        any(exact_paste, exact_mac_file_drops, exact_android_file_drops)
    )
))]
pub(crate) fn picked_files(wire: &str, multiple: bool, relative: bool) -> Option<Value> {
    // A folder with nothing that the input takes.
    if relative && wire == "\0" {
        return Some(Value::list(Vec::new()));
    }
    let mut fields = wire.split('\0');
    let mut files = Vec::new();
    while let Some(path) = fields.next() {
        let whole = fields.next()?;
        let folder = whole.contains('/');
        let name = whole.rsplit('/').next()?;
        let mime = fields.next()?;
        let size = fields.next()?.parse::<u64>().ok()?;
        if !picked_path(path)
            || name.is_empty()
            || folder && (!relative || !plain_segments(whole))
            || mime.is_empty()
            || size > (1 << 53) - 1
            || (!multiple && !files.is_empty())
        {
            return None;
        }
        let mut record = vec![
            Value::str(path),
            Value::str(name),
            Value::str(mime),
            Value::Number(size as f64),
            Value::Option(None),
            Value::Option(None),
            Value::Option(None),
        ];
        if relative {
            record.push(Value::str(if folder { whole } else { "" }));
        }
        files.push(Value::record(record));
    }
    Some(Value::list(files))
}

#[cfg(any(
    not(exact_core_product),
    exact_file_input,
    feature = "form-controls",
    all(
        exact_native,
        any(exact_paste, exact_mac_file_drops, exact_android_file_drops)
    )
))]
fn picked_path(path: &str) -> bool {
    path.strip_prefix("app:/tmp/picked/")
        .is_some_and(plain_segments)
}

#[cfg(any(
    not(exact_core_product),
    exact_file_input,
    feature = "form-controls",
    all(
        exact_native,
        any(exact_paste, exact_mac_file_drops, exact_android_file_drops)
    )
))]
fn plain_segments(path: &str) -> bool {
    !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

/// Picked fields are nonempty. An empty path ends the list before HTML and text,
/// either of which may contain NULs.
#[cfg(any(test, all(exact_native, exact_paste)))]
fn paste_parts(wire: &str, relative: bool) -> Option<(Value, &str)> {
    if let Some(text) = wire.strip_prefix('\0') {
        return Some((Value::list(vec![]), text));
    }
    let (files, text) = wire.split_once("\0\0")?;
    Some((picked_files(files, true, relative)?, text))
}

/// Ordinary pastes carry file records, then `bytes` of HTML, then plain text.
/// A private copy carries the provider's generation in place of the HTML length.
/// Generations are at least 2^52, beyond the size of a paste.
#[cfg(any(test, all(exact_native, exact_paste)))]
pub(super) fn clipboard_event(
    wire: &str,
    bytes: u64,
    html: bool,
    generation: Option<u64>,
    relative: bool,
) -> Option<Value> {
    #[cfg(any(test, exact_paste_items))]
    if generation == Some(bytes) {
        return copied_items(wire, html);
    }
    let (files, body) = paste_parts(wire, relative)?;
    let (fragment, text) = body.split_at_checked(usize::try_from(bytes).ok()?)?;
    let mut fields = vec![Value::str(text), files];
    if generation.is_some() {
        fields.push(Value::list(vec![]));
    }
    if html {
        fields.push(match fragment {
            "" => Value::NONE,
            html => Value::some(Value::str(html)),
        });
    }
    Some(Value::record(fields))
}

/// Byte lengths keep NULs, punctuation and line breaks inside each value.
#[cfg(any(test, all(exact_native, exact_paste_items)))]
fn copied_items(mut wire: &str, html: bool) -> Option<Value> {
    let mut text = String::new();
    let mut items = Vec::new();
    let mut remaining = 1usize << 20;
    while !wire.is_empty() {
        if items.len() == 256 {
            return None;
        }
        let mut next = || {
            let (length, body) = wire.split_once(':')?;
            let bytes = length.parse().ok()?;
            remaining = remaining.checked_sub(bytes)?;
            let (value, rest) = body.split_at_checked(bytes)?;
            wire = rest;
            Some(value)
        };
        let (plain, kind, data) = (next()?, next()?, next()?);
        if plain.trim().is_empty() || !kind.starts_with("x-exact/") {
            return None;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(plain);
        // Contract imports package records in declaration key order.
        items.push(Value::record(vec![
            Value::str(data),
            Value::str(plain),
            Value::str(kind),
        ]));
    }
    if items.is_empty() {
        return None;
    }
    let mut fields = vec![Value::str(&text), Value::list(vec![]), Value::list(items)];
    if html {
        fields.push(Value::NONE);
    }
    Some(Value::record(fields))
}

/// Whether a whole typed value is one choice of this control, as if a person had made it.
#[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
pub(super) fn settles_text(kind: Kind) -> bool {
    matches!(kind, Kind::Date | Kind::Time | Kind::DateTimeLocal)
        || (exact_core_plan::COLOR_WELLS && kind == Kind::Color)
}

#[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
pub(crate) fn color_alpha(properties: &Properties) -> bool {
    properties.carried().is_some_and(|set| {
        crate::carried::column_text(set.as_ref(), PropId::Alpha)
            .is_some_and(|v| v.with_str(|text| text == "true"))
    })
}

/// Native colour events carry lowercase sRGB bytes, including opacity only by request.
#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    exact_color_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn simple_color(text: &str, alpha: bool) -> bool {
    text.strip_prefix('#').is_some_and(|hex| {
        hex.len() == (if alpha { 8 } else { 6 })
            && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

#[cfg(any(not(exact_core_product), exact_multiple_dates))]
fn multiple_dates(props: &Properties) -> bool {
    props.flag(PropId::Multiple as u16) == Some(true)
}

#[cfg(any(not(exact_core_product), exact_multiple_dates))]
fn day_list(text: &str) -> Value {
    Value::list(text.split_terminator(',').map(Value::str).collect())
}

#[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
fn valid_settled_text(kind: Kind, text: &str, properties: Option<&Properties>) -> bool {
    if exact_core_plan::COLOR_WELLS && kind == Kind::Color {
        return simple_color(text, properties.is_some_and(color_alpha));
    }
    #[cfg(any(not(exact_core_product), exact_date_input))]
    return {
        let carried = properties.and_then(|p| p.carried());
        let accepts =
            |day: &str| accepts_time(kind, day, |id| limit(kind, carried.as_deref()?, id));
        #[cfg(any(not(exact_core_product), exact_multiple_dates))]
        if kind == Kind::Date && properties.is_some_and(multiple_dates) && !text.is_empty() {
            let mut previous = "";
            return text.split(',').all(|day| {
                let valid = day > previous && accepts(day);
                previous = day;
                valid
            });
        }
        accepts(text)
    };
    #[cfg(not(any(not(exact_core_product), exact_date_input)))]
    {
        let _ = properties;
        false
    }
}

/// A picker limit in days for dates or minutes for times.
#[cfg(any(not(exact_core_product), exact_date_input))]
pub(crate) fn limit(
    kind: Kind,
    set: &dyn exact_core::scene_delta::columns::Set,
    id: PropId,
) -> Option<i64> {
    let text = crate::carried::column_text(set, id)?;
    text.with_str(|text| match id {
        PropId::Step => {
            let supported = cfg!(exact_native)
                || cfg!(feature = "form-controls") && matches!(kind, Kind::Date | Kind::Time);
            supported.then(|| step_units(kind, text)).flatten()
        }
        _ => time_units(kind, text),
    })
}

/// The days between the dates that a `step` allows, or the minutes between the times. `None`
/// allows each one.
#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn step_units(kind: Kind, text: &str) -> Option<i64> {
    let step = text.parse::<u32>().ok()?;
    if kind == Kind::Date {
        return (step > 1).then_some(step.into());
    }
    // A time has no step above one day.
    if kind == Kind::Time && step > 86_400 {
        return None;
    }
    // The whole minutes among steps of 90 seconds are 3 minutes apart.
    let shared = (1..=60).rev().find(|n| step % n == 0 && 60 % n == 0)?;
    // A scene row holds the step as a float, which is exact up to 2^24.
    (step > shared).then(|| i64::from(step / shared).min(1 << 24))
}

/// Minutes in a day.
#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
const DAY: i64 = 1440;

/// A date as days since 1970-01-01, a time as minutes since midnight, and a local date and time
/// as minutes since 1970-01-01T00:00.
#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn time_units(kind: Kind, value: &str) -> Option<i64> {
    match kind {
        Kind::Date => exact_stdlib::time::iso_day(value),
        Kind::Time => exact_core_plan::clock_minutes(value).map(i64::from),
        Kind::DateTimeLocal => {
            let (day, time) = value.split_once('T')?;
            let minutes = exact_core_plan::clock_minutes(time)?;
            Some(exact_stdlib::time::iso_day(day)? * DAY + i64::from(minutes))
        }
        _ => None,
    }
}

#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn accepts_time(kind: Kind, text: &str, bound: impl Fn(PropId) -> Option<i64>) -> bool {
    use PropId::{Max, Min, Step};
    if text.is_empty() {
        return true;
    }
    let Some(value) = time_units(kind, text) else {
        return false;
    };
    let (min, max) = (bound(Min), bound(Max));
    // Steps count from `min`, or from midnight.
    if bound(Step).is_some_and(|step| (value - min.unwrap_or(0)) % step != 0) {
        return false;
    }
    match (min, max) {
        // Only a wall time can wrap through midnight.
        (Some(lo), Some(hi)) if lo > hi => value >= lo || kind == Kind::Time && value <= hi,
        (min, max) => min.is_none_or(|lo| value >= lo) && max.is_none_or(|hi| value <= hi),
    }
}

/// The bounds of a date or time control and its step in days or minutes as a scene row, whose floats
/// count days exactly but not the minutes since 1970. A local date and time puts its minute of
/// the day into the flags.
#[cfg(all(exact_native, any(not(exact_core_product), exact_date_input)))]
pub(crate) fn bounds_row(
    node: u32,
    kind: Kind,
    bound: impl Fn(PropId) -> Option<i64>,
) -> Option<exact_scene::FormControl> {
    let mut row = exact_scene::FormControl::new(node, 0, 0., 0., 0., 0.);
    for (id, flag, minutes) in BOUNDS {
        let Some(mut units) = bound(id) else {
            continue;
        };
        if kind == Kind::DateTimeLocal {
            row.flags |= (units.rem_euclid(DAY) as u32) << minutes;
            units = units.div_euclid(DAY);
        }
        row.flags |= 1 << flag;
        *(if id == PropId::Min {
            &mut row.min
        } else {
            &mut row.max
        }) = units as f32;
    }
    row.step = bound(PropId::Step).unwrap_or(0) as f32;
    (row.flags != 0 || row.step != 0.).then_some(row)
}

/// Each bound's flag, and the first of the eleven flag bits that hold its minute of the day.
#[cfg(all(exact_native, any(not(exact_core_product), exact_date_input)))]
const BOUNDS: [(PropId, u32, u32); 2] = [(PropId::Min, 3, 10), (PropId::Max, 4, 21)];

/// The inverse of [`bounds_row`].
#[cfg(all(exact_native, any(not(exact_core_product), exact_date_input)))]
fn read_bound(kind: Kind, row: &exact_scene::FormControl, id: PropId) -> Option<i64> {
    if id == PropId::Step {
        return (row.step != 0.).then_some(row.step as i64);
    }
    let (_, flag, minutes) = BOUNDS.into_iter().find(|bound| bound.0 == id)?;
    let units = (if id == PropId::Min { row.min } else { row.max }) as i64;
    (row.flags & (1 << flag) != 0).then(|| {
        if kind == Kind::DateTimeLocal {
            units * DAY + i64::from(row.flags >> minutes & 0x7ff)
        } else {
            units
        }
    })
}

/// Whether `showModal(id)` can open the element.
#[cfg(exact_dynamic_host)]
pub(crate) fn is_dialog(props: &Properties) -> bool {
    use exact_core::scene_delta::StringProperty::{RoleTokens, SemanticTag};
    exact_core::DialogTarget::Modal.accepts(
        props.string(SemanticTag).is_some_and(|v| v == "dialog"),
        props
            .string(RoleTokens)
            .is_some_and(|v| v.with_str(exact_core_plan::native_tables::is_alertdialog_role)),
        props
            .carried()
            .is_some_and(|set| set.get(PropId::Popover as u16).is_some()),
    )
}

#[cfg(any(exact_native, not(exact_core_product), exact_date_input))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    crate::CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    #[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
    fn control_events(&self, id: SlotId, commit: bool) -> (bool, bool) {
        use EventKind::{Change, Input};
        let session = self.session.as_ref().expect("mounted target");
        let listens = |kind| session.handler(id, kind).is_some();
        (listens(Input), commit && listens(Change))
    }

    /// Deliver `input` then `change` in one turn, preserving an accepted `input` commit if a
    /// trailing `change` refuses (so checkpoint reopen stays aligned with committed writes).
    #[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
    fn deliver_input_then_change(
        &mut self,
        id: SlotId,
        events: (bool, bool),
        still_valid: impl FnOnce(&Self, &Properties) -> bool,
        payload: Value,
        record: Value,
        writes: &mut Vec<Write>,
        #[cfg(exact_engine_development)] change_handler: Option<&mut Option<String>>,
    ) -> Verdict {
        use EventKind::{Change, Input};
        let (has_input, has_change) = events;
        let args = [payload, record];
        if !has_input && has_change {
            return self.deliver_action_args(id, Change, &args, writes);
        }
        #[cfg(all(feature = "form-controls", exact_dynamic_host, not(exact_native)))]
        let modal = self
            .session
            .as_ref()
            .and_then(|s| s.open_modals()?.last())
            .cloned();
        let verdict = self.deliver_action_args(id, Input, &args, writes);
        if verdict != Verdict::Accepted || !has_change {
            return verdict;
        }
        let change = self.session.as_ref().and_then(|session| {
            let reader = session.reader();
            let row = reader.get(id)?;
            #[cfg(all(feature = "form-controls", exact_dynamic_host, not(exact_native)))]
            if self.view.status.routed()
                || modal.as_ref() != session.open_modals().and_then(|m| m.last())
            {
                return None;
            }
            if self.slot_inert(&reader, id)
                || self.view.slot_disabled(&reader, id)
                || !still_valid(self, &row.properties)
            {
                return None;
            }
            session.handler(id, Change)
        });
        if let Some(_action) = change {
            let refused_before = self.log.refused.len();
            if self.deliver_action_args(id, Change, &args, writes) != Verdict::Accepted {
                self.log.refused.truncate(refused_before);
            } else {
                #[cfg(exact_engine_development)]
                if let Some(handler) = change_handler {
                    *handler = Some(self.plan.str(self.plan.action(_action).name).into());
                }
            }
        }
        Verdict::Accepted
    }

    #[cfg(all(exact_dynamic_host, not(exact_native)))]
    pub(super) fn dispatch_field(
        &mut self,
        node: u32,
        action: &exact_engine_api::FieldAction,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        #[cfg(feature = "contact-input")]
        if let exact_engine_api::FieldAction::Contact(contact) = action {
            return match self.contact_event(node, contact) {
                Some((id, kind, record)) => self.deliver_action_args(id, kind, &[record], writes),
                None => Verdict::Dropped,
            };
        }
        #[cfg(feature = "contact-input")]
        if let exact_engine_api::FieldAction::Select(selection) = action {
            return match self.selection_event(node, selection) {
                Some((id, kind, record)) => self.deliver_action_args(id, kind, &[record], writes),
                None => Verdict::Dropped,
            };
        }
        let session = self.session.as_ref().expect("mounted target");
        let reader = session.reader();
        let Some(id) = reader.resolve(node) else {
            return Verdict::Dropped;
        };
        #[cfg(feature = "intersections")]
        if let exact_engine_api::FieldAction::Intersect { inside, ratio } = *action {
            let kind = exact_plan::EventKind::Intersect;
            if session.handler(id, kind).is_none() {
                return Verdict::Dropped;
            }
            let entry = crate::intersections::entry(inside, ratio);
            drop(reader);
            return self.deliver_action_args(id, kind, &[entry], writes);
        }
        #[cfg(feature = "intersections")]
        if matches!(action, exact_engine_api::FieldAction::Resize) {
            let kind = exact_plan::EventKind::Resize;
            let content = self.content_box(node);
            let Some(content) = content.filter(|_| session.handler(id, kind).is_some()) else {
                return Verdict::Dropped;
            };
            drop(reader);
            let args = crate::content_box::arguments(content);
            return self.deliver_action_args(id, kind, &args, writes);
        }
        #[cfg(feature = "intersections")]
        if matches!(action, exact_engine_api::FieldAction::Truncation) {
            let kind = exact_plan::EventKind::Truncationchange;
            let cut = self.text_is_cut(node);
            let Some(cut) = cut.filter(|_| session.handler(id, kind).is_some()) else {
                return Verdict::Dropped;
            };
            drop(reader);
            return self.deliver_action_args(id, kind, &[Value::Bool(cut)], writes);
        }
        #[cfg(feature = "popover-show")]
        if let exact_engine_api::FieldAction::Popover { open } = *action {
            let kind = exact_plan::EventKind::Toggle;
            if session.handler(id, kind).is_none() {
                return Verdict::Dropped;
            }
            drop(reader);
            let event = crate::terminal_menus::toggle_event(open);
            return self.deliver_action(id, kind, Some(event), writes);
        }
        if self.slot_inert(&reader, id) || self.view.slot_disabled(&reader, id) {
            return Verdict::Dropped;
        }
        drop(reader);
        use exact_engine_api::FieldAction::*;
        match action {
            Focus(_) | Change(_) | Blur(_) | Submit => {}
            #[cfg(feature = "pull-refresh")]
            Refresh => {
                return match self.pull_state(node).pulls {
                    true => self.deliver_action(id, EventKind::Refresh, None, writes),
                    false => Verdict::Dropped,
                }
            }
            #[cfg(feature = "contact-input")]
            Formats(selection) => {
                let kind = exact_plan::EventKind::Select;
                if session.handler(id, kind).is_none() || self.locked_field(id) {
                    return Verdict::Dropped;
                }
                let record = super::markdown_selection(selection);
                return self.deliver_action_args(id, kind, &[record], writes);
            }
            #[cfg(feature = "form-controls")]
            Hover(bounds, crossing) => {
                let kind = exact_plan::EventKind::Hover;
                if session.handler(id, kind).is_none()
                    || session
                        .core()
                        .computed_style(id)
                        .is_none_or(|style| style.interactive() == Some(false))
                {
                    return Verdict::Dropped;
                }
                let args = self.hover_args(node, *bounds, crossing.as_deref());
                return self.deliver_action_args(id, kind, &args, writes);
            }
            #[cfg(feature = "context-input")]
            ContextMenu(request) => {
                let kind = exact_plan::EventKind::Contextmenu;
                let record = self.menu_record(node, request);
                return match record.filter(|_| session.handler(id, kind).is_some()) {
                    Some(record) => self.deliver_action_args(id, kind, &[record], writes),
                    None => Verdict::Dropped,
                };
            }
            #[cfg(feature = "form-controls")]
            Dialog(input) => {
                return self.dispatch_dialog(id, input, writes, |e| e.view.status.routed())
            }
            #[cfg(feature = "form-controls")]
            _ => return self.dispatch_shown_control(node, id, action, writes),
            #[cfg(not(feature = "form-controls"))]
            _ => return Verdict::AppRefused,
        }
        let Some((Kind::Field, _)) = self.view.sites.site(session.core(), id) else {
            return Verdict::Dropped;
        };
        if let Focus(other) | Blur(other) = action {
            return self.dispatch_focus(
                id,
                matches!(action, Focus(_)),
                self.focus_other(*other, matches!(action, Focus(_))),
                writes,
                Verdict::Dropped,
            );
        }
        let kind = super::field_kind(action);
        let late = matches!(action, Change(_)) && self.locked_field(id);
        if session.handler(id, kind).is_none() || late {
            return Verdict::Dropped;
        }
        let value = match action {
            Change(text) => Some(Value::str(text)),
            _ => None,
        };
        self.deliver_action(id, kind, value, writes)
    }

    #[cfg(any(
        exact_engine_development,
        all(feature = "form-controls", exact_dynamic_host, not(exact_native))
    ))]
    pub(crate) fn dialog_target(&self, props: &Properties, dismissal: bool) -> bool {
        use exact_core::scene_delta::StringProperty::SemanticTag;
        let dialog = props.string(SemanticTag).is_some_and(|v| v == "dialog");
        dialog || dismissal && self.authored_test() && is_dialog(props)
    }

    #[cfg(any(
        exact_engine_development,
        all(feature = "form-controls", exact_dynamic_host, not(exact_native))
    ))]
    pub(crate) fn dispatch_dialog(
        &mut self,
        invoker: SlotId,
        input: &exact_engine_api::DialogInput,
        writes: &mut Vec<Write>,
        stale: impl Fn(&Self) -> bool,
    ) -> Verdict {
        use exact_core::scene_delta::StringProperty::Id;
        use EventKind::{Cancel, Close, Press};
        use Verdict::{Accepted, Dropped};
        let command = input.command.as_deref().unwrap_or("request-close");
        let show = command == "show-modal";
        if !show
            && (input.top.as_ref() != Some(&input.name)
                || !matches!(command, "request-close" | "close"))
        {
            return Dropped;
        }
        // The button and its target can be replaced independently. A command can
        // also reopen the same dialog without changing its node or revision.
        let current = |engine: &Self| {
            let s = engine.session.as_ref()?;
            let dialog = s.shown_target(&engine.view.numbers, input.dialog, input.generation)?;
            let reader = s.reader();
            let props = reader.get(dialog)?.properties;
            if stale(engine)
                || s.open_modals()?.last() != input.top.as_ref()
                || s.commands()
                    .iter()
                    .any(|(k, _)| matches!(k.as_str(), "close" | "showModal"))
                || !engine.dialog_target(&props, input.command.is_none())
                || !props.string(Id).is_some_and(|v| v == input.name.as_str())
                || engine.slot_inert(&reader, invoker)
            {
                return None;
            }
            if let Some(expected) = &input.command {
                // `disabled` applies to the button. It has no meaning on a dialog.
                if engine.view.slot_disabled(&reader, invoker) {
                    return None;
                }
                let (action, name) = crate::carried::dialog_command_of(s, invoker)?;
                if &action != expected || name != input.name {
                    return None;
                }
            } else if invoker != dialog {
                return None;
            }
            Some(dialog)
        };
        let Some(dialog) = current(self) else {
            return Dropped;
        };
        let mut committed = false;
        for (enabled, target, event) in [
            (input.command.is_some(), invoker, Press),
            (command == "request-close", dialog, Cancel),
            (!show, dialog, Close),
        ] {
            if !enabled {
                continue;
            }
            if event == Close {
                self.close_terminal_modal_silently(&input.name);
                committed = true;
            }
            let session = self.session.as_mut().unwrap();
            if session.handler(target, event).is_none() {
                continue;
            }
            session.drain_named_commands("preventDefault");
            let before = self.log.refused.len();
            let verdict = match (event, input.release) {
                #[cfg(not(any(exact_core_no_std, target_os = "android", target_os = "ios")))]
                (Press, Some(release)) if release.valid() => {
                    self.deliver_press(target, target, Some(release), writes)
                }
                (Press, Some(_)) => Verdict::AppRefused,
                _ => self.deliver_action(target, event, None, writes),
            };
            if verdict != Accepted {
                // Match two-handler controls. Refusing a later handler cannot
                // roll back the preceding write or put a dismissed dialog back.
                if !committed {
                    return verdict;
                }
                self.log.refused.truncate(before);
                return Accepted;
            }
            committed = true;
            let prevented = !self
                .session
                .as_mut()
                .unwrap()
                .drain_named_commands("preventDefault")
                .is_empty();
            if prevented || event == Close || current(self) != Some(dialog) {
                return Accepted;
            }
        }
        if show {
            // A dialog that is inert itself stays closed. The button's own handler still runs.
            let session = self.session.as_ref().unwrap();
            let row = session.reader().get(dialog);
            if row.is_some_and(|r| r.properties.flag(PropId::Inert as u16) == Some(true)) {
                return if committed { Accepted } else { Dropped };
            }
            self.show_terminal_modal(&input.name);
        }
        Accepted
    }

    #[cfg(any(
        exact_engine_development,
        all(exact_native, any(not(exact_core_product), exact_file_cancel))
    ))]
    pub(super) fn cancel_file_pick(&mut self, id: SlotId, writes: &mut Vec<Write>) -> Verdict {
        let session = self.session.as_ref().expect("mounted target");
        if session.handler(id, EventKind::Cancel).is_some() {
            self.deliver_action(id, EventKind::Cancel, None, writes)
        } else {
            Verdict::Accepted
        }
    }

    #[cfg(exact_engine_development)]
    pub(super) fn authored_pick(
        &mut self,
        node: u32,
        wire: Option<&str>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use Verdict::{Accepted, AppRefused, Dropped};
        if !self.authored_test() {
            return AppRefused;
        }
        let session = self.session.as_ref().expect("mounted target");
        let Some(id) = session.reader().resolve(node) else {
            return Dropped;
        };
        let site = self.view.sites.site(session.core(), id);
        let (Some((Kind::File, _)), Some(mount)) = (site, self.focusable_mount(id)) else {
            return Dropped;
        };
        if self.aria_disabled(&session.reader(), id) {
            return Dropped;
        }
        let props = session.reader().get(id).expect("visible mount").properties;
        if props.flag(PropId::Editable as u16) == Some(false) {
            return Dropped;
        }
        let Some(wire) = wire else {
            return self.cancel_file_pick(id, writes);
        };
        if wire.is_empty() {
            if session.handler(id, EventKind::Error).is_none() {
                return Accepted;
            }
            let reason = [Value::str(COPY_FAILED)];
            return self.deliver_action_args(id, EventKind::Error, &reason, writes);
        }
        let multiple = props.flag(PropId::Multiple as u16) == Some(true);
        let multiple = multiple || props.flag(PropId::Webkitdirectory as u16) == Some(true);
        let relative = exact_core_plan::relative_paths(&self.plan);
        let Some(files) = picked_files(wire, multiple, relative) else {
            return AppRefused;
        };
        let events = self.control_events(id, true);
        if events == (false, false) {
            return Accepted;
        }
        self.deliver_input_then_change(
            id,
            events,
            |engine, props| {
                engine.focusable_mount(id) == Some(mount)
                    && props.flag(PropId::Editable as u16) != Some(false)
            },
            files,
            control_event(&Value::str(""), false),
            writes,
            None,
        )
    }

    /// Check a displayed picker before posting to an asynchronous session.
    #[cfg(all(exact_native, any(not(exact_core_product), exact_date_input)))]
    pub fn picker_accepts(kind: Kind, text: &str, bounds: &exact_scene::FormControl) -> bool {
        matches!(kind, Kind::Date | Kind::Time | Kind::DateTimeLocal)
            && accepts_time(kind, text, |id| read_bound(kind, bounds, id))
    }

    /// The `min`, `max` and `step` of a displayed picker, in its kind's unit.
    #[cfg(all(exact_native, exact_date_input))]
    pub fn picker_bounds(kind: Kind, row: &exact_scene::FormControl) -> [Option<i64>; 3] {
        [PropId::Min, PropId::Max, PropId::Step].map(|id| read_bound(kind, row, id))
    }

    /// Deliver `Event::Text` to a date, time or colour control, matching UIKit's `input` then
    /// `change` order while enforcing canonical syntax, `min`/`max` bounds, and `readonly`.
    #[cfg(any(not(exact_core_product), exact_date_input, exact_color_input))]
    pub(super) fn dispatch_settled_text(
        &mut self,
        id: SlotId,
        kind: Kind,
        text: &str,
        writes: &mut Vec<Write>,
        #[cfg(exact_engine_development)] detail: Option<&mut Detail>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted target");
        let props = session.reader().get(id).map(|row| row.properties);
        let read_only = |p: &Properties| {
            SELECT & exact_core_plan::CARRIED != 0
                && kind != Kind::Color
                && p.flag(PropId::Editable as u16) == Some(false)
        };
        if props.as_ref().is_some_and(read_only) {
            return Verdict::Dropped;
        }
        let alpha = exact_core_plan::COLOR_WELLS
            && kind == Kind::Color
            && props.as_ref().is_some_and(color_alpha);
        let opaque;
        let text = if alpha && text.len() == 7 {
            // `#rrggbb` is opaque.
            opaque = alloc::format!("{text}ff");
            &opaque
        } else {
            text
        };
        if !valid_settled_text(kind, text, props.as_ref()) {
            // Earlier work can narrow the bounds after AppKit checks the displayed picker.
            // Drop the stale edit before calling a handler. A handler refusal stays fatal.
            #[cfg(exact_host_appkit)]
            if self.receiver.captured {
                return Verdict::Dropped;
            }
            #[cfg(exact_engine_development)]
            {
                let reason = crate::refusal::Reason::Named(match kind {
                    Kind::Date => {
                        "a date takes `YYYY-MM-DD` within its `min` and `max`, or nothing"
                    }
                    Kind::Color if alpha => {
                        "a colour with alpha takes `#rrggbbaa` or `#rrggbb` in lower case"
                    }
                    Kind::Color => "a colour takes `#rrggbb` in lower case",
                    _ => "a time takes `HH:MM` within its `min` and `max`, or nothing",
                });
                self.log.refused.push((self.recorded(), reason));
                if let Some(detail) = detail.filter(|d| d.handler.is_some()) {
                    detail.skip_action();
                }
            }
            return Verdict::CommitRefused;
        }
        let value = Value::str(text);
        let events = self.control_events(id, true);
        #[cfg(not(exact_core_product))]
        if self.hostless_input()
            && events != (false, false)
            && props.as_ref().is_some_and(|p| shows(kind, p, &value))
        {
            #[cfg(exact_engine_development)]
            if let Some(detail) = detail {
                detail.skip_action();
            }
            return Verdict::Accepted;
        }
        let record = control_event(&value, false);
        #[cfg(any(not(exact_core_product), exact_multiple_dates))]
        let value = if kind == Kind::Date && props.as_ref().is_some_and(multiple_dates) {
            day_list(text)
        } else {
            value
        };
        self.deliver_input_then_change(
            id,
            events,
            |_, props| {
                !read_only(props)
                    && (!cfg!(feature = "form-controls")
                        || valid_settled_text(kind, text, Some(props)))
            },
            value,
            record,
            writes,
            #[cfg(exact_engine_development)]
            detail.map(|d| &mut d.change_handler),
        )
    }

    #[cfg(all(feature = "form-controls", exact_dynamic_host, not(exact_native)))]
    pub(super) fn dispatch_shown_control(
        &mut self,
        node: u32,
        id: SlotId,
        action: &exact_engine_api::FieldAction,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_engine_api::FieldAction::*;
        let Some(target) = self.form_target(node) else {
            return Verdict::Dropped;
        };
        let mut picker = None;
        let (value, kinds): (String, &[_]) = match action {
            Control(edit) => match self.control_edit(node, *edit) {
                Some(value) => value,
                None => return Verdict::Dropped,
            },
            Choose(choice) if self.choice_target(node, choice) == Ok(Some(target)) => {
                (choice.value.clone(), &crate::forms::COMMITTED)
            }
            Files(wire) => {
                picker = self
                    .picker(node)
                    .filter(|p| !p.read_only && p.kind == Kind::File);
                if picker.is_none() {
                    return Verdict::Dropped;
                }
                let report = match wire.as_deref() {
                    None => Some((EventKind::Cancel, None)),
                    Some(wire) => import_failure(wire)
                        .map(|reason| (EventKind::Error, Some(Value::str(reason)))),
                };
                if let Some((kind, reason)) = report {
                    if self.session.as_ref().unwrap().handler(id, kind).is_none() {
                        return Verdict::Dropped;
                    }
                    return self.deliver_action(id, kind, reason, writes);
                }
                (wire.clone().unwrap_or_default(), &crate::forms::COMMITTED)
            }
            _ => return Verdict::Dropped,
        };
        let mut events = self.control_events(id, kinds.contains(&EventKind::Change));
        events.0 &= kinds.contains(&EventKind::Input);
        let Ok((payload, record)) = self.control_value(id, &value) else {
            return Verdict::Dropped;
        };
        if events == (false, false) {
            // A file button also owns a caption when the app has no handler.
            return if picker.is_some() {
                Verdict::Accepted
            } else {
                Verdict::Dropped
            };
        }
        self.deliver_input_then_change(
            id,
            events,
            |engine, _| {
                engine.live_native_slot(target, true) == Some(id)
                    && match action {
                        Choose(choice) => engine.choice_target(node, choice) == Ok(Some(target)),
                        Files(_) => engine.picker(node) == picker,
                        _ => true,
                    }
            },
            payload,
            record,
            writes,
            #[cfg(exact_engine_development)]
            None,
        )
    }

    /// Choose the first enabled match. After input only that option can finish the edit,
    /// even if a different option with the same value has become available.
    #[cfg(not(exact_core_product))]
    fn enabled_option(
        &self,
        id: SlotId,
        text: &str,
        original: Option<SlotId>,
    ) -> Option<(SlotId, u32)> {
        use exact_core::scene_delta::StringProperty::{SemanticTag, Value};
        let reader = self.session.as_ref()?.reader();
        let tagged = |row: &exact_core::scene_delta::TextNode, name: &str| {
            row.properties
                .string(SemanticTag)
                .is_some_and(|tag| tag == name)
        };
        // An option stands in the select or in one of its groups, which can disable it.
        let matching = |child| {
            let row = reader.get(child)?;
            let parent = row.layout?.parent?;
            let held = parent == id || {
                let group = reader.get(parent)?;
                tagged(&group, "optgroup")
                    && group.layout?.parent == Some(id)
                    && !self.view.slot_disabled(&reader, parent)
            };
            if !held || !tagged(&row, "option") {
                return None;
            }
            let matches = match row.properties.string(Value) {
                Some(value) => value == text,
                // HTML collapses ASCII whitespace only for an omitted value.
                None => row.text.with_str(|label| {
                    if text.is_empty() {
                        label.trim_ascii().is_empty()
                    } else {
                        label.split_ascii_whitespace().eq(text.split(' '))
                    }
                }),
            };
            (matches
                && !self.view.slot_disabled(&reader, child)
                && !self.slot_inert(&reader, child))
            .then_some((child, row.mount_generation))
        };
        if let Some(child) = original {
            return matching(child);
        }
        let within = |parent, find: &dyn Fn(SlotId) -> Option<(SlotId, u32)>| {
            let children = reader.child_order(parent);
            (0..children.len()).find_map(|i| find(children.get(i)?))
        };
        within(id, &|child| {
            matching(child).or_else(|| within(child, &matching))
        })
    }

    /// What a `select multiple` reports once a person has added or removed the first enabled option
    /// with this value: the values of its chosen options, in their order.
    #[cfg(not(exact_core_product))]
    fn toggled_options(&self, id: SlotId, text: &str) -> Option<Value> {
        use exact_core::scene_delta::StringProperty;
        let (toggled, _) = self.enabled_option(id, text, None)?;
        let reader = self.session.as_ref()?.reader();
        let children = |parent| {
            let order = reader.child_order(parent);
            (0..order.len()).filter_map(move |i| order.get(i))
        };
        // An option has no child, so what a child holds is a group's options.
        let options = children(id).flat_map(|child| core::iter::once(child).chain(children(child)));
        let chosen = options.filter_map(|child| {
            let row = reader.get(child)?;
            if !(row.properties.string(StringProperty::SemanticTag)).is_some_and(|t| t == "option")
            {
                return None;
            }
            let selected = row.properties.flag(PropId::Checked as u16) == Some(true);
            if selected == (child == toggled) {
                return None;
            }
            Some(match row.properties.string(StringProperty::Value) {
                Some(value) => value.with_str(Value::str),
                None => (row.text).with_str(|label| {
                    let words: Vec<_> = label.split_ascii_whitespace().collect();
                    Value::str(&words.join(" "))
                }),
            })
        });
        Some(Value::list(chosen.collect()))
    }

    #[cfg(not(any(exact_core_product, exact_engine_development)))]
    pub(crate) fn visible_mount(&self, id: SlotId) -> Option<u32> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let open = session.open_modals().unwrap_or_default();
        let shown = crate::screen::Shown::new(open);
        let row = reader.get(id)?;
        row.layout?;
        let top = open.last().map(String::as_str);
        let mut dialog = None;
        let hidden = reader.ancestor(id, |slot| {
            reader.get(slot).is_none_or(|row| {
                dialog = dialog.or_else(|| crate::screen::dialog(&row, top));
                self.hidden(&row, &shown)
            })
        });
        let active = dialog.map_or(top.is_none(), |(_, active)| active);
        (active && hidden.is_none() && !self.covers(id, row.number)).then_some(row.mount_generation)
    }

    /// A press without a press handler toggles a checkbox or selects a radio.
    /// A typed edit specifies the new value directly.
    #[cfg(not(exact_core_product))]
    pub(super) fn dispatch_hostless_control(
        &mut self,
        id: SlotId,
        edit: Option<(Kind, &str)>,
        writes: &mut Vec<Write>,
        #[cfg(exact_engine_development)] detail: Option<&mut Detail>,
    ) -> Option<Verdict> {
        if !self.hostless_input() {
            return None;
        }
        let session = self.session.as_ref()?;
        let (kind, text) = match edit {
            Some((kind, text)) => (kind, Some(text)),
            None => (self.view.sites.site(session.core(), id)?.0, None),
        };
        match kind {
            Kind::Checkbox | Kind::Switch | Kind::Radio => {}
            Kind::Select | Kind::Range | Kind::Stepper if text.is_some() => {}
            _ => return None,
        }
        let events = self.control_events(id, true);
        if events == (false, false) {
            return None;
        }
        let Some(mount) = self.visible_mount(id) else {
            return Some(Verdict::Dropped);
        };
        let props = session.reader().get(id)?.properties;
        let parse = |text| control_args(Some(kind), text, &self.plan, || Some(props.clone()));
        let mut option = None;
        let (args, takes) = match kind {
            Kind::Checkbox | Kind::Switch => (
                match text {
                    Some(text) => ["true", "false", "on", "off", "1", "0"]
                        .iter()
                        .any(|word| text.trim().eq_ignore_ascii_case(word))
                        .then(|| parse(text).ok())
                        .flatten(),
                    None => {
                        let next = SELECT & exact_core_plan::CARRIED == 0
                            || props.flag(PropId::Checked as u16) != Some(true);
                        Some((Value::Bool(next), toggle_event(&props, next)))
                    }
                },
                "a checkbox or switch takes `true` or `false`",
            ),
            Kind::Radio => {
                let value = own_value(&props);
                (
                    text.is_none_or(|t| value.as_str() == Some(t))
                        .then(|| (value.clone(), control_event(&value, true))),
                    "a radio takes its own `value`, or `on` without one",
                )
            }
            Kind::Select if props.flag(PropId::Multiple as u16) == Some(true) => (
                self.toggled_options(id, text?)
                    .map(|values| (values, control_event(&Value::str(""), false))),
                "a `select multiple` takes the value of an enabled `option`, which it adds or removes",
            ),
            Kind::Select => {
                let text = text?;
                option = self
                    .enabled_option(id, text, None)
                    .map(|chosen| (chosen, text));
                (
                    option.and_then(|_| parse(text).ok()),
                    "a `select` takes the value of an enabled `option`",
                )
            }
            Kind::Range | Kind::Stepper => match parse(text?) { Err(Verdict::Dropped) => return Some(Verdict::Dropped), args => (args.ok(), RANGE_TAKES), },
            _ => return None,
        };
        let Some((payload, record)) = args else {
            let reason = crate::refusal::Reason::Named(takes);
            self.log.refused.push((self.recorded(), reason));
            #[cfg(exact_engine_development)]
            if let Some(detail) = detail {
                detail.skip_action();
            }
            return Some(Verdict::CommitRefused);
        };
        if shows(kind, &props, &payload) {
            #[cfg(exact_engine_development)]
            if let Some(detail) = detail {
                detail.skip_action();
            }
            return Some(Verdict::Accepted);
        }
        Some(self.deliver_input_then_change(
            id,
            events,
            |engine, _| {
                if engine.visible_mount(id) != Some(mount) {
                    return false;
                }
                option.is_none_or(|(chosen, text)| {
                    engine.enabled_option(id, text, Some(chosen.0)) == Some(chosen)
                })
            },
            payload,
            record,
            writes,
            #[cfg(exact_engine_development)]
            detail.map(|d| &mut d.change_handler),
        ))
    }
}

#[cfg(all(test, any(not(exact_core_product), exact_file_input)))]
#[test]
fn file_picker_rejects_incomplete_or_unexpected_selections() {
    let file = "app:/tmp/picked/key/0\0fruit.png\0image/png\x0012";
    assert!(picked_files(file, false, false).is_some());
    for wire in [
        "",
        "tmp\0a\0b",
        "app:/tmp/picked/../0\0n\0m\x000",
        "file:///tmp/a\0n\0m\x000",
    ] {
        assert!(picked_files(wire, true, true).is_none());
    }
    assert!(picked_files(&format!("{file}\0{file}"), false, false).is_none());
}

#[test]
fn a_paste_carries_its_text_and_only_the_files_the_host_copied() {
    use exact_plan::Value;
    let a = "app:/tmp/picked/key/0/a b.txt\0a b.txt\0text/plain\x001";
    let b = "app:/tmp/picked/key/1/c.png\0c.png\0image/png\x002";
    let files = format!("{a}\0{b}");
    assert_eq!(
        clipboard_event(&format!("{files}\0\0one\0two"), 0, false, None, false),
        Some(Value::record(vec![
            Value::str("one\0two"),
            picked_files(&files, true, false).unwrap()
        ]))
    );
    for refused in [
        "text",
        "app:/tmp/other\0",
        "app:/tmp/picked/key/0/a.txt\0\0text",
        "app:/tmp/picked/../bad\0bad\0text/plain\x001\0\0",
        "app:/tmp/picked/../a\0",
        "/etc/passwd\0",
    ] {
        assert_eq!(
            clipboard_event(refused, 0, false, None, false),
            None,
            "{refused}"
        );
        assert_eq!(
            clipboard_event(refused, 0, true, None, false),
            None,
            "{refused}"
        );
    }
    let html = |wire: &str, bytes, field| {
        clipboard_event(wire, bytes, field, None, false).map(|event| match event {
            Value::Record(fields) => fields.to_vec(),
            other => panic!("{other:?}"),
        })
    };
    let wire = format!("{a}\0\0<b>日本</b>日本");
    let (text, files) = (Value::str("日本"), picked_files(a, true, false).unwrap());
    let fragment = Value::some(Value::str("<b>日本</b>"));
    assert_eq!(
        html(&wire, 13, true),
        Some(vec![text.clone(), files.clone(), fragment])
    );
    assert_eq!(html(&wire, 13, false), Some(vec![text, files]));
    assert_eq!(
        html("\0plain", 0, true),
        Some(vec![Value::str("plain"), Value::list(vec![]), Value::NONE])
    );
    // A length inside a character, past the end or past the machine's range.
    for bytes in [4, 99, u64::MAX] {
        assert_eq!(html(&wire, bytes, true), None, "{bytes}");
    }
}

#[test]
fn a_private_paste_is_length_delimited_and_opt_in() {
    let wire = "2:é9:x-exact/a4:a:\0b1:B9:x-exact/b0:";
    let item = |text, kind, data| {
        Value::record(vec![Value::str(data), Value::str(text), Value::str(kind)])
    };
    assert_eq!(
        clipboard_event(wire, 1 << 52, true, Some(1 << 52), false),
        Some(Value::record(vec![
            Value::str("é\nB"),
            Value::list(vec![]),
            Value::list(vec![
                item("é", "x-exact/a", "a:\0b"),
                item("B", "x-exact/b", "")
            ]),
            Value::NONE
        ]))
    );
    assert!(clipboard_event(wire, 1 << 52, true, None, false).is_none());
    assert!(clipboard_event(wire, 1 << 52, true, Some((1 << 52) + 1), false).is_none());
    for invalid in [
        "",
        "1:é9:x-exact/a0:",
        "1:A9:x-exact/a2:a",
        &wire.repeat(129),
    ] {
        assert!(clipboard_event(invalid, 1 << 52, false, Some(1 << 52), false).is_none());
    }
    assert_eq!(
        clipboard_event("\0external", 0, false, Some(1 << 52), false),
        Some(Value::record(vec![
            Value::str("external"),
            Value::list(vec![]),
            Value::list(vec![])
        ]))
    );
}

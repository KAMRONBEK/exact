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
        Kind::Range => props.string(StringProperty::Value).is_some_and(|text| {
            let (min, max, step) = crate::carried::range_bounds_from_props(props);
            let shown = text.with_str(|s| crate::carried::shown_range_value(min, max, step, s));
            Value::Number(shown) == *payload
        }),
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
    properties: impl FnOnce() -> Option<Properties>,
) -> Option<(Value, Value)> {
    Some(match node_kind {
        Some(Kind::Checkbox | Kind::Switch) => {
            let value = value.trim();
            let checked = value == "1"
                || value.eq_ignore_ascii_case("true")
                || value.eq_ignore_ascii_case("on");
            (Value::Bool(checked), toggle_event(&properties()?, checked))
        }
        #[cfg(any(
            not(exact_core_product),
            exact_file_input,
            all(feature = "form-controls", not(exact_core_no_std))
        ))]
        Some(Kind::File) => {
            // UIKit's open picker holds the count. The input can turn single before the files
            // arrive. The desktop entries compare the count with the input themselves.
            let files = picked_files(value, true)?;
            (files, control_event(&Value::str(""), false))
        }
        Some(Kind::Range) => {
            let parsed = value.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
            let sanitized = properties()
                .map(|row| {
                    let (min, max, step) = crate::carried::range_bounds_from_props(&row);
                    crate::carried::sanitize_range_value(min, max, step, parsed)
                })
                .unwrap_or(parsed);
            let sanitized = if sanitized == 0.0 { 0.0 } else { sanitized };
            let text = Value::str(&format!("{sanitized}"));
            (Value::Number(sanitized), control_event(&text, false))
        }
        _ => {
            let text = Value::str(value);
            let record = control_event(&text, false);
            (text, record)
        }
    })
}

// Import URLs stay on the device. Each selected file contributes four UTF-8
// fields. A filename can include newlines but never a NUL. Picked fields
// follow contract/types/src/selection.rs, including absent media metrics.
#[cfg(any(not(exact_core_product), exact_file_input, feature = "form-controls"))]
fn picked_files(wire: &str, multiple: bool) -> Option<exact_plan::Value> {
    let mut fields = wire.split('\0');
    let mut files = Vec::new();
    while let Some(path) = fields.next() {
        let name = fields.next()?;
        let mime = fields.next()?;
        let size = fields.next()?.parse::<u64>().ok()?;
        if !picked_path(path)
            || name.is_empty()
            || name.contains('/')
            || mime.is_empty()
            || size > (1 << 53) - 1
            || (!multiple && !files.is_empty())
        {
            return None;
        }
        files.push(Value::record(vec![
            Value::str(path),
            Value::str(name),
            Value::str(mime),
            Value::Number(size as f64),
            Value::Option(None),
            Value::Option(None),
            Value::Option(None),
        ]));
    }
    Some(Value::list(files))
}

#[cfg(any(
    not(exact_core_product),
    exact_file_input,
    feature = "form-controls",
    all(exact_native, exact_mac_paste)
))]
fn picked_path(path: &str) -> bool {
    path.strip_prefix("app:/tmp/picked/")
        .is_some_and(|tail| !tail.split('/').any(|part| matches!(part, "" | "." | "..")))
}

/// A host sends the copied files, one path a line, then a NUL and the pasted text.
#[cfg(any(test, all(exact_native, exact_mac_paste)))]
pub(super) fn clipboard_event(wire: &str) -> Option<exact_plan::Value> {
    use exact_plan::Value;
    let (paths, text) = wire.split_once('\0')?;
    let paths: Vec<_> = paths.lines().collect();
    paths.iter().all(|path| picked_path(path)).then(|| {
        Value::record(vec![
            Value::str(text),
            Value::list(paths.into_iter().map(Value::str).collect()),
        ])
    })
}

/// The host sends `bytes` of HTML before the text. A plan whose handlers do not read it has no
/// field for it.
#[cfg(any(test, all(exact_native, exact_mac_paste_html)))]
pub(super) fn clipboard_html_event(
    wire: &str,
    bytes: u64,
    field: bool,
) -> Option<exact_plan::Value> {
    use exact_plan::Value;
    let at = wire.find('\0')? + 1;
    let end = at.checked_add(usize::try_from(bytes).ok()?)?;
    let html = wire.get(at..end)?;
    let event = clipboard_event(&[&wire[..at], &wire[end..]].concat())?;
    let Value::Record(fields) = &event else {
        return None;
    };
    if !field {
        return Some(event);
    }
    let html = match html {
        "" => Value::NONE,
        html => Value::some(Value::str(html)),
    };
    Some(Value::record(
        fields.iter().cloned().chain([html]).collect(),
    ))
}

#[cfg(any(not(exact_core_product), exact_date_input))]
fn valid_date_or_time(kind: Kind, text: &str, properties: Option<&Properties>) -> bool {
    use exact_core::scene_delta::columns::Value as ColumnValue;
    let carried = properties.and_then(|p| p.carried());
    accepts_time(kind, text, |id| {
        let ColumnValue::Str(s) = carried.as_ref()?.get(id as u16)? else {
            return None;
        };
        s.with_str(|value| time_units(kind, value))
    })
}

#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn time_units(kind: Kind, value: &str) -> Option<i64> {
    match kind {
        Kind::Date => exact_stdlib::time::iso_day(value),
        Kind::Time => exact_core_plan::clock_minutes(value).map(i64::from),
        _ => None,
    }
}

#[cfg(any(
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(crate) fn accepts_time(kind: Kind, text: &str, bound: impl Fn(PropId) -> Option<i64>) -> bool {
    use PropId::{Max, Min};
    if text.is_empty() {
        return true;
    }
    let Some(value) = time_units(kind, text) else {
        return false;
    };
    match (bound(Min), bound(Max)) {
        // Only a wall time can wrap through midnight.
        (Some(lo), Some(hi)) if lo > hi => value >= lo || kind == Kind::Time && value <= hi,
        (min, max) => min.is_none_or(|lo| value >= lo) && max.is_none_or(|hi| value <= hi),
    }
}

#[cfg(any(exact_native, not(exact_core_product), exact_date_input))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    crate::CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: crate::DataPath,
{
    #[cfg(any(not(exact_core_product), exact_date_input))]
    fn control_events(&self, id: SlotId, commit: bool) -> (bool, bool) {
        use EventKind::{Change, Input};
        let session = self.session.as_ref().expect("mounted target");
        let listens = |kind| session.handler(id, kind).is_some();
        (listens(Input), commit && listens(Change))
    }

    /// Deliver `input` then `change` in one turn, preserving an accepted `input` commit if a
    /// trailing `change` refuses (so checkpoint reopen stays aligned with committed writes).
    #[cfg(any(not(exact_core_product), exact_date_input))]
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
            if self.view.slot_inert(&reader, id)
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
        let session = self.session.as_ref().expect("mounted target");
        let reader = session.reader();
        let Some(id) = reader.resolve(node) else {
            return Verdict::Dropped;
        };
        if self.view.slot_inert(&reader, id) || self.view.slot_disabled(&reader, id) {
            return Verdict::Dropped;
        }
        drop(reader);
        use exact_engine_api::FieldAction::*;
        match action {
            Focus | Change(_) | Blur | Submit => {}
            #[cfg(feature = "form-controls")]
            Hover(entered) => {
                let kind = exact_plan::EventKind::Hover;
                if session.handler(id, kind).is_none()
                    || session
                        .core()
                        .computed_style(id)
                        .is_none_or(|style| style.interactive() == Some(false))
                {
                    return Verdict::Dropped;
                }
                return self.deliver_action(id, kind, Some(Value::Bool(*entered)), writes);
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
        if matches!(action, Focus | Blur) {
            return self.dispatch_focus(
                id,
                matches!(action, Focus),
                None,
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
        use exact_core::scene_delta::StringProperty::{RoleTokens, SemanticTag};
        let dialog = props.string(SemanticTag).is_some_and(|v| v == "dialog");
        if dialog || !dismissal || !self.authored_test() {
            return dialog;
        }
        exact_core::DialogTarget::Modal.accepts(
            dialog,
            props
                .string(RoleTokens)
                .is_some_and(|v| v.with_str(exact_core_plan::native_tables::is_alertdialog_role)),
            props
                .carried()
                .is_some_and(|set| set.get(PropId::Popover as u16).is_some()),
        )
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
                || engine.view.slot_inert(&reader, invoker)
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
                    self.deliver_mouse(target, release, writes)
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
        let props = session.reader().get(id).expect("visible mount").properties;
        if props.flag(PropId::Editable as u16) == Some(false) {
            return Dropped;
        }
        let Some(wire) = wire else {
            return self.cancel_file_pick(id, writes);
        };
        let multiple = props.flag(PropId::Multiple as u16) == Some(true);
        let Some(files) = picked_files(wire, multiple) else {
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

    /// Check a displayed picker before posting to an asynchronous session. The scene
    /// carries whole days or minutes, in the same units as the dispatch check.
    #[cfg(all(exact_native, any(not(exact_core_product), exact_date_input)))]
    pub fn picker_accepts(kind: Kind, text: &str, bounds: &exact_scene::FormControl) -> bool {
        matches!(kind, Kind::Date | Kind::Time)
            && accepts_time(kind, text, |id| match id {
                PropId::Min if bounds.flags & (1 << 3) != 0 => Some(bounds.min as i64),
                PropId::Max if bounds.flags & (1 << 4) != 0 => Some(bounds.max as i64),
                _ => None,
            })
    }

    /// Deliver `Event::Text` to a `date` or `time` control, matching UIKit's `input` then
    /// `change` order while enforcing canonical syntax, `min`/`max` bounds, and `readonly`.
    #[cfg(any(not(exact_core_product), exact_date_input))]
    pub(super) fn dispatch_date_or_time_text(
        &mut self,
        id: SlotId,
        kind: Kind,
        text: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted target");
        let props = session.reader().get(id).map(|row| row.properties);
        let read_only = |p: &Properties| {
            SELECT & exact_core_plan::CARRIED != 0 && p.flag(PropId::Editable as u16) == Some(false)
        };
        if props.as_ref().is_some_and(read_only) {
            return Verdict::Dropped;
        }
        if !valid_date_or_time(kind, text, props.as_ref()) {
            // Earlier work can narrow the bounds after AppKit checks the displayed picker.
            // Drop the stale edit before calling a handler. A handler refusal stays fatal.
            #[cfg(exact_host_appkit)]
            if self.receiver.captured {
                return Verdict::Dropped;
            }
            return Verdict::CommitRefused;
        }
        let value = Value::str(text);
        let record = control_event(&value, false);
        self.deliver_input_then_change(
            id,
            self.control_events(id, true),
            |_, props| {
                !read_only(props)
                    && (!cfg!(feature = "form-controls")
                        || valid_date_or_time(kind, text, Some(props)))
            },
            value,
            record,
            writes,
            #[cfg(exact_engine_development)]
            None,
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
        let (value, commit) = match action {
            Control(edit) => match self.control_edit(node, *edit) {
                Some(value) => value,
                None => return Verdict::Dropped,
            },
            Choose(choice) if self.choice_target(node, choice) == Ok(Some(target)) => {
                (choice.value.clone(), true)
            }
            Files(selection) => {
                picker = self.picker(node);
                if !picker.as_ref().is_some_and(|p| {
                    !p.read_only
                        && p.file.as_ref().is_some_and(|file| {
                            file.accept == selection.accept
                                && file.multiple == selection.multiple
                                && file.admits(&selection.wire)
                        })
                }) {
                    return Verdict::Dropped;
                }
                (selection.wire.clone(), true)
            }
            _ => return Verdict::Dropped,
        };
        let events = self.control_events(id, commit);
        let Some((payload, record)) = self.control_value(id, &value) else {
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
        let matching = |child| {
            let row = reader.get(child)?;
            if row.layout?.parent != Some(id)
                || !row
                    .properties
                    .string(SemanticTag)
                    .is_some_and(|tag| tag == "option")
            {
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
                && !self.view.slot_inert(&reader, child))
            .then_some((child, row.mount_generation))
        };
        if let Some(child) = original {
            return matching(child);
        }
        let children = reader.child_order(id);
        (0..children.len()).find_map(|i| matching(children.get(i)?))
    }

    #[cfg(not(any(exact_core_product, exact_engine_development)))]
    fn visible_mount(&self, id: SlotId) -> Option<u32> {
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
            Kind::Select | Kind::Range if text.is_some() => {}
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
        let parse = |text| control_args(Some(kind), text, || Some(props.clone()));
        let mut option = None;
        let (args, takes) = match kind {
            Kind::Checkbox | Kind::Switch => (
                match text {
                    Some(text) => ["true", "false", "on", "off", "1", "0"]
                        .iter()
                        .any(|word| text.trim().eq_ignore_ascii_case(word))
                        .then(|| parse(text))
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
            Kind::Select => {
                let text = text?;
                option = self
                    .enabled_option(id, text, None)
                    .map(|chosen| (chosen, text));
                (
                    option.and_then(|_| parse(text)),
                    "a `select` takes the value of an enabled `option`",
                )
            }
            Kind::Range => (parse(text?), "a range takes a finite number"),
            _ => return None,
        };
        let Some((payload, record)) = args else {
            let reason = crate::refusal::Reason::Named(takes);
            self.log.refused.push((self.recorded(), reason));
            return Some(Verdict::CommitRefused);
        };
        if shows(kind, &props, &payload) {
            #[cfg(exact_engine_development)]
            if let Some(detail) = detail {
                detail.handler = None;
                detail.repeated_control = true;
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
    assert!(picked_files(file, false).is_some());
    for wire in [
        "",
        "tmp\0a\0b",
        "app:/tmp/picked/../0\0n\0m\x000",
        "file:///tmp/a\0n\0m\x000",
    ] {
        assert!(picked_files(wire, true).is_none());
    }
    assert!(picked_files(&format!("{file}\0{file}"), false).is_none());
}

#[test]
fn a_paste_carries_its_text_and_only_the_files_the_host_copied() {
    use exact_plan::Value;
    let event = |text: &str, files: &[&str]| {
        Some(Value::record(vec![
            Value::str(text),
            Value::list(files.iter().copied().map(Value::str).collect()),
        ]))
    };
    let (a, b) = (
        "app:/tmp/picked/key/0/a b.txt",
        "app:/tmp/picked/key/1/c.png",
    );
    assert_eq!(clipboard_event("\0one\ntwo"), event("one\ntwo", &[]));
    assert_eq!(clipboard_event(&format!("{a}\n{b}\0")), event("", &[a, b]));
    for refused in [
        "text",
        "app:/tmp/other\0",
        "app:/tmp/picked/../a\0",
        "/etc/passwd\0",
    ] {
        assert_eq!(clipboard_event(refused), None, "{refused}");
        assert_eq!(clipboard_html_event(refused, 0, true), None, "{refused}");
    }
    let html = |wire: &str, bytes, field| {
        clipboard_html_event(wire, bytes, field).map(|event| match event {
            Value::Record(fields) => fields.to_vec(),
            other => panic!("{other:?}"),
        })
    };
    let wire = format!("{a}\0<b>日本</b>日本");
    let (text, files) = (Value::str("日本"), Value::list(vec![Value::str(a)]));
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

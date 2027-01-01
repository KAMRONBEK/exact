//! The pointer events and the selections that a host takes from its native widgets.
use super::*;
use exact_engine_api::{Contact, ContactEdge, PointerType, TextSelection};

/// A press that the capture listeners heard.
#[derive(Clone, Copy)]
pub(crate) struct HeardPress {
    /// What was under it.
    inner: SlotId,
    /// Where in the window it was.
    client: [f32; 2],
    /// The innermost element that hears a pointer and its generation, until it hears the end. None if
    /// the holder hears it.
    keeper: Option<(SlotId, u32)>,
    /// The element that holds the press, and whether the press belongs to the keeper instead.
    holder: Option<(u32, bool)>,
}

/// By [`PointerType`].
const POINTERS: [&str; 3] = ["mouse", "touch", "pen"];

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The handler of this event, and its record. A press that the system or the app ended is a
    /// `pointerup` where nothing hears `pointercancel`.
    pub(super) fn contact_event(
        &mut self,
        node: u32,
        contact: &Contact,
    ) -> Option<(SlotId, EventKind, Value)> {
        if contact.edge == ContactEdge::Down && self.reads_points() {
            let heard = self.hold_heard(node, contact.at.client);
            let under = contact
                .aim
                .and_then(|aim| heard.or_else(|| self.under(node, aim)));
            self.view.measured.get_or_insert_default().pressed = Some((node, under));
            if heard.is_some() {
                return None;
            }
        }
        if let Some(event) = self.heard_elsewhere(node, contact) {
            return event;
        }
        let (session, id) = self.mounted_node(node)?;
        let reader = session.reader();
        let edge = contact.edge;
        if !edge.ends() && (self.view.slot_disabled(&reader, id) || self.slot_inert(&reader, id)) {
            return None;
        }
        let kinds: &[EventKind] = match edge {
            ContactEdge::Early | ContactEdge::EarlyUp | ContactEdge::EarlyCancel => return None,
            ContactEdge::Down => &[EventKind::Pointerdown],
            ContactEdge::Move | ContactEdge::Over => &[EventKind::Pointermove],
            ContactEdge::Up => &[EventKind::Pointerup],
            ContactEdge::Cancel => &[EventKind::Pointercancel, EventKind::Pointerup],
        };
        let kind = *kinds.iter().find(|k| session.handler(id, **k).is_some())?;
        let held = matches!(edge, ContactEdge::Down | ContactEdge::Move);
        // A move changes no button (https://www.w3.org/TR/pointerevents3/#the-button-property).
        let button = if kind == EventKind::Pointermove {
            -1.
        } else {
            0.
        };
        let offset = Self::release_offset(&self.view, session, node, contact.at);
        let record = pointer_record(
            (POINTERS[contact.pointer as usize], 1.),
            offset,
            contact.at.client.map(f64::from),
            button,
            f64::from(u8::from(held)),
            contact.pressure.into(),
            contact.at.modifiers,
            session.pointer_facts(
                || self.contact_target(node, id, contact),
                contact.moved.map(f64::from),
                offset,
                contact.at.modifiers,
            ),
        );
        Some((id, kind, record))
    }

    /// Let an element hold the press that the capture listeners heard. The result is what was under
    /// it. A second finger has another place, and no such press.
    fn hold_heard(&mut self, node: u32, client: [f32; 2]) -> Option<SlotId> {
        let heard = self.view.measured.as_ref()?.heard?;
        if heard.client != client || heard.holder.is_some() {
            return None;
        }
        // The keeper can be a disabled element inside the holder, which the host tells nothing.
        let holder = self.mounted_node(node).map(|(_, id)| id);
        let keeper = heard.keeper.filter(|(keeper, _)| {
            let reader = self.session.as_ref().map(|session| session.reader());
            Some(*keeper) != holder
                && reader
                    .is_some_and(|r| r.ancestor(*keeper, |slot| Some(slot) == holder).is_some())
        });
        self.view.measured.as_mut()?.heard = Some(HeardPress {
            keeper,
            holder: Some((node, keeper.is_some())),
            ..heard
        });
        Some(heard.inner)
    }

    /// The event of a contact whose press belongs to its keeper, and not to the element that the
    /// host names. The outer `None` is any other contact.
    #[allow(clippy::option_option)]
    fn heard_elsewhere(
        &mut self,
        node: u32,
        contact: &Contact,
    ) -> Option<Option<(SlotId, EventKind, Value)>> {
        use ContactEdge::{Cancel, EarlyCancel, EarlyUp, Move, Up};
        let early = matches!(contact.edge, EarlyUp | EarlyCancel);
        let heard = self.view.measured.as_ref().and_then(|m| m.heard);
        let Some(heard) = heard else {
            return early.then_some(None);
        };
        if !early && heard.holder != Some((node, true)) {
            return None;
        }
        let kinds: &[EventKind] = match contact.edge {
            Up | EarlyUp => &[EventKind::Pointerup],
            Cancel | EarlyCancel => &[EventKind::Pointercancel, EventKind::Pointerup],
            Move => return Some(None),
            _ => return None,
        };
        // The holder still sends its own end after an early one.
        let left = HeardPress {
            keeper: None,
            ..heard
        };
        self.view.measured.as_mut()?.heard = early.then_some(left);
        // The app can have removed it since.
        let lives = |(slot, generation): &_| self.slot_generation(*slot) == Some(*generation);
        Some(heard.keeper.filter(lives).and_then(|(keeper, _)| {
            let session = self.session.as_ref()?;
            let kind = *kinds
                .iter()
                .find(|k| session.handler(keeper, **k).is_some())?;
            let border = contact.at.border.unwrap_or_default();
            let under = match contact.pointer {
                PointerType::Touch => Some(heard.inner),
                _ => self.under(node, border),
            };
            let press = down_route::Press {
                pointer: POINTERS[contact.pointer as usize],
                pressure: 0.,
                border,
                client: contact.at.client,
                modifiers: contact.at.modifiers,
            };
            let record = self.press_record(node, &press, &self.points(), keeper, under, 0.)?;
            Some((keeper, kind, record))
        }))
    }

    /// The target of a contact. `None` is a point outside the page.
    fn contact_target(&self, node: u32, id: SlotId, contact: &Contact) -> Option<SlotId> {
        let Some(aim) = contact.aim else {
            return Some(id);
        };
        // A finger keeps the target of its press, and what ended a press can cover its element.
        let held = matches!(contact.edge, ContactEdge::Down | ContactEdge::Cancel);
        if !held && contact.pointer != PointerType::Touch {
            return self.under(node, aim);
        }
        let pressed = self.view.measured.as_ref()?.pressed;
        let (_, under) = pressed.filter(|(by, _)| *by == node)?;
        let reader = self.session.as_ref()?.reader();
        // The app can have removed it since.
        under.map(|slot| reader.get(slot).map_or(id, |_| slot))
    }

    /// Tell an element of the shown scene about the pointer.
    pub fn contact(&mut self, node: u32, contact: &Contact) -> Result<bool, String> {
        if contact.edge == ContactEdge::Early {
            return self.hear_early(node, contact, |engine, id, kind, record| {
                engine.tell_shown(Some((id, kind, record))).map(drop)
            });
        }
        let event = self.contact_event(node, contact);
        self.tell_shown(event)
    }

    /// Run the capture listeners of a press and the nearest `pointerdown`, and keep what was under
    /// it for its `Down`.
    pub(super) fn hear_early<E>(
        &mut self,
        node: u32,
        contact: &Contact,
        deliver: impl FnMut(&mut Self, SlotId, EventKind, Value) -> Result<(), E>,
    ) -> Result<bool, E> {
        let press = down_route::Press {
            pointer: POINTERS[contact.pointer as usize],
            pressure: contact.pressure.into(),
            border: contact.at.border.unwrap_or_default(),
            client: contact.at.client,
            modifiers: contact.at.modifiers,
        };
        self.view.measured.get_or_insert_default().heard = None;
        let heard = self.hear_press(node, &press, deliver)?;
        self.view.measured.get_or_insert_default().heard = heard.map(|heard| HeardPress {
            inner: heard.inner,
            client: press.client,
            keeper: heard
                .keeper
                .and_then(|slot| Some((slot, self.slot_generation(slot)?))),
            holder: None,
        });
        Ok(heard.is_some())
    }

    /// As [`Self::contact`], in the turn of an event.
    #[cfg(all(exact_dynamic_host, not(exact_native)))]
    pub(super) fn dispatch_contact(
        &mut self,
        node: u32,
        contact: &Contact,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if contact.edge != ContactEdge::Early {
            return match self.contact_event(node, contact) {
                Some((id, kind, record)) => self.deliver_action_args(id, kind, &[record], writes),
                None => Verdict::Dropped,
            };
        }
        let heard = self.hear_early(node, contact, |engine, id, kind, record| {
            match engine.deliver_action_args(id, kind, &[record], writes) {
                Verdict::Accepted => Ok(()),
                refused => Err(refused),
            }
        });
        match heard {
            Ok(true) => Verdict::Accepted,
            Ok(false) => Verdict::Dropped,
            Err(refused) => refused,
        }
    }

    /// The `selectionchange` handler of a paragraph, and its `Selection`.
    pub(super) fn selection_event(
        &self,
        node: u32,
        selection: &TextSelection,
    ) -> Option<(SlotId, EventKind, Value)> {
        let (session, id) = self.mounted_node(node)?;
        let kind = EventKind::Selectionchange;
        session.handler(id, kind)?;
        let start = f64::from(selection.start);
        let length = selection.text.encode_utf16().count() as f64;
        let lines = selection.lines.iter();
        let lines = lines.map(|line| exact_core_plan::geometry_record(Some(line.map(f64::from))));
        let record = Value::record(vec![
            Value::str(&selection.text),
            Value::Number(start),
            Value::Number(start + length),
            Value::list(lines.collect()),
        ]);
        Some((id, kind, record))
    }

    /// Tell a paragraph of the shown scene what is selected in it.
    pub fn select_text(&mut self, node: u32, selection: &TextSelection) -> Result<bool, String> {
        let event = self.selection_event(node, selection);
        self.tell_shown(event)
    }

    fn tell_shown(&mut self, event: Option<(SlotId, EventKind, Value)>) -> Result<bool, String> {
        let Some((id, kind, record)) = event else {
            return Ok(false);
        };
        let sample = self.sample_turn_clock();
        let session = self.session.as_mut().expect("mounted target");
        let changed = session
            .dispatch_at_args(id, kind, &[record], sample)
            .map_err(|e| format!("{kind:?} dispatch failed: {e:?}"))?;
        #[cfg(not(exact_native))]
        self.after_companion_event(&changed);
        #[cfg(exact_native)]
        {
            let windows = self.project_changes(&changed, false);
            self.apply_changes(windows);
        }
        Ok(true)
    }
}

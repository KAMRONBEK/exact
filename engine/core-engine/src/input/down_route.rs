//! The order in which the listeners around a press hear it. Each `pointerdowncapture` listener
//! hears it from the outside in, and then the nearest `pointerdown` listener does.
use super::*;

pub(crate) struct Listeners {
    /// From the innermost outward.
    pub captures: Vec<SlotId>,
    /// From the innermost outward. Only AppKit tells more than one.
    pub downs: Vec<SlotId>,
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The listeners from `inner` up to the dialog, the popover or the sheet that holds it.
    pub(crate) fn down_listeners(
        &self,
        session: &Session<DATA, SELECT>,
        inner: SlotId,
    ) -> Listeners {
        use EventKind::{Pointerdown, Pointerdowncapture};
        let reader = session.reader();
        let mut captures = Vec::new();
        let mut downs = Vec::new();
        reader.ancestor(inner, |slot| {
            let hears = |event| session.handler(slot, event).is_some();
            if hears(Pointerdowncapture) {
                captures.push(slot);
            }
            // A move-only contact still lets the nearest down listener hear the press.
            if (cfg!(exact_host_appkit) || downs.is_empty()) && hears(Pointerdown) {
                downs.push(slot);
            }
            #[cfg(exact_native)]
            let opened = self
                .view
                .numbers
                .held(slot)
                .is_some_and(|n| self.view.dialogs.presented.contains(&n));
            #[cfg(not(exact_native))]
            let opened = reader
                .get(slot)
                .is_some_and(|row| point_reads::top_layer(&row).contains(&true));
            opened || self.view.is_active_modal_slot(&reader, slot)
        });
        Listeners { captures, downs }
    }
}

#[cfg(feature = "pointer-events")]
mod early {
    use super::*;

    /// A press before the host tells the element that holds it.
    pub(crate) struct Press {
        pub pointer: &'static str,
        pub pressure: f64,
        /// From the corner of the border box of the element that the host names.
        pub border: [f32; 2],
        pub client: [f32; 2],
        pub modifiers: u8,
    }

    /// A press that its listeners heard. The host tells no element of its down.
    #[derive(Clone, Copy)]
    pub(crate) struct Heard {
        /// The element under the press, before an action moved it.
        #[cfg_attr(not(feature = "contact-input"), allow(dead_code))]
        pub inner: SlotId,
        /// The element whose `pointerdown` ran.
        pub down: Option<SlotId>,
    }

    /// One listener, with its record.
    type Turn = (SlotId, u32, EventKind, Value);

    impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
        CoreEngine<DATA, EDITS, ROUTES, SELECT>
    {
        /// Tell the capture listeners around a press, and then the nearest `pointerdown`, wherever
        /// the host shows `node`. None if no capture listener is around it.
        pub(crate) fn hear_press<E>(
            &mut self,
            node: u32,
            press: &Press,
            mut deliver: impl FnMut(&mut Self, SlotId, EventKind, Value) -> Result<(), E>,
        ) -> Result<Option<Heard>, E> {
            let Some((inner, turns)) = self.press_turns(node, press) else {
                return Ok(None);
            };
            let mut down = None;
            for (slot, generation, event, record) in turns {
                let Some(session) = self.session.as_ref() else {
                    break;
                };
                // An earlier action can have removed it.
                if self.slot_generation(slot) != Some(generation)
                    || self.slot_inert(&session.reader(), slot)
                {
                    continue;
                }
                deliver(self, slot, event, record)?;
                down = (event == EventKind::Pointerdown).then_some(slot);
                if self.session.as_ref().is_some_and(|s| s.stopped_key()) {
                    break;
                }
            }
            Ok(Some(Heard { inner, down }))
        }

        /// Whether an element keeps a press from the `pointerdown` of the elements around it, which
        /// would not hear its end.
        fn keeps_press(&self, node: u32) -> bool {
            use exact_scene::Kind;
            let scene = self.view.scene.snapshot();
            scene.item(node).is_some_and(|item| {
                let is = |kind: Kind| item.node.kind == kind as u32;
                item.node.flags & exact_scene::flag::EDITABLE != 0
                    || is(Kind::Range)
                    // GTK gives each of these its press and its end.
                    || cfg!(feature = "contact-input")
                        && [
                            Kind::Checkbox,
                            Kind::Switch,
                            Kind::Select,
                            Kind::Date,
                            Kind::Time,
                            Kind::File,
                            Kind::Color,
                        ]
                        .into_iter()
                        .any(is)
            })
        }

        /// Measure each listener before any action can move it.
        fn press_turns(&self, node: u32, press: &Press) -> Option<(SlotId, Vec<Turn>)> {
            let session = self.session.as_ref()?;
            let inner = self.under(node, press.border)?;
            let listeners = self.down_listeners(session, inner);
            if listeners.captures.is_empty() {
                return None;
            }
            let reader = session.reader();
            let number = |slot| self.view.numbers.held(slot).or_else(|| reader.number(slot));
            let kept = number(inner).is_some_and(|node| self.keeps_press(node));
            let downs = listeners.downs.into_iter();
            let down = downs.take(1).find(|slot| *slot == inner || !kept);
            let captures = listeners.captures.into_iter().rev();
            let route = captures
                .map(|slot| (slot, EventKind::Pointerdowncapture))
                .chain(down.map(|slot| (slot, EventKind::Pointerdown)));
            let points = self.points();
            let client = press.client.map(f64::from);
            let border = press.border.map(f64::from);
            let turn = |(slot, event)| {
                let generation = self.slot_generation(slot)?;
                let to = number(slot)?;
                let placed = points.as_ref().and_then(|p| p.across(node, border, to));
                let offset = match placed {
                    Some(at) => {
                        let edge = Self::padding_edge(&self.view, session, to);
                        [at[0] - edge[0], at[1] - edge[1]]
                    }
                    None => self
                        .view
                        .scene
                        .snapshot()
                        .press_offset(to, client, |port| {
                            let port = self.view.numbers.resolve(&reader, port);
                            port.map_or([0.; 2], |port| {
                                Self::travel(session, &self.view.numbers, port)
                            })
                        })?,
                };
                let facts = session.pointer_facts(|| Some(inner), [0.; 2], offset, press.modifiers);
                let record = pointer_record(
                    (press.pointer, 1.),
                    offset,
                    client,
                    0.,
                    1.,
                    press.pressure,
                    press.modifiers,
                    facts,
                );
                Some((slot, generation, event, record))
            };
            Some((inner, route.filter_map(turn).collect()))
        }
    }
}
#[cfg(feature = "pointer-events")]
pub(crate) use early::Press;

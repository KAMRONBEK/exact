use super::*;

/// An element that hears a key, the event and its action.
type KeyListener = (SlotId, EventKind, exact_plan::ActionsId);

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Dispatch a keyboard chord to `node` (bubbling through ancestors up to `modal_node`
    /// when a modal dialog is active). Returns `Ok(true)` only when a bound `key` handler
    /// actually mutated state, enqueued a host command, or changed open modals — so an
    /// unhandled chord falls through cleanly to host `Ctrl-C`, `Tab`, and `Escape`.
    pub fn dispatch_terminal_key(
        &mut self,
        node: Option<u32>,
        modal_node: Option<u32>,
        chord: &str,
    ) -> Result<bool, String> {
        self.dispatch_display_key(node, modal_node, chord, None, 0)
    }

    /// Desktop input has a key name, separate Shift, Control, Alt and Meta
    /// states, and a repeat flag. A terminal supplies one encoded chord. `locks` has the bits
    /// `CAPS_LOCK` and `NUM_LOCK`.
    ///
    /// As on macOS (`dispatch_routed_key`), `keycapture` runs from the outside in, and then the
    /// key goes from the focused element out.
    pub fn dispatch_display_key(
        &mut self,
        node: Option<u32>,
        modal_node: Option<u32>,
        key: &str,
        stroke: Option<([bool; 4], bool)>,
        locks: u8,
    ) -> Result<bool, String> {
        let Some(session) = self.session.as_ref() else {
            return Ok(false);
        };
        let reader = session.reader();
        let resolve = |n| self.view.numbers.resolve(&reader, n);
        let modal = modal_node.and_then(resolve);
        let handler = |slot, event| {
            let action = session.handler(slot, event)?;
            self.takes_event(&reader, slot)
                .then_some((slot, event, action))
        };
        let mut target = node.and_then(resolve);
        let mut path = Vec::new();
        if let Some(id) = target {
            let dialog = reader.ancestor(id, |slot| {
                path.push(slot);
                Some(slot) == modal
            });
            // The focus can still be in the page when a dialog opens over it.
            if modal.is_some() && dialog.is_none() {
                path.clear();
                target = None;
            }
        }
        // A modal bounds the search and takes keys when it has no focused child.
        let outermost = |event| {
            let mut roots = self.view.sites.roots.iter().copied();
            match modal {
                Some(id) => handler(id, event),
                None => roots.find_map(|id| handler(id, event)),
            }
        };
        let on = |event| move |slot| handler(slot, event);
        let inward = path.iter().rev().copied();
        let mut route: Vec<_> = inward.filter_map(on(EventKind::Keycapture)).collect();
        if path.is_empty() {
            route.extend(outermost(EventKind::Keycapture));
        }
        let outward = path.iter().copied();
        let mut bubble: Vec<_> = outward.filter_map(on(EventKind::Key)).collect();
        if bubble.is_empty() {
            bubble.extend(outermost(EventKind::Key));
        }
        self.keep_key(&mut bubble);
        route.extend(bubble);
        self.run_key(target, route, key, stroke, locks)
    }

    /// Whether `node` or an element around it, out to `modal_node`, has a `keycapture` action.
    pub fn captures_keys(&self, node: u32, modal_node: Option<u32>) -> bool {
        let Some((session, slot)) = self.mounted_node(node) else {
            return false;
        };
        let reader = session.reader();
        let modal = modal_node.and_then(|n| self.view.numbers.resolve(&reader, n));
        let mut captures = false;
        reader.ancestor(slot, |slot| {
            captures |= session.handler(slot, EventKind::Keycapture).is_some();
            captures || Some(slot) == modal
        });
        captures
    }

    /// A key came up. Its release starts at the element that heard the press, also when that is
    /// disabled or covered by now. With no focus, only the dialog or page that heard the press
    /// receives its release, and the event target stays empty.
    pub fn dispatch_display_release(
        &mut self,
        focus: Option<(u32, u32)>,
        dialog: Option<(u32, u32)>,
        key: &str,
        held: [bool; 4],
        locks: u8,
    ) -> Result<bool, String> {
        let Some(session) = self.session.as_ref() else {
            return Ok(false);
        };
        let reader = session.reader();
        let handler = |slot| {
            let event = EventKind::Keyup;
            Some((slot, event, session.handler(slot, event)?))
        };
        let mut route = Vec::new();
        let target = match focus.or(dialog) {
            Some((node, generation)) => {
                let mounted = self.mounted_node(node).map(|(_, id)| id);
                let Some(id) = mounted.filter(|&id| self.slot_generation(id) == Some(generation))
                else {
                    return Ok(false);
                };
                reader.ancestor(id, |slot| {
                    use exact_core::scene_delta::StringProperty::SemanticTag;
                    route.extend(handler(slot));
                    let row = reader.get(slot);
                    row.and_then(|row| row.properties.string(SemanticTag))
                        .is_some_and(|tag| tag == "dialog")
                });
                focus.map(|_| id)
            }
            None => {
                route.extend(self.view.sites.roots.iter().copied().find_map(handler));
                None
            }
        };
        self.keep_key(&mut route);
        self.run_key(target, route, key, Some((held, false)), locks)
    }

    /// Ends the way out at the first action that keeps the key (`bubbling_keys`).
    fn keep_key(&self, route: &mut Vec<KeyListener>) {
        if route.len() > 1 {
            #[cfg(any(not(exact_core_product), exact_host_appkit, exact_key_routes))]
            let passes = self.view.sites.bubbling_keys();
            #[cfg(not(any(not(exact_core_product), exact_host_appkit, exact_key_routes)))]
            let passes = alloc::collections::BTreeSet::<exact_plan::ActionsId>::new();
            let last = route
                .iter()
                .position(|(.., action)| !passes.contains(action));
            route.truncate(last.map_or(route.len(), |at| at + 1));
        }
    }

    fn run_key(
        &mut self,
        target: Option<SlotId>,
        route: Vec<KeyListener>,
        key: &str,
        stroke: Option<([bool; 4], bool)>,
        locks: u8,
    ) -> Result<bool, String> {
        if route.is_empty() {
            return Ok(false);
        }
        // The answer to an earlier key says nothing about this one.
        let session = self.session.as_mut().expect("a session delivers the key");
        session.drain_named_commands("preventDefault");
        let mut acted = false;
        let font_before = session.root_font_preference();
        let modals_before = session.open_modals().map(<[String]>::to_vec);
        let work_before = session.queued_terminal_work_count();
        let mut changed = Vec::new();
        for (at, (slot, event, _)) in route.into_iter().enumerate() {
            let goes_on = || match event {
                EventKind::Keyup => self.release_goes_on(target, slot),
                _ => self.event_goes_on(target, slot, modals_before.as_deref()),
            };
            if at > 0 && !goes_on() {
                break;
            }
            let session = self.session.as_mut().expect("a session delivers the key");
            let facts = session.key_facts(target, locks);
            let before = session.commands().len();
            let turn = session
                .dispatch_terminal_key(slot, event, key, || {
                    let record = match stroke {
                        Some((held, repeat)) => {
                            crate::carried::keyboard_record(key, held, ("", repeat, false))
                        }
                        None => crate::carried::keyboard_event(key, None).1,
                    };
                    exact_core_plan::with_facts(record, facts)
                })
                .map_err(|e| format!("key dispatch failed: {e:?}"))?;
            changed.extend(turn);
            acted |= session.commands().len() > before;
            if event != EventKind::Keyup && crate::input::delivery::key_is_press(key) {
                self.collect_after_key(slot);
            }
        }
        let session = self.session.as_ref().expect("a session delivered the key");
        acted |= !changed.is_empty()
            || session.root_font_preference() != font_before
            || session.open_modals().map(<[String]>::to_vec) != modals_before
            || session.queued_terminal_work_count() > work_before;
        if acted {
            self.after_companion_event(&changed);
        }
        Ok(acted)
    }
}

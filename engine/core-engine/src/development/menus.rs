//! The active surface for authored taps, dialog commands and auto menus (LLP 1021).
//! The menu stays mounted while closed.
use super::{CoreEngine, Event, EventKind, Kind, Mount, StringProperty, Verdict, Write};
use exact_core::scene_delta::{columns::Value, Properties, ReaderProjection, Text, TextNode};
use exact_core::SlotId;
use exact_core_plan::native_tables::is_popover_hide_action;
use exact_core_plan::vocab::PropId;
use exact_plan::Value as Data;

fn auto_menu(props: &Properties) -> bool {
    props.string(StringProperty::RoleTokens).is_some_and(|role| role == "menu")
        && props.carried().is_some_and(|set| {
            matches!(set.get(PropId::Popover as u16), Some(Value::Str(mode)) if *mode == "auto")
        })
}

/// A manual popover leaves the others open.
fn manual(props: &Properties) -> bool {
    props.carried().is_some_and(|set| {
        matches!(set.get(PropId::Popover as u16), Some(Value::Str(mode)) if *mode == "manual")
    })
}

/// Whether the item in a menu takes the place of the button (LLP 1253.001 D1).
fn menu_only(props: &Properties) -> bool {
    props.carried().is_some_and(|set| {
        matches!(set.get(PropId::MenuPlacement as u16), Some(Value::Str(menu)) if menu.with_str(|menu| menu.ends_with(" only")))
    })
}

fn nonempty(value: Option<&Value>) -> Option<&Text> {
    match value {
        Some(Value::Str(name)) if !name.with_str(str::is_empty) => Some(name),
        _ => None,
    }
}

/// Whether an element opens a menu for a secondary click.
pub(super) fn names_menu(props: &Properties) -> bool {
    let columns = props.carried();
    columns.is_some_and(|set| nonempty(set.get(PropId::ContextPopover as u16)).is_some())
}

// An authored id can repeat in another visit or behind the active dialog.
struct Surface<'a> {
    reader: &'a ReaderProjection,
    modal: Option<&'a str>,
    /// The navigation visits around it, nearest first.
    visits: Vec<SlotId>,
    dialog: Option<(SlotId, bool)>,
    menu: Option<(SlotId, u32)>,
}

impl<'a> Surface<'a> {
    fn at(reader: &'a ReaderProjection, id: SlotId, modal: Option<&'a str>) -> Self {
        let mut surface = Self {
            reader,
            modal,
            visits: Vec::new(),
            dialog: None,
            menu: None,
        };
        let mut at = Some(id);
        while let Some(row) = at.and_then(|slot| reader.get(slot)) {
            let props = &row.properties;
            if props.string(StringProperty::NavigationKey).is_some() {
                surface.visits.push(row.id);
            }
            surface.dialog = surface
                .dialog
                .or_else(|| crate::screen::dialog(&row, modal));
            if auto_menu(props) {
                surface.menu.get_or_insert((row.id, row.mount_generation));
            }
            at = row.layout.and_then(|layout| layout.parent);
        }
        surface
    }

    /// Whether `slot` is in one of these visits, or in one inside them.
    fn holds(&self, slot: SlotId) -> bool {
        let other = Self::at(self.reader, slot, self.modal);
        other.visits.ends_with(&self.visits) && self.dialog == other.dialog
    }

    fn active(&self) -> bool {
        self.dialog
            .map_or(self.modal.is_none(), |(_, active)| active)
    }

    // An authored test holds the menu closed until a tap it tracks opens it.
    fn closed(&self, dev: &super::DevState) -> bool {
        self.menu.is_some_and(|menu| {
            Some(menu) != dev.open_menu
                && (dev.open_menu.is_some() || !self.has_other_invoker(menu.0, dev.tracks_context))
        })
    }

    // Direct item tests can omit the gesture. Once a test uses it, dismissal
    // must keep the item closed until the next opening.
    fn has_other_invoker(&self, menu: SlotId, tracks_context: bool) -> bool {
        let Some(name) = self
            .reader
            .get(menu)
            .and_then(|row| row.properties.string(StringProperty::Id))
        else {
            return false;
        };
        (0..self.reader.len())
            .filter_map(|i| self.reader.node_at(i))
            .any(|row| {
                row.properties.carried().is_some_and(|set| {
                    (!tracks_context
                        && nonempty(set.get(PropId::ContextPopover as u16)) == Some(&name))
                        || (nonempty(set.get(PropId::Commandfor as u16)) == Some(&name)
                            && nonempty(set.get(PropId::Command as u16)).is_some_and(|command| {
                                command.with_str(|s| {
                                    s.eq_ignore_ascii_case("show-popover")
                                        || s.eq_ignore_ascii_case("toggle-popover")
                                })
                            }))
                }) && self.holds(row.id)
            })
    }

    fn named<'b>(&'b self, name: &'b Text) -> impl Iterator<Item = TextNode> + 'b {
        (0..self.reader.len())
            .filter_map(|i| self.reader.node_at(i))
            .filter(|row| row.properties.string(StringProperty::Id).as_ref() == Some(name))
    }

    fn target(&self, name: &Text, opens: impl Fn(&TextNode) -> bool) -> Option<TextNode> {
        // A menu in the nearest visit goes before one around it, as on a host.
        let mut named: Vec<_> = self
            .named(name)
            .map(|row| (Self::at(self.reader, row.id, self.modal), row))
            .filter(|(at, _)| self.visits.ends_with(&at.visits) && self.dialog == at.dialog)
            .collect();
        named.sort_by_key(|(at, _)| core::cmp::Reverse(at.visits.len()));
        let mut named = named.into_iter();
        let (at, root) = named.next()?;
        let alone = named
            .next()
            .is_none_or(|(next, _)| next.visits != at.visits);
        (alone && opens(&root)).then_some(root)
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn top_modal(&self) -> Option<&str> {
        self.session
            .as_ref()?
            .open_modals()?
            .last()
            .map(String::as_str)
    }

    /// No host reports when an action removes an open dialog without calling `close`.
    /// Keep any dialogs still mounted beneath it in their original order.
    pub(super) fn forget_removed_dialogs(&mut self) {
        let mut removed = self.open_modals();
        if removed.is_empty() {
            return;
        }
        let reader = self.session.as_ref().expect("open test").reader();
        reader.visit_named(|row| {
            if let Some(id) = row.properties.string(StringProperty::Id) {
                removed.retain(|name| {
                    id != name.as_str() || !self.dialog_target(&row.properties, true)
                });
            }
            !removed.is_empty()
        });
        for name in removed {
            self.close_terminal_modal_silently(&name);
        }
    }

    fn surface<'a>(&'a self, reader: &'a ReaderProjection, id: SlotId) -> Surface<'a> {
        Surface::at(reader, id, self.top_modal())
    }

    /// The menu that a secondary click on `id` opens.
    pub(super) fn context_root(&self, reader: &ReaderProjection, id: SlotId) -> Option<TextNode> {
        let columns = reader.get(id)?.properties.carried()?;
        let name = nonempty(columns.get(PropId::ContextPopover as u16))?;
        let menu = |row: &TextNode| auto_menu(&row.properties);
        self.surface(reader, id).target(name, menu)
    }

    /// Names and focus both require a displayed node on the open dialog or page.
    pub(super) fn shown_mount(
        &self,
        reader: &ReaderProjection,
        shown: &crate::wake::Shown,
        id: SlotId,
    ) -> Option<u32> {
        let row = self.judge_wake(reader, shown, id)?;
        let from = self.surface(reader, id);
        let dev = self.inspect.dev.as_ref().filter(|dev| dev.authored);
        (row.eligible
            && from.active()
            && !dev.is_some_and(|dev| from.closed(dev))
            && !self.unseen(reader, id))
        .then_some(row.mount)
    }

    /// Whether the nearest `visibility` around this node hides it.
    pub(super) fn unseen(&self, reader: &ReaderProjection, id: SlotId) -> bool {
        self.admitted.links().authored()
            && exact_core_plan::visibility::selected(self.admitted.used())
            && crate::publication::visibility::hidden(reader, id)
    }

    /// A menu, or another popover whose app listens for it to open and close.
    fn opens(&self, row: &TextNode) -> bool {
        auto_menu(&row.properties)
            || row
                .properties
                .carried()
                .is_some_and(|set| nonempty(set.get(PropId::Popover as u16)).is_some())
                && self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.handler(row.id, EventKind::Toggle).is_some())
    }

    fn popover_open(&self, root: &TextNode) -> bool {
        self.opened_in_test(root).is_some()
    }

    /// The place of a popover among those that this test has open, from the back.
    pub(crate) fn opened_in_test(&self, root: &TextNode) -> Option<usize> {
        let dev = self.inspect.dev.as_ref()?;
        let mount = (root.id, root.mount_generation);
        let mut open = dev.open_panels.iter().chain(&dev.open_menu);
        open.position(|open| *open == mount)
    }

    /// Open or close a popover and send each `toggle` that follows. An automatic popover
    /// first closes every other one that contains neither it nor its invoker.
    pub(super) fn show_popover(
        &mut self,
        root: &TextNode,
        invoker: Option<SlotId>,
        show: bool,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        // A handler of the same press can have removed it.
        if !self.still_mounted(root) {
            return Verdict::Accepted;
        }
        let mount = (root.id, root.mount_generation);
        let mut changed = Vec::new();
        if show && !manual(&root.properties) {
            changed = self.close_popovers(&[Some(root.id), invoker], mount);
        }
        if show != self.popover_open(root) {
            let dev = self.inspect.dev.as_mut().expect("authored test");
            if auto_menu(&root.properties) {
                dev.open_menu = show.then_some(mount);
            } else if show {
                dev.open_panels.push(mount);
            } else {
                dev.open_panels.retain(|open| *open != mount);
            }
            changed.push((mount, show));
        }
        self.send_toggles(changed, writes)
    }

    /// Close the open popovers that hold none of these nodes, except `keep` and manual ones.
    pub(super) fn close_popovers(
        &mut self,
        inside: &[Option<SlotId>],
        keep: Mount,
    ) -> Vec<(Mount, bool)> {
        let session = self.session.as_ref().expect("open test");
        let reader = session.reader();
        let contains = |mount: &Mount| {
            *mount == keep
                || inside
                    .iter()
                    .flatten()
                    .any(|&id| reader.ancestor(id, |slot| slot == mount.0).is_some())
        };
        let dev = self.inspect.dev.as_mut().expect("authored test");
        let mut closed = Vec::new();
        dev.open_panels.retain(|mount| {
            let row = reader.get(mount.0);
            let stays = row.is_some_and(|row| manual(&row.properties)) || contains(mount);
            if !stays {
                closed.push((*mount, false));
            }
            stays
        });
        // The driver holds one menu open, so a submenu takes its parent's place.
        if let Some(menu) = dev.open_menu.filter(|menu| *menu != keep) {
            if !contains(&menu) {
                dev.open_menu = None;
                closed.push((menu, false));
            }
        }
        closed
    }

    pub(super) fn send_toggles(
        &mut self,
        changed: Vec<(Mount, bool)>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        for ((id, generation), open) in changed {
            let session = self.session.as_ref().expect("open test");
            let mounted = session.reader().get(id).map(|row| row.mount_generation);
            if mounted != Some(generation) || session.handler(id, EventKind::Toggle).is_none() {
                continue;
            }
            let states = if open {
                ["closed", "open"]
            } else {
                ["open", "closed"]
            };
            let event = Data::record(states.map(Data::str).into());
            let verdict = self.deliver_action(id, EventKind::Toggle, Some(event), writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
        }
        Verdict::Accepted
    }

    /// Run the popover commands of an app that listens for `toggle`. Others wait for a host.
    pub(super) fn settle_popovers(&mut self, writes: &mut Vec<Write>) -> Result<bool, Verdict> {
        if !self.admitted.used().contains_key("handlers.event.toggle") {
            return Ok(false);
        }
        let session = self.session.as_mut().expect("open test");
        let commands = session.drain_command_overloads(|name, _| {
            matches!(name, "showPopover" | "hidePopover" | "togglePopover")
        });
        let any = !commands.is_empty();
        for (name, args) in commands {
            let args = match args.as_slice() {
                [Data::Record(_), ids @ ..] | [Data::Number(_), Data::Number(_), ids @ ..] => ids,
                ids => ids,
            };
            let targets = self.command_targets();
            let slot = |arg: Option<&Data>| Some(targets.get(arg?.as_str()?)?.slot);
            let reader = self.session.as_ref().expect("open test").reader();
            let root = slot(args.first()).and_then(|slot| reader.get(slot));
            let Some(root) = root.filter(|row| self.opens(row)) else {
                continue;
            };
            let show = match name.as_str() {
                "showPopover" => true,
                "hidePopover" => false,
                _ => !self.popover_open(&root),
            };
            match self.show_popover(&root, slot(args.get(1)), show, writes) {
                Verdict::Accepted => {}
                refused => return Err(refused),
            }
        }
        Ok(any)
    }

    /// A visible control can still be disabled. Dispatch checks that separately.
    pub(crate) fn visible_mount(&self, id: SlotId) -> Option<u32> {
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let mount = self.shown_mount(&reader, &shown, id)?;
        (!self.covers(id, reader.get(id)?.number)).then_some(mount)
    }

    pub(crate) fn focusable_mount(&self, id: SlotId) -> Option<u32> {
        let reader = self.session.as_ref()?.reader();
        if self.slot_inert(&reader, id) || self.view.slot_disabled(&reader, id) {
            return None;
        }
        self.visible_mount(id)
    }

    pub(crate) fn authored_back(&mut self, writes: &mut Vec<Write>) -> Option<Verdict> {
        if !self.authored_test() {
            return None;
        }
        let reader = self.session.as_ref()?.reader();
        while let Some(name) = self.top_modal().map(str::to_owned) {
            let dialog = self
                .mounted_slots(&reader)
                .filter_map(|slot| reader.get(slot))
                .find(|row| {
                    row.properties
                        .string(StringProperty::Id)
                        .is_some_and(|id| id == name.as_str())
                        && self.dialog_target(&row.properties, true)
                        && !self.slot_inert(&reader, row.id)
                        && self.visible_mount(row.id).is_some()
                });
            let Some(dialog) = dialog else {
                // A mounted dialog can still be hidden or inert.
                self.close_terminal_modal_silently(&name);
                continue;
            };
            if dialog.properties.carried().is_some_and(|set| {
                nonempty(set.get(PropId::Closedby as u16)).is_some_and(|v| *v == "none")
            }) {
                return Some(Verdict::Accepted);
            }
            return self.authored_dialog(&dialog, &dialog, name, None, writes);
        }
        None
    }

    fn authored_dialog(
        &mut self,
        invoker: &TextNode,
        dialog: &TextNode,
        name: String,
        command: Option<String>,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        let input = exact_engine_api::DialogInput {
            release: None,
            command,
            name,
            dialog: dialog.number,
            generation: self.slot_generation(dialog.id)?,
            top: self.top_modal().map(str::to_owned),
        };
        // Earlier showModal and close calls have already updated the live stack.
        self.take_terminal_dialog_change();
        Some(self.dispatch_dialog(invoker.id, &input, writes, |engine| {
            engine.covers(invoker.id, invoker.number)
        }))
    }

    pub(crate) fn authored_activation(
        &mut self,
        id: SlotId,
        event: &Event,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        if const { SELECT & exact_core_plan::CARRIED == 0 } {
            return None;
        }
        self.inspect.dev.as_ref().filter(|dev| dev.authored)?;
        if matches!(event, Event::Enter { .. }) {
            let session = self.session.as_ref()?;
            let site = self.view.sites.site(session.core(), id);
            if !matches!(site, Some((Kind::Field, _)))
                || session.handler(id, EventKind::Submit).is_none()
                || session.handler(id, EventKind::Key).is_some()
                || self.focusable_mount(id).is_none()
            {
                return Some(Verdict::Dropped);
            }
            return Some(self.deliver_action(id, EventKind::Submit, None, writes));
        }
        let menu = match *event {
            Event::ContextMenu { at, .. } => Some(at),
            _ => None,
        };
        if menu.is_none() && self.authored_kind(id, EventKind::Press) == EventKind::Focus {
            return Some(match self.focus_mount(id) {
                Some(target) => self.transfer_focus(Some(target), writes),
                None => Verdict::Dropped,
            });
        }
        let row = self.session.as_ref()?.reader().get(id)?;
        let place = if menu_only(&row.properties) {
            row.layout.and_then(|layout| layout.parent)
        } else {
            Some(id)
        };
        if place.is_some_and(|place| self.visible_mount(place).is_none()) {
            return Some(Verdict::Dropped);
        }
        if let Some(at) = menu {
            return self.authored_menu(id, at, writes);
        }
        if matches!(event, Event::Press { .. }) {
            if let Some(verdict) = self.deliver_view_message(id, EventKind::Press, None, writes) {
                return Some(verdict);
            }
        }
        let session = self.session.as_ref()?;
        let reader = session.reader();
        let button = reader.get(id)?;
        let columns = button.properties.carried();
        let set = columns.as_ref()?;
        let from = self.surface(&reader, id);
        if let Some(name) = nonempty(set.get(PropId::Commandfor as u16)) {
            let command = nonempty(set.get(PropId::Command as u16))?;
            let show = command.with_str(|s| match s.to_ascii_lowercase().as_str() {
                "show-popover" => Some(Some(true)),
                "hide-popover" => Some(Some(false)),
                "toggle-popover" => Some(None),
                _ => None,
            });
            if let Some(show) = show {
                let listens = |row: &TextNode| session.handler(row.id, EventKind::Toggle).is_some();
                let root = from.target(name, |row| self.opens(row) && listens(row))?;
                return self.invoke_popover(&button, &root, show, writes);
            }
            if !command.with_str(|s| matches!(s, "show-modal" | "close" | "request-close")) {
                return None;
            }
            let dialog = from
                .dialog
                .and_then(|(slot, _)| reader.get(slot))
                .filter(|row| row.properties.string(StringProperty::Id).as_ref() == Some(name))
                .or_else(|| {
                    let (_, scene) = self.read_scene().ok()?;
                    from.named(name)
                        .find(|row| !scene.navigation_covered(row.number))
                })?;
            return self.authored_dialog(
                &button,
                &dialog,
                name.try_string().ok()?,
                Some(command.try_string().ok()?),
                writes,
            );
        }
        let name = nonempty(set.get(PropId::Popovertarget as u16))?;
        let root = from.target(name, |row| self.opens(row))?;
        let show = match set.get(PropId::Popovertargetaction as u16) {
            Some(Value::Str(a)) if a.with_str(|s| s.eq_ignore_ascii_case("show")) => Some(true),
            Some(Value::Str(a)) if a.with_str(is_popover_hide_action) => Some(false),
            _ => None,
        };
        self.invoke_popover(&button, &root, show, writes)
    }

    /// Press the button, then open, close or switch its popover. An element that is no button
    /// and an inert popover leave only the press, which is `None` here.
    fn invoke_popover(
        &mut self,
        button: &TextNode,
        root: &TextNode,
        show: Option<bool>,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        let id = button.id;
        let session = self.session.as_ref()?;
        let has_press = session.handler(id, EventKind::Press).is_some();
        if !matches!(
            self.view.sites.site(session.core(), id),
            Some((Kind::Button | Kind::Pressable, _))
        ) || self.slot_inert(&session.reader(), root.id)
        {
            return (!has_press).then_some(Verdict::CommitRefused);
        }
        let show = show.unwrap_or_else(|| !self.popover_open(root));
        if has_press {
            let verdict = self.deliver_action(id, EventKind::Press, None, writes);
            // On the web, a button that is gone after its own press has no popover.
            if verdict != Verdict::Accepted || !self.still_mounted(button) {
                return Some(verdict);
            }
        }
        Some(self.show_popover(root, Some(id), show, writes))
    }

    fn still_mounted(&self, node: &TextNode) -> bool {
        let session = self.session.as_ref().expect("open test");
        let now = session.reader().get(node.id);
        now.is_some_and(|row| row.mount_generation == node.mount_generation)
    }
}

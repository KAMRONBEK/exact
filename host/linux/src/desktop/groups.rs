//! One Tab stop and arrow keys in each keyboard group of a GTK window (LLP 1172.011 E6).
use super::recovery::{mounted, read, Group};
use super::*;
use crate::focus_group::{Choices, Move, Typed};
use exact_core_engine::recovery::{recovery_order, GroupKeys};
use futures_channel::oneshot;
use glib::Propagation::{Proceed, Stop};
use gtk4::prelude::GtkWindowExt;
use gtk4::DirectionType;
use std::collections::HashSet;
use std::sync::Arc;

pub(super) fn seek(
    engine: &mut exact_core_engine::CoreEngine,
    target: Target,
    text: &str,
    typing: bool,
) -> Option<u32> {
    engine.seek_choice(target.node, text, typing, exact_scene::choices::starts)
}

pub(super) fn tell(found: worker::Found, item: Option<u32>, focused: u32) {
    if let Some(found) = found {
        let _ = found.send(item.is_some_and(|item| item != focused));
    }
}

/// Focus the item and bring its row into view. A row that was just mounted has no widget at its
/// place yet, so the list moves to where the engine has the row. The focus comes first, since
/// taking it scrolls to the place that the widget has.
pub(super) fn destination(
    engine: &exact_core_engine::CoreEngine,
    node: u32,
) -> impl Iterator<Item = (u32, crate::host::Aimed)> {
    use crate::host::{reveal::choice_aim, Aimed};
    let row = choice_aim(engine, node).map(|(list, aim)| (list, Aimed::ScrollWithin(aim)));
    std::iter::once((node, Aimed::Focus)).chain(row)
}

/// What survives a change of page: the node and its generation.
pub(super) type Node = (u32, u32);

pub(super) fn node(t: Target) -> Node {
    (t.node, t.generation)
}

/// What the controls of a frame say about its groups.
#[derive(Default)]
pub(super) struct Facts {
    owners: Vec<(Target, GroupKeys, bool)>,
    /// The items of the listboxes and the trees among them.
    items: HashMap<Target, Arc<Choices>>,
    selected: HashSet<Target>,
    /// The sides of each control of a page with a grid, and the left edge of its content. A widget
    /// has none before its first layout.
    sides: HashMap<Target, ((i32, i32), i32)>,
}

impl Facts {
    fn read(controls: &[Control]) -> Self {
        let owners = controls.iter();
        let owners: Vec<_> = owners
            .filter_map(|c| Some((c.target, c.keys?, c.rtl)))
            .collect();
        let selected = |c: &&Control| recovery::selected(c);
        let selected = match owners.is_empty() {
            true => HashSet::new(),
            false => controls.iter().filter(selected).map(|c| c.target).collect(),
        };
        let items = controls.iter();
        let items = items.filter_map(|c| Some((c.target, c.items.clone()?)));
        let mut sides = HashMap::new();
        if owners.iter().any(|(_, keys, _)| *keys == GroupKeys::Grid) {
            for c in controls {
                let around = c.parent.and_then(|p| sides.get(&p));
                let left = around.map_or(0, |&(_, inside)| inside) + c.rect.x;
                sides.insert(c.target, ((left, left + c.rect.w), c.content_left(left)));
            }
        }
        Self {
            owners,
            items: items.collect(),
            selected,
            sides,
        }
    }
}

/// A group on display.
pub(super) struct Shown {
    owner: Target,
    keys: GroupKeys,
    items: Option<Arc<Choices>>,
    rtl: bool,
    pub(super) group: Group,
    /// The widgets of the stops of the group, and those of its hidden members.
    pub(super) stops: Vec<Widget>,
    hidden: Vec<Widget>,
    /// The member that had the focus last. A group behind a dialog keeps it.
    last: Option<Node>,
    /// A dialog covers the group.
    behind: bool,
}

impl Shown {
    fn position(&self, at: Node) -> Option<usize> {
        self.group.stops.iter().position(|&t| node(t) == at)
    }

    /// The neighbour of the member at `at` that takes its place, of those that `stays` names.
    fn nearest(&self, at: Node, stays: impl Fn(&Node) -> bool) -> Option<Node> {
        let order = recovery_order(&self.group.cells, self.position(at)?).into_iter();
        let mut order = order.map(|i| node(self.group.stops[i]));
        order.find(stays)
    }

    /// Where Tab enters the group.
    fn stop(&self, focus: Option<&Widget>) -> Option<usize> {
        let focused = focus.and_then(|f| self.stops.iter().position(|w| w == f));
        let last = || self.last.and_then(|at| self.position(at));
        let stop = focused.or(self.group.entry()).or_else(last);
        // A member can hide after the frame that showed it.
        let shows = |i: &usize| !native::concealed(&self.stops[*i]);
        let first = || (0..self.stops.len()).find(shows);
        stop.filter(shows).or_else(first)
    }

    /// Whether only a row that is not mounted can have an item for Tab.
    fn elsewhere(&self) -> bool {
        let more = self.items.as_ref().is_some_and(|items| items.more());
        more && !self.behind && self.stop(None).is_none()
    }
}

#[derive(Default)]
pub(super) struct Groups {
    pub(super) shown: RefCell<Vec<Shown>>,
    /// An action of the app hears the keys first, and gives them to [`Groups::press`].
    pub heard: Cell<bool>,
    typed: RefCell<Typed>,
    input: Option<Sender<Action>>,
    /// Hears whether the engine found the item that a key asked for.
    sought: Cell<Option<oneshot::Receiver<bool>>>,
    /// Ends when an item gets the focus. GTK gives it to the window for a while when the item that
    /// had it goes.
    landing: Cell<Option<oneshot::Sender<()>>>,
    /// The groups where the last Tab has found no item, and whether it goes on from them now.
    empty: RefCell<Vec<Node>>,
    going_on: Cell<bool>,
    pub(super) places: places::Places,
    #[cfg(test)]
    pub scans: Cell<usize>,
    /// Searches for the last member of a group that shows again.
    #[cfg(test)]
    pub returns: Cell<usize>,
}

impl Groups {
    /// Only an app that can have a group reads its controls.
    pub(super) fn facts(&self, controls: &[Control]) -> Facts {
        #[cfg(test)]
        self.scans.set(self.scans.get() + 1);
        Facts::read(controls)
    }

    /// Before the widgets change, remember a neighbour of each last member that goes. An open
    /// `dialog` turns off the members behind it for a while.
    pub(super) fn hold(&self, controls: &[Control], dialog: bool) {
        let mut shown = self.shown.borrow_mut();
        if shown.is_empty() {
            return;
        }
        let live = controls.iter().filter(|c| !recovery::passed(c));
        let mut live: HashSet<_> = live.map(|c| node(c.target)).collect();
        for off in recovery::passed_items(controls) {
            live.remove(&off);
        }
        for group in shown.iter_mut() {
            let Some(last) = group.last.filter(|last| !live.contains(last)) else {
                continue;
            };
            let next = group.nearest(last, |at| live.contains(at));
            let mut owners = controls.iter().filter(|c| c.target == group.owner);
            if next.is_some() || !dialog || owners.any(|c| c.modal) {
                group.last = next;
            }
        }
    }

    /// The group whose member at `at` had the focus last.
    pub(super) fn group_left_at(&self, at: Node) -> Option<Node> {
        let shown = self.shown.borrow();
        let group = shown.iter().find(|group| group.last == Some(at))?;
        Some(node(group.owner))
    }

    /// The member of a group where Tab returns to it.
    pub(super) fn last_of(&self, owner: Node) -> Option<Widget> {
        let shown = self.shown.borrow();
        let group = shown.iter().find(|group| node(group.owner) == owner)?;
        Some(group.stops[group.position(group.last?)?].clone())
    }

    pub(super) fn show(&self, facts: Facts, widgets: &HashMap<Target, Native>) {
        let mut shown = self.shown.borrow_mut();
        let mut old = std::mem::take(&mut *shown);
        if facts.owners.is_empty() {
            return;
        }
        let nodes = mounted(widgets);
        for (owner, keys, rtl) in facts.owners {
            let Some(native) = widgets.get(&owner) else {
                continue;
            };
            let selected = |t| facts.selected.contains(&t);
            let sides = |t| {
                let ((left, right), _) = facts.sides.get(&t).copied().unwrap_or_default();
                (left.into(), right.into())
            };
            let mut group = read(native, &nodes, selected, |t, _| sides(t));
            let items = facts.items.get(&owner).cloned();
            if let Some(items) = &items {
                group.choose(items, |&t| node(t));
            }
            let widget = |t: &Target| native::front(&widgets[t].widget).clone();
            let before = old.iter().position(|g| node(g.owner) == node(owner));
            let before = before.map(|at| old.swap_remove(at));
            let last = before.as_ref().and_then(|g| g.last);
            let behind = !native.widget.is_sensitive();
            let mut next = Shown {
                owner,
                keys,
                items: items.clone(),
                rtl,
                stops: group.stops.iter().map(widget).collect(),
                hidden: group.hidden.iter().map(widget).collect(),
                group,
                last,
                behind,
            };
            // Its `visibility` can have hidden the last member behind a dialog.
            let returns = before.as_ref().filter(|g| g.behind && !behind);
            if let (Some(before), Some(at)) = (returns, last) {
                #[cfg(test)]
                self.returns.set(self.returns.get() + 1);
                if next.position(at).is_none() {
                    next.last = before
                        .nearest(at, |at| next.position(*at).is_some())
                        .or(last);
                }
            }
            // A group behind a dialog has no stops. The last ones tell the neighbour of a member
            // that goes.
            shown.push(match before.filter(|_| behind) {
                Some(before) => Shown {
                    owner,
                    keys,
                    items,
                    rtl,
                    behind,
                    ..before
                },
                None => next,
            });
        }
    }

    fn remember(&self, window: &Window) {
        let Some(focus) = GtkWindowExt::focus(window) else {
            return;
        };
        self.places.restart();
        for group in self.shown.borrow_mut().iter_mut() {
            if let Some(at) = group.stops.iter().position(|w| *w == focus) {
                group.last = Some(node(group.group.stops[at]));
                self.landing.take();
            }
        }
    }

    /// The keys of a listbox or a tree. None leaves the key to the other groups.
    fn choose(
        &self,
        window: &Window,
        name: &str,
        held: gdk::ModifierType,
        repeat: bool,
    ) -> Option<bool> {
        let shift = held == gdk::ModifierType::SHIFT_MASK;
        let focus = GtkWindowExt::focus(window).filter(|_| shift || held.is_empty())?;
        let shown = self.shown.borrow();
        let (group, at) =
            (shown.iter()).find_map(|g| Some((g, g.stops.iter().position(|w| *w == focus)?)))?;
        let items = group.items.as_ref()?;
        let stops = &group.group.stops;
        let request = |action: &dyn Fn(worker::Found) -> Action| {
            let (found, sought) = oneshot::channel();
            if let Some(tx) = &self.input {
                let _ = tx.send(action(Some(found)));
            }
            // Only the loop that gives the keys to an action first waits for it.
            self.sought.set(Some(sought).filter(|_| self.heard.get()));
            window.set_focus_visible(true);
            Some(true)
        };
        let seek = items.window_key(node(stops[at]), name, shift, &mut self.typed.borrow_mut());
        if let Some((text, typing)) = seek {
            return request(&|found| Action::Choice(stops[at], text.clone(), typing, found));
        }
        // A member can hide after the frame that showed it.
        let shows = |i: &usize| *i == at || !native::concealed(&group.stops[*i]);
        let nodes = (0..stops.len()).filter(shows).map(|i| node(stops[i]));
        let stop = stops[at].node;
        let choice = items.press(
            nodes,
            node(stops[at]),
            name,
            shift,
            &mut self.typed.borrow_mut(),
        );
        let next = match choice {
            Move::Ignore => return None,
            Move::Reach(stops, reach) => {
                return request(&|found| {
                    Action::Reach(group.owner, stop, stops.clone(), reach.clone(), found)
                });
            }
            Move::Focus(next) => {
                let next = stops.iter().position(|t| t.node == next);
                next.map(|i| group.stops[i].clone())
            }
            Move::Press => None,
        };
        // A move of the focus reads the groups again.
        drop(shown);
        match next {
            Some(next) => {
                next.grab_focus();
            }
            // A key that stays down opens a branch once.
            None if repeat => {}
            None => native::press(&focus),
        }
        window.set_focus_visible(true);
        Some(true)
    }

    /// Wait until the item that the last key asked for has the focus. The next key starts from it,
    /// and the engine can already have retired the item before it.
    pub(super) async fn landed(&self) {
        let Some(sought) = self.sought.take() else {
            return;
        };
        let (landing, landed) = oneshot::channel();
        self.landing.set(Some(landing));
        if sought.await == Ok(true) {
            // The item can go before its frame, so the focus stays.
            let _ = glib::future_with_timeout(std::time::Duration::from_secs(1), landed).await;
        }
    }

    /// Whether the group of the focused control can use the key.
    pub(super) fn takes(&self, window: &Window, key: gdk::Key) -> bool {
        let name = keydown::editing_name(key).unwrap_or_default();
        let step = crate::focus_group::step(&name).is_some();
        let focus = GtkWindowExt::focus(window);
        let shown = self.shown.borrow();
        let mut groups = shown.iter();
        let group = focus.and_then(|f| groups.find(|g| g.stops.contains(&f)));
        group.is_some_and(|g| step || g.items.is_some() && name.chars().count() == 1)
    }

    /// Moves the focus within its group. False leaves the key to the focused control. `repeat` says
    /// that the key stays down.
    pub(super) fn press(
        &self,
        window: &Window,
        key: gdk::Key,
        mods: gdk::ModifierType,
        repeat: bool,
    ) -> bool {
        let Some(name) = keydown::editing_name(key) else {
            return false;
        };
        let held = mods & gtk4::accelerator_get_default_mod_mask();
        if let Some(done) = self.choose(window, &name, held, repeat) {
            return done;
        }
        let Some(step) = crate::focus_group::step(&name) else {
            return false;
        };
        let control = held == gdk::ModifierType::CONTROL_MASK;
        let Some(focus) = GtkWindowExt::focus(window).filter(|_| control || held.is_empty()) else {
            return false;
        };
        // A move of the focus reads the groups again.
        let next: Option<(Vec<_>, bool)> = self.shown.borrow().iter().find_map(|group| {
            if group.items.is_some() {
                return None;
            }
            let at = group.stops.iter().position(|w| *w == focus)?;
            let order = group
                .group
                .order(at, group.keys, step, control, group.rtl)?;
            Some((
                order.into_iter().map(|i| group.stops[i].clone()).collect(),
                group.group.radio(),
            ))
        });
        let Some((next, radio)) = next else {
            return false;
        };
        let moved = next.iter().find(|w| w.grab_focus());
        if let Some(widget) = moved.filter(|_| radio) {
            native::press(widget);
        }
        window.set_focus_visible(true);
        true
    }

    /// The groups where Tab has to ask the engine for an item.
    pub(super) fn elsewhere(&self) -> Vec<Target> {
        let (shown, empty) = (self.shown.borrow(), self.empty.borrow());
        let groups = shown.iter().filter(|g| !empty.contains(&node(g.owner)));
        groups.filter(|g| g.elsewhere()).map(|g| g.owner).collect()
    }

    pub(super) fn enter(&self, owner: Target, back: bool) {
        if let Some(tx) = &self.input {
            let _ = tx.send(Action::Enter(owner, back));
        }
    }

    /// The engine found no item in the group, so Tab goes on.
    pub(super) fn tab_on(&self, window: &Window, owner: u32, back: bool) {
        let shown = self.shown.borrow();
        let owner = shown.iter().find(|g| g.owner.node == owner);
        let Some(owner) = owner.map(|g| node(g.owner)) else {
            return;
        };
        // A move of the focus reads the groups again.
        drop(shown);
        self.empty.borrow_mut().push(owner);
        self.going_on.set(true);
        window.emit_move_focus(match back {
            true => DirectionType::TabBackward,
            false => DirectionType::TabForward,
        });
        self.going_on.set(false);
    }

    /// The members that Tab passes over.
    pub(super) fn passed(&self, window: &Window) -> Vec<Widget> {
        let focus = GtkWindowExt::focus(window);
        let mut passed = Vec::new();
        for group in self.shown.borrow().iter() {
            let stop = group.stop(focus.as_ref());
            let others = group
                .stops
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != stop);
            passed.extend(others.map(|(_, w)| w).chain(&group.hidden).cloned());
        }
        passed
    }

    /// GTK moves the focus past the members that are no Tab stop. They keep `can-focus` otherwise,
    /// for a click and for `focus(id)`. A GtkCheckButton takes the focus without `focusable`.
    ///
    /// GTK moves the focus by the arrows too. One that the group does not use stays on its member.
    fn moves(&self, window: &Window, page: &Widget, direction: DirectionType) -> bool {
        let focus = GtkWindowExt::focus(window);
        if !matches!(
            direction,
            DirectionType::TabForward | DirectionType::TabBackward
        ) {
            let shown = self.shown.borrow();
            let mut members = shown.iter().flat_map(|g| g.stops.iter().chain(&g.hidden));
            return focus.is_some_and(|f| members.any(|w| *w == f));
        }
        if !self.going_on.get() {
            self.empty.borrow_mut().clear();
        }
        if self.tab(window, page, direction) {
            return true;
        }
        let mut passed = self.passed(window);
        passed.retain(|w| w.can_focus() && Some(w) != focus.as_ref());
        if passed.is_empty() {
            return false;
        }
        passed.iter().for_each(|w| w.set_can_focus(false));
        window.child_focus(direction);
        passed.iter().for_each(|w| w.set_can_focus(true));
        true
    }
}

/// The keys that move the focus of a window.
pub(super) struct Keys {
    pub groups: Rc<Groups>,
    window: Window,
    keys: gtk4::EventControllerKey,
    signals: Option<[glib::SignalHandlerId; 2]>,
}

impl Keys {
    /// `page` is what holds the page and its dialog in the window.
    pub(super) fn attach(window: &Window, page: &impl IsA<Widget>, input: Sender<Action>) -> Self {
        let groups = Rc::new(Groups {
            input: Some(input),
            ..Groups::default()
        });
        let keys = gtk4::EventControllerKey::new();
        // A scroller around a grid takes Control+Home and Control+End.
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let arrows = groups.clone();
        let down = Rc::new(Cell::new(None));
        let held = down.clone();
        keys.connect_key_released(move |_, _, code, _| {
            if held.get() == Some(code) {
                held.set(None);
            }
        });
        keys.connect_key_pressed(move |keys, key, code, mods| {
            let window = keys.widget().and_downcast::<Window>();
            let window = window.filter(|_| !arrows.heard.get());
            let repeat = down.replace(Some(code)) == Some(code);
            match window.is_some_and(|w| arrows.press(&w, key, mods, repeat)) {
                true => Stop,
                false => Proceed,
            }
        });
        window.add_controller(keys.clone());
        let tabs = groups.clone();
        let page = page.as_ref().downgrade();
        let tab = window.connect_move_focus(move |window, direction| {
            let page = page.upgrade();
            if page.is_some_and(|page| tabs.moves(window, &page, direction)) {
                window.stop_signal_emission_by_name("move-focus");
            }
        });
        let focused = groups.clone();
        let focus = window.connect_focus_widget_notify(move |window| focused.remember(window));
        Self {
            groups,
            window: window.clone(),
            keys,
            signals: Some([tab, focus]),
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.window.remove_controller(&self.keys);
        for signal in self.signals.take().into_iter().flatten() {
            self.window.disconnect(signal);
        }
    }
}

#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const EXAMPLE: &str = include_str!("../../tests/desktop/groups.contract");

/// The pointer over the pad changes nothing but `aria-orientation`. A press would also move the
/// focus, for which the window is drawn again.
#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const TURNS: &str = r#"component App:
  state upright = true
  action turn(over: bool):
    upright = !over
  view:
    column:
      box width=200 height=60 hover=turn:
        text "Pad"
      row role="toolbar" aria-label="Tools" aria-orientation=(upright ? "vertical" : "horizontal"):
        button "One"
        button "Two"
"#;

#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const RADIOS: &str = r#"component App:
  state choice = "B"
  state log = "Picked"
  action pick(value: string):
    choice = value
    log = `${log} ${value}`
  view:
    column:
      button "Before"
      row role="radiogroup" aria-label="Size":
        box role="group" aria-selected=true:
          button "A" role="radio" aria-checked=(choice == "A") press=pick("A")
        button "B" role="radio" aria-checked=(choice == "B") press=pick("B")
        button "More"
      row role="group":
        button "C" role="radio" aria-checked=false
        button "D" role="radio" aria-checked=false press=pick("D")
      text log
"#;

/// `aria-disabled` on a button and around one, and two toolbars whose buttons are all off.
#[cfg(test)]
pub(super) const OFF: &str = r#"component App:
  state taken = ""
  action take(name: string):
    taken = name
  view:
    column:
      button "Pear" aria-disabled=true press=take("Pear")
      column role="group" aria-disabled=true:
        button "Plum" press=take("Plum")
      button "Fig" press=take("Fig")
      row role="toolbar" aria-label="Format":
        button "Bold" disabled=true
        button "Italic" disabled=true
      row role="toolbar" aria-label="Edit" aria-disabled=true:
        button "Undo"
      button "End"
      text `Took ${taken}`
"#;

/// The items of its list turn on when the pointer is over the pad. Nothing else takes the focus.
#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const LATER: &str = r#"component App:
  state open = false
  action enter(over: bool):
    open = true
  view:
    column:
      box width=200 height=60 hover=enter:
        text (open ? "Open" : "Pad")
      list role="listbox" aria-label="Towns" virtualized=true height=96 estimated-item-height=24:
        for n in range(200) key=n:
          button `Town ${n}` role="option" height=24 disabled=(n < 60 || !open)
"#;

/// Listboxes and trees. Each step has keys by their web names, or `@` and what takes a click,
/// then what has the focus after them, and what shows or goes.
#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) mod choices;

/// Each key in turn, and what has the focus after it.
#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const KEYS: &[(&str, &str)] = &[
    ("Tab", "Bold"),
    // Around the ends of the toolbar, past the disabled button, the field and the hidden button.
    ("Right", "Italic"),
    ("Right", "Code"),
    ("Right", "Bold"),
    // The other arrows stay on the control.
    ("Down", "Bold"),
    ("Up", "Bold"),
    ("shift+Down", "Bold"),
    ("Left", "Code"),
    ("Home", "Bold"),
    ("End", "Code"),
    ("Left", "Italic"),
    // The field is a stop of its own, and the toolbar has one more.
    ("Tab", "seed"),
    ("shift+Tab", "Italic"),
    ("Tab", "seed"),
    ("Tab", "Upper"),
    ("Down", "Lower"),
    ("Down", "Upper"),
    ("Up", "Lower"),
    ("Right", "Lower"),
    ("Left", "Lower"),
    // Tab enters a grid at its selected cell.
    ("Tab", "Day 4"),
    ("Right", "Day 6"),
    ("Right", "Day 6"),
    ("Up", "Day 3"),
    ("ctrl+Down", "Day 3"),
    ("Down", "Day 6"),
    ("Home", "Day 4"),
    ("End", "Day 6"),
    ("Left", "Day 4"),
    ("Up", "Day 1"),
    ("Right", "Day 2"),
    // The next row has no control in this column.
    ("Down", "Day 8"),
    ("Up", "Day 2"),
    ("ctrl+End", "Day 9"),
    ("ctrl+Home", "Day 1"),
    // A cell that is a link is a cell.
    ("Tab", "Left page"),
    ("Right", "Right page"),
    ("Right", "Right page"),
    ("Home", "Left page"),
    ("shift+Tab", "Day 4"),
    ("Tab", "Left page"),
    ("Tab", "Medium"),
    ("Left", "Thick"),
    ("Down", "Thin"),
    ("Tab", "Start"),
    ("Right", "Finish"),
    ("Right", "Start"),
    ("Tab", "Inside"),
    ("Left", "Within"),
    ("Tab", "Alpha"),
    ("shift+Tab", "Within"),
    ("Tab", "Alpha"),
    ("Right", "Beta"),
    ("Tab", "Drop"),
    ("shift+Tab", "Beta"),
    ("Tab", "Drop"),
    // It removes Beta, and Tab returns to the button that followed.
    ("space", "Drop"),
    ("shift+Tab", "Gamma"),
    // Tab goes around the window.
    ("Tab", "Drop"),
    ("Tab", "Before"),
    ("shift+Tab", "Drop"),
    ("Tab", "Before"),
];

#[cfg(all(test, feature = "context-menus"))]
mod tests;

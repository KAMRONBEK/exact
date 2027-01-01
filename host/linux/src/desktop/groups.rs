//! One Tab stop and arrow keys in each keyboard group of a GTK window (LLP 1172.011 E6).
use super::recovery::{mounted, read, Group};
use super::*;
use crate::focus_group::{Choices, Move, Typed};
use exact_core_engine::recovery::{recovery_order, GroupKeys};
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
    reply: Option<futures_channel::oneshot::Sender<Node>>,
) -> Option<u32> {
    let next = engine.seek_choice(target.node, text, typing, exact_scene::choices::starts);
    if let Some(reply) = reply {
        let at = next.and_then(|id| Some((id, engine.node_generation(id)?)));
        let _ = reply.send(at.unwrap_or_else(|| node(target)));
    }
    next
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
    fn stop(&self, focus: Option<&Widget>) -> usize {
        let focused = focus.and_then(|f| self.stops.iter().position(|w| w == f));
        let last = || self.last.and_then(|at| self.position(at));
        let stop = focused.or(self.group.entry()).or_else(last).unwrap_or(0);
        // A member can hide after the frame that showed it.
        let shows = |i: &usize| !native::concealed(&self.stops[*i]);
        let first = || (0..self.stops.len()).find(shows).unwrap_or(stop);
        Some(stop).filter(shows).unwrap_or_else(first)
    }
}

#[derive(Default)]
pub(super) struct Groups {
    pub(super) shown: RefCell<Vec<Shown>>,
    /// An action of the app hears the keys first, and gives them to [`Groups::press`].
    pub heard: Cell<bool>,
    pub(super) typed: RefCell<Typed>,
    input: Option<Sender<Action>>,
    /// What takes the focus to another row once an action of the app has heard the key. The row of
    /// the focused item can leave then.
    pub reach: RefCell<Option<Action>>,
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
        let live = controls.iter().filter(|c| c.enabled && !c.hidden);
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
            }
        }
    }

    /// The keys of a listbox or a tree. None leaves the key to the other groups.
    fn choose(&self, window: &Window, name: &str, held: gdk::ModifierType, by: By) -> Option<bool> {
        let shift = held == gdk::ModifierType::SHIFT_MASK;
        let focus = GtkWindowExt::focus(window).filter(|_| shift || held.is_empty())?;
        let shown = self.shown.borrow();
        let (group, at) =
            (shown.iter()).find_map(|g| Some((g, g.stops.iter().position(|w| *w == focus)?)))?;
        let items = group.items.as_ref()?;
        let stops = &group.group.stops;
        let request = |action| {
            if !by.presses {
                self.reach.replace(Some(action));
            } else if let Some(tx) = &self.input {
                let _ = tx.send(action);
            }
            window.set_focus_visible(true);
            Some(true)
        };
        let seek = items.window_key(node(stops[at]), name, shift, &mut self.typed.borrow_mut());
        if let Some((text, typing)) = seek {
            return request(Action::Choice(stops[at], text, typing, None));
        }
        let nodes = stops.iter().map(|&t| node(t));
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
                return request(Action::Reach(group.owner, stop, stops, reach));
            }
            Move::Focus(next) => {
                let next = stops.iter().position(|t| t.node == next);
                next.map(|i| group.stops[i].clone())
            }
            Move::Press if !by.presses => return Some(false),
            Move::Press => None,
        };
        // A move of the focus reads the groups again.
        drop(shown);
        match next {
            Some(next) => {
                next.grab_focus();
            }
            // A key that stays down opens a branch once.
            None if by.repeat => {}
            None => native::press(&focus),
        }
        window.set_focus_visible(true);
        Some(true)
    }

    /// Moves the focus within its group. False leaves the key to the focused control.
    pub(super) fn press(
        &self,
        window: &Window,
        key: gdk::Key,
        mods: gdk::ModifierType,
        by: By,
    ) -> bool {
        let Some(name) = keydown::editing_name(key) else {
            return false;
        };
        let held = mods & gtk4::accelerator_get_default_mod_mask();
        if let Some(done) = self.choose(window, &name, held, by) {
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
            if group.items.is_some() || group.group.radio() && !by.presses {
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

    /// The members that Tab passes over.
    pub(super) fn passed(&self, window: &Window) -> Vec<Widget> {
        let focus = GtkWindowExt::focus(window);
        let mut passed = Vec::new();
        for group in self.shown.borrow().iter() {
            let stop = group.stop(focus.as_ref());
            let others = group.stops.iter().enumerate().filter(|(i, _)| *i != stop);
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

/// How a key comes to a group.
#[derive(Clone, Copy)]
pub(super) struct By {
    /// The key can press an item or a radio button. An action of the app can first prevent that.
    pub presses: bool,
    /// The key stays down.
    pub repeat: bool,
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
            let by = By {
                presses: true,
                repeat: down.replace(Some(code)) == Some(code),
            };
            match window.is_some_and(|w| arrows.press(&w, key, mods, by)) {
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
mod tests {
    use super::*;
    use layers::tests::{in_window, labelled, Hand};

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn radio_arrows_respect_prevention_and_press_once_on_gtk() {
        let source = RADIOS.replace(
            "  view:\n    column:",
            r#"  action hear(key: string):
    if key == "ArrowLeft":
      preventDefault()
      log = "Stopped"
  view:
    column keydown=hear:"#,
        );
        let name = "groups::tests::radio_arrows_respect_prevention_and_press_once_on_gtk";
        in_window(name, contract::compile(&source).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            hand.focused("B").await;
            hand.key("Left").await;
            hand.shows("Stopped").await;
            hand.focused("B").await;
            hand.key("Right").await;
            hand.shows("Stopped A").await;
            hand.focused("A").await;
            hand.key("Tab").await;
            hand.focused("More").await;
            hand.key("shift+Tab").await;
            hand.focused("A").await;
            hand.click("1", "C").await;
            hand.focused("C").await;
            hand.key("Right").await;
            hand.shows("Stopped A D").await;
            hand.focused("D").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn keys_move_in_groups_on_gtk() {
        let name = "groups::tests::keys_move_in_groups_on_gtk";
        in_window(name, contract::compile(EXAMPLE).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            for &(key, name) in KEYS {
                hand.key(key).await;
                if key == "space" {
                    while labelled(hand.0.upcast_ref(), "Beta").is_some() {
                        glib::timeout_future(std::time::Duration::from_millis(20)).await;
                    }
                }
                hand.focused(name).await;
            }
            // A click still reaches a button that Tab passes over.
            hand.click("1", "Alpha").await;
            hand.focused("Alpha").await;
            hand.click("1", "Finish").await;
            hand.focused("Finish").await;
            hand.key("Tab").await;
            hand.focused("Alpha").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn keys_move_in_listboxes_and_trees_on_gtk() {
        let name = "groups::tests::keys_move_in_listboxes_and_trees_on_gtk";
        in_window(name, contract::compile(choices::PAGE).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            for step in choices::steps() {
                match step[0].strip_prefix('@') {
                    Some(name) => hand.click("1", name).await,
                    // The letters of a label follow each other without a pause.
                    None => hand.run(&[&["key"], &*choices::keys(&step)].concat()).await,
                }
                if let Some(text) = step.get(2).filter(|text| !text.is_empty()) {
                    hand.shows(text).await;
                }
                if let Some(text) = step.get(3) {
                    let gone = |window: &Window| labelled(window.upcast_ref(), text).is_none();
                    hand.eventually(gone).await;
                }
                hand.focused(&step[1]).await;
            }
            hand.0.close();
        });
    }

    /// Whether the scrollers around the focused widget show all of it.
    fn focus_in_view(window: &Window) -> bool {
        let Some(focus) = GtkWindowExt::focus(window) else {
            return false;
        };
        let above = |widget: &Widget| widget.parent();
        let ports = std::iter::successors(focus.parent(), above);
        let mut ports = ports.filter(|widget| widget.is::<gtk4::Viewport>());
        ports.all(|port| {
            let at = focus.compute_bounds(&port).unwrap();
            at.y() >= -0.5 && at.y() + at.height() <= port.height() as f32 + 0.5
        })
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn keys_reach_the_rows_that_are_not_mounted_on_gtk() {
        let name = "groups::tests::keys_reach_the_rows_that_are_not_mounted_on_gtk";
        in_window(name, contract::compile(choices::ROWS).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            for step in choices::row_steps() {
                hand.run(&[&["key"], &*choices::keys(&step)].concat()).await;
                hand.focused(&step[1]).await;
                hand.eventually(focus_in_view).await;
                if let Some(text) = step.get(2) {
                    hand.shows(text).await;
                }
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn an_app_hears_the_keys_that_reach_other_rows_on_gtk() {
        let source = r#"component App:
  state heard = ""
  action hear(key: string):
    heard = `${heard} ${key}`
  view:
    column keydown=hear:
      button "Before"
      list role="listbox" aria-label="Towns" virtualized=true height=100 estimated-item-height=24:
        for n in range(300) key=n:
          button (n == 200 ? "Edge" : `Town ${n}`) role="option" height=24
      text `Heard${heard}`
"#;
        let name = "groups::tests::an_app_hears_the_keys_that_reach_other_rows_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Town 0").await;
            hand.focused("Town 0").await;
            let mut heard = String::from("Heard");
            for (key, name) in [("End", "Town 299"), ("e", "Edge"), ("Home", "Town 0")] {
                hand.key(key).await;
                hand.focused(name).await;
                heard = format!("{heard} {key}");
                hand.shows(&heard).await;
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn keys_move_in_a_virtual_list_on_gtk() {
        let name = "groups::tests::keys_move_in_a_virtual_list_on_gtk";
        in_window(name, contract::compile(choices::FILES).unwrap(), async {
            let hand = Hand::opened("File 0").await;
            hand.click("1", "File 0").await;
            hand.focused("File 0").await;
            for (key, target) in choices::MOVES {
                hand.key(key).await;
                hand.focused(target).await;
                if key == "End" {
                    hand.shows("Endfile-498").await;
                }
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_held_arrow_opens_a_branch_once_and_an_action_can_prevent_it_on_gtk() {
        let source = r#"component App:
  state opened = false
  state turns = 0
  state locked = false
  state heard = ""
  action toggle:
    opened = !opened
    turns = turns + 1
  action lock:
    locked = true
  action hear(key: string):
    heard = `${heard} ${key}`
    if locked && key == "ArrowRight":
      preventDefault()
  view:
    column HEAR:
      button "Before"
      column role="tree" aria-label="Files":
        button "Folder" role="treeitem" aria-expanded=false press=toggle
        button "Readme" role="treeitem"
      button "Lock" press=lock
      text `Turns ${turns}`
      text `Heard${heard}`
"#;
        let name =
            "groups::tests::a_held_arrow_opens_a_branch_once_and_an_action_can_prevent_it_on_gtk";
        for hears in [false, true] {
            let source = source.replace(" HEAR", if hears { " keydown=hear" } else { "" });
            in_window(name, contract::compile(&source).unwrap(), async move {
                let hand = Hand::opened("Before").await;
                hand.click("1", "Folder").await;
                hand.focused("Folder").await;
                hand.shows("Turns 1").await;
                hand.run(&["keydown", "Right"]).await;
                // Longer than the delay before the display repeats a key.
                glib::timeout_future(std::time::Duration::from_millis(1200)).await;
                hand.run(&["keyup", "Right"]).await;
                hand.shows("Turns 2").await;
                hand.key("Down").await;
                hand.focused("Readme").await;
                hand.shows("Turns 2").await;
                if hears {
                    hand.click("1", "Lock").await;
                    hand.click("1", "Folder").await;
                    hand.shows("Turns 3").await;
                    hand.key("Right").await;
                    hand.key("Down").await;
                    hand.focused("Readme").await;
                    hand.shows("Turns 3").await;
                }
                hand.0.close();
            });
        }
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn an_app_hears_or_supplies_the_keys_of_a_group_on_gtk() {
        let source = r#"component App:
  state heard = ""
  state checked = false
  action hear(key: string):
    heard = `${heard} ${key}`
  action own(key: string):
    heard = `${heard} own-${key}`
  action up(key: string):
    heard = `${heard} up-${key}`
  view:
    column keydown=hear:
      button "Before"
      row role="toolbar" aria-label="Mirrored" direction="rtl":
        button "One"
        input type="checkbox" checked=checked aria-label="Check"
        button "Two"
      row role="toolbar" aria-label="Own" aria-orientation="vertical" keydown=own:
        button "First"
        button "Second"
      row role="toolbar" aria-label="Held":
        box keydown=own:
          button "Third"
        button "Fourth"
      row role="toolbar" aria-label="Released" keyup=up:
        button "Fifth"
        button "Sixth"
      column role="grid" aria-label="Log":
        list virtualized=true height=80 estimated-item-height=24:
          for n in range(300) key=n:
            row role="row" height=24:
              button `Line ${n}` role="gridcell" height=24
      text `Heard${heard}`
"#;
        let name = "groups::tests::an_app_hears_or_supplies_the_keys_of_a_group_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            hand.focused("One").await;
            // The action around the toolbar hears a key that moved the focus.
            hand.key("Right").await;
            hand.focused("Two").await;
            hand.shows("Heard Tab ArrowRight").await;
            hand.key("Right").await;
            hand.shows("Heard Tab ArrowRight ArrowRight").await;
            let focus = GtkWindowExt::focus(&hand.0).unwrap();
            assert!(focus.is::<gtk4::CheckButton>(), "{focus:?}");
            hand.key("Left").await;
            hand.focused("Two").await;
            hand.key("Home").await;
            hand.focused("One").await;
            // A group with an action of its own keeps a Tab stop on each button.
            for name in ["First", "Second", "Third", "Fourth", "Fifth", "Sixth"] {
                hand.key("Tab").await;
                hand.focused(name).await;
            }
            hand.key("Tab").await;
            hand.focused("Line 0").await;
            for n in 1..12 {
                // The list adds rows as it scrolls.
                hand.shows(&format!("Line {n}")).await;
                hand.key("Down").await;
                hand.focused(&format!("Line {n}")).await;
            }
            hand.click("1", "First").await;
            hand.focused("First").await;
            hand.key("Home").await;
            let moves = "Tab ArrowRight ArrowRight ArrowLeft Home Tab";
            let own = "own-Tab own-Tab own-Tab Tab Tab up-Tab";
            let down = " ArrowDown".repeat(11);
            hand.shows(&format!("Heard {moves} {own} Tab up-Tab{down} own-Home"))
                .await;
            hand.focused("First").await;
            let toolbar = labelled(hand.0.upcast_ref(), "First").unwrap();
            let toolbar = toolbar.ancestor(gtk4::Button::static_type()).unwrap();
            assert!(upright(&toolbar.parent().unwrap()));
            // A key pressed before the action has heard the last one still moves the focus.
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            hand.run(&["key", "Tab", "Right"]).await;
            hand.focused("Two").await;
            hand.0.close();
        });
    }

    /// Whether assistive technology reads a vertical orientation.
    fn upright(widget: &Widget) -> bool {
        use gtk4::ffi;
        // SAFETY: GTK takes one orientation for this property and returns null when it matches.
        let wrong: Option<glib::GString> = unsafe {
            glib::translate::from_glib_full(ffi::gtk_test_accessible_check_property(
                widget.upcast_ref::<gtk4::Accessible>().as_ptr(),
                ffi::GTK_ACCESSIBLE_PROPERTY_ORIENTATION,
                ffi::GTK_ORIENTATION_VERTICAL,
            ))
        };
        wrong.is_none()
    }

    /// GTK takes Tab around the window and shows the focus once the key is up.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_goes_around_a_window_with_a_toolbar_on_gtk() {
        let source = r#"component App:
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic"
"#;
        let name = "groups::tests::tab_goes_around_a_window_with_a_toolbar_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Before").await;
            for (from, key, to) in [
                ("Before", "Tab", "Bold"),
                ("Before", "shift+Tab", "Bold"),
                ("Italic", "Tab", "Before"),
                ("Italic", "shift+Tab", "Before"),
            ] {
                hand.click("1", from).await;
                hand.focused(from).await;
                hand.0.set_focus_visible(false);
                hand.key(key).await;
                hand.focused(to).await;
                hand.eventually(|window| window.gets_focus_visible()).await;
            }
            hand.0.close();
        });
    }

    /// The cells stay in their columns when one row scrolls sideways, which starts at its right end.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_right_to_left_grid_moves_by_what_shows_on_gtk() {
        let source = r#"component App:
  view:
    column width=200 direction="rtl":
      scroll role="grid" aria-label="Wide" overflow-x="hidden" overflow-y="auto" height=120 align-items="flex-start":
        row role="row" width=300 height=40:
          for name in ["One", "Two"] key=name:
            button name role="gridcell" width=100 height=30
        scroll role="row" display="flex" flex-direction="row" overflow-x="auto" overflow-y="hidden" width=200 height=40:
          for name in ["Three", "Four", "Five"] key=name:
            button name role="gridcell" width=100 height=30 flex-shrink=0
"#;
        let name = "groups::tests::a_right_to_left_grid_moves_by_what_shows_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("One").await;
            // The grid itself has nothing to its left, so its view keeps the left end.
            let view = labelled(hand.0.upcast_ref(), "One").unwrap();
            let view = view.ancestor(gtk4::Viewport::static_type()).unwrap();
            assert_eq!(view.direction(), gtk4::TextDirection::Ltr);
            hand.click("1", "One").await;
            for (key, name) in [
                ("Left", "Two"),
                ("Right", "One"),
                ("Down", "Three"),
                ("Left", "Four"),
                ("Up", "Two"),
            ] {
                hand.key(key).await;
                hand.focused(name).await;
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_toolbar_whose_controls_were_all_off_starts_again_on_gtk() {
        let source = r#"component App:
  state busy = false
  action turn:
    busy = !busy
  view:
    column:
      row role="toolbar" aria-label="Format":
        button "Bold" disabled=busy
        button "Italic" disabled=busy
      button "Turn" press=turn
      text (busy ? "Busy" : "Ready")
"#;
        let name = "groups::tests::a_toolbar_whose_controls_were_all_off_starts_again_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Ready").await;
            hand.click("1", "Italic").await;
            hand.focused("Italic").await;
            hand.key("Tab").await;
            hand.focused("Turn").await;
            hand.key("space").await;
            hand.shows("Busy").await;
            hand.key("space").await;
            hand.shows("Ready").await;
            hand.key("shift+Tab").await;
            hand.focused("Bold").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_toolbar_that_turns_has_the_other_arrows_on_gtk() {
        let name = "groups::tests::a_toolbar_that_turns_has_the_other_arrows_on_gtk";
        in_window(name, contract::compile(TURNS).unwrap(), async {
            let hand = Hand::opened("Pad").await;
            hand.click("1", "One").await;
            hand.focused("One").await;
            let toolbar = |window: &Window| {
                let button = labelled(window.upcast_ref(), "One").unwrap();
                let button = button.ancestor(gtk4::Button::static_type()).unwrap();
                button.parent().unwrap()
            };
            assert!(upright(&toolbar(&hand.0)));
            hand.key("Down").await;
            hand.focused("Two").await;
            let pad = labelled(hand.0.upcast_ref(), "Pad").unwrap();
            hand.over(&pad, 0.5, &[]).await;
            hand.eventually(|window| !upright(&toolbar(window))).await;
            hand.key("Down").await;
            hand.key("Right").await;
            hand.focused("One").await;
            hand.0.close();
        });
    }

    /// A page with a list to reorder has a Tab order of its own.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_enters_a_toolbar_beside_a_reorder_list_on_gtk() {
        let source = r#"component App:
  state rows = ["One", "Two"]
  state checked = false
  action move(item: string, before: option<string>):
    rows = rows
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        input type="checkbox" checked=checked aria-label="Check"
        button "Bold"
      button "After"
      list id="rows" virtualized=true reorderdrop=move height=100 estimated-item-height=44:
        for name in rows key=name:
          row height=44:
            box reorderFor="rows" width=44 height=44 touch-action="none" aria-label="Move"
            text name
"#;
        let name = "groups::tests::tab_enters_a_toolbar_beside_a_reorder_list_on_gtk";
        let run = |app: api::App, plan| {
            start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
        };
        let hand = async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            let checked = |window: &Window| {
                GtkWindowExt::focus(window).is_some_and(|w| w.is::<gtk4::CheckButton>())
            };
            hand.key("Tab").await;
            hand.eventually(checked).await;
            hand.key("Tab").await;
            hand.focused("After").await;
            hand.key("shift+Tab").await;
            hand.eventually(checked).await;
            hand.key("Right").await;
            hand.focused("Bold").await;
            hand.key("shift+Tab").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            hand.focused("Bold").await;
            hand.0.close();
        };
        layers::tests::in_app(name, contract::compile(source).unwrap(), hand, run);
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_toolbar_behind_a_dialog_keeps_its_tab_stop_on_gtk() {
        let source = r#"component App:
  action ask:
    showModal("card")
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic"
      button "Ask" press=ask
      dialog id="card" aria-label="Card" width=200:
        button "Inside"
"#;
        let name = "groups::tests::a_toolbar_behind_a_dialog_keeps_its_tab_stop_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            for (key, name) in [
                ("Tab", "Bold"),
                ("Right", "Italic"),
                ("Tab", "Ask"),
                ("space", "Inside"),
                ("Escape", "Ask"),
                ("shift+Tab", "Italic"),
            ] {
                hand.key(key).await;
                hand.focused(name).await;
            }
            hand.0.close();
        });
    }

    const SOURCE: &str = r#"component App:
  state rows = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
  state pending: number? = none
  derive target = match pending { case some(row) => row, case none => 0 }
  action ask(row: number):
    pending = some(row)
  action finish(choice: string?):
    if choice == some("remove"):
      rows = rows.filter(row => row != target)
  view:
    column:
      list virtualized=true height=400 estimated-item-height=36:
        for row in rows key=row:
          row height=36:
            text `Row ${row}`
            button `Delete ${row}` press=ask(row)
      dialog id="confirm" role="alertdialog" bind=pending close=finish aria-label="Delete the row?":
        button "Remove" value="remove" commandfor="confirm" command="close"
        button "Cancel" commandfor="confirm" command="close"
"#;

    /// What holds the rows, or `column`.
    const LIST: &str = "list virtualized=true height=400 estimated-item-height=36";

    const ROWS: Steps = &[
        ("Delete 2", "shift+Tab", "Delete 1"),
        ("Delete 5", "Tab", "Delete 6"),
        ("Delete 7", "shift+Tab", "Delete 6"),
        ("Delete 10", "Tab", "Delete 1"),
    ];

    /// The row to delete, then a key, and what has the focus after it.
    type Steps = &'static [(&'static str, &'static str, &'static str)];

    fn delete(name: &str, source: &str, steps: Steps) {
        in_window(name, contract::compile(source).unwrap(), async move {
            let hand = Hand::opened("Delete 1").await;
            for &(row, key, next) in steps {
                hand.click("1", row).await;
                hand.focused("Remove").await;
                hand.key("space").await;
                while labelled(hand.0.upcast_ref(), row).is_some() {
                    glib::timeout_future(std::time::Duration::from_millis(20)).await;
                }
                hand.key(key).await;
                hand.focused(next).await;
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_tab_goes_on_from_a_row_that_its_dialog_deleted_on_gtk() {
        let name = "groups::tests::seeded_tab_goes_on_from_a_row_that_its_dialog_deleted_on_gtk";
        delete(name, &SOURCE.replace(LIST, "column"), ROWS);
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_goes_on_from_a_list_row_that_its_dialog_deleted_on_gtk() {
        let name = "groups::tests::tab_goes_on_from_a_list_row_that_its_dialog_deleted_on_gtk";
        delete(name, SOURCE, ROWS);
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_tab_goes_around_to_the_place_of_a_deleted_row_on_gtk() {
        let name = "groups::tests::seeded_tab_goes_around_to_the_place_of_a_deleted_row_on_gtk";
        let source = SOURCE.replace("4, 5, 6, 7, 8, 9, 10]", "4]");
        let steps = &[
            ("Delete 1", "shift+Tab", "Delete 4"),
            ("Delete 3", "Tab", "Delete 4"),
            ("Delete 4", "Tab", "Delete 2"),
        ];
        delete(name, &source, steps);
    }

    /// The list paints these rows itself, and has no label for them.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_tab_goes_on_from_a_deleted_row_of_a_painted_list_on_gtk() {
        let source = r##"component App:
  state rows = [1, 2, 3, 4, 5, 6, 7, 8, 9]
  state pending: number? = none
  derive target = match pending { case some(row) => row, case none => 0 }
  action ask(row: number):
    pending = some(row)
  action remove:
    rows = rows.filter(row => row != target)
    close("confirm")
  view:
    column width="100%" height="100%":
      list virtualized=true height=324 estimated-item-height=36:
        for row in rows key=row:
          row height=36 width="100%" padding=0:
            button `Row ${row}` press=ask(row) width="100%" height=36 background-color="#ffffff" border-width=0
      dialog id="confirm" bind=pending aria-label="Delete the row?":
        text `Delete ${target}?`
        button "Remove" press=remove
"##;
        /// The innermost scroller is the list.
        fn list(at: &Widget) -> Option<Widget> {
            let mut children = std::iter::successors(at.first_child(), |w| w.next_sibling());
            let inner = children.find_map(|w| list(&w));
            inner.or_else(|| Some(at.clone()).filter(|w| w.is::<gtk4::ScrolledWindow>()))
        }
        let name = "groups::tests::seeded_tab_goes_on_from_a_deleted_row_of_a_painted_list_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let rows = |w: &Widget| list(w).is_some_and(|list| list.height() == 324);
            let hand = Hand::shown(rows).await.unwrap();
            // The first press is on a painted row, the next on the button that Tab reaches.
            hand.click_in("1", &list(hand.0.upcast_ref()).unwrap(), 0.5)
                .await;
            for row in 5..8 {
                hand.shows(&format!("Delete {row}?")).await;
                hand.focused("Remove").await;
                hand.key("space").await;
                hand.eventually(|w| labelled(w.upcast_ref(), "Remove").is_none())
                    .await;
                hand.key("Tab").await;
                hand.key("space").await;
            }
            hand.shows("Delete 8?").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_a_control_that_cannot_keep_the_focus_leaves_its_place_to_tab_on_gtk() {
        let source = r#"component App:
  state off = ""
  action turn(name: string):
    off = name
  view:
    column:
      button "First"
      box inert=(off == "inert"):
        button "Inert" press=turn("inert")
      button "Second"
      button "Disabled" press=turn("disabled") disabled=(off == "disabled")
      button "Third"
      if off != "gone":
        button "Gone" press=turn("gone")
      button "Last"
"#;
        let name = "groups::tests::seeded_a_control_that_cannot_keep_the_focus_leaves_its_place_to_tab_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("First").await;
            for (press, next) in [("Inert", "Second"), ("Disabled", "Third"), ("Gone", "Last")] {
                hand.click("1", press).await;
                glib::timeout_future(std::time::Duration::from_millis(200)).await;
                assert!(GtkWindowExt::focus(&hand.0).is_none(), "{press}");
                hand.key("Tab").await;
                hand.focused(next).await;
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_a_toolbar_button_that_its_dialog_removes_gives_its_neighbour_the_focus_on_gtk() {
        let source = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action remove:
    tools = tools.filter(tool => some(tool) != pending)
    close("confirm")
  view:
    column:
      button "Before"
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=ask(tool)
      dialog id="confirm" bind=pending aria-label="Remove?" width=200:
        button "Remove" press=remove
"#;
        let name = "groups::tests::seeded_a_toolbar_button_that_its_dialog_removes_gives_its_neighbour_the_focus_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Italic").await;
            for next in ["Code", "Bold"] {
                hand.focused("Remove").await;
                hand.key("space").await;
                hand.focused(next).await;
                hand.key("space").await;
            }
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_the_first_control_of_a_page_leaves_its_place_to_tab_on_gtk() {
        let source = r#"routes nav:
  home "/" Home:
    note "/note" Note

component App:
  view:
    column:
      outlet

component Home:
  action enter:
    nav = push(nav, "/note")
  view:
    column:
      button "Enter" press=enter

component Note:
  state gone = 0
  action drop:
    gone = gone + 1
  view:
    column:
      if gone < 1:
        button "One" press=drop
      if gone < 2:
        button "Two" press=drop
      button "Three" commandfor="card" command="show-modal"
      button "Four"
      dialog id="card" aria-label="Card":
        if gone < 3:
          button "Five" press=drop
        button "Six"
        button "Seven"
"#;
        let name =
            "groups::tests::seeded_the_first_control_of_a_page_leaves_its_place_to_tab_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Enter").await;
            hand.click("1", "Enter").await;
            hand.shows("Back").await;
            for (gone, key, next) in [("One", "Tab", "Two"), ("Two", "shift+Tab", "Back")] {
                hand.click("1", gone).await;
                hand.eventually(|w| labelled(w.upcast_ref(), gone).is_none())
                    .await;
                glib::timeout_future(std::time::Duration::from_millis(200)).await;
                assert!(GtkWindowExt::focus(&hand.0).is_none(), "{gone}");
                hand.key(key).await;
                hand.focused(next).await;
            }
            hand.click("1", "Three").await;
            hand.focused("Five").await;
            hand.key("space").await;
            hand.eventually(|w| labelled(w.upcast_ref(), "Five").is_none())
                .await;
            glib::timeout_future(std::time::Duration::from_millis(200)).await;
            assert!(GtkWindowExt::focus(&hand.0).is_none(), "Five");
            hand.key("Tab").await;
            hand.focused("Six").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_a_focus_in_the_action_of_a_dialog_passes_no_neighbour_on_gtk() {
        let source = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action remove:
    tools = tools.filter(tool => some(tool) != pending)
    close("confirm")
    focus("other")
  view:
    column:
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=ask(tool)
      button "Other" id="other"
      dialog id="confirm" bind=pending aria-label="Remove?" width=200:
        button "Remove" press=remove
"#;
        let name =
            "groups::tests::seeded_a_focus_in_the_action_of_a_dialog_passes_no_neighbour_on_gtk";
        in_window(name, contract::compile(source).unwrap(), async {
            let hand = Hand::opened("Other").await;
            hand.click("1", "Italic").await;
            hand.focused("Remove").await;
            let button = labelled(hand.0.upcast_ref(), "Code").unwrap().parent();
            let passed = Rc::new(Cell::new(false));
            let code = passed.clone();
            button
                .unwrap()
                .connect_has_focus_notify(move |_| code.set(true));
            hand.key("space").await;
            hand.focused("Other").await;
            assert!(!passed.get(), "the focus went by way of Code");
            hand.0.close();
        });
    }
}

//! The members of a keyboard group, and where each stands (LLP 1172.011 E6).
use exact_core_engine::recovery::{key_order, FocusCell, GroupKeys, Step};
use exact_core_engine::TerminalCompanion;
use exact_scene::choices::{self, Choice, Items, Keys};
use exact_scene::{state, Authored, Kind, Role, Snapshot};
use std::time::{Duration, Instant};

/// A button with a custom face reaches the scene as a pressable. `presses` says that a box or a
/// text has a press of its own.
pub(crate) fn radio_button(role: Role, kind: Kind, presses: bool) -> bool {
    role == Role::Radio && (presses || matches!(kind, Kind::Button | Kind::Pressable))
}

/// The roles that have keys of their own, so a group inside another is no part of it.
pub(crate) fn boundary(role: Role) -> bool {
    matches!(
        role,
        Role::Toolbar
            | Role::Grid
            | Role::Listbox
            | Role::Tree
            | Role::Tablist
            | Role::Radiogroup
            | Role::Menu
            | Role::Dialog
    )
}

/// The role of the items that the keys reach in a listbox or a tree.
pub(crate) fn item_role(group: Role) -> Option<Role> {
    match group {
        Role::Listbox => Some(Role::Option),
        Role::Tree => Some(Role::Treeitem),
        _ => None,
    }
}

/// A mounted element: its node and generation.
type At = (u32, u32);

struct Item {
    at: At,
    name: String,
    state: u32,
    branch: Option<u32>,
    /// `aria-disabled` or `aria-hidden` takes it from the keys, here or on an element around it.
    off: bool,
}

/// The items of a listbox or a tree whose keys Exact supplies.
pub(crate) struct Choices {
    keys: Keys,
    items: Vec<Item>,
}

impl Choices {
    /// None leaves the keys to the app: another element has the group in its `aria-controls`, the
    /// group has `aria-activedescendant`, or Tab reaches none of its items. The caller looks for
    /// actions that hear the keys.
    pub fn read(
        scene: &Snapshot,
        companion: &TerminalCompanion,
        owner: u32,
        rtl: bool,
    ) -> Option<Self> {
        let role = scene.role(owner)?;
        let member = item_role(role)?;
        let meta = companion.node(owner);
        if meta.is_some_and(|m| m.active_descendant.is_some()) {
            return None;
        }
        if let Some(id) = meta.and_then(|m| m.id.as_deref()) {
            let names = |ids: &String| ids.split_ascii_whitespace().any(|name| name == id);
            let mut others = companion.nodes.iter().filter(|(&node, _)| node != owner);
            if others.any(|(_, m)| m.controls.as_ref().is_some_and(names)) {
                return None;
            }
        }
        let mut items = Vec::new();
        let mut reached = false;
        let mut stack = vec![(owner, false)];
        while let Some((node, around)) = stack.pop() {
            let Some(item) = scene.item(node) else {
                continue;
            };
            let role = scene.role(node).unwrap_or(Role::None);
            if node != owner && boundary(role) || scene.display_none(node) {
                continue;
            }
            let state = scene.row::<Authored>(node).map_or(0, |(row, _)| row.state);
            let off = around || state & (state::HIDDEN | state::ARIADISABLED) != 0;
            if role == member {
                let meta = companion.node(node);
                let kind = Kind::of(item.node.kind);
                let button = matches!(
                    kind,
                    Some(Kind::Button | Kind::Pressable | Kind::Checkbox | Kind::Switch)
                );
                let index = meta.and_then(|m| m.tab_index);
                reached |= (button || meta.is_some_and(|m| m.has_press || m.href.is_some()))
                    && index.is_none_or(|index| index >= 0);
                items.push(Item {
                    at: (node, item.node.generation),
                    name: scene.name(node).unwrap_or_default(),
                    state,
                    branch: choices::branch(scene, owner, node),
                    off,
                });
            }
            stack.extend(item.children.iter().rev().map(|&child| (child, off)));
        }
        let keys = Keys {
            tree: role == Role::Tree,
            horizontal: role == Role::Listbox && meta.is_some_and(|m| m.horizontal),
            rtl,
        };
        reached.then_some(Self { keys, items })
    }

    /// The items that the keys pass over.
    #[cfg(feature = "desktop")]
    pub fn off(&self) -> impl Iterator<Item = At> + '_ {
        self.items
            .iter()
            .filter(|item| item.off)
            .map(|item| item.at)
    }

    /// What a key does on the item `focused` of `stops`. Enter and Space stay with the item.
    pub fn press(
        &self,
        stops: impl Iterator<Item = At>,
        focused: At,
        key: &str,
        shift: bool,
        typed: &mut Typed,
    ) -> Choice {
        let mut chars = key.chars();
        let letter = matches!((chars.next(), chars.next()), (Some(c), None)
            if !c.is_whitespace() && !c.is_control());
        let moves = step(key).is_some() && !shift;
        if !letter && !moves {
            // A press ends the typed label.
            if matches!(key, "Enter" | " ") {
                *typed = Typed::default();
            }
            return Choice::Ignore;
        }
        let stops: Vec<_> = stops.map(|at| at.0).collect();
        if moves {
            *typed = Typed::default();
            return choices::choose(self, self.keys, &stops, focused.0, key, false);
        }
        let text = typed.add(focused, key, Instant::now());
        let choice = choices::choose(self, self.keys, &stops, focused.0, text, true);
        if let Choice::Focus(next) = choice {
            typed.at = self.item(next).map(|item| item.at);
        }
        choice
    }

    fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|item| item.at.0 == id)
    }
}

impl Items for Choices {
    fn state(&self, id: u32) -> u32 {
        self.item(id).map_or(0, |item| item.state)
    }

    fn branch(&self, id: u32) -> Option<u32> {
        self.item(id)?.branch
    }

    fn named(&self, id: u32, typed: &str) -> bool {
        self.item(id)
            .is_some_and(|item| choices::starts(&item.name, typed))
    }
}

/// The start of a label, while a person types it without a pause.
#[derive(Default)]
pub(crate) struct Typed {
    /// The item that the text found. Another focus starts again.
    at: Option<At>,
    text: String,
    time: Option<Instant>,
}

impl Typed {
    const PAUSE: Duration = Duration::from_millis(700);

    /// The same letter again goes to the next item that starts with it.
    fn add(&mut self, focused: At, letter: &str, now: Instant) -> &str {
        let letter = letter.to_lowercase();
        let soon = self.time.is_some_and(|time| now - time < Self::PAUSE);
        if !soon || self.at != Some(focused) || self.text == letter {
            self.text.clear();
        }
        self.text.push_str(&letter);
        self.time = Some(now);
        &self.text
    }
}

/// The step of a key, by its `KeyboardEvent.key`.
pub(crate) fn step(key: &str) -> Option<Step> {
    Some(match key {
        "ArrowLeft" => Step::Left,
        "ArrowRight" => Step::Right,
        "ArrowUp" => Step::Up,
        "ArrowDown" => Step::Down,
        "Home" => Step::Home,
        "End" => Step::End,
        _ => return None,
    })
}

/// Where an element stands in its group, with the sides of its cell.
#[derive(Clone, Copy, Default)]
pub(crate) struct Place {
    row: Option<u32>,
    cell: Option<(u32, (f64, f64))>,
    selected: bool,
}

impl Place {
    pub fn child(
        self,
        id: u32,
        role: Role,
        selected: bool,
        sides: impl FnOnce() -> (f64, f64),
    ) -> Self {
        let mut place = self;
        place.selected |= selected;
        match role {
            Role::Row => {
                place.row = Some(id);
                place.cell = None;
            }
            Role::Gridcell | Role::Columnheader | Role::Rowheader
                if place.row.is_some() && place.cell.is_none() =>
            {
                place.cell = Some((id, sides()));
            }
            _ => (),
        }
        place
    }
}

/// The controls of a keyboard group that keys reach, in order.
pub(crate) struct Group<T> {
    role: Role,
    pub cells: Vec<FocusCell>,
    last: Option<u32>,
    pub stops: Vec<T>,
    /// The members that `aria-hidden` keeps from the keys and from Tab.
    pub hidden: Vec<T>,
    /// The first selected grid cell, option or tree item, or checked radio.
    selected: Option<usize>,
}

impl<T> Group<T> {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            cells: Vec::new(),
            last: None,
            stops: Vec::new(),
            hidden: Vec::new(),
            selected: None,
        }
    }

    pub fn radio(&self) -> bool {
        self.role == Role::Radiogroup
    }

    /// With no checked radio, Tab always enters at the first enabled button.
    pub fn entry(&self) -> Option<usize> {
        self.selected
            .or_else(|| (self.radio() && !self.stops.is_empty()).then_some(0))
    }

    /// Whether the keys reach a control, by its role. `presses` says that a box or a text has a press
    /// of its own, and `member` that a toolbar would have the control.
    pub fn accepts(&self, role: Role, kind: Kind, presses: bool, member: bool) -> bool {
        match item_role(self.role) {
            Some(item) => member && role == item,
            None if self.radio() => radio_button(role, kind, presses),
            None => member,
        }
    }

    /// Take out the items that the keys of a listbox or a tree pass over.
    pub fn choose(&mut self, choices: &Choices, at: impl Fn(&T) -> At) {
        let stops = std::mem::take(&mut self.stops).into_iter();
        let cells = std::mem::take(&mut self.cells).into_iter();
        for (stop, cell) in stops.zip(cells) {
            let item = choices.item(at(&stop).0);
            if item.is_some_and(|item| item.off) {
                self.hidden.push(stop);
                continue;
            }
            // An item inside a selected one is not selected itself.
            if item.is_some_and(|item| item.state & state::SELECTED != 0) {
                self.selected.get_or_insert(self.stops.len());
            }
            self.stops.push(stop);
            self.cells.push(cell);
        }
    }

    pub fn order(
        &self,
        at: usize,
        keys: GroupKeys,
        step: Step,
        control: bool,
        rtl: bool,
    ) -> Option<Vec<usize>> {
        let keys = if self.radio() {
            match step {
                Step::Home | Step::End => return None,
                Step::Up | Step::Down => GroupKeys::Column,
                Step::Left | Step::Right => GroupKeys::Row,
            }
        } else {
            keys
        };
        key_order(&self.cells, at, keys, step, control, rtl)
    }

    /// Add the control `node`. In a grid, one outside the cells is no member.
    pub fn add(&mut self, place: Place, node: u32, target: T, hidden: bool) {
        let (row, (id, (left, right))) = match (self.role == Role::Grid, place.row, place.cell) {
            (true, Some(row), Some(cell)) => (row, cell),
            (true, ..) => return,
            (false, ..) => (0, (node, (0., 0.))),
        };
        if hidden {
            self.hidden.push(target);
            return;
        }
        if self.last != Some(id) {
            self.cells.push(FocusCell {
                row,
                count: 0,
                left,
                right,
            });
            self.last = Some(id);
        }
        self.cells.last_mut().unwrap().count += 1;
        if matches!(self.role, Role::Grid | Role::Radiogroup)
            && place.selected
            && self.selected.is_none()
        {
            self.selected = Some(self.stops.len());
        }
        self.stops.push(target);
    }
}

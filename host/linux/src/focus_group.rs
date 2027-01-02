//! The members of a keyboard group, and where each stands (LLP 1172.011 E6).
use exact_core_engine::recovery::{key_order, FocusCell, GroupKeys, Step};
use exact_core_engine::{GroupRows, Reach, RowPlace, Stop, TerminalCompanion};
use exact_scene::choices::{self, Choice, Items, Keys};
use exact_scene::{state, Authored, Kind, Role, Snapshot};
use std::collections::HashSet;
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

/// Whether `aria-disabled` takes the element from the keys, here or on an element around it.
pub(crate) fn turned_off(scene: &Snapshot, node: u32) -> bool {
    let mut around = std::iter::successors(Some(node), |&id| scene.parent(id));
    around.any(|id| {
        let row = scene.row::<Authored>(id);
        row.is_some_and(|(row, _)| row.state & state::ARIADISABLED != 0)
    })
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
    row_root: bool,
    place: RowPlace,
}

/// The items of a listbox or a tree whose keys Exact supplies.
pub(crate) struct Choices {
    keys: Keys,
    items: Vec<Item>,
    rows: Option<GroupRows>,
}

/// What a key does in a listbox or a tree.
pub(crate) enum Move {
    Ignore,
    Focus(u32),
    Press,
    /// Only the engine can tell, for rows that are not mounted.
    Reach(Vec<Stop>, Reach),
}

impl From<Choice> for Move {
    fn from(choice: Choice) -> Self {
        match choice {
            Choice::Ignore => Self::Ignore,
            Choice::Focus(next) => Self::Focus(next),
            Choice::Press => Self::Press,
        }
    }
}

impl Choices {
    /// None leaves the keys to the app: another element has the group in its `aria-controls`, the
    /// group has `aria-activedescendant`, or Tab reaches none of its items. The caller looks for
    /// actions that hear the keys. `rows` are those of [`exact_core_engine::CoreEngine::group_rows`].
    pub fn read(
        scene: &Snapshot,
        companion: &TerminalCompanion,
        owner: u32,
        rtl: bool,
        window: bool,
        rows: Option<GroupRows>,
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
        // Where the items outside the virtualized list stand until the walk has passed it.
        let mut outside = RowPlace::Before;
        let mut stack = vec![(owner, turned_off(scene, owner), None)];
        while let Some((node, around, held)) = stack.pop() {
            let Some(item) = scene.item(node) else {
                continue;
            };
            let role = scene.role(node).unwrap_or(Role::None);
            if node != owner && boundary(role) || scene.display_none(node) {
                continue;
            }
            let state = scene.row::<Authored>(node).map_or(0, |(row, _)| row.state);
            let off = around || state & (state::HIDDEN | state::ARIADISABLED) != 0;
            let own = rows.as_ref().and_then(|rows| rows.mounted.get(&node));
            let held = own.map(|&row| RowPlace::Row(row)).or(held);
            let place = held.unwrap_or(outside);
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
                    row_root: window
                        && scene.parent(node).is_some_and(|row| {
                            scene.parent(row) == Some(owner)
                                && scene.role(row) == Some(Role::Listitem)
                        }),
                    off,
                    place,
                });
            }
            stack.extend(item.children.iter().rev().map(|&child| (child, off, held)));
            if rows.as_ref().is_some_and(|rows| rows.list == node) {
                outside = RowPlace::After;
            }
        }
        let keys = Keys {
            tree: role == Role::Tree,
            horizontal: role == Role::Listbox && meta.is_some_and(|m| m.horizontal),
            rtl,
        };
        reached.then_some(Self { keys, items, rows })
    }

    /// Whether rows that are not mounted can have items.
    pub fn more(&self) -> bool {
        self.rows.is_some()
    }

    /// The mounted items, with those that the keys pass over.
    #[cfg(feature = "focus-groups")]
    pub fn nodes(&self) -> impl Iterator<Item = u32> + '_ {
        self.items.iter().map(|item| item.at.0)
    }

    /// The items that the keys pass over.
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub fn off(&self) -> impl Iterator<Item = At> + '_ {
        self.items
            .iter()
            .filter(|item| item.off)
            .map(|item| item.at)
    }

    /// A key for the full row order goes to the engine that owns the list.
    pub fn window_key(
        &self,
        focused: At,
        key: &str,
        shift: bool,
        typed: &mut Typed,
    ) -> Option<(String, bool)> {
        if !self.item(focused.0)?.row_root {
            return None;
        }
        if !shift && matches!(key, "Home" | "End" | "PageUp" | "PageDown") {
            *typed = Typed::default();
            return Some((key.into(), false));
        }
        if letter(key) {
            // Before the next frame, the engine can already have retired this item.
            // Send the row positions with the prefix through the group reader.
            if typed.asked && typed.at == Some(focused) && self.rows.is_some() {
                return None;
            }
            let text = typed
                .add(
                    focused,
                    |prefix| self.named(focused.0, prefix),
                    key,
                    Instant::now(),
                )
                .to_owned();
            typed.at = Some(focused);
            typed.asked = true;
            return Some((text, true));
        }
        None
    }

    /// What a key does on the item `focused` of `stops`. Enter and Space stay with the item.
    pub fn press(
        &self,
        stops: impl Iterator<Item = At>,
        focused: At,
        key: &str,
        shift: bool,
        typed: &mut Typed,
    ) -> Move {
        let letter = letter(key);
        let moves = step(key).is_some() && !shift;
        if !letter && !moves {
            // A press ends the typed label.
            if matches!(key, "Enter" | " ") {
                *typed = Typed::default();
            }
            return Move::Ignore;
        }
        // A window can have its stops in the order of painting.
        let shown: HashSet<_> = stops.map(|at| at.0).collect();
        let items = self.items.iter().map(|item| item.at.0);
        let stops: Vec<_> = items.filter(|item| shown.contains(item)).collect();
        if moves {
            *typed = Typed::default();
            let choice = choices::choose(self, self.keys, &stops, focused.0, key, false);
            return match self.beyond(focused.0, key, &choice) {
                Some(reach) => Move::Reach(self.places(&stops, ""), reach),
                None => choice.into(),
            };
        }
        let named = |text: &str| self.named(focused.0, text);
        let text = typed.add(focused, named, key, Instant::now());
        if self.rows.is_some() && stops.contains(&focused.0) {
            let reach = Reach::Typed(text.into());
            let stops = self.places(&stops, text);
            typed.at = Some(focused);
            typed.asked = true;
            return Move::Reach(stops, reach);
        }
        let choice = choices::choose(self, self.keys, &stops, focused.0, text, true);
        if let Choice::Focus(next) = choice {
            typed.at = self.item(next).map(|item| item.at);
        }
        choice.into()
    }

    fn places(&self, stops: &[u32], typed: &str) -> Vec<Stop> {
        let place = |&node: &u32| {
            Some(Stop {
                node,
                place: self.item(node)?.place,
                named: self.named(node, typed),
            })
        };
        stops.iter().filter_map(place).collect()
    }

    /// Where an arrow, Home or End goes, if a row that is not mounted can be on the way to what
    /// `choice` found among the mounted ones.
    fn beyond(&self, focused: u32, key: &str, choice: &Choice) -> Option<Reach> {
        let rows = self.rows.as_ref()?;
        let &Choice::Focus(next) = choice else {
            return None;
        };
        let forward = match key {
            "Home" => return Some(Reach::First),
            "End" => return Some(Reach::Last),
            "ArrowDown" => true,
            "ArrowUp" => false,
            // In a tree they go to a parent or a child.
            _ if self.keys.tree => return None,
            _ => (key == "ArrowRight") != self.keys.rtl,
        };
        // Counted from 1, so that the items around the list stand before and after its rows.
        let end = rows.count + 1;
        let place = |stop: u32| {
            Some(match self.item(stop)?.place {
                RowPlace::Before => 0,
                RowPlace::Row(row) => row + 1,
                RowPlace::After => end,
            })
        };
        let from = place(focused)?;
        let to = match (next == focused, forward) {
            (true, true) => end,
            (true, false) => 0,
            (false, _) => place(next)?,
        };
        let between = from.min(to) + 1..from.max(to);
        let held = rows.mounted.values();
        let held = held.filter(|&&row| between.contains(&(row + 1))).count();
        (held < between.len()).then_some(if forward {
            Reach::Next
        } else {
            Reach::Previous
        })
    }

    fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|item| item.at.0 == id)
    }
}

fn letter(key: &str) -> bool {
    let mut chars = key.chars();
    matches!((chars.next(), chars.next()), (Some(c), None)
        if !c.is_whitespace() && !c.is_control())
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
    /// The engine looks for the text among the rows, so the focus can move to an item with it.
    asked: bool,
    text: String,
    time: Option<Instant>,
}

impl Typed {
    pub fn follow(&mut self, at: At) {
        if self.asked {
            self.at = Some(at);
            self.asked = false;
        }
    }

    const PAUSE: Duration = Duration::from_millis(700);

    /// The same letter again goes to the next item that starts with it.
    /// `named` says whether the label of the focused item starts with a text.
    fn add(
        &mut self,
        focused: At,
        named: impl Fn(&str) -> bool,
        letter: &str,
        now: Instant,
    ) -> &str {
        let letter = letter.to_lowercase();
        let soon = self.time.is_some_and(|time| now - time < Self::PAUSE);
        let found = self.at == Some(focused) || self.asked && named(&self.text);
        if !soon || !found || self.text == letter {
            self.text.clear();
        }
        self.asked = false;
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
    /// The members that `aria-hidden` or `aria-disabled` keeps from the keys and from Tab.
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

#[test]
fn only_typing_follows_a_list_seek() {
    let at = (1, 1);
    let choices = Choices {
        keys: Keys::default(),
        rows: Some(GroupRows {
            list: 10,
            mounted: [(2, 0)].into(),
            count: 500,
        }),
        items: vec![Item {
            at,
            name: "Town 0".into(),
            state: 0,
            branch: None,
            off: false,
            row_root: true,
            place: RowPlace::Row(0),
        }],
    };
    let mut typed = Typed::default();
    for key in ["Home", "End", "PageUp", "PageDown"] {
        choices.window_key(at, "z", false, &mut typed).unwrap();
        assert_eq!(
            choices.window_key(at, key, false, &mut typed),
            Some((key.into(), false))
        );
        typed.follow((2, 1));
        assert!(typed.at.is_none() && typed.text.is_empty());
    }
    // The next letter arrives before the frame with the first match.
    choices.window_key(at, "z", false, &mut typed).unwrap();
    assert!(choices.window_key(at, "a", false, &mut typed).is_none());
    let Move::Reach(stops, reach) = choices.press([at].into_iter(), at, "a", false, &mut typed)
    else {
        panic!("lost the row of the first key")
    };
    assert_eq!(stops[0].place, RowPlace::Row(0));
    assert_eq!(reach, Reach::Typed("za".into()));
}

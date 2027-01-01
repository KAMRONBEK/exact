//! The members of a keyboard group, and where each stands (LLP 1172.011 E6).
use exact_core_engine::recovery::{key_order, FocusCell, GroupKeys, Step};
use exact_scene::{Kind, Role};

/// A button with a custom face reaches the scene as a pressable. `presses` says that a box has a
/// press of its own.
pub(crate) fn radio_button(role: Role, kind: Kind, presses: bool) -> bool {
    role == Role::Radio && (presses || matches!(kind, Kind::Button | Kind::Pressable))
}

/// The roles that have keys of their own, so a group inside another is no part of it.
pub(crate) fn boundary(role: Role) -> bool {
    matches!(
        role,
        Role::Toolbar | Role::Grid | Role::Tablist | Role::Radiogroup | Role::Menu | Role::Dialog
    )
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
    /// The first selected grid cell or checked radio.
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

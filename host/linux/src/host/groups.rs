//! One Tab stop, arrow keys and focus recovery in each keyboard group of a window that paints
//! itself (LLP 1271.002 D9).
use super::focus::Mount;
use super::*;
use crate::focus_group::{
    boundary, item_role, step, turned_off, Choices, Group, Move, Place, Typed,
};
use exact_core_engine::recovery::{recovery_order, GroupKeys};
use exact_core_engine::Reach;
use exact_scene::{state, Authored, Role};
use std::collections::HashSet;

/// The member that had the focus last, for each group that the focus has left.
pub(super) type LastStops = Option<Box<HashMap<Mount, Mount>>>;

/// What a person types in a listbox or a tree.
pub(super) type TypedLabel = Option<Box<Typed>>;

/// A stop before a revision that can take it away, and the members to try in its place.
pub(super) struct HeldStop {
    owner: Mount,
    stop: Mount,
    near: Vec<Mount>,
    /// A row that scrolls out of a virtualized grid leaves too. The page must not scroll back.
    shown: bool,
}

struct Read {
    group: Group<Mount>,
    choices: Option<Choices>,
    /// An action on or in the group hears the keys and supplies them.
    supplied: bool,
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    fn group_role(&self, node: u32) -> Role {
        if self.companion.modal_box(node) {
            return Role::Dialog;
        }
        self.snapshot.role(node).unwrap_or(Role::None)
    }

    /// The kinds that a group moves between. Fields, selects and sliders keep their own keys.
    fn group_member(&self, group: &Group<Mount>, node: u32, role: Role) -> bool {
        let Some(kind) = self.kind(node) else {
            return false;
        };
        let member = self.button(node) || matches!(kind, Kind::Checkbox | Kind::Switch);
        group.accepts(role, kind, self.text_action(node), member)
    }

    /// The nearest keyboard group around a member.
    fn group_of(&self, node: u32) -> Option<Mount> {
        let above = |&id: &u32| self.snapshot.parent(id);
        let owner = std::iter::successors(self.snapshot.parent(node), above)
            .find(|&id| boundary(self.group_role(id)))?;
        let role = self.group_role(owner);
        let keyed = item_role(role).is_some()
            || matches!(role, Role::Toolbar | Role::Grid | Role::Radiogroup);
        self.mount(owner)
            .filter(|_| keyed && self.group_member(&Group::new(role), node, self.group_role(node)))
    }

    fn read_group(&self, owner: u32) -> Read {
        let owner_role = self.group_role(owner);
        let mut group = Group::new(owner_role);
        let mut supplied = false;
        // A node, the place around it, the left edge of what holds it, and whether it is off or
        // hidden there.
        let off = turned_off(&self.snapshot, owner);
        let mut stack = vec![(owner, Place::default(), 0., false, off)];
        while let Some((node, around, edge, off, hidden)) = stack.pop() {
            let Some(item) = self.snapshot.item(node) else {
                continue;
            };
            let role = self.group_role(node);
            if node != owner && boundary(role) || self.snapshot.display_none(node) {
                continue;
            }
            let field = self.kind(node) == Some(Kind::Field);
            supplied |= !field && self.companion.node(node).is_some_and(|m| m.supplies_keys);
            let left = edge + f64::from(item.node.x);
            let (mut place, mut off, mut hidden) = (around, off, hidden);
            if node != owner {
                let authored = self.snapshot.row::<Authored>(node);
                let states = authored.map_or(0, |(row, _)| row.state);
                off |= !self.enabled(node);
                hidden |= states & (state::HIDDEN | state::ARIADISABLED) != 0;
                let selected = if group.radio() {
                    state::CHECKED
                } else {
                    state::SELECTED
                };
                place = around.child(node, role, states & selected != 0, || {
                    (left, left + f64::from(item.node.width))
                });
                if !off && self.group_member(&group, node, role) && !self.inert(node) {
                    group.add(place, node, (node, item.node.generation), hidden);
                }
            }
            let inside = match self.port(node) {
                Some(_) => left - f64::from(self.offset_across(node)),
                None => left,
            };
            let children = item.children.iter().rev();
            stack.extend(children.map(|&child| (child, place, inside, off, hidden)));
        }
        let mut choices = None;
        if item_role(owner_role).is_some() && !supplied {
            let rtl = self.engine.is_rtl(owner);
            choices = Choices::read(
                &self.snapshot,
                &self.companion,
                owner,
                rtl,
                self.engine.list_rows(owner).is_some(),
                self.engine.group_rows(owner),
            );
            supplied = choices.is_none();
        }
        if let Some(choices) = &choices {
            group.choose(choices, |&stop| stop);
        }
        Read {
            group,
            choices,
            supplied,
        }
    }

    /// Before the focus moves, note it as the last stop of its group.
    pub(super) fn leave_stop(&mut self) {
        let Some(node) = self.focus else { return };
        if let (Some(owner), Some(stop)) = (self.group_of(node), self.mount(node)) {
            if self.group_role(owner.0) != Role::Radiogroup {
                self.last_stops.get_or_insert_default().insert(owner, stop);
            }
        }
    }

    fn presented_nodes(&self) -> HashSet<u32> {
        let shown = self.presented.iter().flat_map(|p| &p.controls);
        shown.map(|c| c.node).collect()
    }

    /// Leave one stop of each group among the stops of Tab. Returns the members of the groups, and
    /// the groups that stand for themselves until the engine mounts a row with an item. The
    /// `tabindex` of a member counts no more. `order` is the page's reading order.
    pub(super) fn group_stops(&self, order: &[u32], stops: &mut Vec<u32>) -> [HashSet<u32>; 2] {
        let mut members = HashSet::new();
        let mut unmounted = HashSet::new();
        let mut entries = Vec::new();
        let mut shown = None;
        for &owner in order {
            if !matches!(
                self.group_role(owner),
                Role::Toolbar | Role::Grid | Role::Radiogroup | Role::Listbox | Role::Tree
            ) {
                continue;
            }
            let Read {
                group,
                choices,
                supplied,
            } = self.read_group(owner);
            if supplied {
                continue;
            }
            let shown = shown.get_or_insert_with(|| self.presented_nodes());
            let last = self.last_stops.as_ref();
            let last = last.and_then(|all| all.get(&self.mount(owner)?));
            let all = &group.stops;
            let entry = (all.iter().find(|stop| Some(stop.0) == self.focus))
                .or(group.entry().map(|at| &all[at]))
                .or(all.iter().find(|stop| Some(*stop) == last))
                .into_iter()
                .chain(all)
                .find(|stop| shown.contains(&stop.0));
            // An inert group, or one behind a dialog, presents none of its items.
            let more = || {
                let mut items = choices.iter().filter(|c| c.more()).flat_map(|c| c.nodes());
                items.any(|node| shown.contains(&node)) && !stops.contains(&owner)
            };
            if entry.is_none() && more() {
                unmounted.insert(owner);
            }
            entries.extend(entry.map(|stop| stop.0));
            members.extend(all.iter().chain(&group.hidden).map(|stop| stop.0));
        }
        stops.retain(|node| !members.contains(node));
        stops.extend(entries);
        stops.extend(&unmounted);
        [members, unmounted]
    }

    /// Tab enters a group at an item that is not mounted. False if it has none.
    pub(super) fn enter_rows(&mut self, owner: u32) -> bool {
        let reached = self.engine.reach_item(owner, owner, &[], &Reach::First);
        self.aim_item(reached)
    }

    fn aim_item(&mut self, reached: Option<(u32, u32)>) -> bool {
        let item = reached.and_then(|(node, list)| {
            let generation = self.engine.node_generation(node)?;
            Some(Aim::Item((node, generation), list, false))
        });
        let found = item.is_some();
        self.aimed.extend(item);
        found
    }

    /// The keys of a listbox or a tree. None leaves the key to the other groups.
    fn item_key(&mut self, key: &str, held: Held, repeat: bool) -> Option<Result<(), String>> {
        let focus = self.live_focus()?;
        let (owner, _) = self.group_of(focus)?;
        let plain = !(held.control || held.alt || held.meta);
        item_role(self.group_role(owner)).filter(|_| plain)?;
        let Read { group, choices, .. } = self.read_group(owner);
        let shown = self.presented_nodes();
        let stops = group
            .stops
            .into_iter()
            .filter(|stop| shown.contains(&stop.0));
        let mut typed = self.typed_label.take().unwrap_or_default();
        let choices = choices?;
        let at = self.mount(focus)?;
        if let Some((text, typing)) = choices.window_key(at, key, held.shift, &mut typed) {
            if let Some(next) =
                self.engine
                    .seek_choice(focus, &text, typing, exact_scene::choices::starts)
            {
                if let Err(error) = self.settle() {
                    return Some(Err(error));
                }
                if let Some(mount) = self.mount(next) {
                    self.focus_by_key(next);
                    if typing {
                        typed.follow(mount);
                    }
                }
            }
            self.typed_label = Some(typed);
            return Some(Ok(()));
        }
        let choice = choices.press(stops, at, key, held.shift, &mut typed);
        self.typed_label = Some(typed);
        match choice {
            Move::Ignore => return None,
            Move::Focus(next) if next == focus => {}
            Move::Focus(next) => self.focus_by_key(next),
            // A key that stays down opens a branch once.
            Move::Press if repeat => {}
            Move::Press => return Some(self.press(focus)),
            Move::Reach(stops, reach) => {
                let reached = self.engine.reach_item(owner, focus, &stops, &reach);
                self.aim_item(reached.filter(|(next, _)| *next != focus));
            }
        }
        Some(Ok(()))
    }

    /// Focus the item that a key reached once the page has its row, and scroll to it. Its place can be
    /// an estimate until its list has measured the rows around it, so the next revision corrects it.
    pub(super) fn reach(&mut self, item: Mount, list: u32, focused: bool) {
        let (node, generation) = item;
        if self.mount(node) != Some(item) {
            // A frame on display can hold back the revision that has the row.
            if self.engine.node_generation(node) == Some(generation) {
                self.aimed.push(Aim::Item(item, list, focused));
            }
            return;
        }
        let place = |host: &Self| (host.offset(list), host.offset_across(list));
        let before = place(self);
        if focused {
            if self.focus == Some(node) {
                self.reveal(node);
            }
        } else if self.enabled(node) && !self.inert(node) {
            self.focus_by_key(node);
            if place(self) != before {
                self.aimed.push(Aim::Item(item, list, true));
            }
        }
    }

    /// Move the focus within its group. False leaves the key to the page.
    pub(super) fn group_key(
        &mut self,
        key: &str,
        held: Held,
        repeat: bool,
    ) -> Result<bool, String> {
        if let Some(done) = self.item_key(key, held, repeat) {
            return done.map(|()| true);
        }
        let control = Held {
            control: true,
            ..Held::default()
        };
        let moved = || {
            let step = step(key).filter(|_| held == Held::default() || held == control)?;
            let focus = self.live_focus()?;
            let (owner, _) = self.group_of(focus)?;
            let Read {
                group, supplied, ..
            } = self.read_group(owner);
            let at = group.stops.iter().position(|stop| stop.0 == focus)?;
            let authored = self.snapshot.row::<Authored>(owner);
            let keys = match self.group_role(owner) {
                _ if supplied => return None,
                Role::Listbox | Role::Tree => return None,
                Role::Grid => GroupKeys::Grid,
                _ if authored.is_some_and(|(row, _)| row.state & state::VERTICAL != 0) => {
                    GroupKeys::Column
                }
                _ => GroupKeys::Row,
            };
            let rtl = self.engine.is_rtl(owner);
            let order = group.order(at, keys, step, held.control, rtl)?;
            let shown = self.presented_nodes();
            let mut order = order.into_iter().map(|i| group.stops[i].0);
            Some((order.find(|node| shown.contains(node)), group.radio()))
        };
        let Some((next, radio)) = moved() else {
            return Ok(false);
        };
        if let Some(next) = next {
            self.focus_by_key(next);
            if radio {
                self.press(next)?;
            }
        }
        Ok(true)
    }

    /// Before a revision is applied, read what is around each stop that it can take away.
    /// One without a companion keeps every control and needs no call.
    pub(super) fn hold_stops(&self) -> Vec<HeldStop> {
        let focus = self.focus.and_then(|node| {
            let shown = |c: &&Control| c.node == node && !c.rect.intersect(c.clip).is_empty();
            let shown = self.presented.as_ref()?.controls.iter().any(|c| shown(&c));
            Some((self.group_of(node)?, self.mount(node)?, shown))
        });
        let left = self.last_stops.iter().flat_map(|all| all.iter());
        let left = left.map(|(&owner, &stop)| (owner, stop, false));
        let left = left.filter(|(owner, ..)| focus.is_none_or(|f| f.0 != *owner));
        focus
            .into_iter()
            .chain(left)
            .filter_map(|(owner, stop, shown)| {
                let group = self.read_group(owner.0).group;
                let at = group.stops.iter().position(|&s| s == stop)?;
                let near = recovery_order(&group.cells, at).into_iter();
                Some(HeldStop {
                    owner,
                    stop,
                    near: near.map(|i| group.stops[i]).collect(),
                    shown,
                })
            })
            .collect()
    }

    /// After a revision, give the place of a stop that left to its nearest neighbour. An action
    /// that moved the focus has chosen already. A dialog that the stop opened returns the focus
    /// to the neighbour.
    pub(super) fn recover_stops(&mut self, held: Vec<HeldStop>) {
        if let Some(mut last) = self.last_stops.take() {
            last.retain(|&owner, _| self.mount(owner.0) == Some(owner));
            self.last_stops = Some(last).filter(|last| !last.is_empty());
        }
        for held in held {
            if self.mount(held.owner.0) != Some(held.owner) {
                continue;
            }
            let live = self.read_group(held.owner.0).group.stops;
            if live.contains(&held.stop) {
                continue;
            }
            let Some(&next) = held.near.iter().find(|stop| live.contains(stop)) else {
                // A group with no control left starts again. One under another page keeps its stop.
                let covered = self.inert(held.owner.0);
                if let Some(last) = self.last_stops.as_mut().filter(|_| !covered) {
                    last.remove(&held.owner);
                }
                continue;
            };
            if let Some(last) = &mut self.last_stops {
                last.entry(held.owner).and_modify(|stop| *stop = next);
            }
            #[cfg(feature = "dialogs")]
            self.return_to(held.stop, next);
            // A section that closes gives the focus to its summary.
            if self.focus == Some(held.stop.0) && self.opener(held.stop.0).is_none() {
                self.set_focus(Some(next.0));
                if held.shown {
                    self.reveal(next.0);
                }
            }
        }
    }
}

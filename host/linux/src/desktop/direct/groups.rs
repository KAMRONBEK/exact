//! One Tab stop and arrow keys in each keyboard group (LLP 1172.011 E6).

use super::interaction::{END, HOME};
use super::*;
use crate::focus_group::Move;
use std::collections::HashSet;

/// The `KeyboardEvent.key` of a key without a letter.
fn named(symbol: u32) -> Option<&'static str> {
    Some(match symbol {
        HOME => "Home",
        0xff51 => "ArrowLeft",
        0xff52 => "ArrowUp",
        0xff53 => "ArrowRight",
        0xff54 => "ArrowDown",
        END => "End",
        0xff55 => "PageUp",
        0xff56 => "PageDown",
        0xff0d | 0xff8d => "Enter",
        _ => return None,
    })
}

impl Model {
    /// The controls to search for groups. An app that can have none searches nothing.
    fn grouped(&self) -> Option<&[Control]> {
        let controls = self.frame.groups.then_some(&*self.frame.controls)?;
        #[cfg(test)]
        self.scans.set(self.scans.get() + 1);
        Some(controls)
    }

    /// The group with built-in keys around a control.
    pub(super) fn group_of(&self, member: Target) -> Option<&Control> {
        recovery::owner(self.grouped()?, member).filter(|owner| owner.keys.is_some())
    }

    /// Before a frame leaves, remember a neighbour of each last member of a group that goes.
    pub(super) fn keep_stops(&mut self, old: &[Control]) {
        let controls = &self.frame.controls;
        let at = |controls: &[Control], n| controls.iter().position(|c| node(c.target) == n);
        let off = recovery::passed_items(controls);
        self.stops.retain(|group, stop| {
            if at(controls, *group).is_none() {
                return false;
            }
            let shows = |i: usize| !recovery::passed(&controls[i]);
            if at(controls, *stop).is_some_and(shows) && !off.contains(stop) {
                return true;
            }
            let gone = at(old, *stop).map(|i| old[i].target);
            let next = gone.and_then(|t| recovery::direct(old, t, controls));
            next.map(|next| *stop = node(next)).is_some()
        });
    }

    /// The group members that Tab passes over, and the groups where it has to ask the engine for
    /// an item.
    pub(super) fn passed(&self) -> [HashSet<Target>; 2] {
        let (mut passed, mut elsewhere) = (HashSet::new(), HashSet::new());
        let Some(controls) = self.grouped() else {
            return [passed, elsewhere];
        };
        for owner in controls.iter().filter(|c| c.keys.is_some()) {
            let group = recovery::read_direct(controls, owner);
            let focused = |t: &Target| self.focused == Some(Hit::Control(*t));
            let last = self.stops.get(&node(owner.target));
            let last = |t: &Target| Some(&node(*t)) == last;
            let stop = (group.stops.iter().position(focused))
                .or(group.entry())
                .or_else(|| group.stops.iter().position(last))
                .unwrap_or(0);
            let others = group.stops.iter().enumerate().filter(|(i, _)| *i != stop);
            passed.extend(others.map(|(_, t)| t).chain(&group.hidden));
            let more = owner.items.as_ref().is_some_and(|items| items.more());
            if more && group.stops.is_empty() && !self.empty.contains(&owner.target) {
                elsewhere.insert(owner.target);
            }
        }
        [passed, elsewhere]
    }

    /// Whether the focused control is in a group that has the arrow keys.
    pub(super) fn in_group(&self) -> bool {
        matches!(self.focused, Some(Hit::Control(t)) if self.group_of(t).is_some())
    }

    /// The keys of a listbox or a tree. False leaves the key to the focused control.
    pub(super) fn choose_item(&mut self, k: &keyboard::Key, repeat: bool) -> bool {
        let Some(Hit::Control(focused)) = self.focused.filter(|_| !k.control) else {
            return false;
        };
        let mut letter = [0; 4];
        let key = match (named(k.symbol), k.text) {
            (Some(key), _) => key,
            (None, Some(c)) => c.encode_utf8(&mut letter),
            _ => return false,
        };
        let Some(owner) = self.group_of(focused) else {
            return false;
        };
        let Some(items) = owner.items.clone() else {
            return false;
        };
        let stops = recovery::read_direct(&self.frame.controls, owner).stops;
        let owner = owner.target;
        if let Some((text, typing)) = items.window_key(node(focused), key, k.shift, &mut self.typed)
        {
            self.keyboard_focus = true;
            let _ = self.input.send(Action::Choice(focused, text, typing, None));
            return true;
        }
        let at = stops.iter().map(|&t| node(t));
        let choice = items.press(at, node(focused), key, k.shift, &mut self.typed);
        let next = match choice {
            Move::Ignore => return false,
            Move::Focus(next) => stops.iter().find(|t| t.node == next),
            // A key that stays down opens a branch once.
            Move::Press if repeat => None,
            Move::Press => {
                self.activate(Hit::Control(focused));
                None
            }
            Move::Reach(stops, reach) => {
                let reach = Action::Reach(owner, focused.node, stops, reach, None);
                let _ = self.input.send(reach);
                None
            }
        };
        self.dirty |= !self.keyboard_focus;
        self.keyboard_focus = true;
        if let Some(&target) = next {
            self.focus(Some(Hit::Control(target)));
            self.reveal(target);
        }
        true
    }

    /// Move the focus within its group. False leaves the key to the focused control.
    pub(super) fn move_in_group(&mut self, symbol: u32, control: bool) -> bool {
        let Some(step) = named(symbol).and_then(crate::focus_group::step) else {
            return false;
        };
        let Some(Hit::Control(focused)) = self.focused else {
            return false;
        };
        let controls = &self.frame.controls;
        let moved = self.group_of(focused).and_then(|owner| {
            let group = recovery::read_direct(controls, owner);
            if owner.items.is_some() {
                return None;
            }
            let at = group.stops.iter().position(|&t| t == focused)?;
            let order = group.order(at, owner.keys?, step, control, owner.rtl)?;
            Some((order.first().map(|&i| group.stops[i]), group.radio()))
        });
        let Some((next, radio)) = moved else {
            return false;
        };
        self.dirty |= !self.keyboard_focus;
        self.keyboard_focus = true;
        if let Some(target) = next {
            self.focus(Some(Hit::Control(target)));
            self.reveal(target);
            if radio {
                self.activate(Hit::Control(target));
            }
        }
        true
    }
}

pub(super) use crate::desktop::groups::{node, Node};

//! Listbox and tree keys that reach the rows that a virtualized list has not mounted
//! (LLP 1172.011 E6).
use super::*;
use exact_core::scene_delta::{Properties, ReaderProjection, StringProperty};
use exact_core::style_ir::Display;
use exact_core_plan::{BOUNDARIES, OFF};
use exact_scene::choices::starts;
use std::collections::HashMap;

/// A listbox or a tree with one virtualized list that has not mounted every row.
pub struct GroupRows {
    pub list: u32,
    /// The element around each mounted row, and its index.
    pub mounted: HashMap<u32, usize>,
    pub count: usize,
}

/// Where an item stands to the rows of the virtualized list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPlace {
    Before,
    Row(usize),
    After,
}

/// An item that takes the focus, as the host shows it.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub node: u32,
    pub place: RowPlace,
    /// Whether the typed text starts its label.
    pub named: bool,
}

/// Where a key goes from the focused item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    First,
    Last,
    Next,
    Previous,
    /// The next item whose label starts with what a person typed. A single letter starts after the
    /// focused item.
    Typed(String),
}

/// What the keys reach, in reading order.
#[derive(Clone, Copy)]
enum Spot {
    /// A mounted item, by its place in the stops of the host.
    Stop(usize),
    /// A row without a mounted stop.
    Row(usize),
    /// One of the items of such a row, if the row had the focus.
    Item(usize, usize),
}

fn boundary(row: &Properties) -> bool {
    row.string(StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "dialog")
        || BOUNDARIES.iter().any(|word| row.has_role_token(word))
}

/// The item of a mounted row at a place that `exact_core_plan::RowItem` gives.
fn item_at(
    reader: &ReaderProjection,
    node: SlotId,
    role: &str,
    left: &mut usize,
) -> Option<SlotId> {
    let row = reader.get(node)?.properties;
    if boundary(&row) {
        return None;
    }
    if row.has_role_token(role) {
        if *left == 0 {
            return Some(node);
        }
        *left -= 1;
    }
    let mut children = Vec::new();
    let children = reader.append_children(node, &mut children);
    let mut children = children.iter();
    children.find_map(|&child| item_at(reader, child, role, left))
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The only virtualized list among the items of a group, or the group itself. None if the group
    /// is off, or stands in something that is.
    fn group_list(&self, group: u32) -> Option<SlotId> {
        if const { SELECT & exact_core_plan::WINDOWS == 0 } {
            return None;
        }
        let (session, group) = self.mounted_node(group)?;
        let reader = session.reader();
        let inside = |list: &SlotId| {
            let mut off = publication::visibility::hidden(&reader, *list);
            let mut around = None;
            reader.ancestor(*list, |id| {
                let Some(row) = reader.get(id) else {
                    return true;
                };
                // The keys still move in a group that only a screen reader passes over.
                let heard = |flag| around.is_some() && flag == PropId::AccessibilityElementsHidden;
                off |= OFF
                    .iter()
                    .any(|&flag| !heard(flag) && row.properties.flag(flag as u16) == Some(true))
                    || row.layout.is_some_and(|l| l.display == Display::None);
                if around.is_none() && (id == group || boundary(&row.properties)) {
                    around = Some(id);
                }
                false
            });
            around == Some(group) && !off
        };
        let mut lists = session.virtualized_list_slots().into_iter().filter(inside);
        lists.next().filter(|_| lists.next().is_none())
    }

    /// None if the keys of the group need only its mounted items.
    pub fn group_rows(&self, group: u32) -> Option<GroupRows> {
        let list = self.group_list(group)?;
        let session = self.session.as_ref()?;
        let (rows, count) = session.list_rows_mounted(list)?;
        if rows.len() == count {
            return None;
        }
        let reader = session.reader();
        let mounted = rows
            .into_iter()
            .filter_map(|(slot, row)| Some((reader.number(slot)?, row)));
        Some(GroupRows {
            list: reader.number(list)?,
            mounted: mounted.collect(),
            count,
        })
    }

    /// The item that a key reaches, and its list. The row is mounted then. `stops` are in
    /// reading order. `focused` is no stop when Tab enters the group. None keeps the focus.
    pub fn reach_item(
        &mut self,
        group: u32,
        focused: u32,
        stops: &[Stop],
        reach: &Reach,
    ) -> Option<(u32, u32)> {
        let list = self.group_list(group)?;
        let session = self.session.as_ref()?;
        let (rows, count) = session.list_rows_mounted(list)?;
        let reader = session.reader();
        let number = reader.number(list)?;
        let rows: HashMap<_, _> = rows.into_iter().collect();
        // The list can have moved since the host read its stops.
        let mounted = |stop: &Stop, row| {
            let id = self.view.numbers.resolve(&reader, stop.node);
            let held = id.and_then(|id| reader.ancestor(id, |id| rows.contains_key(&id)));
            held.is_some_and(|held| rows[&held] == row)
        };
        let (_, group) = self.mounted_node(group)?;
        let tree = reader.get(group)?.properties.has_role_token("tree");
        let role = if tree { "treeitem" } else { "option" };
        let from = stops.iter().position(|stop| stop.node == focused);
        let first = stops
            .iter()
            .take_while(|stop| stop.place == RowPlace::Before)
            .count();
        let mut order: Vec<_> = (0..first).map(Spot::Stop).collect();
        let mut next = first;
        for row in 0..count {
            let start = next;
            while stops
                .get(next)
                .is_some_and(|stop| stop.place == RowPlace::Row(row))
            {
                next += 1;
            }
            if start < next && stops[start..next].iter().all(|stop| mounted(stop, row)) {
                order.extend((start..next).map(Spot::Stop));
            } else if from.is_some_and(|from| (start..next).contains(&from)) {
                let items = session.row_items(list, row, role)?;
                order.extend((0..items.len()).map(|item| Spot::Item(row, item)));
            } else {
                order.push(Spot::Row(row));
            }
        }
        order.extend((next..stops.len()).map(Spot::Stop));
        let at = from.and_then(|from| {
            let before = stops[..from].iter().rev();
            let nth = before
                .take_while(|stop| stop.place == stops[from].place)
                .count();
            order.iter().position(|spot| match *spot {
                Spot::Stop(i) => i == from,
                Spot::Row(_) => false,
                Spot::Item(_, item) => item == nth,
            })
        });
        let (backward, typed) = match reach {
            Reach::First => (false, ""),
            Reach::Last => (true, ""),
            Reach::Next => {
                order.drain(..=at?);
                (false, "")
            }
            Reach::Previous => {
                order.truncate(at?);
                (true, "")
            }
            Reach::Typed(text) => {
                let single = usize::from(text.chars().count() == 1);
                order.rotate_left(at? + single);
                (false, text.as_str())
            }
        };
        let find = |spot: Spot| match spot {
            Spot::Stop(i) => {
                // The list can have lost the last rows of that frame.
                let lost = matches!(stops[i].place, RowPlace::Row(row) if row >= count);
                (!lost && (typed.is_empty() || stops[i].named)).then_some((spot, 0))
            }
            Spot::Row(row) => {
                let items = session.row_items(list, row, role)?;
                let mut items = items.iter().filter(|item| starts(&item.label, typed));
                let item = if backward {
                    items.next_back()
                } else {
                    items.next()
                };
                Some((spot, item?.at))
            }
            Spot::Item(row, item) => {
                let items = session.row_items(list, row, role)?;
                let item = items.get(item).filter(|item| starts(&item.label, typed))?;
                Some((spot, item.at))
            }
        };
        let (spot, mut item) = if backward {
            order.into_iter().rev().find_map(find)
        } else {
            order.into_iter().find_map(find)
        }?;
        let row = match spot {
            Spot::Stop(i) => return Some((stops[i].node, number)),
            Spot::Row(row) | Spot::Item(row, _) => row,
        };
        let session = self.session.as_mut()?;
        let row = session.reveal_position(list, row).ok()??;
        self.view.forget_frames();
        self.view.status.changed(false);
        let reader = self.session.as_ref()?.reader();
        let item = item_at(&reader, row, role, &mut item)?;
        Some((reader.number(item)?, number))
    }
}

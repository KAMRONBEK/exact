//! List item identity for reordering and sheet invokers (LLP 1215.004 D3, LLP 1172.002 E4).

use super::*;
use crate::carried::owned_text as carried_str;
use exact_core::keyed::Scalar;
use exact_core::scene_delta::{columns::Value as ColValue, ReaderProjection};
use exact_core_plan::lists::{SECTION_REORDER, TILE_REORDER};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    #[cfg(exact_native)]
    pub(super) fn dispatch_native_reorder_drop(
        &mut self,
        target: exact_scene::Target,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(p) = exact_scene::parse_reorder_drop_payload(value) else {
            return Verdict::AppRefused;
        };
        if self
            .navigable(target, exact_scene::NativeEvent::ReorderDrop)
            .is_none()
        {
            return Verdict::Dropped;
        }
        let Some((id, args)) = self.prepare_drop(target.node, target.generation, p) else {
            return Verdict::Dropped;
        };
        self.deliver_action_args(id, exact_plan::EventKind::Reorderdrop, &args, writes)
    }

    pub(super) fn prepare_drop(
        &mut self,
        node: u32,
        generation: u32,
        p: exact_scene::ReorderDropPayload,
    ) -> Option<(exact_core::SlotId, [Value; 3])> {
        let session = self.session.as_ref()?;
        let target_id = session.shown_target(&self.view.numbers, node, generation)?;
        session.handler(target_id, exact_plan::EventKind::Reorderdrop)?;
        let reader = session.reader();
        if !slot_live(&reader, target_id) {
            return None;
        }
        let target_row = reader.get(target_id)?;
        let (_, site) = self.view.sites.site(session.core(), target_id)?;
        if site.node_type != NodeType::List as u8 || !named(&target_row, &p.to_list_id) {
            return None;
        }
        let target_group = carried_str(&target_row.properties, PropId::ReorderGroup);
        let source_id = if p.from_list_id == p.to_list_id {
            target_id
        } else {
            let group = target_group.as_deref().filter(|g| !g.is_empty())?;
            self.find_unique_group_list(session, &reader, group, &p.from_list_id)?
        };

        #[cfg(not(exact_native))]
        if p.copy {
            return None;
        }
        #[cfg(exact_native)]
        if p.copy {
            let snapshot = self.view.scene.snapshot();
            let parts = snapshot.rows::<exact_scene::Reorder>();
            let mut source_allowed = None;
            let mut allowed = false;
            for (part, _) in parts
                .values()
                .filter(|(part, _)| part.parent_list == node && part.role == 2)
            {
                let source = parts
                    .get(&u64::from(part.row_node))
                    .is_some_and(|(_, key)| key == &p.item_key);
                let enabled = part.flags & 3 == 2;
                allowed |= enabled;
                if source {
                    *source_allowed.get_or_insert(false) |= enabled;
                }
            }
            // A recycled source can be outside the mounted window.
            if !source_allowed.unwrap_or(allowed)
                || target_group.as_deref().is_some_and(|g| !g.is_empty())
            {
                return None;
            }
        }
        let several = session.drops_several(target_id);
        let mut moved = Vec::new();
        let mut next = p.before_key.clone();
        let core = session.style_reader();
        if TILE_REORDER && core.tile_reorder(site.declaration) {
            if source_id != target_id || target_group.is_some() {
                return None;
            }
            let tiles = tiles(&core, &reader, target_id)?;
            let place = |key: &str| tiles.iter().position(|&(_, k)| k == key);
            let at = place(&p.item_key)?;
            let to = p.before_key.as_deref().map_or(Some(tiles.len()), place)?;
            if to == at || to == at + 1 || !has_handle(&reader, tiles[at].0, &p.to_list_id) {
                return None;
            }
            moved.push(p.item_key);
        } else if SECTION_REORDER && core.section_reorder(site.declaration) {
            if source_id != target_id || target_group.is_some() {
                return None;
            }
            let rows = section_rows(&core, &reader, target_id, &p.to_list_id)?;
            let at = rows
                .iter()
                .position(|r| r.key == p.item_key && !r.disabled)?;
            let before = p.before_key.as_deref();
            if before == rows.get(at + 1).map(|r| r.key)
                || before.is_some_and(|b| !rows.iter().any(|r| r.key == b))
            {
                return None;
            }
            moved.push(p.item_key);
        } else {
            let item = format!("s:{}", p.item_key);
            let before = next.map(|key| format!("s:{key}"));
            let (rows, before) = session.reorder_drop(
                source_id,
                target_id,
                &item,
                before.as_deref(),
                several,
                p.copy,
            )?;
            let key = |ident: &String| Some(ident.strip_prefix("s:")?.to_owned());
            moved = rows.iter().map(key).collect::<Option<_>>()?;
            next = before.as_ref().and_then(key);

            if !p.copy {
                // Record PendingDrop anchor exclusion before running the action.
                let rows: alloc::collections::BTreeSet<_> = rows.into_iter().collect();
                let session = self.session.as_mut().expect("mounted session");
                if source_id != target_id {
                    session.list_remember_reorder_drop(source_id, rows.clone());
                }
                session.list_remember_reorder_drop(target_id, rows);
            }
        }

        let mut keys = moved.iter().map(|key| Value::str(key));
        let keys = if several {
            Value::list(keys.collect())
        } else {
            keys.next()?
        };
        let next = next.map_or(Value::NONE, |key| Value::some(Value::str(&key)));
        let event = Value::record(vec![
            Value::str(&p.from_list_id),
            Value::str(&p.to_list_id),
            Value::str(if p.copy { "copy" } else { "move" }),
        ]);
        Some((target_id, [keys, next, event]))
    }

    fn find_unique_group_list(
        &self,
        session: &exact_core_plan::Session<DATA, SELECT>,
        reader: &ReaderProjection,
        group: &str,
        list_id: &str,
    ) -> Option<exact_core::SlotId> {
        let mut lists = (0..reader.len())
            .filter_map(|i| reader.node_at(i))
            .filter(|row| {
                self.is_list(session, row.id)
                    && named(row, list_id)
                    && carried_str(&row.properties, PropId::ReorderGroup).as_deref() == Some(group)
                    && slot_live(reader, row.id)
            });
        let first = lists.next()?.id;
        lists.next().is_none().then_some(first)
    }

    pub(super) fn is_list(&self, session: &Session<DATA, SELECT>, slot: SlotId) -> bool {
        self.view
            .sites
            .site(session.core(), slot)
            .is_some_and(|(_, site)| site.node_type == NodeType::List as u8)
    }

    pub fn list_anchor(&self, target: Target) -> Option<ListAnchor> {
        let (s, mut slot) = self.shown_node(target.node, target.generation)?;
        let mut path = Vec::new();
        loop {
            let row = s.reader().get(slot)?;
            path.push(s.core().repeated_row(slot)?.key(0)?.clone());
            let list = row.layout?.parent?;
            if self.is_list(s, list) {
                let item = carried_str(&row.properties, PropId::ListItemKey);
                return Some(ListAnchor { list, path, item });
            }
            slot = list;
        }
    }

    pub fn resolve_list_anchor(&self, anchor: &ListAnchor) -> Option<ListDestination> {
        let s = self.session.as_ref()?;
        let status = &self.view.status;
        let revision = self.view.scene.snapshot().header.revision;
        if status.acknowledged_revision() != revision {
            return None;
        }
        if !self.queue.is_empty() || status.has_scene(s.core()) {
            return Some(ListDestination::Pending);
        }
        let reader = s.reader();
        let mount = |slot| {
            let node = self.view.numbers.held(slot)?;
            if !slot_live(&reader, slot) || self.covers(slot, node) || access_hidden(&reader, slot)
            {
                return None;
            }
            Some(Target::new(revision, node, self.slot_generation(slot)?))
        };
        let mut slot = anchor.list;
        for key in anchor.path.iter().rev() {
            let rows = s.core().collection(slot)?;
            let matches = |&id: &SlotId| rows.row(id).and_then(|r| r.key(0)) == Some(key);
            if let Some(child) = rows.iter().find(matches) {
                slot = child;
            } else if slot == anchor.list {
                let list = mount(slot)?;
                return match s.list_item_top(slot, anchor.item.as_ref()?)? {
                    Some(top) => Some(ListDestination::Reveal(list, top)),
                    None => naming_heading(&reader, slot, mount).map(ListDestination::Heading),
                };
            } else {
                return None;
            }
        }
        mount(slot).map(ListDestination::Control)
    }
}

#[derive(Debug, PartialEq)]
pub enum ListDestination {
    Pending,
    Control(Target),
    Reveal(Target, f64),
    Heading(Target),
}

fn access_hidden(reader: &ReaderProjection, id: SlotId) -> bool {
    reader
        .ancestor(id, |at| {
            let Some(row) = reader.get(at) else {
                return true;
            };
            if at != id
                && row
                    .properties
                    .role()
                    .and_then(exact_scene::Role::of)
                    .is_some_and(|role| role.control() || role == exact_scene::Role::Image)
            {
                return true;
            }
            row.properties.carried().is_some_and(|set| {
                matches!(
                    set.get(PropId::AccessibilityElementsHidden as u16),
                    Some(ColValue::Bool(true))
                )
            })
        })
        .is_some()
}

fn naming_heading(
    reader: &ReaderProjection,
    list: SlotId,
    mount: impl Fn(SlotId) -> Option<Target>,
) -> Option<Target> {
    let name = carried_str(
        &reader.get(list)?.properties,
        PropId::AccessibilityLabelledBy,
    )?;
    let mut ids = name.split_ascii_whitespace();
    let id = ids.next()?;
    if ids.next().is_some() {
        return None;
    }
    let mut matches = (0..reader.len())
        .filter_map(|i| reader.node_at(i))
        .filter(|r| named(r, id))
        .filter_map(|r| Some((mount(r.id)?, r.properties.role())));
    let (target, role) = matches.next()?;
    (matches.next().is_none() && role == Some(exact_scene::Role::Heading as u32)).then_some(target)
}

pub(super) fn named(row: &TextNode, id: &str) -> bool {
    row.properties
        .string(StringProperty::Id)
        .is_some_and(|s| s == id)
}

fn slot_live(reader: &ReaderProjection, id: SlotId) -> bool {
    reader
        .ancestor(id, |slot| {
            let Some(row) = reader.get(slot) else {
                return true;
            };
            let on = |p: PropId| row.properties.flag(p as u16) == Some(true);
            row.layout
                .is_some_and(|l| l.display == exact_core::style_ir::Display::None)
                || on(PropId::Disabled)
                || on(PropId::Inert)
        })
        .is_none()
}

fn carried_num(props: &exact_core::scene_delta::Properties, prop: PropId) -> Option<f64> {
    match props.carried()?.get(prop as u16) {
        Some(ColValue::Int(n)) => Some(*n as f64),
        Some(ColValue::Float(bits)) => Some(f64::from_bits(*bits)),
        _ => None,
    }
}

struct SectionRow<'a> {
    row: SlotId,
    grip: SlotId,
    key: &'a str,
    disabled: bool,
}

fn children(reader: &ReaderProjection, parent: SlotId) -> impl Iterator<Item = SlotId> {
    let order = reader.child_order(parent);
    (0..order.len()).filter_map(move |i| order.get(i))
}

// The grouped sheet puts a section's rows in one card. Resolve the card once,
// then read its direct children that have a grip in current scene order.
fn section_rows<'a>(
    core: &'a exact_core_plan::paint::Reader<'_>,
    reader: &ReaderProjection,
    list: SlotId,
    id: &str,
) -> Option<Vec<SectionRow<'a>>> {
    let grip = |row| {
        let child = children(reader, row).next()?;
        let props = reader.get(child)?.properties;
        (carried_str(&props, PropId::ReorderFor).as_deref() == Some(id)).then_some(child)
    };
    let mut cards = children(reader, list)
        .flat_map(|section| children(reader, section))
        .filter(|&card| children(reader, card).any(|row| grip(row).is_some()));
    let card = cards.next()?;
    if cards.next().is_some() {
        return None;
    }
    children(reader, card)
        .filter_map(|row| Some((row, grip(row)?)))
        .map(|(row, grip)| {
            Some(SectionRow {
                row,
                grip,
                key: core.row_string_key(row)?,
                disabled: !slot_live(reader, grip)
                    || reader
                        .get(grip)?
                        .properties
                        .flag(PropId::AccessibilityDisabled as u16)
                        == Some(true),
            })
        })
        .collect()
}

/// Each tile of a mounted grid with its key, in order. A grid with a repeated key has no answer.
fn tiles<'a>(
    core: &'a exact_core_plan::paint::Reader<'_>,
    reader: &ReaderProjection,
    list: SlotId,
) -> Option<Vec<(SlotId, &'a str)>> {
    children(reader, list)
        .map(|tile| Some((tile, core.row_string_key(tile)?)))
        .collect()
}

/// The list that the handle at `slot` moves a row of, if the handle is enabled.
fn handle(reader: &ReaderProjection, slot: SlotId) -> Option<String> {
    let row = reader.get(slot)?;
    let list = carried_str(&row.properties, PropId::ReorderFor)?;
    let enabled = row.properties.flag(PropId::AccessibilityDisabled as u16) != Some(true);
    (enabled && slot_live(reader, slot)).then(|| list.into())
}

/// The enabled handle that holds `slot`, and the `id` of its list.
#[cfg(exact_engine_development)]
pub(super) fn enabled_grip(reader: &ReaderProjection, slot: SlotId) -> Option<(SlotId, String)> {
    let grip = reader.ancestor(slot, |at| handle(reader, at).is_some())?;
    Some((grip, handle(reader, grip)?))
}

/// The rows of the list `id` that can move, in order, each with its key.
#[cfg(exact_engine_development)]
pub(super) fn rows(
    core: &exact_core_plan::paint::Reader<'_>,
    reader: &ReaderProjection,
    list: SlotId,
    declaration: u32,
    id: &str,
) -> Option<Vec<(SlotId, String)>> {
    let owned = |(row, key): (SlotId, &str)| (row, key.into());
    if TILE_REORDER && core.tile_reorder(declaration) {
        return Some(tiles(core, reader, list)?.into_iter().map(owned).collect());
    }
    if SECTION_REORDER && core.section_reorder(declaration) {
        let rows = section_rows(core, reader, list, id)?;
        return Some(rows.iter().map(|row| owned((row.row, row.key))).collect());
    }
    let keyed = |row| {
        let key = carried_str(&reader.get(row)?.properties, PropId::ListItemKey)?;
        Some((row, key.strip_prefix("s:")?.into()))
    };
    Some(children(reader, list).filter_map(keyed).collect())
}

/// Whether an enabled handle of the list `id` is at `row` or inside it.
fn has_handle(reader: &ReaderProjection, row: SlotId, id: &str) -> bool {
    handle(reader, row).as_deref() == Some(id)
        || children(reader, row).any(|child| has_handle(reader, child, id))
}

// Bits 3 and 4 identify a strip and its reading direction, even when it fits.
fn strip_flags(core: &exact_core_plan::paint::Reader<'_>, list: SlotId) -> u32 {
    if !core.list_across(list) {
        return 0;
    }
    let left = core.computed_style(list).is_some_and(|s| s.scrolls_left());
    8 | (u32::from(left) << 4)
}

/// A list's length, and where a first item goes while it is empty. An empty
/// destination has no mounted wrapper to supply the release target.
fn extent(core: &exact_core_plan::paint::Reader<'_>, list: SlotId) -> (u32, f32) {
    match core.list_total_count(list).unwrap_or(0) {
        0 => {
            let port = core.scroll_port(list);
            (0, port.map_or(0., |port| port.top + port.padding[0]))
        }
        count => (count, 0.),
    }
}

#[cfg(exact_native)]
impl<const SELECT: u32> crate::publication::Sites<SELECT> {
    /// Whether `row` alone can give a list its first reorder rows: a handle, or a list that
    /// shares its items with others.
    pub(super) fn starts_reorder(&self, row: &TextNode) -> bool {
        let set = row.properties.carried();
        set.is_some_and(|set| {
            [PropId::ReorderFor, PropId::ReorderGroup]
                .iter()
                .any(|key| crate::carried::column_text(set.as_ref(), *key).is_some())
        })
    }

    /// Whether a list reads the change of the held `row`. A list with reorder rows reads the
    /// properties and the child order of itself and of every node inside it, but no place,
    /// size or text. A grouped list without such rows can gain them from the same changes.
    /// It also reads `display`, which the compiler takes above the list but not inside it.
    pub(super) fn reads_reorder(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &exact_core::scene_names::NodeNumbers,
        last: &crate::publication::Projection,
        row: &TextNode,
        reordered: bool,
    ) -> bool {
        let written = core.pending_property_change(row.id);
        if !written && !reordered {
            return false;
        }
        // A list that keeps its rows mounted can lose its records and need them again.
        const EAGER: bool = SECTION_REORDER || TILE_REORDER;
        let held = &last.tables.sides.reorders;
        let list = |id| {
            let site = self.site(core, id).map(|(_, site)| site);
            site.filter(|site| site.node_type == NodeType::List as u8)
        };
        let part = |id| {
            (numbers.held(id)).is_some_and(|node| held.contains_key(&node.into()))
                || EAGER && list(id).is_some_and(|site| core.section_reorder(site.declaration))
        };
        // A handle can already name the list by its new name.
        let named =
            || row.properties.string(StringProperty::Id).is_some() && list(row.id).is_some();
        written && (self.starts_reorder(row) || named())
            || (EAGER || !held.is_empty()) && core.reader().ancestor(row.id, part).is_some()
    }

    /// A rebuilt node keeps the reorder row that a list gave it.
    pub(super) fn keep_reorder(
        &self,
        node: u32,
        held: &exact_scene::Sides,
        fresh: &mut exact_scene::Sides,
    ) {
        let key = u64::from(node);
        if let Some(row) = held.reorders.get(&key).filter(|_| self.reorder) {
            fresh.reorders.insert(key, row.clone());
        }
    }

    /// Whether each list with reorder rows keeps what is no property of its nodes: its length
    /// and first place, or in a grouped list whether a node above it disables its handles.
    pub(super) fn keeps_lists(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &exact_core::scene_names::NodeNumbers,
        last: &crate::publication::Projection,
    ) -> bool {
        let held = &last.tables.sides.reorders;
        core.table_work()
            .count(|c| c.entries_compared += held.len() as u64);
        let mut lists = held.values().filter(|(part, _)| part.role == 0);
        lists.all(|(list, _)| {
            let Some(id) = numbers.id(list.node) else {
                return false;
            };
            // Everything that a grid's records hold is a property or the order of its nodes.
            if TILE_REORDER && list.flags & 4 != 0 {
                return true;
            }
            if !SECTION_REORDER || list.flags & 1 == 0 {
                return (list.index, list.first_y) == extent(core, id)
                    && list.flags & 24 == strip_flags(core, id);
            }
            let reader = core.reader();
            let handles = || {
                (held.values().map(|(part, _)| part))
                    .filter(|part| part.role == 2 && part.parent_list == list.node)
            };
            let live = slot_live(&reader, id);
            // Each handle can be disabled by itself in a list that is not.
            let locked = |part: &exact_scene::Reorder| {
                let row = numbers.id(part.node).and_then(|id| reader.get(id));
                row.is_some_and(|row| {
                    row.properties.flag(PropId::AccessibilityDisabled as u16) == Some(true)
                })
            };
            handles().any(|part| part.flags == 0) == live || live && handles().all(locked)
        })
    }
}

#[cfg(exact_native)]
pub(super) fn publish_reorder(
    core: &exact_core_plan::paint::Reader<'_>,
    reader: &ReaderProjection,
    numbers: &exact_core::scene_names::NodeNumbers,
    site_of: impl Fn(exact_core::SlotId) -> Option<(exact_scene::Kind, exact_core_plan::Site)>,
    sides: &mut exact_scene::Sides,
) {
    use exact_scene::Reorder;
    collect_reorder(
        core,
        reader,
        numbers,
        |id| site_of(id).map(|(_, site)| site),
        |part, flags| {
            let (record, text) = match part {
                ReorderPart::List {
                    node,
                    count,
                    first_y,
                    mut id,
                    group,
                } => {
                    let len = u32::try_from(id.len()).unwrap_or(u32::MAX);
                    id.push_str(&group);
                    (Reorder::new(node, 0, 0, 0, flags, count, len, first_y), id)
                }
                ReorderPart::Row {
                    node,
                    list,
                    index,
                    key,
                } => (Reorder::new(node, 1, list, node, flags, index, 0, 0.), key),
                ReorderPart::Handle {
                    node,
                    list,
                    row,
                    disabled,
                    id,
                } => (
                    Reorder::new(node, 2, list, row, u32::from(disabled) | flags, 0, 0, 0.),
                    id,
                ),
            };
            crate::publication::insert(sides, record, text);
        },
    );
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReorderPart {
    List {
        node: u32,
        count: u32,
        first_y: f32,
        id: String,
        group: String,
    },
    Row {
        node: u32,
        list: u32,
        index: u32,
        key: String,
    },
    Handle {
        node: u32,
        list: u32,
        row: u32,
        disabled: bool,
        id: String,
    },
}

/// Hand each part to `publish` with its flags. Bit 0 says that the list is one grouped section.
/// Bit 1 says that a list lifts its selected rows together, and that a row is one of them.
/// On a handle bit 1 allows Option to copy.
/// Bit 2 says that the list is a grid of mounted tiles.
pub(super) fn collect_reorder(
    core: &exact_core_plan::paint::Reader<'_>,
    reader: &ReaderProjection,
    numbers: &exact_core::scene_names::NodeNumbers,
    site_of: impl Fn(SlotId) -> Option<exact_core_plan::Site>,
    mut publish: impl FnMut(ReorderPart, u32),
) {
    use ReorderPart::{Handle, List, Row};
    let list_site = |slot| site_of(slot).filter(|site| site.node_type == NodeType::List as u8);
    let rows = || (0..reader.len()).filter_map(|i| reader.node_at(i));
    let mut lists_with_handles: alloc::collections::BTreeSet<exact_core::SlotId> =
        alloc::collections::BTreeSet::new();
    let mut handle_rows = Vec::new();
    for row in rows() {
        let Some(target_id) =
            carried_str(&row.properties, PropId::ReorderFor).filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(handle_node) = numbers.held(row.id) else {
            continue;
        };
        let mut cur = Some(row.id);
        let mut row_node = 0u32;
        let mut list_slot = None;
        let mut disabled = false;
        let mut child = row.id;
        while let Some(slot) = cur {
            let Some(cur_row) = reader.get(slot) else {
                break;
            };
            if cur_row.properties.flag(PropId::Disabled as u16) == Some(true)
                || cur_row.properties.flag(PropId::Inert as u16) == Some(true)
            {
                disabled = true;
            }
            if row_node == 0
                && carried_str(&cur_row.properties, PropId::ListItemKey)
                    .is_some_and(|s| s.starts_with("s:"))
            {
                row_node = numbers.held(slot).unwrap_or(0);
            }
            let list = (slot != row.id && named(&cur_row, &target_id)).then(|| list_site(slot));
            if let Some(site) = list.flatten() {
                if TILE_REORDER && core.tile_reorder(site.declaration) {
                    row_node = numbers.held(child).unwrap_or(0);
                    disabled |=
                        row.properties.flag(PropId::AccessibilityDisabled as u16) == Some(true);
                }
                list_slot = Some(slot);
                break;
            }
            child = slot;
            cur = cur_row.layout.and_then(|l| l.parent);
        }
        if let Some(list_slot) = list_slot {
            if let Some(list_node) = numbers.held(list_slot) {
                if row_node != 0 {
                    lists_with_handles.insert(list_slot);
                    let copy = carried_str(&row.properties, PropId::TransferEffect).as_deref()
                        == Some("copyMove");
                    handle_rows.push((handle_node, list_node, row_node, disabled, target_id, copy));
                }
            }
        }
    }

    let mut active_lists: alloc::collections::BTreeMap<exact_core::SlotId, (u32, bool)> =
        alloc::collections::BTreeMap::new();
    for row in rows() {
        let Some(site) = list_site(row.id) else {
            continue;
        };
        let Ok(Some(id)) = row.properties.owned(StringProperty::Id) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let Some(list_node) = numbers.held(row.id) else {
            continue;
        };
        if TILE_REORDER && core.tile_reorder(site.declaration) {
            let grips = lists_with_handles.contains(&row.id);
            let Some(tiles) = grips.then(|| tiles(core, reader, row.id)).flatten() else {
                handle_rows.retain(|&(_, list, ..)| list != list_node);
                continue;
            };
            let list = List {
                node: list_node,
                count: tiles.len() as u32,
                first_y: 0.,
                id,
                group: String::new(),
            };
            publish(list, 4);
            for (index, (tile, key)) in tiles.into_iter().enumerate() {
                let Some(node) = numbers.held(tile) else {
                    continue;
                };
                let tile = Row {
                    node,
                    list: list_node,
                    index: index as u32,
                    key: key.to_owned(),
                };
                publish(tile, 0);
            }
            continue;
        }
        if SECTION_REORDER && core.section_reorder(site.declaration) {
            let Some(members) = section_rows(core, reader, row.id, &id) else {
                continue;
            };
            let mut emit = |part| {
                let section = !matches!(part, Handle { .. });
                publish(part, u32::from(section));
            };
            emit(List {
                node: list_node,
                count: members.len() as u32,
                first_y: 0.,
                id: id.clone(),
                group: String::new(),
            });
            for (index, member) in members.into_iter().enumerate() {
                let (Some(node), Some(grip)) =
                    (numbers.held(member.row), numbers.held(member.grip))
                else {
                    continue;
                };
                emit(Row {
                    node,
                    list: list_node,
                    index: index as u32,
                    key: member.key.to_owned(),
                });
                emit(Handle {
                    node: grip,
                    list: list_node,
                    row: node,
                    disabled: member.disabled,
                    id: id.clone(),
                });
            }
            continue;
        }
        let group = carried_str(&row.properties, PropId::ReorderGroup).unwrap_or_default();
        if group.is_empty() && !lists_with_handles.contains(&row.id) {
            continue;
        }
        #[cfg(exact_list_selection)]
        let (several, lifts) = (
            core.drops_several(site.declaration),
            core.lifts_selection(site.declaration),
        );
        #[cfg(not(exact_list_selection))]
        let (several, lifts) = (false, false);
        let (count, first_y) = extent(core, row.id);
        let list = List {
            node: list_node,
            count,
            first_y,
            id,
            group,
        };
        publish(list, (u32::from(several) << 1) | strip_flags(core, row.id));
        active_lists.insert(row.id, (list_node, lifts));
    }

    for row in rows() {
        let Some(raw_key) = carried_str(&row.properties, PropId::ListItemKey)
            .and_then(|s| s.strip_prefix("s:").map(ToOwned::to_owned))
        else {
            continue;
        };
        let Some(parent_slot) = row.layout.and_then(|l| l.parent) else {
            continue;
        };
        let Some(&(list_node, lifts)) = active_lists.get(&parent_slot) else {
            continue;
        };
        let Some(row_node) = numbers.held(row.id) else {
            continue;
        };
        let logical_index = carried_num(&row.properties, PropId::AccessibilityPosInSet)
            .map(|v| (v as i64).saturating_sub(1).max(0) as u32)
            .unwrap_or(0);
        let item = Row {
            node: row_node,
            list: list_node,
            index: logical_index,
            key: raw_key,
        };
        let selected = lifts
            && children(reader, row.id)
                .next()
                .and_then(|root| reader.get(root))
                .is_some_and(|root| {
                    let flag = PropId::AccessibilitySelected as u16;
                    root.properties.flag(flag) == Some(true)
                });
        publish(item, u32::from(selected) << 1);
    }
    for (node, list, row, disabled, id, copy) in handle_rows {
        publish(
            Handle {
                node,
                list,
                row,
                disabled,
                id,
            },
            u32::from(copy) << 1,
        );
    }
}

/// The list owns the item key. Each descendant's collection key includes
/// its declaration path and any nested occurrences (LLP 1172.002 E4).
pub struct ListAnchor {
    list: SlotId,
    path: Vec<Scalar>,
    item: Option<String>,
}

#[cfg(all(test, exact_native))]
mod tests;

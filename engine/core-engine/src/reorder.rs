//! List item identity for reordering and sheet invokers (LLP 1215.004 D3, LLP 1172.002 E4).

use super::*;
use crate::carried::owned_text as carried_str;
use exact_core::keyed::Scalar;
use exact_core::scene_delta::{columns::Value as ColValue, ReaderProjection};
use exact_core_plan::lists::SECTION_REORDER;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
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

        let core = session.style_reader();
        if SECTION_REORDER && core.section_reorder(site.declaration) {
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
        } else {
            let item_ident = format!("s:{}", p.item_key);
            let before_ident = p.before_key.as_deref().map(|b| format!("s:{b}"));

            // The full index retains the source even after it scrolls out of view.
            let current_next = session.list_reorder_next_key(source_id, &item_ident)?;
            let same_list = source_id == target_id;
            if before_ident
                .as_ref()
                .is_some_and(|b| !session.list_reorder_has_key(target_id, b))
                || (same_list && current_next == before_ident)
                || (!same_list && session.list_reorder_has_key(target_id, &item_ident))
            {
                return None;
            }

            // Record PendingDrop anchor exclusion before running the action.
            let session = self.session.as_mut().expect("mounted session");
            session.list_remember_reorder_drop(target_id, item_ident.clone(), before_ident);
            if source_id != target_id {
                session.list_remember_reorder_drop(source_id, item_ident, None);
            }
        }

        let before = |key: &str| Value::some(Value::str(key));
        let next = p.before_key.as_deref().map_or(Value::NONE, before);
        let event = Value::record(vec![Value::str(&p.from_list_id), Value::str(&p.to_list_id)]);
        Some((target_id, [Value::str(&p.item_key), next, event]))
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

fn named(row: &TextNode, id: &str) -> bool {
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

// The grouped sheet puts the row loop alone in its card. Resolve the card
// once, then read only its direct children in current scene order.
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
        .filter(|&card| children(reader, card).next().and_then(grip).is_some());
    let card = cards.next()?;
    if cards.next().is_some() {
        return None;
    }
    children(reader, card)
        .map(|row| {
            let grip = grip(row)?;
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
                    Reorder::new(node, 2, list, row, u32::from(disabled), 0, 0, 0.),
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
    let mut handle_rows: Vec<(u32, u32, u32, bool, String)> = Vec::new();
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
            if slot != row.id && list_site(slot).is_some() && named(&cur_row, &target_id) {
                list_slot = Some(slot);
                break;
            }
            cur = cur_row.layout.and_then(|l| l.parent);
        }
        if let Some(list_slot) = list_slot {
            if let Some(list_node) = numbers.held(list_slot) {
                if row_node != 0 {
                    lists_with_handles.insert(list_slot);
                    handle_rows.push((handle_node, list_node, row_node, disabled, target_id));
                }
            }
        }
    }

    let mut active_lists: alloc::collections::BTreeMap<exact_core::SlotId, u32> =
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
        if SECTION_REORDER && core.section_reorder(site.declaration) {
            let Some(members) = section_rows(core, reader, row.id, &id) else {
                continue;
            };
            let mut emit = |part| publish(part, 1);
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
        let mut emit = |part| publish(part, 0);
        let total_count = core.list_total_count(row.id).unwrap_or(0);
        // An empty destination has no mounted wrapper to supply the release target.
        let first_y = if total_count == 0 {
            core.scroll_port(row.id)
                .map_or(0., |port| port.top + port.padding[0])
        } else {
            0.
        };
        emit(List {
            node: list_node,
            count: total_count,
            first_y,
            id,
            group,
        });
        active_lists.insert(row.id, list_node);
    }

    let mut emit = |part| publish(part, 0);
    for row in rows() {
        let Some(raw_key) = carried_str(&row.properties, PropId::ListItemKey)
            .and_then(|s| s.strip_prefix("s:").map(ToOwned::to_owned))
        else {
            continue;
        };
        let Some(parent_slot) = row.layout.and_then(|l| l.parent) else {
            continue;
        };
        let Some(&list_node) = active_lists.get(&parent_slot) else {
            continue;
        };
        let Some(row_node) = numbers.held(row.id) else {
            continue;
        };
        let logical_index = carried_num(&row.properties, PropId::AccessibilityPosInSet)
            .map(|v| (v as i64).saturating_sub(1).max(0) as u32)
            .unwrap_or(0);
        emit(Row {
            node: row_node,
            list: list_node,
            index: logical_index,
            key: raw_key,
        });
    }
    for (node, list, row, disabled, id) in handle_rows {
        emit(Handle {
            node,
            list,
            row,
            disabled,
            id,
        });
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

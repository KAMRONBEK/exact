//! Compiled-once component helper lookups and validator (`LLP 1243.002` D1).

use super::bytes::SmallStack;
use super::{
    ActionsId, ArmsId, ComponentDefFramesRow, ComponentDefsId, ComponentSlotsRow,
    ComponentUseFramesRow, ComponentUsesId, ComponentUsesRow, NodesId, NodesRow, Plan, PlanError,
    RegionsId, MAX_SITE_DEPTH,
};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{vec, vec::Vec};
use exact_sort::SmallSort;

/// What an arm without a place of its own belongs to.
#[derive(Clone, Copy)]
enum Carrier<'p> {
    /// A body, and the call that places it.
    Body(&'p ComponentUsesRow),
    /// The `children` of a call, and the slot that places them.
    Fill(&'p ComponentUsesRow, &'p ComponentSlotsRow),
}

const EMPTY_REGION: u32 = u32::MAX;
const POINTER_REQUIRED: u32 = 13;

enum RegionMap {
    Dense(Vec<u32>),
    Sparse(Vec<(u32, u32)>),
}

impl RegionMap {
    fn new(regions: usize, expected: usize) -> Self {
        if expected > 0 && regions <= expected.saturating_mul(8).saturating_add(64) {
            Self::Dense(vec![EMPTY_REGION; regions])
        } else {
            Self::Sparse(Vec::with_capacity(expected))
        }
    }

    fn insert(&mut self, k: u32, v: u32) {
        match self {
            Self::Dense(map) => map[k as usize] = v,
            Self::Sparse(pairs) => pairs.push((k, v)),
        }
    }

    fn finish(mut self) -> Self {
        if let Self::Sparse(pairs) = &mut self {
            // Keep the last owner of a repeated region, as the dense map does.
            pairs.reverse();
            pairs.small_sort_by_key(|&(k, _)| k);
            pairs.dedup_by_key(|pair| pair.0);
        }
        self
    }

    #[inline]
    fn get(&self, key: u32) -> Option<u32> {
        match self {
            Self::Dense(map) => {
                let v = *map.get(key as usize)?;
                (v != EMPTY_REGION).then_some(v)
            }
            Self::Sparse(pairs) => pairs
                .binary_search_by_key(&key, |&(k, _)| k)
                .ok()
                .map(|i| pairs[i].1),
        }
    }
}

impl Plan {
    /// Whether `region` is a synthetic arm carrier for a component def or a component use's
    /// slot fill (`LLP 1243.002` D1).
    pub fn is_component_region(&self, region: RegionsId) -> bool {
        self.component_defs
            .iter()
            .any(|d| self.arm(d.arm).region == region)
            || self.component_use_frames.iter().any(|uf| {
                uf.slot_arm
                    .is_some_and(|arm| self.arm(arm).region == region)
            })
    }

    /// Mark every synthetic region once for a pass over a validated plan.
    pub fn component_regions(&self) -> Vec<bool> {
        let mut regions = vec![false; self.regions.len()];
        let bodies = self.component_defs.iter().map(|d| d.arm);
        let fills = self.component_use_frames.iter().filter_map(|f| f.slot_arm);
        for arm in bodies.chain(fills) {
            regions[self.arm(arm).region.0 as usize] = true;
        }
        regions
    }

    /// Identify definition arms separately from other arms in a carrier region.
    pub fn component_bodies(&self) -> Vec<bool> {
        let mut bodies = vec![false; self.arms.len()];
        for def in &self.component_defs {
            bodies[def.arm.0 as usize] = true;
        }
        bodies
    }

    /// Resolve declaration parents for a batch of nodes in this validated plan.
    /// Definitions can share an arm. Use the first definition even when it has
    /// no calls, and the first call to that definition in plan order. The nodes
    /// that fill a call's slot are inside the element around the first slot of its body.
    pub fn layout_parents(&self) -> impl Fn(&NodesRow) -> Option<NodesId> + '_ {
        let mut by_arm = Vec::new();
        if !self.component_defs.is_empty() && !self.component_uses.is_empty() {
            let mut first = vec![None; self.component_defs.len()];
            for caller in self.component_uses.iter().rev() {
                first[caller.def.0 as usize] = Some(caller);
            }
            by_arm.resize(self.arms.len(), None);
            for (def, caller) in self.component_defs.iter().zip(first).rev() {
                by_arm[def.arm.0 as usize] = caller.map(Carrier::Body);
            }
            if !self.component_slots.is_empty() {
                let mut slots = vec![None; self.component_defs.len()];
                for slot in self.component_slots.iter().rev() {
                    slots[slot.def.0 as usize] = Some(slot);
                }
                for frame in &self.component_use_frames {
                    let call = self.component_use(frame.use_id);
                    let slot = slots[call.def.0 as usize];
                    if let Some((fill, slot)) = frame.slot_arm.zip(slot) {
                        by_arm[fill.0 as usize] = Some(Carrier::Fill(call, slot));
                    }
                }
            }
        }
        move |node| self.declaration_parent(node, |id| by_arm.get(id.0 as usize).copied().flatten())
    }

    /// A keyed call owns its input slots directly in the row. A route
    /// screen owns them in an arm inside the row for its visit.
    pub fn keyed_input_region(&self, slot: &super::SlotsRow) -> Option<RegionsId> {
        self.owner_region(slot)
            .filter(|&id| self.region(id).kind == super::RegionKind::Each)
    }

    /// The private slot that gives an expanded call's tasks a mount of their own.
    pub const VISIT_TIMER_SLOT: &str = "#timer";

    /// Whether a definition only runs the tasks of the arm that uses it.
    pub fn visit_timers(&self, def: ComponentDefsId) -> bool {
        self.def_frame(def).is_some_and(|frame| {
            let mut slots = frame.slots.iter();
            slots.any(|id| self.str(self.slot(id).name) == Self::VISIT_TIMER_SLOT)
        })
    }

    /// Resolve a single declaration without allocating a batch index.
    pub fn layout_parent(&self, node: &NodesRow) -> Option<NodesId> {
        self.declaration_parent(node, |id| {
            let mut frames = self.component_use_frames.iter();
            let fill = frames.rfind(|f| f.slot_arm == Some(id)).and_then(|f| {
                let call = self.component_use(f.use_id);
                let slot = self.component_slots.iter().find(|s| s.def == call.def)?;
                Some(Carrier::Fill(call, slot))
            });
            fill.or_else(|| {
                let def = self.component_defs.iter().position(|d| d.arm == id)?;
                let mut calls = self.component_uses.iter();
                let call = calls.find(|u| u.def.0 as usize == def)?;
                Some(Carrier::Body(call))
            })
        })
    }

    fn declaration_parent<'p>(
        &'p self,
        node: &NodesRow,
        carrier: impl Fn(ArmsId) -> Option<Carrier<'p>>,
    ) -> Option<NodesId> {
        let (mut parent, mut arm) = (node.parent, node.arm);
        // The calls whose bodies the walk entered through their slots.
        let mut entered: Vec<&ComponentUsesRow> = Vec::new();
        for _ in 0..=MAX_SITE_DEPTH {
            if parent.is_some() {
                return parent;
            }
            let id = arm?;
            let region = self.region(self.arm(id).region);
            // Validation requires both body and fill carriers to be roots.
            (parent, arm) = if region.parent.is_some() || region.arm.is_some() {
                (region.parent, region.arm)
            } else if let Some(call) = entered.pop_if(|call| self.component_def(call.def).arm == id)
            {
                (call.parent, call.arm)
            } else {
                match carrier(id)? {
                    Carrier::Body(call) => (call.parent, call.arm),
                    Carrier::Fill(call, slot) => {
                        entered.push(call);
                        (slot.parent, slot.arm)
                    }
                }
            };
        }
        None
    }

    /// If `action` is an action-prop placeholder of a framed component def, return `(def, index)`.
    pub fn component_action_prop(&self, action: ActionsId) -> Option<(ComponentDefsId, u32)> {
        self.component_def_frames.iter().find_map(|df| {
            let k = action.0.checked_sub(df.action_props.start)?;
            (k < df.action_props.len).then_some((df.def, k))
        })
    }

    /// The action that `op` calls by its own index, not through a component's action prop.
    pub fn direct_call(&self, op: &super::bytecode::Instruction) -> Option<ActionsId> {
        let action = ActionsId(op.args[0] as u32);
        (op.op == super::Opcode::CallActionProp && self.component_action_prop(action).is_none())
            .then_some(action)
    }

    /// Arms that enclose a component timer, through nested calls and slot fills.
    /// Each row on these paths contributes its position to the mount order.
    pub fn timed_arms(&self) -> BTreeSet<ArmsId> {
        let mut arms = BTreeSet::new();
        if self.component_def_timers.is_empty() {
            return arms;
        }
        let mut callers = BTreeMap::<_, Vec<_>>::new();
        let mut link = |body, site: &ComponentUsesRow| {
            if let Some(outer) = site
                .arm
                .or_else(|| site.parent.and_then(|id| self.node(id).arm))
            {
                callers.entry(body).or_default().push(outer);
            }
        };
        for site in &self.component_uses {
            link(self.component_def(site.def).arm, site);
        }
        for frame in &self.component_use_frames {
            if let Some(fill) = frame.slot_arm {
                link(fill, self.component_use(frame.use_id));
            }
        }
        let mut pending: Vec<_> = self
            .component_def_timers
            .iter()
            .map(|r| self.component_def(r.def).arm)
            .collect();
        while let Some(arm) = pending.pop() {
            if arms.insert(arm) {
                pending.extend(self.region(self.arm(arm).region).arm);
                if let Some(sites) = callers.remove(&arm) {
                    pending.extend(sites);
                }
            }
        }
        arms
    }

    /// The name for diagnostics omits the lowering context of the definition.
    pub fn component_name(&self, def: ComponentDefsId) -> &str {
        self.str(self.component_def(def).name)
            .trim_end_matches("$a11y")
            .trim_end_matches("$pop")
    }

    /// Timer rows before the first component range belong to the root.
    pub fn root_timers(&self) -> usize {
        self.component_def_timers
            .first()
            .map_or(self.timers.len(), |row| row.timers.start as usize)
    }

    /// A list supplies both arguments at activation, including its hidden arm.
    pub fn is_list_press(&self, handler: &super::HandlersRow) -> bool {
        handler.event == super::EventKind::Press
            && handler.args.len == 0
            && self
                .action(handler.action)
                .params
                .iter()
                .last()
                .is_some_and(|i| self.str(self.param(i).name) == "@list")
    }

    /// UIKit needs the modifier flags even when no action reads a MouseEvent.
    pub fn needs_press_detail(&self) -> bool {
        self.reads_mouse_record() || self.has_list_primary()
    }

    /// Whether the release archive needs activation of a list selection.
    pub fn has_list_primary(&self) -> bool {
        self.handlers.iter().any(|h| self.is_list_press(h))
    }

    /// Whether a press handler accepts the optional mouse record.
    pub fn takes_mouse_record(&self) -> bool {
        self.takes_event_record(super::EventKind::Press, 0)
    }

    /// A direct projection only needs the fields it reads. Any other use can
    /// forward the whole record to another action.
    fn reads_field(&self, id: ActionsId, field: impl Fn(u32) -> bool) -> bool {
        let action = self.action(id);
        let event = action.params.len - 1;
        let mut code = crate::bytecode::instructions_of(self.code_at(action.body))
            .flatten()
            .peekable();
        while let Some(op) = code.next() {
            if op.op == crate::Opcode::LoadParam
                && op.args[0] as u32 == event
                && !code.peek().is_some_and(|next| {
                    next.op == crate::Opcode::Field && !field(next.args[0] as u32)
                })
            {
                return true;
            }
        }
        false
    }

    /// Whether a native press must supply a pointer sample.
    pub fn reads_mouse_record(&self) -> bool {
        let presses = self
            .handlers
            .iter()
            .filter(|h| h.event == super::EventKind::Press);
        self.takes_record(presses, 0, |id| self.reads_field(id, |_| true))
    }

    /// Whether this handler uses the local point or forwards the whole record.
    pub fn reads_mouse_offsets(&self, handler: &super::HandlersRow) -> bool {
        handler.event == super::EventKind::Press
            && self.takes_record(core::iter::once(handler), 0, |id| {
                self.reads_field(id, |field| (7..9).contains(&field))
            })
    }

    /// Whether this handler uses the files of a paste or forwards the whole record.
    pub fn reads_paste_files(&self, handler: &super::HandlersRow) -> bool {
        handler.event == super::EventKind::Paste
            && self.takes_record(core::iter::once(handler), 0, |id| {
                self.reads_field(id, |field| field == 1)
            })
    }

    /// Whether this handler uses the items of a paste or forwards the whole record. The record
    /// has no such field in a plan where no action reads it.
    pub fn reads_paste_items(&self, handler: &super::HandlersRow) -> bool {
        let named = |field| self.str(self.field(field).name) == "items";
        let mut types = self.types.iter();
        let items = types
            .find(|t| self.str(t.name) == "ClipboardEvent")
            .and_then(|t| t.fields.iter().position(named));
        handler.event == super::EventKind::Paste
            && items.is_some_and(|items| {
                self.takes_record(core::iter::once(handler), 0, |id| {
                    self.reads_field(id, |field| field == items as u32)
                })
            })
    }

    /// Whether the handler reads the last InputEvent field or forwards the record.
    pub fn reads_selection_affinity(&self, handler: &super::HandlersRow) -> bool {
        self.takes_record(core::iter::once(handler), 0, |id| {
            self.reads_field(id, |field| field == 9)
        })
    }

    /// Whether an `input` handler uses `isComposing` or forwards the whole record.
    pub fn reads_composing(&self) -> bool {
        let inputs = self
            .handlers
            .iter()
            .filter(|h| h.event == super::EventKind::Input);
        self.takes_record(inputs, 1, |id| self.reads_field(id, |field| field == 8))
    }

    /// Whether a focus handler uses `relatedTarget` or `within`, or forwards the whole record.
    pub fn reads_focus_pairs(&self) -> bool {
        use super::EventKind::{Blur, Focus, Focusin, Focusout};
        let focus = |h: &&super::HandlersRow| matches!(h.event, Focus | Blur | Focusin | Focusout);
        self.takes_record(self.handlers.iter().filter(focus), 0, |id| {
            self.reads_field(id, |field| field >= 1)
        })
    }

    /// Whether the host needs to project recognized taps into local coordinates.
    pub fn uses_tap_positions(&self) -> bool {
        self.takes_event_record(super::EventKind::Dblclick, 0)
    }

    /// Whether this handler needs the position after its callers bind their arguments.
    pub fn takes_tap_position(&self, handler: &super::HandlersRow) -> bool {
        handler.event == super::EventKind::Dblclick
            && self.takes_record(core::iter::once(handler), 0, |_| true)
    }

    /// Whether pointer events have `characterRange`: only an app that reads the field has it.
    pub fn names_character(&self) -> bool {
        self.pointer_has("characterRange")
    }

    /// Whether pointer events have `isPrimary`: only an app that reads the field has it.
    pub fn names_primary(&self) -> bool {
        self.pointer_has("isPrimary")
    }

    /// Whether the pointer record includes a list of measured points.
    pub fn names_samples(&self) -> bool {
        self.pointer_has("samples")
    }

    /// Whether this handler uses `isPrimary` or forwards the whole record of a pointer event.
    pub fn reads_primary(&self, handler: &super::HandlersRow) -> bool {
        use super::EventKind::{
            Pointercancel, Pointerdown, Pointerdowncapture, Pointermove, Pointerup,
        };
        matches!(
            handler.event,
            Pointerdown | Pointerdowncapture | Pointermove | Pointerup | Pointercancel
        ) && self.names_primary()
            && self.takes_record(core::iter::once(handler), 0, |id| {
                self.reads_field(id, |field| field == POINTER_REQUIRED)
            })
    }

    /// UIKit needs a point relative to the visible box for capture, even without
    /// a target read. A hover reader alone does not need contact measurements.
    pub fn reads_touch_facts(&self) -> bool {
        if self.captures_down() {
            return true;
        }
        use super::EventKind::{
            Contextmenu, Pointercancel, Pointerdown, Pointerdowncapture, Pointermove, Pointerup,
        };
        let Some(extra) = self
            .optional_fields("PointerEvent")
            .position(|field| !matches!(field, "isPrimary" | "characterRange" | "samples"))
        else {
            return false;
        };
        let handlers = self.handlers.iter().filter(|h| {
            matches!(
                h.event,
                Contextmenu
                    | Pointerdown
                    | Pointerdowncapture
                    | Pointermove
                    | Pointerup
                    | Pointercancel
            )
        });
        self.takes_record(handlers, 0, |id| {
            self.reads_field(id, |index| index >= POINTER_REQUIRED + extra as u32)
        })
    }

    /// The fields of an event record after the ones that every app has, in the order of its type.
    /// An app that reads none of them has no such fields.
    pub fn optional_fields<'a>(&'a self, record: &'a str) -> impl Iterator<Item = &'a str> {
        let always = match record {
            "KeyboardEvent" => 8,
            "MouseEvent" => 9,
            _ => POINTER_REQUIRED as usize,
        };
        let row = self.types.iter().find(|ty| self.str(ty.name) == record);
        row.into_iter()
            .flat_map(move |ty| ty.fields.iter().skip(always))
            .map(|field| self.str(self.field(field).name))
    }

    /// Whether an action reads a field of a key or a press that only such an app has.
    pub fn reads_event_facts(&self) -> bool {
        ["KeyboardEvent", "MouseEvent"]
            .iter()
            .any(|record| self.optional_fields(record).next().is_some())
    }

    /// Capture needs the hit path even when no listener reads the target.
    pub fn captures_down(&self) -> bool {
        self.handlers
            .iter()
            .any(|h| h.event == crate::EventKind::Pointerdowncapture)
    }

    fn pointer_has(&self, field: &str) -> bool {
        self.types.iter().any(|ty| {
            self.str(ty.name) == "PointerEvent"
                && ty
                    .fields
                    .iter()
                    .any(|f| self.str(self.field(f).name) == field)
        })
    }

    /// The second argument of hover selects either the element box or the pointer.
    pub fn hover_pointer(&self, handler: &super::HandlersRow) -> bool {
        handler.event == super::EventKind::Hover
            && self.takes_record(core::iter::once(handler), 1, |action| {
                self.action(action).params.iter().last().is_some_and(|id| {
                    self.str(self.type_(self.param(id).ty).name) == "PointerEvent"
                })
            })
    }

    /// Follow action props through component uses, counting the event's scalar arguments.
    /// Only the shortest bound prefix for each action can expose a trailing parameter.
    pub fn takes_event_record(&self, event: super::EventKind, scalars: u32) -> bool {
        let handlers = self.handlers.iter().filter(|h| h.event == event);
        self.takes_record(handlers, scalars, |_| true)
    }

    /// Whether one of these handlers supplies a trailing record to a selected action.
    pub fn takes_record<'a>(
        &self,
        handlers: impl Iterator<Item = &'a super::HandlersRow>,
        scalars: u32,
        selected: impl Fn(super::ActionsId) -> bool,
    ) -> bool {
        let mut handlers = handlers.filter(|h| !self.is_list_press(h));
        let takes = |action, bound| self.action(action).params.len > bound && selected(action);
        let mut min_prop = u32::MAX;
        let mut max_prop = 0u32;
        for df in self.component_def_frames.iter() {
            if df.action_props.len > 0 {
                min_prop = min_prop.min(df.action_props.start);
                max_prop = max_prop.max(df.action_props.start.saturating_add(df.action_props.len));
            }
        }
        if min_prop >= max_prop {
            return handlers.any(|h| takes(h.action, h.args.len.saturating_add(scalars)));
        }
        const INLINE: usize = 32;
        let mut pending: SmallStack<(u32, u32, u32, u32), INLINE> = SmallStack::default();
        let prop_of = |a: ActionsId| {
            (a.0 >= min_prop && a.0 < max_prop)
                .then(|| self.component_action_prop(a))
                .flatten()
        };
        for h in handlers {
            let bound = h.args.len.saturating_add(scalars);
            if let Some((def, slot)) = prop_of(h.action) {
                pending.push((h.action.0, def.0, slot, bound));
            } else if takes(h.action, bound) {
                return true;
            }
        }
        if pending.is_empty() {
            return false;
        }
        let mut inline_seen = [(0u32, 0u32); INLINE];
        let mut seen_len = 0usize;
        let mut heap_seen: BTreeMap<u32, u32> = BTreeMap::new();
        while let Some((action, def, slot, bound)) = pending.pop() {
            if !heap_seen.is_empty() {
                if heap_seen.get(&action).is_some_and(|&prior| prior <= bound) {
                    continue;
                }
                heap_seen.insert(action, bound);
            } else if let Some(entry) = inline_seen[..seen_len]
                .iter_mut()
                .find(|(k, _)| *k == action)
            {
                if entry.1 <= bound {
                    continue;
                }
                entry.1 = bound;
            } else if seen_len < INLINE {
                inline_seen[seen_len] = (action, bound);
                seen_len += 1;
            } else {
                heap_seen.extend(inline_seen);
                heap_seen.insert(action, bound);
            }
            for frame in self.component_use_frames.iter() {
                if self.component_use(frame.use_id).def.0 == def {
                    if let Some(id) = frame.action_args.iter().nth(slot as usize) {
                        let arg = self.component_use_action(id);
                        let next_bound = bound.saturating_add(arg.curried.len);
                        if let Some((next_def, next_slot)) = prop_of(arg.target) {
                            pending.push((arg.target.0, next_def.0, next_slot, next_bound));
                        } else if takes(arg.target, next_bound) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Look up the [`ComponentDefFramesRow`] for `def`, if `def` is framed.
    pub fn def_frame(&self, def: ComponentDefsId) -> Option<&ComponentDefFramesRow> {
        self.component_def_frames.iter().find(|df| df.def == def)
    }

    /// Look up the [`ComponentUseFramesRow`] for `use_id`, if any.
    pub fn use_frame(&self, use_id: ComponentUsesId) -> Option<&ComponentUseFramesRow> {
        self.component_use_frames
            .iter()
            .find(|uf| uf.use_id == use_id)
    }

    /// If `derive` is a value-prop placeholder of a compiled component def, return `(def, index)`.
    pub fn component_prop(&self, derive: u32) -> Option<(ComponentDefsId, u32)> {
        self.component_defs.iter().enumerate().find_map(|(i, d)| {
            let k = derive.checked_sub(d.props.start)?;
            (k < d.props.len).then_some((ComponentDefsId(i as u32), k))
        })
    }

    fn walk_slot_ancestors<T>(
        &self,
        mut node: Option<NodesId>,
        mut arm: Option<ArmsId>,
        slot_region_to_use: &RegionMap,
        visited_slot_regions: &mut Vec<RegionsId>,
        mut on_region: impl FnMut(RegionsId) -> Result<Option<T>, ()>,
    ) -> Result<Option<T>, ()> {
        visited_slot_regions.clear();
        for _ in 0..=MAX_SITE_DEPTH {
            if let Some(n) = node {
                (node, arm) = (self.node(n).parent, self.node(n).arm);
            } else if let Some(a) = arm {
                let region = self.arm(a).region;
                if let Some(found) = on_region(region)? {
                    return Ok(Some(found));
                }
                if let Some(owner_use) = slot_region_to_use.get(region.0) {
                    if visited_slot_regions.contains(&region) {
                        return Err(());
                    }
                    visited_slot_regions.push(region);
                    let parent_u = self.component_use(ComponentUsesId(owner_use));
                    (node, arm) = (parent_u.parent, parent_u.arm);
                } else {
                    (node, arm) = (self.region(region).parent, self.region(region).arm);
                }
            } else {
                return Ok(None);
            }
        }
        Err(())
    }

    /// Whether this plan needs visit-owned route result dispatch.
    pub fn has_route_results(&self) -> bool {
        #[cfg(exact_route_results)]
        {
            !self.route_results.is_empty()
        }
        #[cfg(not(exact_route_results))]
        {
            false
        }
    }

    pub(crate) fn validate_components(&self) -> Result<(), PlanError> {
        #[cfg(exact_route_results)]
        for (i, row) in self.route_results.iter().enumerate() {
            let navigation = self.action(row.action);
            let valid = navigation.writes.len == 1
                && navigation
                    .writes
                    .iter()
                    .all(|w| Some(self.write(w).slot) == self.router)
                && i.checked_sub(1)
                    .is_none_or(|j| self.route_results[j].action.0 < row.action.0)
                && match row.receiver {
                    None => row.args.len == 1,
                    Some(id) => {
                        let receiver = self.action(id);
                        row.args.is_empty()
                            && receiver.params.len == 1
                            && !receiver.writes.is_empty()
                            && receiver
                                .writes
                                .iter()
                                .all(|w| self.slot(self.write(w).slot).owner.is_some())
                    }
                };
            if !valid {
                return Err(PlanError::BadReference {
                    table: "route_results",
                    row: i as u32,
                    field: "action",
                });
            }
        }
        for (i, input) in self.visit_inputs.iter().enumerate() {
            let slot = self.slot(input.slot);
            let owner = slot.owner;
            let previous = i.checked_sub(1).map(|j| &self.visit_inputs[j]);
            if (self.router.is_none() && self.keyed_input_region(slot).is_none())
                || self.resource(input.resource).each.len != 2
                || owner.is_none()
                || previous.is_some_and(|p| {
                    p.resource.0 > input.resource.0
                        || (p.resource == input.resource
                            && (p.slot.0 >= input.slot.0 || self.slot(p.slot).owner != owner))
                })
            {
                return Err(PlanError::BadReference {
                    table: "visit_inputs",
                    row: i as u32,
                    field: "slot",
                });
            }
        }
        if self.component_defs.is_empty()
            && self.component_uses.is_empty()
            && self.component_def_frames.is_empty()
            && self.component_def_timers.is_empty()
            && self.component_use_frames.is_empty()
            && self.component_slots.is_empty()
        {
            return Ok(());
        }
        let bad = |table, row, field| PlanError::BadReference {
            table,
            row: row as u32,
            field,
        };
        for (i, d) in self.component_defs.iter().enumerate() {
            if d.props
                .iter()
                .any(|p| !self.derive(p).unsettled || self.derive(p).owner != Some(d.arm))
            {
                return Err(bad("component_defs", i, "props"));
            }
        }
        // Determine whether this plan uses Slice-B framed component tables (which allow
        // nested DAG `component_uses` up to depth 16 and `component_slots`).
        let framed = self.uses_frames_format();
        // An arm can belong to a definition or to a fill whose caller supplies
        // the enclosing definition.
        let mut carrier_to_def = RegionMap::new(self.regions.len(), self.component_defs.len());
        for (i, d) in self.component_defs.iter().enumerate() {
            let region_id = self.arm(d.arm).region;
            let region = self.region(region_id);
            if region.parent.is_some() || region.arm.is_some() {
                return Err(bad("component_defs", i, "arm"));
            }
            carrier_to_def.insert(region_id.0, i as u32);
        }
        let carrier_to_def = carrier_to_def.finish();
        let slot_count = self
            .component_use_frames
            .iter()
            .filter(|uf| uf.slot_arm.is_some())
            .count();
        let mut slot_region_to_use = RegionMap::new(self.regions.len(), slot_count);
        for (i, uf) in self.component_use_frames.iter().enumerate() {
            if let Some(arm) = uf.slot_arm {
                let region_id = self.arm(arm).region;
                let region = self.region(region_id);
                if region.parent.is_some() || region.arm.is_some() {
                    return Err(bad("component_use_frames", i, "slot_arm"));
                }
                slot_region_to_use.insert(region_id.0, uf.use_id.0);
            }
        }
        let slot_region_to_use = slot_region_to_use.finish();
        let mut raw_edges: Vec<(u32, u32)> = Vec::new();
        let mut visited_slot_regions: Vec<RegionsId> = Vec::new();
        for (i, u) in self.component_uses.iter().enumerate() {
            if u.args.len != self.component_def(u.def).props.len {
                return Err(bad("component_uses", i, "args"));
            }
            let enclosing_def = self
                .walk_slot_ancestors(
                    u.parent,
                    u.arm,
                    &slot_region_to_use,
                    &mut visited_slot_regions,
                    |region| match carrier_to_def.get(region.0) {
                        Some(_) if !framed => Err(()),
                        found => Ok(found),
                    },
                )
                .map_err(|()| bad("component_uses", i, "arm"))?;
            if let Some(parent_def) = enclosing_def {
                raw_edges.push((parent_def, u.def.0));
            }
        }
        if framed {
            // 3-color iterative DFS checking acyclicity and max nesting depth <= 16 (`LLP 1243.002` D1).
            const MAX_COMPONENT_DEPTH: u8 = 16;
            if !raw_edges.is_empty() {
                let n = self.component_defs.len();
                let mut offsets = vec![0u32; n + 1];
                // Count to the end of each adjacency list. Filling backwards
                // preserves declaration order and leaves the start of each list.
                for &(src, _) in &raw_edges {
                    offsets[src as usize] += 1;
                }
                for i in 1..=n {
                    offsets[i] += offsets[i - 1];
                }
                let mut targets = vec![0u32; raw_edges.len()];
                for (src, dst) in raw_edges.into_iter().rev() {
                    let next = &mut offsets[src as usize];
                    *next -= 1;
                    targets[*next as usize] = dst;
                }
                // 0 = unvisited, 1 = on stack, d + 1 = finished with depth d.
                let mut state = vec![0u8; n];
                let mut stack = [(0usize, 0usize, 0u8); MAX_COMPONENT_DEPTH as usize];
                for start in 0..n {
                    if state[start] != 0 {
                        continue;
                    }
                    stack[0] = (start, offsets[start] as usize, 1);
                    let mut sp = 1usize;
                    state[start] = 1;
                    while sp > 0 {
                        let (u, edge_idx, best) = stack[sp - 1];
                        let end = offsets[u + 1] as usize;
                        if edge_idx == end {
                            state[u] = best + 1;
                            sp -= 1;
                            if sp > 0 {
                                let d = best + 1;
                                if d > MAX_COMPONENT_DEPTH {
                                    return Err(bad("component_defs", stack[sp - 1].0, "arm"));
                                }
                                if d > stack[sp - 1].2 {
                                    stack[sp - 1].2 = d;
                                }
                            }
                            continue;
                        }
                        let v = targets[edge_idx] as usize;
                        stack[sp - 1].1 = edge_idx + 1;
                        match state[v] {
                            1 => return Err(bad("component_defs", v, "arm")),
                            0 => {
                                if sp >= MAX_COMPONENT_DEPTH as usize {
                                    return Err(bad("component_defs", u, "arm"));
                                }
                                state[v] = 1;
                                stack[sp] = (v, offsets[v] as usize, 1);
                                sp += 1;
                            }
                            s => {
                                let d = s;
                                if d > MAX_COMPONENT_DEPTH {
                                    return Err(bad("component_defs", u, "arm"));
                                }
                                if d > stack[sp - 1].2 {
                                    stack[sp - 1].2 = d;
                                }
                            }
                        }
                    }
                }
            }
            // Def timers are one run after the root's, in def order, so the root's are a prefix.
            let mut next = self.root_timers() as u32;
            for (i, row) in self.component_def_timers.iter().enumerate() {
                if (i > 0 && self.component_def_timers[i - 1].def.0 >= row.def.0)
                    || self.def_frame(row.def).is_none()
                {
                    return Err(bad("component_def_timers", i, "def"));
                }
                if row.timers.len == 0 || row.timers.start != next {
                    return Err(bad("component_def_timers", i, "timers"));
                }
                next = next
                    .checked_add(row.timers.len)
                    .ok_or_else(|| bad("component_def_timers", i, "timers"))?;
            }
            if next as usize != self.timers.len() {
                return Err(bad("component_def_timers", 0, "timers"));
            }
            for (i, df) in self.component_def_frames.iter().enumerate() {
                let def_arm = self.component_def(df.def).arm;
                if df.slots.iter().any(|s| self.slot(s).owner != Some(def_arm)) {
                    return Err(bad("component_def_frames", i, "slots"));
                }
            }
            // As in def_frame, the first frame determines the arity.
            if !self.component_use_frames.is_empty() {
                let mut stack_arity = [0u32; 64];
                let mut heap_arity = Vec::new();
                let arity: &mut [u32] = if self.component_defs.len() <= stack_arity.len() {
                    &mut stack_arity[..self.component_defs.len()]
                } else {
                    heap_arity.resize(self.component_defs.len(), 0);
                    &mut heap_arity
                };
                for frame in self.component_def_frames.iter().rev() {
                    arity[frame.def.0 as usize] = frame.action_props.len;
                }
                for (i, uf) in self.component_use_frames.iter().enumerate() {
                    let u = self.component_use(uf.use_id);
                    if uf.action_args.len != arity[u.def.0 as usize] {
                        return Err(bad("component_use_frames", i, "action_args"));
                    }
                }
            }
            for (i, sl) in self.component_slots.iter().enumerate() {
                let def_region = self.arm(self.component_def(sl.def).arm).region;
                let inside_def = self
                    .walk_slot_ancestors(
                        sl.parent,
                        sl.arm,
                        &slot_region_to_use,
                        &mut visited_slot_regions,
                        |region| Ok((region == def_region).then_some(())),
                    )
                    .map_err(|()| bad("component_slots", i, "def"))?
                    .is_some();
                if !inside_def {
                    return Err(bad("component_slots", i, "def"));
                }
            }
        }
        Ok(())
    }
}

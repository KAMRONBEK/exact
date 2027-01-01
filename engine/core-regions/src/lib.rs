//! Contract text rows at a keyed scene parent.
#![cfg_attr(exact_core_no_std, no_std)]
#![forbid(unsafe_code)]
extern crate alloc;
use alloc::{string::String, vec, vec::Vec};
pub mod template;
use exact_core_eval::{Scope, Trap};
#[cfg(exact_shared_derives)]
use exact_core_eval::{Shareable, Shared};
use exact_plan::{Plan, Value};
struct Region<B = template::ExecBody> {
    subject: B,
    key: Option<B>,
    /// The subject is computed in place, where no slot or derive has refused a number
    /// that is not finite: its NaNs are made the one NaN before its items are retained.
    computed: bool,
}
pub use exact_core::keyed::text::{attach, find, role, views};
pub type Row = exact_core::keyed::text::Row<Value>;
use exact_core::{keyed::tree::Siblings, layout_seam::Constraints, CoreFault, SlotId, Turn};
pub fn mount(turn: &mut Turn<'_>, space: Constraints, rows: Vec<Row>) -> Result<SlotId, CoreFault> {
    exact_core::keyed::text::mount(turn, space, rows, Value::text)
}
pub fn reconcile(turn: &mut Turn<'_>, parent: SlotId, rows: Vec<Row>) -> Result<(), CoreFault> {
    exact_core::keyed::text::reconcile(turn, parent, rows, Value::text)
}
use alloc::collections::{BTreeMap, BTreeSet};
use exact_plan::{Opcode, SlotsId};

// A window subscribes to captured slots even when a component or a fill
// supplies the value before the read reaches the enclosing item.
fn read_slot(
    context: &exact_core::keyed::instances::Context<Value>,
    outer: &mut dyn Scope,
    track_owned: bool,
    id: SlotsId,
    pc: usize,
) -> Result<Value, Trap> {
    let Some(value) = context.render_slot(id.0) else {
        return outer.slot(id, pc);
    };
    if track_owned {
        if let Some(reads) = outer.reads() {
            reads.insert(id.0 as usize);
        }
    }
    Ok(value.clone())
}

pub(crate) struct Item<'a> {
    region: Option<u32>,
    value: Option<&'a Value>,
    index: Option<usize>,
    outer: &'a mut dyn Scope,
    context: exact_core::keyed::instances::Context<Value>,
    initializing: BTreeMap<u32, Value>,
    track_owned: bool,
    forward_siblings: bool,
    track: Option<&'a dyn Fn(template::WindowRead)>,
    #[cfg(exact_shared_derives)]
    shared: Shared,
}
impl<'a> Item<'a> {
    fn inputs(
        context: &exact_core::keyed::instances::Context<Value>,
        outer: &'a mut dyn Scope,
        track: Option<&'a dyn Fn(template::WindowRead)>,
    ) -> Self {
        Self {
            context: context.clone(),
            track_owned: true,
            track,
            ..Self::branch(outer, None, None)
        }
    }

    fn row(outer: &'a mut dyn Scope, region: Option<u32>, value: &'a Value, index: usize) -> Self {
        Self {
            index: Some(index),
            ..Self::branch(outer, region, Some(value))
        }
    }

    fn branch(outer: &'a mut dyn Scope, region: Option<u32>, value: Option<&'a Value>) -> Self {
        Self {
            region,
            value,
            index: None,
            outer,
            context: Default::default(),
            initializing: BTreeMap::new(),
            track_owned: false,
            forward_siblings: false,
            track: None,
            #[cfg(exact_shared_derives)]
            shared: Default::default(),
        }
    }

    /// The region whose at-read derives this frame holds.
    #[cfg(exact_shared_derives)]
    fn owner(&self) -> Option<u32> {
        self.region
    }

    fn forwards_payload(&self) -> bool {
        if self.region.is_some() {
            return false;
        }
        if let Some(record) = self.track {
            record(template::WindowRead::Enclosing);
        }
        true
    }
}
// Lexical frames resolve props, slots and payloads locally. All other
// dependencies belong to the same outer graph and read set.
macro_rules! forward_reads {
    ($outer:ident $(, $before:ident)?) => {
        exact_core_eval::forward_scope!($outer $(, $before)?;
            derive, projected_derive, resource, projected_resource, mutation, resource_failure, mutation_failure,
            clock, routes, refuse, reads,
        );
        exact_core_eval::forward_scope!($outer; executable, slot_changes);
    };
}
pub(crate) use forward_reads;

// Item and component frames share local initialization and sibling ownership.
macro_rules! forward_frame {
    () => {
        #[cfg(exact_shared_derives)]
        fn shareable(&self) -> Option<&Shareable> {
            self.outer.shareable()
        }
        #[cfg(exact_shared_derives)]
        fn values(&mut self, region: Option<u32>) -> Option<&mut Shared> {
            if region.is_some() && region == self.owner() {
                Some(&mut self.shared)
            } else {
                self.outer.values(region)
            }
        }
        fn slot(&mut self, id: SlotsId, pc: usize) -> Result<Value, Trap> {
            if let Some(v) = self.initializing.get(&id.0) {
                return Ok(v.clone());
            }
            read_slot(&self.context, self.outer, self.track_owned, id, pc)
        }
        crate::forward_reads!(outer);
        fn siblings(&mut self) -> Option<(&mut Siblings<Value>, &mut BTreeSet<usize>)> {
            self.forward_siblings
                .then(|| self.outer.siblings())
                .flatten()
        }
    };
}

impl Scope for Item<'_> {
    fn component_prop(
        &mut self,
        plan: &Plan,
        derive: u32,
        pc: usize,
        depth: usize,
    ) -> Result<Option<Value>, Trap> {
        let value = match self.context.component_prop(derive) {
            Some(value) => Some(value.clone()),
            None => self.outer.component_prop(plan, derive, pc, depth)?,
        };
        if let (Some(_), Some(record)) = (&value, self.track) {
            record(template::WindowRead::Prop(derive));
        }
        Ok(value)
    }
    forward_frame!();
    fn cut(&self, region: Option<u32>) -> Option<u16> {
        if self.region.is_none() {
            return self.outer.cut(region);
        }
        if region.is_some() && self.region == region {
            Some(0)
        } else {
            self.outer.cut(region)?.checked_add(1)
        }
    }
    fn bound(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        if self.forwards_payload() {
            return self.outer.bound(depth, pc);
        }
        if depth == 0 {
            self.value
                .filter(|_| self.index.is_none())
                .cloned()
                .ok_or(Trap::BadScope { pc, depth })
        } else {
            self.outer.bound(depth - 1, pc)
        }
    }
    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        if self.forwards_payload() {
            return self.outer.item(depth, pc);
        }
        if depth == 0 {
            self.value
                .filter(|_| self.index.is_some())
                .cloned()
                .ok_or(Trap::BadScope { pc, depth })
        } else {
            self.outer.item(depth - 1, pc)
        }
    }
    fn index(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        if self.forwards_payload() {
            return self.outer.index(depth, pc);
        }
        if depth == 0 {
            self.index
                .map(|i| Value::Number(i as f64))
                .ok_or(Trap::BadScope { pc, depth })
        } else {
            self.outer.index(depth - 1, pc)
        }
    }
}
/// A cached argument or a kept row records its own reads and contributes them to its caller.
pub fn finish_reads(scope: &mut dyn Scope, prior: Option<BTreeSet<usize>>) -> BTreeSet<usize> {
    let (Some(cells), Some(prior)) = (scope.reads(), prior) else {
        return BTreeSet::new();
    };
    let reads = core::mem::replace(cells, prior);
    cells.extend(&reads);
    reads
}

type PropCache = Vec<Option<(Value, BTreeSet<usize>)>>;

pub(crate) enum Props {
    Captured(alloc::rc::Rc<[Value]>),
    Lazy {
        args: alloc::rc::Rc<[template::ExecBody]>,
        cache: PropCache,
    },
}

/// Lexical frame of one mounted `component_uses` occurrence (`LLP 1243.002` D2):
/// anchors `cut(Some(carrier_region))` to depth 0, resolves `def.props` placeholders
/// from the captured prop values (or by lazily evaluating caller argument expressions in `outer`),
/// and resolves def-local slots from `context` (or `initializing` during first-render slot init).
pub(crate) struct ComponentFrame<'a> {
    pub(crate) carrier_region: u32,
    pub(crate) props_start: u32,
    pub(crate) props: Props,
    pub(crate) context: exact_core::keyed::instances::Context<Value>,
    pub(crate) initializing: BTreeMap<u32, Value>,
    pub(crate) outer: &'a mut dyn Scope,
    pub(crate) track_owned: bool,
    pub(crate) forward_siblings: bool,
    #[cfg(exact_shared_derives)]
    pub(crate) shared: Shared,
}

impl ComponentFrame<'_> {
    /// Every use of the def has this region. The nearest frame is the reader's own, because
    /// a component cannot contain itself.
    #[cfg(exact_shared_derives)]
    fn owner(&self) -> Option<u32> {
        Some(self.carrier_region)
    }
}

fn caller_depth(depth: u16, pc: usize) -> Result<u16, Trap> {
    depth.checked_sub(1).ok_or(Trap::BadScope { pc, depth })
}

impl Scope for ComponentFrame<'_> {
    fn component_prop(
        &mut self,
        plan: &Plan,
        derive: u32,
        pc: usize,
        depth: usize,
    ) -> Result<Option<Value>, Trap> {
        let Some(index) = derive.checked_sub(self.props_start) else {
            return self.outer.component_prop(plan, derive, pc, depth);
        };
        let index = index as usize;
        match &mut self.props {
            Props::Captured(values) if index < values.len() => Ok(Some(values[index].clone())),
            Props::Lazy { args, cache } if index < args.len() => {
                if cache.len() <= index {
                    cache.resize_with(index + 1, || None);
                }
                // A header, key and row can share the value but subscribe separately.
                if let Some((value, reads)) = &cache[index] {
                    if let Some(cells) = self.outer.reads() {
                        cells.extend(reads);
                    }
                    return Ok(Some(value.clone()));
                }
                if depth >= exact_core_eval::MAX_CALL_DEPTH {
                    return Err(Trap::CallDepth { pc });
                }
                let prior = self.outer.reads().map(core::mem::take);
                let mut caller = Item::inputs(&self.context, self.outer, None);
                let value = args[index].run_at_depth(plan, &mut caller, depth + 1);
                let reads = finish_reads(self.outer, prior);
                let value = value?;
                cache[index] = Some((value.clone(), reads));
                Ok(Some(value))
            }
            _ => self.outer.component_prop(plan, derive, pc, depth),
        }
    }
    forward_frame!();
    fn cut(&self, region: Option<u32>) -> Option<u16> {
        if region == Some(self.carrier_region) {
            Some(0)
        } else {
            self.outer.cut(region)?.checked_add(1)
        }
    }
    fn bound(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        self.outer.bound(caller_depth(depth, pc)?, pc)
    }
    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        self.outer.item(caller_depth(depth, pc)?, pc)
    }
    fn index(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        self.outer.index(caller_depth(depth, pc)?, pc)
    }
}

/// The bytes every row of one candidate materializes, together.
struct Budget(usize);
impl Budget {
    fn charge_pc(&mut self, bytes: usize, pc: usize) -> Result<(), Trap> {
        self.0 = self.0.saturating_add(bytes);
        if self.0 > exact_plan::strings::MAX_STRING {
            return Err(Trap::ValueTooLarge { pc });
        }
        Ok(())
    }
}

pub(crate) struct Run<'a, 'h> {
    scratch: exact_core_eval::Scratch,
    props: PropCache,
    args: Vec<Value>,
    budget: Budget,
    hook: &'a mut template::Hook<'h>,
}

impl<'a, 'h> Run<'a, 'h> {
    fn new(hook: &'a mut template::Hook<'h>) -> Self {
        Self {
            scratch: Default::default(),
            props: Vec::new(),
            args: Vec::new(),
            budget: Budget(0),
            hook,
        }
    }

    fn usage(&self, rows: usize) -> (usize, usize, usize) {
        (
            rows,
            self.budget.0,
            self.hook.as_deref().map_or(0, template::Sole::outer_bytes),
        )
    }

    fn charge(&mut self, p: &Plan, bytes: usize, pc: usize) -> Result<(), Trap> {
        self.budget.charge_pc(bytes, pc)?;
        if let Some(keep) = self.hook.as_deref_mut() {
            keep.charge_outer(p, bytes)?;
        }
        Ok(())
    }

    fn caller<'s>(
        &self,
        context: &'s exact_core::keyed::instances::Context<Value>,
        base: &'s mut dyn Scope,
    ) -> template::CallerScope<'s> {
        template::CallerScope {
            context,
            base,
            track_owned: self
                .hook
                .as_deref()
                .is_some_and(template::Sole::tracks_owned),
        }
    }

    fn evaluate(
        &mut self,
        body: &template::ExecBody,
        p: &Plan,
        scope: &mut dyn Scope,
        row: Option<u32>,
    ) -> Result<Value, Trap> {
        let capture = row.and_then(|r| self.hook.as_deref_mut()?.row_style(r));
        let Some(slot) = capture.filter(|s| s.as_ref().is_none_or(|s| s.checks.len() < 16)) else {
            return body.run_with(&mut self.scratch, p, scope);
        };
        let Some(mut prior) = scope.reads().map(core::mem::take) else {
            return body.run_with(&mut self.scratch, p, scope);
        };
        let result = body.run_with(&mut self.scratch, p, scope);
        let reads = scope.reads().unwrap();
        if let Ok(value) = &result {
            if !reads.is_empty() {
                let style = slot.get_or_insert_with(Default::default);
                style.checks.push((body.clone(), value.clone()));
                style.reads.append(reads);
            }
        }
        prior.append(reads);
        *reads = prior;
        result
    }

    /// Charge a reused site and skip it, or return the frame opened for rendering.
    fn begin<'s>(
        &mut self,
        scope: &'s mut dyn Scope,
        position: usize,
        path: &str,
        rows: usize,
        guard_unchanged: bool,
        may_stand: bool,
    ) -> Option<&'s Siblings<Value>> {
        let (parts, reads) = scope.siblings().unwrap();
        let bytes = parts.begin(
            position,
            path,
            reads,
            self.usage(rows),
            exact_plan::strings::MAX_STRING - self.budget.0,
            guard_unchanged,
            |outer| {
                may_stand
                    && self
                        .hook
                        .as_deref_mut()
                        .is_none_or(|h| h.retain(path, outer))
            },
        );
        if let Some(bytes) = bytes {
            self.budget.0 += bytes;
            None
        } else {
            Some(parts)
        }
    }

    fn finish(&self, scope: &mut dyn Scope, position: usize, rows: usize, first_else: bool) {
        let (parts, reads) = scope.siblings().unwrap();
        parts.finish(position, reads, self.usage(rows), first_else);
    }
}
impl Region {
    /// The subject as its items and payload are retained (LLP 1190 C10).
    fn subject(
        &self,
        p: &Plan,
        scope: &mut dyn Scope,
        scratch: &mut exact_core_eval::Scratch,
    ) -> Result<Value, Trap> {
        if let template::ExecBody::Steps(steps) = &self.subject {
            return scratch.run_retained(steps, p, scope);
        }
        let subject = self.subject.run_with(scratch, p, scope)?;
        Ok(if self.computed {
            exact_core_eval::one_nan(subject)
        } else {
            subject
        })
    }
    fn visit(
        &self,
        p: &Plan,
        scope: &mut dyn Scope,
        (region, path, watch_row, subject): (u32, &str, Option<u32>, Option<Value>),
        run: &mut Run<'_, '_>,
        mut emit: impl FnMut(usize, String, &mut Item<'_>, &mut Run<'_, '_>) -> Result<(), Trap>,
    ) -> Result<(), Trap> {
        let subject = match (subject, watch_row) {
            (Some(subject), _) => subject,
            (_, Some(_)) => run.evaluate(&self.subject, p, scope, watch_row)?,
            _ => self.subject(p, scope, &mut run.scratch)?,
        };
        let mismatch = Trap::TypeMismatch {
            pc: self.subject.return_pc(),
            op: Opcode::Return,
        };
        let Some(key) = self.key.as_ref() else {
            let (branch, value) = match p.regions[region as usize].kind {
                exact_plan::RegionKind::Match => match &subject {
                    Value::Option(some) => (usize::from(some.is_none()), some.as_deref()),
                    _ => return Err(mismatch),
                },
                _ => {
                    let cond = subject.as_bool().ok_or(mismatch)?;
                    (usize::from(!cond), None)
                }
            };
            let prefix = template::address(path, if branch == 0 { "0" } else { "1" });
            return emit(
                branch,
                prefix,
                &mut Item::branch(scope, Some(region), value),
                run,
            );
        };
        let Value::List(items) = subject else {
            return Err(mismatch);
        };
        // Every key is validated before any row is initialized, as the kept rows and the
        // current engine validate them: a later row's refused key is the turn's refusal.
        let mut keys = Keys {
            text: String::new(),
            ends: Vec::with_capacity(items.len()),
            mono: Mono::Start,
        };
        for (index, value) in items.iter().enumerate() {
            let (raw, bytes, _) = Self::raw(
                key,
                p,
                scope,
                (region, index, value),
                &mut run.scratch,
                &mut run.budget,
            )?;
            keys.push(key.return_pc(), &raw)?;
            if let Some(keep) = run.hook.as_deref_mut() {
                keep.charge_outer(p, bytes)?;
            }
        }
        let mut prefixes = Vec::with_capacity(items.len());
        keys.for_each_numbered(&template::Fresh(0), 0, |id| {
            prefixes.push(template::address(path, id));
        });
        if let Some((parts, _)) = scope.siblings() {
            let tabs = exact_core::keyed::tree::TAB_STACK_READS && template::over_tabs(p, region);
            parts.occurrences(
                &prefixes,
                &items,
                exact_core_eval::equivalent,
                |old, new| tabs && template::same_tab(old, new),
            );
        }
        for ((index, value), prefix) in items.iter().enumerate().zip(prefixes) {
            let mut frame = Item::row(scope, Some(region), value, index);
            emit(0, prefix, &mut frame, run)?;
        }
        Ok(())
    }
    /// The key, its byte charge and whether it reads only this row.
    fn raw(
        key: &template::ExecBody,
        p: &Plan,
        scope: &mut dyn Scope,
        (region, index, value): (u32, usize, &Value),
        scratch: &mut exact_core_eval::Scratch,
        budget: &mut Budget,
    ) -> Result<(Value, usize, bool), Trap> {
        let (raw, own) = match key.direct_item0() {
            Some(Some(i)) => (exact_core_eval::op::record_field(value, i, 3)?, true),
            Some(None) => (value.clone(), true),
            None => {
                let mut frame = Own {
                    frame: Item::row(scope, Some(region), value, index),
                    beyond: core::cell::Cell::new(false),
                };
                (key.run_with(scratch, p, &mut frame)?, !frame.beyond.get())
            }
        };
        // Refuse an oversized key before checking its type.
        let bytes = raw.text_len().saturating_add(24);
        budget.charge_pc(bytes, key.return_pc())?;
        Ok((raw, bytes, own))
    }
    /// Evaluate `occurrences` for a keyed region, emitting `runs: Some(...)` for pure
    /// end-only appends, prepends, or end-trims when every kept key is unique and depends
    /// only on its item. Falls back to the full `keys` walk on any duplicate or general edit.
    fn occurrences_with_runs(
        &self,
        p: &Plan,
        scope: &mut dyn Scope,
        region: u32,
        kept: &dyn template::Kept,
    ) -> Result<template::Occurrences, Trap> {
        let mut scratch = Default::default();
        let subject = self.subject(p, scope, &mut scratch)?;
        let mismatch = Trap::TypeMismatch {
            pc: self.subject.return_pc(),
            op: Opcode::Return,
        };
        let (Value::List(items), Some(key)) = (subject, self.key.as_ref()) else {
            return Err(mismatch);
        };
        if let Some(old_len) = kept.unique_len(false) {
            if old_len > 0
                && items.len() != old_len
                && template::delivered::own_item_only(&p.code_at(p.regions[region as usize].key))
            {
                if let Some(fast) =
                    self.try_end_runs(&items, key, p, scope, region, kept, old_len)?
                {
                    return Ok(fast);
                }
            }
        }
        let mut keyed = Vec::new();
        let mut keys = Keys::default();
        let mut budget = Budget(kept.charged());
        let key_pc = key.return_pc();
        let empty_identity: alloc::rc::Rc<str> = alloc::rc::Rc::from("");
        for (index, value) in items.iter().enumerate() {
            if keys.ends.is_empty() {
                if let Some(bytes) = kept.stands(index, value) {
                    budget.charge_pc(bytes, key_pc)?;
                    continue;
                }
            }
            let (raw, bytes, own) = Self::raw(
                key,
                p,
                scope,
                (region, index, value),
                &mut scratch,
                &mut budget,
            )?;
            let standing = keys
                .ends
                .is_empty()
                .then(|| kept.identity(index, &raw))
                .flatten();
            let identity = if let Some(id) = standing {
                id
            } else {
                keys.push(key_pc, &raw)?;
                if keys.ends.len() == 1 {
                    let remaining = items.len() - index - 1;
                    keys.ends.reserve(remaining);
                    keys.text.reserve(remaining.saturating_mul(12));
                    keyed.reserve(remaining + 1);
                }
                empty_identity.clone()
            };
            keyed.push((
                index,
                template::Keyed {
                    identity,
                    key: raw,
                    item: value.clone(),
                    bytes,
                    own,
                },
            ));
        }
        let from = keyed.len() - keys.ends.len();
        let prefix = items.len() - keys.ends.len();
        if prefix < items.len() {
            keys.assign_identities(kept, prefix, &mut keyed[from..]);
        }
        Ok(template::Occurrences {
            len: items.len(),
            keyed,
            runs: None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn end_keys(
        &self,
        slice: &[Value],
        key: &template::ExecBody,
        p: &Plan,
        scope: &mut dyn Scope,
        region: u32,
        kept: &dyn template::Kept,
        start_index: usize,
        budget: &mut Budget,
    ) -> Result<Option<Vec<(usize, template::Keyed)>>, Trap> {
        let mut keyed = Vec::with_capacity(slice.len());
        let mut seen: Option<alloc::collections::BTreeSet<String>> =
            (slice.len() > 8).then(Default::default);
        let mut scratch = Default::default();
        for (offset, value) in slice.iter().enumerate() {
            let index = start_index + offset;
            let (raw, bytes, own) =
                Self::raw(key, p, scope, (region, index, value), &mut scratch, budget)?;
            let identity = typed(key.return_pc(), &raw)?;
            let dup = kept.identity_index(&identity).is_some()
                || match &mut seen {
                    Some(set) => !set.insert(identity.clone()),
                    None => keyed
                        .iter()
                        .any(|(_, k): &(usize, template::Keyed)| &*k.identity == identity),
                };
            if dup {
                return Ok(None);
            }
            keyed.push((
                index,
                template::Keyed {
                    identity: alloc::rc::Rc::from(identity),
                    key: raw,
                    item: value.clone(),
                    bytes,
                    own,
                },
            ));
        }
        Ok(Some(keyed))
    }

    #[allow(clippy::too_many_arguments)]
    fn try_end_runs(
        &self,
        items: &[Value],
        key: &template::ExecBody,
        p: &Plan,
        scope: &mut dyn Scope,
        region: u32,
        kept: &dyn template::Kept,
        old_len: usize,
    ) -> Result<Option<template::Occurrences>, Trap> {
        let new_len = items.len();
        if new_len == 0 {
            return Ok(None);
        }
        let count = old_len.min(new_len);
        // Try a change at the back, then one at the front. Charge keys in document order.
        for (old, new) in [(0, 0), (old_len - count, new_len - count)] {
            let mut standing = items[new..new + count].iter().enumerate();
            let Some(bytes) = standing.try_fold(0usize, |sum, (i, item)| {
                Some(sum.saturating_add(kept.stands(old + i, item)?))
            }) else {
                continue;
            };
            let mut budget = Budget(0);
            if new == 0 {
                budget.charge_pc(bytes, key.return_pc())?;
            }
            let keyed = if new_len > count {
                let (start, fresh) = if new == 0 {
                    (count, &items[count..])
                } else {
                    (0, &items[..new])
                };
                let Some(rows) =
                    self.end_keys(fresh, key, p, scope, region, kept, start, &mut budget)?
                else {
                    return Ok(None);
                };
                rows
            } else {
                Vec::new()
            };
            if new != 0 {
                budget.charge_pc(bytes, key.return_pc())?;
            }
            return Ok(Some(template::Occurrences {
                len: new_len,
                keyed,
                runs: Some(vec![(old, new, count)]),
            }));
        }
        Ok(None)
    }
}

/// A key's evaluation in its item's frame, noting whether it read anything but its own
/// item and index: a key that did not is a function of them alone.
struct Own<'a> {
    frame: Item<'a>,
    beyond: core::cell::Cell<bool>,
}
impl Own<'_> {
    fn outside(&self) {
        self.beyond.set(true);
    }
}
impl Scope for Own<'_> {
    crate::forward_reads!(frame, outside);
    exact_core_eval::forward_scope!(frame, outside;
        component_prop, slot, store, demand, send, param, bound,
    );
    // A kept value adds to `reads`, which notes that the key read beyond its item.
    exact_core_eval::forward_scope!(frame; cut);
    #[cfg(exact_shared_derives)]
    exact_core_eval::forward_scope!(frame; shareable, values);
    fn index(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        if depth != 0 {
            self.outside();
        }
        self.frame.index(depth, pc)
    }
    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        if depth != 0 {
            self.outside();
        }
        self.frame.item(depth, pc)
    }
}

/// The same typed identity indexes a row at render time and locates it on reveal.
pub fn key_identity(raw: &Value) -> Option<String> {
    typed(0, raw).ok()
}

fn typed(pc: usize, raw: &Value) -> Result<String, Trap> {
    let mut out = String::with_capacity((raw.text_len() + 2).max(8));
    write_key(&mut out, pc, raw)?;
    Ok(out)
}

fn write_key(out: &mut String, pc: usize, raw: &Value) -> Result<(), Trap> {
    match raw {
        Value::Number(n) if !n.is_finite() => return Err(Trap::NonFiniteKey { pc }),
        Value::Number(n) => {
            out.push_str("n:");
            if (0.0..1e15).contains(n) && (*n as u64) as f64 == *n {
                template::push_u64(out, *n as u64);
            } else {
                use core::fmt::Write;
                write!(out, "{}", exact_num::Shortest(*n)).unwrap();
            }
        }
        Value::Bool(b) => out.push_str(if *b { "b:true" } else { "b:false" }),
        v if v.is_str() => {
            out.push_str("s:");
            out.push_str(v.text());
        }
        _ => {
            return Err(Trap::TypeMismatch {
                pc,
                op: Opcode::Return,
            })
        }
    }
    Ok(())
}

#[cfg(not(exact_core_no_std))]
#[derive(Clone, Copy)]
struct KeyBuildHasher(u64);

#[cfg(not(exact_core_no_std))]
impl Default for KeyBuildHasher {
    fn default() -> Self {
        use core::hash::BuildHasher;
        let seed = std::collections::hash_map::RandomState::new().hash_one(0u64);
        Self(seed | 1)
    }
}

#[cfg(not(exact_core_no_std))]
struct KeyHasher(u64);

#[cfg(not(exact_core_no_std))]
impl core::hash::BuildHasher for KeyBuildHasher {
    type Hasher = KeyHasher;
    #[inline]
    fn build_hasher(&self) -> KeyHasher {
        KeyHasher(self.0)
    }
}

#[cfg(not(exact_core_no_std))]
impl core::hash::Hasher for KeyHasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.0 ^ (bytes.len() as u64).wrapping_mul(K);
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            let word = u64::from_ne_bytes(chunk.try_into().unwrap());
            h = (h.rotate_left(5) ^ word).wrapping_mul(K);
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            let mut tail = 0u64;
            for &b in rem {
                tail = (tail << 8) | u64::from(b);
            }
            h = (h.rotate_left(5) ^ tail).wrapping_mul(K);
        }
        self.0 = h;
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.0 = (self.0.rotate_left(5) ^ (i as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

#[derive(Default, Clone, Copy)]
enum Mono {
    #[default]
    Start,
    One(f64),
    Asc(f64),
    Desc(f64),
    None,
}

impl Mono {
    #[inline]
    fn push(&mut self, value: &Value) {
        let Value::Number(n) = *value else {
            *self = Self::None;
            return;
        };
        *self = match *self {
            Self::Start => Self::One(n),
            Self::One(prev) if n > prev => Self::Asc(n),
            Self::One(prev) if n < prev => Self::Desc(n),
            Self::Asc(prev) if n > prev => Self::Asc(n),
            Self::Desc(prev) if n < prev => Self::Desc(n),
            _ => Self::None,
        };
    }

    #[inline]
    fn is_strict(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Keep the changed keys together so duplicate counts can borrow their text.
/// A kept prefix already contains the occurrence numbers for its repeated keys.
#[derive(Default)]
struct Keys {
    text: String,
    ends: Vec<usize>,
    mono: Mono,
}

impl Keys {
    fn push(&mut self, pc: usize, value: &Value) -> Result<(), Trap> {
        write_key(&mut self.text, pc, value)?;
        self.ends.push(self.text.len());
        self.mono.push(value);
        Ok(())
    }

    fn assign_identities(
        &self,
        kept: &dyn template::Kept,
        prefix: usize,
        rows: &mut [(usize, template::Keyed)],
    ) {
        let mut iter = rows.iter_mut();
        self.for_each_numbered(kept, prefix, |id| {
            let (_, row) = iter.next().expect("row per numbered key");
            row.identity = alloc::rc::Rc::from(id);
        });
    }

    fn for_each_numbered(
        &self,
        kept: &dyn template::Kept,
        prefix: usize,
        mut visit: impl FnMut(&str),
    ) {
        // Strictly monotonic finite numeric keys with no standing prefix are guaranteed distinct,
        // avoiding duplicate-count hashing on ordered numeric tables.
        if prefix == 0 && self.mono.is_strict() {
            let mut start = 0;
            for &end in &self.ends {
                visit(&self.text[start..end]);
                start = end;
            }
            return;
        }
        // In a unique list each key occurs at most once in the unchanged prefix, and the
        // index tells where. Look up the changed keys when there are fewer of them.
        let indexed = prefix > self.ends.len() && kept.unique_len(true).is_some();
        let scan = if indexed { 0 } else { prefix };
        #[cfg(not(exact_core_no_std))]
        let mut counts = std::collections::HashMap::with_capacity_and_hasher(
            scan + self.ends.len(),
            KeyBuildHasher::default(),
        );
        #[cfg(exact_core_no_std)]
        let mut counts = BTreeMap::new();
        if indexed {
            let mut start = 0;
            for &end in &self.ends {
                let key = &self.text[start..end];
                start = end;
                if kept.identity_index(key).is_some_and(|i| i < prefix) {
                    counts.insert(key, 1usize);
                }
            }
        }
        for i in 0..scan {
            let id = kept.at(i);
            let (key, next) = id
                .strip_prefix('d')
                .and_then(|s| s.split_once(':'))
                .and_then(|(n, key)| Some((key, n.parse::<usize>().ok()? + 1)))
                .unwrap_or((id, 1));
            let count = counts.entry(key).or_insert(0usize);
            *count = (*count).max(next);
        }
        let mut start = 0;
        let mut dup = String::new();
        for &end in &self.ends {
            let key = &self.text[start..end];
            start = end;
            let n = counts.entry(key).or_insert(0usize);
            if *n == 0 {
                visit(key);
            } else {
                dup.clear();
                use core::fmt::Write;
                let _ = write!(dup, "d{n}:{key}");
                visit(&dup);
            }
            *n += 1;
        }
    }
}
pub mod mounted;

#[cfg(test)]
mod tests;

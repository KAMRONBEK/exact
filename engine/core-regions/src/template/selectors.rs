//! A row can ignore a changed slot only if every use compares it to this loop's key.
use super::*;
use alloc::collections::{BTreeMap, BTreeSet};
use exact_plan::{
    bytecode::{instructions_of, Instruction},
    ArmsId, Code,
};

#[derive(Default)]
pub(super) struct Cache {
    slots: RefCell<BTreeMap<(u32, usize), Option<Selection>>>,
    /// Whether a site, or an arm's content, reads more of a tab than its name.
    tabs: RefCell<BTreeMap<(u32, Result<Site, u32>), bool>>,
}

/// The fields of a tab's record.
const NAME: usize = 0;
const STACK: u64 = 1;

/// Whether `region` repeats over `nav.tabs`.
pub fn over_tabs(p: &Plan, region: u32) -> bool {
    let Some(router) = p.router else { return false };
    let row = &p.regions[region as usize];
    if row.kind != RegionKind::Each {
        return false;
    }
    let code = p.code_at(row.subject);
    let mut ops = instructions_of(code).map(|i| i.map(|i| (i.op, i.args[0])));
    ops.next() == Some(Ok((Opcode::LoadSlot, u64::from(router.0))))
        && ops.next() == Some(Ok((Opcode::Field, STACK)))
        && matches!(ops.next(), Some(Ok((Opcode::Return, _))))
}

/// Whether two records of `nav.tabs` name one tab, so that only their stacks can differ.
pub fn same_tab(old: &Value, new: &Value) -> bool {
    let name = |tab| exact_core_eval::op::record_field(tab, NAME as _, 0).ok();
    let old = name(old);
    old.is_some() && old == name(new)
}

#[derive(Default)]
pub(super) struct Deferred {
    /// Walk the content that a call passes to its body too. Without it a slot ends the walk.
    pub fills: bool,
    pub defs: BTreeSet<u32>,
    pub entered: Vec<u32>,
    pub cold: Vec<u32>,
    pub args: Vec<(Code, Option<ArmsId>)>,
}

impl Forest {
    /// Which keys a change to this slot can reach. Any other read
    /// or an incomplete proof returns `None` and keeps ordinary invalidation.
    fn selects(&self, p: &Plan, region: u32, slot: usize) -> Option<Selection> {
        let r = &p.regions[region as usize];
        let key = instructions_of(p.code_at(r.key))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let (ret, key) = key.split_last()?;
        let (load, fields) = key.split_first()?;
        if ret.op != Opcode::Return
            || load.args[0] != 0
            || !matches!(load.op, Opcode::LoadItem | Opcode::LoadIndex)
            || !fields.iter().all(|i| i.op == Opcode::Field)
        {
            return None;
        }

        let mut late = Deferred::default();
        let mut found = Selection::default();
        let mut seen = BTreeSet::new();
        let mut pending = Vec::new();
        let mut ops = Vec::new();
        let mut props = BTreeSet::new();
        let mut check = |code: Code, owner| {
            pending.push((code, owner));
            while let Some((code, owner)) = pending.pop() {
                let depth = p.frame_cut(owner, Some(ArmsId(r.arms.start)));
                // At a different depth the same load may name a different item.
                if !seen.insert((code.offset, code.len, depth)) {
                    continue;
                }
                ops.clear();
                for op in instructions_of(p.code_at(code)) {
                    ops.push(op.map_err(|_| String::new())?);
                }
                for (i, op) in ops.iter().enumerate() {
                    let id = op.args[0] as u32;
                    match op.op {
                        Opcode::LoadDerive => {
                            if let Some((def, _)) = p.component_prop(id) {
                                props.insert(def.0);
                            } else {
                                let d = p.derives.get(id as usize).ok_or_else(String::new)?;
                                pending.push((d.body, d.owner));
                            }
                        }
                        Opcode::LoadSlot if id as usize == slot => {
                            let d = depth.ok_or_else(String::new)?;
                            if compared(&ops, i, key, d) {
                                found.equality = true;
                            } else if let Some(edge) = edge(&ops, i, key, d) {
                                found.edges.push(edge);
                            } else {
                                return Err(String::new());
                            }
                        }
                        Opcode::LoadSlot
                        | Opcode::LoadItem
                        | Opcode::LoadIndex
                        | Opcode::LoadBound => {}
                        op if jump(op) || delivered::pure(op, id) => {}
                        _ => return Err(String::new()),
                    }
                }
            }
            Ok(())
        };
        late.entered.push(r.arms.start);
        self.check_late(p, &mut late, &mut check).ok()?;
        if !found.edges.is_empty() {
            let subject = instructions_of(p.code_at(r.subject))
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            let [n, call, ret] = subject.as_slice() else {
                return None;
            };
            if !matches!(n.op, Opcode::Number | Opcode::LoadSlot)
                || call.op != Opcode::Call
                || call.args[0] != exact_plan::Stdlib::Range as u64
                || ret.op != Opcode::Return
            {
                return None;
            }
        }
        // Only a call inside this loop proves what a lazy prop reads.
        props.is_subset(&late.defs).then_some(found)
    }

    /// Check the arms and arguments that a walk left for later, and those they lead to.
    fn check_late(
        &self,
        p: &Plan,
        late: &mut Deferred,
        check: &mut dyn FnMut(Code, Option<ArmsId>) -> Result<(), String>,
    ) -> Result<(), String> {
        while let Some(arm) = late.entered.pop().or_else(|| late.cold.pop()) {
            self.check_group(p, Group::Arm(arm), 0, Some(late), check)?;
        }
        for (code, owner) in core::mem::take(&mut late.args) {
            check(code, owner)?;
        }
        Ok(())
    }

    /// A directly fetched list can use the decoder's changed positions even when short.
    /// Keep sites within each row if a shared input could change just part of every row.
    pub(super) fn independent_rows(&self, p: &Plan, region: u32) -> bool {
        let row = &p.regions[region as usize];
        if delivered::resource(&p.code_at(row.subject)).is_none()
            || !delivered::own(&p.code_at(row.key))
        {
            return false;
        }
        let mut late = Deferred {
            fills: true,
            entered: vec![row.arms.start],
            ..Deferred::default()
        };
        self.check_late(p, &mut late, &mut |code, owner| {
            let depth = p.frame_cut(owner, Some(ArmsId(row.arms.start)));
            for op in instructions_of(p.code_at(code)) {
                let op = op.map_err(|_| String::new())?;
                let arg = op.args[0] as u32;
                match op.op {
                    Opcode::LoadItem | Opcode::LoadIndex if depth.is_some_and(|d| arg <= d) => {}
                    op if delivered::pure(op, arg) => {}
                    _ => return Err(String::new()),
                }
            }
            Ok(())
        })
        .is_ok()
    }

    /// Whether `site`, or the content of an arm, can depend on the stack of the tab whose
    /// loop is `region`: anything under it, now or in a handler, reads more of the tab than
    /// its name. An incomplete proof answers `true`.
    pub(super) fn reads_tab(&self, p: &Plan, region: u32, site: Result<Site, u32>) -> bool {
        let cache = self.selectors.get_or_init(Box::default);
        if let Some(&known) = cache.tabs.borrow().get(&(region, site)) {
            return known;
        }
        let reads = self.finds_tab(p, region, site).is_err();
        cache.tabs.borrow_mut().insert((region, site), reads);
        reads
    }

    fn finds_tab(&self, p: &Plan, region: u32, site: Result<Site, u32>) -> Result<(), String> {
        let row = Some(ArmsId(p.regions[region as usize].arms.start));
        let mut seen = BTreeSet::new();
        let mut check = |code: Code, owner| {
            let mut pending = vec![(code, owner)];
            while let Some((code, owner)) = pending.pop() {
                let depth = p.frame_cut(owner, row);
                // The arms around the content of a call end at the call. What it reads beyond
                // them can be the tab.
                let own = p.frame_cut(owner, None).map_or(0, |n| n.saturating_sub(1));
                if !seen.insert((code.offset, code.len, depth, own)) {
                    continue;
                }
                let tab = |id| depth.map_or(id >= own, |depth| id == depth);
                let mut ops = instructions_of(p.code_at(code));
                while let Some(op) = ops.next() {
                    let op = op.map_err(|_| String::new())?;
                    let id = op.args[0] as u32;
                    match op.op {
                        // The arguments of a call under `site` are checked with the call. A
                        // call around the tabs has no argument that reads one of them.
                        Opcode::LoadDerive if p.component_prop(id).is_none() => {
                            let d = p.derives.get(id as usize).ok_or_else(String::new)?;
                            pending.push((d.body, d.owner));
                        }
                        Opcode::LoadItem if tab(id) => match ops.next() {
                            Some(Ok(f)) if f.op == Opcode::Field && f.args[0] != STACK => {}
                            _ => return Err(String::new()),
                        },
                        _ => {}
                    }
                }
            }
            Ok(())
        };
        let mut late = Deferred {
            fills: true,
            ..Deferred::default()
        };
        match site {
            Ok(site) => self.check_site(p, site, 0, Some(&mut late), &mut check)?,
            Err(arm) => late.entered.push(arm),
        }
        self.check_late(p, &mut late, &mut check)
    }

    pub fn selected_keys(&self, p: &Plan, region: u32, scope: &dyn Scope) -> Option<Vec<String>> {
        self.selected_rows(p, region, scope, None)
            .map(|rows| rows.keys)
    }

    /// In a complete, stationary range keyed by its item, the key is also
    /// the position. A window or a sibling site only has identities.
    pub fn selected_rows(
        &self,
        p: &Plan,
        region: u32,
        scope: &dyn Scope,
        retained: Option<usize>,
    ) -> Option<SelectedRows> {
        let (slots, changes) = scope.slot_changes()?;
        let mut cache = self.selectors.get_or_init(Box::default).slots.borrow_mut();
        let mut keys = Vec::new();
        let mut spans = Vec::new();
        let mut visits = 0usize;
        let mut checked_range = false;
        for (&id, after) in changes {
            let read = cache
                .entry((region, id))
                .or_insert_with(|| self.selects(p, region, id))
                .as_ref()?;
            if read.equality {
                keys.push(crate::key_identity(&slots[id].value)?);
                keys.push(crate::key_identity(after)?);
            }
            for edge in &read.edges {
                let before = slots[id].value.as_number()?;
                let (a, b) = edge.cuts(before, after.as_number()?, |index| {
                    let source = slots.get(index)?;
                    source.cell?;
                    if changes.contains_key(&index) || p.slots.get(index)?.owner.is_some() {
                        return None;
                    }
                    source.value.as_number()
                })?;
                let interval = a.min(b)..a.max(b);
                if let Some(len) = retained {
                    // Even an empty intersection proves no retained row crossed this edge.
                    checked_range = true;
                    let clip = |i: i32| (i.max(0) as usize).min(len);
                    let span = clip(interval.start)..clip(interval.end);
                    if !span.is_empty() {
                        visits = visits.saturating_add(span.len());
                        // Overlapping comparisons can reach the same rows. Bound
                        // the work of visiting them before the caller deduplicates.
                        if visits >= len {
                            return None;
                        }
                        spans.push(span);
                    }
                } else {
                    if keys.len().saturating_add(interval.len()) > 64 {
                        return None;
                    }
                    for i in interval {
                        keys.push(crate::key_identity(&Value::Number(f64::from(i)))?);
                    }
                }
            }
        }
        (checked_range || !keys.is_empty()).then_some(SelectedRows { keys, spans })
    }
}

pub struct SelectedRows {
    pub keys: Vec<String>,
    pub spans: Vec<core::ops::Range<usize>>,
}

fn jump(op: Opcode) -> bool {
    matches!(op, Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone)
}

// Both operands and the comparison must be consecutive in one basic block.
// A jump into the middle could supply a different operand on the other path.
fn one_block(ops: &[Instruction], start: usize, end: usize) -> bool {
    !ops[..start]
        .iter()
        .any(|op| jump(op.op) && (ops[start].pc + 1..=end).contains(&(op.args[0] as usize)))
}

fn compared(ops: &[Instruction], slot: usize, key: &[Instruction], depth: u32) -> bool {
    let matches = |start: usize, operand: usize| {
        let end = start + key.len() + 1;
        let Some(eq) = ops.get(end) else { return false };
        let load = &ops[operand];
        matches!(eq.op, Opcode::Eq | Opcode::Ne)
            && load.op == key[0].op
            && load.args[0] == u64::from(depth)
            && ops[operand + 1..operand + key.len()]
                .iter()
                .zip(&key[1..])
                .all(|(a, b)| a.op == b.op && a.args == b.args)
            && one_block(ops, start, eq.pc)
    };
    matches(slot, slot + 1) || slot.checked_sub(key.len()).is_some_and(|i| matches(i, i))
}

#[derive(Default)]
pub(super) struct Selection {
    equality: bool,
    edges: Vec<Edge>,
}

enum Edge {
    Offset {
        offset: f64,
        inclusive: bool,
    },
    Mapped {
        origin: Option<usize>,
        steps: Vec<KeyStep>,
        inclusive: bool,
    },
}

enum KeyStep {
    Add(f64),
    Divide(f64),
}

impl Edge {
    fn cuts(
        &self,
        before: f64,
        after: f64,
        slot: impl Fn(usize) -> Option<f64>,
    ) -> Option<(i32, i32)> {
        match self {
            Self::Offset { offset, inclusive } => {
                let cut = |n: f64| {
                    let bound = n + offset;
                    let i = bound as i32;
                    (f64::from(i) == bound)
                        .then_some(i)?
                        .checked_add(i32::from(*inclusive))
                };
                Some((cut(before)?, cut(after)?))
            }
            Self::Mapped {
                origin,
                steps,
                inclusive,
            } => {
                if !before.is_finite() || !after.is_finite() {
                    return None;
                }
                let start = match origin {
                    Some(index) => slot(*index).filter(|n| n.is_finite())?,
                    None => 0.,
                };
                // Each operation preserves order. Search in evaluation order so
                // rounding at a boundary agrees with the binding.
                let cut = |bound| {
                    let mut lo = 0;
                    let mut hi = exact_plan::bytecode::MAX_LIST_STEPS as i32;
                    while lo < hi {
                        let mid = (lo + hi) / 2;
                        let mut value = start + f64::from(mid);
                        for step in steps {
                            value = match step {
                                KeyStep::Add(n) => value + n,
                                KeyStep::Divide(n) => value / n,
                            };
                        }
                        if value < bound || (*inclusive && value == bound) {
                            lo = mid + 1;
                        } else {
                            hi = mid;
                        }
                    }
                    lo
                };
                Some((cut(before), cut(after)))
            }
        }
    }
}

fn edge(ops: &[Instruction], slot: usize, key: &[Instruction], depth: u32) -> Option<Edge> {
    if key.len() != 1 || key[0].op != Opcode::LoadItem {
        return None;
    }
    let item = |op: &Instruction| op.op == Opcode::LoadItem && op.args[0] == u64::from(depth);
    let inclusive = |cmp| match cmp {
        Opcode::Ge | Opcode::Lt => Some(false),
        Opcode::Le | Opcode::Gt => Some(true),
        _ => None,
    };
    // i >= slot - constant or i <= slot + constant.
    if let [amount, arithmetic, cmp, ..] = &ops[slot + 1..] {
        if amount.op == Opcode::Number {
            let start = slot.checked_sub(1)?;
            if !item(&ops[start]) || !one_block(ops, start, cmp.pc) {
                return None;
            }
            let offset = match arithmetic.op {
                Opcode::Add => amount.number,
                Opcode::Sub => -amount.number,
                _ => return None,
            };
            return Some(Edge::Offset {
                offset,
                inclusive: inclusive(cmp.op)?,
            });
        }
    }
    let cmp = ops.get(slot + 1)?;
    let inclusive = inclusive(cmp.op)?;
    let mut start = slot;
    let mut steps = Vec::new();
    while let [.., n, op] = &ops[..start] {
        if n.op != Opcode::Number || !n.number.is_finite() {
            break;
        }
        steps.push(match op.op {
            Opcode::Add => KeyStep::Add(n.number),
            Opcode::Sub => KeyStep::Add(-n.number),
            Opcode::Div if n.number > 0. => KeyStep::Divide(n.number),
            _ => return None,
        });
        start -= 2;
    }
    let origin = match &ops[..start] {
        [.., i] if item(i) => {
            start -= 1;
            None
        }
        [.., a, b, op] if op.op == Opcode::Add => {
            start -= 3;
            let offset = if item(a) {
                b
            } else if item(b) {
                a
            } else {
                return None;
            };
            if offset.op != Opcode::LoadSlot {
                return None;
            }
            Some(offset.args[0] as usize)
        }
        _ => return None,
    };
    if !one_block(ops, start, cmp.pc) {
        return None;
    }
    steps.reverse();
    Some(Edge::Mapped {
        origin,
        steps,
        inclusive,
    })
}

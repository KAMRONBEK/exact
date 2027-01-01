//! Selection is a projection of the logical key order, including unmounted rows.
use super::*;
use exact_core_regions::key_identity;

struct Binding {
    action: ActionsId,
    keys: SlotsId,
    anchor: SlotsId,
    /// The state holds one optional key, and `none` is no choice yet.
    single: bool,
}

impl List {
    #[cfg(all(target_os = "ios", exact_list_selection))]
    pub(super) fn read_editing(&mut self, p: &Plan, scope: &mut dyn Scope) -> Result<(), Trap> {
        if let Some(binding) = Binding::at(p, self.site.region) {
            // UIKit chooses a single row without its editing mode.
            self.editing = !binding.single && binding.held(&scope.slot(binding.keys, 0)?).is_some();
        }
        Ok(())
    }

    fn primary(&self, plan: &Plan) -> Option<ActionsId> {
        if !cfg!(exact_list_primary) {
            return None;
        }
        let region = &plan.regions[self.site.region as usize];
        let parent = crate::lists::loop_list(plan, region)?;
        plan.node(parent)
            .handlers
            .iter()
            .map(|i| plan.handler(i))
            .find(|h| plan.is_list_press(h))
            .map(|h| h.action)
    }

    fn primary_args(&self, plan: &Plan, rows: Vec<usize>) -> [Value; 2] {
        let arm = plan.regions[self.site.region as usize].arms.start;
        [self.action_event(rows), Value::Number(arm.into())]
    }

    fn action_event(&self, rows: Vec<usize>) -> Value {
        let keys = rows.into_iter().map(|i| self.row(i).key.clone()).collect();
        Value::record(vec![Value::list(keys)])
    }

    fn selected_positions(&self, values: &[Value]) -> BTreeSet<usize> {
        let index = self.index.borrow();
        values
            .iter()
            .filter_map(|v| index.position(&key_identity(v)?))
            .collect()
    }

    fn ordered(&self, binding: &Binding, previous: &Value, values: &[Value]) -> Value {
        binding.selection(
            previous,
            self.selected_positions(values)
                .into_iter()
                .map(|i| self.row(i).key.clone()),
        )
    }

    // Every row reads the binding in project_selection, outside the bytecode
    // that proves which slots the row compares with its key.
    pub(super) fn bound_selection_changed(&self, p: &Plan, changed: &BTreeSet<usize>) -> bool {
        Binding::at(p, self.site.region).is_some_and(|b| changed.contains(&(b.keys.0 as usize)))
    }

    // The committed keys are sorted by position. A recycled row can find its
    // selection without scanning all the keys or evaluating the row key again.
    pub(super) fn project_selection(
        &self,
        p: &Plan,
        scope: &mut dyn Scope,
        i: usize,
        initial: Option<&core::cell::OnceCell<BTreeSet<usize>>>,
        nodes: &mut [Node<Value>],
        reads: &mut BTreeSet<usize>,
    ) -> Result<(), Trap> {
        let Some(binding) = Binding::at(p, self.site.region) else {
            return Ok(());
        };
        let value = scope.slot(binding.keys, 0)?;
        reads.insert(binding.keys.0 as usize);
        let bound = binding.held(&value);
        let selected = bound.is_some_and(|values| {
            // Restored keys can arrive out of order. Index them once for the first window.
            if let Some(initial) = initial {
                return initial
                    .get_or_init(|| self.selected_positions(values))
                    .contains(&i);
            }
            let index = self.index.borrow();
            values
                .binary_search_by_key(&Some(i), |v| index.position(&key_identity(v)?))
                .is_ok()
        });
        let id = crate::vocab::PropId::AccessibilitySelected as u16;
        let row = nodes.first_mut().ok_or(Trap::Malformed { pc: 0 })?;
        let (_, value) = row
            .fields
            .iter_mut()
            .find(|(field, _)| matches!(field, Field::Column(key, _) if *key == id))
            .ok_or(Trap::Malformed { pc: 0 })?;
        let selectable =
            bound.is_some() || (cfg!(target_os = "macos") && self.primary(p).is_some());
        *value = selectable.then_some(Value::Bool(selected));
        Ok(())
    }
}

impl Binding {
    fn at(p: &Plan, region: u32) -> Option<Self> {
        let parent = crate::lists::loop_list(p, &p.regions[region as usize])?;
        let action = crate::lists::selection(p, &p.node(parent))?;
        let mut writes = p.action(action).writes.iter().map(|i| p.write(i).slot);
        Some(Binding {
            action,
            keys: writes.next()?,
            anchor: writes.next()?,
            single: crate::lists::selects_one(p, action),
        })
    }

    /// The keys in `value`, or `None` while the list is out of its selection mode.
    fn held<'v>(&self, value: &'v Value) -> Option<&'v [Value]> {
        match value {
            Value::Option(Some(key)) if self.single => Some(core::slice::from_ref(&**key)),
            Value::Option(None) if self.single => Some(&[]),
            Value::Option(Some(keys)) => self.held(keys),
            Value::List(keys) => Some(keys),
            _ => None,
        }
    }

    fn selection(&self, previous: &Value, mut keys: impl Iterator<Item = Value>) -> Value {
        if self.single {
            return keys.next().map_or(Value::Option(None), Value::some);
        }
        let next = Value::list(keys.collect());
        if matches!(previous, Value::Option(_)) {
            Value::some(next)
        } else {
            next
        }
    }
}

/// A slot of the root, or of the visit or other component instance around a list.
fn bound(
    state: &State,
    changes: &BTreeMap<usize, Value>,
    context: &Context<Value>,
    slot: SlotsId,
) -> Option<Value> {
    if let Some((_, value)) = context.owner_slot(slot.0) {
        return Some(value.clone());
    }
    let index = slot.0 as usize;
    let root = || Some(&state.graph.slots.get(index)?.value);
    changes.get(&index).or_else(root).cloned()
}

/// Map an old position through the retained runs of a pending membership edit.
/// With no runs, gaps between fresh rows retain their previous positions.
fn retained_position(i: usize, edit: &exact_core_regions::template::Occurrences) -> Option<usize> {
    if let Some(runs) = &edit.runs {
        return runs
            .iter()
            .find_map(|&(old, new, len)| (old..old + len).contains(&i).then(|| new + (i - old)));
    }
    (i < edit.len
        && edit
            .keyed
            .binary_search_by_key(&i, |(pos, _)| *pos)
            .is_err())
    .then_some(i)
}

pub(in crate::state) struct ListSelection<'a> {
    list: &'a List,
    binding: Binding,
    value: Value,
    /// The row where a range starts. The row that the arrow keys go on from follows it after a
    /// NUL when it is another one.
    anchor: Value,
    maximum: usize,
}

pub(in crate::state) struct RowSelection<'a> {
    list: ListSelection<'a>,
    row: usize,
    primary: Option<ActionsId>,
}

/// The bits of a key that a focused list answers. `ListKeys.swift` writes the same ones.
pub(super) mod keys {
    /// Towards the first row, and not the last.
    pub const UP: u8 = 1;
    /// Shift: the rows that are selected stay.
    pub const EXTEND: u8 = 2;
    /// Option: as far as the list goes.
    pub const TO_END: u8 = 4;
    /// Select All.
    pub const ALL: u8 = 8;
    /// Delete, which the list's `delete` answers.
    pub const DELETE: u8 = 16;
    pub const OPEN: u8 = 32;
}

/// What a click or a key does to the selected rows.
#[derive(Clone, Copy)]
enum Step {
    Only(usize),
    Toggle(usize),
    Range(usize),
    Key(u8),
}

impl State {
    pub(in crate::state) fn initial_selection(&self, plan: &Plan) -> Option<ActionIntents> {
        let mut intents = ActionIntents::default();
        for (_, list) in WindowReader::lists(WindowReader::new(Some(self))) {
            let Some(binding) = Binding::at(plan, list.site.region) else {
                continue;
            };
            let context = &list.site.context;
            let value = bound(self, &BTreeMap::new(), context, binding.keys)?;
            if let Some(values) = binding.held(&value).filter(|v| !v.is_empty()) {
                let next = list.ordered(&binding, &value, values);
                if next == value {
                    continue;
                }
                if plan.slot(binding.keys).owner.is_none() {
                    intents.writes.push((binding.keys, next));
                } else {
                    let writes = &mut intents.locals;
                    context
                        .stage(writes, binding.keys.0, next, |_, _| false)
                        .ok()?;
                    intents.opened.push(context.clone());
                }
            }
        }
        (!intents.writes.is_empty() || !intents.locals.is_empty()).then_some(intents)
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// A native multi-select gesture sets membership even when it crosses a row twice.
    /// The first selected row can open an optional binding.
    pub fn set_row_selected(
        &mut self,
        target: SlotId,
        selected: bool,
        now: Option<f64>,
    ) -> Option<Result<Vec<SlotsId>, ActionError>> {
        let RowSelection { list, row, .. } = self.row_selection(target)?;
        let held = list.binding.held(&list.value).unwrap_or_default();
        let toggles = list.list.selected_positions(held).contains(&row) != selected;
        let step = toggles.then_some(Step::Toggle(row));
        let (action, args, _) = list.change(step, &|_| false);
        let context = list.list.site.context.clone();
        let missing = ActionError::Event(EventError::UnknownTarget(target));
        Some(self.sampled(now, missing, |s| s.invoke_input(action, &args, context)))
    }

    /// `None` if `key` is not Delete, and otherwise whether the list has a row to delete.
    pub fn deletes_selection(&self, list: SlotId, key: u8) -> Option<bool> {
        let selection = self.list_selection(self.list(list)?)?;
        let held = selection.binding.held(&selection.value);
        (key == keys::DELETE).then(|| held.is_some_and(|keys| !keys.is_empty()))
    }

    /// Answer a key of a focused list as AppKit's table does. The second result is the row that
    /// the key reached and that the list has to show. While an optional state is `none` the list
    /// selects nothing.
    pub fn move_selection(
        &mut self,
        list: SlotId,
        key: u8,
        now: Option<f64>,
    ) -> Option<(Result<Vec<SlotsId>, ActionError>, Option<usize>)> {
        let selection = self.list_selection(self.list(list)?)?;
        if !selection.editing() {
            return Some((Ok(Vec::new()), None));
        }
        if cfg!(exact_list_primary) && key == keys::OPEN {
            let action = selection.list.primary(&self.plan)?;
            let held = selection.binding.held(&selection.value)?;
            let refuses = self.refusals(selection.list);
            let rows = selection
                .list
                .selected_positions(held)
                .into_iter()
                .filter(|&i| !refuses(i))
                .collect::<Vec<_>>();
            drop(refuses);
            if rows.is_empty() {
                return Some((Ok(Vec::new()), None));
            }
            let args = selection.list.primary_args(&self.plan, rows);
            let context = selection.list.site.context.clone();
            let missing = ActionError::Event(EventError::UnknownTarget(list));
            let changed = self.sampled(now, missing, |s| s.invoke_input(action, &args, context));
            return Some((changed, None));
        }
        let step = Some(Step::Key(key));
        let (action, args, reached) = selection.change(step, &self.refusals(selection.list));
        let context = selection.list.site.context.clone();
        let missing = ActionError::Event(EventError::UnknownTarget(list));
        let changed = self.sampled(now, missing, |s| s.invoke_input(action, &args, context));
        Some((changed, reached.filter(|_| key != keys::ALL)))
    }

    pub(in crate::state) fn press_row<const IOS: bool>(
        &mut self,
        target: SlotId,
        mouse: impl FnOnce(&Self) -> Option<Value>,
    ) -> Option<Result<Vec<SlotsId>, ActionError>> {
        let selection = self
            .row_selection(target)
            .filter(|row| row.handles_press())?;
        let mouse = mouse(self);
        let flag = |i: usize| match &mouse {
            Some(Value::Record(fields)) => fields.get(i) == Some(&Value::Bool(true)),
            _ => false,
        };
        let RowSelection { list, row, primary } = &selection;
        let context = list.list.site.context.clone();
        if let Some(action) = primary.filter(|_| cfg!(exact_list_primary) && !flag(0) && !flag(3)) {
            // Assistive activation carries no pointer or a keyboard record with zero clicks.
            let activate = match &mouse {
                Some(Value::Record(fields)) => {
                    matches!(fields.get(6), Some(Value::Number(0. | 2.)))
                }
                _ => true,
            };
            let open = if IOS {
                list.binding.single || !list.editing()
            } else {
                activate
            };
            let group = (!IOS)
                .then(|| self.selected_with(list.list, *row))
                .flatten();
            if open {
                let select = if IOS {
                    list.binding.single
                } else {
                    group.is_none()
                };
                let refuses = self.refusals(list.list);
                if refuses(*row) {
                    return Some(Ok(Vec::new()));
                }
                let mut rows = group.unwrap_or_else(|| vec![*row]);
                rows.retain(|&i| i == *row || !refuses(i));
                let args = list.list.primary_args(&self.plan, rows);
                if select {
                    let (change, keys, _) = list.change(Some(Step::Only(*row)), &refuses);
                    drop(refuses);
                    // Publish the selection and action together, even if the action removes a row.
                    return Some(self.settle(
                        &context,
                        |plan, state, _| {
                            let snapshot = BTreeMap::new();
                            let mut scope = Image::<DATA, SELECT>::new(state, &snapshot);
                            scope.context = context.clone();
                            scope.evaluate(plan, actions::Call::new(plan, change, &keys)?)?;
                            scope.evaluate(plan, actions::Call::new(plan, action, &args)?)?;
                            #[cfg(exact_confirm_leave)]
                            {
                                scope.turn.user_move = true;
                            }
                            scope.intents()
                        },
                        |_, _| Ok(()),
                    ));
                }
                drop(refuses);
                return Some(self.invoke_input(action, &args, context));
            }
            if group.is_some() {
                return Some(Ok(Vec::new()));
            }
        }
        // A second tap on iOS takes a row out of several, and keeps the only one.
        let step = if flag(3) {
            Step::Toggle(*row)
        } else if flag(0) {
            Step::Range(*row)
        } else if IOS && !list.binding.single {
            Step::Toggle(*row)
        } else {
            Step::Only(*row)
        };
        let (action, args, _) = list.change(Some(step), &self.refusals(list.list));
        Some(self.invoke_input(action, &args, context))
    }

    fn refusals<'s>(&'s self, list: &'s List) -> impl Fn(usize) -> bool + 's {
        let any = crate::lists::refuses_rows(&self.plan, list.site.region);
        move |row| any && self.refuses_selection(list, row)
    }

    /// A range leaves out a disabled row, also one that is not built. AppKit's table does the
    /// same with each row that its delegate refuses.
    fn refuses_selection(&self, list: &List, row: usize) -> bool {
        // A row that cannot be read stays out of a batch.
        let Some(rendered) = self.evaluate_row(list, row) else {
            return true;
        };
        let refusal = [crate::vocab::PropId::Disabled, crate::vocab::PropId::Inert];
        rendered.node.children.first().is_some_and(|row| {
            row.fields.iter().any(|(field, value)| {
                matches!(field, Field::Column(id, _) if refusal.iter().any(|&p| *id == p as u16))
                    && *value == Some(Value::Bool(true))
            })
        })
    }

    pub(in crate::state) fn row_selection(&self, target: SlotId) -> Option<RowSelection<'_>> {
        let wrapper = self.core.layout_output(target)?.parent?;
        let list = self.list(self.core.layout_output(wrapper)?.parent?)?;
        let Child::Row(row) = list.mounted.iter().find(|m| m.slot == Some(wrapper))?.child else {
            return None;
        };
        let list = self.list_selection(list)?;
        let primary = list.list.primary(&self.plan);
        Some(RowSelection { list, row, primary })
    }

    /// The keys that a menu takes when it opens on a row or on the list, in collection order. An
    /// empty list of keys replaces the ones of an earlier menu.
    pub(in crate::state) fn menu_snapshot(&self, target: SlotId) -> Option<Value> {
        let (id, list, rows) = if let Some(list) = self.list(target) {
            let ListSelection { binding, value, .. } = self.list_selection(list)?;
            let held = binding.held(&value).unwrap_or_default();
            let rows = list.selected_positions(held).into_iter().collect();
            (target, list, rows)
        } else {
            let RowSelection { list, row, .. } = self.row_selection(target)?;
            let wrapper = self.core.layout_output(target)?.parent?;
            let id = self.core.layout_output(wrapper)?.parent?;
            let rows = self.selected_with(list.list, row);
            (id, list.list, rows.unwrap_or_else(|| vec![row]))
        };
        Some(Value::record(vec![
            list.action_event(rows),
            Value::Number(id.slot.into()),
            Value::Number(id.generation.into()),
        ]))
    }

    /// Keep opening order across moves. A disabled row still vetoes the whole command.
    pub(in crate::state) fn menu_press(&self, snapshot: &Value) -> Option<(Value, Value)> {
        let Value::Record(fields) = snapshot else {
            return None;
        };
        let [Value::Record(event), Value::Number(slot), Value::Number(generation)] = &fields[..]
        else {
            return None;
        };
        let [Value::List(keys)] = &event[..] else {
            return None;
        };
        let list = self.list(SlotId {
            slot: *slot as u32,
            generation: *generation as u32,
        })?;
        let refuses = self.refusals(list);
        let mut remaining = None;
        for (i, key) in keys.iter().enumerate() {
            let Some(at) = list.index.borrow().position(&key_identity(key)?) else {
                remaining.get_or_insert_with(|| keys[..i].to_vec());
                continue;
            };
            if refuses(at) {
                return None;
            }
            if let Some(kept) = &mut remaining {
                kept.push(key.clone());
            }
        }
        let event = match remaining {
            Some(kept) if !kept.is_empty() => Value::record(vec![Value::list(kept)]),
            None if !keys.is_empty() => fields[0].clone(),
            _ => return None,
        };
        let arm = Value::Number(
            self.plan.regions[list.site.region as usize]
                .arms
                .start
                .into(),
        );
        Some((event, arm))
    }

    /// The rows that move with the row `at`: all the selected ones, if it is one of them.
    pub(super) fn selected_with(&self, list: &List, at: usize) -> Option<Vec<usize>> {
        let ListSelection { binding, value, .. } = self.list_selection(list)?;
        let rows = list.selected_positions(binding.held(&value)?);
        rows.contains(&at).then(|| rows.into_iter().collect())
    }

    fn list_selection<'s>(&'s self, list: &'s List) -> Option<ListSelection<'s>> {
        let binding = Binding::at(&self.plan, list.site.region)?;
        let read = |slot| {
            bound(
                self.state.as_ref()?,
                &BTreeMap::new(),
                &list.site.context,
                slot,
            )
        };
        let value = read(binding.keys)?;
        let anchor = read(binding.anchor)?;
        let mut ty = self.plan.slot(binding.keys).ty;
        if matches!(value, Value::Option(_)) {
            ty = self.plan.type_(ty).elem?;
        }
        Some(ListSelection {
            maximum: self
                .plan
                .list_maximum(ty)
                .map_or(usize::MAX, |n| n.get() as usize),
            list,
            binding,
            value,
            anchor,
        })
    }
}

impl RowSelection<'_> {
    pub(in crate::state) fn handles_press(&self) -> bool {
        self.list.editing() || (cfg!(exact_list_primary) && self.primary.is_some())
    }
}

impl ListSelection<'_> {
    fn editing(&self) -> bool {
        self.binding.held(&self.value).is_some()
    }

    /// The action that a step takes, and the row that it reached. The rules are those of AppKit's
    /// table (`NSTableView`), which leaves out each row that its delegate refuses.
    fn change(
        &self,
        step: Option<Step>,
        refuses: &dyn Fn(usize) -> bool,
    ) -> (ActionsId, Vec<Value>, Option<usize>) {
        let (list, action) = (self.list, self.binding.action);
        let before = list.selected_positions(self.binding.held(&self.value).unwrap_or_default());
        let Some((selected, anchor, lead)) =
            step.and_then(|step| self.stepped(step, &before, refuses))
        else {
            return (action, vec![self.value.clone(), self.anchor.clone()], None);
        };
        let keys = selected.into_iter().map(|i| list.row(i).key.clone());
        let next = self.binding.selection(&self.value, keys);
        let id = |i: usize| String::from(&*list.row(i).identity);
        let ends = match (anchor, lead) {
            (Some(anchor), Some(lead)) if anchor != lead => format!("{}\0{}", id(anchor), id(lead)),
            (_, lead) => lead.map(id).unwrap_or_default(),
        };
        (action, vec![next, Value::str(&ends)], lead)
    }

    /// The selected rows after a step, the row where the next range starts, and the row that the
    /// arrow keys go on from. `None` is a step that changes nothing.
    #[allow(clippy::type_complexity)]
    fn stepped(
        &self,
        step: Step,
        before: &BTreeSet<usize>,
        refuses: &dyn Fn(usize) -> bool,
    ) -> Option<(BTreeSet<usize>, Option<usize>, Option<usize>)> {
        let len = self.list.len();
        let single = self.binding.single;
        let (anchor, lead) = {
            let ends = self.anchor.as_str().unwrap_or_default();
            let (anchor, lead) = ends.split_once('\0').unwrap_or((ends, ends));
            let index = self.list.index.borrow();
            let find = |id| index.position(id).filter(|i| before.contains(i));
            (find(anchor), find(lead).or(before.last().copied()))
        };
        // The nearest row beyond `from`, or from the edge of the list, that can be selected.
        let next = |from: Option<usize>, up: bool| {
            let takes = |i: &usize| before.contains(i) || !refuses(*i);
            if up {
                (0..from.unwrap_or(len)).rev().find(takes)
            } else {
                (from.map_or(0, |i| i + 1)..len).find(takes)
            }
        };
        let only = |row| (BTreeSet::from([row]), Some(row), Some(row));
        let (selected, from, lead) = match step {
            Step::Toggle(row) if before.contains(&row) => {
                let mut selected = before.clone();
                selected.remove(&row);
                let last = selected.last().copied();
                (selected, last, last)
            }
            Step::Only(row) | Step::Toggle(row) | Step::Range(row) if single => only(row),
            Step::Only(row) => only(row),
            Step::Toggle(row) => {
                let mut selected = before.clone();
                selected.insert(row);
                (selected, Some(row), Some(row))
            }
            Step::Range(row) => {
                // The new range takes the place of the run that holds its first row.
                let from = anchor.or(lead).or_else(|| next(None, false)).unwrap_or(row);
                let mut selected = before.clone();
                for up in [true, false] {
                    let mut at = Some(from);
                    while let Some(i) = at.filter(|i| before.contains(i)) {
                        selected.remove(&i);
                        at = next(at, up);
                    }
                }
                let range = from.min(row)..=from.max(row);
                selected.extend(range.filter(|i| *i == from && before.contains(i) || !refuses(*i)));
                (selected, Some(from), Some(row))
            }
            Step::Key(keys::ALL) if single => return None,
            Step::Key(keys::ALL) => {
                let selected: BTreeSet<_> = (0..len).filter(|i| !refuses(*i)).collect();
                let last = selected.last().copied();
                (selected, anchor, last)
            }
            Step::Key(key) => {
                let up = key & keys::UP != 0;
                let extend = key & keys::EXTEND != 0 && !single;
                let to = if key & keys::TO_END != 0 {
                    next(None, !up)
                } else {
                    next(lead, up)
                };
                let to = to.or(lead)?;
                match lead {
                    Some(lead) if extend && key & keys::TO_END != 0 => {
                        let range = lead.min(to)..=lead.max(to);
                        let selected = range.filter(|i| before.contains(i) || !refuses(*i));
                        (selected.collect(), anchor, Some(to))
                    }
                    Some(lead) if extend => {
                        let mut selected = before.clone();
                        let behind = next(Some(lead), !up).filter(|i| before.contains(i));
                        let mut end = to;
                        if behind.is_none() && to != lead && before.contains(&to) {
                            selected.remove(&lead);
                        } else {
                            selected.insert(to);
                            // It goes on to the end of a run that it meets.
                            while let Some(i) = next(Some(end), up).filter(|i| before.contains(i)) {
                                end = i;
                            }
                        }
                        (selected, anchor, Some(end))
                    }
                    _ => only(to),
                }
            }
        };
        // A partial range could send the wrong keys to a batch action.
        if selected.len() > self.maximum {
            return None;
        }
        let from = from.filter(|i| selected.contains(i)).or(lead);
        Some((selected, from, lead))
    }
}

impl data::Staging<'_> {
    pub(in crate::state) fn reconcile_selection<const DATA: bool, const SELECT: u32>(
        &mut self,
        turn: &mut Turn<'_>,
        locals: &mut LocalWrites<Value>,
        styles: Option<&dyn crate::baked::Operands>,
        refused_style: &crate::field::RefusedStyle,
    ) -> Result<bool, rows::Failure> {
        let Some(region) = &self.state.region else {
            return Ok(false);
        };
        let mut reordered = false;
        if let Some(windows) = region.windows() {
            if !windows
                .regions
                .iter()
                .any(|&r| Binding::at(self.plan, r).is_some())
            {
                return Ok(false);
            }
            let mut changed: BTreeSet<_> = self.candidate.changes.keys().copied().collect();
            if self.state.now_ms != self.state.settled_ms {
                changed.insert(self.state.graph.clock_source());
            }
            if !locals.is_empty() || region.reads_any(&changed) {
                // Replay the enclosing arms only. A new list has no installed
                // site, and a retained one can have a new match payload.
                let source = region.program::<SELECT>();
                let links = region.kept_links.ok_or(CoreFault::InvalidPlan)?;
                let publish = crate::field::repeated::<SELECT>(
                    self.plan,
                    self.state.columns::<SELECT>(),
                    styles,
                    self.state.theme.as_ref(),
                    region.descriptions,
                    self.state.no_grid,
                    refused_style,
                );
                let program = rows::Program::new::<SELECT>(
                    self.state,
                    links,
                    source,
                    region.positions,
                    &publish,
                );
                let mut scope = Image::<DATA>::new(self.state, &self.candidate.changes);
                scope.questions = Some(&self.questions);
                let mut sites = windows.sites(program, &changed, locals, None);
                sites.selection_sites = Some(Vec::new());
                (region.render)(
                    source,
                    self.plan,
                    &mut scope,
                    &region.live,
                    locals,
                    &mut Some(&mut sites),
                )?;
                for site in sites.selection_sites.unwrap() {
                    reordered |= self.reconcile_list::<DATA, SELECT>(
                        turn,
                        region,
                        &site,
                        windows.at_site(&site),
                        locals,
                    )?;
                }
                return Ok(reordered);
            }
        }
        for (_, list) in WindowReader::lists(WindowReader::new(Some(self.state))) {
            reordered |=
                self.reconcile_list::<DATA, SELECT>(turn, region, &list.site, Some(list), locals)?;
        }
        Ok(reordered)
    }

    fn reconcile_list<const DATA: bool, const SELECT: u32>(
        &mut self,
        turn: &mut Turn<'_>,
        region: &MountedRegion,
        site: &SoleSite,
        list: Option<&List>,
        locals: &mut LocalWrites<Value>,
    ) -> Result<bool, rows::Failure> {
        let Some(binding) = Binding::at(self.plan, site.region) else {
            return Ok(false);
        };
        let slot = binding.keys.0 as usize;
        let changes = &self.candidate.changes;
        let unchanged = list.filter(|list| {
            !(self.state.now_ms != self.state.settled_ms
                && list.subject.contains(&self.state.graph.clock_source()))
                && !list.subject.iter().any(|i| changes.contains_key(i))
                && list.enclosing_change(self.plan, site) != EnclosingChange::Membership
                && !list.enclosing_reads(list.subject.iter().copied(), locals)
        });
        if unchanged.is_some_and(|list| {
            !changes.contains_key(&slot) && !list.enclosing_reads([slot].into_iter(), locals)
        }) {
            return Ok(false);
        }
        let read =
            |slot| bound(self.state, changes, &site.context, slot).ok_or(CoreFault::StaleScope);
        let previous = &read(binding.keys)?;
        let Some(values) = binding.held(previous).filter(|v| !v.is_empty()) else {
            self.stage_bound(turn, locals, site, binding.anchor, Value::str(""))?;
            return Ok(false);
        };
        let next = if let Some(list) = unchanged {
            list.ordered(&binding, previous, values)
        } else {
            let index = list.map(|l| l.index.borrow());
            let standing = list
                .zip(index.as_deref())
                .map(|(l, i)| Standing(l, i, Cell::default()));
            let kept: &dyn exact_core_regions::template::Kept = match &standing {
                Some(s) => s,
                None => &exact_core_regions::template::Fresh(0),
            };
            let mut scope = Image::<DATA>::new(self.state, changes);
            scope.questions = Some(&self.questions);
            let links = region.kept_links.ok_or(CoreFault::InvalidPlan)?;
            let found = within(&site.frames, &mut scope, |scope| {
                window_inputs(&site.context, scope, &|_| {}, |scope| {
                    (links.occurrences)(
                        region.program::<SELECT>(),
                        self.plan,
                        site.region,
                        scope,
                        kept,
                    )
                })
            })?;
            let retained = |id: &str| retained_position(index.as_ref()?.position(id)?, &found);
            let mut wanted: BTreeMap<_, _> = values
                .iter()
                .filter_map(|v| Some((key_identity(v)?, v)))
                .collect();
            let mut selected = BTreeMap::new();
            for (pos, row) in &found.keyed {
                if wanted.remove(&*row.identity).is_some() {
                    selected.insert(*pos, row.key.clone());
                }
            }
            for (id, key) in wanted {
                if let Some(i) = retained(&id) {
                    selected.insert(i, key.clone());
                }
            }
            binding.selection(previous, selected.into_values())
        };
        let reordered = previous != &next;
        if reordered {
            self.stage_bound(turn, locals, site, binding.keys, next)?;
        }
        Ok(reordered)
    }

    fn stage_bound(
        &mut self,
        turn: &mut Turn<'_>,
        locals: &mut LocalWrites<Value>,
        site: &SoleSite,
        slot: SlotsId,
        value: Value,
    ) -> Result<(), CoreFault> {
        if self.plan.slot(slot).owner.is_none() {
            return self.stage(turn, slot.0 as usize, value);
        }
        let same = exact_core_eval::equivalent;
        site.context.stage(locals, slot.0, value, same)?;
        if self
            .plan
            .visit_inputs
            .iter()
            .any(|input| input.slot == slot)
        {
            self.opened.push(site.context.clone());
        }
        self.ask_visits(|id| id == slot.0)
    }
}

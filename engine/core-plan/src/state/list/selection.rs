//! Selection is a projection of the logical key order, including unmounted rows.
use super::*;
use exact_core_regions::key_identity;

struct Binding {
    action: ActionsId,
    keys: SlotsId,
    anchor: SlotsId,
}

impl List {
    #[cfg(all(target_os = "ios", exact_list_selection))]
    pub(super) fn read_editing(&mut self, p: &Plan, scope: &mut dyn Scope) -> Result<(), Trap> {
        if let Some(binding) = Binding::at(p, self.site.region) {
            self.editing = keys(&scope.slot(binding.keys, 0)?).is_some();
        }
        Ok(())
    }

    fn selected_positions(&self, values: &[Value]) -> BTreeSet<usize> {
        let index = self.index.borrow();
        values
            .iter()
            .filter_map(|v| index.position(&key_identity(v)?))
            .collect()
    }

    fn ordered(&self, previous: &Value, values: &[Value]) -> Value {
        selection(
            previous,
            self.selected_positions(values)
                .into_iter()
                .map(|i| self.row(i).key.clone()),
        )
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
        let bound = keys(&value);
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
        *value = (!cfg!(target_os = "ios") || bound.is_some()).then_some(Value::Bool(selected));
        Ok(())
    }
}

impl Binding {
    fn at(p: &Plan, region: u32) -> Option<Self> {
        let parent = p.regions[region as usize].parent?;
        let action = crate::lists::selection(p, &p.node(parent))?;
        let mut writes = p.action(action).writes.iter().map(|i| p.write(i).slot);
        Some(Binding {
            action,
            keys: writes.next()?,
            anchor: writes.next()?,
        })
    }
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

fn keys(value: &Value) -> Option<&[Value]> {
    match value {
        Value::Option(Some(inner)) => keys(inner),
        Value::List(items) => Some(items),
        _ => None,
    }
}

fn selection(previous: &Value, values: impl Iterator<Item = Value>) -> Value {
    let next = Value::list(values.collect());
    if matches!(previous, Value::Option(_)) {
        Value::some(next)
    } else {
        next
    }
}

pub(in crate::state) struct RowSelection<'a> {
    list: &'a List,
    action: ActionsId,
    value: &'a Value,
    anchor: &'a str,
    row: usize,
    maximum: usize,
}

impl State {
    pub(in crate::state) fn initial_selection(&self, plan: &Plan) -> Option<ActionIntents> {
        let mut intents = ActionIntents::default();
        for (_, list) in WindowReader::lists(WindowReader::new(Some(self))) {
            let Some(binding) = Binding::at(plan, list.site.region) else {
                continue;
            };
            let value = &self.graph.slots[binding.keys.0 as usize].value;
            if let Some(values) = keys(value).filter(|v| !v.is_empty()) {
                let next = list.ordered(value, values);
                if &next != value {
                    intents.writes.push((binding.keys, next));
                }
            }
        }
        (!intents.writes.is_empty()).then_some(intents)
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
        let row = self.row_selection(target)?;
        let (action, args) = row.change(false, true, Some(selected));
        let missing = ActionError::Event(EventError::UnknownTarget(target));
        Some(self.sampled(now, missing, |s| {
            s.invoke(action, &args, Context::default(), |_, _| Ok(()))
        }))
    }

    pub(in crate::state) fn row_selection(&self, target: SlotId) -> Option<RowSelection<'_>> {
        let wrapper = self.core.layout_output(target)?.parent?;
        let list = self.list(self.core.layout_output(wrapper)?.parent?)?;
        let binding = Binding::at(&self.plan, list.site.region)?;
        let value = self.slot(binding.keys)?;
        let Child::Row(row) = list.mounted.iter().find(|m| m.slot == Some(wrapper))?.child else {
            return None;
        };
        let anchor = self.slot(binding.anchor)?.as_str()?;
        let mut ty = self.plan.slot(binding.keys).ty;
        if matches!(value, Value::Option(_)) {
            ty = self.plan.type_(ty).elem?;
        }
        Some(RowSelection {
            maximum: self
                .plan
                .list_maximum(ty)
                .map_or(usize::MAX, |n| n.get() as usize),
            list,
            action: binding.action,
            value,
            anchor,
            row,
        })
    }
}

impl RowSelection<'_> {
    pub(in crate::state) fn editing(&self) -> bool {
        keys(self.value).is_some()
    }

    pub(in crate::state) fn press(&self, mouse: Option<Value>) -> (ActionsId, Vec<Value>) {
        let flag = |i: usize| match &mouse {
            Some(Value::Record(fields)) => fields.get(i) == Some(&Value::Bool(true)),
            _ => false,
        };
        self.change(flag(0), cfg!(target_os = "ios") || flag(3), None)
    }

    fn change(&self, shift: bool, extend: bool, set: Option<bool>) -> (ActionsId, Vec<Value>) {
        let index = self.list.index.borrow();
        let mut selected = BTreeSet::new();
        if extend {
            selected.extend(
                keys(self.value)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|v| index.position(&key_identity(v)?)),
            );
        }
        let anchor = if shift {
            index.position(self.anchor).unwrap_or(self.row)
        } else {
            self.row
        };
        if set == Some(selected.contains(&self.row)) {
            return (
                self.action,
                vec![self.value.clone(), Value::str(self.anchor)],
            );
        }
        if shift || !selected.remove(&self.row) {
            for i in anchor.min(self.row)..=anchor.max(self.row) {
                selected.insert(i);
                if selected.len() > self.maximum {
                    // A partial range could send the wrong keys to a batch action.
                    return (
                        self.action,
                        vec![self.value.clone(), Value::str(self.anchor)],
                    );
                }
            }
        }
        let next = selection(
            self.value,
            selected.into_iter().map(|i| self.list.row(i).key.clone()),
        );
        (
            self.action,
            vec![next, Value::str(&self.list.row(anchor).identity)],
        )
    }
}

impl data::Staging<'_> {
    pub(in crate::state) fn reconcile_selection<const DATA: bool, const SELECT: u32>(
        &mut self,
        turn: &mut Turn<'_>,
        locals: &LocalWrites<Value>,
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
        locals: &LocalWrites<Value>,
    ) -> Result<bool, rows::Failure> {
        let Some(binding) = Binding::at(self.plan, site.region) else {
            return Ok(false);
        };
        let slot = binding.keys.0 as usize;
        let anchor = binding.anchor.0 as usize;
        let changes = &self.candidate.changes;
        let unchanged = list.filter(|list| {
            !(self.state.now_ms != self.state.settled_ms
                && list.subject.contains(&self.state.graph.clock_source()))
                && !list.subject.iter().any(|i| changes.contains_key(i))
                && list.enclosing_change(self.plan, site) != EnclosingChange::Membership
                && !list.enclosing_reads(list.subject.iter().copied(), locals)
        });
        if unchanged.is_some() && !changes.contains_key(&slot) {
            return Ok(false);
        }
        let read = |i: usize| changes.get(&i).unwrap_or(&self.state.graph.slots[i].value);
        let previous = read(slot);
        let Some(values) = keys(previous).filter(|v| !v.is_empty()) else {
            self.stage(turn, anchor, Value::str(""))?;
            return Ok(false);
        };
        let mut clear_anchor = false;
        let next = if let Some(list) = unchanged {
            list.ordered(previous, values)
        } else {
            let index = list.map(|l| l.index.borrow());
            let standing = list
                .zip(index.as_deref())
                .map(|(l, i)| Standing(l, i, Cell::default()));
            let kept: &dyn exact_core_regions::template::Kept = match &standing {
                Some(s) => s,
                None => &exact_core_regions::template::Fresh,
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
            let origin = read(anchor).as_str().unwrap_or_default();
            let mut anchored = origin.is_empty() || retained(origin).is_some();
            let mut wanted: BTreeMap<_, _> = values
                .iter()
                .filter_map(|v| Some((key_identity(v)?, v)))
                .collect();
            let mut selected = BTreeMap::new();
            for (pos, row) in &found.keyed {
                anchored |= row.identity == origin;
                if wanted.remove(&row.identity).is_some() {
                    selected.insert(*pos, row.key.clone());
                }
            }
            for (id, key) in wanted {
                if let Some(i) = retained(&id) {
                    selected.insert(i, key.clone());
                }
            }
            clear_anchor = !anchored;
            selection(previous, selected.into_values())
        };
        let reordered = previous != &next;
        if clear_anchor {
            self.stage(turn, anchor, Value::str(""))?;
        }
        if reordered {
            self.stage(turn, slot, next)?;
        }
        Ok(reordered)
    }
}

//! Work out what the known values in a published plan decide.
//!
//! A component's arguments and an `fn`'s body stand in the plan at each use. This pass puts the
//! value of each operation on known operands in its place, keeps only the taken side of a decided
//! condition, and reads through a derived value that is known or only names another one. It runs
//! before the page's derived values and bindings are numbered, so every later step sees its result.
use exact_core_eval::{lower, run_with_locals};
use exact_plan::asm::{Arg, Asm, Expansion};
use exact_plan::builder::PlanBuilder;
use exact_plan::bytecode::{instructions, page_derive, Instruction};
use exact_plan::{ActionsId, ArgsId, Code, Opcode, Operand, Plan, RegionKind, StrId, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;

/// The longest text to work out, in UTF-8 bytes. A longer one could stand at each of its readers.
const TEXT_MAX: usize = 256;
/// The longest chain of derived values to read through.
const CHAIN_MAX: usize = 64;
/// The most values of a shared component's input to work out a comparison for.
const CHOICES_MAX: usize = 16;

/// Where each statement of a rewritten action stood, by its action and its new place. The source
/// map names a statement by its first place.
pub(crate) type Moved = BTreeMap<(ActionsId, usize), usize>;

pub(crate) struct Settled {
    pub plan: Plan,
    /// The notes of the calls that the plan's code still holds.
    pub notes: contract_lower::Expansions,
    pub moved: Moved,
}

/// Whether [`settle`] leaves out a side of a condition or writes a value where an expression stood.
/// The caller then checks the plan as it is first, because a refusal can stand in what is left out
/// and some attributes admit only a literal.
pub(crate) fn decides(plan: &Plan) -> bool {
    let mut derives = Derives::default();
    let expression = |code| {
        Body::read(plan, plan.code(code), &[], &mut derives)
            .is_some_and(|body| !body.decided.is_empty() || body.changed && body.value.is_some())
    };
    decided(plan).next().is_some() || expressions(plan).into_iter().any(expression)
}

/// Evaluate only the props the expression reads, keeping arguments from the same call together.
/// A single live result leaves the expression to the rules for changing values.
pub(crate) fn at_calls(plan: &crate::plan::Plan, code: Code) -> Option<Vec<Value>> {
    let body = plan.code(code);
    let inputs: Vec<_> = crate::active::access(plan, code, Opcode::LoadDerive)
        .into_iter()
        .filter_map(|id| Some((id, plan.component_prop(id)?)))
        .collect();
    let mut caller = Derives::default();
    let Some(&(_, (def, _))) = inputs.first() else {
        return Some(vec![Body::read(plan, body, &[], &mut caller)?.value?]);
    };
    let mut values = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for call in plan.component_uses.iter().filter(|call| call.def == def) {
        let mut args = Vec::new();
        for &(id, (owner, index)) in &inputs {
            if owner != def {
                return None;
            }
            let arg = plan.arg(ArgsId(call.args.start + index)).expr;
            args.push((id, arg));
        }
        if !seen.insert(args.clone()) {
            continue;
        }
        let mut derives = Derives::default();
        for (id, arg) in args {
            let value = crate::plan::scalar_literal(plan, arg)
                .or_else(|| Body::read(plan, plan.code(arg), &[], &mut caller)?.value)?;
            derives.known.insert(id, Read::Value(value));
        }
        values.push(Body::read(plan, body, &[], &mut derives)?.value?);
    }
    (!values.is_empty()).then_some(values)
}

/// The plan with its known values worked out.
pub(crate) fn settle(plan: Plan, notes: &contract_lower::Expansions) -> Result<Settled, String> {
    let codes = expressions(&plan);
    let mut derives = Derives::default();
    let mut b = PlanBuilder::from_plan(plan);
    let mut settled = HashMap::new();
    let mut places = HashMap::new();
    for code in codes {
        let bytes = b.plan().code(code);
        let notes = notes.get(bytes).map_or(&[][..], Vec::as_slice);
        let body = Body::read(b.plan(), bytes, notes, &mut derives);
        if let Some(body) = body.filter(|body| body.changed) {
            let (asm, statements) = body.assemble(notes, &mut |text| b.str(text));
            settled.insert(code, b.code(asm));
            places.insert(code, statements);
        }
    }
    let mut moved = Moved::new();
    for (id, action) in b.plan().actions.iter().enumerate() {
        let id = ActionsId(id as u32);
        let statements = places.get(&action.body).into_iter().flatten();
        moved.extend(statements.map(|&(to, from)| ((id, to), from)));
    }
    let mut notes = notes.clone();
    notes.append(&mut b.expansions);
    b.rewrite_code(&mut |code| *code = settled.get(code).copied().unwrap_or(*code))?;
    let regions = decided(b.plan()).collect();
    let guards = crate::baked_arms::guards(&mut b, regions);
    let mut plan = b.finish().map_err(|error| error.to_string())?;
    for (region, subject) in guards {
        plan.regions[region].subject = subject;
    }
    compact(&mut plan);
    Ok(Settled { plan, notes, moved })
}

/// Every expression and action body of the plan once.
fn expressions(plan: &Plan) -> Vec<Code> {
    let mut seen = BTreeSet::new();
    let mut codes = Vec::new();
    plan.each_code(&mut |code| {
        if code.len != 0 && seen.insert(place(code)) {
            codes.push(code);
        }
    });
    codes
}

/// The conditions of the view that read as a literal.
fn decided(plan: &Plan) -> impl Iterator<Item = (usize, bool)> + '_ {
    let conditions = plan.regions.iter().enumerate();
    conditions
        .filter(|(_, region)| region.kind == RegionKind::When)
        .filter_map(|(id, region)| {
            let test = crate::plan::direct(plan, region.subject)?;
            (test.op == Opcode::Bool).then_some((id, test.args[0] != 0))
        })
}

fn place(code: Code) -> (u32, u32) {
    (code.offset, code.len)
}

/// Drop the replaced bodies. Later steps look for reads in all the code of a plan.
fn compact(plan: &mut Plan) {
    let old = std::mem::take(plan.code_mut());
    let mut bytes = Vec::new();
    let mut offsets = HashMap::new();
    plan.each_code_mut(&mut |code| {
        let body = &old[code.offset as usize..][..code.len as usize];
        code.offset = *offsets.entry(body).or_insert_with(|| {
            let offset = bytes.len() as u32;
            bytes.extend_from_slice(body);
            offset
        });
    });
    plan.replace_code(bytes);
}

/// What a read of a derived value comes to.
#[derive(Clone)]
enum Read {
    Value(Value),
    Derive(u32),
}

#[derive(Default)]
struct Derives {
    known: BTreeMap<u32, Read>,
    open: Vec<u32>,
    /// What the uses of a shared component pass for each input that is known at all of them.
    inputs: BTreeMap<u32, Vec<Value>>,
    /// The first argument of each use, by the component.
    uses: Option<BTreeMap<u32, Vec<u32>>>,
}

impl Derives {
    fn read(&mut self, plan: &Plan, id: u32) -> Read {
        if let Some(read) = self.known.get(&id) {
            return read.clone();
        }
        if self.open.len() == CHAIN_MAX || self.open.contains(&id) {
            return Read::Derive(id);
        }
        self.open.push(id);
        let read = self.body(plan, id).unwrap_or(Read::Derive(id));
        self.open.pop();
        self.known.insert(id, read.clone());
        read
    }

    fn body(&mut self, plan: &Plan, id: u32) -> Option<Read> {
        let row = &plan.derives[id as usize];
        if paged(plan, id) {
            return None;
        }
        // The body of a shared component's input is a placeholder.
        if let Some((def, index)) = plan.component_prop(id) {
            // A plain read stays, so that a text that is only shown stands in the arguments alone.
            let values = self.input(plan, def.0, index)?;
            self.inputs.insert(id, values);
            return None;
        }
        let body = Body::read(plan, plan.code(row.body), &[], self)?;
        if let Some(value) = body.value {
            return Some(Read::Value(value));
        }
        let mut items = body.items.iter().filter(|item| !matches!(item, Item::Gone));
        let (Some(Item::Op(op)), None) = (items.next(), items.next()) else {
            return None;
        };
        if op.op != Opcode::LoadDerive {
            return None;
        }
        // A settled value refuses before its readers run, and one worked out where it is read does not.
        let other = op.args[0] as u32;
        let source = &plan.derives[other as usize];
        (source.ty == row.ty && (row.unsettled || !source.unsettled) && !paged(plan, other))
            .then_some(Read::Derive(other))
    }

    /// The different values that the uses of a component pass for its input at `index`.
    fn input(&mut self, plan: &Plan, def: u32, index: u32) -> Option<Vec<Value>> {
        let uses = self.uses.get_or_insert_with(|| {
            let mut uses = BTreeMap::<_, Vec<_>>::new();
            for site in plan.component_uses.iter() {
                uses.entry(site.def.0).or_default().push(site.args.start);
            }
            uses
        });
        let mut values = Vec::new();
        for start in uses.get(&def)?.clone() {
            let code = plan.arg(ArgsId(start + index)).expr;
            let passed = Body::read(plan, plan.code(code), &[], self)?.values;
            // One use that passes what only the page knows leaves the input open.
            (!passed.is_empty()).then_some(())?;
            for value in passed {
                if !values.iter().any(|known| same(known, &value)) {
                    values.push(value);
                }
            }
            (values.len() <= CHOICES_MAX).then_some(())?;
        }
        Some(values)
    }
}

/// Whether two values print alike. Zero equals negative zero.
fn same(a: &Value, b: &Value) -> bool {
    a == b && a.to_bytes() == b.to_bytes()
}

struct Context<'a> {
    plan: &'a Plan,
    derives: &'a mut Derives,
}

fn paged(plan: &Plan, id: u32) -> bool {
    !plan.resource_pages.is_empty() && page_derive(plan, id as usize).is_some()
}

/// One step of the body to write.
enum Item {
    Op(Instruction),
    Known(Value),
    Jump(Opcode, usize),
    Label(usize),
    Bind,
    Load(usize),
    Drop,
    /// A step that a later one made unnecessary.
    Gone,
}

/// A value on the stack: known, and the item that pushes it, or read when the page runs.
#[derive(Clone)]
enum Entry {
    Known(Value, usize),
    /// An input of a shared component: each value that a use passes, and the item that reads it.
    Input(Rc<[Value]>, usize),
    /// The first item of a value that is a plain read, which cannot refuse.
    Live(Option<usize>),
}

#[derive(Clone)]
struct Local {
    bound: usize,
    value: Option<Value>,
}

/// The first side of a live choice can drop an outer local or hide its value
/// inside a shared call. The second side needs just that suffix restored.
#[derive(Default)]
struct SavedLocals {
    prefix: usize,
    tail: Vec<Local>,
}

impl SavedLocals {
    fn preserve_from(&mut self, locals: &[Local], at: usize) {
        if at < self.prefix {
            self.tail
                .extend(locals[at..self.prefix].iter().rev().cloned());
            self.prefix = at;
        }
    }
}

/// A local as the body binds it. One that nothing reads is left out.
struct Bound {
    outer: Option<usize>,
    /// Its place among the locals in force where it is read.
    index: usize,
    loads: usize,
    /// The items of its value, when reading that cannot refuse.
    simple: Option<Range<usize>>,
    /// The items that bind and drop it.
    steps: Vec<usize>,
    gone: bool,
}

/// A call whose known arguments decide nothing in it. They stay arguments, so that the page can
/// print the body once for all its calls.
struct Shared {
    range: Range<usize>,
    params: Vec<usize>,
}

/// An expression as it is worked out: what to write for the instructions passed so far.
struct Body {
    ops: Vec<Instruction>,
    items: Vec<Item>,
    bounds: Vec<Bound>,
    labels: usize,
    stack: Vec<Entry>,
    locals: Vec<Local>,
    saved: SavedLocals,
    /// For each instruction, the first item written for it and after it.
    places: Vec<usize>,
    /// Where each noted call ends, and its start.
    ends: BTreeSet<(usize, usize)>,
    /// The calls that came to a known value, by their end and start.
    known: BTreeSet<(usize, usize)>,
    /// The locals in force where each noted call begins. `None` for a call in an excluded side.
    starts: BTreeMap<usize, Option<Vec<Local>>>,
    /// The conditions decided so far.
    decided: Vec<usize>,
    shared: Vec<Shared>,
    /// Where each argument of a shared call that has begun is known again.
    hidden: Vec<(usize, usize, Value)>,
    value: Option<Value>,
    /// Each value it can have, when all are known.
    values: Vec<Value>,
    changed: bool,
}

impl Body {
    /// `None` for code that is not one expression or action in the shape the lowerer writes.
    fn read(plan: &Plan, code: &[u8], notes: &[Expansion], derives: &mut Derives) -> Option<Self> {
        let cx = &mut Context { plan, derives };
        let ops: Vec<_> = instructions(code).collect::<Result<_, _>>().ok()?;
        let last = ops.len().checked_sub(1)?;
        (ops[last].op == Opcode::Return).then_some(())?;
        let body = Self::settle(cx, ops, notes, Vec::new())?;
        let mut shared: Vec<_> = notes.iter().filter_map(|note| body.shares(note)).collect();
        if shared.is_empty() {
            return Some(body);
        }
        // Where two calls begin together, the outer one holds their arguments back until it ends.
        shared.sort_by_key(|call| (call.range.start, std::cmp::Reverse(call.range.end)));
        Self::settle(cx, body.ops, notes, shared)
    }

    fn settle(
        cx: &mut Context<'_>,
        ops: Vec<Instruction>,
        notes: &[Expansion],
        shared: Vec<Shared>,
    ) -> Option<Self> {
        let last = ops.len() - 1;
        let mut body = Self {
            items: Vec::with_capacity(ops.len()),
            bounds: Vec::new(),
            labels: 0,
            stack: Vec::new(),
            locals: Vec::new(),
            saved: SavedLocals::default(),
            places: vec![0; ops.len()],
            ends: BTreeSet::new(),
            known: BTreeSet::new(),
            starts: BTreeMap::new(),
            decided: Vec::new(),
            shared,
            hidden: Vec::new(),
            value: None,
            values: Vec::new(),
            changed: false,
            ops,
        };
        for note in notes {
            let (start, end) = (body.at(note.start.into())?, body.at(note.end.into())?);
            body.starts.insert(start, None);
            body.ends.insert((end, start));
        }
        body.run(cx, 0..last, 0)?;
        body.arrive(last, 0);
        let top = body.stack.pop();
        (body.stack.is_empty() && body.locals.is_empty()).then_some(())?;
        match top {
            Some(Entry::Known(value, _)) => {
                body.values = vec![value.clone()];
                body.value = Some(value);
            }
            Some(Entry::Input(values, _)) => body.values = values.to_vec(),
            // An action leaves no value.
            Some(Entry::Live(_)) | None => {}
        }
        body.omit_unread();
        Some(body)
    }

    fn shares(&self, note: &Expansion) -> Option<Shared> {
        let range = self.at(note.start.into())?..self.at(note.end.into())?;
        let locals = self.starts[&range.start].as_ref()?;
        let params: Vec<_> = (note.params.iter())
            .filter(|param| param.0 == Opcode::LoadLocal)
            .map(|param| usize::from(param.1))
            .filter(|&id| locals.get(id).is_some_and(|local| local.value.is_some()))
            .collect();
        let known = self.known.contains(&(range.end, range.start));
        let decides = known || self.decided.iter().any(|at| range.contains(at));
        (!decides && !params.is_empty()).then_some(Shared { range, params })
    }

    /// The instruction at an offset.
    fn at(&self, pc: u64) -> Option<usize> {
        self.ops.binary_search_by_key(&(pc as usize), |i| i.pc).ok()
    }

    /// Reach the instruction `at`, which ends the calls that began at `from` or later.
    fn arrive(&mut self, at: usize, from: usize) {
        while let Some((_, id, value)) = self.hidden.pop_if(|(end, ..)| *end <= at) {
            self.saved.preserve_from(&self.locals, id);
            self.locals[id].value = Some(value);
        }
        self.end_calls(at, from);
        self.places[at] = self.items.len();
        let Some(locals) = self.starts.get_mut(&at) else {
            return;
        };
        *locals = Some(self.locals.clone());
        let first = self.shared.partition_point(|call| call.range.start < at);
        for call in self.shared[first..]
            .iter()
            .take_while(|call| call.range.start == at)
        {
            for &id in &call.params {
                self.saved.preserve_from(&self.locals, id);
                if let Some(value) = self.locals[id].value.take() {
                    self.hidden.push((call.range.end, id, value));
                }
            }
        }
    }

    /// End the calls at `at` that began at `from` or later. A call can end with a side of a choice,
    /// where its value is still known, and the call around both ends at the same instruction.
    fn end_calls(&mut self, at: usize, from: usize) {
        let known = matches!(self.stack.last(), Some(Entry::Known(..)));
        for call in self.ends.extract_if((at, from)..(at + 1, 0), |_| true) {
            if known {
                self.known.insert(call);
            }
        }
    }

    fn push(&mut self, item: Item) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }

    fn know(&mut self, value: Value) {
        let item = self.push(Item::Known(value.clone()));
        self.stack.push(Entry::Known(value, item));
    }

    /// Take the entries from `from` off the stack, and what reads or writes them out of the items.
    fn discard(&mut self, from: usize) {
        for entry in self.stack.drain(from..) {
            if let Entry::Known(_, item) | Entry::Input(_, item) = entry {
                self.items[item] = Item::Gone;
            }
        }
    }

    /// Settle `range`, whose instructions may take only what stands above `floor` on the stack.
    fn run(&mut self, cx: &mut Context<'_>, range: Range<usize>, floor: usize) -> Option<()> {
        let mut at = range.start;
        while at < range.end {
            self.arrive(at, 0);
            let i = self.ops[at];
            at = match i.op {
                Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    self.choose(cx, at, range.end, floor)?
                }
                Opcode::Map | Opcode::Filter => self.each(cx, at, range.end, floor)?,
                _ => {
                    self.step(cx, i, floor)?;
                    at + 1
                }
            };
        }
        (at == range.end).then_some(())
    }

    fn choose(
        &mut self,
        cx: &mut Context<'_>,
        at: usize,
        limit: usize,
        floor: usize,
    ) -> Option<usize> {
        let i = self.ops[at];
        let other = self.at(i.args[0])?;
        let jump = other.checked_sub(1).filter(|&jump| jump > at)?;
        (self.ops[jump].op == Opcode::Jump).then_some(())?;
        let end = self.at(self.ops[jump].args[0])?;
        (other <= end && end <= limit && self.stack.len() > floor).then_some(())?;
        // An option stays on the stack for the side that reads it.
        let base = self.stack.len() - 1;
        let test = |value: &Value| match (i.op, value) {
            (Opcode::JumpIfFalse, Value::Bool(test)) => Some(*test),
            (Opcode::JumpIfNone, Value::Option(value)) => Some(value.is_some()),
            _ => None,
        };
        let same_literal = || {
            if jump != at + 2 || end != other + 1 {
                return false;
            }
            let (a, b) = (self.ops[at + 1], self.ops[other]);
            matches!(
                a.op,
                Opcode::Bool | Opcode::Str | Opcode::Number | Opcode::None
            ) && a.op == b.op
                && a.args == b.args
                && a.number.to_bits() == b.number.to_bits()
        };
        let taken = match &self.stack[base] {
            Entry::Known(value, _) => test(value),
            Entry::Input(values, _) => {
                let first = test(&values[0]);
                first.filter(|_| values.iter().all(|value| test(value) == first))
            }
            // A plain read cannot refuse. Keep earlier operands and their checks.
            Entry::Live(Some(start))
                if i.op == Opcode::JumpIfFalse
                    && matches!(self.items[*start], Item::Op(_))
                    && self.items[*start + 1..]
                        .iter()
                        .all(|item| matches!(item, Item::Op(op) if op.op == Opcode::Field))
                    && same_literal() =>
            {
                self.items[*start..].fill_with(|| Item::Gone);
                Some(true)
            }
            Entry::Live(_) => None,
        };
        if let Some(taken) = taken {
            self.changed = true;
            self.decided.push(at);
            if i.op == Opcode::JumpIfFalse {
                self.discard(base);
            }
            let side = if taken { at + 1..jump } else { other..end };
            self.run(cx, side.clone(), base)?;
            self.arrive(side.end, side.start);
            return [base, base + 1].contains(&self.stack.len()).then_some(end);
        }
        if i.op == Opcode::JumpIfFalse {
            self.stack.pop();
        }
        let (otherwise, done) = (self.labels, self.labels + 1);
        self.labels += 2;
        self.push(Item::Jump(i.op, otherwise));
        // An arm consumes only operands from base up. Dropping a local can
        // also clear the plain-read marker on the operand just below base.
        let keep = base.saturating_sub(1);
        let below = base.checked_sub(1).map(|i| self.stack[i].clone());
        let option = self.stack.get(base).cloned();
        let outer = std::mem::take(&mut self.saved);
        self.saved.prefix = self.locals.len();
        let first_inner = self.bounds.len();
        self.run(cx, at + 1..jump, base)?;
        self.arrive(jump, 0);
        self.push(Item::Jump(Opcode::Jump, done));
        self.push(Item::Label(otherwise));
        let stack = self.stack.len();
        self.stack.truncate(keep);
        self.stack.extend(below);
        self.stack.extend(option);
        // Binding IDs increase. An outer binding on top identifies an
        // unchanged prefix, including its depth, on both sides.
        let top = |locals: &[Local]| locals.last().map(|local| local.bound);
        let left = top(&self.locals);
        left.is_none_or(|id| id < first_inner).then_some(())?;
        let held = std::mem::replace(&mut self.saved, outer);
        self.locals.truncate(held.prefix);
        self.locals.extend(held.tail.into_iter().rev());
        self.run(cx, other..end, base)?;
        self.end_calls(end, other);
        self.push(Item::Label(done));
        let level = [base, base + 1].contains(&stack)
            && stack == self.stack.len()
            && left == top(&self.locals);
        level.then_some(())?;
        if let Some(value) = self.stack.get_mut(base) {
            *value = Entry::Live(None);
        }
        Some(end)
    }

    fn each(
        &mut self,
        cx: &mut Context<'_>,
        at: usize,
        limit: usize,
        floor: usize,
    ) -> Option<usize> {
        let i = self.ops[at];
        let end = self.at(i.args[0]).filter(|&end| end <= limit)?;
        self.pop(floor)?;
        let label = self.labels;
        self.labels += 1;
        self.push(Item::Jump(i.op, label));
        // The item and its index.
        let (base, locals) = (self.stack.len(), self.locals.len());
        self.bind(None, None);
        self.bind(None, None);
        self.run(cx, at + 1..end, base)?;
        self.end_calls(end, at + 1);
        self.push(Item::Label(label));
        let level = [self.stack.len(), self.locals.len()] == [base + 1, locals + 2];
        level.then_some(())?;
        self.locals.truncate(locals);
        self.stack[base] = Entry::Live(None);
        Some(end)
    }

    fn bind(&mut self, simple: Option<Range<usize>>, value: Option<Value>) {
        let outer = self.locals.last().map(|local| local.bound);
        let bound = self.bounds.len();
        self.locals.push(Local { bound, value });
        self.bounds.push(Bound {
            outer,
            index: 0,
            loads: 0,
            simple,
            steps: Vec::new(),
            gone: false,
        });
    }

    fn pop(&mut self, floor: usize) -> Option<Entry> {
        (self.stack.len() > floor).then(|| self.stack.pop())?
    }

    fn step(&mut self, cx: &mut Context<'_>, i: Instruction, floor: usize) -> Option<()> {
        use Opcode::{
            BindLocal, Bool, DropLocal, Field, LoadBound, LoadDerive, LoadIndex, LoadItem,
            LoadLocal, LoadParam, LoadSlot, Number, Pop, Str,
        };
        let id = i.args[0];
        let live = |start| Entry::Live(Some(start));
        match i.op {
            Number => self.know(Value::Number(i.number)),
            Bool => self.know(Value::Bool(id != 0)),
            Str => self.know(Value::str(cx.plan.str(StrId(id as u32)))),
            Opcode::None => self.know(Value::Option(None)),
            LoadDerive => match cx.derives.read(cx.plan, id as u32) {
                Read::Value(value) => {
                    self.changed = true;
                    self.know(value);
                }
                Read::Derive(source) => {
                    self.changed |= u64::from(source) != id;
                    let item = self.push(Item::Op(Instruction {
                        args: [source.into(), 0, 0],
                        ..i
                    }));
                    self.stack.push(match cx.derives.inputs.get(&source) {
                        Some(values) => Entry::Input(values.as_slice().into(), item),
                        None => Entry::Live(None),
                    });
                }
            },
            BindLocal => {
                let (simple, value) = match self.pop(floor)? {
                    Entry::Known(value, item) => (Some(item..item + 1), Some(value)),
                    Entry::Live(start) => (start.map(|start| start..self.items.len()), None),
                    Entry::Input(values, item) => match &values[..] {
                        [value] => (Some(item..item + 1), Some(value.clone())),
                        _ => (None, None),
                    },
                };
                let item = self.push(Item::Bind);
                self.bind(simple, value);
                self.bounds.last_mut()?.steps.push(item);
            }
            LoadLocal => {
                let Local { bound, value } = self.locals.get(id as usize)?.clone();
                if let Some(value) = value {
                    self.changed = true;
                    self.know(value);
                } else {
                    self.bounds[bound].loads += 1;
                    let item = self.push(Item::Load(bound));
                    self.stack.push(live(item));
                }
            }
            DropLocal => {
                let item = self.push(Item::Drop);
                self.saved
                    .preserve_from(&self.locals, self.locals.len().checked_sub(1)?);
                let bound = self.locals.pop()?.bound;
                self.bounds[bound].steps.push(item);
                if let Some(Entry::Live(start)) = self.stack.last_mut() {
                    *start = None;
                }
            }
            Pop => {
                let at = self.stack.len().checked_sub(1).filter(|&at| at >= floor)?;
                if matches!(self.stack[at], Entry::Live(_)) {
                    self.push(Item::Op(i));
                }
                self.discard(at);
            }
            LoadSlot | LoadItem | LoadIndex | LoadBound | LoadParam => {
                let item = self.push(Item::Op(i));
                self.stack.push(live(item));
            }
            Field => {
                let Entry::Live(start) = self.pop(floor)? else {
                    return None;
                };
                self.push(Item::Op(i));
                self.stack.push(Entry::Live(start));
            }
            _ => {
                let (taken, leaves) = crate::plan::stack_effect(cx.plan, &i)?;
                let from = self.stack.len().checked_sub(taken)?;
                (from >= floor).then_some(())?;
                // A record with one short, literal text field cannot refuse.
                // Keep the constructor in place until a comparison consumes it.
                if i.op == Opcode::Record && taken == 1 {
                    if let Entry::Known(text, start) = &self.stack[from] {
                        if text.is_str() && writable(text) && *start + 1 == self.items.len() {
                            self.stack[from] = live(*start);
                            self.push(Item::Op(i));
                            return Some(());
                        }
                    }
                }
                let known = self.alike(cx.plan, i, from).filter(|_| leaves);
                if let Some(value) = known.or_else(|| self.compare_tags(cx.plan, i, from)) {
                    self.changed = true;
                    self.discard(from);
                    self.know(value);
                } else {
                    self.stack.truncate(from);
                    self.push(Item::Op(i));
                    if leaves {
                        self.stack.push(Entry::Live(None));
                    }
                }
            }
        }
        Some(())
    }

    /// A later write can still read a tag through the same local.
    fn compare_tags(&mut self, plan: &Plan, i: Instruction, from: usize) -> Option<Value> {
        if !matches!(i.op, Opcode::Eq | Opcode::Ne) {
            return None;
        }
        let [Entry::Live(Some(a)), Entry::Live(Some(b))] = self.stack[from..] else {
            return None;
        };
        let tag = |range: Range<usize>| {
            let mut items = self.items.get(range)?;
            if let [Item::Load(id)] = items {
                items = self.items.get(self.bounds[*id].simple.clone()?)?;
            }
            match items {
                [Item::Known(text), Item::Op(make)] if make.op == Opcode::Record => {
                    Some(Value::record(vec![text.clone()]))
                }
                _ => None,
            }
        };
        let result = value(plan, i, &[tag(a..b)?, tag(b..self.items.len())?])?;
        self.omit(a..self.items.len());
        Some(result)
    }

    /// What an operation makes of the operands from `from`, when they are known and it makes the
    /// same of each value that one of them can have.
    fn alike(&self, plan: &Plan, i: Instruction, from: usize) -> Option<Value> {
        let operands = &self.stack[from..];
        let mut inputs = operands.iter().filter_map(|entry| match entry {
            Entry::Input(values, _) => Some(values.len()),
            _ => None,
        });
        let count = inputs.next().unwrap_or(1);
        inputs.next().is_none().then_some(())?;
        let made = |at: usize| {
            let args = operands.iter().map(|entry| match entry {
                Entry::Known(value, _) => Some(value.clone()),
                Entry::Input(values, _) => Some(values[at].clone()),
                Entry::Live(_) => None,
            });
            value(plan, i, &args.collect::<Option<Vec<_>>>()?)
        };
        let first = made(0)?;
        (1..count)
            .all(|at| made(at).is_some_and(|value| same(&value, &first)))
            .then_some(first)
    }

    fn omit(&mut self, items: impl Iterator<Item = usize>) {
        for item in items {
            if let Item::Load(read) = std::mem::replace(&mut self.items[item], Item::Gone) {
                self.bounds[read].loads -= 1;
            }
        }
    }

    /// Leave out each local that no side taken reads. A local's value can read an earlier one.
    fn omit_unread(&mut self) {
        for id in (0..self.bounds.len()).rev() {
            let bound = &mut self.bounds[id];
            let Some(items) = bound.simple.clone().filter(|_| bound.loads == 0) else {
                continue;
            };
            bound.gone = true;
            let steps = std::mem::take(&mut bound.steps);
            self.omit(items.chain(steps));
        }
        // Each outer binding precedes its children. Number the remaining
        // locals once instead of walking back to the root at every read.
        for id in 0..self.bounds.len() {
            if let Some(outer) = self.bounds[id].outer {
                let parent = &self.bounds[outer];
                self.bounds[id].index = parent.index + usize::from(!parent.gone);
            }
        }
    }

    fn index(&self, bound: usize) -> u16 {
        self.bounds[bound].index as u16
    }

    /// The code to write, and each statement's place in it and in the code read.
    fn assemble(
        &self,
        notes: &[Expansion],
        intern: &mut dyn FnMut(&str) -> StrId,
    ) -> (Asm, Vec<(usize, usize)>) {
        use Opcode::{Command, Send, StoreSlot};
        let mut asm = Asm::new();
        let labels: Vec<_> = (0..self.labels).map(|_| asm.label()).collect();
        let mut offsets = Vec::with_capacity(self.items.len() + 1);
        let mut statements = Vec::new();
        for item in &self.items {
            offsets.push(asm.position());
            match item {
                Item::Op(i) => {
                    if matches!(i.op, StoreSlot | Command | Send) {
                        statements.push((asm.position() as usize, i.pc));
                    }
                    asm.op(i.op, &arguments(i));
                }
                Item::Known(value) => literal(&mut asm, value, intern),
                Item::Jump(op, label) => {
                    let label = labels[*label];
                    match op {
                        Opcode::Jump => asm.jump(label),
                        Opcode::JumpIfFalse => asm.jump_if_false(label),
                        Opcode::JumpIfNone => asm.jump_if_none(label),
                        _ => asm.each_item(*op, label),
                    };
                }
                Item::Label(label) => {
                    asm.place(labels[*label]);
                }
                Item::Bind => {
                    asm.bind_local();
                }
                Item::Load(bound) => {
                    asm.load_local(self.index(*bound));
                }
                Item::Drop => {
                    asm.drop_local();
                }
                Item::Gone => {}
            }
        }
        offsets.push(asm.position());
        asm.expansions = notes
            .iter()
            .filter_map(|note| self.note(note, &offsets))
            .collect();
        (asm, statements)
    }

    /// Where a call's body now stands. A call that came to a known value has none.
    fn note(&self, note: &Expansion, offsets: &[u32]) -> Option<Expansion> {
        let (start, end) = (self.at(note.start.into())?, self.at(note.end.into())?);
        let (from, to) = (self.places[start], self.places[end]);
        let known = self.known.contains(&(end, start));
        let locals = self.starts.get(&start)?.as_ref()?;
        let kept =
            |local: &Local| (!self.bounds[local.bound].gone).then(|| self.index(local.bound));
        let (from, to) = (*offsets.get(from)?, *offsets.get(to)?);
        (!known && from < to).then(|| Expansion {
            start: from,
            end: to,
            locals: locals.iter().filter_map(kept).count() as u16,
            params: (note.params.iter())
                .filter_map(|&(op, id, kind)| match op {
                    Opcode::LoadLocal => Some((op, kept(locals.get(usize::from(id))?)?, kind)),
                    _ => Some((op, id, kind)),
                })
                .collect(),
            result: note.result,
        })
    }
}

/// What an operation makes of known operands, by the evaluator that every host runs. One that
/// refuses them stays, so that it still refuses where the page reads it.
fn value(plan: &Plan, i: Instruction, args: &[Value]) -> Option<Value> {
    crate::bindings::keeps(i.op, i.args[0]).then_some(())?;
    let mut asm = Asm::new();
    for local in 0..args.len() {
        asm.load_local(local as u16);
    }
    asm.op(i.op, &arguments(&i));
    let steps = lower(&asm.finish()).ok()?;
    let mut scope = crate::bindings::ConstantScope::default();
    let value = run_with_locals(&steps, plan, &mut scope, args).ok()?;
    writable(&value).then_some(value)
}

fn writable(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::Number(n) => n.is_finite(),
        Value::Option(inner) => inner.as_deref().is_none_or(writable),
        other => other.as_str().is_some_and(|text| text.len() <= TEXT_MAX),
    }
}

fn literal(asm: &mut Asm, value: &Value, intern: &mut dyn FnMut(&str) -> StrId) {
    match value {
        Value::Bool(b) => asm.bool(*b),
        Value::Number(n) => asm.number(*n),
        Value::Option(None) => asm.simple(Opcode::None),
        Value::Option(Some(inner)) => {
            literal(asm, inner, intern);
            asm.simple(Opcode::Some)
        }
        text => asm.str(intern(text.as_str().expect("a known text"))),
    };
}

fn arguments(i: &Instruction) -> Vec<Arg> {
    let operand = |(operand, &arg): (&Operand, &u64)| match operand {
        Operand::U8 => Arg::U8(arg as u8),
        Operand::U16 => Arg::U16(arg as u16),
        Operand::U32 => Arg::U32(arg as u32),
        Operand::F64 => Arg::F64(i.number),
        Operand::Str => Arg::Str(StrId(arg as u32)),
        Operand::Enum(_) => Arg::Enum(arg as u8),
        Operand::Idx(_) => Arg::Idx(arg as u32),
    };
    i.op.operands().iter().zip(&i.args).map(operand).collect()
}

#[cfg(test)]
#[path = "known_values_tests.rs"]
mod tests;

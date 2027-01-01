//! Prove the values of a root numeric slot, so that its length prints without a check.
use crate::{expr::Scope, plan::Plan};
use contract_syntax::{Expr, Span, Stmt, UnOp};
use exact_plan::bytecode::{instructions, js_number};
use exact_plan::{ActionsId, Code, Opcode, SlotsId, TypeKind, Value};
use serde::Deserialize;
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_STOPS: usize = 16;

#[derive(Clone, Default)]
pub(crate) struct Stops(Arc<BTreeMap<SlotsId, Arc<[f64]>>>);

impl Stops {
    pub(crate) fn collect(plan: &Plan, map: &contract::SourceMap, entry: &Path) -> Self {
        let delivered: BTreeSet<_> = plan.mutations.iter().map(|row| row.slot).collect();
        let mut stores: BTreeMap<_, Vec<_>> = plan
            .bindings
            .iter()
            .filter(super::length)
            .filter_map(|binding| match direct_read(plan, binding.expr)? {
                (Opcode::LoadSlot, id) if !super::fixed_slot(plan, id) => Some(SlotsId(id)),
                _ => None,
            })
            .filter(|id| {
                !delivered.contains(id) && plan.type_(plan.slot(*id).ty).kind == TypeKind::Number
            })
            .map(|id| (id, Vec::new()))
            .collect();
        if stores.is_empty() {
            return Self::default();
        }
        // For a live slot, inspect every declared writer, including expanded calls.
        for (index, action) in plan.actions.iter().enumerate() {
            if !action
                .writes
                .iter()
                .any(|id| stores.contains_key(&plan.write(id).slot))
            {
                continue;
            }
            for op in instructions(plan.code(action.body)) {
                let op = op.expect("the compiler validated this action");
                if op.op == Opcode::StoreSlot {
                    if let Some(writers) = stores.get_mut(&SlotsId(op.args[0] as u32)) {
                        let place = plan.authored_place(ActionsId(index as u32), op.pc);
                        writers.push(((index as u64) << 32) | place as u64);
                    }
                }
            }
        }
        let mut sources = Sources::new(map, entry);
        Self(Arc::new(
            stores
                .into_iter()
                .filter_map(|(id, stores)| Some((id, prove(plan, id, &stores, &mut sources)?)))
                .collect(),
        ))
    }

    pub(super) fn for_binding(&self, plan: &Plan, code: Code) -> Option<Arc<[f64]>> {
        match direct_read(plan, code)? {
            (Opcode::LoadSlot, id) => self.0.get(&SlotsId(id)).cloned(),
            _ => None,
        }
    }
}

pub(crate) fn binds_numeric_state(plan: &Plan, code: Code) -> bool {
    matches!(direct_read(plan, code), Some((Opcode::LoadSlot, id))
        if plan.type_(plan.slot(SlotsId(id)).ty).kind == TypeKind::Number)
}

pub(crate) fn direct_read(plan: &Plan, code: Code) -> Option<(Opcode, u32)> {
    let read = crate::plan::direct(plan, code)?;
    Some((read.op, read.args[0] as u32))
}

/// A single slot read, optionally converted to text by the compiler.
pub(crate) fn slot_text(plan: &Plan, code: Code) -> Option<(u32, bool)> {
    if let Some((Opcode::LoadSlot, slot)) = direct_read(plan, code) {
        return Some((slot, false));
    }
    let [load, cast] = crate::plan::pair(plan, code)?;
    (load.op == Opcode::LoadSlot
        && cast.op == Opcode::Call
        && cast.args[0] == exact_plan::Stdlib::ToString as u64)
        .then_some((load.args[0] as u32, true))
}

/// Every number that the slot can hold, where the build knows them all.
fn prove(
    plan: &Plan,
    id: SlotsId,
    stores: &[u64],
    sources: &mut Sources<'_>,
) -> Option<Arc<[f64]>> {
    let slot = plan.slot(id);
    if slot.owner.is_some()
        || slot.persist
        || stores.is_empty()
        || [plan.router, plan.locale, plan.format].contains(&Some(id))
    {
        return None;
    }
    let Some(Value::Number(initial)) = super::constants::evaluate(plan, slot.init) else {
        return None;
    };
    if !initial.is_finite() {
        return None;
    }
    let mut values = vec![initial];
    for &store in stores {
        for value in sources.arms(store)? {
            if values.iter().all(|n| n.to_bits() != value.to_bits()) {
                if values.len() == MAX_STOPS {
                    return None;
                }
                values.push(value);
            }
        }
    }
    Some(values.into())
}

pub(super) fn print(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    stops: &[f64],
    map: &mut impl FnMut(&Value) -> Result<String, String>,
) -> Result<String, String> {
    let slot = crate::expr::lower(plan, code, scope)?;
    let (last, rest) = stops.split_last().expect("the initializer is a stop");
    let mut result = map(&Value::Number(*last))?;
    for &n in rest.iter().rev() {
        let css = map(&Value::Number(n))?;
        let literal = js_number(n);
        let condition = if n == 0. {
            format!("Object.is({slot},{literal})")
        } else {
            format!("{slot}==={literal}")
        };
        result = format!("({condition}?{css}:{result})");
    }
    Ok(result)
}

type Point = (u32, u32);

fn point(span: Span) -> Point {
    (span.line, span.col)
}

#[derive(Deserialize, Ord, PartialOrd, Eq, PartialEq)]
struct Location {
    file: PathBuf,
    line: u32,
    col: u32,
}

#[derive(Deserialize)]
struct Reference {
    #[serde(flatten)]
    site: Location,
    kind: String,
    to: usize,
}

#[derive(Deserialize)]
struct Symbols {
    definitions: Vec<Location>,
    references: Vec<Reference>,
}

#[derive(Default)]
struct File {
    assignments: BTreeMap<Point, Point>,
    functions: BTreeMap<Point, [f64; 2]>,
}

impl File {
    fn parse(text: &str) -> Option<Self> {
        let source = contract_syntax::parse(text).ok()?;
        let mut file = Self::default();
        for f in &source.fns {
            let Expr::Ternary(_, yes, no, _) = &f.body else {
                continue;
            };
            if let Some((yes, no)) = number(yes).zip(number(no)) {
                file.functions
                    .insert(point(source.names.name(f.span)), [yes, no]);
            }
        }
        for component in source.components.iter().chain(source.members.iter()) {
            for action in &component.actions {
                file.assignments(&action.body);
            }
        }
        Some(file)
    }

    fn assignments(&mut self, body: &[Stmt]) {
        for stmt in body {
            match stmt {
                Stmt::Assign {
                    expr: Expr::Call(_, _, call),
                    span,
                    ..
                } => {
                    self.assignments.insert(point(*span), point(*call));
                }
                Stmt::If {
                    then, otherwise, ..
                } => {
                    self.assignments(then);
                    self.assignments(otherwise);
                }
                Stmt::Match { some, none, .. } => {
                    self.assignments(&some.1);
                    self.assignments(none);
                }
                _ => {}
            }
        }
    }
}

fn number(expr: &Expr) -> Option<f64> {
    let n = match expr {
        Expr::Number(n, _) => *n,
        Expr::Unary(UnOp::Neg, inner, _) => match inner.as_ref() {
            Expr::Number(n, _) => -*n,
            _ => return None,
        },
        _ => return None,
    };
    n.is_finite().then_some(n)
}

struct Sources<'a> {
    map: &'a contract::SourceMap,
    entry: &'a Path,
    text: BTreeMap<&'a Path, &'a str>,
    files: BTreeMap<PathBuf, Option<File>>,
    callees: OnceCell<Option<BTreeMap<Location, usize>>>,
    definitions: Vec<Location>,
}

impl<'a> Sources<'a> {
    fn new(map: &'a contract::SourceMap, entry: &'a Path) -> Self {
        Self {
            map,
            entry,
            text: map.compiled_sources().collect(),
            files: BTreeMap::new(),
            callees: OnceCell::new(),
            definitions: Vec::new(),
        }
    }

    fn file(&mut self, path: &Path) -> Option<&File> {
        self.files
            .entry(path.into())
            .or_insert_with(|| File::parse(self.text.get(path)?))
            .as_ref()
    }

    fn arms(&mut self, store: u64) -> Option<[f64; 2]> {
        let (file, (span, _)) = self.map.write(store)?;
        let (line, col) = *self.file(file)?.assignments.get(&point(span))?;
        let site = Location {
            file: file.into(),
            line,
            col,
        };
        // The compiler resolves authored calls before inlining them. Read that
        // edge so imported aliases and argument calls cannot be mistaken for the writer.
        // A `by platform` import names the function of the web's own file.
        let callees = self.callees.get_or_init(|| {
            let text: Vec<(std::path::PathBuf, String)> = self
                .text
                .iter()
                .map(|(&p, &s)| (p.to_path_buf(), s.to_owned()))
                .collect();
            let mut session = contract::CompileSession::for_target(Some("web"));
            session.set_contract_overlays(text);
            let symbols = session.symbols_json(self.entry, None).ok()?;
            let Symbols {
                definitions,
                references,
            } = serde_json::from_str(&symbols).ok()?;
            self.definitions = definitions;
            Some(
                references
                    .into_iter()
                    .filter(|r| r.kind == "fn")
                    .map(|r| (r.site, r.to))
                    .collect(),
            )
        });
        let target = &self.definitions[*callees.as_ref()?.get(&site)?];
        let (file, point) = (target.file.clone(), (target.line, target.col));
        self.file(&file)?.functions.get(&point).copied()
    }
}

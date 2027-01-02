//! Lazy derive unfolding for `expr::finite()` (`LLP 1243.001` D2).
//!
//! When `derive_cache` is enabled, branch-condition derives inside `expr::finite()`
//! emit `dN(...)` calls without recursively unfolding the derive's entire DAG,
//! while value-position derives unfold on demand to prove finite literal alternatives.

use super::{alternatives, capture_thunk, entry, known, lower_checked, Checked, Entry, Scope};
use crate::plan::Plan;
use crate::projection::styles::{disposition, Disposition, Printer};
use exact_plan::bytecode::{instructions, Instruction};
use exact_plan::{Code, Opcode, Stdlib, TypeKind, TypesId, Value};
use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Default)]
pub(crate) struct StyleFacts {
    const_derives: OnceCell<Vec<Cell<Option<bool>>>>,
    const_values: RefCell<BTreeMap<u32, Value>>,
    subjects: RefCell<HashMap<exact_plan::RegionsId, Subject>>,
    /// The values that calls of a shared component pass for each prop.
    passed: RefCell<HashMap<u32, Option<Value>>>,
    /// The strings that an unwritten state can start with.
    started: RefCell<HashMap<u32, Option<Value>>>,
    /// The states whose strings a style, a role or a material can read.
    styled: OnceCell<BTreeSet<u32>>,
}

#[derive(Clone, Default)]
struct Subject {
    ty: Option<StyleType>,
    rows: Option<Value>,
}

/// A colour that can read a string from a row or state.
#[derive(Clone)]
pub(crate) struct Swatch {
    pub id: exact_kernel_style::StyleId,
    /// The declarations that follow a raw hex value.
    pub reset: String,
    pub arm: Option<exact_plan::ArmsId>,
}

/// Lists and options expose the same payload through a row, a match
/// or a selection. A map takes its payload from the callback result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StyleType {
    Record(TypesId),
    Enum(TypesId),
    Text,
    Number,
    // A selection from a proven empty list has no possible payload.
    Absent,
}

/// What the derives of one probe hold, by derive and the depth of its owner.
pub(super) type Unfolded = RefCell<HashMap<(u32, u32), Entry>>;

fn payload(plan: &Plan, mut ty: TypesId) -> Option<StyleType> {
    while let Some(inner) = plan.type_(ty).elem {
        ty = inner;
    }
    match plan.type_(ty).kind {
        TypeKind::Record => Some(StyleType::Record(ty)),
        TypeKind::String if !plan.type_(ty).fields.is_empty() => Some(StyleType::Enum(ty)),
        TypeKind::String => Some(StyleType::Text),
        TypeKind::Number => Some(StyleType::Number),
        _ => None,
    }
}

impl Scope {
    pub(crate) fn typed_choices(mut self) -> Self {
        self.string_choices = true;
        self.optional_style = true;
        self
    }

    pub(crate) fn checking_colors(self) -> Self {
        let mut scope = self.typed_choices();
        scope.validate_only = true;
        scope
    }
}

impl Entry {
    pub(super) fn selected_type(&self) -> Option<StyleType> {
        self.empty.then_some(StyleType::Absent).or(self.style_type)
    }

    pub(super) fn join_type(&self, other: &Self) -> Option<StyleType> {
        Self::common_type([self, other])
    }

    pub(super) fn common_type<'a>(items: impl IntoIterator<Item = &'a Self>) -> Option<StyleType> {
        use StyleType::{Absent, Enum, Text};
        // Only one shared enum proves membership for every possible item.
        let mut types = items
            .into_iter()
            .filter(|v| !v.empty && v.option_tag != Some(false))
            .map(|v| v.style_type);
        let first = types.next()?;
        types.fold(first, |a, b| match (a, b) {
            (Some(Absent), _) => b,
            (_, Some(Absent)) => a,
            (Some(Enum(_)), _) | (_, Some(Enum(_))) if a != b => Some(Text),
            _ => a.or(b),
        })
    }

    /// Recover the joined enum of a list literal only when every item has a closed domain.
    pub(super) fn list_type(plan: &Plan, items: &[Self]) -> Option<StyleType> {
        let common = Self::common_type(items);
        if common != Some(StyleType::Text)
            || !matches!(items.first()?.style_type, Some(StyleType::Enum(_)))
        {
            return common;
        }
        let mut members = std::collections::BTreeSet::new();
        for item in items {
            let Some(StyleType::Enum(ty)) = item.style_type else {
                return common;
            };
            members.extend(plan.type_(ty).fields.iter().map(|id| plan.field(id).name));
        }
        plan.types
            .iter()
            .enumerate()
            .find_map(|(i, ty)| {
                (ty.kind == TypeKind::String
                    && ty.fields.len as usize == members.len()
                    && ty
                        .fields
                        .iter()
                        .all(|id| members.contains(&plan.field(id).name)))
                .then_some(StyleType::Enum(TypesId(i as u32)))
            })
            .or(common)
    }

    // Compare repeated conditions on the path to a possibly empty list.
    pub(super) fn arm(&self, taken: bool) -> (&str, bool) {
        match &self.negates {
            Some(test) => (test.key(), !taken),
            None => (self.condition_identity(), taken),
        }
    }

    pub(super) fn project(self, plan: &Plan, scope: &Scope, id: u32) -> Checked<Self> {
        let js = [self.js.as_str(), "[", &id.to_string(), "]"].concat();
        let mut field = entry(js, false);
        field.projection = Some((self.js, id));
        field.style_type = match self.style_type {
            Some(StyleType::Record(ty)) => plan.field_type(ty, id as usize).and_then(|t| {
                field.option = plan.type_(t).kind == TypeKind::Option;
                payload(plan, t)
            }),
            Some(StyleType::Absent) => Some(StyleType::Absent),
            _ => None,
        };
        // A projection is closed only if every row supplies that field.
        if self.closed
            && matches!(
                field.style_type,
                Some(StyleType::Text | StyleType::Record(_))
            )
        {
            if let Some(Value::List(rows)) = self.among {
                scope.spend(rows.len() * std::mem::size_of::<Value>())?;
                field.among = rows
                    .iter()
                    .map(|row| match row {
                        Value::Record(fields) => fields.get(id as usize).cloned(),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()
                    .map(Value::list);
                field.closed = field.among.is_some();
            }
        }
        Ok(field)
    }

    pub(super) fn style_input(&mut self, plan: &Plan, scope: &Scope, op: &Instruction) {
        use Opcode as O;
        if scope.numeric_style.is_none() && scope.svg_length.is_none() && !scope.optional_style {
            return;
        }
        let id = op.args[0] as usize;
        self.style_type = match op.op {
            O::LoadResource => payload(plan, plan.resources[id].ty),
            O::LoadSlot => payload(plan, plan.slots[id].ty),
            O::LoadDerive => payload(plan, plan.derives[id].ty),
            O::Record => Some(StyleType::Record(TypesId(id as u32))),
            O::LoadItem | O::LoadBound => {
                let subject = subject(plan, scope, op.args[0]);
                if op.op == O::LoadItem
                    && matches!(subject.ty, Some(StyleType::Text | StyleType::Record(_)))
                {
                    self.among = subject.rows;
                    self.closed = self.among.is_some();
                }
                subject.ty
            }
            O::Number
            | O::LoadIndex
            | O::CallFn
            | O::CountScalars
            | O::Add
            | O::Sub
            | O::Mul
            | O::Div
            | O::Rem
            | O::Neg => Some(StyleType::Number),
            O::Str | O::Concat => Some(StyleType::Text),
            O::Call if id == Stdlib::Stack as usize || id == Stdlib::Top as usize => {
                plan.route_entry_type().map(StyleType::Record)
            }
            _ => return,
        };
        // An inlined alias already carries the choices of the prop it reads.
        let text = self.style_type == Some(StyleType::Text);
        let record = matches!(self.style_type, Some(StyleType::Record(_)));
        if !self.closed {
            self.among = match op.op {
                O::LoadDerive if text || record => passed(plan, id as u32),
                O::LoadSlot if text => started(plan, id as u32),
                _ => return,
            };
            self.closed = self.among.is_some();
        }
    }
}

/// Adds the values that `code` can give to `found`. Returns false if the build cannot name them all.
fn collect_literals(probe: &Plan, code: Code, scope: Scope, found: &mut Vec<Value>) -> bool {
    let mut scope = scope.typed_choices();
    scope.validate_only = true;
    let mut add = |value: &Value| {
        if !found.contains(value) {
            found.push(value.clone());
        }
        Ok(String::new())
    };
    finite_lower(probe, code, &scope, &mut add, None).is_ok()
}

/// The values that the calls of a shared component pass for the prop `id`, where the build knows
/// them all. A prop that a caller passes on has the values of the caller's own calls.
fn passed(plan: &Plan, id: u32) -> Option<Value> {
    let (def, prop) = plan.component_prop(id)?;
    if let Some(known) = plan.facts.styles.passed.borrow().get(&id) {
        return known.clone();
    }
    let probe = plan.style_probe();
    let mut found = Vec::new();
    let mut calls = plan.component_uses.iter().filter(|call| call.def == def);
    let closed = calls.all(|call| {
        let arg = plan.arg(exact_plan::ArgsId(call.args.start + prop)).expr;
        collect_literals(&probe, arg, Scope::at_use(&probe, call), &mut found)
    });
    let known = closed.then(|| Value::list(found));
    (plan.facts.styles.passed.borrow_mut()).insert(id, known.clone());
    known
}

/// The strings that a state can start with, where nothing writes it later and the build knows
/// them all. What the start value reads can change afterwards without changing the state.
fn started(plan: &Plan, id: u32) -> Option<Value> {
    if !crate::bindings::only_starts(plan, id) {
        return None;
    }
    if let Some(known) = plan.facts.styles.started.borrow().get(&id) {
        return known.clone();
    }
    let probe = plan.style_probe();
    let slot = &plan.slots[id as usize];
    let scope = Scope::at_arm(&probe, slot.owner);
    let mut found = Vec::new();
    let known = collect_literals(&probe, slot.init, scope, &mut found).then(|| Value::list(found));
    (plan.facts.styles.started.borrow_mut()).insert(id, known.clone());
    known
}

/// Every state whose value can reach a style, a role or a material. Only these print the strings
/// that a state can have.
fn styled(plan: &Plan) -> BTreeSet<u32> {
    use exact_kernel_style::PropId::{AccessibilityRole, BackgroundMaterial};
    let closed_props = [AccessibilityRole, BackgroundMaterial].map(|id| id as u16);
    let closed = |b: &exact_plan::BindingsRow| {
        b.kind == exact_plan::BindingKind::Style || closed_props.contains(&b.id)
    };
    // A row or a match can carry the value to what stands in its arm.
    let around = |arm| {
        plan.arm_path(arm)
            .map(|(_, region)| plan.region(region).subject)
    };
    let mut pending = Vec::new();
    for node in plan.nodes.iter() {
        let before = pending.len();
        pending.extend(
            crate::plan::bindings(plan, &node)
                .filter(closed)
                .map(|b| b.expr),
        );
        if pending.len() > before {
            pending.extend(around(node.arm));
        }
    }
    let mut found = BTreeSet::new();
    let mut props = BTreeSet::new();
    crate::active::visit(plan, pending, |ops, pending| {
        for op in ops {
            let id = op.args[0] as u32;
            if op.op == Opcode::LoadSlot && found.insert(id) {
                let slot = &plan.slots[id as usize];
                pending.push(slot.init);
                pending.extend(around(slot.owner));
            }
            let prop = (op.op == Opcode::LoadDerive).then(|| plan.component_prop(id));
            let Some((def, prop)) = prop.flatten().filter(|_| props.insert(id)) else {
                continue;
            };
            for call in plan.component_uses.iter().filter(|call| call.def == def) {
                pending.push(plan.arg(exact_plan::ArgsId(call.args.start + prop)).expr);
                pending.extend(around(plan.caller_arm(call)));
            }
        }
    });
    found
}

/// The strings that a style knows for a state that nothing writes, as a script array.
pub(crate) fn start_strings(plan: &Plan, id: u32) -> Option<String> {
    let styles = &plan.facts.styles;
    if !styles.styled.get_or_init(|| styled(plan)).contains(&id) {
        return None;
    }
    let Some(Value::List(items)) = started(plan, id) else {
        return None;
    };
    let items: Option<Vec<_>> = items.iter().map(super::literal).collect();
    Some(format!("[{}]", items?.join(",")))
}

fn subject(plan: &Plan, scope: &Scope, depth: u64) -> Subject {
    let Some(region) = scope.frame_region(depth) else {
        return Subject::default();
    };
    let cache = &plan.facts.styles.subjects;
    if let Some(subject) = cache.borrow().get(&region) {
        return subject.clone();
    }
    // Probe the outer scope without selecting helpers for the page. Cache the rows
    // even when the first reader asks only for the type.
    let probe = plan.style_probe();
    let mut outer = scope.clone().probe().unprinted().typed_choices();
    outer.shift += depth as u32 + 1;
    outer.range_reads = None;
    let code = plan.region(region).subject;
    let subject = lower_checked(&probe, code, &outer, None, &mut false, None)
        .map(|v| Subject {
            ty: v.selected_type(),
            rows: v.value.filter(|v| matches!(v, Value::List(_))),
        })
        .unwrap_or_default();
    cache.borrow_mut().insert(region, subject.clone());
    subject
}

pub(super) fn concat_choices(left: &Entry, right: &Entry, scope: &Scope) -> Checked<Option<Entry>> {
    fn join<'a>(
        left: &'a Entry,
        right: &'a Entry,
        path: &mut BTreeMap<&'a str, bool>,
        scope: &Scope,
    ) -> Checked<Option<Entry>> {
        let selected = |mut entry: &'a Entry| {
            while let Some((condition, yes, no)) = entry.choice.as_deref() {
                entry = match path.get(condition.key()) {
                    Some(true) => yes,
                    Some(false) => no,
                    None => break,
                };
            }
            entry
        };
        let (left, right) = (selected(left), selected(right));
        let choice = left.choice.as_deref().or(right.choice.as_deref());
        if let Some((condition, ..)) = choice {
            let mut branch = |taken| {
                if condition.taken.is_some_and(|known| known != taken) {
                    return Ok(Some(Entry::default()));
                }
                path.insert(condition.key(), taken);
                let joined = join(left, right, path, scope);
                path.remove(condition.key());
                joined
            };
            let Some(yes) = branch(true)? else {
                return Ok(None);
            };
            let Some(no) = branch(false)? else {
                return Ok(None);
            };
            // Two small templates can produce a large cross product in a single opcode.
            scope.spend(condition.printed_len() + yes.js.len() + no.js.len())?;
            let mut result = entry(condition.select(&yes.js, &no.js), true);
            result.choice = Some(std::rc::Rc::new((condition.clone(), yes, no)));
            Ok(Some(result))
        } else {
            let (Some(left), Some(right)) = (
                left.value.as_ref().and_then(Value::as_str),
                right.value.as_ref().and_then(Value::as_str),
            ) else {
                return Ok(None);
            };
            scope.spend(left.len() + right.len())?;
            Ok(known(Value::str(&format!("{left}{right}"))))
        }
    }
    join(left, right, &mut BTreeMap::new(), scope)
}

/// Preserve the literal parts of interpolations. Only numeric holes may reach CSS.
#[derive(Clone)]
pub(super) struct Template {
    shape: String,
    slots: Vec<String>,
    untyped: bool,
}

impl Template {
    pub(super) fn slot(arg: Entry) -> Entry {
        let mut value = entry(format!("String({})", arg.js), true);
        value.style_type = Some(StyleType::Text);
        if !matches!(arg.style_type, Some(StyleType::Text | StyleType::Enum(_))) {
            value.template = Some(Box::new(Self {
                shape: "#".into(),
                slots: vec![arg.js],
                untyped: arg.style_type.is_none(),
            }));
        }
        value
    }

    /// No length has more slots than this. A chain of derives can double them at each link.
    const SLOTS: usize = 1024;

    pub(super) fn join(left: &Entry, right: &Entry) -> Option<Box<Self>> {
        let part = |e: &Entry| {
            if let Some(template) = &e.template {
                return Some(template.clone());
            }
            let text = e.value.as_ref()?.as_str()?;
            (!text.contains('#')).then(|| {
                Box::new(Self {
                    shape: text.into(),
                    slots: vec![],
                    untyped: false,
                })
            })
        };
        let mut result = part(left)?;
        let next = part(right)?;
        result.shape.push_str(&next.shape);
        result.slots.extend(next.slots);
        result.untyped |= next.untyped;
        (result.slots.len() <= Self::SLOTS).then_some(result)
    }

    fn percent_share(&self) -> Option<(u32, &str)> {
        let n = self
            .shape
            .strip_prefix("calc(")?
            .strip_suffix("% / #)")?
            .parse()
            .ok()?;
        Some((n, &self.slots[0]))
    }

    /// Whether each slot is a whole number before `px`, or in a math function also before another
    /// `unit` or alone.
    fn whole_slots(&self, math: bool, mut unit: impl FnMut(&str) -> bool) -> bool {
        // A digit or decimal point joined to the probe could make a
        // different number or invalid CSS when the slot becomes fractional.
        self.shape.match_indices('#').all(|(at, _)| {
            let before = &self.shape[..at];
            let start = before.strip_suffix(['+', '-']).unwrap_or(before);
            let after = &self.shape[at + 1..];
            let word = after.split([' ', ')', ',', '*', '/']).next().unwrap();
            (start.is_empty() || start.ends_with(['(', ',', ' ', ']', '*', '/']))
                && (after.starts_with("px")
                    || math
                        && (after.starts_with(['%', ' ', ')', ',', '*', '/'])
                            || word.bytes().all(|b| b.is_ascii_alphabetic()) && unit(word)))
        })
    }

    // Checking the slots separately cannot rule out zero in a computed divisor.
    fn direct_divisors(&self) -> bool {
        self.shape.split('/').skip(1).all(|rhs| {
            let divisor = rhs.trim_start().split([' ', '*', ')', ',']).next().unwrap();
            matches!(divisor, "#" | "+#" | "-#")
                || divisor
                    .parse::<f64>()
                    .is_ok_and(|n| n.is_finite() && n != 0.0)
        })
    }
}

fn checked_in(plan: &Plan, value: &Entry, js: &str, prop: &str, domain: &str) -> String {
    let failure =
        if value.style_type.is_none() || value.template.as_ref().is_some_and(|t| t.untyped) {
            super::Helper::InvalidLength.require(plan);
            format!("$invalidLength('{prop}');")
        } else {
            format!("throw Error('Invalid {prop}');")
        };
    format!("((v)=>{{if(!Number.isFinite(v){domain}){failure}return v}})({js})")
}

fn numeric_css(
    plan: &Plan,
    id: exact_kernel_style::StyleId,
    value: &Entry,
    length: bool,
    gutter: bool,
    map: &mut impl FnMut(&Value) -> Checked<String>,
) -> Checked<String> {
    use exact_kernel_style::StyleId::*;
    let prop = crate::projection::styles::css_name(id);
    // A page that shares its literals marks each one. This printer writes only parts of them.
    let map = &mut |value: &Value| map(value).map(|css| css.replace('\0', ""));
    if matches!(id, GridColumn | GridRow) {
        let number = match value.template.as_deref() {
            None => &value.js,
            Some(t) if t.shape == "#" => &t.slots[0],
            _ => {
                return Err(format!(
                    "{prop} needs a nonzero integer or a literal placement"
                ))
            }
        };
        let limit = exact_kernel_style::style::MAX_GRID_TRACKS;
        let domain = format!("||!Number.isInteger(v)||!v||Math.abs(v)>{limit}");
        let line = checked_in(plan, value, number, prop, &domain);
        return Ok(format!("('{prop}:'+{line}+';')"));
    }
    if id == LineClamp {
        // Native hosts admit the same counts: a u32, where zero sets no limit.
        let count = checked_in(plan, value, &value.js, "line-clamp", "||v!==v>>>0");
        let none = map(&Value::Number(0.0))?;
        let one = map(&Value::Number(1.0))?;
        let (before, after) = one.split_once('1').ok_or("line-clamp count")?;
        return Ok(format!("((v)=>v?{before}\"+v+\"{after}:{none})({count})"));
    }
    let free = !crate::bindings::styles::checked(id);
    let checked =
        |js: &str, signed| checked_in(plan, value, js, prop, if signed { "" } else { "||v<0" });
    let (mut css, end) = if gutter {
        let (start, end) = crate::projection::styles::gutter_parts(prop);
        (format!("'{start}'"), end)
    } else {
        (format!("'{prop}:'"), ";".into())
    };
    let length_template = value
        .template
        .as_deref()
        .filter(|_| length || free || id == LineHeight);
    if let Some((n, slot)) = length_template.and_then(Template::percent_share) {
        map(&Value::str("1%"))?;
        let divisor = checked(slot, false);
        return Ok(format!(
            "((v)=>Number.isFinite(v)?{css}+v+'%{end}':'')({n}/({divisor}))"
        ));
    }
    let math = length_template.is_some_and(|t| {
        ["min(", "max(", "clamp(", "calc("]
            .iter()
            .any(|prefix| t.shape.starts_with(prefix))
    });
    let factors = id == Scale && value.template.is_some();
    let signed = factors || matches!(id, Translate | TransformOrigin);
    let grid = matches!(id, GridTemplateColumns | GridTemplateRows);
    if math || signed || grid || id == AspectRatio && value.template.is_some() {
        let error = || format!("{prop} needs numeric slots in a fixed template");
        let template = value.template.as_ref().ok_or_else(error)?;
        let valid = |number: &str| {
            if number == "#" {
                return true;
            }
            let mut input = cssparser::ParserInput::new(number);
            let mut parser = cssparser::Parser::new(&mut input);
            let Ok(cssparser::Token::Number { value, .. }) =
                parser.next_including_whitespace_and_comments()
            else {
                return false;
            };
            value.is_finite()
                && (signed || *value >= 0.0)
                && parser.position().byte_index() == number.len()
        };
        let px = |part: &str| part.strip_suffix("px").is_some_and(valid);
        let shape = template.shape.as_str();
        let parts = shape.split_ascii_whitespace().collect::<Vec<_>>();
        let accepted = match id {
            Translate | TransformOrigin => {
                (1..=2).contains(&parts.len()) && parts.iter().all(|s| px(s))
            }
            Scale => {
                let factor = |part: &&str| valid(part.strip_suffix('%').unwrap_or(part));
                (1..=2).contains(&parts.len()) && parts.iter().all(factor)
            }
            AspectRatio => match shape.split_once('/') {
                Some((width, height)) => valid(width.trim_ascii()) && valid(height.trim_ascii()),
                None => valid(shape.trim_ascii()),
            },
            _ => {
                (1..=16).contains(&parts.len())
                    && parts
                        .iter()
                        .all(|s| px(s) || s.strip_suffix("fr").is_some_and(valid))
            }
        };
        if !accepted {
            if !(math || grid)
                || template.slots.is_empty()
                || !template.whole_slots(math, |unit| map(&Value::str(&format!("1{unit}"))).is_ok())
                || shape.contains("/*")
                || !shape.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || b" #,%.[]()+-".contains(&b)
                        || math && b"*/".contains(&b)
                })
            {
                return Err(error());
            }
            if !template.direct_divisors() {
                return Err(format!(
                    "{prop} needs a nonzero number or a single numeric slot as each divisor"
                ));
            }
            map(&Value::str(&shape.replace('#', "100")))?;
        }
        let shape = if math {
            let shape = cells_in_pixels(id, shape);
            let css = crate::projection::styles::length_template(&shape);
            css.ok_or_else(error)?.into_owned()
        } else {
            shape.into()
        };
        let mut parts = shape.split('#');
        let mut text = Cow::Borrowed(parts.next().unwrap());
        for (slot, next) in template.slots.iter().zip(parts) {
            let before = text.strip_suffix(['+', '-']).unwrap_or(&text);
            let unit = next.bytes().take_while(u8::is_ascii_alphabetic).count();
            let (unit, rest) = next.split_at(unit);
            let (slot, unit) = in_pixels(id, slot, unit);
            let number = if math && before.trim_end().ends_with('/') {
                checked_in(plan, value, &slot, prop, "||v<=0")
            } else {
                checked(&slot, signed)
            };
            css.push_str(&format!("+{}+{number}", crate::resource::quote(&text)));
            text = format!("{unit}{rest}").into();
        }
        let tail = crate::resource::quote(&text);
        Ok(format!("({css}+{tail}+'{end}')"))
    } else {
        use crate::bindings::styles::{inset, margin};
        let signed =
            inset(id) || margin(id) || matches!(id, Scale | Order | Rotate | X | Y | Cx | Cy);
        let bare = disposition(id) == Disposition::Print(Printer::Number);
        // The row refuses the numbers that it refuses as literals.
        let mut takes = |n: f64| map(&Value::Number(n)).is_ok();
        let whole = bare && takes(1.0) && !takes(0.5);
        let below_zero = whole && takes(-1.0);
        // A pressed scale is above zero.
        let above_zero = id == Scale && !takes(0.0);
        // The compiler refuses a literal zero for a count and for a weight.
        let positive = matches!(id, Orphans | Widows | ColumnCount);
        let checked = |js: &str, signed| {
            let domain = match (whole, signed) {
                (true, true) => "||v!==(v|0)",
                // A minus sign precedes this number: `-2147483648` fits, and `2147483648` does not.
                (true, false) if below_zero => "||v<0||-v!==(-v|0)",
                (true, false) if positive => "||!v||v!==(v&65535)",
                (true, false) if id == FontWeight => "||!v||v>1000||v!==(v&65535)",
                (true, false) => "||v!==(v&65535)",
                (false, _) if above_zero => "||v<=0",
                (false, true) => "",
                (false, false) => "||v<0",
            };
            checked_in(plan, value, js, prop, domain)
        };
        // The leaf adds the paint order to a width above zero, unless the text sets its own.
        let order = if id == TextStrokeWidth {
            let one = map(&Value::Number(1.0))?;
            one.split_once(';')
                .map_or("", |(_, rest)| rest.trim_end_matches('"'))
                .to_owned()
        } else {
            String::new()
        };
        let print = |css: String, number: String, unit: &str| match id {
            _ if !order.is_empty() => {
                format!("((v)=>(v?'{order}':'')+{css}+v+'{unit}{end}')({number})")
            }
            // A literal zero is no perspective. The browser reads `0px` as the nearest one.
            Perspective => format!("({css}+((v)=>v?v+'px':'none')({number})+'{end}')"),
            // As for a literal. A browser drops a limit below 1.
            StrokeMiterlimit => format!("({css}+Math.max(1,{number})+'{end}')"),
            _ => format!("({css}+{number}+'{unit}{end}')"),
        };
        let Some(template) = length_template else {
            let unit = match id {
                LineHeight | AspectRatio => "",
                Rotate => "deg",
                _ if bare => "",
                _ => "px",
            };
            let signed = if free {
                map(&Value::Number(1.0))?;
                map(&Value::Number(-1.0)).is_ok()
            } else {
                signed
            };
            return Ok(print(css, checked(&value.js, signed), unit));
        };
        // The row checks one probe in the unit, as for a literal: a percent alternative on the
        // document root selects its viewport basis.
        let (sign, unit) = template
            .shape
            .split_once('#')
            .filter(|(sign, unit)| {
                matches!(*sign, "" | "-")
                    && (*unit == "%"
                        || (bare || !unit.is_empty())
                            && unit.bytes().all(|b| b.is_ascii_alphabetic()))
                    && map(&Value::str(&format!("{sign}1{unit}"))).is_ok()
            })
            .ok_or_else(|| {
                format!(
                    "{prop} needs a number or a numeric slot followed by a unit that it accepts"
                )
            })?;
        // `--1px` is no length, so a number after a minus sign is not negative.
        let signed =
            sign.is_empty() && (signed || free && map(&Value::str(&format!("-1{unit}"))).is_ok());
        if !sign.is_empty() {
            css.push_str("+'-'");
        }
        let (number, unit) = in_pixels(id, &template.slots[0], unit);
        Ok(print(css, checked(&number, signed), unit))
    }
}

/// The number `slot` before `unit`, in pixels where [`cell_pixels`] gives the unit's size.
fn in_pixels<'a>(
    id: exact_kernel_style::StyleId,
    slot: &'a str,
    unit: &'a str,
) -> (Cow<'a, str>, &'a str) {
    match cell_pixels(id, &format!("1{unit}")) {
        Some(scale) => (format!("({slot})*{scale}").into(), "px"),
        None => (slot.into(), unit),
    }
}

/// A `ch` is a column of a terminal, and an `lh` that layout does not resolve is a row. No browser
/// unit has these sizes, so the page writes pixels, as for a literal.
fn cell_pixels(id: exact_kernel_style::StyleId, length: &str) -> Option<f32> {
    use exact_kernel_style::style::cells;
    let lines = length.to_ascii_lowercase().ends_with("lh");
    cells::parse(length).filter(|_| !lines || !cells::admits_lines(id))
}

/// `shape` with each length that [`cell_pixels`] gives written in pixels.
fn cells_in_pixels(id: exact_kernel_style::StyleId, shape: &str) -> String {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '.';
    let mut css = String::with_capacity(shape.len());
    for piece in shape.split_inclusive(|c| !part(c)) {
        let word = piece.trim_end_matches(|c| !part(c));
        // The sign of an exponent is no boundary: `1e+1ch` is one number.
        let exponent = css
            .strip_suffix(['+', '-'])
            .is_some_and(|n| n.ends_with(['e', 'E']));
        match cell_pixels(id, word).filter(|_| !exponent) {
            Some(px) => css.push_str(&format!("{px}px{}", &piece[word.len()..])),
            None => css.push_str(piece),
        }
    }
    css
}

// Subject probes need only the derives they reach. Mark a cycle nonconstant.
fn is_const_derive(plan: &Plan, id: usize) -> bool {
    let facts = plan
        .facts
        .styles
        .const_derives
        .get_or_init(|| vec![Default::default(); plan.derives.len()]);
    let Some(fact) = facts.get(id) else {
        return false;
    };
    if let Some(known) = fact.get() {
        return known;
    }
    fact.set(Some(false));
    let d = &plan.derives[id];
    let is_const = d.owner.is_none()
        && instructions(plan.code(d.body)).all(|op| {
            let Ok(inst) = op else { return false };
            match inst.op {
                Opcode::LoadSlot
                | Opcode::LoadItem
                | Opcode::LoadIndex
                | Opcode::LoadBound
                | Opcode::LoadParam
                | Opcode::Command
                | Opcode::NativeProps => false,
                Opcode::Call => inst.args[0] as u32 != exact_plan::Stdlib::PerformanceNow as u32,
                Opcode::LoadDerive => is_const_derive(plan, inst.args[0] as usize),
                op => !crate::active::reads_request_state(op),
            }
        });
    fact.set(Some(is_const));
    is_const
}

fn derive_name(plan: &Plan, id: u32) -> String {
    // The compiler adds `#n` to the name in a copy of a component.
    let name = plan.str(plan.derives[id as usize].name);
    let name = name.split('#').next().unwrap();
    let name = name.strip_prefix("@argument:").unwrap_or(name);
    format!("`{name}`")
}

fn reads<'a>(plan: &'a Plan<'_>, code: Code) -> impl Iterator<Item = u32> + 'a {
    instructions(plan.code(code))
        .flatten()
        .filter(|op| op.op == Opcode::LoadDerive)
        .map(|op| op.args[0] as u32)
}

/// Find a shortest chain of reads, visiting a shared body at most once.
pub(crate) fn alternative_path(plan: &Plan, code: Code, message: &str) -> Option<String> {
    let suffix = alternatives::EXHAUSTED.strip_prefix("this expression")?;
    let target = message.strip_suffix(suffix)?;
    // Only name_reads combines names, and all of them are direct reads.
    if target.contains(" with ") {
        return Some(target.to_owned());
    }
    let mut parents = HashMap::new();
    let mut queue = std::collections::VecDeque::from([(code, None)]);
    while let Some((body, parent)) = queue.pop_front() {
        for id in reads(plan, body) {
            if parents.contains_key(&id) {
                continue;
            }
            parents.insert(id, parent);
            if derive_name(plan, id) == target {
                let mut path = vec![target.to_owned()];
                let mut next = parent;
                while let Some(from) = next {
                    path.push(derive_name(plan, from));
                    next = parents[&from];
                }
                path.reverse();
                if path.len() > 3 {
                    path.truncate(2);
                    path.push(format!("… → {target}"));
                }
                return Some(path.join(" → "));
            }
            queue.push_back((plan.derives[id as usize].body, Some(id)));
        }
    }
    None
}

pub(super) fn name_derives(plan: &Plan, ids: impl IntoIterator<Item = u32>, why: String) -> String {
    if why != alternatives::EXHAUSTED {
        return why;
    }
    let mut names = Vec::new();
    for id in ids {
        let name = derive_name(plan, id);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return why;
    }
    why.replacen("this expression", &names.join(" with "), 1)
}

fn name_reads(plan: &Plan, code: Code, why: String) -> String {
    name_derives(plan, reads(plan, code), why)
}

/// The scalar that a constant derive always has. Its body can repeat a long chain of others.
fn constant_scalar(plan: &Plan, id: u32) -> Option<Entry> {
    fn evaluate(plan: &Plan, id: u32, values: &mut BTreeMap<u32, Value>) -> Option<()> {
        let body = plan.derives[id as usize].body;
        for op in instructions(plan.code(body)).flatten() {
            let read = op.args[0] as u32;
            if op.op == Opcode::LoadDerive && !values.contains_key(&read) {
                evaluate(plan, read, values)?;
            }
        }
        let value = crate::bindings::constant_among(plan, body, values)?;
        values.insert(id, value);
        Some(())
    }
    use TypeKind::{Bool, Number, String};
    if !matches!(
        plan.type_(plan.derives[id as usize].ty).kind,
        Bool | Number | String
    ) {
        return None;
    }
    let values = &mut *plan.facts.styles.const_values.borrow_mut();
    if !values.contains_key(&id) {
        evaluate(plan, id, values)?;
    }
    known(values.get(&id)?.clone())
}

/// Read a derive's evidence without inlining its JavaScript.
pub(super) fn unfold(
    plan: &Plan,
    value: &mut Entry,
    scope: &Scope,
    traps: &mut bool,
) -> Checked<()> {
    if let Some((id, owner)) = value.lazy_derive {
        let mut expanded = evidence(plan, id, owner, scope, traps)?;
        expanded.js = std::mem::take(&mut value.js);
        expanded.const_literal = value.const_literal;
        expanded
            .condition_key
            .get_or_insert_with(|| expanded.js.clone());
        expanded.option = value.option;
        *value = expanded;
    }
    Ok(())
}

/// The lowered body of a derive that this probe has read as a call. Every reader shares it.
fn evidence(
    plan: &Plan,
    id: u32,
    owner: Option<exact_plan::ArmsId>,
    scope: &Scope,
    traps: &mut bool,
) -> Checked<Entry> {
    let mut scope = scope.owner(plan, owner)?;
    let Some(cache) = &scope.unfolded else {
        return lower_checked(
            plan,
            plan.derives[id as usize].body,
            &scope,
            None,
            traps,
            None,
        )
        .map_err(|why| name_derives(plan, [id], why));
    };
    let root = (id, scope.shift());
    if let Some(value) = cache.borrow().get(&root) {
        return Ok(value.clone());
    }
    // Unwrap asks for the alternatives of its operand during lowering.
    // Resolve those reads first, leaving ordinary condition reads lazy.
    let mut pending = vec![(root, false)];
    while let Some((key @ (id, shift), ready)) = pending.pop() {
        if cache.borrow().contains_key(&key) {
            continue;
        }
        scope.shift = shift;
        let body = plan.derives[id as usize].body;
        if !ready && scope.component_def.is_none() && scope.string_choices {
            let start = pending.len();
            let ops = crate::plan::decode(plan, body).map_err(|e| format!("{e:?}"))?;
            for window in ops.windows(3) {
                if window[0].op != Opcode::LoadDerive
                    || window[1].op != Opcode::JumpIfNone
                    || window[2].op != Opcode::Unwrap
                {
                    continue;
                }
                let next = window[0].args[0] as u32;
                let d = &plan.derives[next as usize];
                if !capture_thunk(plan, d) && !is_const_derive(plan, next as usize) {
                    let child = (next, shift + scope.owner_offset(plan, d.owner)?);
                    if !cache.borrow().contains_key(&child) {
                        pending.push((child, false));
                    }
                }
            }
            if pending.len() != start {
                pending.push((key, true));
                pending[start..].reverse();
                continue;
            }
        }
        let value = lower_checked(plan, body, &scope, None, traps, None)
            .map_err(|why| name_derives(plan, [id], why))?;
        cache.borrow_mut().insert(key, value);
    }
    let result = cache.borrow()[&root].clone();
    Ok(result)
}

/// A style can share the outer test, but each arm still supplies its own CSS.
pub(crate) struct StyleChoice {
    pub test: String,
    pub yes: String,
    pub no: String,
}

/// Evaluate `expr::finite()` with on-demand lazy derive unfolding for value leaves
/// while keeping branch conditions as short `dN(...)` calls.
pub(crate) fn finite_lower(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    map: &mut impl FnMut(&Value) -> Checked<String>,
    choice: Option<&mut Option<Box<StyleChoice>>>,
) -> Checked<(String, bool)> {
    if scope.string_choices {
        if let Some(value) = crate::bindings::fixed_value(plan, code) {
            return Ok((map(&value)?, false));
        }
    }
    struct VisitCx<'a, 'p> {
        plan: &'a Plan<'p>,
        code: Code,
        scope: &'a Scope,
        traps: &'a mut bool,
        choice: Option<&'a mut Option<Box<StyleChoice>>>,
    }

    // Literal sharing marks are removed before publication.
    fn printed_len(js: &str) -> usize {
        js.len() - js.matches('\0').count()
    }

    fn visit<'a>(
        value: &Entry,
        dimension: bool,
        path: &mut BTreeMap<String, bool>,
        cx: &mut VisitCx<'_, '_>,
        map: &mut impl FnMut(&Value) -> Checked<String>,
    ) -> Checked<String> {
        // A value arm can be another derive. Keep pending joins off the
        // call stack, including the path facts that apply to each arm.
        let mut joins = Vec::new();
        let mut outer = None;
        let mut current = Cow::Borrowed(value);
        'descend: loop {
            if let Some(pair) = current.choice.clone() {
                let (condition, yes, no) = &*pair;
                if joins.is_empty() {
                    outer = cx.choice.take();
                }
                if let Some(taken) = condition.taken {
                    current = Cow::Owned(if taken { yes } else { no }.clone());
                } else {
                    if dimension {
                        if let Some(&taken) = path.get(condition.key()) {
                            current = Cow::Owned(if taken { yes } else { no }.clone());
                            continue;
                        }
                        path.insert(condition.key().into(), true);
                    }
                    current = Cow::Owned(yes.clone());
                }
                joins.push((pair, None::<String>));
                continue;
            }
            if let Some((id, owner)) = current.lazy_derive.filter(|_| {
                current.value.is_none() && !matches!(current.style_type, Some(StyleType::Enum(_)))
            }) {
                let mut body = evidence(cx.plan, id, owner, cx.scope, cx.traps)?;
                body.option = current.option;
                current = Cow::Owned(body);
                continue;
            }
            let mut result = leaf(&current, dimension, path, cx, map)?;
            while let Some((pair, first)) = joins.pop() {
                let (condition, _, no) = &*pair;
                if condition.taken.is_some() {
                    cx.scope
                        .spend(condition.printed_len() + printed_len(&result))?;
                    result = condition.select(&result, &result);
                    continue;
                }
                let Some(yes) = first else {
                    if dimension {
                        path.insert(condition.key().into(), false);
                    }
                    current = Cow::Owned(no.clone());
                    joins.push((pair, Some(result)));
                    continue 'descend;
                };
                if dimension {
                    path.remove(condition.key());
                }
                let no = result;
                cx.scope
                    .spend(condition.printed_len() + printed_len(&yes) + printed_len(&no))?;
                result = condition.select(&yes, &no);
                if joins.is_empty() && condition.subject.is_none() {
                    if let Some(slot) = outer.take() {
                        *slot = Some(Box::new(StyleChoice {
                            test: condition.js.clone(),
                            yes,
                            no,
                        }));
                    }
                }
            }
            return Ok(result);
        }
    }

    fn leaf(
        value: &Entry,
        dimension: bool,
        path: &mut BTreeMap<String, bool>,
        cx: &mut VisitCx<'_, '_>,
        map: &mut impl FnMut(&Value) -> Checked<String>,
    ) -> Checked<String> {
        let numeric = value.style_type != Some(StyleType::Text) || value.template.is_some();
        if let Some(value) = &value.value {
            map(value)
        } else if let Some(StyleType::Enum(ty)) = value.style_type {
            // The type keeps every member, even those that only an external answer can supply.
            let mut cases = Vec::new();
            for id in cx.plan.type_(ty).fields.iter() {
                let name = cx.plan.str(cx.plan.field(id).name);
                let css = map(&Value::str(name)).map_err(|why| {
                    if why.starts_with("Style(") {
                        format!("Invalid enum member {name:?}")
                    } else {
                        format!("Invalid enum member {name:?}. {why}")
                    }
                })?;
                cx.scope.spend(name.len() + css.len())?;
                if !cx.scope.validate_only {
                    cases.push((name.to_owned(), css));
                }
            }
            let absent = if value.option {
                format!("if(v===null)return {};", map(&Value::NONE)?)
            } else {
                String::new()
            };
            if cx.scope.validate_only {
                return Ok(String::new());
            }
            // A caller choosing literal members can select the CSS directly.
            // Keep checking the entire enum above, including unused members.
            if value.lazy_derive.is_some() {
                let mut body = value.clone();
                unfold(cx.plan, &mut body, cx.scope, cx.traps)?;
                if let Some((_, yes, no)) = body.choice.as_deref() {
                    if yes.value.is_some() && no.value.is_some() {
                        return visit(&body, dimension, path, cx, map);
                    }
                }
            }
            *cx.traps = true;
            let arms = style_cases(&mut cases);
            Ok(format!(
                "(v=>{{{absent}{arms}throw Error('expected an enum member')}})({})",
                value.js
            ))
        } else if let Some(slot) = value
            .slot
            .filter(|_| cx.scope.validate_only && (value.option || !value.closed))
        {
            // No CSS is emitted, so a mutable slot needs only a check of its possible strings.
            let names = crate::option_color::literals(cx.plan, slot)
                .ok_or("choose between literal strings for this style")?;
            for &name in names.iter() {
                map(&Value::str(cx.plan.str(name)))?;
            }
            Ok(String::new())
        } else if let Some(id) = cx.scope.svg_length.filter(|_| numeric) {
            use exact_kernel_style::StyleId::{X, Y};
            *cx.traps = true;
            Ok(checked_in(
                cx.plan,
                value,
                &value.js,
                crate::projection::styles::css_name(id),
                if matches!(id, X | Y) { "" } else { "||v<0" },
            ))
        } else if let Some(id) = cx
            .scope
            .numeric_style
            .filter(|_| numeric && !cx.scope.validate_only)
        {
            *cx.traps = true;
            numeric_css(cx.plan, id, value, dimension, cx.scope.block_gutter, map)
        } else if let Some(Swatch { id, reset, arm }) = cx
            .scope
            .swatch
            .as_ref()
            .filter(|_| !value.closed || value.option)
        {
            *cx.traps = true;
            let name = crate::projection::styles::css_name(*id);
            let row = match id {
                exact_kernel_style::StyleId::PlaceholderColor => "::placeholder color",
                _ => name,
            };
            // The page checks #RRGGBB. Every other colour the app writes is checked here.
            let mut names = crate::assets::literals(cx.plan, cx.code, *arm);
            let digits = |v: &str| v.bytes().skip(1).all(|b| b.is_ascii_hexdigit());
            names.retain(|v| !(v.len() == 7 && v.starts_with('#') && digits(v)));
            if let Some(slot) = value.slot {
                names.extend(crate::option_color::tokens(cx.plan, slot).map(String::from));
            }
            let mut colours = Vec::with_capacity(names.len());
            for text in names {
                let css = map(&Value::str(&text)).map_err(|e| {
                    format!(
                        "{row} can receive {text:?}; write a colour such as \"transparent\" ({e})"
                    )
                })?;
                colours.push((text, css));
            }
            let arms = style_cases(&mut colours);
            Ok(format!(
                "((v)=>{{{arms}if(typeof v!=='string'||!/^#[0-9a-fA-F]{{6}}$/.test(v))throw Error('Expected #RRGGBB for {row}, got '+v);return '{name}:'+v+';{reset}'}})({})",
                value.js
            ))
        } else if let (Some(Value::List(items)), false) = (&value.among, value.option) {
            if cx.scope.validate_only && value.closed {
                for item in items.iter() {
                    map(item)?;
                }
                return Ok(String::new());
            }
            if value.closed && items.len() == 1 && !*cx.traps {
                return map(&items[0]);
            }
            let mut arms = String::new();
            let mut seen = BTreeSet::new();
            for item in items.iter() {
                if item.as_str().is_some_and(|text| !seen.insert(text)) {
                    continue;
                }
                let key = super::literal(item).ok_or("choose between literal values")?;
                let css = map(item)?;
                cx.scope.spend(key.len() + css.len() + 16)?;
                arms.push_str(&format!("if(v==={key})return {css};"));
            }
            Ok(format!("(v=>{{{arms}}})({})", value.js))
        } else {
            Err("value needs finite constant alternatives; replace the unbounded result with literal arms".into())
        }
    }

    let mut scope = scope.clone().probe();
    #[cfg(test)]
    let use_lazy = !plan.facts.inline_finite_conditions_seed.get();
    #[cfg(not(test))]
    let use_lazy = true;
    scope.lazy_conditions = use_lazy;
    scope.pending_derives = (use_lazy && plan.facts.derive_cache.get()).then(Default::default);
    let mut traps = false;
    let value = lower_checked(plan, code, &scope, None, &mut traps, None)
        .map_err(|why| name_reads(plan, code, why))?;
    let mut cx = VisitCx {
        plan,
        code,
        scope: &scope,
        traps: &mut traps,
        choice,
    };
    let printed = if scope.string_choices {
        let mut checked = BTreeMap::<String, String>::new();
        visit(&value, true, &mut BTreeMap::new(), &mut cx, &mut |value| {
            let Some(text) = value.as_str() else {
                return map(value);
            };
            if let Some(css) = checked.get(text) {
                return Ok(css.clone());
            }
            let css = map(value)?;
            checked.insert(text.into(), css.clone());
            Ok(css)
        })
    } else {
        visit(&value, false, &mut BTreeMap::new(), &mut cx, map)
    };
    let js = printed.map_err(|why| name_reads(plan, code, why))?;
    if let Some(pending) = scope.pending_derives {
        crate::derive::flush_pending_in_js(plan, &pending, &js)?;
    }
    Ok((js, traps))
}

const PALETTE_GROUP: usize = 16;

fn style_cases(cases: &mut [(String, String)]) -> String {
    // JavaScript compares strings by UTF-16 code unit.
    if cases.len() > PALETTE_GROUP {
        cases.sort_unstable_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    }
    case_group(cases)
}

// A miss falls through to the caller's check.
fn case_group(colours: &[(String, String)]) -> String {
    use crate::resource::{comma, quote};
    if colours.len() < 4 {
        return colours
            .iter()
            .map(|(key, css)| format!("if(v==={})return {css};", quote(key)))
            .collect();
    }
    if colours.len() <= PALETTE_GROUP {
        let keys = comma(colours.iter().map(|(key, _)| quote(key)));
        let css = comma(colours.iter().map(|(_, css)| css));
        return format!("{{const i=[{keys}].indexOf(v);if(i>=0)return [{css}][i];}}");
    }
    let (left, right) = colours.split_at(colours.len() / 2);
    let pivot = quote(&right[0].0);
    let left = case_group(left);
    let right = case_group(right);
    format!("if(typeof v==='string'&&v<{pivot}){{{left}}}else{{{right}}}")
}

/// Helper for `LoadDerive` under `scope.lazy_conditions`: returns a lazy `Entry` that calls
/// `dN(...)` without recursing into `d.body` when the derive is not required to be eagerly
/// unfolded as a compile-time constant.
pub(super) fn lazy_derive_entry(
    plan: &Plan,
    id: u32,
    scope: &Scope,
    traps: &mut bool,
    option: bool,
) -> Checked<Option<Entry>> {
    if !scope.lazy_conditions
        || scope.component_def.is_none() && !plan.facts.derive_cache.get()
        || capture_thunk(plan, &plan.derives[id as usize])
    {
        return Ok(None);
    }
    if (scope.string_choices || scope.finite_items) && is_const_derive(plan, id as usize) {
        let value = constant_scalar(plan, id);
        let kind = plan.type_(plan.derives[id as usize].ty).kind;
        // A number, string or boolean without a value traps, so its reader calls it.
        if value.is_some() || !matches!(kind, TypeKind::Bool | TypeKind::Number | TypeKind::String)
        {
            return Ok(value);
        }
    }
    let d = &plan.derives[id as usize];
    // A direct Boolean alias retains the condition identity of its source.
    // Expanding an alias follows one edge, even when the source is a cached derive.
    if scope.string_choices
        && plan.type_(d.ty).kind == TypeKind::Bool
        && matches!(
            crate::bindings::stops::direct_read(plan, d.body),
            Some((Opcode::LoadSlot | Opcode::LoadDerive, _))
        )
    {
        return Ok(None);
    }
    if scope.component_def.is_some() {
        let Some(mut call) = super::component_derives::call(plan, id, scope, traps)? else {
            return Ok(None);
        };
        if scope.string_choices {
            // The call is the same condition as its body written out.
            let body = evidence(plan, id, d.owner, scope, traps)?;
            call.condition_key = Some(body.condition_identity().to_owned());
            call.condition_taken = body.condition_taken.or_else(|| body.literal_bool());
            call.negates = body.negates.map(|mut positive| {
                positive.js = format!("!{}", call.js);
                positive
            });
        }
        call.lazy_derive = Some((id, d.owner));
        return Ok(Some(call));
    }
    let js = crate::derive::call(plan, id, scope)?;
    *traps |= crate::derive::read_may_refuse(plan, id)
        || (crate::active::numeric(plan, d.ty) && crate::resource::guarded(plan, None));
    Ok(Some(Entry {
        condition_key: scope.string_choices.then(|| js.clone()),
        option,
        lazy_derive: Some((id, d.owner)),
        ..super::entry(js, false)
    }))
}

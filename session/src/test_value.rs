//! Read one authored assertion against the running plan and its own committed values.
use crate::api::{Op, TestComparison, TestFailure, TestValue};
use crate::test_faults::Faults;
use contract_syntax::{Expr, StateComparison, Step};
use exact_core_engine::CoreEngine;
use exact_plan::{Plan, SourcesRow, StrId, TypeKind, TypesId, Value};
use std::borrow::Cow;

/// The committed values that an assertion reads, from the engine or from a browser page.
pub(crate) trait Committed {
    fn plan(&self) -> &Plan;
    /// A root state, derive or resource.
    fn root(&self, name: &str) -> Option<&Value>;
    /// How often the app sent to this source, and the last arguments.
    fn sent(&self, source: StrId) -> (u64, &[Value]);
}

impl Committed for CoreEngine {
    fn plan(&self) -> &Plan {
        self.plan()
    }

    fn root(&self, name: &str) -> Option<&Value> {
        self.slot_by_name(name)
            .or_else(|| self.derive_by_name(name))
            .or_else(|| self.resource_by_name(name))
    }

    fn sent(&self, source: StrId) -> (u64, &[Value]) {
        self.sent(source)
    }
}

/// The type of a root state, settled derive or resource.
pub(crate) fn root_type(plan: &Plan, name: &str) -> Option<TypesId> {
    let slot = (plan.slots.iter()).find(|s| s.owner.is_none() && plan.str(s.name) == name);
    let derive = || {
        (plan.derives.iter())
            .find(|d| d.owner.is_none() && !d.unsettled && plan.str(d.name) == name)
            .map(|d| d.ty)
    };
    let resource = || (plan.resources.iter()).find(|r| plan.str(r.name) == name);
    (slot.map(|s| s.ty))
        .or_else(derive)
        .or_else(|| resource().map(|r| r.ty))
}

/// The root state, derive or resource that `path` begins with. A member of a store is named with
/// the store's alias, as in `desk.draft`.
pub(crate) fn root_name<'a>(plan: &Plan, path: &'a str) -> &'a str {
    let mut dots = path.match_indices('.').map(|(at, _)| at);
    let first = dots.next().unwrap_or(path.len());
    let member = &path[..dots.next().unwrap_or(path.len())];
    match root_type(plan, member) {
        Some(_) => member,
        None => &path[..first],
    }
}

enum Observed<'a> {
    Found(Cow<'a, Value>),
    Missing(String),
}

fn unwrapped(mut value: &Value) -> &Value {
    while let Value::Option(Some(inner)) = value {
        value = inner;
    }
    value
}

pub(super) fn read(engine: &impl Committed, path: &str) -> Result<TestValue, String> {
    Ok(match resolve(engine, path, false)? {
        Observed::Found(v) => leaf(unwrapped(&v)).unwrap_or_else(TestValue::Unavailable),
        Observed::Missing(why) => TestValue::Unavailable(why),
    })
}

fn resolve<'a>(engine: &'a impl Committed, path: &str, sent: bool) -> Result<Observed<'a>, String> {
    let plan = engine.plan();
    if sent {
        let mut parts = path.splitn(2, '.');
        let root = parts.next().unwrap_or_default();
        let source = crate::test_faults::source_named(plan, root);
        let row = plan
            .sources
            .iter()
            .find(|s| plan.str(s.name) == source)
            .ok_or_else(|| format!("no source named {root:?}"))?;
        let (count, args) = engine.sent(row.name);
        return match parts.next() {
            Some(path) => argument(plan, row, args, path),
            None => Ok(Observed::Found(Cow::Owned(Value::Number(count as f64)))),
        };
    }
    let root = root_name(plan, path);
    let mut parts = path.split('.');
    parts.nth(root.matches('.').count());
    let ty = root_type(plan, root).ok_or_else(|| format!("no root observation named {root:?}"))?;
    follow(plan, ty, engine.root(root), parts)
}

fn argument<'a>(
    plan: &Plan,
    row: &SourcesRow,
    args: &'a [Value],
    path: &str,
) -> Result<Observed<'a>, String> {
    let mut parts = path.split('.');
    let index = parts
        .next()
        .unwrap_or_default()
        .parse::<usize>()
        .map_err(|_| "use a zero-based argument index")?;
    let param = row
        .params
        .iter()
        .nth(index)
        .ok_or_else(|| format!("no argument {index}"))?;
    let value = args
        .get(index)
        .ok_or_else(|| format!("no committed send to {}", plan.str(row.name)))?;
    let ty = plan.source_params[param.0 as usize].ty;
    follow(plan, ty, Some(value), parts)
}

fn follow<'a>(
    plan: &Plan,
    mut ty: TypesId,
    value: Option<&'a Value>,
    parts: std::str::Split<'_, char>,
) -> Result<Observed<'a>, String> {
    let mut parts = parts.peekable();
    // Follow the declared types even after the first missing value. A later
    // invalid segment must still refuse the wait before the clock moves.
    let mut value = value.ok_or_else(|| "no committed value".to_string());
    for _ in 0..=exact_plan::bytecode::MAX_VALUE_DEPTH {
        let Some(part) = parts.peek().copied() else {
            return Ok(match value {
                Ok(v) => Observed::Found(Cow::Borrowed(v)),
                Err(why) => Observed::Missing(why),
            });
        };
        let row = plan.type_(ty);
        if row.kind == TypeKind::Option {
            ty = row.elem.ok_or("missing option type")?;
            value = match value {
                Ok(Value::Option(Some(inner))) => Ok(inner),
                Ok(Value::Option(None)) => Err(format!("cannot read {part:?} through none")),
                Err(why) => Err(why),
                _ => return Err("missing option value".into()),
            };
            continue;
        }
        parts.next();
        match row.kind {
            TypeKind::Record => {
                let (index, field) = row
                    .fields
                    .iter()
                    .map(|id| plan.field(id))
                    .enumerate()
                    .find(|(_, f)| plan.str(f.name) == part)
                    .ok_or_else(|| format!("unknown field {part:?}"))?;
                ty = field.ty;
                if let Ok(current) = value {
                    let Value::Record(fields) = current else {
                        return Err("missing record value".into());
                    };
                    value = Ok(fields.get(index).ok_or("missing field value")?);
                }
            }
            // Contract's `list.length`. A record's own `length` field is read above.
            TypeKind::List if part == "length" => {
                if let Some(next) = parts.next() {
                    return Err(format!("cannot read {next:?} through a list's length"));
                }
                return Ok(match value {
                    Ok(Value::List(items)) => {
                        Observed::Found(Cow::Owned(Value::Number(items.len() as f64)))
                    }
                    Ok(_) => return Err("missing list value".into()),
                    Err(why) => Observed::Missing(why),
                });
            }
            TypeKind::List => {
                let index = part
                    .parse::<usize>()
                    .ok()
                    .filter(|_| part == "0" || matches!(part.as_bytes().first(), Some(b'1'..=b'9')))
                    .ok_or_else(|| {
                        format!("invalid list index {part:?}: use a position or `length`")
                    })?;
                ty = row.elem.ok_or("missing list element type")?;
                if let Ok(current) = value {
                    let Value::List(items) = current else {
                        return Err("missing list value".into());
                    };
                    value = items.get(index).ok_or_else(|| {
                        format!("index {index} outside list of length {}", items.len())
                    });
                }
            }
            _ => return Err(format!("cannot read {part:?} through a scalar")),
        }
    }
    Err("state path exceeds the value depth limit".into())
}

fn leaf(value: &Value) -> Result<TestValue, String> {
    match value {
        Value::Number(n) if n.is_finite() => Ok(TestValue::Number(*n)),
        Value::Bool(b) => Ok(TestValue::Bool(*b)),
        Value::Option(None) => Ok(TestValue::None),
        Value::List(items) if items.is_empty() => Ok(TestValue::EmptyList),
        Value::List(_) => Ok(TestValue::NonemptyList),
        Value::Record(_) => Err("the current value is a record".into()),
        _ => value
            .as_str()
            .map(|s| TestValue::Text(s.to_owned()))
            .ok_or_else(|| "expected a scalar or list".into()),
    }
}

pub(super) fn failure(engine: &CoreEngine, work: &crate::state::Seen) -> Option<TestFailure> {
    let target = &work.target;
    let (send, message) = if let Some(message) = engine.failed_send(target) {
        (true, message)
    } else {
        let (_, message) = engine
            .failed_resources()
            .into_iter()
            .find(|(name, _)| name == target)?;
        (false, message)
    };
    Some(TestFailure {
        ticket: work.capability.ticket,
        target: target.clone(),
        send,
        message,
    })
}

fn literal(expr: &Expr) -> Result<TestValue, String> {
    Ok(match expr {
        Expr::Number(n, _) => TestValue::Number(*n),
        Expr::Str(s, _) => TestValue::Text(s.clone()),
        Expr::Bool(b, _) => TestValue::Bool(*b),
        Expr::None(_) => TestValue::None,
        Expr::Some(v, _) => TestValue::Some(Box::new(literal(v)?)),
        Expr::List(items, _) => {
            TestValue::List(items.iter().map(literal).collect::<Result<_, _>>()?)
        }
        _ => return Err("expected a state literal".into()),
    })
}

pub(super) fn describe(value: &TestValue) -> String {
    match value {
        TestValue::Number(n) => n.to_string(),
        TestValue::Text(s) => format!("{s:?}"),
        TestValue::Bool(b) => b.to_string(),
        TestValue::None => "none".into(),
        TestValue::Some(inner) => format!("some({})", describe(inner)),
        TestValue::List(items) => format!(
            "[{}]",
            items.iter().map(describe).collect::<Vec<_>>().join(", ")
        ),
        TestValue::EmptyList => "[]".into(),
        TestValue::NonemptyList => "a nonempty list".into(),
        TestValue::Unavailable(why) => why.clone(),
    }
}

fn describe_actual(value: &Value) -> Result<String, String> {
    Ok(match value {
        Value::Option(Some(inner)) => format!("some({})", describe_actual(inner)?),
        Value::List(items) => format!("a list of length {}", items.len()),
        _ => describe(&leaf(value)?),
    })
}

// Contract list literals spell out `some`. JSON waits have only the value or null.
#[derive(Clone, Copy)]
enum Literal {
    Contract,
    Json,
}

impl Literal {
    fn differing_index(self, items: &[Value], expected: &[TestValue]) -> Option<usize> {
        items
            .iter()
            .zip(expected)
            .position(|(a, b)| !self.matches(a, b))
    }

    fn matches(self, actual: &Value, expected: &TestValue) -> bool {
        let actual = match self {
            Self::Json => unwrapped(actual),
            Self::Contract => actual,
        };
        match (actual, expected) {
            (Value::Option(Some(a)), TestValue::Some(b)) => self.matches(a, b),
            (Value::List(a), TestValue::List(b)) => {
                a.len() == b.len() && self.differing_index(a, b).is_none()
            }
            (Value::Option(None), TestValue::None) => true,
            (Value::Bool(a), TestValue::Bool(b)) => a == b,
            (Value::Number(a), TestValue::Number(b)) => a == b,
            (value, TestValue::Text(text)) => value.as_str() == Some(text.as_str()),
            _ => false,
        }
    }
}

/// The name, path and comparison of a check on a committed value.
pub(super) fn assertion(
    step: &Step,
    faults: &Faults,
) -> Result<(String, String, TestComparison), String> {
    let (label, path, comparison) = match step {
        Step::ExpectSent { path, value, .. } => {
            ("sent", path, TestComparison::Sent(literal(value)?))
        }
        Step::ExpectState {
            name,
            comparison,
            value,
            ..
        } => ("state", name, state_comparison(*comparison, value)?),
        _ => return Err("expected a state or send assertion".into()),
    };
    let label = format!("{label} {path}");
    let mut path = path.clone();
    if matches!(comparison, TestComparison::Sent(_)) {
        let end = path.find('.').unwrap_or(path.len());
        let source = faults.lock().plan_name(&path[..end]);
        path.replace_range(..end, &source);
    }
    Ok((label, path, comparison))
}

pub(super) fn sound_request(step: &Step) -> (String, Op) {
    let Step::ExpectSound {
        src,
        present,
        at,
        gain,
        ends,
        playback_rate,
        pan,
        by,
        ..
    } = step
    else {
        unreachable!()
    };
    let mut label = format!(
        "expected sound {} {src:?}",
        if *present { "has" } else { "missing" }
    );
    for (key, value) in [
        ("at", at),
        ("gain", gain),
        ("ends", ends),
        ("playbackRate", playback_rate),
        ("pan", pan),
    ] {
        if let Some(value) = value {
            label.push_str(&format!(" {key} {value}"));
        }
    }
    if let Some(by) = by {
        label.push_str(&format!(" by {by}"));
    }
    (
        label,
        Op::TestSound {
            src: src.clone(),
            at: *at,
            gain: *gain,
            ends: *ends,
            rate: *playback_rate,
            pan: *pan,
            by: by.clone(),
        },
    )
}

pub(super) fn request(step: &Step, faults: &Faults) -> Result<(String, Op), String> {
    let (label, path, comparison) = assertion(step, faults)?;
    Ok((label, Op::TestMatches { path, comparison }))
}

fn state_comparison(comparison: StateComparison, value: &Expr) -> Result<TestComparison, String> {
    Ok(match (comparison, value) {
        (StateComparison::Equal, Expr::Ident(other, _)) => TestComparison::SameAs(other.clone()),
        (StateComparison::Equal, _) => TestComparison::Equal(literal(value)?),
        (StateComparison::NotEqual, Expr::Ident(other, _)) => {
            TestComparison::DifferentFrom(other.clone())
        }
        (StateComparison::NotEqual, _) => TestComparison::NotEqual(literal(value)?),
        (StateComparison::In, Expr::List(items, _)) => {
            TestComparison::In(items.iter().map(literal).collect::<Result<_, _>>()?)
        }
        (StateComparison::AtLeast, Expr::Number(n, _)) => TestComparison::AtLeast(*n),
        (StateComparison::AtMost, Expr::Number(n, _)) => TestComparison::AtMost(*n),
        _ => return Err("invalid state comparison".into()),
    })
}

// Bare literals can read through a present option. An explicit wrapper
// and every element inside a list must match the committed shape.
fn equals(actual: &Value, expected: &TestValue) -> bool {
    match expected {
        TestValue::Some(_) => Literal::Contract.matches(actual, expected),
        _ => Literal::Contract.matches(unwrapped(actual), expected),
    }
}

pub(super) fn stream_argument(
    plan: &Plan,
    row: &SourcesRow,
    path: &str,
    bytes: &[u8],
    expected: &TestValue,
) -> Result<(), String> {
    let Ok(Value::List(args)) = Value::from_bytes(bytes) else {
        return Err("cannot decode the stream arguments".into());
    };
    match argument(plan, row, &args, path)? {
        Observed::Missing(_) => Err("no value at this path in the latest subscription".into()),
        Observed::Found(value) if equals(&value, expected) => Ok(()),
        Observed::Found(value) if matches!(unwrapped(&value), Value::Record(_)) => {
            Err("select a field of the record with `.field`".into())
        }
        Observed::Found(_) => {
            Err("the argument of the latest subscription differs (values redacted)".into())
        }
    }
}

pub(super) fn wait_list(
    engine: &impl Committed,
    path: &str,
    expected: &TestValue,
) -> Result<(), String> {
    match resolve(engine, path, false)? {
        Observed::Found(value) => check_equal(&value, expected, Literal::Json),
        Observed::Missing(why) => Err(why),
    }
}

fn check_equal(actual: &Value, expected: &TestValue, literal: Literal) -> Result<(), String> {
    let value = unwrapped(actual);
    if let (Value::List(items), TestValue::List(want)) = (value, expected) {
        if items.len() != want.len() {
            let length = want.len();
            return Err(format!(
                "expected a list of length {length}, got {}",
                describe_actual(value)?
            ));
        }
        if let Some(i) = literal.differing_index(items, want) {
            let expected = describe(&want[i]);
            let got = describe_actual(&items[i])?;
            return Err(format!("index {i}: expected {expected}, got {got}"));
        }
    } else if !equals(actual, expected) {
        return Err(format!(
            "expected == {}, got {}",
            describe(expected),
            describe_actual(actual)?
        ));
    }
    Ok(())
}

pub(super) fn compare(
    engine: &impl Committed,
    path: &str,
    comparison: &TestComparison,
) -> Result<(), String> {
    let sent = matches!(comparison, TestComparison::Sent(_));
    let observed = match resolve(engine, path, sent)? {
        Observed::Found(v) => v,
        Observed::Missing(why) => return Err(why),
    };
    let value = unwrapped(&observed);
    let equal = |expected| equals(&observed, expected);
    let expected = match comparison {
        TestComparison::SameAs(other) | TestComparison::DifferentFrom(other) => {
            let scalar = |v: TestValue| match v {
                TestValue::Unavailable(why) => Err(why),
                TestValue::EmptyList | TestValue::NonemptyList => {
                    Err("compare scalar state paths".into())
                }
                _ => Ok(v),
            };
            let left = scalar(leaf(value)?)?;
            let right = read(engine, other)
                .and_then(scalar)
                .map_err(|why| format!("{other}: {why}"))?;
            let same = matches!(comparison, TestComparison::SameAs(_));
            if (left == right) == same {
                return Ok(());
            }
            let op = if same { "==" } else { "!=" };
            return Err(format!(
                "expected {path} ({}) {op} state {other} ({})",
                describe(&left),
                describe(&right)
            ));
        }
        TestComparison::Equal(v) | TestComparison::Sent(v) => {
            return check_equal(&observed, v, Literal::Contract)
        }
        TestComparison::NotEqual(v) => {
            leaf(value)?;
            if !equal(v) {
                return Ok(());
            }
            format!("!= {}", describe(v))
        }
        TestComparison::In(items) if items.iter().any(equal) => return Ok(()),
        TestComparison::In(items) => format!(
            "one of {}",
            items.iter().map(describe).collect::<Vec<_>>().join(", ")
        ),
        TestComparison::AtLeast(y) | TestComparison::AtMost(y) => {
            let actual = leaf(value)?;
            let TestValue::Number(x) = &actual else {
                return Err(format!("expected a number, got {}", describe(&actual)));
            };
            let (holds, sign) = if matches!(comparison, TestComparison::AtLeast(_)) {
                (x >= y, ">=")
            } else {
                (x <= y, "<=")
            };
            if holds {
                return Ok(());
            }
            format!("{sign} {y}")
        }
    };
    let got = describe_actual(&observed)?;
    Err(format!("expected {expected}, got {got}"))
}

//! Named reads of the positional values saved beside a record shape.
use crate::Reader;
use exact_plan::{FieldsId, Plan, TypeKind, TypesId, Value};

#[derive(Debug)]
pub(crate) enum Shape {
    Scalar(u8),
    Option(Box<Shape>),
    List(Box<Shape>),
    Record(Vec<(String, Shape)>),
}

impl Shape {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        fn read(text: &[u8], at: &mut usize, depth: usize) -> Option<Shape> {
            if depth > 64 {
                return None;
            }
            let kind = *text.get(*at)?;
            *at += 1;
            Some(match kind {
                b'n' | b'b' | b's' => Shape::Scalar(kind),
                b'?' => Shape::Option(Box::new(read(text, at, depth + 1)?)),
                b'*' => Shape::List(Box::new(read(text, at, depth + 1)?)),
                b'{' => {
                    let mut fields: Vec<(String, Shape)> = Vec::new();
                    while text.get(*at) != Some(&b'}') {
                        let start = *at;
                        while !matches!(text.get(*at)?, b':' | b',' | b'{' | b'}') {
                            *at += 1;
                        }
                        if *at == start || text.get(*at) != Some(&b':') {
                            return None;
                        }
                        let name = std::str::from_utf8(&text[start..*at]).ok()?.to_owned();
                        if fields.iter().any(|(n, _)| n == &name) {
                            return None;
                        }
                        *at += 1;
                        let ty = read(text, at, depth + 1)?;
                        if text.get(*at) != Some(&b',') {
                            return None;
                        }
                        *at += 1;
                        fields.push((name, ty));
                    }
                    *at += 1;
                    Shape::Record(fields)
                }
                _ => return None,
            })
        }
        let mut at = 0;
        let shape = read(text.as_bytes(), &mut at, 0)?;
        (at == text.len()).then_some(shape)
    }

    pub(crate) fn decode(&self, reader: &mut Reader<'_>) -> Option<Value> {
        Some(match self {
            Self::Scalar(b'n') => match reader.string() {
                Some(s) => Value::Number(match s.as_str() {
                    "NaN" => f64::NAN,
                    "Infinity" => f64::INFINITY,
                    "-Infinity" => f64::NEG_INFINITY,
                    _ => return None,
                }),
                None => Value::Number(reader.number()?),
            },
            Self::Scalar(b's') => Value::str(&reader.string()?),
            Self::Scalar(b'b') if reader.eat("true") => Value::Bool(true),
            Self::Scalar(b'b') if reader.eat("false") => Value::Bool(false),
            Self::Option(_) if reader.eat("null") => Value::Option(None),
            Self::Option(elem) => Value::some(elem.decode(reader)?),
            Self::List(elem) => {
                if !reader.eat("[") {
                    return None;
                }
                let mut values = Vec::new();
                if !reader.eat("]") {
                    loop {
                        values.push(elem.decode(reader)?);
                        if reader.eat("]") {
                            break;
                        }
                        if !reader.eat(",") {
                            return None;
                        }
                    }
                }
                Value::list(values)
            }
            Self::Record(fields) => {
                if !reader.eat("[") {
                    return None;
                }
                let mut values = Vec::new();
                for (_, ty) in fields {
                    if !values.is_empty() && !reader.eat(",") {
                        return None;
                    }
                    values.push(ty.decode(reader)?);
                }
                if !reader.eat("]") {
                    return None;
                }
                Value::record(values)
            }
            _ => return None,
        })
    }

    pub(crate) fn holds(&self, value: &Value) -> bool {
        match (self, value) {
            (Self::Scalar(b'n'), Value::Number(n)) => n.is_finite(),
            (Self::Scalar(b'b'), Value::Bool(_)) => true,
            (Self::Scalar(b's'), v) => v.is_str(),
            (Self::Option(_), Value::Option(None)) => true,
            (Self::Option(elem), Value::Option(Some(v))) => elem.holds(v),
            (Self::List(elem), Value::List(values)) => values.iter().all(|v| elem.holds(v)),
            (Self::Record(fields), Value::Record(values)) => {
                fields.len() == values.len()
                    && fields
                        .iter()
                        .zip(values.iter())
                        .all(|((_, ty), v)| ty.holds(v))
            }
            _ => false,
        }
    }

    pub(crate) fn reads(&self, plan: &Plan, ty: TypesId) -> bool {
        let row = plan.type_(ty);
        match (self, row.kind) {
            (Self::Record(fields), TypeKind::Record) => row.fields.iter().all(|id| {
                let field = plan.field(id);
                match fields.iter().find(|(n, _)| n == plan.str(field.name)) {
                    Some((_, shape)) => shape.reads(plan, field.ty),
                    None => missing(plan, id).is_some(),
                }
            }),
            (Self::Option(elem), TypeKind::Option) | (Self::List(elem), TypeKind::List) => {
                row.elem.is_some_and(|ty| elem.reads(plan, ty))
            }
            (Self::Scalar(b'n'), TypeKind::Number)
            | (Self::Scalar(b'b'), TypeKind::Bool)
            | (Self::Scalar(b's'), TypeKind::String) => true,
            _ => false,
        }
    }

    pub(crate) fn convert(&self, plan: &Plan, ty: TypesId, value: &Value) -> Option<Value> {
        let row = plan.type_(ty);
        Some(match (self, row.kind, value) {
            (Self::Record(fields), TypeKind::Record, Value::Record(values)) => {
                if fields.len() != values.len() {
                    return None;
                }
                let mut out = Vec::new();
                for id in row.fields.iter() {
                    let field = plan.field(id);
                    let value = match fields.iter().position(|(n, _)| n == plan.str(field.name)) {
                        Some(i) => fields[i].1.convert(plan, field.ty, &values[i])?,
                        None => missing(plan, id)?,
                    };
                    out.push(value);
                }
                Value::record(out)
            }
            (Self::Option(_), TypeKind::Option, Value::Option(None)) => Value::Option(None),
            (Self::Option(elem), TypeKind::Option, Value::Option(Some(v))) => {
                Value::some(elem.convert(plan, row.elem?, v)?)
            }
            (Self::List(elem), TypeKind::List, Value::List(values)) => Value::list(
                values
                    .iter()
                    .map(|v| elem.convert(plan, row.elem?, v))
                    .collect::<Option<_>>()?,
            ),
            (Self::Scalar(b'n'), TypeKind::Number, Value::Number(_))
            | (Self::Scalar(b'b'), TypeKind::Bool, Value::Bool(_)) => value.clone(),
            (Self::Scalar(b's'), TypeKind::String, v) if v.is_str() => value.clone(),
            _ => return None,
        })
    }
}

pub(crate) fn missing(plan: &Plan, id: FieldsId) -> Option<Value> {
    if let Some(row) = plan.default_for(id) {
        return plan.default_value(row);
    }
    match plan.type_(plan.field(id).ty).kind {
        TypeKind::Option => Some(Value::Option(None)),
        TypeKind::List => Some(Value::list(Vec::new())),
        _ => None,
    }
}

/// Refuse a shared persisted state unless both releases read every value the other can save.
/// A plain choice may gain a case: an older release then only starts it from its declared value.
pub fn check_persisted_pair(recovery: &Plan, candidate: &Plan) -> Result<(), String> {
    check_persisted_change(recovery, candidate, None)
}

/// Older releases only constrain the states whose fields, or which fields may be absent, the
/// candidate changes against the newest release.
pub fn check_persisted_change(
    recovery: &Plan,
    candidate: &Plan,
    newest: Option<&Plan>,
) -> Result<(), String> {
    fn same(a: &Plan, at: TypesId, b: &Plan, bt: TypesId, depth: usize) -> bool {
        let (x, y) = (a.type_(at), b.type_(bt));
        depth <= 64
            && x.kind == y.kind
            && a.list_maximum(at) == b.list_maximum(bt)
            && match (x.elem, y.elem) {
                (Some(x), Some(y)) => same(a, x, b, y, depth + 1),
                (None, None) => true,
                _ => false,
            }
            && x.fields.len == y.fields.len
            && x.fields.iter().all(|id| {
                let field = a.field(id);
                y.fields
                    .iter()
                    .find(|other| b.str(b.field(*other).name) == a.str(field.name))
                    .is_some_and(|other| {
                        x.kind != TypeKind::Record
                            || missing(a, id).is_some() == missing(b, other).is_some()
                                && same(a, field.ty, b, b.field(other).ty, depth + 1)
                    })
            })
    }
    fn reads(
        r: &Plan,
        rt: TypesId,
        w: &Plan,
        wt: TypesId,
        path: &str,
        depth: usize,
    ) -> Result<(), String> {
        let fail = |path: &str| {
            Err(format!("The saved value of `{path}` cannot be read after this update or after its rollback. Give a new field a default, keep the old field, or use a new state name."))
        };
        if depth > 64 {
            return fail(path);
        }
        let (reader, writer) = (r.type_(rt), w.type_(wt));
        if reader.kind != writer.kind {
            return fail(path);
        }
        match reader.kind {
            TypeKind::Record => {
                for id in reader.fields.iter() {
                    let field = r.field(id);
                    let name = r.str(field.name);
                    let path = format!("{path}.{name}");
                    if let Some(other) = writer
                        .fields
                        .iter()
                        .map(|id| w.field(id))
                        .find(|f| w.str(f.name) == name)
                    {
                        reads(r, field.ty, w, other.ty, &path, depth + 1)?;
                    } else if missing(r, id).is_none() {
                        return fail(&path);
                    }
                }
            }
            TypeKind::String if !reader.fields.is_empty() => {
                if writer.fields.is_empty()
                    || writer.fields.iter().any(|id| {
                        let name = w.str(w.field(id).name);
                        !reader
                            .fields
                            .iter()
                            .any(|id| r.str(r.field(id).name) == name)
                    })
                {
                    return fail(path);
                }
            }
            TypeKind::List | TypeKind::Option => {
                if reader.kind == TypeKind::List
                    && r.list_maximum(rt)
                        .is_some_and(|max| w.list_maximum(wt).is_none_or(|n| n > max))
                {
                    return fail(path);
                }
                let (Some(reader_elem), Some(writer_elem)) = (reader.elem, writer.elem) else {
                    return fail(path);
                };
                reads(r, reader_elem, w, writer_elem, path, depth + 1)?;
            }
            _ => {}
        }
        Ok(())
    }
    for (reader, writer, rollback) in [(candidate, recovery, false), (recovery, candidate, true)] {
        for (name, ty) in reader.kept_answers() {
            if let Some((_, other)) = writer.kept_answers().find(|(n, _)| *n == name) {
                reads(reader, ty, writer, other, &format!("operation({name})"), 0)?;
            }
        }
        for slot in reader
            .slots
            .iter()
            .filter(|s| s.persist && s.owner.is_none())
        {
            let name = reader.str(slot.name);
            if newest.is_some_and(|latest| {
                let current = candidate
                    .slots
                    .iter()
                    .find(|s| s.persist && s.owner.is_none() && candidate.str(s.name) == name);
                let last = latest
                    .slots
                    .iter()
                    .find(|s| s.persist && s.owner.is_none() && latest.str(s.name) == name);
                current
                    .zip(last)
                    .is_some_and(|(a, b)| same(candidate, a.ty, latest, b.ty, 0))
            }) {
                continue;
            }
            if let Some(other) = writer
                .slots
                .iter()
                .find(|s| s.persist && s.owner.is_none() && writer.str(s.name) == name)
            {
                let choice = |plan: &Plan, ty| {
                    let row = plan.type_(ty);
                    row.kind == TypeKind::String && !row.fields.is_empty()
                };
                if !(rollback && choice(reader, slot.ty) && choice(writer, other.ty)) {
                    reads(reader, slot.ty, writer, other.ty, name, 0)?;
                }
            }
        }
    }
    Ok(())
}

//! One reader for each record that several answers hold. Without it, the script repeats the fields
//! of such a record at every place that reads one.
use super::{app_reply, at, platform, sends_app, Marks};
use crate::plan::Plan;
use crate::resource::quote;
use exact_plan::{TypeKind, TypesId};
use std::collections::{BTreeMap, BTreeSet};

/// Properties of the code behind a call, including calls it makes in turn.
#[derive(Clone, Copy, Default)]
pub(crate) struct Reader {
    pub height: usize,
    pub limited: bool,
    pub skips: bool,
}

impl Reader {
    pub(super) fn visit(&mut self, plan: &Plan, ty: TypesId, depth: usize, marked: bool) {
        self.height = self.height.max(depth);
        self.skips |= marked;
        self.limited |= plan.type_(ty).kind == TypeKind::List && plan.list_maximum(ty).is_some();
    }
}

/// The decoder of one answer, while it is written.
#[derive(Default)]
pub(super) struct Reply<'a> {
    pub strict: bool,
    pub marks: bool,
    pub page: bool,
    pub app: Option<&'a str>,
    /// Whether the script has the shared readers.
    pub shares: bool,
    pub reader: Reader,
    pub tables: BTreeMap<String, usize>,
    pub readers: BTreeMap<u32, (usize, String)>,
}

impl Reply<'_> {
    /// Makes a value once for the whole answer.
    pub fn table(&mut self, value: String) -> String {
        let next = self.tables.len();
        format!("$f{}", self.tables.entry(value).or_insert(next))
    }

    pub fn declared(self) -> String {
        let mut tables = vec![String::new(); self.tables.len()];
        for (value, index) in self.tables {
            tables[index] = format!("$f{index}={value}");
        }
        crate::resource::optional(!tables.is_empty(), || {
            format!("const {};", tables.join(","))
        })
    }
}

/// Stands for the path that a shared reader takes as `p`. No field name has this character.
const PARAMETER: char = '\0';

/// The script's expression for a path in a limit's message.
pub(crate) fn path(path: &str) -> String {
    match path.strip_prefix(PARAMETER) {
        None => quote(path),
        Some("") => "p".into(),
        Some(rest) => format!("p+{}", quote(rest)),
    }
}

/// The records under `ty` with the number of places that hold each, inner records first.
fn count(
    plan: &Plan,
    ty: TypesId,
    marked: bool,
    places: &mut BTreeMap<u32, [usize; 2]>,
    order: &mut Vec<TypesId>,
) {
    let row = plan.type_(ty);
    if let Some(elem) = row.elem {
        return count(plan, elem, marked, places, order);
    }
    if row.kind != TypeKind::Record {
        return;
    }
    let seen = places.entry(ty.0).or_default();
    seen[usize::from(marked)] += 1;
    if seen[0] + seen[1] == 1 {
        for id in row.fields.iter() {
            count(plan, plan.field(id).ty, marked, places, order);
        }
        order.push(ty);
    }
}

pub(crate) fn helpers(plan: &Plan) -> String {
    let mut script = super::common_helpers(plan);
    script.push_str(&readers(plan, None));
    script
}

/// Writes the readers that make the script smaller, and records them for the answers after it.
pub(crate) fn readers(plan: &Plan, selected: Option<&BTreeSet<usize>>) -> String {
    if !super::extended(plan) {
        return String::new();
    }
    let (mut places, mut order) = (BTreeMap::new(), Vec::new());
    for (i, row) in plan.resources.iter().enumerate() {
        if plan.pagination(exact_plan::ResourcesId(i as u32)).is_none()
            && !platform(plan, row)
            && !crate::world::resource(plan, row)
            && plan.module_named(plan.str(row.source)).is_none()
            && app_reply(plan, row).is_none()
        {
            count(
                plan,
                row.ty,
                plan.has_skipped_lists(),
                &mut places,
                &mut order,
            );
        }
    }
    // Visit marked answers first. A field shared by both policies counts once,
    // and can use a reader that warns about skipped items.
    let mut strict = Vec::new();
    for (i, row) in plan.mutations.iter().enumerate() {
        if selected.is_none_or(|ids| ids.contains(&i)) && !sends_app(plan, i) {
            if matches!(Marks::sent(plan, i), Ok(Marks::Of(_))) {
                count(plan, row.ty, true, &mut places, &mut order);
            } else {
                strict.push(row.ty);
            }
        }
    }
    for ty in strict {
        count(plan, ty, false, &mut places, &mut order);
    }
    let mut script = String::new();
    plan.facts.shared_readers.borrow_mut().clear();
    for ty in order {
        let [strict, marked] = places[&ty.0];
        if strict + marked < 2 {
            continue;
        }
        let start = (!plan.list_maxima.is_empty()).then(|| PARAMETER.to_string());
        let mut reply = Reply {
            strict: true,
            marks: plan.has_skipped_lists(),
            shares: true,
            ..Reply::default()
        };
        // Only a retained reader needs the limit helper.
        let maximum = plan.facts.list_maximum.get();
        let body = at(plan, ty, "v", start.as_deref(), 0, true, None, &mut reply);
        plan.facts.list_maximum.set(maximum);
        // An answer that holds a refused type reports it.
        let Ok(body) = body else {
            continue;
        };
        let info = reply.reader;
        let tables = reply.declared();
        let places = if info.skips { marked } else { strict + marked };
        // A list can bind the path once in a local table before calling the reader.
        let call = if info.limited { 36 } else { 16 };
        if places < 2 || (places - 1) * (body.len() + tables.len()) <= 48 + call * places {
            continue;
        }
        if info.limited {
            plan.facts.list_maximum.set(true);
        }
        let reader = format!("{{{tables}return v=>{body}}}");
        script.push_str(&match info.limited {
            true => format!("const $read{}=p=>{reader};", ty.0),
            false => format!("const $read{}=(()=>{reader})();", ty.0),
        });
        plan.facts.shared_readers.borrow_mut().insert(ty.0, info);
    }
    script
}

/// The call of the shared reader of a record, if it has one.
pub(super) fn call(
    plan: &Plan,
    ty: TypesId,
    value: &str,
    at: Option<&str>,
    depth: usize,
    repeated: bool,
    reply: &mut Reply<'_>,
) -> Option<String> {
    if !reply.shares || plan.type_(ty).kind != TypeKind::Record {
        return None;
    }
    let reader = *plan.facts.shared_readers.borrow().get(&ty.0)?;
    // Inline a strict answer or a shape whose depth the caller must refuse.
    if (!reply.marks && reader.skips) || depth + reader.height > 64 {
        return None;
    }
    let name = format!("$read{}", ty.0);
    let function = if reader.limited {
        let bound = format!("{name}({})", path(at?));
        if repeated {
            reply.table(bound)
        } else {
            bound
        }
    } else {
        name
    };
    reply.reader.height = reply.reader.height.max(depth + reader.height);
    reply.reader.skips |= reader.skips;
    reply.reader.limited |= reader.limited;
    Some(format!("{function}({value})"))
}

#[cfg(test)]
#[path = "sources_shared_tests.rs"]
mod tests;

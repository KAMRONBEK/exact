//! Two refusals that bound a value by its type (LLP 1090 D2): an option
//! directly inside an option, and a type nested deeper than a value may.
//!
//! The web's JS target erases `some`, so `some(none)` and `none` are one
//! value there; refusing the type keeps every target counting the same
//! values, and leaves at most one `some` above each value the runner counts.
//! A type's depth bounds its values' (no value has type `?`), so the
//! runner's `MAX_VALUE_DEPTH` becomes a rule every target checks once.

use crate::{err, Shapes, Ty, TypeError};
use contract_syntax::{File, Span, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

/// The deepest a value may nest: the runner's `MAX_VALUE_DEPTH`.
pub const MAX_TYPE_DEPTH: u32 = 64;

/// An option or list around a type, as [`Shapes::resolve_unbounded`] peels it.
enum Wrapper {
    Option,
    List,
    Bounded(u32),
}

impl Shapes {
    /// Resolve `t` before [`Shapes::bounded`] measures it. The options and
    /// lists around a type are peeled in a loop, so a deep chain of them
    /// takes no native frame for each.
    pub(crate) fn resolve_unbounded(&self, mut t: &TypeExpr) -> Result<Ty, TypeError> {
        let mut wrappers = Vec::new();
        let mut ty = loop {
            match t {
                TypeExpr::Option(inner, _) => {
                    wrappers.push(Wrapper::Option);
                    t = inner;
                }
                TypeExpr::List(inner, _) => {
                    wrappers.push(Wrapper::List);
                    t = inner;
                }
                TypeExpr::BoundedList(inner, maximum, _) => {
                    wrappers.push(Wrapper::Bounded(maximum.get()));
                    t = inner;
                }
                TypeExpr::Enum(values, _) => break Ty::Enum(values.clone()),
                TypeExpr::Id(entity, carrier, _) => break Ty::Id(entity.clone(), *carrier),
                TypeExpr::Named(n, span) => {
                    break match n.as_str() {
                        "number" => Ty::Number,
                        "string" => Ty::String,
                        "bool" => Ty::Bool,
                        "unit" => Ty::Unit,
                        other if self.map.contains_key(other) => Ty::Record(other.to_string()),
                        other if self.tagged_enums.contains_key(other) => {
                            Ty::TaggedEnum(other.to_string())
                        }
                        // Bare `action` is an action prop of inferred arity
                        // (LLP 1006 §2). Near-prefix names are ordinary
                        // unknown types, never action typos accepted silently.
                        "action" => Ty::Action(None),
                        other => return Err(self.unknown_type(other, *span)),
                    };
                }
                TypeExpr::Action(None, _) if self.map.contains_key("action") => {
                    break Ty::Record("action".into())
                }
                TypeExpr::Action(None, _) => break Ty::Action(None),
                TypeExpr::Action(Some(ps), _) => break self.resolve_action_ty(ps)?,
                TypeExpr::Infer(span) => {
                    return err(
                        "type-inferred-shape",
                        "cannot infer shape here: declare `source` shape or write `as shape T`",
                        *span,
                    );
                }
            }
        };
        for wrapper in wrappers.into_iter().rev() {
            ty = match wrapper {
                Wrapper::Option => Ty::Option(Box::new(ty)),
                Wrapper::List => Ty::List(Box::new(ty)),
                Wrapper::Bounded(maximum) => Ty::BoundedList(Box::new(ty), maximum),
            };
        }
        Ok(ty)
    }

    /// How deep a value of `t` can nest: 0 for a scalar, one more than what
    /// it holds for an option, list or record. `?` and an action are 0. A
    /// shape not yet measured counts 1, the least it can be.
    #[inline]
    pub fn depth(&self, mut t: &Ty) -> u32 {
        let mut wrappers = 0;
        while let Ty::Option(inner) | Ty::List(inner) | Ty::BoundedList(inner, _) = t {
            wrappers += 1;
            t = inner;
        }
        wrappers
            + match t {
                Ty::Record(name) | Ty::TaggedEnum(name) => {
                    self.depths.get(name).copied().unwrap_or(1)
                }
                _ => 0,
            }
    }

    /// Measure every shape once its fields are known; shapes are acyclic
    /// (`type-shape-recursive`), so each is measured from the ones it holds.
    /// The walk keeps its own stack: a chain of thousands of shapes is
    /// measured, and then refused as too deep, without exhausting the native one.
    pub(crate) fn measure_shapes(&mut self) {
        /// The shape `t` holds, with the options and lists around it.
        fn leaf(mut t: &Ty) -> (u32, Option<&str>) {
            let mut wrappers = 0;
            while let Ty::Option(inner) | Ty::List(inner) | Ty::BoundedList(inner, _) = t {
                wrappers += 1;
                t = inner;
            }
            match t {
                Ty::Record(name) | Ty::TaggedEnum(name) => (wrappers, Some(name)),
                _ => (wrappers, None),
            }
        }
        let mut all_fields: BTreeMap<&str, Vec<&Ty>> = BTreeMap::new();
        for (name, fields) in &self.map {
            all_fields.insert(name.as_str(), fields.iter().map(|(_, t)| t).collect());
        }
        for (name, variants) in &self.tagged_enums {
            all_fields.insert(
                name.as_str(),
                variants
                    .iter()
                    .flat_map(|(_, fs)| fs.iter().map(|(_, t)| t))
                    .collect(),
            );
        }
        let mut depths: BTreeMap<String, u32> = BTreeMap::new();
        // A shape or enum is pushed unopened, then again opened above what it holds,
        // and measured when the opened entry comes back to the top.
        let mut opened: BTreeSet<&str> = BTreeSet::new();
        let mut stack: Vec<(&str, bool)> = all_fields.keys().rev().map(|&n| (n, false)).collect();
        while let Some((name, open)) = stack.pop() {
            if depths.contains_key(name) {
                continue;
            }
            let fields = all_fields.get(name).map(Vec::as_slice).unwrap_or_default();
            if !open {
                // A shape already opened would be a cycle, refused before this.
                if opened.insert(name) {
                    stack.push((name, true));
                    stack.extend(fields.iter().filter_map(|t| leaf(t).1).map(|n| (n, false)));
                }
                continue;
            }
            let inner = fields.iter().map(|t| match leaf(t) {
                (wrappers, Some(held)) => wrappers + depths.get(held).copied().unwrap_or(1),
                (wrappers, None) => wrappers,
            });
            depths.insert(name.to_owned(), 1 + inner.max().unwrap_or(0));
        }
        self.depths = depths;
    }

    /// Refuse `t` if no target could hold a value of it as the runner does.
    #[inline]
    pub fn bounded(&self, t: &Ty, span: Span) -> Result<(), TypeError> {
        if !matches!(
            t,
            Ty::Option(_) | Ty::List(_) | Ty::BoundedList(_, _) | Ty::Record(_) | Ty::TaggedEnum(_)
        ) {
            return Ok(());
        }
        self.bounded_slow(t, span)
    }

    /// Whether a new type can have the name.
    pub(crate) fn is_free(&self, name: &str) -> bool {
        !matches!(name, "string" | "number" | "bool" | "unit" | "action")
            && !self.map.contains_key(name)
            && !self.tagged_enums.contains_key(name)
            && !self.taken.contains(name)
    }

    /// `name`, or the first of `name2`, `name3`, … that a new type can have.
    pub(crate) fn free_name(&self, name: &str) -> String {
        contract_syntax::free_names(name, |n| !self.is_free(n))
            .next()
            .expect("more names than declarations")
    }

    /// The type `name` as the file at `at` calls it.
    pub(crate) fn local_name<'a>(&'a self, name: &'a str, at: Span) -> &'a str {
        let aliases = self.call_scopes.get(&at.source_id);
        (aliases.into_iter().flatten())
            .find(|(_, unique)| unique == name)
            .map_or(name, |(local, _)| local)
    }

    /// `t` with each type as the file at `at` calls it.
    pub fn as_named_at(&self, t: &Ty, at: Span) -> Ty {
        let inner = |t: &Ty| Box::new(self.as_named_at(t, at));
        match t {
            Ty::Record(name) => Ty::Record(self.local_name(name, at).into()),
            Ty::TaggedEnum(name) => Ty::TaggedEnum(self.local_name(name, at).into()),
            Ty::Id(entity, carrier) => Ty::Id(self.local_name(entity, at).into(), *carrier),
            Ty::Option(t) => Ty::Option(inner(t)),
            Ty::List(t) => Ty::List(inner(t)),
            Ty::BoundedList(t, maximum) => Ty::BoundedList(inner(t), *maximum),
            Ty::Action(Some(params)) => {
                Ty::Action(Some(params.iter().map(|t| *inner(t)).collect()))
            }
            _ => t.clone(),
        }
    }

    fn bounded_slow(&self, t: &Ty, span: Span) -> Result<(), TypeError> {
        if option_in_option(t).is_some() {
            let t = &self.as_named_at(t, span);
            let inner = option_in_option(t).expect("the names alone differ");
            // `some(none)` alone leaves a `?`, which no declaration can write.
            let remedy = if matches!(inner, Ty::Action(_)) {
                format!("write `option<{inner}>`: a record cannot hold an action, so its absence has one layer")
            } else if inner.is_complete() {
                let name = self.free_name("Maybe");
                format!("hold the inner option in a record field instead; declare `type {name} = {{ value: option<{inner}> }}` and write `{name}` for the inner `option<{inner}>`")
            } else {
                "hold the inner option in a record field instead".into()
            };
            return err(
                "type-option-option",
                format!("`{t}` holds `option<{inner}>` directly inside an option, and `some(none)` would be `none` on the web: {remedy}"),
                span,
            );
        }
        let depth = self.depth(t);
        if depth > MAX_TYPE_DEPTH {
            return err(
                "type-too-deep",
                format!(
                    "`{t}` nests {depth} levels deep, and a value nests at most {MAX_TYPE_DEPTH}"
                ),
                span,
            );
        }
        Ok(())
    }
}

/// `name`, or the first of `name2`, `name3`, … that a new type in `file` can have, where
/// `left_out` names the declarations that a caller took out of `file`.
pub fn free_type_name(file: &File, left_out: &[&str], name: &str) -> String {
    // The compiler's own shapes are those of an empty file.
    let mut shapes = crate::check_declarations(&File::default(), None).unwrap_or_default();
    shapes.taken = taken(file);
    let shape_names = file.shapes.iter().map(|s| &*s.name);
    let enum_names = file.enums.iter().map(|e| &*e.name);
    let names = left_out
        .iter()
        .copied()
        .chain(shape_names)
        .chain(enum_names);
    shapes.taken.extend(names.map(str::to_owned));
    shapes.free_name(name)
}

/// The names of `file` that share a type's namespace and are no shape or tagged enum:
/// string enums, `data`, `fn`s, modules, and what each loaded file calls a `use`d name.
pub(crate) fn taken(file: &File) -> BTreeSet<String> {
    let vnext = file.names.vnext();
    let aliases = file.call_scopes.values().flatten();
    (vnext.iter().flat_map(|v| v.enum_vocabs.keys()))
        .chain(file.data_decls().iter().map(|d| &d.name))
        .chain(file.fns.iter().map(|f| &f.name))
        .chain(file.modules.iter().map(|m| &m.name))
        .chain(aliases.map(|(local, _)| local))
        .cloned()
        .collect()
}

/// What the innermost option directly inside an option in `t` holds, so that a
/// record holding that option is itself allowed.
fn option_in_option(mut t: &Ty) -> Option<&Ty> {
    let mut found = None;
    loop {
        match t {
            Ty::Option(inner) => {
                if let Ty::Option(held) = &**inner {
                    found = Some(&**held);
                }
                t = inner;
            }
            Ty::List(inner) | Ty::BoundedList(inner, _) => t = inner,
            _ => return found,
        }
    }
}

//! Element properties follow the expanded tree, including the element around a slot.
use super::*;
use crate::{dataset, err, Lowerer};
use contract_syntax::BinOp;
use contract_types::{Ref, Scope, Ty};
use exact_plan::{bytecode, ArmsId, DerivesId, Opcode};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Declarations = BTreeMap<String, (String, Span)>;

impl Tokens {
    /// Index all source units before rewriting any row. An imported component
    /// can supply the property that shadows a design token in its caller.
    pub fn declare_elements(&mut self, file: &File) {
        for c in file.components.iter().chain(&file.members) {
            for node in Node::walk(&c.view) {
                if let Node::Element { tag, attrs, .. } = node {
                    for a in attrs.iter().filter(|a| dataset::custom(tag, &a.name)) {
                        self.properties
                            .entry(a.name[2..].to_owned())
                            .or_insert_with(|| (c.declared_name().to_owned(), a.span));
                    }
                }
            }
        }
    }
}

fn references(e: &Expr, mut visit: impl FnMut(String)) {
    let mut scan = |s: &str| {
        let mut pending = calls(s, false, &mut None);
        while let Some(call) = pending.pop() {
            if let Found::Call { name, fallback, .. } = call {
                visit(name);
                if let Some(other) = fallback {
                    pending.extend(calls(&other, false, &mut None));
                }
            }
        }
    };
    for part in e.walk() {
        match part {
            Expr::Str(s, _) => scan(s),
            Expr::Template(parts, _) => {
                for p in parts {
                    if let TemplatePart::Text(s) = p {
                        scan(s);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The first property that `e` names and `matches` accepts.
pub(super) fn reference(e: &Expr, matches: impl Fn(&str) -> bool) -> Option<String> {
    let mut found = None;
    references(e, |n| {
        if matches(&n) {
            found.get_or_insert(n);
        }
    });
    found
}

#[derive(Default)]
pub(crate) struct Properties {
    declarations: Declarations,
    pub(crate) references: BTreeSet<String>,
    pub(crate) design: BTreeSet<String>,
    pub(super) used: BTreeSet<String>,
    stack: Vec<BTreeMap<String, Property>>,
    settled: Vec<DerivesId>,
}

enum Property {
    Bound(Expr, Ty),
    Pending(std::sync::Arc<Pending>),
    Shared(u32, Ty, Span),
}

struct Pending {
    value: Expr,
    scope: Scope,
    arm: Option<ArmsId>,
    instance: u32,
    locals: u16,
}

impl Properties {
    pub(crate) fn new(file: &File) -> Self {
        let mut p = Self::default();
        let mut tokens = Tokens::default();
        tokens.declare_elements(file);
        p.declarations = tokens.properties;
        if p.declarations.is_empty() {
            return p;
        }
        let mut dependencies = BTreeMap::<String, Vec<String>>::new();
        let mut pending = Vec::new();
        for a in file
            .styles
            .iter()
            .chain(&file.decorations)
            .chain(&file.atoms)
            .flat_map(|s| &s.attrs)
        {
            references(&a.value, |n| pending.push(n));
        }
        for value in file.vnext().iter().flat_map(|v| v.prop_defaults.values()) {
            references(value, |n| pending.push(n));
        }
        for c in &file.components {
            for node in Node::walk(&c.view) {
                match node {
                    Node::Element { attrs, .. }
                    | Node::WithStyle { attrs, .. }
                    | Node::Use { args: attrs, .. } => {
                        for a in attrs {
                            if let Some(name) = a.name.strip_prefix("--") {
                                references(&a.value, |n| {
                                    dependencies.entry(name.into()).or_default().push(n)
                                });
                            } else if tags::style(&a.name) || matches!(node, Node::Use { .. }) {
                                references(&a.value, |n| pending.push(n));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        while let Some(n) = pending.pop() {
            if p.references.insert(n.clone()) && p.declarations.contains_key(&n) {
                pending.extend(dependencies.remove(&n).unwrap_or_default());
                p.used.insert(n);
            }
        }
        p
    }
}

// A body compiled away from its caller cannot see a declaration around its use.
pub(crate) fn placed(file: &File) -> BTreeSet<&str> {
    let p = Properties::new(file);
    if p.used.is_empty() {
        return BTreeSet::new();
    }
    // A prop can pass the reference on to another component.
    let mut placed: BTreeSet<_> = bindings::holders(file, &p.used)
        .into_iter()
        .filter_map(|id| file.components.get(id))
        .map(|c| c.name.as_str())
        .collect();
    let reads = |e: &Expr| reference(e, |name| p.used.contains(name)).is_some();
    let classes = file
        .styles
        .iter()
        .any(|s| s.attrs.iter().any(|a| reads(&a.value)));
    for c in &file.components {
        let slot = crate::components_frames::has_children_slot(c);
        for node in Node::walk(&c.view) {
            match node {
                Node::Element { attrs, .. } | Node::WithStyle { attrs, .. }
                    if attrs.iter().any(|a| {
                        reads(&a.value)
                            || classes && a.name == "class"
                            || slot
                                && a.name
                                    .strip_prefix("--")
                                    .is_some_and(|n| p.used.contains(n))
                    }) =>
                {
                    placed.insert(c.name.as_str());
                }
                _ => {}
            }
        }
    }
    placed
}

impl Lowerer<'_> {
    pub(crate) fn property_scope(
        &mut self,
        tag: &str,
        attrs: &[Attr],
        scope: &Scope,
        arm: Option<ArmsId>,
        locals: u16,
    ) -> Result<Option<Box<Scope>>, LowerError> {
        let properties = &self.sharing.properties;
        if properties.declarations.is_empty() {
            return Ok(None);
        }
        let mut frame = BTreeMap::new();
        let mut names = Vec::new();
        for a in attrs {
            if !dataset::custom(tag, &a.name) {
                continue;
            }
            let name = &a.name[2..];
            let span = a.value.span();
            if !properties.used.contains(name) {
                continue;
            }
            if !matches!(a.value, Expr::Str(..))
                && reference(&a.value, |n| !host_property(n)).is_some()
            {
                return err(
                    "lower-attr-value",
                    format!("A style row reads `--{name}`. Write its `var()` reference in a string literal, not in a computed value."),
                    span,
                );
            }
            let depth = properties.stack.len();
            let key = format!("$css{depth}_{name}");
            let entry = match &a.value {
                Expr::Str(..) | Expr::Number(..) | Expr::None(_) => {
                    Property::Bound(a.value.clone(), Ty::Unknown)
                }
                _ => {
                    let direct = match &a.value {
                        Expr::Ident(n, _) => scope.lookup(n),
                        _ => None,
                    };
                    if let Some((r, t)) = direct.filter(|(r, _)| {
                        !matches!(r, Ref::Item(1..) | Ref::Index(1..) | Ref::Bound(1..))
                    }) {
                        names.push((key.clone(), r, t.clone()));
                        Property::Bound(Expr::Ident(key, span), t.clone())
                    } else {
                        Property::Pending(std::sync::Arc::new(Pending {
                            value: a.value.clone(),
                            scope: scope.clone(),
                            arm,
                            locals,
                            instance: self.sharing.instance,
                        }))
                    }
                }
            };
            frame.insert(name.to_owned(), entry);
        }
        if frame.is_empty() {
            return Ok(None);
        }
        self.sharing.properties.stack.push(frame);
        let mut inner = Box::new(scope.clone());
        inner.push(names);
        Ok(Some(inner))
    }

    /// A child's state starts after the root derives. Compute a value that reads one where
    /// a row reads it.
    pub(crate) fn unsettle_late_properties(&mut self) {
        for row in std::mem::take(&mut self.sharing.properties.settled) {
            let plan = self.b.plan();
            let (mut pending, mut seen) = (vec![row], BTreeSet::new());
            let mut late = false;
            while let Some(id) = pending.pop() {
                if !seen.insert(id) {
                    continue;
                }
                let code = plan.code_at(plan.derive(id).body);
                for i in bytecode::instructions(&code).flatten() {
                    match i.op {
                        Opcode::LoadSlot => late |= plan.slots[i.args[0] as usize].late,
                        Opcode::LoadDerive => pending.push(DerivesId(i.args[0] as u32)),
                        _ => {}
                    }
                }
            }
            if late {
                self.b.set_derive_unsettled(row, None);
            }
        }
    }

    pub(crate) fn pop_properties(&mut self) {
        self.sharing.properties.stack.pop();
    }

    pub(crate) fn resolve_properties(
        &mut self,
        tag: &str,
        attrs: &mut std::borrow::Cow<'_, [Attr]>,
        scope: &Scope,
    ) -> Result<Option<Box<Scope>>, LowerError> {
        let p = &self.sharing.properties;
        if p.used.is_empty() {
            return Ok(None);
        }
        let end = p.stack.len();
        let mut resolver = Resolver {
            lower: self,
            names: Vec::new(),
            active: Vec::new(),
            budget: 0,
            as_text: false,
        };
        for i in 0..attrs.len() {
            let a = &attrs[i];
            if dataset::custom(tag, &a.name) {
                if resolver.lower.cx.web_target && end > 0 {
                    if let Some((value @ Expr::Ident(..), _)) =
                        resolver.property(end - 1, &a.name[2..])?
                    {
                        if let Some(e) = dataset::refused(a) {
                            return Err(e);
                        }
                        attrs.to_mut()[i].value = value;
                    }
                }
            } else if tags::style(&a.name) && reference(&a.value, |_| true).is_some() {
                resolver.budget = 16 * 1024 * 1024;
                resolver.expr(&mut attrs.to_mut()[i].value, end)?;
            }
        }
        if resolver.names.is_empty() {
            return Ok(None);
        }
        let mut inner = Box::new(scope.clone());
        inner.push(resolver.names);
        Ok(Some(inner))
    }
}

struct Resolver<'a, 'b> {
    lower: &'a mut Lowerer<'b>,
    names: Vec<(String, Ref, Ty)>,
    active: Vec<(usize, String)>,
    budget: usize,
    // The value is a part of a longer text, so a number becomes text and `none` is `unset`.
    as_text: bool,
}

impl Resolver<'_, '_> {
    // Only a reader or the web declaration itself needs a plan binding.
    fn property(&mut self, i: usize, name: &str) -> Result<Option<(Expr, Ty)>, LowerError> {
        let l = &mut self.lower;
        let Some(entry) = l.sharing.properties.stack[i].get(name) else {
            return Ok(None);
        };
        let (index, ty, span) = match entry {
            Property::Bound(e, ty) => return Ok(Some((e.clone(), ty.clone()))),
            Property::Shared(index, ty, span) => (*index, ty.clone(), *span),
            Property::Pending(pending) => {
                let pending = pending.clone();
                let arm = pending.arm;
                let span = pending.value.span();
                let previous = (l.sharing.arm, l.sharing.instance);
                (l.sharing.arm, l.sharing.instance) = (arm, pending.instance);
                let result = (|| {
                    let (code, ty) =
                        l.typed_code(&pending.value, &pending.scope, pending.locals)?;
                    let key = format!("$css{}_{name}", l.derives.len());
                    let (index, _) = if arm.is_none() {
                        let (index, row) = l.push_view_derive(key, &ty, code, span)?;
                        l.sharing.properties.settled.push(row);
                        (index, row)
                    } else {
                        l.push_unsettled_derive(key, &ty, code, arm, span)?
                    };
                    Ok::<_, LowerError>((index, ty))
                })();
                (l.sharing.arm, l.sharing.instance) = previous;
                let (index, ty) = result?;
                l.sharing.properties.stack[i]
                    .insert(name.to_owned(), Property::Shared(index, ty.clone(), span));
                (index, ty, span)
            }
        };
        let key = format!("$css{index}");
        self.names
            .push((key.clone(), Ref::Derive(index), ty.clone()));
        Ok(Some((Expr::Ident(key, span), ty)))
    }

    fn expr(&mut self, e: &mut Expr, end: usize) -> Result<(), LowerError> {
        match e {
            Expr::Str(s, span) => *e = self.text(s, *span, end, &mut None)?,
            Expr::Template(parts, span) => {
                let as_text = std::mem::replace(&mut self.as_text, true);
                let mut quote = None;
                for part in parts {
                    match part {
                        TemplatePart::Text(s) => {
                            let next = self.text(s, *span, end, &mut quote)?;
                            if !matches!(next, Expr::Str(ref v, _) if v == s) {
                                *part = TemplatePart::Expr(next);
                            }
                        }
                        TemplatePart::Expr(e) if quote.is_none() => self.expr(e, end)?,
                        _ => {}
                    }
                }
                self.as_text = as_text;
            }
            Expr::Ternary(test, yes, _, _)
                if test.walk().any(
                    |e| matches!(e, Expr::Ident(n, _) if n == contract_syntax::EXACT_RM_RESOURCE),
                ) && mentions(yes, &|_| true) =>
            {
                return err(
                    "lower-attr-value",
                    "Move this custom property read outside `@media`.",
                    yes.span(),
                );
            }
            Expr::Binary(BinOp::Add, a, b, _) => {
                let as_text = std::mem::replace(&mut self.as_text, true);
                self.expr(a, end)?;
                self.expr(b, end)?;
                self.as_text = as_text;
            }
            Expr::Match {
                subject,
                some,
                none,
                ..
            } => {
                self.expr(subject, end)?;
                self.expr(some, end)?;
                self.expr(none, end)?;
            }
            Expr::Ternary(_, a, b, _)
            | Expr::Let {
                value: a, body: b, ..
            } => {
                self.expr(a, end)?;
                self.expr(b, end)?;
            }
            Expr::EnumMatch { arms, .. } => {
                for arm in arms {
                    self.expr(&mut arm.body, end)?;
                }
            }
            Expr::Typed(inner, ..) | Expr::Some(inner, _) => self.expr(inner, end)?,
            Expr::Binary(..) | Expr::Unary(..) => {}
            _ => {
                let sharing = &self.lower.sharing;
                let declarations = &sharing.properties.declarations;
                if let Some(name) = reference(e, |n| declarations.contains_key(n)) {
                    return err(
                        "lower-attr-value",
                        format!("A style row{} passes `var(--{name})` to a function or a list, which cannot take the property's value. Write `var(--{name})` as the text of the row.", sharing.component()),
                        e.span(),
                    );
                }
            }
        }
        Ok(())
    }

    fn text(
        &mut self,
        s: &str,
        span: Span,
        end: usize,
        quote: &mut Option<char>,
    ) -> Result<Expr, LowerError> {
        self.budget = self
            .budget
            .checked_sub(s.len() + 1)
            .ok_or_else(|| LowerError {
                id: "lower-attr-value",
                message: "Split this custom property value. Substitution exceeds 16 MiB.".into(),
                span,
            })?;
        let mut parts = Vec::new();
        let mut from = 0;
        for call in calls(s, false, quote) {
            let Found::Call { at, name, fallback } = call else {
                continue;
            };
            if host_property(&name) {
                continue;
            }
            let whole = at.start == 0 && at.end == s.len();
            let as_text = self.as_text;
            self.as_text |= !whole;
            let value = self.read(&name, fallback.as_deref(), span, end)?;
            self.as_text = as_text;
            if whole {
                return Ok(value);
            }
            if from < at.start {
                parts.push(TemplatePart::Text(s[from..at.start].into()));
            }
            parts.push(TemplatePart::Expr(value));
            if s[at.end..].starts_with(adjacent) {
                parts.push(TemplatePart::Text(" ".into()));
            }
            from = at.end;
        }
        if from == 0 {
            return Ok(Expr::Str(s.into(), span));
        }
        if from < s.len() {
            parts.push(TemplatePart::Text(s[from..].into()))
        }
        let result = Expr::Template(parts, span);
        Ok(crate::values::constant_text(&result).map_or(result, |s| Expr::Str(s, span)))
    }

    fn read(
        &mut self,
        name: &str,
        fallback: Option<&str>,
        span: Span,
        end: usize,
    ) -> Result<Expr, LowerError> {
        if self.active.len() >= 64 {
            return err(
                "lower-attr-value",
                "Shorten this chain of custom properties to 64 levels.",
                span,
            );
        }
        let mut options = vec![];
        let mut found = false;
        let mut result = None;
        for i in (0..end).rev() {
            let Some((mut value, ty)) = self.property(i, name)? else {
                continue;
            };
            found = true;
            if matches!(value, Expr::None(_)) || matches!(&value, Expr::Str(s, _) if s.is_empty()) {
                continue;
            }
            let key = (i, name.to_string());
            if self.active.contains(&key) {
                return err(
                    "lower-attr-value",
                    format!("Break the custom property cycle at `--{name}`."),
                    value.span(),
                );
            }
            self.active.push(key);
            self.expr(&mut value, i + 1)?;
            self.active.pop();
            if ty == Ty::String || matches!(&ty, Ty::Option(t) if **t == Ty::String) {
                let empty = Expr::Str(String::new(), span);
                let optional = ty != Ty::String;
                let empty = if optional {
                    Expr::Some(Box::new(empty), span)
                } else {
                    empty
                };
                let test = Expr::Binary(BinOp::Eq, Box::new(value.clone()), Box::new(empty), span);
                let present = if optional {
                    value
                } else {
                    Expr::Some(Box::new(value), span)
                };
                let subject = Expr::Ternary(
                    Box::new(test),
                    Box::new(Expr::None(span)),
                    Box::new(present),
                    span,
                );
                options.push((subject, false));
            } else if let Ty::Option(inner) = ty {
                options.push((value, *inner == Ty::Number));
            } else {
                result = Some(value);
                break;
            }
        }
        // CSS counts references in a declaration's unused fallback in its cycle.
        if !self.active.is_empty()
            && (result.is_some() || self.lower.sharing.properties.design.contains(name))
        {
            if let Some(other) = fallback {
                self.text(other, span, end, &mut None)?;
            }
        }
        let mut value = if let Some(v) = result {
            v
        } else if self.lower.sharing.properties.design.contains(name) {
            Expr::Str(name.into(), span)
        } else if let Some(other) = fallback {
            self.active.push((end, name.to_string()));
            let v = self.text(other, span, end, &mut None)?;
            self.active.pop();
            v
        } else if found {
            Expr::Str("unset".into(), span)
        } else {
            let location = self
                .lower
                .sharing
                .properties
                .declarations
                .get(name)
                .map(|(component, at)| {
                    format!(
                        " Its declaration in `{component}` on line {} is outside this branch.",
                        at.line
                    )
                })
                .unwrap_or_default();
            return err(
                "forma-unknown-token",
                format!("Declare `--{name}` on this element or an ancestor, or supply a fallback.{location}"),
                span,
            );
        };
        let text = |e| Expr::Template(vec![TemplatePart::Expr(e)], span);
        if self.as_text && !options.is_empty() && !matches!(value, Expr::Str(..)) {
            value = text(value);
        }
        for (subject, number) in options.into_iter().rev() {
            let var = "$value".to_owned();
            let mut some = Expr::Ident(var.clone(), span);
            if number {
                match constant_number(&value).filter(|_| !self.as_text) {
                    Some(plain) => value = plain,
                    None if self.as_text || !matches!(value, Expr::Match { .. }) => {
                        some = text(some);
                    }
                    None => {}
                }
            }
            value = Expr::Match {
                subject: Box::new(subject),
                var,
                some: Box::new(some),
                none: Box::new(value),
                span,
            };
        }
        Ok(value)
    }
}

/// A constant as the number it is, or `none` for `unset`.
fn constant_number(value: &Expr) -> Option<Expr> {
    match value {
        Expr::Number(..) | Expr::None(_) => Some(value.clone()),
        Expr::Str(s, span) if s == "unset" => Some(Expr::None(*span)),
        Expr::Str(s, span) => Some(Expr::Number(exact_num::css_f64(s)?, *span)),
        _ => None,
    }
}

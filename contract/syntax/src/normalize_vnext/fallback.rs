//! `resource x = first() as shape T else second()`: the answer of a second source until the first
//! one answers.
//!
//! It becomes two requests and a value, before any component is lifted, so a fixed component, a
//! route screen and the root behave alike and no host has code for it:
//!
//! ```text
//! resource x@first = first@optional() as shape T?
//! resource x@else = second() as shape T
//! derive x = x@first ?? x@else
//! ```
//!
//! `first@optional` is `first` with an optional reply, so `none` means that no answer has arrived.
//! It is a copy because other resources and sends can read `first` too. Only a declared `source`
//! can be copied, so `first` is one. `second` can also be a function of `app.ts`. `@` cannot
//! appear in an authored name.

use crate::ast::{
    Binding, Component, Expr, File, FnDecl, Placeholder, ResourceDecl, ShapeDecl, SourceDecl,
    TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

/// The declarations that decide whether a second source can stand in.
#[derive(Clone, Copy)]
pub(super) struct Declared<'a> {
    pub sources: &'a [SourceDecl],
    pub shapes: &'a [ShapeDecl],
    pub fns: &'a [FnDecl],
}

/// The resources of `c` that a second source stands in for, with the name of the request that
/// their status and `refresh` mean.
pub(super) fn requests(c: &Component, file: Declared<'_>) -> BTreeMap<String, String> {
    c.resources
        .iter()
        .filter(|r| stands_in(r, file))
        .map(|r| (r.name.clone(), format!("{}@first", r.name)))
        .collect()
}

/// Whether the second source of `r` can stand in, so that [`split`] takes `r` apart.
fn stands_in(r: &ResourceDecl, file: Declared<'_>) -> bool {
    r.each.is_none()
        && r.pages.is_none()
        && (r.placeholder.as_ref()).is_some_and(|p| asks(p, file))
        && (file.sources)
            .iter()
            .any(|s| s.name == r.source && plain(s) && same(&s.shape, &r.shape))
}

/// Whether [`crate::normalize_authored`] left `r` whole.
pub(crate) fn left_whole(r: &ResourceDecl, file: &File) -> bool {
    let declared = Declared {
        sources: &file.sources,
        shapes: &file.shapes,
        fns: &file.fns,
    };
    stands_in(r, declared)
}

/// The checks of a placeholder refuse `empty`, a shape, a `live` source and an argument that is
/// not a constant, so those stay as they are written.
fn asks(p: &Placeholder, file: Declared<'_>) -> bool {
    p.source != "empty"
        && !(p.args.iter().flat_map(Expr::walk)).any(|e| matches!(e, Expr::Ident(..)))
        && !file.shapes.iter().any(|s| s.name == p.source)
        && !file.fns.iter().any(|f| f.name == p.source)
        && !file.sources.iter().any(|s| s.name == p.source && !plain(s))
}

/// A picture has no optional form, and an open or repeated reply is no placeholder.
fn plain(s: &SourceDecl) -> bool {
    !matches!(&s.shape, TypeExpr::Named(name, _) if name == "Image")
        && !s.is_socket()
        && !(s.lines.iter()).any(|l| l.key == crate::SourceForm::Live.word())
}

/// Whether two types are written alike. A resource can write a type that its source does not
/// answer, which the types refuse.
fn same(a: &TypeExpr, b: &TypeExpr) -> bool {
    match (a, b) {
        (TypeExpr::Named(a, _), TypeExpr::Named(b, _)) => a == b,
        (TypeExpr::Option(a, _), TypeExpr::Option(b, _))
        | (TypeExpr::List(a, _), TypeExpr::List(b, _)) => same(a, b),
        (TypeExpr::BoundedList(a, n, _), TypeExpr::BoundedList(b, m, _)) => n == m && same(a, b),
        (TypeExpr::Enum(a, _), TypeExpr::Enum(b, _)) => a == b,
        (TypeExpr::Id(a, x, _), TypeExpr::Id(b, y, _)) => a == b && x == y,
        _ => false,
    }
}

/// Replace each resource of `requests` by its two requests and its value, once every use of its
/// status names the first request. Adds the sources to copy to `optional`.
pub(super) fn split(
    c: &mut Component,
    requests: &BTreeMap<String, String>,
    optional: &mut BTreeSet<String>,
) {
    let mut values = Vec::new();
    let mut resources = Vec::with_capacity(c.resources.len() + requests.len());
    for mut r in std::mem::take(&mut c.resources) {
        let Some(first) = requests.get(&r.name) else {
            resources.push(r);
            continue;
        };
        let Placeholder { source, args, span } = r.placeholder.take().expect("a second source");
        let other = ResourceDecl {
            name: format!("{}@else", r.name),
            source,
            args,
            identity: None,
            keep: false,
            tests_idle: false,
            span,
            ..r.clone()
        };
        let nullable = matches!(r.shape, TypeExpr::Option(..));
        let answer = Expr::Ident("@answer".into(), r.span);
        values.push(Binding {
            name: std::mem::replace(&mut r.name, first.clone()),
            expr: Expr::Match {
                subject: Box::new(Expr::Ident(first.clone(), r.span)),
                var: "@answer".into(),
                some: Box::new(if nullable {
                    Expr::Some(Box::new(answer), r.span)
                } else {
                    answer
                }),
                none: Box::new(Expr::Ident(other.name.clone(), r.span)),
                span: r.span,
            },
            span: r.span,
        });
        if !nullable {
            optional.insert(r.source.clone());
            r.source = copy_name(&r.source);
            r.shape = TypeExpr::Option(Box::new(r.shape), r.span);
        }
        resources.extend([r, other]);
    }
    c.resources = resources;
    c.derives.splice(0..0, values);
}

const COPY: &str = "@optional";

fn copy_name(source: &str) -> String {
    format!("{source}{COPY}")
}

/// The source that `source` is a copy of.
pub fn copied_source(source: &str) -> Option<&str> {
    source.strip_suffix(COPY)
}

/// The optional copy of `source`, or the source that it is a copy of.
pub fn other_copy(source: &str) -> String {
    copied_source(source).map_or_else(|| copy_name(source), Into::into)
}

/// Whether `source` is a copy that [`copy_sources`] declared.
pub fn is_source_copy(source: &str) -> bool {
    copied_source(source).is_some()
}

/// `message` with the names that its reader wrote, where it names a part of a split resource.
pub fn authored_message(mut message: String) -> String {
    for part in ["@first", "@else", COPY] {
        for end in ['`', ')'] {
            let named = format!("{part}{end}");
            if message.contains(&named) {
                message = message.replace(&named, end.encode_utf8(&mut [0; 4]));
            }
        }
    }
    message
}

/// Declare the copies that [`split`] asked for.
pub(super) fn copy_sources(sources: &mut Vec<SourceDecl>, optional: &BTreeSet<String>) {
    let copies: Vec<_> = sources
        .iter()
        .filter(|s| optional.contains(&s.name))
        .map(|s| SourceDecl {
            name: copy_name(&s.name),
            shape: TypeExpr::Option(Box::new(s.shape.clone()), s.shape.span()),
            ..s.clone()
        })
        .collect();
    for copy in copies {
        if !sources.iter().any(|s| s.name == copy.name) {
            sources.push(copy);
        }
    }
}

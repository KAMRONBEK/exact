//! The declarations of styles, each checked where it is written, whether or not an element
//! applies it. A computed value reads the style's parameters and file-level names.

use crate::{checks, Ref, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Attr, Expr, File, StyleDecl, EXACT_RM_RESOURCE};

/// Every refusal in the parameter types and computed rows of the styles of `file`.
pub(crate) fn check(file: &File, shapes: &Shapes) -> Vec<TypeError> {
    let mut refused = Vec::new();
    for style in &file.styles {
        let mut names = Vec::with_capacity(style.params.len() + 1);
        for (i, p) in style.params.iter().enumerate() {
            let ty = match p.ty.as_ref().map(|ty| shapes.resolve(ty)) {
                Some(Ok(ty)) => ty,
                Some(Err(e)) => {
                    refused.push(e);
                    Ty::Unknown
                }
                None => Ty::Unknown,
            };
            names.push((p.name.clone(), Ref::Local(i as u32), ty));
        }
        // An applied `@media` row holds its condition.
        if let Some((_, shape)) = shapes.media_viewport.as_deref() {
            let viewport = Ref::Resource(u32::MAX);
            names.push((
                EXACT_RM_RESOURCE.into(),
                viewport,
                Ty::Record(shape.clone()),
            ));
        }
        let mut scope = Scope::default();
        scope.push(names);
        let media: Vec<_> = style.unapplied_media().collect();
        for row in style.attrs.iter().chain(&media) {
            // A literal has no name to resolve, and lowering checks it against its row.
            if matches!(row.value, Expr::Number(..) | Expr::Str(..) | Expr::Bool(..))
                || element_form(row, shapes)
            {
                continue;
            }
            if let Err(e) = checks::style_value(&row.value, &scope, shapes) {
                refused.push(in_style(style, e));
            }
        }
    }
    refused
}

/// Whether the value has a form of its attribute instead of a computed value: a handler, also of
/// an event that a native view declares, names an action of the component, and the others write a
/// call or a style's name that only `checks::check_attr` and `checks::check_surface` read, on the
/// element.
fn element_form(row: &Attr, shapes: &Shapes) -> bool {
    crate::payload::is_handler(&row.name, &row.value)
        || (shapes.view_events.values()).any(|events| events.contains_key(&row.name))
        || matches!(
            row.name.as_str(),
            "-exact-rotor"
                | "class"
                | "dataTransfer"
                | "surface"
                | "swipeLeading"
                | "swipeTrailing"
        )
}

/// A name that only the applying component declares is unknown here, so say what a row reads.
/// A message with a colon after the name already says how to write the value.
fn in_style(style: &StyleDecl, mut e: TypeError) -> TypeError {
    let named = e.message.strip_prefix("unknown name `");
    if let Some((name, hint)) = named
        .and_then(|rest| rest.split_once('`'))
        .filter(|(_, hint)| !hint.starts_with(':'))
    {
        let (style, reads) = (&style.name, style.reads());
        e.message = format!("unknown name `{name}` in `style {style}`{reads}{hint}");
    }
    e
}

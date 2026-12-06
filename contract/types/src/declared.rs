//! A declared `source`'s parameters, which type the arguments a call passes
//! (LLP 1162.001). The table is the type checker's own: lowering refuses a
//! parameter that does not resolve, so a call's argument is read as the
//! parameter it fills only where each does.

use crate::{checks, Scope, Shapes, Ty};
use contract_syntax::{Expr, File};

/// Record each declared `source`'s parameter types, `None` where one does
/// not resolve.
pub(crate) fn record(file: &File, shapes: &mut Shapes) {
    for decl in &file.sources {
        let params = (decl.params.iter())
            .map(|p| p.ty.as_ref().and_then(|t| shapes.resolve(t).ok()))
            .collect();
        shapes.declared_sources.insert(decl.name.clone(), params);
    }
}

/// The type of declared `source`'s parameter `index` when it accepts `arg`,
/// whose inferred type is `t`: a member literal is its enum, and `none` or
/// `[]` its option or list. An argument it does not accept keeps its own
/// type, which lowering refuses as `type-source-declared`.
pub(crate) fn argument(
    arg: &Expr,
    index: usize,
    source: &str,
    t: &Ty,
    scope: &Scope,
    shapes: &Shapes,
) -> Option<Ty> {
    let declared = shapes.declared_sources.get(source)?.get(index)?.as_ref()?;
    checks::accepts_expr(declared, arg, t, scope, shapes).then(|| declared.clone())
}

//! Declared types on the arguments of a call, for values that cannot say theirs.
use super::{is_action, use_node, BTreeMap, Component, Expr, File, Node, Nodes, TypeExpr};

pub(super) fn ascribe_use_args(
    nodes: &mut [Node],
    file: &File,
    declarations: &BTreeMap<&str, &Component>,
) {
    Nodes::change_once(nodes, &mut |node| {
        if let Node::Use { name, args, .. } = node {
            if let Some(c) = declarations.get(name.as_str()) {
                ascribe_args(file, c, args);
            }
        }
    });
}

pub(super) fn ascribe_args(file: &File, c: &Component, args: &mut Vec<crate::Attr>) {
    use_node::fill_prop_defaults(file, c, args);
    for arg in args {
        let prop = c.props.iter().find(|p| p.name == arg.name);
        let Some(ty) = prop.and_then(|p| p.ty.as_ref()) else {
            continue;
        };
        let defaulted = file.prop_default(&c.name, &arg.name).is_some();
        let span = arg.value.span();
        let v = std::mem::replace(&mut arg.value, Expr::None(span));
        arg.value = ascribe_argument(v, ty, defaulted);
    }
}

/// `value` with the type of the input it is passed to, where it cannot say its own.
pub(crate) fn ascribe_argument(value: Expr, ty: &TypeExpr, defaulted: bool) -> Expr {
    let says = is_action(ty)
        || matches!(value, Expr::Typed(..))
        || !(defaulted || untyped_leaf(&value) || ty.contains_enum());
    match says {
        true => value,
        false => ascribe_input(value, ty, defaulted),
    }
}

/// Keep matching scalar literals visible to lowering.
pub(super) fn ascribe_input(value: Expr, ty: &TypeExpr, defaulted: bool) -> Expr {
    if defaulted && value.all_results(&mut |e| e.is_literal_of(ty)) {
        return value;
    }
    let span = value.span();
    Expr::Typed(Box::new(value), ty.clone(), span)
}

/// Whether `e` holds a `none` or a `[]` outside an [`Expr::Typed`]: a leaf
/// whose element type only a declaration can say.
pub(super) fn untyped_leaf(e: &Expr) -> bool {
    match e {
        Expr::None(_) => true,
        Expr::List(items, _) if items.is_empty() => true,
        Expr::Typed(..) | Expr::Arrow { .. } => false,
        _ => e.operands().any(untyped_leaf),
    }
}

//! `lower-border-no-style`: an element with a border width that no row of its own or of its
//! classes gives a style. CSS starts `border-style` at `none`, so no target draws the border or
//! leaves room for it (CSS Backgrounds 3 §3.2, §3.3). Only a width that is certainly more than
//! nothing is named.

use crate::control_roles::Rows;
use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{Expr, Node, StyleDecl};

pub(super) fn check(
    nodes: &[Node],
    styles: &[StyleDecl],
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    for node in repeats.walk(nodes) {
        if let Node::Element { tag, attrs, .. } = node {
            let rows = Rows::of(attrs, styles);
            let borders: Vec<_> = rows
                .all()
                .filter(|a| a.name.starts_with("border"))
                .collect();
            let styled = |name: &str| {
                !["-width", "-color", "-radius"]
                    .iter()
                    .any(|end| name.ends_with(end))
            };
            let width = borders
                .iter()
                .find(|a| a.name.ends_with("-width") && thick(&a.value));
            if let Some(width) = width.filter(|_| !borders.iter().any(|a| styled(&a.name))) {
                out.push(LowerError {
                    id: "lower-border-no-style",
                    message: format!(
                        "this `{tag}` has a `{}` and no `border-style`, so no border is drawn: as in CSS, `border-style` starts as `none`. Add `border-style=\"solid\"`",
                        width.name
                    ),
                    span: width.span,
                });
            }
        }
    }
}

fn thick(width: &Expr) -> bool {
    match width {
        Expr::Number(n, _) => *n > 0.0,
        Expr::Str(s, _) => s.starts_with(|c: char| ('1'..='9').contains(&c)),
        Expr::Ternary(_, a, b, _) => thick(a) || thick(b),
        _ => false,
    }
}

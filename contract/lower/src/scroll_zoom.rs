//! `-exact-max-zoom` on a `scroll`: its value, and the one box that it zooms.
use crate::{err, values::numeric_literal, LowerError};
use contract_syntax::{Attr, Expr, Node, Span};

const NAME: &str = "-exact-max-zoom";

/// The zoom places the child with a transform of its own.
const PLACED: [&str; 5] = ["transform", "translate", "rotate", "scale", "gesture"];

pub(crate) fn check(
    tag: &str,
    attrs: &[Attr],
    children: &[Node],
    span: Span,
) -> Result<Option<Span>, LowerError> {
    let mut state = None;
    for a in attrs {
        let valid = match a.name.as_str() {
            "zoomend" => true,
            "-exact-initial-zoom" => takes(&a.value, scale),
            "-exact-zoom-center-x" | "-exact-zoom-center-y" => {
                takes(&a.value, |v| (0.0..=1.0).contains(&v))
            }
            _ => continue,
        };
        if !valid {
            return err("lower-attr-value", format!("`{}` needs a number. Use a scale of at least 1 and centre coordinates between 0 and 1", a.name), a.span);
        }
        state.get_or_insert(a.span);
    }
    let Some(zoom) = attrs.iter().find(|a| a.name == NAME) else {
        if let Some(at) = state {
            return err(
                "lower-attr-tag",
                "To save or restore zoom, put `-exact-max-zoom=4` on the same `scroll`",
                at,
            );
        }
        return Ok(None);
    };
    if tag != "scroll" {
        let message = format!("`{NAME}` belongs on a `scroll`. Put a `scroll` with a height around this `{tag}` and write it there");
        return err("lower-attr-tag", message, zoom.span);
    }
    if !takes(&zoom.value, scale) {
        let message = format!("`{NAME}` takes a number of at least 1, without quotes: `{NAME}=4` lets the content grow to 4 times its size");
        return err("lower-attr-value", message, zoom.span);
    }
    if most(children) != 1 {
        let message = format!("`{NAME}` zooms one child. Put the photo alone in the `scroll`, or put everything that zooms in one `column`");
        return err("lower-scroll-zoom-child", message, span);
    }
    let mut placed = None;
    each(children, &mut |attrs| {
        placed = placed.or(attrs.iter().find(|a| PLACED.contains(&a.name.as_str())));
    });
    match placed {
        Some(a) => {
            let message = format!("`{NAME}` moves and scales this element, so `{}` cannot be on it. Put it on an element inside, or remove `{NAME}`", a.name);
            err("lower-scroll-zoom-child", message, a.span)
        }
        None => Ok(state),
    }
}

/// A computed number has its floor of 1 when the page runs.
fn scale(n: f64) -> bool {
    n.is_finite() && n >= 1.
}

fn takes(value: &Expr, valid: fn(f64) -> bool) -> bool {
    match value {
        Expr::Str(..) => false,
        Expr::Ternary(_, yes, no, _) => takes(yes, valid) && takes(no, valid),
        _ => numeric_literal(value).is_none_or(valid),
    }
}

/// The most elements that `nodes` can show at once. A loop can show several.
fn most(nodes: &[Node]) -> usize {
    let count = |node: &Node| match node {
        Node::Element { .. } => 1,
        Node::When {
            then, otherwise, ..
        } => most(then).max(most(otherwise)),
        Node::Match { some, none, .. } => most(&some.1).max(most(none)),
        _ => 2,
    };
    nodes.iter().map(count).sum()
}

fn each<'a>(nodes: &'a [Node], see: &mut impl FnMut(&'a [Attr])) {
    for node in nodes {
        match node {
            Node::Element { attrs, .. } => see(attrs),
            Node::When {
                then, otherwise, ..
            } => {
                each(then, see);
                each(otherwise, see);
            }
            Node::Match { some, none, .. } => {
                each(&some.1, see);
                each(none, see);
            }
            _ => {}
        }
    }
}

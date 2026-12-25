//! `lower-scroll-unbounded` (LLP 1017.000 P1c): a `scroll` is refused only
//! when nothing the compiler can read bounds its height. A computed value is
//! taken as a bound and left to the bake's measured `bake-scroll-unbounded`.

use crate::values::{flex_basis_bounds, flex_longhands, numeric_literal};
use crate::{components::component_inputs, err, LowerError};
use contract_syntax::{Attr, Component, Expr, Node, Span};
use exact_kernel_style::style::IntrinsicSize;
use exact_kernel_style::StyleId;

/// A native sheet is as tall as its content, up to the height of the screen. A `dialog` that holds
/// one `scroll` and nothing else becomes a flex column, so the `scroll` shrinks to fit the sheet.
/// A browser scrolls the dialog itself, and the web leaves these rows out.
pub(crate) fn sheet_column(
    tag: &str,
    attrs: &[Attr],
    children: &[Node],
    span: Span,
) -> Option<Vec<Attr>> {
    fn scrolls(nodes: &[Node]) -> bool {
        match nodes {
            [Node::Element { tag, .. }] => tag == "scroll",
            [Node::When {
                then, otherwise, ..
            }] => scrolls(then) && (otherwise.is_empty() || scrolls(otherwise)),
            _ => false,
        }
    }
    let laid_out = |a: &Attr| matches!(a.name.as_str(), "display" | "flex-direction");
    if tag != "dialog" || attrs.iter().any(laid_out) || !scrolls(children) {
        return None;
    }
    let mut attrs = attrs.to_vec();
    attrs.extend(
        [("display", "flex"), ("flex-direction", "column")].map(|(name, value)| Attr {
            name: name.into(),
            value: Expr::Str(value.into(), span),
            span,
            written: crate::IMPLIED,
        }),
    );
    Some(attrs)
}

pub(crate) fn max_height_bounds(a: &Attr) -> bool {
    a.name == "max-height"
        && !matches!(&a.value, Expr::Str(s, _) if s == "auto" || IntrinsicSize::parse(s).is_some())
}

/// The parents of a node: one, or for a component's `children` one at each place that
/// draws them. Bit `2 * bounded column + stacks` is set for each kind of parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Parents(u8);

impl Parents {
    /// The document's root stacks and is not bounded.
    pub(crate) const ROOT: Self = Self(1 << 1);
    const NONE: Self = Self(0);
    /// A box that a computed value sizes.
    const COMPUTED: Self = Self(1 << 2);

    fn each(self) -> impl Iterator<Item = (bool, bool)> {
        (0..4u8)
            .filter(move |kind| self.0 >> kind & 1 == 1)
            .map(|kind| (kind & 2 != 0, kind & 1 != 0))
    }

    fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The element itself as a parent, at each place where it is drawn.
    pub(crate) fn inside(self, tag: &str, fixed: &[(StyleId, &str)], attrs: &[Attr]) -> Self {
        let stacks = u8::from(stacks(tag, fixed, attrs));
        self.each().fold(Self::NONE, |all, (bounded, _)| {
            all.and(Self(
                1 << (2 * u8::from(bounded_column(tag, attrs, bounded)) + stacks),
            ))
        })
    }
}

impl crate::Lowerer<'_> {
    /// The parents that the shared component `name`, called under `call`, gives its `children`.
    pub(crate) fn fill_parents(
        &mut self,
        name: &str,
        call: Parents,
    ) -> Result<Parents, LowerError> {
        let key = (name.to_owned(), call);
        if let Some(&known) = self.components.fill_parents.get(&key) {
            return Ok(known);
        }
        let shared = self.components.defs.values();
        let Some(component) = shared.map(|def| def.component).find(|c| c.name == name) else {
            return Ok(Parents::NONE);
        };
        let mut found = Parents::NONE;
        let mut pending: Vec<_> = component.view.iter().map(|node| (node, call)).collect();
        while let Some((node, parents)) = pending.pop() {
            let inside = match node {
                Node::Children { .. } => {
                    found = found.and(parents);
                    continue;
                }
                // Such a body is shared only to keep the frame of a call with `key=`.
                Node::Element { attrs, .. } if sized_by_call(component, attrs) => Parents::COMPUTED,
                Node::Element { tag, attrs, .. } => {
                    let mut rows = self
                        .class_rows(attrs)?
                        .map_or_else(Vec::new, |(_, rows)| rows);
                    rows.extend(attrs.iter().cloned());
                    let fixed = crate::tags::tag(tag).map_or(&[][..], |tag| tag.fixed_styles);
                    parents.inside(tag, fixed, &rows)
                }
                Node::Use { name, children, .. } if !children.is_empty() => {
                    self.fill_parents(name, parents)?
                }
                _ => parents,
            };
            pending.extend(node.child_lists().flatten().map(|child| (child, inside)));
        }
        self.components.fill_parents.insert(key, found);
        Ok(found)
    }
}

/// Whether a row that [`Parents::inside`] reads takes its value from the call of `c`.
pub(crate) fn sized_by_call(c: &Component, attrs: &[Attr]) -> bool {
    const READ: &[&str] = &[
        "class",
        "style",
        "display",
        "flex",
        "flex-direction",
        "flex-shrink",
        "height",
        "max-height",
        "min-height",
    ];
    let from_call = |name: &str| {
        component_inputs(c).any(|p| p.name == name) || c.derives.iter().any(|d| d.name == name)
    };
    attrs.iter().any(|a| {
        READ.contains(&a.name.as_str())
            && (a.value.walk()).any(|e| matches!(e, Expr::Ident(name, _) if from_call(name)))
    })
}

/// Refuses a `scroll` that nothing bounds and that a parent stacks, so it
/// would grow with its content and never scroll.
pub(crate) fn check(attrs: &[Attr], parents: Parents, span: Span) -> Result<(), LowerError> {
    let clips_y = attrs
        .iter()
        .any(|a| a.name == "overflow-y" && matches!(&a.value, Expr::Str(v, _) if v == "hidden"));
    if clips_y
        || attrs
            .iter()
            .any(|a| a.name == "height" || max_height_bounds(a))
        || flex_bounds(attrs)
        || insets_bound(attrs, false)
        || aspect_bounds(attrs)
        || parents
            .each()
            .all(|(bounded, stacks)| !stacks || shrinking_scroll(attrs, bounded, true))
    {
        return Ok(());
    }
    err(
        "lower-scroll-unbounded",
        "`scroll` grows with its content here. Give it a height limit such as `max-height=400` or use `flex=1` in a bounded column",
        span,
    )
}

/// Whether a box lays its in-flow children out top to bottom, as far as its
/// literal `display` and `flex-direction` say. A flex row and a grid size
/// their items from the container (CSS Flexbox 1 §9.4 `stretch`, CSS Grid 1
/// §11.3), a `canvas` positions its own, and a computed `display` or
/// direction is the bake's.
pub(crate) fn stacks(tag: &str, fixed: &[(StyleId, &str)], attrs: &[Attr]) -> bool {
    if tag == "canvas" {
        return false;
    }
    let word = |name: &str, id, css: &str| match attrs.iter().rev().find(|a| a.name == name) {
        Some(Attr {
            value: Expr::Str(s, _),
            ..
        }) => Some(s.trim().to_ascii_lowercase()),
        Some(_) => None,
        None => Some(
            fixed
                .iter()
                .find(|(row, _)| *row == id)
                .map_or(css, |(_, v)| *v)
                .to_string(),
        ),
    };
    match word("display", StyleId::Display, "block").as_deref() {
        None | Some("grid" | "inline-grid") => false,
        Some("flex" | "inline-flex") => word("flex-direction", StyleId::FlexDirection, "row")
            .is_some_and(|d| d.starts_with("column")),
        Some(_) => true,
    }
}

/// Whether the flex grow and basis, from the `flex` shorthand and the
/// `flex-grow` and `flex-basis` longhands in the order written, bound the
/// box: a positive grow or a definite basis (`values::flex_basis_bounds`).
fn flex_bounds(attrs: &[Attr]) -> bool {
    let (mut grow, mut basis) = (Some(0.0), Some("auto".to_string()));
    for a in attrs {
        match a.name.as_str() {
            "flex" => {
                let parts = flex_longhands(&a.value);
                grow = parts.as_ref().map(|p| p.0);
                basis = parts.map(|p| p.2);
            }
            "flex-grow" => grow = numeric_literal(&a.value),
            "flex-basis" => {
                basis = match &a.value {
                    Expr::Str(s, _) => Some(s.clone()),
                    v => numeric_literal(v).map(|n| format!("{n}px")),
                }
            }
            _ => {}
        }
    }
    grow.is_none_or(|g| g > 0.0) || basis.is_none_or(|b| flex_basis_bounds(&b))
}

/// Opposing insets size an absolutely positioned box on that axis (CSS 2 §10.3.7 and §10.6.4).
pub(crate) fn insets_bound(attrs: &[Attr], include_inline: bool) -> bool {
    let has = |name: &str| attrs.iter().any(|a| a.name == name);
    let positioned = attrs.iter().rev().find(|a| a.name == "position").is_some_and(|a| {
        !matches!(&a.value, Expr::Str(s, _) if matches!(s.as_str(), "static" | "relative" | "sticky"))
    });
    positioned
        && (has("inset")
            || (has("top") || has("inset-block-start"))
                && (has("bottom") || has("inset-block-end"))
            || include_inline
                && (has("left") && has("right")
                    || has("inset-inline-start") && has("inset-inline-end")))
}

/// A width with an `aspect-ratio` gives the box its height (CSS Box Sizing 4
/// §5.1).
fn aspect_bounds(attrs: &[Attr]) -> bool {
    let set = |name: &str| {
        attrs.iter().rev().find(|a| a.name == name).is_some_and(
            |a| !matches!(&a.value, Expr::Str(s, _) if s.trim().eq_ignore_ascii_case("auto")),
        )
    };
    set("aspect-ratio") && set("width")
}

/// A shrinking flex item with a zero minimum fits a bounded flex column.
/// Its shrink is the `flex-shrink` longhand's, or else the `flex`
/// shorthand's (`flex="none"` does not shrink). A scroll container's
/// automatic minimum is zero (CSS Flexbox 1 §4.5), so for one (`scroller`)
/// an unwritten `min-height` is zero too.
pub(crate) fn shrinking_scroll(attrs: &[Attr], bounded_column: bool, scroller: bool) -> bool {
    let shrink = attrs
        .iter()
        .rev()
        .find(|a| a.name == "flex-shrink")
        .map(|a| numeric_literal(&a.value))
        .or_else(|| {
            let flex = attrs.iter().rev().find(|a| a.name == "flex")?;
            Some(flex_longhands(&flex.value).map(|(_, shrink, _)| shrink))
        });
    let min_height = attrs.iter().rev().find(|a| a.name == "min-height");
    bounded_column
        && min_height.map_or(scroller, |a| numeric_literal(&a.value) == Some(0.0))
        && shrink.is_none_or(|n| n.is_none_or(|n| n > 0.0))
}

pub(crate) fn bounded_column(tag: &str, attrs: &[Attr], inherited: bool) -> bool {
    let word = |name: &str| {
        attrs
            .iter()
            .rev()
            .find(|a| a.name == name)
            .and_then(|a| match &a.value {
                Expr::Str(s, _) => Some(s.as_str()),
                _ => None,
            })
    };
    let column = word("display").map_or(tag == "column" || tag == "button", |v| v == "flex")
        && word("flex-direction").map_or(tag == "column" || tag == "button", |v| {
            v.starts_with("column")
        });
    column
        && (attrs.iter().any(|a| {
            max_height_bounds(a)
                || a.name == "height" && !matches!(&a.value, Expr::Str(s, _) if s == "auto")
        }) || shrinking_scroll(attrs, inherited, tag == "scroll"))
}

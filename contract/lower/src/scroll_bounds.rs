//! `lower-scroll-unbounded` (LLP 1017.000 P1c): a `scroll` is refused only
//! when nothing the compiler can read bounds its height. A computed value is
//! taken as a bound and left to the bake's measured `bake-scroll-unbounded`.

use crate::values::{flex_basis_bounds, flex_longhands, numeric_literal};
use crate::{components::component_inputs, err, LowerError};
use contract_syntax::{Attr, Component, Expr, Node, Span};
use exact_kernel_style::style::IntrinsicSize;
use exact_kernel_style::StyleId;
use std::collections::BTreeMap;

/// A native sheet is as tall as its content, up to the height of the screen. A `dialog` that holds
/// one `scroll` and nothing else becomes a flex column, so the `scroll` shrinks to fit the sheet.
/// A browser scrolls the dialog itself, and the web leaves these rows out. `components` give the
/// view of a call that shares its body.
pub(crate) fn sheet_column(
    (tag, attrs): (&str, &[Attr]),
    children: &[Node],
    components: &[Component],
    span: Span,
) -> Option<Vec<Attr>> {
    fn scrolls(nodes: &[Node], components: &[Component]) -> bool {
        match nodes {
            [Node::Element { tag, .. }] => tag == "scroll",
            [Node::When {
                then, otherwise, ..
            }] => {
                scrolls(then, components)
                    && (otherwise.is_empty() || scrolls(otherwise, components))
            }
            [Node::Use { name, .. }] => (components.iter().find(|c| c.name == *name))
                .is_some_and(|c| scrolls(&c.view, components)),
            _ => false,
        }
    }
    let laid_out = |a: &Attr| matches!(a.name.as_str(), "display" | "flex-direction");
    if tag != "dialog" || attrs.iter().any(laid_out) || !scrolls(children, components) {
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

/// Whether an expression is the CSS keyword `word`.
pub(crate) fn is_keyword(value: &Expr, word: &str) -> bool {
    matches!(value, Expr::Str(s, _) if s.trim().eq_ignore_ascii_case(word))
}

/// Whether a `height` or `max-height` can stop a box from growing with its content.
/// A computed value is taken as a limit.
pub(crate) fn limits_height(value: &Expr) -> bool {
    !(is_keyword(value, "auto")
        || is_keyword(value, "none")
        || matches!(value, Expr::Str(s, _) if IntrinsicSize::parse(s).is_some()))
}

/// Whether the last row of `height` or of `max-height` limits a box.
pub(crate) fn has_height_limit<'a>(
    rows: impl DoubleEndedIterator<Item = &'a Attr> + Clone,
) -> bool {
    ["height", "max-height"].iter().any(|name| {
        let row = rows.clone().rfind(|a| a.name == *name);
        row.is_some_and(|a| limits_height(&a.value))
    })
}

/// Refuses a vertical virtualized list that nothing bounds. `max-height="none"` asks for a list
/// that scrolls with the page, which only the web does. A computed bound is left to the bake's
/// lint, which measures the layout.
pub(crate) fn check_collection(
    attrs: &[Attr],
    host: Option<&str>,
    span: Span,
) -> Result<(), LowerError> {
    if flex_bounds(attrs) || has_height_limit(attrs.iter()) {
        return Ok(());
    }
    let page =
        (attrs.iter().rfind(|a| a.name == "max-height")).filter(|a| is_keyword(&a.value, "none"));
    match (page, host.filter(|host| *host != "web")) {
        (Some(_), None) => Ok(()),
        (Some(row), Some(host)) => err(
            "lower-collection-unbounded",
            format!("`max-height=\"none\"` lets a virtualized list scroll with the page, which only the web does. On {}, the list scrolls itself. Give it a `height`, a `max-height` or `flex=1` in a bounded column", crate::control_roles::host_name(host)),
            row.span,
        ),
        (None, _) => err("lower-collection-unbounded", "a virtualized list needs height, max-height, or flex constraining its vertical scrollport", span),
    }
}

/// The parents of a node: one, or for a component's `children` one at each place that
/// draws them. Bits 0 to 3 encode `2 * bounded column + stacks`. Bit 4 is a
/// box that offers its height to one version at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Parents(u8);

impl Parents {
    /// The document's root stacks and is not bounded.
    pub(crate) const ROOT: Self = Self(1 << 1);
    const NONE: Self = Self(0);
    /// A box that a computed value sizes.
    const COMPUTED: Self = Self(1 << 2);
    const BOUNDED_COLUMN: Self = Self(1 << 3);
    const VERTICAL: Self = Self(1 << 4);

    fn each(self) -> impl Iterator<Item = (bool, bool)> {
        (0..5u8)
            .filter(move |kind| self.0 >> kind & 1 == 1)
            .map(|kind| (kind & 2 != 0, kind & 1 != 0 || kind == 4))
    }

    fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The element itself as a parent, at each place where it is drawn.
    pub(crate) fn inside(self, tag: &str, fixed: &[(StyleId, &str)], attrs: &[Attr]) -> Self {
        if vertical(attrs)
            && (self == Self::BOUNDED_COLUMN
                && flex_bounds(attrs)
                && shrinking_scroll(attrs, true, false)
                || attrs
                    .iter()
                    .rfind(|a| a.name == "height")
                    .is_some_and(|a| limits_height(&a.value)))
        {
            return Self::VERTICAL;
        }
        let stacks = u8::from(stacks(tag, fixed, attrs));
        self.each().fold(Self::NONE, |all, (bounded, _)| {
            all.and(Self(
                1 << (2 * u8::from(bounded_column(tag, attrs, bounded)) + stacks),
            ))
        })
    }

    fn allows_scroll(self, attrs: &[Attr]) -> bool {
        self.each()
            .all(|(bounded, stacks)| !stacks || shrinking_scroll(attrs, bounded, true))
    }

    fn sizes_scroll(self, attrs: &[Attr]) -> bool {
        // A keyed call can draw the same fill in several places. Its panel must
        // not hide an unbounded scroll in another placement.
        self.0 & Self::VERTICAL.0 != 0
            && Self(self.0 & !Self::VERTICAL.0).allows_scroll(attrs)
            && !attrs
                .iter()
                .any(|a| matches!(a.name.as_str(), "height" | "max-height"))
    }

    /// A scroll that is itself a version takes the space left for the message (LLP 1186.009).
    pub(crate) fn scroll_version(self, tag: &str, attrs: &[Attr], span: Span) -> Option<Vec<Attr>> {
        if tag != "scroll" || !self.sizes_scroll(attrs) {
            return None;
        }
        let mut attrs = attrs.to_vec();
        attrs.push(Attr {
            name: "height".into(),
            value: Expr::Str("100%".into(), span),
            span,
            written: crate::IMPLIED,
        });
        Some(attrs)
    }
}

pub(crate) fn vertical(attrs: &[Attr]) -> bool {
    attrs
        .iter()
        .rfind(|a| a.name == "-exact-view-that-fits")
        .is_some_and(|a| is_keyword(&a.value, "vertical"))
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
                Node::Element { tag, attrs, .. } => {
                    let mut rows = self
                        .class_rows(attrs)?
                        .map_or_else(Vec::new, |(_, rows)| rows);
                    rows.extend(attrs.iter().cloned());
                    let fixed = crate::tags::tag(tag).map_or(&[][..], |tag| tag.fixed_styles);
                    let inside = parents.inside(tag, fixed, &rows);
                    // A height prop preserves the distinction between a bounded column,
                    // a vertical panel and a block that only stacks its children.
                    if !matches!(inside, Parents::VERTICAL | Parents::BOUNDED_COLUMN)
                        && sized_by_call(component, attrs)
                    {
                        Parents::COMPUTED
                    } else {
                        inside
                    }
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
    (attrs.iter()).any(|a| READ.contains(&a.name.as_str()) && reads_call(c, &a.value))
}

fn reads_call(c: &Component, value: &Expr) -> bool {
    let from_call = |name: &str| {
        component_inputs(c).any(|p| p.name == name) || c.derives.iter().any(|d| d.name == name)
    };
    (value.walk()).any(|e| matches!(e, Expr::Ident(name, _) if from_call(name)))
}

/// Whether each `scroll` of `c` is bounded wherever `c` is called, by itself or by the boxes of
/// `c` around it. A flex row that a call sets decides it only there.
pub(crate) fn bounded_anywhere(c: &Component, styles: &BTreeMap<&str, &[Attr]>) -> bool {
    let from_call =
        |a: &Attr| (a.name == "class" || a.name.starts_with("flex")) && reads_call(c, &a.value);
    let mut pending: Vec<_> = c.view.iter().map(|node| (node, Parents::ROOT)).collect();
    while let Some((node, parents)) = pending.pop() {
        let mut inside = parents;
        if let Node::Element {
            tag,
            positional,
            attrs,
            span,
            ..
        } = node
        {
            let style = |name: &str| styles.get(name).copied();
            let Ok(class) = crate::class::rows(attrs, &style, &[]) else {
                return false;
            };
            let mut rows = class.map_or_else(Vec::new, |(_, rows)| rows);
            rows.extend(attrs.iter().cloned());
            let named =
                (positional.iter()).any(|word| contract_syntax::is_scroll_document(tag, word));
            let unbounded = tag == "scroll"
                && !parents.sizes_scroll(&rows)
                && check(&rows, named, parents, *span).is_err();
            if named || unbounded || rows.iter().any(from_call) {
                return false;
            }
            let fixed = crate::tags::tag(tag).map_or(&[][..], |tag| tag.fixed_styles);
            inside = parents.inside(tag, fixed, &rows);
        }
        pending.extend(
            node.child_lists()
                .into_iter()
                .flatten()
                .map(|child| (child, inside)),
        );
    }
    true
}

/// Refuses a `scroll` that nothing bounds and that a parent stacks, so it
/// would grow with its content and never scroll. `named` says that it has the word `document`.
pub(crate) fn check(
    attrs: &[Attr],
    named: bool,
    parents: Parents,
    span: Span,
) -> Result<(), LowerError> {
    let clips_y = attrs
        .iter()
        .any(|a| a.name == "overflow-y" && matches!(&a.value, Expr::Str(v, _) if v == "hidden"));
    if clips_y
        || has_height_limit(attrs.iter())
        || flex_bounds(attrs)
        || insets_bound(attrs, false)
        || aspect_bounds(attrs)
        || parents.allows_scroll(attrs)
    {
        return Ok(());
    }
    let page = named
        || (attrs.iter()).any(|a| a.name == "document" && !matches!(a.value, Expr::Bool(false, _)));
    let message = if page {
        "`scroll` grows with its content here. Give it the height of the window, `height=\"100dvh\"`, or use `flex=1` in a bounded column. On the web the page still grows with its content, and the window scrolls it"
    } else {
        "`scroll` grows with its content here. Give it a height limit such as `max-height=400` or use `flex=1` in a bounded column"
    };
    err("lower-scroll-unbounded", message, span)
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
/// box: a positive grow (it takes the container's free space) or a definite basis,
/// zero included (`flex="0 0 0px"` is an empty scrollport, as `height=0` is).
/// A computed value is left to the bake's lint.
pub(crate) fn flex_bounds(attrs: &[Attr]) -> bool {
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
        let row = attrs.iter().rev().find(|a| a.name == name);
        row.is_some_and(|a| !is_keyword(&a.value, "auto"))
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
        && (has_height_limit(attrs.iter()) || shrinking_scroll(attrs, inherited, tag == "scroll"))
}

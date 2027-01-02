//! What a box's literal overflow rows compute to, for the checks that ask
//! whether it scrolls (a glass group on a scroller, a route's scroller, a
//! scroll ancestor). CSS Overflow 3 §3.1 as the kernel's `style.rs` lays it
//! out: the last of `overflow`, `overflow-x` and `overflow-y` wins per axis,
//! and beside a scrolling axis, `visible` computes to `auto` and `clip`
//! computes to `hidden`.
use crate::scroll_bounds::{is_keyword, limits_height};
use crate::values::style_input;
use contract_syntax::{Attr, Expr};
use exact_kernel_style::NodeType;

/// One way the rows can come out: each axis's computed value, `None` where
/// a computed expression decides it.
type Case<'a> = (Option<&'a str>, Option<&'a str>);

/// Every way a box's overflow rows can compute: one case per combination of
/// the literal arms of a choice (`?:`, `match`, `let`), an arm's two axes
/// kept together.
pub(crate) struct Overflow<'a>(Vec<Case<'a>>);

/// A lone hidden axis can make its neighbour compute to auto. Only declared
/// scrolling on every branch requests a native scroll view.
pub(crate) fn record_scroll_box(
    sites: &mut crate::Sites,
    id: exact_plan::NodesId,
    tag: (&str, &crate::tags::Tag),
    attrs: &[Attr],
) {
    if requests_scroll(tag, attrs) {
        sites.scroll_boxes.push(id);
    }
}

/// A box whose tag adds only a role scrolls like a `column`. A `dialog`, a `label` and a
/// `details` keep their view, because hosts give those tags a behavior of their own.
fn requests_scroll((name, tag): (&str, &crate::tags::Tag), attrs: &[Attr]) -> bool {
    let plain = crate::warnings::BOXES.contains(&name)
        || matches!(name, "blockquote" | "fieldset" | "ul" | "ol" | "li");
    tag.node_type == NodeType::View && plain && declared_scroll(attrs, scrolls_by_default(attrs))
}

pub(crate) fn declared_scroll(attrs: &[Attr], popover: bool) -> bool {
    let scrolls = |value| matches!(value, Some("auto" | "scroll"));
    let default = if popover { "auto" } else { "visible" };
    (popover || attrs.iter().any(|a| a.name.starts_with("overflow")))
        && Overflow::declared(
            attrs,
            (default, default),
            ("visible", "visible"),
            style_input,
        )
        .into_iter()
        .all(|(x, y)| scrolls(x) || scrolls(y))
}

/// Whether a popover with no `overflow` can be shorter than its content. A browser scrolls every
/// such popover (HTML §15.3.4), and a box that scrolls keeps its ratio however tall its content is
/// (CSS Box Sizing 4 §5.1). One that takes its content's height needs no native scroll view.
fn scrolls_by_default(attrs: &[Attr]) -> bool {
    let last = |name: &str| {
        let attr = attrs.iter().rev().find(|a| a.name == name);
        attr.map(|a| style_input(&a.value))
    };
    let absent =
        |e: &Expr| matches!(e, Expr::None(_)) || is_keyword(e, "") || is_keyword(e, "unset");
    let limited = |name| last(name).is_some_and(|e| limits_height(e) && !absent(e));
    last("popover").is_some_and(always_present)
        && ["height", "max-height", "aspect-ratio"]
            .into_iter()
            .any(limited)
}

/// Whether no literal arm of a choice is `none`. Any other computed value may be `none`.
fn always_present(e: &Expr) -> bool {
    match e {
        Expr::Str(..) | Expr::Some(..) => true,
        Expr::Ternary(_, yes, no, _) => always_present(yes) && always_present(no),
        Expr::Match { some, none, .. } => always_present(some) && always_present(none),
        Expr::Let { body, .. } => always_present(body),
        _ => false,
    }
}

/// A literal `overflow`'s x and y values: `"hidden auto"` is x hidden and y
/// auto, one value is both axes'.
fn axes(text: &str) -> (&str, &str) {
    let v = exact_kernel_style::style::sides::values(text);
    let x = v.first().copied().unwrap_or(text);
    (x, v.get(1).copied().unwrap_or(x))
}

/// The literal values `e` can take, `None` for one that declares nothing
/// (an absent arm, `""`: the row's default); `None` overall when some value is
/// computed.
fn arms(e: &Expr) -> Option<Vec<Option<&str>>> {
    Some(match e {
        Expr::Str(s, _) => vec![(!s.trim().is_empty()).then_some(s.as_str())],
        Expr::None(_) => vec![None],
        Expr::Ternary(_, yes, no, _) => [arms(yes)?, arms(no)?].concat(),
        Expr::Match { some, none, .. } => [arms(some)?, arms(none)?].concat(),
        Expr::Let { body, .. } => arms(body)?,
        _ => return None,
    })
}

impl<'a> Overflow<'a> {
    /// `(x, y)` holds where no row declares a value, and `unset` where a row says `"unset"`.
    fn declared(
        attrs: impl IntoIterator<Item = &'a Attr>,
        (x, y): (&'a str, &'a str),
        unset: (&'a str, &'a str),
        input: impl Fn(&'a Expr) -> &'a Expr,
    ) -> Vec<Case<'a>> {
        let mut cases: Vec<Case<'a>> = vec![(Some(x), Some(y))];
        for a in attrs {
            let (to_x, to_y) = match a.name.as_str() {
                "overflow" => (true, true),
                "overflow-x" | "overflowX" => (true, false),
                "overflow-y" | "overflowY" => (false, true),
                _ => continue,
            };
            let Some(arms) = arms(input(&a.value)) else {
                for case in &mut cases {
                    if to_x {
                        case.0 = None;
                    }
                    if to_y {
                        case.1 = None;
                    }
                }
                continue;
            };
            let mut next = Vec::new();
            for case in &cases {
                for arm in &arms {
                    let (vx, vy) = match arm {
                        Some(v) if v.trim() == "unset" => unset,
                        Some(v) => axes(v),
                        None => (x, y),
                    };
                    let new = (
                        if to_x { Some(vx) } else { case.0 },
                        if to_y { Some(vy) } else { case.1 },
                    );
                    if !next.contains(&new) {
                        next.push(new);
                    }
                }
            }
            cases = next;
        }
        cases
    }

    pub(crate) fn of(attrs: impl IntoIterator<Item = &'a Attr>, y: &'a str) -> Self {
        let computed = |v: Option<&'a str>, other: Option<&str>| match (v, other) {
            (Some("visible"), Some(o)) if !matches!(o, "visible" | "clip") => Some("auto"),
            (Some("clip"), Some(o)) if !matches!(o, "visible" | "clip") => Some("hidden"),
            _ => v,
        };
        Overflow(
            // Only node selection inspects enum arguments. Admission keeps
            // a prop unresolved so it cannot imply a second scrolling axis.
            Self::declared(
                attrs,
                ("visible", y),
                ("visible", y),
                std::convert::identity,
            )
            .into_iter()
            .map(|(x, y)| (computed(x, y), computed(y, x)))
            .collect(),
        )
    }

    pub(crate) fn may_show_x(attrs: impl IntoIterator<Item = &'a Attr>, clamped: bool) -> bool {
        let default = if clamped { "hidden" } else { "visible" };
        Self::declared(attrs, (default, default), (default, default), style_input)
            .iter()
            .any(|case| matches!(case, (Some("visible"), Some("visible" | "clip"))))
    }

    /// Whether some case may scroll on either axis: a known axis that is
    /// neither `visible`, `clip` nor `hidden`, or a known non-`visible` axis beside a
    /// computed one (a `visible` there would compute to `auto`).
    pub(crate) fn may_scroll(&self) -> bool {
        let scrolls = |v: &str| !matches!(v, "visible" | "hidden" | "clip");
        self.0.iter().any(|case| match *case {
            (Some(x), Some(y)) => scrolls(x) || scrolls(y),
            (Some(k), None) | (None, Some(k)) => !matches!(k, "visible" | "clip"),
            (None, None) => false,
        })
    }

    /// Whether some case scrolls on either axis or has a computed axis.
    pub(crate) fn may_scroll_or_is_computed(&self) -> bool {
        let computed = |case: &Case| case.0.is_none() || case.1.is_none();
        self.may_scroll() || self.0.iter().any(computed)
    }

    /// Whether both axes are `visible` in every case.
    pub(crate) fn stays_visible(&self) -> bool {
        (self.0.iter()).all(|case| *case == (Some("visible"), Some("visible")))
    }

    /// Whether y scrolls in every case (`Some(true)`), in none
    /// (`Some(false)`), or the compiler cannot tell (`None`).
    pub(crate) fn scrolls_y(&self) -> Option<bool> {
        let each = self.0.iter().map(|case| match *case {
            (_, None) | (None, Some("visible")) => None,
            (_, Some(y)) => Some(!matches!(y, "visible" | "hidden" | "clip")),
        });
        let mut all = each.collect::<Option<Vec<bool>>>()?.into_iter();
        let first = all.next()?;
        all.all(|v| v == first).then_some(first)
    }

    /// Whether y may scroll: a known y that scrolls, or a computed y. A
    /// computed x beside a `visible` y is not counted: before the
    /// two-value split no x row made a scroll ancestor.
    pub(crate) fn may_scroll_y(&self) -> bool {
        self.0.iter().any(|case| {
            case.1
                .is_none_or(|y| !matches!(y, "visible" | "hidden" | "clip"))
        })
    }

    /// Whether every case keeps a vertical scroll port free of horizontal
    /// scrolling (`x` clipped and `y` scrolling).
    pub(crate) fn clipped_vertical(&self) -> bool {
        !self.0.is_empty()
            && self
                .0
                .iter()
                .all(|case| matches!(*case, (Some("hidden" | "clip"), Some("auto" | "scroll"))))
    }

    /// Whether every case scrolls along `x` and clips `y`.
    pub(crate) fn clipped_horizontal(&self) -> bool {
        !self.0.is_empty()
            && self
                .0
                .iter()
                .all(|case| matches!(*case, (Some("auto" | "scroll"), Some("hidden" | "clip"))))
    }
}

/// `-exact-scroll-clip-margin` widens the clip beside the one axis that a `scroll` moves along.
pub(crate) fn check_clip_margin(tag: &str, attrs: &[Attr]) -> Result<(), crate::LowerError> {
    const NAME: &str = "-exact-scroll-clip-margin";
    let Some(margin) = attrs.iter().find(|a| a.name == NAME) else {
        return Ok(());
    };
    let overflow = Overflow::of(attrs, "scroll");
    if tag != "scroll" || !overflow.clipped_horizontal() && !overflow.clipped_vertical() {
        return crate::err(
            "lower-attr-tag",
            format!("`{NAME}` goes on a `scroll` that moves along one axis. For a shelf of cards write `scroll overflow-x=\"scroll\" overflow-y=\"hidden\" {NAME}=8`"),
            margin.span,
        );
    }
    // A host may leave out what is more than 64 pixels past the edges of a scroller.
    let length = margin.value.numeric_literal();
    if !length.is_some_and(|n| (0. ..=64.).contains(&n)) {
        return crate::err(
            "lower-attr-value",
            format!("`{NAME}` takes a literal length from 0 to 64 pixels, such as 8"),
            margin.span,
        );
    }
    if let Some(corner) = attrs
        .iter()
        .find(|a| a.name.starts_with("border-") && a.name.ends_with("radius"))
    {
        return crate::err(
            "lower-attr-value",
            format!("`{}` cuts the content of a `scroll` at its round corners, so `{NAME}` cannot show what is past them. Put the corners on a box around the `scroll`", corner.name),
            corner.span,
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "overflow_tests.rs"]
mod tests;

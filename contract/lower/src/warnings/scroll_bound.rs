//! `lower-scroll-grows`: a scroller that fills a column which grows with its content. A
//! flex item's automatic minimum height is its content's height, and only a scroll
//! container's is zero (CSS Flexbox §4.5,
//! <https://www.w3.org/TR/css-flexbox-1/#min-size-auto>). So in `column height=400 >
//! column flex=1 > scroll flex=1`, the middle column is at least as tall as the
//! scroller's content, the scroller fills it, and nothing scrolls. `scroll flex=1`
//! directly in the bounded column scrolls; the wrapper is the footgun. A sheet
//! component whose root column has `flex=1` and no `min-height` can hide this wrapper.
//! Only what is certain is named. The scroller is a `scroll`, or a box with `overflow`
//! or `overflow-y` of `auto` or `scroll`, that grows (`flex` or `flex-grow` above zero)
//! and shrinks (`flex-shrink` above zero: one that cannot is content-tall whatever its
//! wrapper's minimum) from a basis that is not a length, with no height or maximum
//! that limits growth. Its wrappers are the unbroken run of flex columns that pass
//! their content's height up. An intrinsic height or maximum still lets them grow. They have
//! no fixed height or cap, `aspect-ratio`, `overflow`, `position` or `navigationKey` (a host
//! sizes a route). A wrapper with a zero minimum and a definite flex basis
//! contributes that basis when its parent sizes to content. A percentage basis
//! still measures content in an indefinite column (CSS Flexbox §9.2).
//! A wrapper that cannot shrink keeps its content height and ends the run. So does
//! one whose `min-height` is computed: whether its content's height passes through it
//! is unknown, and a wrapper above it would be named for a fix it may block. A wrapper
//! is named when its parent is a flex column and its minimum is content-based, and only
//! when the box above the run is proven to bound its height: a length `height` or
//! `max-height` (the viewport's units included), a percentage of a definite height, a
//! `top` and a `bottom` that are both lengths in a definite containing block, or a flex
//! item with a zero minimum in a bounded column. A route's containing block is its
//! host's, and is definite when the route is a sheet or its navigation root's height is
//! definite; a `navigationKey` alone bounds nothing. With no such box the page grows as
//! a whole, and `min-height=0` would change nothing. Whatever the walk cannot prove (a
//! computed value, an `auto`, a `class` it cannot see through) is silence.
//!
//! `lower-view-no-height`: a module's view with `flex=1` in a column which is certainly as
//! tall as its content. There is no free space to grow into, and a native view has no content
//! that layout can measure, so it is 0 high until its module reports a size. A `height` beside
//! `flex=1` changes nothing: its basis is a percentage, which is `content` here.

use super::width::{last, rows};
use super::BOXES;
use crate::overflow::Overflow;
use crate::repeats::Repeats;
use crate::scroll_bounds::{has_height_limit, is_keyword};
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node, Span, StyleDecl};
use exact_kernel_style::style::IntrinsicSize;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

/// One wrapper of the run: where it is, its tag, and whether it is named.
type Wrapper<'a> = (Span, &'a str, bool);

/// What the walk knows about the element whose children it visits.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Parent<'a> {
    /// It is certainly a flex column and not a scroll container.
    column: bool,
    /// Its height is certainly definite: a percentage of it resolves.
    definite: bool,
    /// Its height is certainly bounded: definite, or capped by a maximum.
    bounded: bool,
    /// It is certainly the containing block of its absolutely positioned
    /// children.
    positioned: bool,
    /// Inside a navigation root (the outermost box with a `navigationKey`),
    /// whether that root's height is definite.
    nav: Option<bool>,
    /// When it passes its content's height up: it and the run of wrappers
    /// above it that do too, outermost first. Empty otherwise.
    wrappers: Vec<Wrapper<'a>>,
    /// Whether the box above that run bounds its height.
    run_bounded: bool,
    /// Its children in flow have no height to fill: it is the window, which is a block, or a
    /// flex column that is certainly as tall as its content.
    unfilled: bool,
}

impl Parent<'_> {
    /// What the walk knows of nothing: a use, a slot, a class it cannot read.
    fn unknown() -> Self {
        Parent {
            column: false,
            definite: false,
            bounded: false,
            positioned: false,
            nav: None,
            wrappers: Vec::new(),
            run_bounded: false,
            unfilled: false,
        }
    }
}

/// `lower-scroll-grows` and `lower-view-no-height` over the whole view.
pub(super) fn scroll_grows(
    view: &[Node],
    styles: &[StyleDecl],
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let mut read = Read {
        repeats,
        under: BTreeMap::new(),
    };
    let mut seen = BTreeSet::new();
    // The view's roots sit in the window, whose height is definite and
    // which contains what is absolutely positioned at the root.
    let window = Parent {
        definite: true,
        bounded: true,
        positioned: true,
        unfilled: true,
        ..Parent::unknown()
    };
    walk(view, &window, styles, &mut read, &mut seen, out);
}

/// What was around each list that several places hold, and the wrappers that it was read in.
struct Read<'a> {
    repeats: &'a Repeats,
    under: BTreeMap<(*const Node, bool, Parent<'a>), BTreeSet<Wrapper<'a>>>,
}

impl<'a> Read<'a> {
    /// Whether `nodes` can say something new below `parent`. A scroller names each wrapper by
    /// itself, so wrappers that were all around the list before, in any run, add nothing.
    fn first(&mut self, nodes: &[Node], parent: &Parent<'a>) -> bool {
        if !self.repeats.hold(nodes) {
            return true;
        }
        let mut around = parent.clone();
        let mut wrappers = std::mem::take(&mut around.wrappers);
        let key = (nodes.as_ptr(), wrappers.is_empty(), around);
        if !parent.run_bounded {
            wrappers.clear();
        }
        match self.under.entry(key) {
            Entry::Vacant(new) => {
                new.insert(wrappers.into_iter().collect());
                true
            }
            Entry::Occupied(known) => {
                let known = known.into_mut();
                // Not `any`, which would leave out the wrappers after the first new one.
                let new = wrappers.into_iter().filter(|w| known.insert(*w)).count();
                new > 0
            }
        }
    }
}

fn walk<'a>(
    nodes: &'a [Node],
    parent: &Parent<'a>,
    styles: &[StyleDecl],
    read: &mut Read<'a>,
    seen: &mut BTreeSet<(u32, u32, u32, u32)>,
    out: &mut Vec<LowerError>,
) {
    if !read.first(nodes, parent) {
        return;
    }
    for node in nodes {
        match node {
            Node::Element {
                tag,
                attrs,
                children,
                span,
                ..
            } => {
                let Some(all) = rows(attrs, styles) else {
                    walk(children, &Parent::unknown(), styles, read, seen, out);
                    continue;
                };
                let scrolls = scroll_container(tag, &all);
                if scrolls == Some(true) && grows_unbounded(&all) && parent.run_bounded {
                    for &(wrapper, wrapper_tag, named) in &parent.wrappers {
                        if named {
                            flag((wrapper, wrapper_tag), (*span, tag), seen, out);
                        }
                    }
                }
                let flex = flex_of(&all);
                let min = min_height(&all);
                let content_min = min == Some(true);
                let least = last(&all, "min-height").map(|a| &a.value);
                let content_tall = |rows: &[&Attr]| {
                    parent.unfilled
                        && passes_content(rows)
                        && (content_min || matches!(least, Some(Expr::Number(n, _)) if *n == 0.0))
                };
                if crate::native::is_module_tag(tag) && fills(&all) {
                    let rest: Vec<_> = all.iter().copied().filter(|a| a.name != "height").collect();
                    if content_tall(&rest) {
                        no_height(*span, seen, out);
                    }
                }
                let column = scrolls == Some(false) && flex_column(tag, &all);
                let zero_min = min == Some(false) || scrolls == Some(true);
                // A route of a navigation root: iOS lays it out in its
                // controller's view (OwnersIOS.swift, `OwnerBlocks`), and the
                // web in the root. Its block is proven definite when it is a
                // sheet, or when the root's height is.
                let keyed = last(&all, "navigationKey").is_some();
                let route = match parent.nav {
                    Some(root) if keyed => {
                        Some(root || word(&all, "navigationPresentation") == Some(Some("modal")))
                    }
                    _ => None,
                };
                let definite = definite(&all, parent, &flex, zero_min, route);
                let bounded = definite || capped(&all, parent);
                let nav = match parent.nav {
                    None if keyed => Some(definite),
                    nav => nav,
                };
                let caps = min == Some(false) && flex.content != Some(true);
                let shrinks = flex.shrink.is_some_and(|s| s > 0.0);
                let (wrappers, run_bounded) =
                    if column && passes_content(&all) && !caps && shrinks && min.is_some() {
                        let mut run = parent.wrappers.clone();
                        let named = parent.column && content_min;
                        run.push((*span, tag.as_str(), named));
                        // A run's first wrapper is bounded only as a flex item:
                        // in a block it is as tall as its content.
                        let above = if parent.wrappers.is_empty() {
                            parent.column && parent.bounded
                        } else {
                            parent.run_bounded
                        };
                        (run, above)
                    } else {
                        (Vec::new(), false)
                    };
                let next = Parent {
                    column,
                    definite,
                    bounded,
                    positioned: positions(&all) || route.is_some(),
                    nav,
                    wrappers,
                    run_bounded,
                    unfilled: column && content_tall(&all),
                };
                walk(children, &next, styles, read, seen, out);
            }
            Node::Use { children, .. } => {
                walk(children, &Parent::unknown(), styles, read, seen, out)
            }
            node => {
                for list in node.child_lists() {
                    walk(list, parent, styles, read, seen, out);
                }
            }
        }
    }
}

/// A height or maximum as written.
#[derive(PartialEq)]
enum Size {
    Length,
    Percent,
    /// Unwritten, `auto`, `none`, computed, or a function.
    Other,
}

/// A length as written: a number is pixels; the viewport's units are
/// definite as pixels are.
fn size_of(value: &Expr) -> Size {
    match value {
        Expr::Number(..) => Size::Length,
        Expr::Str(v, _) => size_of_text(v),
        _ => Size::Other,
    }
}

fn size_of_text(text: &str) -> Size {
    const UNITS: [&str; 13] = [
        "px", "rem", "em", "vh", "dvh", "svh", "lvh", "vw", "dvw", "svw", "lvw", "vmin", "vmax",
    ];
    let v = text.trim();
    let number = |s: &str| s.trim().parse::<f64>().is_ok();
    if number(v) {
        Size::Length
    } else if v.strip_suffix('%').is_some_and(number) {
        Size::Percent
    } else if UNITS.iter().any(|u| v.strip_suffix(u).is_some_and(number)) {
        Size::Length
    } else {
        Size::Other
    }
}

fn size(rows: &[&Attr], name: &str) -> Size {
    last(rows, name).map_or(Size::Other, |a| size_of(&a.value))
}

/// Whether `top` and `bottom`, after `inset` and the longhands in the order
/// written, are both lengths: an absolutely positioned box is then as tall
/// as its containing block allows (CSS 2 §10.6.4). `auto`, or a value the
/// walk cannot read, is not.
fn vertical_insets(rows: &[&Attr]) -> bool {
    let (mut top, mut bottom) = (Size::Other, Size::Other);
    for a in rows {
        match a.name.as_str() {
            "top" | "inset-block-start" => top = size_of(&a.value),
            "bottom" | "inset-block-end" => bottom = size_of(&a.value),
            "inset" => {
                (top, bottom) = match &a.value {
                    Expr::Number(..) => (Size::Length, Size::Length),
                    Expr::Str(v, _) => {
                        let t: Vec<&str> = v.split_whitespace().collect();
                        match t.len() {
                            // `all`, `vertical horizontal`.
                            1 | 2 => (size_of_text(t[0]), size_of_text(t[0])),
                            // `top horizontal bottom`, `top right bottom left`.
                            3 | 4 => (size_of_text(t[0]), size_of_text(t[2])),
                            _ => (Size::Other, Size::Other),
                        }
                    }
                    _ => (Size::Other, Size::Other),
                }
            }
            _ => {}
        }
    }
    top != Size::Other && bottom != Size::Other
}

/// Whether the element's height is certainly definite. `zero_min` says its
/// minimum height is not its content's (written, or it scrolls). `route`
/// says the element is a route whose containing block the host gives
/// (`Some`), and whether that block is definite.
fn definite(
    rows: &[&Attr],
    parent: &Parent<'_>,
    flex: &Flex,
    zero_min: bool,
    route: Option<bool>,
) -> bool {
    let position = word(rows, "position");
    let positioned = matches!(position, Some(Some("absolute" | "fixed")));
    // An absolutely positioned box's containing block: a route's is its
    // host's; another's is its parent when the parent says it is one.
    let block = route.unwrap_or(parent.positioned && parent.definite);
    match size(rows, "height") {
        Size::Length => return true,
        Size::Percent => return route.unwrap_or(parent.definite),
        Size::Other => {}
    }
    (positioned && block && vertical_insets(rows))
        // A flex item's size after flexing in a bounded column, which a
        // zero minimum keeps within it (CSS Flexbox §9.8).
        || (route.is_none()
            && parent.column
            && parent.bounded
            && in_flow(rows)
            && zero_min
            && flex.shrink.is_some_and(|s| s > 0.0))
}

/// Whether a maximum caps the element's height.
fn capped(rows: &[&Attr], parent: &Parent<'_>) -> bool {
    match size(rows, "max-height") {
        Size::Length => true,
        Size::Percent => parent.definite,
        Size::Other => false,
    }
}

/// Whether the element is the containing block of its absolutely
/// positioned children by its own `position`.
fn positions(rows: &[&Attr]) -> bool {
    matches!(
        word(rows, "position"),
        Some(Some("relative" | "absolute" | "fixed" | "sticky"))
    )
}

/// The literal text of the last row named `name`: `Some(None)` when it is
/// not written, `None` when it is computed.
fn word<'a>(rows: &[&'a Attr], name: &str) -> Option<Option<&'a str>> {
    match last(rows, name) {
        None => Some(None),
        Some(Attr {
            value: Expr::Str(v, _),
            ..
        }) => Some(Some(v.trim())),
        Some(_) => None,
    }
}

/// Whether the element scrolls on y, or `None` if that is unknown.
fn scroll_container(tag: &str, rows: &[&Attr]) -> Option<bool> {
    let y = if tag == "scroll" { "scroll" } else { "visible" };
    Overflow::of(rows.iter().copied(), y).scrolls_y()
}

/// Whether the element is certainly a plain box laid out as a flex column.
fn flex_column(tag: &str, rows: &[&Attr]) -> bool {
    let (Some(display), Some(direction)) = (word(rows, "display"), word(rows, "flex-direction"))
    else {
        return false;
    };
    if !BOXES.contains(&tag) {
        return false;
    }
    let flex = match display {
        None => tag == "column",
        Some(d) => matches!(d, "flex" | "inline-flex"),
    };
    let column = match direction {
        None => tag == "column",
        Some(d) => d.starts_with("column"),
    };
    flex && column
}

/// Whether a wrapper's content height is certainly its own min-content
/// height: a box in flow whose last rows leave nothing that bounds it.
fn passes_content(rows: &[&Attr]) -> bool {
    let sets = |name: &str, initial: &str| {
        last(rows, name).is_some_and(|a| !is_keyword(&a.value, initial))
    };
    in_flow(rows)
        && !has_height_limit(rows.iter().copied())
        && !sets("aspect-ratio", "auto")
        && Overflow::of(rows.iter().copied(), "visible").stays_visible()
        && !["navigationKey", "popover"]
            .iter()
            .any(|name| last(rows, name).is_some())
}

/// Whether the last `position` certainly keeps the element in flow.
fn in_flow(rows: &[&Attr]) -> bool {
    matches!(
        word(rows, "position"),
        Some(None | Some("static" | "relative" | "sticky"))
    )
}

/// Automatic and intrinsic minima follow the wrapper's content.
/// A computed minimum leaves that dependency unknown.
fn min_height(rows: &[&Attr]) -> Option<bool> {
    match last(rows, "min-height") {
        None => Some(true),
        Some(Attr {
            value: Expr::Str(v, _),
            ..
        }) => Some(v.trim().eq_ignore_ascii_case("auto") || IntrinsicSize::parse(v).is_some()),
        Some(Attr {
            value: Expr::Number(..),
            ..
        }) => Some(false),
        Some(_) => None,
    }
}

/// Whether a scroller grows into its parent's free space from a basis that
/// is its content (`auto`, `content`, or a percentage of a height its parent
/// does not have), shrinks from it (a scroller that cannot is content-tall
/// whatever its wrapper's minimum), and has nothing else bounding its height.
fn grows_unbounded(rows: &[&Attr]) -> bool {
    let least = last(rows, "min-height").map(|a| &a.value);
    let bounded = !in_flow(rows)
        || has_height_limit(rows.iter().copied())
        || matches!(least, Some(Expr::Str(v, _)) if IntrinsicSize::parse(v).is_some());
    let flex = flex_of(rows);
    !bounded
        && flex.grow.is_some_and(|g| g > 0.0)
        && flex.shrink.is_some_and(|s| s > 0.0)
        && flex.content == Some(true)
}

/// A flex item's factors, each `None` when computed.
struct Flex {
    grow: Option<f64>,
    shrink: Option<f64>,
    /// Whether its basis is its content.
    content: Option<bool>,
}

/// A flex item's factors from its `flex`, `flex-grow`, `flex-shrink` and
/// `flex-basis`, in the order written.
fn flex_of(rows: &[&Attr]) -> Flex {
    let mut f = Flex {
        grow: Some(0.0),
        shrink: Some(1.0),
        content: Some(true),
    };
    for a in rows {
        match a.name.as_str() {
            "flex" => match crate::values::flex_longhands(&a.value) {
                Some((g, s, basis)) => {
                    f = Flex {
                        grow: Some(g),
                        shrink: Some(s),
                        content: Some(content_basis(&basis)),
                    }
                }
                None => {
                    f = Flex {
                        grow: None,
                        shrink: None,
                        content: None,
                    }
                }
            },
            "flex-grow" => f.grow = crate::values::numeric_literal(&a.value),
            "flex-shrink" => f.shrink = crate::values::numeric_literal(&a.value),
            "flex-basis" => {
                f.content = match &a.value {
                    Expr::Str(v, _) => Some(content_basis(v)),
                    _ => None,
                }
            }
            _ => {}
        }
    }
    f
}

/// Whether its last `flex` grows from a percentage, as `flex=1` does.
fn fills(rows: &[&Attr]) -> bool {
    last(rows, "flex")
        .and_then(|a| crate::values::flex_longhands(&a.value))
        .is_some_and(|(grow, _, basis)| grow > 0.0 && basis.trim().ends_with('%'))
}

/// A flex basis that resolves to the item's content in a parent of no
/// definite height (CSS Flexbox §9.2 3: a percentage there is `content`).
fn content_basis(basis: &str) -> bool {
    let basis = basis.trim().to_ascii_lowercase();
    matches!(basis.as_str(), "auto" | "content") || basis.ends_with('%')
}

fn no_height(span: Span, seen: &mut BTreeSet<(u32, u32, u32, u32)>, out: &mut Vec<LowerError>) {
    if seen.insert((span.source_id, span.line, span.col, span.end_col)) {
        out.push(LowerError {
            id: "lower-view-no-height",
            message: "this module's view grows in a parent that is as tall as its content, so there is no space to fill and nothing shows unless the module reports a size. Write a `height` in place of `flex`, or give each box around it a height, such as `height=\"100%\"`".into(),
            span,
        });
    }
}

fn flag(
    (wrapper, wrapper_tag): (Span, &str),
    (scroller, tag): (Span, &str),
    seen: &mut BTreeSet<(u32, u32, u32, u32)>,
    out: &mut Vec<LowerError>,
) {
    // A component used twice is inlined twice: one line for its source.
    if !seen.insert((
        wrapper.source_id,
        wrapper.line,
        wrapper.col,
        wrapper.end_col,
    )) {
        return;
    }
    let which = if scroller.source_id == wrapper.source_id {
        format!("the `{tag}` at line {}", scroller.line)
    } else {
        format!("the `{tag}`")
    };
    out.push(LowerError {
        id: "lower-scroll-grows",
        message: format!(
            "this `{wrapper_tag}` is at least as tall as its content, so {which} inside it is too and never scrolls: a flex item's minimum height is its content's unless it scrolls itself (CSS `min-height: auto`). Write `min-height=0` on this `{wrapper_tag}`"
        ),
        span: wrapper,
    });
}

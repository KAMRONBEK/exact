//! `lower-flex-on-block`: a flex or grid container's property written on a box that is
//! neither. `view` is `display: block`, as a bare `<div>` is, and CSS gives `align-items`,
//! `justify-content`, `flex-direction`, `gap` and the rest no meaning there (CSS Flexbox 1
//! §5, §8; CSS Grid 2 §7; CSS Box Alignment 3 §5), so the box lays its children out as
//! blocks and nothing says why: `view align-items="center"` leaves its children at the leading
//! edge. A `button` or `link` is a block too, as Chrome's `<button>`
//! lays out its content, so `button appearance="none" flex-direction="row"` stacks its
//! children. A button that may be the platform's own is not named (`bare`). Only the
//! certain case is named: the box's `display` is `block`, written or its tag's. A computed
//! `display`, a `class` the walk cannot see through, and `none` are left alone. Box
//! Alignment gives `align-content` and `justify-items` a meaning on a block container (the
//! children's default `justify-self`, which Chrome draws), so neither is named; nor are
//! `justify-content` and the gaps on a multi-column box, which lay out its columns (CSS
//! Multi-column 2, Box Alignment 3).
//!
//! `lower-button-stacks`: an icon and a label directly in such a button, with nothing said
//! about their layout. An HTML author expects them side by side. Contract's `text` is a block,
//! so the icon takes a line of its own. The native hosts lay an `svg` out as a block at the
//! left edge, and the web leaves it inline, where the button's `text-align` centres it. A `width`
//! on the icon is enough to make the button a box. iOS draws the tabs of a tab bar itself.
//!
//! `lower-align-self-on-block`: `align-self` on a child of such a block. It places a flex or grid
//! item, or a box that `position` takes out of the flow (CSS Box Alignment 3 §6.2).

use super::width::{from_style, last, rows, StyleIndex};
use crate::repeats::{Once, Repeats};
use crate::LowerError;
use contract_syntax::{Attr, Expr, Node, Span, StyleDecl};
use std::collections::{BTreeMap, BTreeSet};

/// The properties of a flex container, then a grid container's, then those
/// both share.
const FLEX: &[&str] = &["flex-direction", "flex-wrap"];
const GRID: &[&str] = &[
    "grid-template-columns",
    "grid-template-rows",
    "grid-auto-flow",
];
const BOTH: &[&str] = &[
    "align-items",
    "justify-content",
    "gap",
    "row-gap",
    "column-gap",
];

/// A button that is bare: either explicit `appearance="none"`, or styled with any CSS UI 4
/// appearance-disabling property (`fields::disables`, matching `buttons.rs`) when not explicitly
/// overridden with `appearance="auto"` (`LLP 1261.000`, `P11`).
fn bare(rows: &[&Attr]) -> bool {
    match last(rows, "appearance") {
        Some(Attr {
            value: Expr::Str(v, _),
            ..
        }) if v == "auto" => false,
        Some(Attr {
            value: Expr::Str(v, _),
            ..
        }) if v == "none" => true,
        _ => rows.iter().any(|a| {
            crate::tags::rows(a)
                .into_iter()
                .any(crate::fields::disables)
        }),
    }
}

fn auto_width(value: &str) -> bool {
    value
        .trim_matches(['\t', '\n', '\u{c}', '\r', ' '])
        .eq_ignore_ascii_case("auto")
        || exact_kernel_style::StyleValue::text_unsets(
            value,
            exact_kernel_style::StyleId::ColumnWidth,
        )
}

fn multicol(rows: &[&Attr]) -> bool {
    let (mut width, mut count) = (false, false);
    for row in rows {
        match row.name.as_str() {
            "columns" => {
                // The shorthand resets both halves; its projected count uses 0 for auto.
                // Values not known to be auto keep the multicol exemption.
                width = !matches!(crate::shorthands::component(&row.value, "columns", 0),
                    Ok(Expr::Str(v, _)) if auto_width(&v));
                count = !matches!(crate::shorthands::component(&row.value, "columns", 1),
                    Ok(Expr::Number(n, _)) if n == 0.0);
            }
            "column-width" => width = !matches!(&row.value, Expr::Str(v, _) if auto_width(v)),
            "column-count" => {
                count = !matches!(crate::shorthands::component(&row.value, "column-count", 0),
                    Ok(Expr::Number(n, _)) if n == 0.0);
            }
            _ => {}
        }
    }
    width || count
}

/// The tags that are a block box unless they say otherwise: the plain
/// boxes, `scroll`, and the pressables (`tags.rs`'s `button`).
fn block_tag(tag: &str) -> bool {
    super::BOXES.contains(&tag) && !matches!(tag, "row" | "column")
        || matches!(tag, "scroll" | "button" | "link")
}

/// `ios`: the warnings are for iOS alone.
pub(super) fn flex_on_block(
    view: &[Node],
    styles: &[StyleDecl],
    ios: bool,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let mut seen = BTreeSet::new();
    let mut once = Once::new(repeats);
    let mut aligned = Aligned::new();
    walk(
        view,
        styles,
        ios,
        None,
        &mut once,
        &mut seen,
        &mut aligned,
        out,
    );
    // A component can be a flex item in one use and a block's child in another.
    for (row, parent) in aligned.into_values() {
        out.extend(parent.and_then(|parent| align_self(row, parent)));
    }
}

/// Each written `align-self`, with the tag of the block that is around it in every use.
type Aligned<'a> = BTreeMap<(u32, u32, u32), (&'a Attr, Option<&'a str>)>;

/// `block` is the tag of the block box around `nodes`.
#[allow(clippy::too_many_arguments)]
fn walk<'a>(
    nodes: &'a [Node],
    styles: &'a [StyleDecl],
    ios: bool,
    block: Option<&'a str>,
    once: &mut Once<Option<&'a str>>,
    seen: &mut BTreeSet<(u32, u32, u32, u32)>,
    aligned: &mut Aligned<'a>,
    out: &mut Vec<LowerError>,
) {
    if !once.first(nodes, || block) {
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
                let mut inner = None;
                if let Some(all) = rows(attrs, styles) {
                    check(tag, &all, attrs, styles, *span, seen, out);
                    if let Some(row) = last(&all, "align-self").filter(|a| a.written) {
                        let at = (row.span.source_id, row.span.line, row.span.col);
                        let parent = block.filter(|_| in_flow(&all));
                        let (_, known) = aligned.entry(at).or_insert((row, parent));
                        *known = known.and(parent);
                    }
                    inner = block_display(tag, &all).map(|_| &**tag);
                    let own = !is(&all, "appearance", "auto") && !(ios && is(&all, "role", "tab"));
                    if tag == "button" && own && stacks(&all, children, styles) {
                        stacked(*span, seen, out);
                    }
                }
                walk(children, styles, ios, inner, once, seen, aligned, out);
            }
            node => {
                for list in node.child_lists() {
                    walk(list, styles, ios, block, once, seen, aligned, out);
                }
            }
        }
    }
}

/// The written `display` of a box that is certainly a block, or `None` in it for its tag's.
fn block_display<'a>(tag: &str, rows: &[&'a Attr]) -> Option<Option<&'a str>> {
    if !block_tag(tag) || tag == "button" && !bare(rows) {
        return None;
    }
    match last(rows, "display").map(|a| &a.value) {
        None => Some(None),
        Some(Expr::Str(v, _)) if v.trim() == "block" => Some(Some("block")),
        Some(_) => None,
    }
}

fn in_flow(rows: &[&Attr]) -> bool {
    match last(rows, "position").map(|a| &a.value) {
        None => true,
        Some(Expr::Str(v, _)) => matches!(v.trim(), "static" | "relative" | "sticky"),
        Some(_) => false,
    }
}

fn align_self(row: &Attr, parent: &str) -> Option<LowerError> {
    let Expr::Str(value, _) = &row.value else {
        return None;
    };
    let position = value.trim();
    let fix = match position.rsplit(' ').next().unwrap_or(position) {
        "auto" | "normal" | "stretch" => return None,
        "center" => "To center this box, write `margin-left=\"auto\" margin-right=\"auto\"`",
        "end" | "flex-end" | "self-end" => {
            "To put this box at the end, write `margin-left=\"auto\"`"
        }
        _ => "To make this box only as wide as its content, write `width=\"fit-content\"`",
    };
    Some(LowerError {
        id: "lower-align-self-on-block",
        message: format!("`align-self` does nothing here: the `{parent}` around this box is `display: block`, as in CSS, and `align-self` places a child of a `row`, a `column` or a grid only. {fix} in place of `align-self`"),
        span: row.span,
    })
}

fn check(
    tag: &str,
    rows: &[&Attr],
    attrs: &[Attr],
    styles: &[StyleDecl],
    span: Span,
    seen: &mut BTreeSet<(u32, u32, u32, u32)>,
    out: &mut Vec<LowerError>,
) {
    let Some(display) = block_display(tag, rows) else {
        return;
    };
    let columns = multicol(rows);
    let mut found: Vec<&Attr> = Vec::new();
    for a in rows.iter().filter(|a| a.written) {
        let name = a.name.as_str();
        let container = FLEX.contains(&name) || GRID.contains(&name) || BOTH.contains(&name);
        let multicol =
            columns && matches!(name, "gap" | "column-gap" | "row-gap" | "justify-content");
        if container && !multicol && !found.iter().any(|a| a.name == name) {
            found.push(a);
        }
    }
    if found.is_empty() || !seen.insert((span.source_id, span.line, span.col, span.end_col)) {
        return;
    }
    let named: Vec<&str> = found.iter().map(|a| a.name.as_str()).collect();
    let style = from_style(&found, attrs, span, &StyleIndex::Slice(styles));
    out.push(LowerError {
        id: "lower-flex-on-block",
        message: message(tag, display, &named) + &style,
        span,
    });
}

fn is(rows: &[&Attr], name: &str, value: &str) -> bool {
    last(rows, name).is_some_and(|a| matches!(&a.value, Expr::Str(v, _) if v == value))
}

/// Whether a block button holds just an icon and a label. Only literal children are read, and
/// an icon the author has placed is left alone.
fn stacks(button: &[&Attr], children: &[Node], styles: &[StyleDecl]) -> bool {
    let said = [
        "display",
        "text-align",
        "columns",
        "column-count",
        "column-width",
    ];
    if said.iter().any(|name| last(button, name).is_some()) {
        return false;
    }
    let (mut icon, mut label) = (false, false);
    for child in children {
        let Node::Element { tag, attrs, .. } = child else {
            return false;
        };
        let Some(own) = rows(attrs, styles) else {
            return false;
        };
        let placed = own.iter().any(|a| {
            matches!(&*a.name, "position" | "display" | "float")
                || a.name.starts_with("margin")
                || a.name.starts_with("inset")
        });
        // A picture as wide as the button has no edge to stand at.
        let sized = matches!(
            last(&own, "width").map(|a| &a.value),
            Some(Expr::Number(..))
        );
        match tag.as_str() {
            _ if placed => return false,
            "svg" | "image" if sized => icon = true,
            "text" => label = true,
            _ => return false,
        }
    }
    icon && label
}

fn stacked(span: Span, seen: &mut BTreeSet<(u32, u32, u32, u32)>, out: &mut Vec<LowerError>) {
    if !seen.insert((span.source_id, span.line, span.col, span.end_col)) {
        return;
    }
    out.push(LowerError {
        id: "lower-button-stacks",
        message: "this `button` stacks its children, so the icon is on a line of its own and not beside the text; the native hosts put it at the left edge. Write `display=\"flex\" align-items=\"center\" justify-content=\"center\" gap=8` on the `button` to put them side by side, and `flex-direction=\"column\"` as well to centre the icon over the text".into(),
        span,
    });
}

fn message(tag: &str, display: Option<&str>, named: &[&str]) -> String {
    let list: Vec<String> = named.iter().map(|n| format!("`{n}`")).collect();
    let (list, verb) = match list.split_last() {
        Some((last, [])) => (last.clone(), "does"),
        Some((last, rest)) => (format!("{} and {last}", rest.join(", ")), "do"),
        None => unreachable!(),
    };
    let grid = named.iter().all(|n| GRID.contains(n));
    let fix = if grid {
        "write `display=\"grid\"`".to_string()
    } else if display.is_none() && matches!(tag, "view" | "box") {
        format!("write `column` (children stacked) or `row` in place of `{tag}`, or `display=\"flex\"` (a row unless `flex-direction` says otherwise)")
    } else if tag == "button" {
        "write `display=\"flex\"` (a row unless `flex-direction` says otherwise), and `text-align=\"left\"` where its text should not be centred, as a button's is".to_string()
    } else {
        "write `display=\"flex\"` (a row unless `flex-direction` says otherwise) or `display=\"grid\"`".to_string()
    };
    let display = display.unwrap_or("block");
    format!("{list} {verb} nothing on this `{tag}`: it is `display: {display}`, as in CSS, and they lay out the children of a flex or grid container only; {fix}")
}

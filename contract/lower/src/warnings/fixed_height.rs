//! `lower-fixed-height` warns once for an app with buttons whose `height` is a plain number of
//! pixels around a title that grows with the reader's text size. A larger text size then cuts the
//! title. `min-height` keeps the size and lets the button grow. As with `lower-fixed-text`, a
//! height of any other form is a choice.

use super::{class_rows, style_leaves, LowerError};
use crate::repeats::{Once, Repeats};
use contract_syntax::{Attr, Expr, Node, Span, StyleDecl};
use contract_types::Checked;
use std::collections::BTreeMap;

/// A line of text needs more than this, so a lower button is hidden, as one for a key is. A line
/// of the largest text that iOS offers fits the upper end.
const HEIGHTS: std::ops::Range<f64> = 20.0..64.0;

/// A title of one or two characters stands for an icon, such as "×" or "+1".
const ICON: usize = 2;

pub(super) fn check(
    checked: &Checked<'_>,
    platform: Option<&str>,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    // Text keeps one size on the other hosts.
    if !matches!(platform, None | Some("web" | "ios" | "android")) {
        return;
    }
    let styles = &checked.file.styles;
    // A component or a class that shows twice has one place in the source.
    let mut heights = BTreeMap::new();
    let mut once = Once::new(repeats);
    let mut stack: Vec<(&Node, bool)> = (checked.expanded.root.view.iter())
        .map(|n| (n, true))
        .collect();
    while let Some((node, grows)) = stack.pop() {
        let mut grows = grows;
        if let Node::WithStyle { attrs, .. } = node {
            grows = grown(attrs, grows);
        }
        if let Node::Element {
            tag,
            attrs,
            children,
            ..
        } = node
        {
            if tag == "svg" {
                continue;
            }
            let rows = class_rows(attrs, styles);
            grows = grown(&rows, grows);
            if tag == "button" && titled(children, styles, grows, &mut Once::new(repeats)) {
                if let Some((height, at)) = fixed(&rows) {
                    heights.insert((at.source_id, at.line, at.col), (height, at));
                }
                continue;
            }
        }
        let lists = node.child_lists().filter(|list| once.first(list, || grows));
        stack.extend(lists.flatten().map(|n| (n, grows)));
    }
    // Calls that are shared can write equal heights at several places. The warning is then at each
    // of them, and the view is read again with the calls apart.
    let shared = checked.expanded.shared_calls();
    let standing = heights.values().map(|(_, at)| *at);
    let standing: Vec<_> = standing.filter(|at| shared.stands(*at)).collect();
    if !standing.is_empty() {
        out.extend(standing.into_iter().map(|span| LowerError {
            id: "lower-fixed-height",
            message: "The heights at this place count at each call".into(),
            span,
        }));
        return;
    }
    let Some(&(height, span)) = heights.values().next() else {
        return;
    };
    let what = match heights.len() {
        1 => format!("This button has `height={height}`, and its title grows"),
        n => format!("{n} buttons of this app have a plain `height`, first `height={height}` here, and their titles grow"),
    };
    out.push(LowerError {
        id: "lower-fixed-height",
        message: format!("{what} when a reader sets larger text in the system or the browser, so the height can then cut the words. Write `min-height={height}` instead: the button has this height at the usual text size and grows with its title. Where the height must stay, `height=\"{height}px\"` says so"),
        span,
    });
}

/// Whether text grows under these rows. A `font-size` of a plain number, or one in `px`, stays.
fn grown(rows: &[Attr], around: bool) -> bool {
    let size = |a: &&Attr| matches!(a.name.as_str(), "font-size" | "font");
    let Some(row) = rows.iter().rfind(size) else {
        return around;
    };
    style_leaves(row).into_iter().any(|leaf| match leaf {
        Expr::Str(size, _) => !size
            .trim()
            .strip_suffix("px")
            .is_some_and(|n| n.parse::<f64>().is_ok()),
        leaf => leaf.numeric_literal().is_none(),
    })
}

/// The plain `height` of a button that is wider than high. A square one shows an initial or a sign.
fn fixed(rows: &[Attr]) -> Option<(f64, Span)> {
    let row = |name| rows.iter().rfind(|a| a.name == name);
    let row_height = row("height")?;
    let height = row_height.value.numeric_literal()?;
    let width = row("width").and_then(|a| a.value.numeric_literal());
    (HEIGHTS.contains(&height) && width.is_none_or(|w| w > height))
        .then(|| (height, row_height.value.span()))
}

/// Whether the button shows words of a size that grows.
fn titled(children: &[Node], styles: &[StyleDecl], grows: bool, once: &mut Once<bool>) -> bool {
    // What was read before has no such words, or the search would have ended.
    once.first(children, || grows)
        && children.iter().any(|node| {
            let mut grows = grows;
            if let Node::Element {
                tag,
                positional,
                attrs,
                ..
            } = node
            {
                grows = grown(&class_rows(attrs, styles), grows);
                let words =
                    |e: &Expr| !matches!(e, Expr::Str(s, _) if s.trim().chars().count() <= ICON);
                if grows && crate::tags::paragraph(tag) && positional.iter().any(words) {
                    return true;
                }
            }
            (node.child_lists()).any(|list| titled(list, styles, grows, once))
        })
}

//! `lower-fixed-text` warns once for an app whose text sizes are mostly plain numbers. A plain
//! number keeps its size when a reader chooses larger text, and nothing on the screen says so.
//! A size of any other form is a choice, so an app with as many of those is quiet, and so is one
//! with fewer than [`FEW`] plain numbers.

use super::{style_leaves, LowerError};
use crate::repeats::{Once, Repeats};
use contract_syntax::{Attr, Node, Span};
use contract_types::Checked;
use std::collections::BTreeMap;

/// The plain sizes that an app can have for a badge, a clock and the like.
const FEW: usize = 10;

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
    // A component that shows twice has one place in the source.
    let mut sizes = BTreeMap::new();
    for style in &checked.file.styles {
        read(&style.attrs, &mut sizes);
    }
    let mut once = Once::new(repeats);
    let mut stack: Vec<&Node> = checked.expanded.root.view.iter().collect();
    while let Some(node) = stack.pop() {
        match node {
            // A size in a drawing counts in the units of its `viewBox`.
            Node::Element { tag, .. } if tag == "svg" => continue,
            Node::Element { attrs, .. } | Node::WithStyle { attrs, .. } => read(attrs, &mut sizes),
            _ => {}
        }
        let lists = node.child_lists().filter(|list| once.first(list, || ()));
        stack.extend(lists.flatten());
    }
    let plain: Vec<_> = sizes
        .values()
        .filter_map(|(n, at)| Some(((*n)?, *at)))
        .collect();
    let (count, all) = (plain.len(), sizes.len());
    // Calls that are shared can write equal sizes at several places. If these could earn the
    // warning, it is at each of them, and the view is read again with the calls apart.
    let shared = checked.expanded.shared_calls();
    let standing = sizes.values().map(|(_, at)| *at);
    let standing: Vec<_> = standing.filter(|at| shared.stands(*at)).collect();
    if !standing.is_empty() {
        let most = shared
            .alike(plain.iter().map(|(_, at)| *at).collect())
            .len();
        if most >= FEW && most > all - count {
            out.extend(standing.into_iter().map(|span| LowerError {
                id: "lower-fixed-text",
                message: "The sizes at this place count at each call".into(),
                span,
            }));
        }
        return;
    }
    let Some(&(size, span)) = plain.first().filter(|_| count >= FEW && 2 * count > all) else {
        return;
    };
    let rem = (size / 16. * 1e4).round() / 1e4;
    out.push(LowerError {
        id: "lower-fixed-text",
        message: format!("{count} of this app's {all} text sizes are plain numbers, first `font-size={size}` here, and such text keeps its size when a reader sets larger text in the system or the browser. Write `font-size=\"max({size}px, {rem}rem)\"` instead: it grows with that setting and is never smaller than {size}. Where text must keep its size, `font-size=\"{size}px\"` says so"),
        span,
    });
}

/// Each size among `attrs` by its place, with its number if it is a plain one.
fn read(attrs: &[Attr], sizes: &mut BTreeMap<(u32, u32, u32), (Option<f64>, Span)>) {
    let mut add = |at: Span, number: Option<f64>| {
        sizes.insert((at.source_id, at.line, at.col), (number, at));
    };
    for a in attrs {
        match a.name.as_str() {
            "font-size" => {
                for leaf in style_leaves(a) {
                    add(leaf.span(), leaf.numeric_literal());
                }
            }
            "font" => add(a.span, None),
            _ => {}
        }
    }
}

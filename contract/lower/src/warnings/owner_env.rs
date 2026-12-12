//! `lower-env-in-owner` warns when a route reads the window's
//! `env(safe-area-inset-*)`: under a navigation bar the window's top inset
//! clears the status bar a second time (LLP 1123 D9). It names the route's
//! own inset, the one owner name every host defines
//! (`exact_kernel::style::env::owner_name`).

use super::{computed, header_bar, route_untitled};
use crate::tags::{attr_valued, AttrTarget};
use crate::LowerError;
use contract_checking::Visit;
use contract_syntax::{media::base_attr, Attr, Expr, StyleDecl};
use exact_kernel::style::env::owner_text;
use std::collections::BTreeSet;

/// Warns once per literal row that reads the window's safe area in a route,
/// its classes' rows included. A dialog and a popover are the window's, so
/// `env()` is right inside one.
///
/// A header is exempt when the route is known to be pushed and its bar
/// replaces the header: UIKit applies none of the header's styles, and a host
/// that draws the header starts it at the window's top.
/// [`route_untitled::presented`] includes full-screen and unreadable
/// presentations, whose headers are checked as route content. A push inside a
/// sheet is not told apart from a push in the window, so a replaced header is
/// exempt there too, where the sheet's top inset is its own.
pub(super) fn env_in_owner(
    route: Visit<'_>,
    no_bar: bool,
    candidates: &[header_bar::RouteHeader<'_>],
    styles: &[StyleDecl],
    seen: &mut BTreeSet<(u32, u32, u32)>,
    out: &mut Vec<LowerError>,
) {
    let (_, _, attrs) = route.element().expect("a route element");
    let headers = if no_bar || computed(attrs, "navigationBar") || route_untitled::presented(attrs)
    {
        BTreeSet::new()
    } else {
        header_bar::projected_headers(candidates)
    };
    let exempt = |node: Visit<'_>| {
        headers.contains(&node.site())
            || node.element().is_some_and(|(tag, _, attrs)| {
                tag == "dialog"
                    || attrs
                        .iter()
                        .rev()
                        .find(|a| a.name == "popover")
                        .is_some_and(|a| !matches!(a.value, Expr::None(_)))
            })
    };
    let rows = route.subtree().walk_regions_with((), |node, _| {
        let descend = (!exempt(node)).then_some(());
        [descend, descend]
    });
    for (node, ()) in rows {
        let Some((_, _, attrs)) = node.element().filter(|_| !exempt(node)) else {
            continue;
        };
        let classes = attrs
            .iter()
            .filter(|a| a.name == "class")
            .filter_map(|a| match &a.value {
                Expr::Ident(name, _) => styles.iter().find(|s| &s.name == name),
                _ => None,
            });
        for row in attrs.iter().chain(classes.flat_map(|s| &s.attrs)) {
            warn(row, seen, out);
        }
    }
}

fn warn(row: &Attr, seen: &mut BTreeSet<(u32, u32, u32)>, out: &mut Vec<LowerError>) {
    let Expr::Str(value, _) = &row.value else {
        return;
    };
    let name = base_attr(&row.name);
    // Only a style's row is CSS: an `href` or a label that holds the text is not.
    let style = matches!(
        attr_valued(name, &row.value),
        Some(AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand)
    );
    if !style {
        return;
    }
    let Some(owned) = owner_text(value) else {
        return;
    };
    if !seen.insert((row.span.source_id, row.span.line, row.span.col)) {
        return;
    }
    out.push(LowerError {
        id: "lower-env-in-owner",
        message: format!(r#"`{name}="{value}"` reads the window's safe area inside a route. The route measures its own safe area from where its content starts (LLP 1123 D9). Under a navigation bar the window's top inset clears the status bar twice. Write `{name}="{owned}"` to use the route's inset"#),
        span: row.span,
    });
}

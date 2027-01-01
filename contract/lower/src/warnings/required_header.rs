//! `requires="navigation-bar"` keeps a `header` the one that iOS shows as its route's
//! navigation bar, by the rule of `exact_schema::bars::inspect_header`. A button that takes
//! its title from the system needs the same, for on the page it is empty. The compiler checks
//! it in the expanded view, whichever component holds the header, and the plan carries nothing.
//! What a condition decides while the app runs is refused, except the choice of the header.

use super::{after_metadata, computed, has, header_bar, literal, nested_header, routeless_header};
use crate::{
    grouped::REQUIRES, menus::BUTTON_ROLE, repeats::Repeats, routes::NavPlace, LowerError,
};
use contract_syntax::inline::routes::ROUTE_ENTRY_VAR;
use contract_syntax::{Attr, Expr, File, Node, Span, StyleDecl};
use std::collections::BTreeSet;

type Route<'a> = (&'a [Attr], &'a [Node]);

pub(super) fn refusals(view: &[Node], file: &File, repeats: &Repeats) -> Vec<LowerError> {
    let preferences = repeats.walk(view).any(
        |node| matches!(node, Node::Element { attrs, .. } if attrs.iter().any(bar_preference)),
    );
    let mut nodes = repeats.walk(view);
    if !preferences && !nodes.any(|node| asks(node, &file.styles).is_some()) {
        return Vec::new();
    }
    let mut check = Check {
        preferences,
        styles: &file.styles,
        routed: file.routes.is_some(),
        out: Vec::new(),
    };
    check.walk(
        view,
        &NavPlace::Outside,
        Spot::Root,
        Err("no route holds it"),
        Items::None,
        None,
    );
    // A component used twice is inlined twice: one refusal for its source.
    let mut seen = BTreeSet::new();
    let mut out = check.out;
    out.retain(|refused| seen.insert((refused.span, refused.message.clone())));
    out
}

/// What needs a header to be the bar.
#[derive(Clone, Copy, PartialEq)]
enum Asks {
    Requires,
    Role,
}

fn asks(node: &Node, styles: &[StyleDecl]) -> Option<Asks> {
    match node {
        Node::Element {
            tag,
            attrs,
            children,
            ..
        } if tag == "header" => {
            if literal(attrs, REQUIRES) == Some("navigation-bar") {
                return Some(Asks::Requires);
            }
            has_role(children, styles).then_some(Asks::Role)
        }
        _ => None,
    }
}

fn has_role(nodes: &[Node], styles: &[StyleDecl]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element { attrs, .. } => {
            super::width::rows(attrs, styles)
                .is_some_and(|rows| rows.iter().any(|a| a.name == BUTTON_ROLE))
                || has(attrs, BUTTON_ROLE)
        }
        node => node.child_lists().any(|list| has_role(list, styles)),
    })
}

/// Whether `outlet` made the loop of this name. Expansion can number the name.
fn outlet(var: &str) -> bool {
    var.split('#').next() == Some(ROUTE_ENTRY_VAR)
}

fn any(nodes: &[Node], test: &dyn Fn(&Node) -> bool) -> bool {
    (nodes.iter()).any(|node| test(node) || node.child_lists().any(|list| any(list, test)))
}

/// Where a node stands among the screens that `outlet` puts in for declared `routes`. Their
/// `navigationKey` is not written yet, so `NavPlace` does not see them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Spot {
    /// The app's view.
    Root,
    /// A child of the view's element, or of a tab panel in it, where iOS looks for screens.
    Child,
    /// The branches and roots of the screens.
    Screen,
    Deeper,
}

impl Spot {
    pub(super) fn element(self, root: bool, attrs: &[Attr]) -> Self {
        if root || self == Self::Child && literal(attrs, "role") == Some("tabpanel") {
            Self::Child
        } else {
            Self::Deeper
        }
    }

    pub(super) fn block(self, node: &Node, first_root: bool) -> Result<Self, &'static str> {
        let named = matches!(node, Node::Let { .. } | Node::WithStyle { .. });
        match (node, self) {
            (Node::Each { var, .. }, Self::Child | Self::Screen) if outlet(var) => Ok(Self::Screen),
            (Node::Each { var, .. }, _) if outlet(var) => {
                Err("a view around the `outlet` keeps iOS from finding its screens")
            }
            (_, Self::Root) if !(first_root && named) => Ok(Self::Deeper),
            _ => Ok(self),
        }
    }
}

fn bar_preference(a: &Attr) -> bool {
    matches!(a.name.as_str(), AXIS | PRIORITY)
        || a.name == "toolbarPlacement"
            && matches!(&a.value, Expr::Str(word, _) if matches!(word.as_str(), "pinned-trailing" | "overflow" | "editor" | "browser" | "center" | "menu" | "title" | "title-menu" | "customizable"))
}

const PRIORITY: &str = "-exact-visibility-priority";
const AXIS: &str = "-exact-bar-axis";

// The bar has one heading in each arm. Each must leave UIKit's inline title in place.
fn menu_title(children: &[Node], styles: &[StyleDecl], forced_inline: bool) -> bool {
    children.iter().any(|node| match node {
        Node::Let { body, .. } | Node::WithStyle { body, .. } | Node::Section { body, .. } => {
            menu_title(body, styles, forced_inline)
        }
        Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. } => node
            .child_lists()
            .all(|arm| menu_title(arm, styles, forced_inline)),
        Node::Element { tag, attrs, .. } if super::bar_heading(tag, attrs) => {
            let styled = super::styled_attrs(tag, attrs, styles);
            let attrs = styled.as_deref().unwrap_or(attrs);
            let level = attrs.iter().rev().find(|a| a.name == "aria-level");
            let inline = !super::title::large(node)
                && level.is_none_or(|a| matches!(a.value, Expr::Number(..) | Expr::Str(..)))
                && !computed(attrs, "text-align")
                && !matches!(literal(attrs, "text-align"), Some("start" | "left"));
            (forced_inline || inline)
                && literal(attrs, "display") != Some("none")
                && !has(attrs, "popover")
                && !has(attrs, "press")
        }
        _ => false,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Items {
    None,
    Header { center: bool },
    Bottom,
}

struct Check<'a> {
    preferences: bool,
    styles: &'a [StyleDecl],
    /// Whether the app declares `routes`, in any form. Without them the plan has no router,
    /// and a release build links no bar.
    routed: bool,
    out: Vec<LowerError>,
}

impl Check<'_> {
    fn items(
        &mut self,
        node: &Node,
        route: Result<Route<'_>, &'static str>,
        parent: Items,
        back: Option<&Attr>,
    ) -> Items {
        let Node::Element {
            tag,
            attrs,
            children,
            ..
        } = node
        else {
            return Items::None;
        };
        let header = self.routed
            && tag == "header"
            && bar(node, attrs, children, route, self.styles).is_ok();
        let center = matches!(
            literal(attrs, "toolbarPlacement"),
            Some("editor" | "browser")
        );
        let in_header = matches!(parent, Items::Header { .. });
        for attr in attrs.iter().filter(|a| bar_preference(a)) {
            let name = &attr.name;
            let placement = name == "toolbarPlacement";
            if placement && literal(attrs, name) == Some("title-menu") {
                if !in_header || !header_bar::action(node, self.styles) {
                    self.out.push(LowerError {
                        id: "lower-route-bar",
                        message: r#"Use toolbarPlacement="title-menu" on a button with press in the route's first native header. Elsewhere use a button that opens a menu."#.into(),
                        span: attr.span,
                    });
                }
                continue;
            }
            if placement && literal(attrs, name) == Some("customizable") {
                let fix = if !header {
                    "needs the route's first native header. Move it there or remove the placement."
                } else if literal(attrs, "id").is_none_or(|s| s.trim().is_empty()) {
                    "needs a stable literal id on the header. Use the same id across documents."
                } else if !header_bar::customizable(children, self.styles, back) {
                    "needs direct action buttons with distinct, nonempty literal ids. Include at least one button other than navigationBack, pinned and overflow actions."
                } else {
                    continue;
                };
                self.out.push(LowerError {
                    id: "lower-route-bar",
                    message: format!(r#"toolbarPlacement="customizable" {fix}"#),
                    span: attr.span,
                });
                continue;
            }
            if placement && center {
                if !header {
                    self.out.push(LowerError {
                        id: "lower-route-bar",
                        message: r#"Use toolbarPlacement="editor" or toolbarPlacement="browser" on the route's first native header. Remove it elsewhere."#.into(),
                        span: attr.span,
                    });
                }
                continue;
            }
            if placement
                && literal(attrs, name) == Some("center")
                && parent != (Items::Header { center: true })
            {
                self.out.push(LowerError {
                    id: "lower-route-bar",
                    message: r#"Put the button directly in the route's first native header with toolbarPlacement="editor" or toolbarPlacement="browser", or remove toolbarPlacement="center"."#.into(),
                    span: attr.span,
                });
                continue;
            }
            if placement && literal(attrs, "toolbarPlacement") == Some("menu") {
                let styled = super::styled_attrs(tag, attrs, self.styles);
                let attrs = styled.as_deref().unwrap_or(attrs);
                if !in_header || tag != "row"
                    || literal(attrs, "role") != Some("group")
                    || !literal(attrs, "aria-label").is_some_and(|s| !s.trim().is_empty())
                    || ["display","flex-direction"].iter().any(|name| computed(attrs,name))
                    || literal(attrs,"display").is_some_and(|v|v!="flex")
                    || literal(attrs,"flex-direction").is_some_and(|v|v!="row")
                    || !header_bar::group(node, self.styles)
                    || children.is_empty()
                    || !children.iter().all(|child| matches!(child, Node::Element { tag, attrs, .. }
                        if tag == "button" && !has(attrs, "toolbarPlacement") && header_bar::action(child, self.styles)))
                {
                    self.out.push(LowerError {
                        id: "lower-route-bar",
                        message: r#"Use toolbarPlacement="menu" on a row role="group" with a nonempty aria-label and action buttons in the route's first native header. Elsewhere use a button that opens a menu."#.into(),
                        span: attr.span,
                    });
                }
                continue;
            }
            if placement && literal(attrs, name) == Some("title") {
                if !in_header {
                    self.out.push(LowerError {
                        id: "lower-route-bar",
                        message: r#"Use toolbarPlacement="title" as the only heading in the route's first native header, or put the input in the page without toolbarPlacement."#.into(),
                        span: attr.span,
                    });
                }
                continue;
            }
            if parent == Items::None
                || placement && !in_header
                || !header_bar::action(node, self.styles)
            {
                self.out.push(LowerError {
                    id: "lower-route-bar",
                    message: if placement {
                        "Use `toolbarPlacement` for centered, pinned or overflow actions only in the route's first native header. Elsewhere use a button that opens a menu.".into()
                    } else { format!("Use `{name}` on an action in the route's first native header or directly in its last `role=\"toolbar\"` row with `toolbarPlacement=\"bottom\"`. Remove it elsewhere.") },
                    span: attr.span,
                });
            }
        }
        if header {
            if header_bar::title_conflict(node, self.styles) {
                self.out.push(LowerError {
                    id: "lower-route-bar",
                    message: r#"The input with toolbarPlacement="title" and the row with role="tablist" both need the navigation title. Move the tab list below the header."#.into(),
                    span: node.span(),
                });
            }
            if any(children, &|node| {
                matches!(node, Node::Element { attrs, .. }
                if literal(attrs, "toolbarPlacement") == Some("title-menu"))
            }) && (!menu_title(children, self.styles, center)
                || any(children, &|node| {
                    matches!(node, Node::Element { attrs, .. }
                    if literal(attrs, "role") == Some("tablist"))
                }))
            {
                self.out.push(LowerError {
                    id: "lower-route-bar",
                    message: r#"For toolbarPlacement="title-menu", use a centered h2 or a title input in every branch and move any tab list below the header. An expanded h1 has no menu. Headers with toolbarPlacement="editor" or "browser" keep the title inline alongside center actions."#.into(),
                    span: node.span(),
                });
            }
            return Items::Header { center };
        }
        if self.routed
            && literal(attrs, "role") == Some("toolbar")
            && literal(attrs, "toolbarPlacement") == Some("bottom")
            && route.is_ok_and(|(_, screen)| last(screen).is_some_and(|n| std::ptr::eq(n, node)))
            && !suppressed(attrs, self.styles)
            && header_bar::toolbar_items(children, self.styles)
        {
            return Items::Bottom;
        }
        if in_header && header_bar::group(node, self.styles) {
            return Items::Header { center: false };
        }
        Items::None
    }

    /// `route` is the route around `nodes`, or why there is none.
    fn walk<'n>(
        &mut self,
        nodes: &'n [Node],
        place: &NavPlace,
        spot: Spot,
        route: Result<Route<'n>, &'static str>,
        items: Items,
        back: Option<&'n Attr>,
    ) {
        for (index, node) in nodes.iter().enumerate() {
            let first_root = spot == Spot::Root && index == 0;
            let Node::Element {
                tag,
                attrs,
                children,
                span,
                ..
            } = node
            else {
                let (spot, route) = match spot.block(node, first_root) {
                    Ok(next) => (next, route),
                    Err(why) => (Spot::Deeper, Err(why)),
                };
                for list in node.child_lists() {
                    self.walk(list, place, spot, route, items, back);
                }
                continue;
            };
            if let Some(asks) = asks(node, self.styles) {
                let route = if self.routed {
                    route
                } else {
                    Err("the app declares no `routes`")
                };
                if let Err((span, why)) = bar(node, attrs, children, route, self.styles) {
                    self.out.push(LowerError {
                        id: "lower-route-bar",
                        message: match asks {
                            Asks::Requires => format!(
                                "This `header` requires `navigation-bar`, but {why}. Change that or remove `requires`."
                            ),
                            Asks::Role => format!(
                                "`{BUTTON_ROLE}` needs this `header` to be the navigation bar, but {why}. Change that, or give the button a title and remove the role."
                            ),
                        },
                        span,
                    });
                }
            }
            // A place that is refused names itself elsewhere.
            let Ok(next) = place.enter(first_root, tag, attrs, children, *span) else {
                continue;
            };
            let inside = if spot == Spot::Screen || place.is_route(attrs) {
                Ok((attrs.as_slice(), children.as_slice()))
            } else {
                route
            };
            let back = attrs
                .iter()
                .rev()
                .find(|a| a.name == "navigationBack")
                .or(back);
            let spot = spot.element(first_root, attrs);
            let items = if self.preferences {
                self.items(node, route, items, back)
            } else {
                Items::None
            };
            self.walk(children, &next, spot, inside, items, back);
        }
    }
}

fn bar(
    header: &Node,
    attrs: &[Attr],
    children: &[Node],
    route: Result<Route<'_>, &'static str>,
    styles: &[StyleDecl],
) -> Result<(), (Span, String)> {
    let refuse = |why: &str| Err((header.span(), why.to_owned()));
    let (route, screen) = match route {
        Ok(route) => route,
        Err(why) => return refuse(why),
    };
    if literal(route, "navigationBar") == Some("none") {
        return refuse("its route has `navigationBar=\"none\"`");
    }
    if computed(route, "navigationBar") {
        return refuse("its route decides `navigationBar` while the app runs");
    }
    if !opens(screen, header) {
        let Some(first) = first(screen) else {
            return refuse("it is not its route's first child");
        };
        let what = match first {
            Node::Element { tag, .. } => format!("`{tag}`"),
            _ => "a condition or a loop".into(),
        };
        let at = |node: &Node| std::ptr::eq(node, header);
        let place = if any(std::slice::from_ref(first), &at) {
            "is around it"
        } else {
            "comes before it"
        };
        return Err((
            first.span(),
            format!("{what} {place}, and only a route's first child becomes the bar"),
        ));
    }
    if suppressed(attrs, styles) {
        return refuse("it can be hidden, or it draws itself with `appearance`");
    }
    if let Some(span) = header_bar::page_select(children, styles) {
        return Err((
            span,
            "a select with `optgroup` or `multiple` belongs below the header".into(),
        ));
    }
    match routeless_header::headings(children, styles) {
        Some(1) => Ok(()),
        Some(0) if header_bar::untitled(header, styles) => Ok(()),
        Some(0) => refuse("it has no `text role=\"heading\"`, and not all of it is a bar item"),
        Some(count) => refuse(&format!("it has {count} headings, and a bar takes one")),
        None => refuse("a condition decides how many headings it has"),
    }
}

/// The first node that a screen draws, inside blocks such as `let` that only name something.
fn first(nodes: &[Node]) -> Option<&Node> {
    match after_metadata(nodes).first()? {
        Node::Let { body, .. } | Node::WithStyle { body, .. } | Node::Section { body, .. } => {
            first(body)
        }
        node => Some(node),
    }
}

/// Whether the route starts with `header`, or with a choice that can start with it.
fn opens(nodes: &[Node], header: &Node) -> bool {
    match first(nodes) {
        None => false,
        Some(node) if std::ptr::eq(node, header) => true,
        Some(Node::Element { .. } | Node::Each { .. }) => false,
        Some(choice) => choice.child_lists().any(|list| opens(list, header)),
    }
}

fn suppressed(attrs: &[Attr], styles: &[StyleDecl]) -> bool {
    let classed = super::width::rows(attrs, styles).is_some_and(|rows| {
        ["display", "appearance"]
            .iter()
            .any(|name| routeless_header::none_or_computed(&rows, name))
    });
    classed || nested_header::no_bar(attrs) || has(attrs, "popover")
}

fn last(nodes: &[Node]) -> Option<&Node> {
    match nodes.last()? {
        Node::Let { body, .. } | Node::WithStyle { body, .. } | Node::Section { body, .. } => {
            last(body)
        }
        node => Some(node),
    }
}

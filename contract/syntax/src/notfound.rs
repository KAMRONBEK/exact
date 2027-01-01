//! @ref LLP 1116.009 D2 — the `notfound` route and screen the compiler writes
//! for an app that declares none.
//!
//! A location no route matches then keeps its URL: the router value is valid
//! (the not-found entry is a stack entry like any other), and the screen the
//! app draws for that entry is "Page not found" with a way to the first
//! screen. Both the route and the screen are ordinary Contract, written here
//! as an author would, so the runner, the web JS target and the semantics
//! need to know nothing of them.
//!
//! Where the screen goes is the app's own structure: the `for` over a stack
//! that draws a route per entry. Its body is wrapped, `if entry.name ==
//! "notfound"` the screen, `else` what the author wrote, so an app whose route
//! element stands outside any `if` (a blank screen for an entry no branch
//! names) and one whose every route is in an `if` are served alike, and a
//! tab's stack as the root's.

use crate::ast::*;
use crate::inline::{rename_nodes, routes::ROUTE_ENTRY_VAR};
use crate::{Span, VisitSpans};
use std::collections::{BTreeMap, BTreeSet};

/// Whether the compiler writes the `notfound` route and its screen for this
/// app: it declares `routes` with no `notfound` line, and its view opens on a
/// navigation root (the first node, an element with a `navigationKey`, which
/// every host finds the routes under) that draws a route per stack entry (an
/// `for` over a stack, `for e in stack(nav)` or `t.stack`). An app that
/// writes `notfound` draws its own, and one with no navigation root has no
/// screen to draw one in. The first tab's root route has no parameter, so the
/// way to it is a location ([`root_pattern`]).
pub fn implicit_notfound(file: &File) -> bool {
    let Some(routes) = &file.routes else {
        return false;
    };
    !routes.rows.iter().any(|r| r.notfound)
        && root_pattern(routes).is_some_and(|p| !p.contains(':'))
        && matches!(
            file.components.first().and_then(|c| c.view.first()),
            Some(Node::Element { attrs, children, .. })
                if attrs.iter().any(|a| a.name == "navigationKey")
                    && children.iter().any(|n| holds_route_each(n, &routes.slot))
        )
}

/// Whether the app declares a `notfound` line without a component and draws nothing for it: every
/// `if` in each of its route `for`s asks for a route, and no component names this one. The
/// compiler then draws the screen of [`implicit_notfound`] for the app's own route.
/// `view` is the root's, with its `outlet` expanded.
pub(crate) fn undrawn_notfound(file: &File, view: &[Node]) -> bool {
    let names = |e: &Expr| matches!(e, Expr::Str(name, _) if name == "notfound");
    file.routes.as_ref().is_some_and(|routes| {
        let mut rows = routes.rows.iter();
        let mut loops = Node::walk(view).filter(|n| is_route_each(n, &routes.slot));
        rows.any(|r| r.notfound && r.component.is_none())
            && loops.all(|n| n.children().all(asks_route))
            && !file.components.iter().any(|c| {
                let read = c.derives.iter().map(|d| &d.expr);
                let drawn = Node::walk(&c.view).flat_map(Node::exprs);
                read.chain(drawn).flat_map(Expr::walk).any(names)
            })
    })
}

/// Whether `node` is an `if entry.name == "<route>"`, and its `else` holds only others.
fn asks_route(node: &Node) -> bool {
    let named = |e: &Expr| matches!(e, Expr::Binary(BinOp::Eq, a, ..) if matches!(&**a, Expr::Member(_, name, _) if name == "name"));
    matches!(node, Node::When { cond, otherwise, .. } if cond.walk().any(named) && otherwise.iter().all(asks_route))
}

/// The first tab's root route's pattern: the first `tab` row, else the first.
fn root_pattern(routes: &RoutesDecl) -> Option<&str> {
    let row = routes.rows.iter().find(|r| r.tab).or(routes.rows.first())?;
    Some(row.pattern.as_str())
}

/// A `for` that draws a route per stack entry: over `stack(<the router>)`
/// or a tab's `.stack`, its body holding (directly, or in an `if` or `match`
/// arm) an element with a `navigationKey`, or the `for` of an expanded `outlet`.
fn is_route_each(node: &Node, slot: &str) -> bool {
    let Node::Each {
        var, list, body, ..
    } = node
    else {
        return false;
    };
    crate::inline::routes::is_stack_list(list, slot)
        && (var == ROUTE_ENTRY_VAR || holds_route(body))
}

fn holds_route(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Element { attrs, .. } => attrs.iter().any(|a| a.name == "navigationKey"),
        Node::When {
            then, otherwise, ..
        } => holds_route(then) || holds_route(otherwise),
        Node::Match { some, none, .. } => holds_route(&some.1) || holds_route(none),
        Node::MatchArms { arms, .. } => arms.iter().any(|arm| holds_route(&arm.body)),
        Node::Let { body, .. } | Node::WithStyle { body, .. } | Node::Section { body, .. } => {
            holds_route(body)
        }
        _ => false,
    })
}

/// Whether `node`, or something inside it that is not a use, is a route `for`.
fn holds_route_each(node: &Node, slot: &str) -> bool {
    is_route_each(node, slot)
        || !matches!(node, Node::Use { .. }) && node.children().any(|n| holds_route_each(n, slot))
}

/// The root component's view with every route `for` of the navigation root
/// wrapped (see [`implicit_notfound`]).
pub(crate) fn implicit_notfound_view(routes: &RoutesDecl, view: &[Node]) -> Option<Vec<Node>> {
    let mut view = view.to_vec();
    let Some(Node::Element { children, .. }) = view.first_mut() else {
        return None;
    };
    wrap(children, routes).then_some(view)
}

/// Wrap each route `for` in `nodes`; whether any was.
fn wrap(nodes: &mut [Node], routes: &RoutesDecl) -> bool {
    let mut wrapped = false;
    for node in nodes {
        if is_route_each(node, &routes.slot) {
            let Node::Each { var, body, .. } = node else {
                continue;
            };
            if let Some(mut screen) = screen(routes, var) {
                if let Node::When { otherwise, .. } = &mut screen {
                    *otherwise = std::mem::take(body);
                }
                *body = vec![screen].into();
                wrapped = true;
            }
            continue;
        }
        if !matches!(node, Node::Use { .. }) {
            for list in node.child_lists_mut() {
                wrapped |= wrap(list, routes);
            }
        }
    }
    wrapped
}

/// The screen for the entry bound to `entry`: an `if` with no `else` yet.
/// "Go Home" is a link to the first screen, so it works where the page is a
/// document (a server's not-found page) and goes where any link to a route
/// goes (the root's `navigate`, else the router's own `go`). Read as Contract,
/// as an author would write it, and given the `routes` line's position. The
/// link's `href` is set after the parse, as a value: the pattern is the
/// author's text, which a quote in it would otherwise end.
fn screen(routes: &RoutesDecl, entry: &str) -> Option<Node> {
    let home = root_pattern(routes)?;
    // A page that reads its URL cannot be built without a script, so a declared route does not.
    let declared = routes.rows.iter().any(|r| r.notfound);
    let address = ["${entry.url}", "this address"][usize::from(declared)];
    let text = format!(
        r#"component NotFound
  view
    if entry.name == "notfound"
      column navigationKey=`${{entry.id}}` position="absolute" inset=0 display="flex" flex-direction="column" testId="not-found"
        header display="flex" align-items="center" padding="8px 16px"
          text "Not Found" role="heading" aria-level=2
        column flex=1 min-height=0 align-items="center" justify-content="center" gap=8 padding="48px 24px" text-align="center"
          image "symbol:alert" width=48 height=48 object-fit="contain" margin-bottom=8 aria-hidden=true
            color="-exact-secondary-label"
          text "Page not found" font="-exact-title3" testId="not-found-title"
          text `There is no page at {address}.` color="-exact-secondary-label" max-width=360 testId="not-found-message"
          link href="" margin-top=8 testId="not-found-home"
            text "Go Home"
"#
    );
    let mut parsed = crate::parse(&text).ok()?;
    let mut node = parsed.components.pop()?.view.pop()?;
    let href = link_href(std::slice::from_mut(&mut node))?;
    href.value = Expr::Str(home.to_owned(), href.value.span());
    let at = routes.span;
    node.visit_spans(&mut |s: &mut Span| *s = at);
    // An expanded `outlet` names its entry as no author can.
    let names = BTreeMap::from([("entry".to_owned(), entry.to_owned())]);
    rename_nodes(&[node], &names, 0, &BTreeSet::new()).pop()
}

/// The `href` of the first `link` in `nodes`.
fn link_href(nodes: &mut [Node]) -> Option<&mut Attr> {
    nodes.iter_mut().find_map(|node| {
        if !matches!(node, Node::Element { tag, .. } if tag == "link") {
            return node.child_lists_mut().into_iter().find_map(link_href);
        }
        let Node::Element { attrs, .. } = node else {
            return None;
        };
        attrs.iter_mut().find(|a| a.name == "href")
    })
}

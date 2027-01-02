//! Where a route may stand on the page, and which of its elements scrolls.

use super::*;
use crate::components_admit_sites::{holding, may_scroll};
use contract_syntax::Component;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// The rows of a style by its name.
type Styles<'a> = dyn Fn(&str) -> Option<&'a [Attr]> + 'a;

/// The components of a file that hold a scroller, found at the first call that a route asks about.
pub(crate) type Scrolling<'a> = OnceCell<BTreeSet<&'a str>>;

/// Where an element sits relative to a navigation root (LLP 1038 D6, LLP
/// 1075.003 §3.7). Every host finds a root's routes among its own children
/// and among its linked tabpanels' children, and nowhere else: a route behind a
/// wrapper was ignored, with only a runtime log naming its key, so the compiler refuses it.
#[derive(Clone, Debug, Default)]
pub(crate) enum NavPlace {
    /// No navigation root encloses it.
    #[default]
    Outside,
    /// A manual stack can name a Back control without putting a key on its root.
    ManualStack,
    /// A root's child: the tags from the root down and any possible tab links.
    RootChild(Vec<String>, Rc<[Expr]>),
    /// A child of a root that holds tabs, whose routes are its tabpanels'
    /// children only (LLP 1075.003 §3.7).
    TabbedRootChild(Vec<String>, Rc<[Expr]>),
    /// A linked tabpanel's child, with the root's tab links.
    PanelChild(Vec<String>, Rc<[Expr]>),
    /// Deeper inside a root, behind a wrapper, outside any route.
    InRoot(Vec<String>, Rc<[Expr]>),
    /// Inside a route, with its literal primary scroller when known.
    InRoute {
        scroll: Option<Rc<str>>,
        bar_child: bool,
        in_toolbar: bool,
        header_tabs: bar_words::HeaderTabs,
        cover_sides: bool,
    },
}

/// @ref LLP 1116.006 D2 — the attribute marking a box as the split's own placeholder, written as
/// a literal: a wide window's split shows it in the detail pane while nothing is selected, and
/// it is no box anywhere else (its `display` is `none`, which the web shell overrides there).
pub(crate) fn split_placeholder(attrs: &[Attr]) -> Option<&Attr> {
    attrs.iter().find(|a| {
        a.name == "navigationSplit" && matches!(&a.value, Expr::Str(s, _) if s == "placeholder")
    })
}

impl NavPlace {
    pub(crate) fn grouped_list(tag: &str, attrs: &[Attr]) -> bool {
        matches!(
            crate::grouped::style(tag, attrs),
            Ok(Some("inset-grouped" | "grouped"))
        )
    }

    /// Every arm must agree on the first scroller's depth and kind. A different depth
    /// can put a sibling first in the route's breadth-first search. Never assume which
    /// arm survives substitution, even when the condition reads a derive.
    pub(crate) fn stable_scroller(body: &[Node]) -> bool {
        fn first(nodes: &[Node], in_choice: bool) -> Result<Option<(usize, bool)>, ()> {
            let mut best = None;
            for node in nodes {
                let found = match node {
                    Node::Element {
                        tag,
                        attrs,
                        children,
                        ..
                    } => match scrolls_y(tag, attrs) {
                        None => return Err(()),
                        Some(true) => Some((0, NavPlace::grouped_list(tag, attrs))),
                        Some(false) => first(children, in_choice)?.map(|(d, g)| (d + 1, g)),
                    },
                    Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. } => {
                        let mut arms = node.child_lists();
                        let common = first(arms.next().unwrap_or_default(), true)?;
                        for arm in arms {
                            if first(arm, true)? != common {
                                return Err(());
                            }
                        }
                        common
                    }
                    // Unconditional calls and fills are checked separately. Inside
                    // a choice they can put an unknown scroller ahead of the rest.
                    Node::Use { .. } | Node::Children { .. } if in_choice => return Err(()),
                    _ => {
                        for children in node.child_lists() {
                            if first(children, in_choice)?.is_some() && in_choice {
                                return Err(());
                            }
                        }
                        None
                    }
                };
                if let Some((depth, _)) = found {
                    if best.is_none_or(|(d, _)| depth < d) {
                        best = found;
                    }
                }
            }
            Ok(best)
        }
        first(body, false).is_ok()
    }

    fn is_root(&self, first_root: bool, attrs: &[Attr]) -> bool {
        first_root
            && matches!(self, NavPlace::Outside)
            && attrs.iter().any(|a| a.name == "navigationKey")
    }

    /// @ref LLP 1116 D6, LLP 1115 D5 — the app's first element carrying a
    /// `navigationKey` is the navigation root with or without
    /// `navigationBack`. One that names no Back control is given the empty
    /// name, which no element's `id` carries: every host and the runner
    /// find the root by that attribute, and the platform's Back from a
    /// route is then the root's `navigate`, else the router's own `back`.
    pub(crate) fn unnamed(
        &self,
        first_root: bool,
        attrs: &[Attr],
        span: Span,
    ) -> Option<Vec<Attr>> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        (self.is_root(first_root, attrs) && !has("navigationBack")).then(|| {
            let mut attrs = attrs.to_vec();
            attrs.push(Attr {
                name: "navigationBack".into(),
                value: Expr::Str(String::new(), span),
                span,
                written: crate::IMPLIED,
            });
            attrs
        })
    }

    /// @ref LLP 1116.007 D5 — a route whose scroll is a grouped list is on
    /// the grouped page's ground (the metric `grouped-page-ground`), bar to
    /// bottom edge: on iOS the role `-exact-grouped-background`, as a
    /// hand-built `UITableViewController`'s screen is, so what sits between
    /// the `header` and the list (a segmented switcher, a summary) is on the
    /// list's grey, not the page's white; on the web the page's own ground,
    /// on which the list's cards stand. The row is the compiler's, set and
    /// not written (LLP 1115.000 D2), and pushed before the author's, so a
    /// `background-color` on the route (or its class) wins; a box between
    /// the header and the list paints its own, over it. Each host resolves
    /// the role its own way (`systemGroupedBackground` on iOS). `None` where
    /// this is no route, or the route's scroll is anything else or cannot be
    /// told.
    pub(crate) fn grouped_page<'f>(
        &self,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
        components: (&'f [Component], &Styles<'_>, &Scrolling<'f>),
        span: Span,
    ) -> Option<Vec<Attr>> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        if !self.is_route(attrs)
            || has("background-color")
            || !scrolls_a_grouped_list(tag, attrs, children, components)
        {
            return None;
        }
        let role = Attr {
            name: "background-color".into(),
            value: Expr::Str(crate::metrics::grouped("page-ground"), span),
            span,
            written: crate::IMPLIED,
        };
        Some([&[role][..], attrs].concat())
    }

    /// @ref LLP 1116.009 D3 — a sheet is never transparent: a route that
    /// `navigationPresentation="modal"` presents is on the page's own ground,
    /// `-exact-background`, unless its author said otherwise. A hand-built
    /// UIKit sheet is never see-through: it has the system background, or
    /// below its large detent UIKit's glass, to which the iOS host leaves
    /// this ground (LLP 1141.001 D3); a web or Mac host
    /// keeps the covered route in view, so a form whose author wrote no
    /// background would be see-through there. The row is the compiler's, set and not written (LLP
    /// 1115.000 D2) and pushed before the author's, as `grouped_page`'s is,
    /// so a `background-color` on the route (or its class) wins; and it runs
    /// after it, so a sheet that scrolls a grouped list is on that grey. A
    /// presentation that is computed is not told, and `None` is a route that
    /// is not a sheet, or already says its ground.
    pub(crate) fn sheet_page(&self, attrs: &[Attr], span: Span) -> Option<Vec<Attr>> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        let route = self.is_route(attrs);
        let modal = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationPresentation");
        if !route
            || has("background-color")
            || !matches!(modal.map(|a| &a.value), Some(Expr::Str(s, _)) if s == "modal")
        {
            return None;
        }
        let role = Attr {
            name: "background-color".into(),
            value: Expr::Str("-exact-background".into(), span),
            span,
            written: crate::IMPLIED,
        };
        Some([&[role][..], attrs].concat())
    }

    pub(crate) fn may_cover(&self, roots: &[Node]) -> bool {
        matches!(
            self,
            Self::InRoute {
                cover_sides: true,
                ..
            }
        ) || crate::grouped::may_cover_viewport(roots)
    }

    pub(crate) fn primary_scroll(&self, attrs: &[Attr]) -> bool {
        let Self::InRoute {
            scroll: Some(name), ..
        } = self
        else {
            return false;
        };
        attrs
            .iter()
            .rfind(|a| a.name == "id")
            .is_some_and(|a| matches!(&a.value, Expr::Str(id, _) if id == name.as_ref()))
    }

    /// Whether an element here with `attrs` is a route: a child of the
    /// navigation root or of a linked `role="tabpanel"` in it, with a `navigationKey`.
    pub(crate) fn is_route(&self, attrs: &[Attr]) -> bool {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        matches!(self, NavPlace::RootChild(..) | NavPlace::PanelChild(..))
            && has("navigationKey")
            && !has("navigationBack")
    }

    /// Refuse `navigationFullSizeContent` where no page can open as a sheet. A computed
    /// presentation, or one that the route line declares, can.
    pub(crate) fn sheet_edge(
        &self,
        plan: &exact_plan::Plan,
        attrs: &[Attr],
    ) -> Result<(), LowerError> {
        use exact_plan::RoutePresentation::{ModalOnCompact, Sheet};
        let last = |name: &str| attrs.iter().rev().find(|a| a.name == name);
        let Some(edge) = last("navigationFullSizeContent") else {
            return Ok(());
        };
        let sheet = match last("navigationPresentation").map(|a| &a.value) {
            Some(Expr::Str(word, _)) if !word.is_empty() => word == "modal",
            None | Some(Expr::Str(..)) => {
                let modal =
                    |r: &exact_plan::RoutesRow| matches!(r.presentation, Sheet | ModalOnCompact);
                plan.routes.iter().any(modal)
            }
            Some(_) => true,
        };
        if self.is_route(attrs) && sheet {
            return Ok(());
        }
        err(
            "lower-attr-value",
            "`navigationFullSizeContent` belongs on the page of a sheet: an element with a `navigationKey` in the navigation root, whose route is `modal` or which has `navigationPresentation=\"modal\"`. Move it there or remove it",
            edge.span,
        )
    }

    /// The place of `tag`'s children, or the refusal of a route `tag` that
    /// no host would find here.
    pub(crate) fn enter(
        &self,
        first_root: bool,
        tag: &str,
        attrs: &[Attr],
        children: &[Node],
        span: Span,
    ) -> Result<NavPlace, LowerError> {
        let has = |name: &str| attrs.iter().any(|a| a.name == name);
        let path = |p: &[String]| [p, &[tag.to_string()]].concat();
        let root = self.is_root(first_root, attrs);
        if has("navigationKey") && has("navigationBack") && !root {
            return err(
                "lower-route-place",
                "`navigationKey` with `navigationBack` marks a navigation root, which must be the app view's first element, outside any wrapper, branch or existing navigation root. Move the pair onto that first element and put the keyed screens directly inside it or its linked tabpanels (`contract vocab navigation-stack`). To show a sign-in form before the app, make the form a route and give the other routes a guard, `when signedIn else redirect login` (`contract vocab guard`, docs/site/pages/sign-in.md)",
                attrs.iter().find(|a| a.name == "navigationBack").unwrap().span,
            );
        }
        // @ref LLP 1115.000 D5.2 — the bar is each route's, so `navigationBar`
        // is a route's word: on the root or on a box inside a screen no host
        // reads it, and the screen would keep the bar it meant to drop.
        if has("navigationBar") && (!has("navigationKey") || has("navigationBack")) {
            let on = if has("navigationKey") {
                "the navigation root"
            } else {
                "an element with no `navigationKey`"
            };
            return err(
                "lower-route-bar",
                format!("`navigationBar` is on {on}, where no host reads it: it belongs to a route (an element with a `navigationKey`, a child of the navigation root or of a linked `role=\"tabpanel\"` in it) and says whether that one screen shows the platform's navigation bar. Move it onto each route that draws its own chrome (`contract vocab navigation-stack`)"),
                attrs
                    .iter()
                    .find(|a| a.name == "navigationBar")
                    .map_or(span, |a| a.span),
            );
        }
        if let Some(a) = attrs.iter().find(|a| a.name == "-exact-confirm-leave") {
            if !self.is_route(attrs)
                || !attrs
                    .iter()
                    .any(|a| a.name == "navigationKey" && !a.written)
            {
                return err(
                    "lower-confirm-leave",
                    "Move `-exact-confirm-leave` to the content root of a component named by a route.",
                    a.span,
                );
            }
        }
        if let Some(a) = (attrs.iter().find(|a| a.name == "navigationBackDisplay")).filter(|_| {
            !root
                && !self.is_route(attrs)
                && !(matches!(self, Self::Outside) && has("navigationBack"))
                && !(matches!(self, Self::ManualStack) && has("navigationKey"))
        }) {
            return err(
                "lower-route-bar",
                "`navigationBackDisplay` belongs on a route or the navigation root. Move it to the keyed screen inside the stack or to the root for all pushed screens",
                a.span,
            );
        }
        // Only a route is presented, or the list of a `select` (`controls::pushed_select`). A
        // form drawn in place with no `navigationKey` would put its header under the status
        // bar, where its buttons get no touches.
        if let Some(a) = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationPresentation")
            .filter(|a| {
                tag != "select"
                    && !has("navigationKey")
                    && !matches!(&a.value, Expr::Str(s, _) if s.is_empty())
            })
        {
            return err(
                "lower-route-place",
                format!("`navigationPresentation` is on a `{tag}` with no `navigationKey`, which is no route, so no host presents it: it is drawn in place, and on iOS what it draws at the screen's top sits under the status bar, where its buttons get no touches. A sheet is a route: write `navigationKey` (the entry's id, `${{e.id}}`) and `navigationPresentation` on the stack's child that draws this; or pass the id into this component and write `navigationKey` here beside it (`contract vocab edit-sheet`)"),
                a.span,
            );
        }
        if let Some(a) = attrs.iter().find(|a| a.name == "-exact-detent-change") {
            if !self.is_route(attrs) {
                return err(
                    "lower-attr-value",
                    "Put -exact-detent-change on the keyed root of a sheet route",
                    a.span,
                );
            }
        }
        let selection = attrs.iter().find(|a| a.name == "navigationSelectedDetent");
        if let Some(a) = attrs.iter().find(|a| a.name == "navigationDetentRequest") {
            if selection.is_none() {
                return err(
                    "lower-attr-value",
                    "navigationDetentRequest needs navigationSelectedDetent on the same route",
                    a.span,
                );
            }
        }
        if let Some(a) = selection {
            if !self.is_route(attrs) {
                return err(
                    "lower-attr-value",
                    "navigationSelectedDetent belongs on the keyed root of a sheet route",
                    a.span,
                );
            }
        }
        // A sheet opens at one of its own heights, which its route says; a
        // list the compiler cannot read is given the benefit of the doubt
        // (iOS journals a miss).
        if let Some(a) = attrs
            .iter()
            .rev()
            .find(|a| a.name == "navigationInitialDetent")
        {
            if !self.is_route(attrs) {
                return err(
                    "lower-attr-value",
                    "`navigationInitialDetent` is read only on a route (an element with a `navigationKey`, a child of the navigation root or of a linked `role=\"tabpanel\"` in it), beside its `navigationDetent`: move both onto the sheet's route",
                    a.span,
                );
            }
            // Empty, as `navigationDetent=""` is, it is unsaid: the first.
            if matches!(&a.value, Expr::Str(word, _) if !word.is_empty() && !crate::vocab::detent_word(word))
            {
                return err(
                    "lower-attr-value",
                    "`navigationInitialDetent` takes one word of the route's `navigationDetent`, the height its sheet opens at",
                    a.span,
                );
            }
            let detents = attrs.iter().rev().find(|a| a.name == "navigationDetent");
            // The words, and whether the route wrote them.
            let heights = match detents.map(|a| &a.value) {
                Some(Expr::Str(s, _)) if !s.trim().is_empty() => Some((s.as_str(), true)),
                Some(Expr::Str(..)) | None => Some(("large", false)),
                Some(_) => None,
            };
            if let (Expr::Str(word, _), Some((heights, written))) = (&a.value, heights) {
                if !word.is_empty() && !heights.split(' ').any(|w| w == word) {
                    let said = if written {
                        format!("`navigationDetent=\"{heights}\"`")
                    } else {
                        "`large` alone, as the route says no `navigationDetent`".into()
                    };
                    return err(
                        "lower-attr-value",
                        format!("`navigationInitialDetent=\"{word}\"` is not one of this sheet's heights, {said}; it names the one of them the sheet opens at"),
                        a.span,
                    );
                }
            }
        }
        // @ref LLP 1116.006 D2 — the split's placeholder is a box in the root route; a route
        // marked so would never show.
        if let Some(a) = split_placeholder(attrs).filter(|_| has("navigationKey")) {
            return err(
                "lower-attr-value",
                "`navigationSplit=\"placeholder\"` marks a box inside the stack's root route, which a wide window shows in the detail pane while nothing is selected; on a route it would hide the route. Put it on a box in the route (`contract vocab navigation-stack`)",
                a.span,
            );
        }
        if root {
            let path = vec![tag.to_string()];
            let (tabs, tabbed) = linked_tabs(children);
            return Ok(if tabbed {
                NavPlace::TabbedRootChild(path, tabs)
            } else {
                NavPlace::RootChild(path, tabs)
            });
        }
        if has("navigationKey") {
            let shown = match self {
                NavPlace::InRoot(p, _) => {
                    // The author wrote the `outlet`, not the key it gives each screen.
                    let given = |a: &&Attr| a.name == "navigationKey" && a.written == crate::IMPLIED;
                    if let Some(key) = attrs.iter().find(given) {
                        let (root, inside) = (&p[0], p.join(" > "));
                        return err(
                            "lower-route-place",
                            format!("the `outlet` that draws this `{tag}` is inside `{inside}`, where no host finds its screens. Put the `outlet` directly in `{root}`. Only an app with tabs has a box around it, beside a `role=\"tablist\"` whose tabs name their panels in `aria-controls`"),
                            key.span,
                        );
                    }
                    p.join(" > ")
                }
                // @ref LLP 1116.020 D2 — 's contacts took its add sheet out of the
                // tab's stack and drew it beside the tabs: no host presented it, and its
                // header sat under the status bar with Save and Cancel dead.
                NavPlace::TabbedRootChild(..) => {
                    let modal = attrs.iter().rev().find(|a| a.name == "navigationPresentation");
                    let sheet = if modal.is_some() {
                        " (a `navigationPresentation=\"modal\"` here is no sheet: it is drawn over the page, its header under the status bar)"
                    } else {
                        ""
                    };
                    return err(
                        "lower-route-place",
                        format!("this `{tag}` has a `navigationKey` beside the root's tabpanels; with tabs every host finds routes only among a tabpanel's children, so this one is never a route{sheet}. Render it in the tab's stack, in the panel's `for e in t.stack` with the other routes and not filtered out of it: a modal route there is presented as a sheet over the tabs (docs/site/pages/navigation.md)"),
                        modal.map_or(span, |a| a.span),
                    );
                }
                NavPlace::InRoute { .. } => {
                    return err(
                        "lower-route-place",
                        format!("this `{tag}` has a `navigationKey` inside another route; a route is a child of the navigation root or of a linked `role=\"tabpanel\"` in it, never of a route, so no host would show it"),
                        span,
                    )
                }
                NavPlace::Outside | NavPlace::ManualStack => return Ok(NavPlace::Outside),
                _ => {
                    return Ok(NavPlace::InRoute {
                        scroll: check_scroll(tag, attrs, children)?,
                        in_toolbar: false,
                        header_tabs: bar_words::HeaderTabs::Outside,
                        bar_child: attrs.iter().rev().find(|a| a.name == "navigationBar")
                            .is_none_or(|a| shorthands::literals(&a.value)
                                .is_some_and(|modes| modes.iter().all(|(mode, _)| *mode != "none"))),
                        cover_sides: attrs.iter().any(covers_sides),
                    });
                }
            };
            return err(
                "lower-route-place",
                format!("this `{tag}` has a `navigationKey` but sits at `{shown} > {tag}`; the hosts find a route only as a child of the navigation root (the app view's first element, carrying `navigationKey`) or of a linked `role=\"tabpanel\"` in it, so this one is never shown. Put the route directly in the root or a linked panel; move any wrapper's layout onto the route or inside it (docs/site/pages/navigation.md)"),
                span,
            );
        }
        // A computed role or link may name a tabpanel; a literal mismatch cannot.
        let panel = attrs
            .iter()
            .rev()
            .find(|a| a.name == "role")
            .is_some_and(|a| match &a.value {
                Expr::Str(v, _) => v == "tabpanel",
                _ => true,
            });
        Ok(match self {
            NavPlace::RootChild(p, tabs)
            | NavPlace::TabbedRootChild(p, tabs)
            | NavPlace::PanelChild(p, tabs)
            | NavPlace::InRoot(p, tabs) => {
                let id = attrs.iter().rev().find(|a| a.name == "id");
                if panel && id.is_some_and(|a| tabs.iter().any(|tab| may_name(tab, &a.value))) {
                    NavPlace::PanelChild(path(p), tabs.clone())
                } else {
                    NavPlace::InRoot(path(p), tabs.clone())
                }
            }
            NavPlace::InRoute {
                scroll,
                cover_sides,
                bar_child,
                in_toolbar,
                header_tabs,
            } => NavPlace::InRoute {
                bar_child: false,
                header_tabs: *header_tabs,
                in_toolbar: *in_toolbar
                    || (*bar_child
                        && tag == "header"
                        && !attrs
                            .iter()
                            .rfind(|a| a.name == "appearance")
                            .is_some_and(|a| matches!(&a.value, Expr::Str(s, _) if s == "none"))),
                scroll: scroll.clone(),
                cover_sides: *cover_sides || attrs.iter().any(covers_sides),
            },
            NavPlace::Outside if has("navigationBack") => NavPlace::ManualStack,
            NavPlace::ManualStack => NavPlace::ManualStack,
            NavPlace::Outside => NavPlace::Outside,
        })
    }
}

// A route or one of its panels can extend under its own controls inside an automatic window.
// Computed policies read the remaining local depth, which can be zero.
fn covers_sides(attr: &Attr) -> bool {
    use exact_kernel_style::safe_area::Ignore;
    let policy = match attr.name.as_str() {
        "-exact-safe-area-ignore" => Ignore::parse,
        "-exact-safe-area" => Ignore::from_plan,
        _ => return false,
    };
    match crate::values::style_input(&attr.value) {
        Expr::Str(words, _) => policy(words).is_some_and(|p| p.container & 0b1010 != 0),
        _ => true,
    }
}

/// Possible links from the first linked tablist, as hosts discover it. Computed roles allow
/// panel routes without ruling out root-child routes.
fn linked_tabs(children: &[Node]) -> (Rc<[Expr]>, bool) {
    struct Name<'a> {
        value: &'a Expr,
        literal_role: bool,
        unconditional: bool,
    }
    struct List<'a> {
        literal_role: bool,
        unconditional: bool,
        controls: Vec<Name<'a>>,
    }
    let (mut lists, mut panels): (Vec<List<'_>>, Vec<Name<'_>>) = (Vec::new(), Vec::new());
    let mut stack: Vec<_> = children
        .iter()
        .rev()
        .map(|n| (n, None::<usize>, true))
        .collect();
    while let Some((node, in_list, unconditional)) = stack.pop() {
        match node {
            Node::Element {
                attrs, children, ..
            } => {
                if attrs.iter().any(|a| a.name == "navigationKey") {
                    continue;
                }
                let value = |name| {
                    attrs
                        .iter()
                        .rev()
                        .find(|a| a.name == name)
                        .map(|a| &a.value)
                };
                let role = value("role");
                let may_be = |word| {
                    role.is_some_and(|role| match role {
                        Expr::Str(r, _) => r == word,
                        _ => true,
                    })
                };
                let literal_role = matches!(role, Some(Expr::Str(..)));
                if let Some(index) = in_list.filter(|_| may_be("tab")) {
                    if let Some(value) = value("aria-controls") {
                        lists[index].controls.push(Name {
                            value,
                            literal_role,
                            unconditional,
                        });
                    }
                }
                if may_be("tabpanel") {
                    if let Some(value) = value("id") {
                        panels.push(Name {
                            value,
                            literal_role,
                            unconditional,
                        });
                    }
                }
                let list = may_be("tablist").then(|| {
                    let index = lists.len();
                    lists.push(List {
                        literal_role,
                        unconditional,
                        controls: Vec::new(),
                    });
                    index
                });
                stack.extend(children.iter().rev().map(|n| (n, list, unconditional)));
            }
            Node::When {
                then, otherwise, ..
            } => {
                stack.extend(
                    then.iter()
                        .chain(otherwise)
                        .rev()
                        .map(|n| (n, in_list, false)),
                );
            }
            Node::Each { body, .. } => {
                stack.extend(body.iter().rev().map(|n| (n, in_list, false)));
            }
            Node::Match { some, none, .. } => {
                stack.extend(some.1.iter().chain(none).rev().map(|n| (n, in_list, false)));
            }
            Node::MatchArms { arms, .. } => {
                for arm in arms.iter().rev() {
                    stack.extend(arm.body.iter().rev().map(|n| (n, in_list, false)));
                }
            }
            Node::Let { body, .. } | Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                stack.extend(body.iter().rev().map(|n| (n, in_list, unconditional)));
            }
            Node::Use { .. }
            | Node::Children { .. }
            | Node::Empty(_)
            | Node::Hole(_)
            | Node::Slot { .. } => {}
        }
    }
    let (mut controls, mut tabbed) = (Vec::new(), false);
    for list in lists {
        let mut selected = false;
        for control in list.controls {
            for panel in &panels {
                if !may_name(control.value, panel.value) {
                    continue;
                }
                controls.push(control.value.clone());
                let literal_roles = list.literal_role && control.literal_role && panel.literal_role;
                tabbed |= literal_roles;
                selected |= literal_roles
                    && list.unconditional
                    && control.unconditional
                    && panel.unconditional
                    && matches!((control.value, panel.value), (Expr::Str(..), Expr::Str(..)));
            }
        }
        // A later list can own the stack only while an earlier one's links are uncertain.
        if selected {
            break;
        }
    }
    (controls.into(), tabbed)
}

fn may_name(control: &Expr, panel: &Expr) -> bool {
    match (control, panel) {
        (Expr::Str(a, _), Expr::Str(b, _)) => a == b,
        _ => true,
    }
}

// A choice is closed only when both branches have known ids.
pub(crate) fn matches_id(value: &Expr, name: &str) -> Option<bool> {
    match value {
        Expr::Str(id, _) => Some(id == name),
        Expr::Ternary(_, a, b, _) => Some(matches_id(a, name)? | matches_id(b, name)?),
        _ => None,
    }
}

/// A route's literal `navigationScroll` names its content scroller by HTML
/// id (LLP 1075.003 §3.5), resolved inside the route as `navigationBack` is.
/// Refused only where that provably fails: no element of the route can carry
/// the id, or every one that does is a plain box that never scrolls on y.
/// Anything the compiler cannot see through — an open id or overflow, a
/// class, an unexpanded use — is given the benefit.
fn check_scroll<'a>(
    tag: &'a str,
    attrs: &[Attr],
    children: &'a [Node],
) -> Result<Option<Rc<str>>, LowerError> {
    let Some(named) = attrs.iter().rev().find(|a| a.name == "navigationScroll") else {
        return Ok(None);
    };
    let Expr::Str(name, _) = &named.value else {
        return Ok(None);
    };
    if name.is_empty() {
        return Ok(None);
    }
    let mut still = None;
    let mut could_scroll = |tag: &'a str, attrs: &[Attr]| {
        let Some(id) = attrs.iter().rfind(|a| a.name == "id") else {
            return false;
        };
        match matches_id(&id.value, name) {
            Some(false) => false,
            Some(true) if still_on_y(tag, attrs) => {
                still.get_or_insert((tag, id.span));
                false
            }
            _ => true,
        }
    };
    if could_scroll(tag, attrs)
        || Node::walk(children).any(|node| match node {
            Node::Element { tag, attrs, .. } => could_scroll(tag, attrs),
            Node::Use { .. } | Node::Children { .. } => true,
            _ => false,
        })
    {
        return Ok(Some(Rc::from(name.as_str())));
    }
    match still {
        None => err(
            "lower-route-scroll",
            format!("this route's `navigationScroll=\"{name}\"` names no element: nothing in the route has `id=\"{name}\"`, so no host finds its content scroller (on iOS the large title stays still and nothing scrolls under the bar). Give the route's scroller, a `scroll` or `list` right after its `header`, `id=\"{name}\"`, or remove `navigationScroll` (docs/site/pages/navigation.md)"),
            named.span,
        ),
        Some((tag, span)) => err(
            "lower-route-scroll",
            format!("this route's `navigationScroll=\"{name}\"` names a `{tag}` that never scrolls on y: its overflow-y is visible or hidden, so it grows with or clips its content and the host has no scroller to follow (on iOS the large title stays still). Make `id=\"{name}\"` a `scroll` or `list` with `flex=1 min-height=0`, or give it `overflow-y=\"auto\"` and a bounded height (docs/site/pages/navigation.md)"),
            span,
        ),
    }
}

/// The tags that are plain boxes: they scroll only where an `overflow` row says so.
const PLAIN: &[&str] = &[
    "view", "box", "column", "row", "main", "header", "nav", "section", "footer", "article",
    "aside",
];

/// Whether a box provably never scrolls on y: a plain box, or a `scroll` or
/// `list` (whose block axis scrolls unless a row says otherwise), whose
/// literal overflow rows leave y visible or hidden, CSS's computation
/// included (a visible y beside a non-visible x computes to auto). A class,
/// a style or a computed row may say otherwise, so they are doubt.
fn still_on_y(tag: &str, attrs: &[Attr]) -> bool {
    let scrolls = matches!(tag, "scroll" | "list");
    if !scrolls && !PLAIN.contains(&tag) {
        return false;
    }
    let doubt = |a: &Attr| {
        matches!(a.name.as_str(), "class" | "className" | "style") || a.name.starts_with("ua:")
    };
    if attrs.iter().any(doubt) {
        return false;
    }
    let y = if scrolls { "scroll" } else { "visible" };
    crate::overflow::Overflow::of(attrs, y).scrolls_y() == Some(false)
}

/// Whether a route's content scroller is a grouped list (`list
/// appearance="auto"`, `listStyle` `inset-grouped` or `grouped`: the two that
/// draw the grouped grey), resolved as the hosts resolve it (LLP 1115.000
/// D11.1): the element a literal `navigationScroll` names by `id`, else the
/// shallowest one that scrolls on y, eight levels down at most, in tree
/// order at each depth. False where the compiler cannot tell (a computed
/// name or id, a class or a computed row on a box that may scroll): the
/// platform's default is then not supplied, as a doubt is never the author's
/// loss.
fn scrolls_a_grouped_list<'n, 's: 'n, 'f: 'n>(
    tag: &'n str,
    attrs: &'n [Attr],
    children: &'n [Node],
    (components, style, scrolling): (&'f [Component], &'n Styles<'s>, &'n Scrolling<'f>),
) -> bool {
    /// What a shared body draws at its `children`, and what its caller draws at its own.
    struct Fill<'a>(&'a [Node], Supplied<'a>);
    type Supplied<'a> = Option<Rc<Fill<'a>>>;
    type El<'a> = (&'a str, &'a [Attr], &'a [Node], Supplied<'a>);
    struct Calls<'a, 's, 'f> {
        components: &'f [Component],
        scrolling: &'a Scrolling<'f>,
        style: &'a Styles<'s>,
    }
    // The elements `nodes` hold, through `if`, `for`, `match` and shared calls but not
    // through an element, in order. A call without a scroller cannot be the one that scrolls.
    fn level<'a, 'f: 'a>(
        nodes: &'a [Node],
        supplied: &Supplied<'a>,
        calls: &Calls<'a, '_, 'f>,
        out: &mut Vec<El<'a>>,
    ) {
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => out.push((tag, attrs, children, supplied.clone())),
                Node::Use { name, children, .. } => {
                    let scrolling = calls.scrolling.get_or_init(|| {
                        holding(calls.components, |c| {
                            Node::walk(&c.view).any(|n| may_scroll(n, calls.style))
                        })
                    });
                    let holds = |name: &String| scrolling.contains(name.as_str());
                    let called = calls.components.iter().find(|c| c.name == *name);
                    let scrolls = holds(name)
                        || Node::walk(children).any(|n| match n {
                            Node::Use { name, .. } => holds(name),
                            Node::Children { .. } => true,
                            n => may_scroll(n, calls.style),
                        });
                    if let Some(c) = called.filter(|_| scrolls) {
                        let fill = Some(Rc::new(Fill(children, supplied.clone())));
                        level(&c.view, &fill, calls, out);
                    }
                }
                Node::Children { .. } => {
                    if let Some(fill) = supplied {
                        level(fill.0, &fill.1, calls, out);
                    }
                }
                node => {
                    for list in node.child_lists() {
                        level(list, supplied, calls, out);
                    }
                }
            }
        }
    }
    let calls = Calls {
        components,
        scrolling,
        style,
    };
    let grouped = |(tag, attrs, ..): &El| NavPlace::grouped_list(tag, attrs);
    let named = attrs.iter().rev().find(|a| a.name == "navigationScroll");
    let named = match named.map(|a| &a.value) {
        None => None,
        Some(Expr::Str(name, _)) if name.is_empty() => None,
        Some(Expr::Str(name, _)) => Some(name),
        Some(_) => return false,
    };
    if let Some(name) = named {
        // Every element of the route: the carriers of the id must all be
        // grouped lists, and a computed id may name another.
        let (mut carriers, mut all, mut stack) = (Vec::new(), Vec::new(), Vec::new());
        level(children, &None, &calls, &mut stack);
        while let Some(el) = stack.pop() {
            level(el.2, &el.3, &calls, &mut stack);
            all.push(el);
        }
        for el in all {
            match el.1.iter().rev().find(|a| a.name == "id").map(|a| &a.value) {
                Some(Expr::Str(id, _)) if id == name => carriers.push(el),
                Some(Expr::Str(..)) | None => {}
                Some(_) => return false,
            }
        }
        return !carriers.is_empty() && carriers.iter().all(grouped);
    }
    // The route itself comes first, as the hosts' search starts at it.
    let mut row: Vec<El> = vec![(tag, attrs, children, None)];
    for _ in 0..8 {
        for el in &row {
            match scrolls_y(el.0, el.1) {
                Some(false) => {}
                Some(true) => return grouped(el),
                None => return false,
            }
        }
        let mut next = Vec::new();
        for el in &row {
            level(el.2, &el.3, &calls, &mut next);
        }
        if next.is_empty() {
            break;
        }
        row = next;
    }
    false
}

/// Whether a box scrolls on y by its literal rows, `None` where a class, a
/// style or a computed row may say otherwise: a `scroll` or `list` unless an
/// overflow row stills it, a plain box only by `overflow` `auto` or `scroll`.
fn scrolls_y(tag: &str, attrs: &[Attr]) -> Option<bool> {
    let scroller = matches!(tag, "scroll" | "list");
    if !scroller && !PLAIN.contains(&tag) {
        return Some(false);
    }
    for a in attrs {
        match a.name.as_str() {
            "class" | "style" => return None,
            "flex-direction" if scroller => return None,
            name if name.starts_with("ua:") => return None,
            _ => {}
        }
    }
    let y = if scroller { "scroll" } else { "visible" };
    crate::overflow::Overflow::of(attrs, y).scrolls_y()
}

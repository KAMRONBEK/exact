//! A navigation tab's panel. The current engine makes a panel's contents when its tab is
//! first selected; the core mounts every node at boot, so admission refuses a plan with
//! such a panel by `navigation.tab-panel`. Beside it, the navigation choices a product's
//! links hold: whether the plan declares a tab, and whether it sets a native bar.
use crate::{
    closed_words,
    sites::{enclosing, node_bindings, BindingKey},
    vocab::PropId,
};
use alloc::{collections::BTreeSet, vec::Vec};
use exact_plan::{ArmsId, BindingKind, BindingsRow, NodesId, Opcode, Plan, StrId};

/// Panels under a navigation root, in declaration order. The admission census
/// counts only direct literals. Tab selection also recognises a constant derive.
pub(super) fn sites<const DERIVED: bool>(p: &Plan) -> impl Iterator<Item = (NodesId, bool)> + '_ {
    let binds = |n, prop| node_bindings(p, &p.node(n)).any(|b| b.is_prop(prop));
    p.nodes.iter().enumerate().filter_map(move |(i, node)| {
        let binding = node_bindings(p, &node).rfind(|b| b.is_prop(PropId::AccessibilityRole))?;
        let code = p.code_at(binding.expr);
        let direct = crate::direct(&code, Opcode::Str);
        let role = direct.or_else(|| {
            if !DERIVED {
                return None;
            }
            let id = crate::direct(&code, Opcode::LoadDerive)?;
            let derive = p.derives.get(id as usize)?;
            crate::direct(&p.code_at(derive.body), Opcode::Str)
        })?;
        if p.str(StrId(role)) != "tabpanel" {
            return None;
        }
        let n = NodesId(i as u32);
        let mut at = enclosing(p, n);
        while let Some(a) = at {
            if binds(a, PropId::NavigationKey) {
                return binds(a, PropId::NavigationBack).then_some((n, direct.is_some()));
            }
            at = enclosing(p, a);
        }
        // A caller's children have no lexical parent above their fill arm.
        // Follow their outlet to the nearest navigation key.
        if node.arm.is_none() || p.component_slots.is_empty() {
            return None;
        }
        let owner = crate::ancestor_nodes(p, node.parent, node.arm)
            .into_iter()
            .find(|&a| binds(a, PropId::NavigationKey))?;
        binds(owner, PropId::NavigationBack).then_some((n, direct.is_some()))
    })
}

/// [`crate::NATIVE_BAR`] where the plan sets a property a native host draws a bar from.
pub fn native_bar(p: &Plan) -> u32 {
    use crate::vocab::PropId::{NavigationBar, NavigationKey, NavigationScroll};
    let bar = [NavigationKey, NavigationBar, NavigationScroll].map(|id| id as u16);
    let sets = |b: exact_plan::BindingsRow| b.kind == BindingKind::Prop && bar.contains(&b.id);
    if p.bindings.unique_iter().any(sets) {
        crate::NATIVE_BAR
    } else {
        0
    }
}

/// [`crate::TABS`] where a route of the plan is a tab.
pub fn tabs(p: &Plan) -> u32 {
    if p.routes.iter().any(|r| r.tab) {
        crate::TABS
    } else {
        0
    }
}

/// Visits each tab list that can become a native bar, with whether it needs remote icons. An icon
/// can stand in a component that the tab calls.
pub fn visit_native_tab_bars<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    photos: bool,
    include: impl Fn(NodesId) -> bool,
    visit: impl FnMut(NodesId, bool),
) {
    tab_bars(mounts, photos, include, visit, |_, _, _, _| {});
}

fn tab_bars<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    photos: bool,
    include: impl Fn(NodesId) -> bool,
    mut visit: impl FnMut(NodesId, bool),
    mut icon: impl FnMut(NodesId, BindingsRow, Option<ArmsId>, Option<&str>),
) {
    use crate::native_tables::{bundled_tab_icon, remote_tab_icon};
    use crate::vocab::{NodeType, StyleId};
    use alloc::collections::BTreeMap;
    use exact_plan::NodesRow;
    let p = mounts.plan;
    if p.routes.iter().filter(|r| r.tab).nth(1).is_none() {
        return;
    }
    let role = |n: &NodesRow, word: &str| {
        node_bindings(p, n).any(|b| {
            // The compiler admits tabPlacement only on a search tab, including fallback roles.
            word == "tab" && b.is_prop(PropId::TabPlacement)
                || b.is_prop(PropId::AccessibilityRole)
                    && b.direct_text(p).is_none_or(|r| {
                        // The engine finds a tab by any of its role's words.
                        let mut words = r.split_ascii_whitespace();
                        r == word || word == "tab" && words.any(|t| t.eq_ignore_ascii_case(word))
                    })
        })
    };
    let drawn = |n: &NodesRow| {
        node_bindings(p, n).any(|b| {
            b.direct_text(p).is_some_and(|word| {
                b.is_style(StyleId::Appearance) && word == "none"
                    || b.is_prop(PropId::AccessibilityOrientation)
                        && word.eq_ignore_ascii_case("vertical")
            })
        })
    };
    let nearest = |n: &NodesRow| mounts.nearest(n.parent, n.arm);
    let mut bars = BTreeMap::new();
    let images = NodeType::Image as u8;
    for image in p.nodes.iter().filter(|n| n.node_type == images) {
        let tabs = nearest(&image).into_iter().map(|id| (id, p.node(id)));
        for (id, tab) in tabs.filter(|(_, tab)| role(tab, "tab")) {
            for bar in nearest(&tab) {
                let row = p.node(bar);
                if !include(bar) || !role(&row, "tablist") || drawn(&row) {
                    continue;
                }
                let (mut local, mut remote) = (false, false);
                for b in node_bindings(p, &image).filter(|b| b.is_prop(PropId::ImageSource)) {
                    mounts.visit_sources(bar, id, b, image.arm, |binding, arm, word| {
                        icon(bar, binding, arm, word);
                        local |=
                            word.is_none_or(|s| s.starts_with("symbol:") || bundled_tab_icon(s));
                        remote |= photos && word.is_none_or(remote_tab_icon);
                    });
                }
                if !local && !remote {
                    continue;
                }
                let (first, many, photo) = bars.entry(bar).or_insert((id, false, false));
                *many |= id != *first || tab.parent.is_none() && tab.arm.is_some();
                *photo |= remote;
            }
        }
    }
    for (bar, (_, many, remote)) in bars {
        if many {
            visit(bar, remote);
        }
    }
}

impl<const SELECT: u32> crate::Mounts<'_, SELECT> {
    /// Only a list with enough eligible tabs becomes a native bar. Keep
    /// its own component arguments when collecting the icons. `None` is an open source.
    pub fn visit_native_tab_icons(
        &self,
        mut visit: impl FnMut(BindingsRow, Option<ArmsId>, Option<&str>),
    ) {
        let mut bars = BTreeSet::new();
        let mut icons = Vec::new();
        tab_bars(
            self,
            true,
            |_| true,
            |bar, _| {
                bars.insert(bar);
            },
            |bar, source, arm, word| {
                icons.push((bar, source, arm, word.map(alloc::string::String::from)));
            },
        );
        for (bar, source, arm, icon) in icons {
            if bars.contains(&bar) {
                visit(source, arm, icon.as_deref());
            }
        }
    }

    fn nearest(&self, parent: Option<NodesId>, arm: Option<ArmsId>) -> Vec<NodesId> {
        self.ancestors_until(parent, arm, None, |_, _, _| true)
    }

    /// Visits each word that `binding` of a child of `tab` can take, and `None` where it can take
    /// others. Below the bar only calls in this tab or bar supply icons. A component
    /// enclosing the bar takes arguments from all its callers, including forwarded props.
    fn visit_sources(
        &self,
        bar: NodesId,
        tab: NodesId,
        binding: BindingsRow,
        arm: Option<ArmsId>,
        mut visit: impl FnMut(BindingsRow, Option<ArmsId>, Option<&str>),
    ) {
        let p = self.plan;
        let mut seen = BTreeSet::new();
        let mut pending = Vec::from([(binding.expr, arm, false)]);
        while let Some((expr, arm, outside)) = pending.pop() {
            let binding = BindingsRow { expr, ..binding };
            let (mut props, mut closed) = (Vec::new(), false);
            if SELECT & crate::COMPONENTS != 0 {
                let results = crate::code::results::<true>(p, binding.expr, |id| {
                    props.extend(p.component_prop(id).map(|prop| (id, prop)));
                    true
                });
                closed = results.iter().all(Option::is_some);
                let words = results.iter().flatten().filter_map(|v| v.as_str());
                words.for_each(|s| visit(binding, arm, Some(s)));
            }
            // The values of a state slot are known where the whole binding reads it.
            closed = closed
                || props.is_empty() && closed_words(p, &binding, |s| visit(binding, arm, Some(s)));
            if !closed {
                visit(binding, arm, None);
            }
            for (id, (def, prop)) in props {
                if !seen.insert(id) {
                    continue;
                }
                let outside = outside
                    || p.frame_cut(p.node(bar).arm, Some(p.component_def(def).arm))
                        .is_some();
                let mut found = false;
                for call in p.component_uses.iter().filter(|u| u.def == def) {
                    if !outside {
                        let parents = self.nearest(call.parent, call.arm);
                        if !parents.contains(&tab) && !parents.contains(&bar) {
                            continue;
                        }
                    }
                    found = true;
                    match call.args.iter().nth(prop as usize) {
                        Some(arg) => pending.push((p.arg(arg).expr, call.arm, outside)),
                        None => visit(binding, arm, None),
                    }
                }
                if !found {
                    visit(binding, arm, None);
                }
            }
        }
    }
}

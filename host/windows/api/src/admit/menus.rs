//! The menus that buttons open (LLP 1271.005 D7 and D13).
use super::{literal, Report};
use exact_core_plan::{
    native_tables::{is_popover_hide_action, is_popover_show_action, is_popover_toggle_action},
    node_bindings, AdmissionSite, BindingKey,
};
use exact_plan::{BindingsRow, NodesId, NodesRow, Plan};
use exact_plan_analysis::arguments::popover_commands;
use exact_schema::{NodeType, PositionArea, PropId};
use std::collections::BTreeSet;

/// What a button outside the page and the button of a menu read, and the menus themselves.
pub(super) const MENU: &[PropId] = {
    use PropId::*;
    &[
        MenuPlacement,
        Title,
        Popovertarget,
        Popovertargetaction,
        Popover,
        AccessibilityHasPopup,
        PositionAnchor,
        ContextPopover,
    ]
};

/// The menus of a plan, by the `id` that a button names.
#[derive(Default)]
pub(super) struct Menus<'a> {
    /// Those that icons in the notification area open.
    icons: BTreeSet<&'a str>,
    /// Those that buttons in the page, secondary clicks and actions open.
    page: BTreeSet<&'a str>,
    /// A menu row names this submenu.
    submenus: BTreeSet<&'a str>,
    /// An opener in the page computes the name, as each row of a list does.
    computed: bool,
    /// The menus and panels that buttons on the page and actions can open.
    roots: BTreeSet<NodesId>,
    /// Whether an action opens a popover by a computed name.
    commanded: bool,
}

fn bound(plan: &Plan, node: &NodesRow, prop: PropId) -> bool {
    node_bindings(plan, node).any(|b| b.is_prop(prop))
}

fn hides(plan: &Plan, node: &NodesRow) -> bool {
    literal(plan, node, PropId::Popovertargetaction).is_some_and(is_popover_hide_action)
}

fn button(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Pressable as u8
        || node.node_type == NodeType::Control as u8
            && literal(plan, node, PropId::Type) == Some("button")
}

/// Whether the element is a hint that `interestfor` opens.
pub(super) fn hint(plan: &Plan, node: &NodesRow, named: &BTreeSet<&str>) -> bool {
    let text = |prop| literal(plan, node, prop);
    text(PropId::Id).is_some_and(|id| named.contains(id))
        && match text(PropId::Popover) {
            Some("manual") => text(PropId::AccessibilityRole) == Some("tooltip"),
            kind => kind == Some("hint"),
        }
}

fn placed(plan: &Plan, node: &NodesRow) -> bool {
    literal(plan, node, PropId::MenuPlacement) == Some("status")
}

fn menu(plan: &Plan, node: &NodesRow) -> bool {
    literal(plan, node, PropId::AccessibilityRole) == Some("menu")
        && bound(plan, node, PropId::Popover)
}

/// The elements around this one.
fn around<'p>(plan: &'p Plan, node: &NodesRow) -> impl Iterator<Item = NodesRow> + 'p {
    let ids = exact_core_plan::ancestor_nodes(plan, node.parent, node.arm);
    ids.into_iter().map(|id| plan.node(id))
}

impl<'a> Menus<'a> {
    pub(super) fn read(plan: &'a Plan) -> Self {
        let mut menus = Self::default();
        for node in plan.nodes.iter() {
            if bound(plan, &node, PropId::ContextPopover) {
                match literal(plan, &node, PropId::ContextPopover) {
                    // An empty name opens nothing.
                    Some("") => {}
                    Some(id) => drop(menus.page.insert(id)),
                    None => menus.computed = true,
                }
            }
            let names = bound(plan, &node, PropId::Popovertarget);
            if !names || hides(plan, &node) {
                continue;
            }
            match literal(plan, &node, PropId::Popovertarget) {
                Some(id) if placed(plan, &node) => drop(menus.icons.insert(id)),
                Some(id) if around(plan, &node).any(|n| menu(plan, &n)) => {
                    menus.submenus.insert(id);
                }
                Some(id) => drop(menus.page.insert(id)),
                None => menus.computed = true,
            }
        }
        for command in popover_commands(plan).iter().filter(|c| !c.hides) {
            match command.target {
                Some(id) => drop(menus.page.insert(id)),
                None => menus.commanded = true,
            }
        }
        for (index, node) in plan.nodes.iter().enumerate() {
            if matches!(
                literal(plan, &node, PropId::Popover),
                Some("auto" | "manual")
            ) && literal(plan, &node, PropId::AccessibilityRole) != Some("tooltip")
                && !menus.icon(plan, &node)
            {
                menus.roots.insert(NodesId(index as u32));
            }
        }
        menus
    }

    /// Whether an icon opens this menu.
    fn icon(&self, plan: &Plan, node: &NodesRow) -> bool {
        literal(plan, node, PropId::Id).is_some_and(|id| self.icons.contains(id))
    }

    pub(super) fn holds(&self, root: NodesId) -> bool {
        self.roots.contains(&root)
    }

    /// Whether a button or an action opens the popover of this element.
    fn opens(&self, plan: &Plan, node: &NodesRow) -> bool {
        self.names(plan, node) || self.commanded && bound(plan, node, PropId::Id)
    }

    /// The same without the computed names in actions, which open no hint.
    fn names(&self, plan: &Plan, node: &NodesRow) -> bool {
        match literal(plan, node, PropId::Id) {
            Some(id) => {
                self.icons.contains(id)
                    || self.page.contains(id)
                    || self.submenus.contains(id)
                    || self.computed
            }
            None => (self.computed || !self.page.is_empty()) && bound(plan, node, PropId::Id),
        }
    }

    /// Whether some element is a popover that a button can name by `id`, or by a computed one. A
    /// computed `id` of a menu can be any name.
    fn named(&self, plan: &Plan, id: Option<&str>, system: bool) -> bool {
        (!system && id.is_some_and(|id| self.icons.contains(id))) || self.on_page(plan, id, system)
    }

    /// The same for the popovers of the page alone.
    fn on_page(&self, plan: &Plan, id: Option<&str>, system: bool) -> bool {
        let mut roots = self.roots.iter().map(|&root| plan.node(root));
        roots.any(|root| {
            (!system || menu(plan, &root))
                && match literal(plan, &root, PropId::Id) {
                    Some(own) => id.is_none_or(|id| id == own),
                    None => bound(plan, &root, PropId::Id),
                }
        })
    }
}

impl Report<'_> {
    /// Whether the element is inside a menu that a button of the page opens.
    fn in_menu(&self, node: &NodesRow) -> bool {
        !self.menus.roots.is_empty()
            && exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm)
                .iter()
                .any(|&id| self.menus.holds(id) && menu(self.plan, &self.plan.node(id)))
    }

    /// Whether the system's menu leaves out this element of a menu in the page.
    pub(super) fn unlisted(&self, kind: NodeType, node: &NodesRow) -> bool {
        if !self.in_menu(node) {
            return false;
        }
        match kind {
            _ if bound(self.plan, node, PropId::Href) => true,
            NodeType::Image
                if node_bindings(self.plan, node)
                    .find(|b| b.is_prop(PropId::ImageSource))
                    .and_then(|b| {
                        exact_core_plan::binding_closed_values(self.plan, &b, |v| {
                            v.as_str()?.starts_with("symbol:").then_some(())
                        })
                    })
                    .is_some() =>
            {
                !around(self.plan, node).any(|n| button(self.plan, &n))
            }
            NodeType::Text => !around(self.plan, node).any(|n| button(self.plan, &n)),
            NodeType::View | NodeType::ScrollView => self.acts(node),
            _ => !button(self.plan, node),
        }
    }

    /// Whether each popover command names a popover and, as its source, an element of the page.
    pub(super) fn popover_commands(&mut self) {
        let plan = self.plan;
        let has = |id: &str| {
            plan.nodes
                .iter()
                .any(|node| match literal(plan, &node, PropId::Id) {
                    Some(own) => own == id,
                    None => bound(plan, &node, PropId::Id),
                })
        };
        for command in popover_commands(plan) {
            if !self.menus.on_page(plan, command.target, false) {
                self.refuse(TARGET.into(), None);
            } else if command.source.is_some_and(|id| !has(id)) {
                self.refuse(SOURCE.into(), None);
            } else if command.range && !self.plain_fields(command.source) {
                self.refuse(RANGE_OF_SOURCE.into(), None);
            }
        }
    }

    /// Whether each element with this `id` is a field whose text a popover can point at. An
    /// element whose `id` is computed can have it too. The window opens nothing at one that is no
    /// field, but it cannot tell a search field from a plain one.
    fn plain_fields(&self, source: Option<&str>) -> bool {
        let plan = self.plan;
        let plain = |node: &NodesRow| {
            // A `color` input is a button here.
            exact_core_plan::hears_paste(plan, node)
                && !exact_core_plan::color_input(plan, node)
                && !bound(plan, node, PropId::Atoms)
                && matches!(
                    (
                        bound(plan, node, PropId::Markup),
                        literal(plan, node, PropId::Markup)
                    ),
                    (false, _) | (_, Some("none"))
                )
        };
        let own = |node: &NodesRow| literal(plan, node, PropId::Id);
        let mut found = false;
        plan.nodes.iter().all(|node| {
            let named = own(&node).is_some();
            if !bound(plan, &node, PropId::Id) || named && own(&node) != source {
                return true;
            }
            let plain = plain(&node);
            found |= plain;
            plain || !named && node.node_type != NodeType::TextInput as u8
        }) && found
    }

    /// Check one of [`MENU`].
    pub(super) fn menu(&mut self, node: &NodesRow, b: &BindingsRow, site: AdmissionSite) {
        let (plan, menus) = (self.plan, &self.menus);
        let text = |prop| literal(plan, node, prop);
        let has = |prop: PropId| b.is_prop(prop);
        let icon = placed(plan, node);
        let tip = hint(plan, node, &self.hints);
        let shared = |id: Option<&str>| {
            id.is_some_and(|id| {
                menus.icons.contains(id) && (menus.page.contains(id) || menus.submenus.contains(id))
            })
        };
        let refused = if has(PropId::MenuPlacement) {
            // The compiler accepts only a literal place that a system can have.
            None
        } else if has(PropId::Title) {
            (!icon).then_some(TITLE)
        } else if has(PropId::Popover) {
            let id = text(PropId::Id);
            let nested = around(plan, node).any(|n| menu(plan, &n));
            let submenu = id.is_some_and(|id| menus.submenus.contains(id));
            let system = menu(plan, node) && text(PropId::Popover) == Some("auto");
            let panel = !menu(plan, node)
                && text(PropId::AccessibilityRole) != Some("tooltip")
                && matches!(text(PropId::Popover), Some("auto" | "manual"));
            // `showModal` can be all that opens a dialog, by its `id`.
            let opens = menus.opens(plan, node)
                || text(PropId::SemanticTag) == Some("dialog") && bound(plan, node, PropId::Id);
            match () {
                _ if tip && !menus.names(plan, node) => None,
                _ if shared(id) => Some(SHARED),
                _ if nested && !submenu => Some(NESTED),
                _ if system && opens => None,
                _ if panel && !submenu && !menus.icon(plan, node) && opens => None,
                _ => Some(POPOVER),
            }
        } else if has(PropId::ContextPopover) {
            let id = text(PropId::ContextPopover);
            let field = node.node_type == NodeType::TextInput as u8
                && !exact_core_plan::color_input(plan, node);
            let run = node.node_type == NodeType::Text as u8
                && around(plan, node).any(|n| n.node_type == NodeType::Text as u8);
            let closed = |n: &NodesRow| menu(plan, n) || hint(plan, n, &self.hints);
            if field || run || icon || closed(node) || around(plan, node).any(|n| closed(&n)) {
                Some(CONTEXT_PLACE)
            } else {
                // An empty name opens nothing, also not the menu of an element around this one.
                (id != Some("") && !menus.on_page(plan, id, true)).then_some(CONTEXT)
            }
        } else if has(PropId::PositionAnchor) {
            match tip {
                true => Some(HINT_ANCHOR),
                false => menus.icon(plan, node).then_some(ICON_ANCHOR),
            }
        } else if has(PropId::AccessibilityHasPopup) {
            let opens = bound(plan, node, PropId::Popovertarget) && !hides(plan, node);
            let menu = text(PropId::AccessibilityHasPopup) == Some("menu");
            (!opens || !menu).then_some(HAS_POPUP)
        } else {
            let target = text(PropId::Popovertarget);
            let closes = hides(plan, node);
            let submenu = !closes && around(plan, node).any(|n| menu(plan, &n));
            let opens = text(PropId::Popovertargetaction).is_some_and(|action| {
                is_popover_show_action(action) || is_popover_toggle_action(action)
            });
            let known = bound(plan, node, PropId::Popovertarget)
                && match opens {
                    true => menus.on_page(plan, target, false),
                    false => menus.named(plan, target, submenu),
                };
            let action = bound(plan, node, PropId::Popovertargetaction);
            if submenu
                && !action
                && (!known || !self.in_menu(node) || target.is_none() || self.acts(node))
            {
                Some(SUBMENU)
            } else {
                let works = if closes {
                    !icon
                } else if action {
                    opens && !icon && !submenu && button(plan, node)
                } else {
                    icon || button(plan, node)
                };
                (!known || !works).then_some(POPOVER)
            }
        };
        if let Some(message) = refused {
            self.refuse(message.into(), Some(site));
        }
    }

    /// Whether a hint or a menu gets a `position-area` that the system can follow.
    pub(super) fn placement(&mut self, b: &BindingsRow, site: AdmissionSite) {
        let place = exact_core_plan::literal_value(self.plan, b);
        let place = place.and_then(|v| PositionArea::from_name(v.as_str()?.trim()));
        if place.is_none() {
            self.refuse(PLACE.into(), Some(site));
        }
    }
}

const TITLE: &str =
    "Windows shows a `title` only for a button with `-exact-menu=\"status\"`. Use `aria-label` to name an element.";

const POPOVER: &str =
    "On Windows, give a panel an `id` and `popover=\"auto\"` or `popover=\"manual\"` and name it in a button's `popovertarget` or in `showPopover`. A system menu needs `popover=\"auto\"` and `role=\"menu\"`. To close one, use `popovertargetaction=\"hide\"`.";

const CONTEXT: &str =
    "On Windows, give `contextPopover` the `id` of an element with `popover=\"auto\"` and `role=\"menu\"`. It does not open a panel or the menu of an icon in the notification area.";

const CONTEXT_PLACE: &str =
    "Windows opens no `contextPopover` on a text field, which has a menu of its own, on a `text` inside another `text`, on or in a hint or a system menu, or on an icon in the notification area. Put it on the element around the field or the outer `text`.";

const TARGET: &str =
    "On Windows, give `showPopover`, `togglePopover` and `hidePopover` the `id` of an element with `popover=\"auto\"` or `popover=\"manual\"`. They do not act on the menu of an icon in the notification area.";

const SOURCE: &str =
    "No element has the `id` that `source` names. Give the element beside which the popover opens that `id`.";

const RANGE_OF_SOURCE: &str =
    "On Windows, `selectionStart` and `selectionEnd` need the `id` of a plain text `input` or `textarea` as `source`. Remove them for a password or a search field, a field with `markup` or `atoms` and any other element, or pass `sourceRect` with a rectangle in it. If another such field has a computed `id`, give that field a constant one.";

pub(super) const TOGGLE: &str =
    "Windows delivers `toggle` from a panel or a menu that the page opens. Remove it from a hint and the menu of a status icon.";

const SUBMENU: &str =
    "On Windows, a submenu needs a button without a `press` in a page menu. Give its `popovertarget` the literal id of another `role=\"menu\"` popover. Keep the menu of a status icon flat.";

const SHARED: &str =
    "On Windows give the menu of an icon in the notification area and the menu of a button in the page each an `id` and rows of its own.";

const NESTED: &str =
    "To open a menu inside a menu on Windows, name it in the `popovertarget` of a button in the outer menu. Keep the menu of a status icon flat.";

pub(super) const PART: &str =
    "Windows shows only buttons and `hr` lines in a menu. Write each row as a `button` with text or an `aria-label` and an optional symbol, or remove `role=\"menu\"` to show a panel with fields, pictures and links.";

const HINT_ANCHOR: &str =
    "Windows opens a hint at the element with `interestfor`. Remove `position-anchor`.";

const ICON_ANCHOR: &str =
    "Windows opens the menu of an icon in the notification area at the icon. Remove `position-anchor`.";

const HAS_POPUP: &str =
    "Windows needs a literal `aria-haspopup=\"menu\"` on the button whose `popovertarget` opens the menu. Remove it from other elements.";

const PLACE: &str =
    "Windows needs a literal `position-area` on a hint, menu or panel, such as `bottom` or `right`.";

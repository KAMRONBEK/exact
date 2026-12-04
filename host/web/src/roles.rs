//! ARIA roles and the list semantics projected by the web host.

use super::document::{navigable, Source};
use super::element::tag_of;
use exact_kernel::{NodeFacts, PropId, PropValue, ViewId, ARIA_ROLES};

/// The ARIA role an element has natively (HTML-AAM), which a page must not
/// restate: a button's `button`, a checkbox's `checkbox`, a link's `link`, a
/// single select's `combobox` (a restated one makes an accessibility checker
/// demand `aria-expanded`, which the native control never carries). `attr`
/// reads the element's other attributes. The JS target applies the same rule
/// to the attributes it writes ahead of time (host/web-js/src/rows.rs).
pub fn implicit_role<'a>(
    element: &str,
    attr: impl Fn(&str) -> Option<&'a str>,
) -> Option<&'static str> {
    match (element, attr("type")) {
        ("button", _) => Some("button"),
        ("input", Some("checkbox")) => Some("checkbox"),
        ("input", Some("radio")) => Some("radio"),
        ("a", _) if attr("href").is_some() => Some("link"),
        ("progress", _) => Some("progressbar"),
        ("select", _) if attr("multiple").is_none() => Some("combobox"),
        _ => None,
    }
}

fn role(node: &NodeFacts<'_>) -> Option<&'static str> {
    let value = node.props.str(PropId::AccessibilityRole)?;
    value
        .split(['\t', '\n', '\x0c', '\r', ' '])
        .find_map(|word| {
            ARIA_ROLES
                .iter()
                .copied()
                .find(|r| r.eq_ignore_ascii_case(word))
        })
}

pub(super) fn list_item_role(owner: &NodeFacts<'_>, row: Option<&NodeFacts<'_>>) -> &'static str {
    list_item_role_for(list_owner_role(owner), row.and_then(role))
}

fn list_owner_role(owner: &NodeFacts<'_>) -> Option<&'static str> {
    match owner.props.str(PropId::AccessibilityRole) {
        Some(_) => role(owner),
        None => Some("list"),
    }
}

fn list_item_role_for(owner: Option<&str>, row: Option<&str>) -> &'static str {
    if matches!(owner, Some("list" | "directory")) && row != Some("listitem") {
        "listitem"
    } else {
        "presentation"
    }
}

fn native_menu_item(node: &NodeFacts<'_>, tag: &str) -> bool {
    match tag {
        "button" => true,
        "a" => node.props.link().is_some_and(navigable),
        _ => false,
    }
}

// A nested layer or item ends the outer menu's ownership, as in lists.js.
pub(super) fn menu_for_children(node: &NodeFacts<'_>, tag: &str, menu: bool) -> bool {
    let written = node.props.str(PropId::AccessibilityRole);
    written == Some("menu")
        || menu
            && !written.is_some_and(|r| r.starts_with("menuitem"))
            && node.props.get(PropId::Popover).is_none()
            && tag != "dialog"
            && !native_menu_item(node, tag)
}

fn row_role(node: &NodeFacts<'_>, in_button: bool, menu: bool) -> (Option<&'static str>, bool) {
    let tag = tag_of(node, in_button);
    let written = node.props.str(PropId::AccessibilityRole);
    let implicit = implicit_role(tag, |name| match name {
        "type" => node.props.str(PropId::Type),
        "href" => node.props.link(),
        _ => None,
    });
    let menu_item =
        menu && native_menu_item(node, tag) && (written.is_none() || written == implicit);
    let role = if menu_item {
        Some("menuitem")
    } else {
        role(node)
            .or(implicit)
            .or_else(|| (tag == "article").then_some("article"))
    };
    (role, menu_item)
}

fn named_swipe_content<'a>(
    src: &'a impl Source,
    parent: ViewId,
    name: &str,
    remaining_depth: u32,
    menu: bool,
    in_button: bool,
) -> Option<(NodeFacts<'a>, bool, bool)> {
    if remaining_depth == 0 {
        return None;
    }
    src.children(parent).iter().find_map(|&id| {
        let child = src.facts(id)?;
        if child.props.str(PropId::ListItemKey).is_some() {
            // A nested virtual row owns its own position.
            return None;
        }
        if child.props.str(PropId::Id) == Some(name) {
            return Some((child, menu, in_button));
        }
        let tag = tag_of(&child, in_button);
        let menu = menu_for_children(&child, tag, menu);
        named_swipe_content(
            src,
            id,
            name,
            remaining_depth - 1,
            menu,
            in_button || tag == "button",
        )
    })
}

fn role_bearer(
    wrapper: ViewId,
    owner_role: Option<&str>,
    wrapper_role: &str,
    row: Option<(ViewId, (Option<&str>, bool))>,
    swipe: Option<(ViewId, (Option<&str>, bool))>,
) -> Option<ViewId> {
    if wrapper_role == "listitem" {
        return Some(wrapper);
    }
    let roles: &[&str] = match owner_role? {
        "list" | "directory" => &["listitem"],
        "listbox" => &["option"],
        "menu" | "menubar" => &["menuitem", "menuitemcheckbox", "menuitemradio"],
        "grid" => &["row"],
        "tablist" => &["tab"],
        "radiogroup" => &["radio"],
        "feed" => &["article"],
        _ => return None,
    };
    [row, swipe]
        .into_iter()
        .flatten()
        .find_map(|(id, (r, _))| r.is_some_and(|r| roles.contains(&r)).then_some(id))
}

const POSITION_ATTRS: [&str; 2] = ["aria-posinset", "aria-setsize"];
type Attr = (String, Option<String>);

#[derive(Clone, Copy)]
pub(super) struct RowProjection {
    menu_item: Option<ViewId>,
    position: Option<(ViewId, i64, i64)>,
}

impl RowProjection {
    pub(super) fn apply(mut self, id: ViewId, attrs: &mut Vec<Attr>) -> Option<Self> {
        if self.menu_item == Some(id) {
            debug_assert!(!attrs.iter().any(|(name, _)| name == "role"));
            attrs.push(("role".into(), Some("menuitem".into())));
            attrs.push(("data-exact-menuitem".into(), None));
            self.menu_item = None;
        }
        if let Some((view, position, count)) = self.position {
            if view == id {
                attrs.retain(|(name, _)| !POSITION_ATTRS.contains(&name.as_str()));
                for (name, value) in POSITION_ATTRS.into_iter().zip([position, count]) {
                    attrs.push((name.into(), Some(value.to_string())));
                }
                attrs.push(("data-exact-list-position".into(), None));
                self.position = None;
            }
        }
        (self.menu_item.is_some() || self.position.is_some()).then_some(self)
    }
}

/// Keep the runner's props for the live batch and project the position onto the HTML role bearer.
pub(super) fn virtual_row(
    src: &impl Source,
    wrapper: &NodeFacts<'_>,
    owner: &NodeFacts<'_>,
    in_menu: bool,
    in_button: bool,
    attrs: &mut Vec<Attr>,
) -> Option<RowProjection> {
    let owner_role = list_owner_role(owner);
    let row = src
        .children(wrapper.id)
        .first()
        .and_then(|&id| src.facts(id));
    let wrapper_role = list_item_role_for(owner_role, row.as_ref().and_then(role));
    attrs.retain_mut(|(name, value)| {
        if name == "role" {
            *value = Some(wrapper_role.into());
        }
        !POSITION_ATTRS.contains(&name.as_str())
    });
    let row_info = row
        .as_ref()
        .map(|r| (r.id, row_role(r, in_button, in_menu)));
    let swipe_info = row.as_ref().and_then(|r| {
        let name = r
            .props
            .str(PropId::SwipeContent)
            .filter(|s| !s.is_empty())?;
        let row_tag = tag_of(r, in_button);
        let (content, content_menu, content_in_button) = named_swipe_content(
            src,
            r.id,
            name,
            exact_kernel::MAX_DEPTH,
            menu_for_children(r, row_tag, in_menu),
            in_button || row_tag == "button",
        )?;
        Some((
            content.id,
            row_role(&content, content_in_button, content_menu),
        ))
    });
    let menu_item = row_info
        .and_then(|(id, (_, item))| item.then_some(id))
        .or_else(|| swipe_info.and_then(|(id, (_, item))| item.then_some(id)));
    let position = match (
        wrapper.props.get(PropId::AccessibilityPosInSet),
        wrapper.props.get(PropId::AccessibilitySetSize),
    ) {
        (Some(PropValue::Int(position)), Some(PropValue::Int(count))) => {
            debug_assert!((1..=*count).contains(position));
            role_bearer(wrapper.id, owner_role, wrapper_role, row_info, swipe_info)
                .map(|view| (view, *position, *count))
        }
        _ => None,
    };
    (menu_item.is_some() || position.is_some()).then_some(RowProjection {
        menu_item,
        position,
    })
}

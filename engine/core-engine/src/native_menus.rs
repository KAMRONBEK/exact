//! Resolve menus within a parent or navigation entry. Authored ids
//! can repeat across visits, including the ids of submenu actions.
use super::*;

pub(super) const POPOVER_ERR: &str =
    "UIKit requires a named popover, alert dialog, button menu or link menu";

#[derive(Default)]
pub(super) struct Menus {
    pub panels: BTreeSet<u32>,
    pub openers: BTreeMap<u32, u32>,
    /// Action node to DialogPart kind (4 dismisses, 6 stays open).
    pub actions: BTreeMap<u32, u32>,
    /// Rows that open a dialog.
    pub dialogs: BTreeSet<u32>,
    /// Buttons and rows that open a menu on a hold.
    holds: BTreeMap<u32, u32>,
    /// The menus of a navigation entry.
    entries: Named,
}

/// Menus by the node they belong to and their name. Two of one name leave none.
type Named = BTreeMap<Option<u32>, BTreeMap<String, Option<u32>>>;

fn find(menus: &Named, at: Option<u32>, name: &Text) -> Option<Option<u32>> {
    let menus = menus.get(&at)?;
    name.with_str(|name| menus.get(name).copied())
}

fn route(reader: &ReaderProjection, node: u32) -> Option<u32> {
    let mut id = reader.resolve(node)?;
    loop {
        let row = reader.get(id)?;
        if row
            .properties
            .string(StringProperty::NavigationKey)
            .is_some()
        {
            return Some(row.number);
        }
        id = row.layout?.parent?;
    }
}

pub(super) fn parent(reader: &ReaderProjection, node: u32) -> Option<u32> {
    let slot = reader.get(reader.resolve(node)?)?.layout?.parent?;
    Some(reader.get(slot)?.number)
}

pub(super) fn preview(props: &Properties) -> bool {
    props.carried().is_some_and(|c| {
        matches!(
            c.get(PropId::ContextPreview as u16),
            Some(Value::Bool(true))
        )
    })
}

pub(super) fn context_id(props: &Properties) -> Option<Text> {
    let columns = props.carried()?;
    let Value::Str(name) = columns.get(PropId::ContextPopover as u16)? else {
        return None;
    };
    (!name.with_str(str::is_empty)).then(|| name.clone())
}

fn points_to(props: &Properties, name: &Text) -> bool {
    props.carried().is_some_and(|c| {
        c.get(PropId::Commandfor as u16).is_none()
            && matches!(c.get(PropId::Popovertarget as u16), Some(Value::Str(id)) if id == name)
    })
}

fn opens_dialog(props: &Properties) -> bool {
    props.carried().is_some_and(|c| {
        c.get(PropId::Commandfor as u16).is_some()
            && c.get(PropId::Popovertarget as u16).is_none()
            && c.get(PropId::Popovertargetaction as u16).is_none()
            && matches!(c.get(PropId::Command as u16), Some(Value::Str(command))
                if command.with_str(exact_core_plan::native_tables::is_show_modal_command))
    })
}

/// A section holds no text but the one its `aria-labelledby` names.
fn names_section(reader: &ReaderProjection, section: u32, text: u32) -> bool {
    let row = |node| reader.resolve(node).and_then(|id| reader.get(id));
    row(section).zip(row(text)).is_some_and(|(section, text)| {
        crate::carried::owned_text(&section.properties, PropId::AccessibilityLabelledBy)
            .is_some_and(|name| {
                text.properties
                    .string(StringProperty::Id)
                    .is_some_and(|id| id == name.as_str())
            })
    })
}

/// UIKit's order for the rows of the menu this trigger opens.
pub(super) fn menu_order(props: &Properties) -> u32 {
    let columns = props.carried();
    match columns
        .as_ref()
        .and_then(|c| c.get(PropId::MenuOrder as u16))
    {
        Some(Value::Str(order)) if *order == "fixed" => 1,
        Some(Value::Str(order)) if *order == "priority" => 2,
        _ => 0,
    }
}

impl Dialogs {
    pub(super) fn menus<'a>(
        &self,
        reader: &ReaderProjection,
        sides: &Sides,
        item_at: impl Fn(u32) -> Result<&'a exact_scene::Item, String>,
        list_menu: impl Fn(u32, &Text) -> Option<u32>,
    ) -> Result<Menus, String> {
        let mut result = Menus::default();
        let mut menus = BTreeSet::new();
        // Each submenu, with a menu that opens it.
        let mut submenus = BTreeSet::new();
        let mut closing = Vec::new();
        for (&node, root) in &self.roots {
            if !exact_core_plan::native_tables::uikit_refuses_popover_root(
                root.popover,
                root.kind != 3,
            ) {
                continue;
            }
            let name = root.id.as_ref().ok_or(POPOVER_ERR)?;
            let props = &self.parts.get(&node).ok_or(POPOVER_ERR)?.0;
            if !name.with_str(str::is_empty)
                && props.string(StringProperty::RoleTokens).is_none_or(|role| {
                    role.with_str(exact_core_plan::native_tables::uikit_panel_role)
                })
                && matches!(props.carried().as_ref().and_then(|c| c.get(PropId::Popover as u16)), Some(Value::Str(mode)) if mode.with_str(exact_core_plan::native_tables::uikit_panel_mode))
            {
                result.panels.insert(node);
                continue;
            }
            if !UIKIT_BAR_MENUS
                || name.with_str(str::is_empty)
                || !props
                    .string(StringProperty::RoleTokens)
                    .is_some_and(|r| r == "menu")
                || !matches!(props.carried().as_ref().and_then(|c|c.get(PropId::Popover as u16)),Some(Value::Str(mode)) if *mode=="auto")
            {
                return Err(POPOVER_ERR.into());
            }
            menus.insert(node);
            let children = &item_at(node)?.children;
            // A section adds its rows to the menu. Its text is the title.
            let role = |id: u32| {
                sides
                    .roles
                    .get(&u64::from(id))
                    .map_or(0, |(row, _)| row.role)
            };
            let mut rows = Vec::new();
            for &child in children {
                if role(child) != exact_scene::Role::Group as u32 {
                    rows.push(child);
                    continue;
                }
                for &row in &item_at(child)?.children {
                    if item_at(row)?.node.kind != Kind::Text as u32 {
                        rows.push(row);
                    } else if !names_section(reader, child, row) {
                        return Err(POPOVER_ERR.into());
                    }
                }
            }
            let mut has_preview = false;
            for &child in &rows {
                if self.roots.contains_key(&child)
                    || role(child) == exact_scene::Role::Separator as u32
                {
                    continue;
                }
                let (p, input) = self.parts.get(&child).ok_or(POPOVER_ERR)?;
                let kind = item_at(child)?.node.kind;
                if kind != Kind::Button as u32 && kind != Kind::Pressable as u32 {
                    return Err(POPOVER_ERR.into());
                }
                let columns = p.carried();
                if !preview(p)
                    && input.press
                    && [
                        exact_scene::Role::Menuitem,
                        exact_scene::Role::Menuitemcheckbox,
                        exact_scene::Role::Menuitemradio,
                    ]
                    .iter()
                    .any(|&r| role(child) == r as u32)
                    && [
                        PropId::Popovertarget,
                        PropId::Popovertargetaction,
                        PropId::Commandfor,
                        PropId::Command,
                    ]
                    .iter()
                    .all(|&id| columns.as_ref().and_then(|c| c.get(id as u16)).is_none())
                {
                    result.actions.insert(child, 6);
                    continue;
                }
                let columns = columns.ok_or(POPOVER_ERR)?;
                let action = columns.get(PropId::Popovertargetaction as u16);
                if preview(p) {
                    if has_preview
                        || !input.press
                        || parent(reader, child) != Some(node)
                        || action.is_some()
                        || [
                            PropId::Popovertarget,
                            PropId::Commandfor,
                            PropId::Command,
                            PropId::ContextPopover,
                        ]
                        .iter()
                        .any(|&key| columns.get(key as u16).is_some())
                    {
                        return Err(POPOVER_ERR.into());
                    }
                    has_preview = true;
                    result.actions.insert(child, 4);
                    continue;
                }
                if opens_dialog(p) {
                    result.dialogs.insert(child);
                    continue;
                }
                if input.press {
                    if !matches!(action, Some(Value::Str(a)) if a.with_str(exact_core_plan::native_tables::is_popover_hide_action))
                    {
                        return Err(POPOVER_ERR.into());
                    }
                    closing.push((node, child, p));
                    continue;
                }
                if action.is_some() {
                    return Err(POPOVER_ERR.into());
                }
                // A submenu is inside its menu or beside it, so each visit and row has its own.
                let around = parent(reader, node).ok_or(POPOVER_ERR)?;
                let mut targets = rows
                    .iter()
                    .chain(&item_at(around)?.children)
                    .copied()
                    .filter(|id| {
                        let name = self.roots.get(id).and_then(|root| root.id.as_ref());
                        name.is_some_and(|name| points_to(p, name))
                    });
                let target = targets.next().ok_or(POPOVER_ERR)?;
                if targets.next().is_some() {
                    return Err(POPOVER_ERR.into());
                }
                submenus.insert((target, node));
                result.openers.insert(child, target);
            }
        }
        let opened: BTreeSet<_> = submenus.iter().map(|&(target, _)| target).collect();
        if !opened.is_subset(&menus) || submenus.iter().any(|(_, menu)| opened.contains(menu)) {
            return Err(POPOVER_ERR.into());
        }
        // UIKit closes the whole menu after a choice, whether the row hides its own menu or the
        // one that opened it. The row that opens a submenu can be away.
        for (node, child, props) in closing {
            let hides = |menu| {
                let name = self.roots[&menu].id.as_ref();
                name.is_some_and(|name| points_to(props, name))
            };
            let mut openers = submenus
                .range((node, 0)..=(node, u32::MAX))
                .map(|&(_, menu)| menu)
                .peekable();
            if !hides(node) && openers.peek().is_some() && !openers.any(hides) {
                return Err(POPOVER_ERR.into());
            }
            result.actions.insert(child, 4);
        }
        if !UIKIT_BAR_MENUS {
            return Ok(result);
        }
        let mut beside = Named::new();
        for &node in &menus {
            let name = self.roots[&node].id.as_ref().ok_or(POPOVER_ERR)?;
            let add = |menus: &mut Named, at| {
                let menus = menus.entry(at).or_default();
                let menu = menus.entry(name.with_str(str::to_owned));
                menu.and_modify(|menu| *menu = None).or_insert(Some(node));
            };
            add(&mut beside, parent(reader, node));
            add(&mut result.entries, route(reader, node));
        }
        for (&id, (props, input)) in &self.parts {
            if input.suppress_menu {
                continue;
            }
            let press = &input.press;
            // A row aims its shared menu on a hold, whether or not it handles a tap.
            if let Some(name) = context_id(props) {
                let row = &item_at(id)?.node;
                if (row.kind == Kind::Box as u32 || row.kind == Kind::Scroll as u32)
                    && row.flags & exact_scene::flag::NATIVECONTEXTMENU != 0
                {
                    let target = match list_menu(id, &name).filter(|target| menus.contains(target))
                    {
                        Some(target) => target,
                        None => result.nearest(reader, id, &name)?.ok_or(POPOVER_ERR)?,
                    };
                    result.holds.insert(id, target);
                    continue;
                }
            }
            // A button with an action keeps its menu for a hold.
            let key = if *press {
                PropId::ContextPopover
            } else {
                PropId::Popovertarget
            };
            let columns = props.carried();
            let Some(Value::Str(name)) = columns
                .as_ref()
                .filter(|c| {
                    let none = |key| c.get(key as u16).is_none();
                    none(PropId::Commandfor)
                        && c.get(PropId::Popovertargetaction as u16).is_none_or(|action| {
                            matches!(action, Value::Str(s) if s.with_str(exact_core_plan::native_tables::is_popover_show_action))
                        })
                        && (!press
                            || none(PropId::Popovertarget)
                                && props.string(StringProperty::Href).is_none())
                })
                .and_then(|c| c.get(key as u16))
            else {
                continue;
            };
            if result.openers.contains_key(&id) {
                continue;
            }
            // Two boxes of a page can each have a button and a menu of one name. The menu of a bar
            // button can also be a child of the entry.
            let own = find(&beside, parent(reader, id), name);
            let bar = sides.chrome_items.get(&u64::from(id));
            let bar = bar
                .filter(|_| own.is_none())
                .and_then(|(item, _)| find(&beside, Some(item.route), name));
            let menu = match own.or(bar) {
                Some(menu) => menu.ok_or(POPOVER_ERR)?,
                None => match result.nearest(reader, id, name)? {
                    Some(menu) => menu,
                    None => continue,
                },
            };
            let kind = item_at(id)?.node.kind;
            let button = kind == Kind::Button as u32
                || kind == Kind::Pressable as u32
                    && props
                        .string(StringProperty::RoleTokens)
                        .is_some_and(|role| role == "button" || *press && role == "tab");
            if bar.is_none() && !button {
                return Err(POPOVER_ERR.into());
            }
            let openers = if *press {
                &mut result.holds
            } else {
                &mut result.openers
            };
            openers.insert(id, menu);
        }
        Ok(result)
    }
}

impl Menus {
    /// The menu of that name in the navigation entry of `node`, else in the closest entry around
    /// it. The menus of other entries are out of reach.
    fn nearest(
        &self,
        reader: &ReaderProjection,
        node: u32,
        name: &Text,
    ) -> Result<Option<u32>, String> {
        let mut entry = route(reader, node);
        loop {
            if let Some(menu) = find(&self.entries, entry, name) {
                return menu.ok_or_else(|| POPOVER_ERR.into()).map(Some);
            }
            let Some(inner) = entry else {
                return Ok(None);
            };
            entry = parent(reader, inner).and_then(|around| route(reader, around));
        }
    }

    pub(super) fn resolve(
        &self,
        reader: &ReaderProjection,
        node: u32,
        props: &Properties,
    ) -> Result<Option<exact_scene::ContextMenu>, String> {
        let Some(id) = context_id(props) else {
            return Ok(None);
        };
        let held = self.holds.get(&node);
        if held.is_none() && props.string(StringProperty::Href).is_none() {
            return Err(POPOVER_ERR.into());
        }
        let root = match held {
            Some(&root) => root,
            None => self.nearest(reader, node, &id)?.ok_or(POPOVER_ERR)?,
        };
        Ok(Some(exact_scene::ContextMenu::new(
            node,
            root,
            menu_order(props),
        )))
    }
}

//! Listbox and tree keys (LLP 1172.011 E6).
use crate::{state, Authored, Role, Snapshot};
use alloc::string::String;

#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    Ignore,
    Focus(u32),
    Press,
}

/// The group whose keys move the focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub tree: bool,
    pub horizontal: bool,
    pub rtl: bool,
}

/// What the keys read of an item.
pub trait Items {
    fn state(&self, id: u32) -> u32;
    /// The tree item whose children hold this one.
    fn branch(&self, id: u32) -> Option<u32>;
    /// Whether the label starts with what a person typed, as [`starts`] compares them.
    fn named(&self, id: u32, typed: &str) -> bool;
}

/// Whether `label` starts with `typed`, in any case.
pub fn starts(label: &str, typed: &str) -> bool {
    let mut chars = label.trim_start().chars().flat_map(char::to_lowercase);
    typed.chars().flat_map(char::to_lowercase).all(|c| chars.next() == Some(c))
}

/// The elements of a group: a scene, or the copy of one that a host's page holds.
pub trait Outline {
    fn parent(&self, id: u32) -> Option<u32>;
    fn children(&self, id: u32) -> &[u32];
    fn role(&self, id: u32) -> Option<Role>;
    fn state(&self, id: u32) -> u32;
}

impl Outline for Snapshot {
    fn parent(&self, id: u32) -> Option<u32> {
        Snapshot::parent(self, id)
    }

    fn children(&self, id: u32) -> &[u32] {
        self.item(id).map_or(&[], |item| &item.children)
    }

    fn role(&self, id: u32) -> Option<Role> {
        Snapshot::role(self, id)
    }

    fn state(&self, id: u32) -> u32 {
        self.row::<Authored>(id).map_or(0, |(a, _)| a.state)
    }
}

/// A branch can contain the group or precede it. A divider between the branch
/// and the group does not change their relationship.
pub fn branch(scene: &impl Outline, root: u32, mut id: u32) -> Option<u32> {
    while let Some(container) = scene.parent(id) {
        if container == root {
            break;
        }
        match scene.role(container) {
            Some(Role::Treeitem) => return Some(container),
            Some(Role::Group) => {
                let row = scene.parent(container)?;
                let siblings = scene.children(row);
                let at = siblings.iter().position(|&child| child == container)?;
                if let Some(&branch) =
                    siblings[..at].iter().rev().find(|&&s| scene.role(s) == Some(Role::Treeitem))
                {
                    if siblings[..at].last() == Some(&branch)
                        || scene.state(branch) & state::EXPANDED != 0
                    {
                        return Some(branch);
                    }
                }
            }
            _ => {}
        }
        id = container;
    }
    None
}

struct Applied<'a>(&'a Snapshot, u32);

impl Items for Applied<'_> {
    fn state(&self, id: u32) -> u32 {
        Outline::state(self.0, id)
    }

    fn branch(&self, id: u32) -> Option<u32> {
        branch(self.0, self.1, id)
    }

    fn named(&self, id: u32, typed: &str) -> bool {
        self.0.name_with(id, &mut String::new()).is_some_and(|label| starts(label, typed))
    }
}

/// [`choose`] in a group of the applied scene, whose `Authored` row has the direction.
pub fn choice_key(
    scene: &Snapshot,
    root: u32,
    stops: &[u32],
    focused: u32,
    key: &str,
    typing: bool,
) -> Choice {
    let group = scene.row::<Authored>(root).map(|(row, _)| row);
    let keys = Keys {
        tree: scene.role(root) == Some(Role::Tree),
        horizontal: group.is_some_and(|row| row.state & state::HORIZONTALGROUP != 0),
        rtl: group.is_some_and(|row| row.value & 1 != 0),
    };
    choose(&Applied(scene, root), keys, stops, focused, key, typing)
}

/// The host supplies focusable members in reading order. A prefix extends
/// the search from the current match. A single letter starts after it.
pub fn choose(
    items: &impl Items,
    keys: Keys,
    stops: &[u32],
    focused: u32,
    key: &str,
    typing: bool,
) -> Choice {
    let Some(at) = stops.iter().position(|&id| id == focused) else {
        return Choice::Ignore;
    };
    // A boundary or a missed prefix keeps focus. Only unrelated keys pass through.
    let focus = |id: Option<u32>| Choice::Focus(id.unwrap_or(focused));
    if typing {
        let start = at + usize::from(key.chars().count() == 1);
        let mut order = stops[start..].iter().chain(&stops[..start]).copied();
        return focus(order.find(|&id| items.named(id, key)));
    }
    let forward = match key {
        "Home" => return Choice::Focus(stops[0]),
        "End" => return Choice::Focus(stops[stops.len() - 1]),
        "Space" | "Enter" => return Choice::Press,
        "ArrowDown" | "ArrowUp" if !keys.horizontal => key == "ArrowDown",
        "ArrowLeft" | "ArrowRight" if keys.tree => {
            let open = (key == "ArrowRight") != keys.rtl;
            let state = items.state(focused);
            if state & (if open { state::COLLAPSED } else { state::EXPANDED }) != 0 {
                return Choice::Press;
            }
            if !open {
                return focus(items.branch(focused).filter(|id| stops.contains(id)));
            }
            if state & state::EXPANDED == 0 {
                return Choice::Focus(focused);
            }
            let mut after = stops[at + 1..].iter().copied();
            return focus(after.find(|&id| items.branch(id) == Some(focused)));
        }
        "ArrowLeft" | "ArrowRight" if keys.horizontal => (key == "ArrowRight") != keys.rtl,
        _ => return Choice::Ignore,
    };
    let next = if forward { at + 1 } else { at.wrapping_sub(1) };
    focus(stops.get(next).copied())
}

/// A popup keeps its controller's keys even when it mounts before the controller.
#[cfg(exact_choice_keys)]
pub fn controlled(scene: &Snapshot, root: u32) -> bool {
    use crate::ComboReference;
    let Some((_, names)) = scene.row::<ComboReference>(root) else { return false };
    let Some((id, references)) = names.split_once('\0') else { return false };
    references.contains('\0')
        || !id.is_empty()
            && scene.rows::<ComboReference>().values().any(|(row, names)| {
                row.node != root
                    && names
                        .split('\0')
                        .nth(1)
                        .is_some_and(|ids| ids.split_ascii_whitespace().any(|name| name == id))
            })
}

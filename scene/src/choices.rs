//! Listbox and tree keys over the applied scene (LLP 1172.011 E6).
use crate::{state, Authored, Role, Snapshot};
use alloc::string::String;

#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    Ignore,
    Focus(u32),
    Press,
}

fn state_of(scene: &Snapshot, id: u32) -> u32 {
    scene.row::<Authored>(id).map_or(0, |(a, _)| a.state)
}

/// A branch can contain the group or precede it. A divider between the branch
/// and the group does not change their relationship.
fn parent(scene: &Snapshot, root: u32, mut id: u32) -> Option<u32> {
    while let Some(container) = scene.parent(id) {
        if container == root {
            break;
        }
        match scene.role(container) {
            Some(Role::Treeitem) => return Some(container),
            Some(Role::Group) => {
                let row = scene.parent(container)?;
                let siblings = &scene.item(row)?.children;
                let at = siblings.iter().position(|&child| child == container)?;
                if let Some(&branch) =
                    siblings[..at].iter().rev().find(|&&s| scene.role(s) == Some(Role::Treeitem))
                {
                    if siblings[..at].last() == Some(&branch)
                        || state_of(scene, branch) & state::EXPANDED != 0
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

/// The host supplies focusable members in reading order. A prefix extends
/// the search from the current match. A single letter starts after it.
pub fn choice_key(
    scene: &Snapshot,
    root: u32,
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
        let mut buffer = String::new();
        let start = at + usize::from(key.chars().count() == 1);
        let prefix = key.to_lowercase();
        return focus(stops[start..].iter().chain(&stops[..start]).copied().find(|&id| {
            scene.name_with(id, &mut buffer).is_some_and(|label| {
                let mut chars = label.trim_start().chars().flat_map(char::to_lowercase);
                prefix.chars().all(|c| chars.next() == Some(c))
            })
        }));
    }
    let group = scene.row::<Authored>(root).map(|(row, _)| row);
    let rtl = group.is_some_and(|row| row.value != 0);
    let horizontal = group.is_some_and(|row| row.state & state::HORIZONTALGROUP != 0);
    let forward = match key {
        "Home" => return Choice::Focus(stops[0]),
        "End" => return Choice::Focus(stops[stops.len() - 1]),
        "Space" | "Enter" => return Choice::Press,
        "ArrowDown" | "ArrowUp" if !horizontal => key == "ArrowDown",
        "ArrowLeft" | "ArrowRight" if scene.role(root) == Some(Role::Tree) => {
            let open = (key == "ArrowRight") != rtl;
            let state = state_of(scene, focused);
            if state & (if open { state::COLLAPSED } else { state::EXPANDED }) != 0 {
                return Choice::Press;
            }
            if !open {
                return focus(parent(scene, root, focused).filter(|id| stops.contains(id)));
            }
            if state & state::EXPANDED == 0 {
                return Choice::Focus(focused);
            }
            return focus(
                stops[at + 1..]
                    .iter()
                    .copied()
                    .find(|&id| parent(scene, root, id) == Some(focused)),
            );
        }
        "ArrowLeft" | "ArrowRight" if horizontal => (key == "ArrowRight") != rtl,
        _ => return Choice::Ignore,
    };
    let next = if forward { at + 1 } else { at.wrapping_sub(1) };
    focus(stops.get(next).copied())
}

/// A popup keeps its controller's keys even when it mounts before the controller.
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

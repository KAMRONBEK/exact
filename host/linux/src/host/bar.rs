//! Buttons that the window's menu bar repeats (LLP 1271.005 D8).
use super::status::Row;
use super::*;
use crate::keys::parse_chord;

/// A button of the page as a row of the menu `menu`.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub row: Row,
    /// The menu's title in English, or the app's own title.
    pub menu: String,
    /// A line goes before this row.
    pub section: bool,
    /// The keys that press the button, as a menu writes them.
    pub keys: Vec<String>,
}

/// The menu that a placement names, and whether it starts a section there.
pub fn menu(placement: &str) -> Option<(String, bool)> {
    let (own, rest) = match placement.split_once("menu(") {
        Some((before, tail)) => {
            let (title, after) = tail.split_once(')')?;
            (Some(title), [before, after])
        }
        None => (None, [placement, ""]),
    };
    let words = || rest.iter().flat_map(|part| part.split_whitespace());
    let section = words().any(|word| word == "separator");
    let standard = words().find_map(|word| {
        Some(match word {
            "file" | "app" => "File",
            "edit" => "Edit",
            "view" => "View",
            "go" => "Go",
            "window" => "Window",
            "help" | "about" => "Help",
            _ => return None,
        })
    });
    Some((own.or(standard)?.into(), section))
}

/// The characters whose keys a window sends to the page.
pub const TYPED: &str = "abcdefghijklmnopqrstuvwxyz0123456789`~!@#$%^&*()-_=+[]{}\\|;:'\",.<>/?";

/// A chord as a menu writes it, if the window's keyboard can send it.
pub(super) fn label(chord: &str) -> Option<String> {
    let (key, held) = parse_chord(chord)?;
    let key = match key.len() {
        1 => &key.to_ascii_lowercase(),
        _ => key,
    };
    let arrow = key.strip_prefix("Arrow");
    let name = match key {
        "Escape" => "Esc",
        "Delete" => "Del",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "Enter" | "Home" | "End" => key,
        "F10" => return None,
        _ if arrow.is_some() => arrow?,
        _ if key.starts_with('F') && key[1..].parse().is_ok_and(|n: u8| n <= 12) => key,
        _ if TYPED.contains(key) => key,
        _ => return None,
    };
    if held.meta || held.alt && arrow.is_none() {
        return None;
    }
    let mut out = String::new();
    for (on, name) in [
        (held.control, "Ctrl+"),
        (held.alt, "Alt+"),
        (held.shift, "Shift+"),
    ] {
        out.push_str(if on { name } else { "" });
    }
    match name.len() {
        1 => out.push_str(&name.to_uppercase()),
        _ => out.push_str(name),
    }
    Some(out)
}

/// The words of a system menu's row, without its keys and the mark of its access key.
pub fn plain(text: &str) -> String {
    let words = text.split('\t').next().unwrap_or(text);
    // A language without Latin letters writes the key after the words, as in `(&C)`.
    let words = words.split("(&").next().unwrap_or(words);
    words.trim_end().replace('&', "")
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
where
    CoreEngine<DATA, EDITS, ROUTES, SELECT>: DataPath,
{
    /// The rows of the menu bar now. A closed dialog has none, and an open one
    /// disables those outside it.
    pub fn bar(&self) -> Vec<Command> {
        let mut rows = self.placed.as_ref().map_or(Vec::new(), |p| p.bar.clone());
        let mut claimed = std::collections::BTreeSet::new();
        rows.retain_mut(|command| {
            let node = command.row.node;
            if self.companion.mounted(&self.snapshot, node).is_some() {
                // The first button that names a chord takes it, as in the page.
                let keys = &mut command.keys;
                keys.retain(|key| claimed.insert(key.clone()));
                return true;
            }
            // The keys go to the dialog.
            command.row.enabled = false;
            command.keys.clear();
            let mut path = std::iter::successors(Some(node), |n| self.snapshot.parent(*n));
            path.all(|n| {
                let facts = self.companion.nodes.get(&n);
                let dialog = facts.filter(|m| m.semantic_tag.as_deref() == Some("dialog"));
                let id = dialog.map(|m| m.id.as_ref());
                id.is_none_or(|id| id.is_some_and(|id| self.companion.open_modals.contains(id)))
            })
        });
        rows
    }
}

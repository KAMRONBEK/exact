//! What a popover that an action opens needs beyond one that a button opens (LLP 1231.000,
//! "Popovers of an action").
use super::*;
use exact_core_engine::terminal_menus::Binding;

/// How long a new panel waits for a `scrollIntoView` of the same action to bring its source into
/// view. A smooth scroll takes a quarter of a second.
pub(super) const SCROLL: std::time::Duration = std::time::Duration::from_millis(500);

/// How the window treats one open popover.
#[derive(Default)]
pub(super) struct Asked {
    /// It stands beside nothing, so it goes to the middle of the window.
    pub centred: bool,
    /// An action opened it, so its source did not have to have the focus.
    pub command: bool,
    /// What was pressed to run that action.
    pub by: Option<Target>,
}

impl Asked {
    pub fn read(surface: &backend::Surface<'_>, visit: u64, open: &Binding) -> Self {
        let by = open.command.and_then(|c| c.by);
        Self {
            centred: surface.view.companion.centred(open),
            command: open.command.is_some(),
            by: by.map(|(node, generation)| Target {
                visit,
                node,
                generation,
            }),
        }
    }
}

/// Whether `list` has the popover of `one`, which an action moved to another source.
pub(super) fn moved(list: &[Binding], one: &Binding) -> bool {
    let command = one.command.is_some();
    list.iter()
        .any(|b| b.root == one.root && (command || b.command.is_some()))
}

#[cfg(all(test, feature = "commands"))]
#[path = "popover_commands_tests.rs"]
mod tests;

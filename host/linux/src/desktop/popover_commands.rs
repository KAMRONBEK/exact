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
    /// The source's own `popovertarget` is this popover, or no action opened it.
    pub invoked: bool,
    /// A press on one of these leaves the popover to what the press does.
    pub keeps: Vec<Target>,
}

impl Asked {
    pub fn read(surface: &backend::Surface<'_>, visit: u64, open: &Binding) -> Self {
        let companion = surface.view.companion;
        let scene = surface.view.snapshot;
        let stack = surface.view.menus.map_or(&[][..], |m| &m.stack);
        let names = |node: u32| {
            let covered = |n| surface.nav.covered(scene, n);
            let named = companion.menu_binding(scene, node, stack, covered);
            named.is_some_and(|b| b.root == open.root)
        };
        let presser = open.command.and_then(|c| c.by);
        let acts = |node| companion.only_shows(node) || companion.toggles(node, open);
        let buttons = companion.nodes.keys().copied();
        let buttons = buttons.filter(|&node| acts(node) && names(node));
        let buttons = buttons.filter_map(|node| Some((node, scene.item(node)?.node.generation)));
        let target = |(node, generation)| Target {
            visit,
            node,
            generation,
        };
        Self {
            centred: companion.centred(open),
            command: open.command.is_some(),
            invoked: open.command.is_none() || names(open.opener.node),
            keeps: presser.into_iter().chain(buttons).map(target).collect(),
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

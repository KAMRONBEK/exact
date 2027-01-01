//! What `showPopover`, `hidePopover` and `togglePopover` do, and which popovers hear `toggle`, for
//! each window of this crate (LLP 1231.000, "Popovers of an action").
use super::focus::Mount;
use crate::navigation::Navigation;
use exact_core_engine::terminal_menus::{Binding, Menus};
use exact_core_engine::TerminalCompanion;
use exact_plan::Value;
use exact_scene::Snapshot;

/// The page that the commands of an action find once its state changes are in.
pub(crate) struct Page<'a> {
    pub scene: &'a Snapshot,
    pub companion: &'a TerminalCompanion,
    pub navigation: &'a Navigation,
    pub menus: &'a Menus,
}

/// What a command does to the open popovers.
pub(crate) enum Step {
    /// Close the one at this place in the stack.
    Close(usize),
    /// Open this popover beside its source, or move it there.
    Show(u32, Option<u32>),
}

/// What a button with `popovertarget` does to its open popover.
#[cfg(feature = "popover-commands")]
pub(crate) enum Pressed {
    Leave,
    Close(usize),
}

impl Page<'_> {
    fn inert(&self, node: u32) -> bool {
        self.navigation.covered(self.scene, node)
            || self.navigation.inert(self.scene, self.companion, node)
            || self.menus.hidden(self.scene, self.companion, node)
    }

    /// Read a command whose `arguments` are the popover and its source. `None` changes nothing.
    pub fn read(&self, name: &str, arguments: &[Value]) -> Option<Step> {
        // A page or a dialog under the open one stays mounted and can have the same ids. A closed
        // popover is hidden, so only a source has to be seen.
        let named = |at: usize| {
            let id = arguments.get(at)?.as_str()?;
            let nodes = self.companion.nodes.iter();
            let named = nodes.filter(|(_, m)| m.id.as_deref() == Some(id));
            let front = named.map(|(&node, _)| node).filter(|&node| {
                !self.navigation.covered(self.scene, node)
                    && self.companion.mounted(self.scene, node).is_some()
            });
            Some(front.min_by_key(|&node| (at == 1 && self.inert(node), node)))
        };
        let root = named(0)??;
        // The build refuses these by their literal names. A computed name can still be theirs.
        #[cfg(feature = "popover-commands")]
        if !self.companion.opens_from_action(root) {
            return None;
        }
        let open = self.menus.stack.iter().position(|b| b.root.node == root);
        if name == "hidePopover" || name == "togglePopover" && open.is_some() {
            return open.map(Step::Close);
        }
        match named(1) {
            // A source that is gone opens nothing.
            Some(None) => None,
            source => Some(Step::Show(root, source.flatten())),
        }
    }

    /// What the button of `binding` does to its popover if that is open. `None` is for the rules of
    /// a button that names no command.
    #[cfg(feature = "popover-commands")]
    pub fn pressed(&self, binding: &Binding) -> Option<Pressed> {
        let mut stack = self.menus.stack.iter();
        let depth = stack.position(|b| b.root == binding.root)?;
        let button = binding.opener.node;
        if self.companion.only_shows(button) {
            return Some(Pressed::Leave);
        }
        let toggles = self.companion.toggles(button, &self.menus.stack[depth]);
        toggles.then_some(Pressed::Close(depth))
    }

    pub fn binding(&self, root: u32, source: Option<u32>) -> Option<Binding> {
        let covered = |n| self.navigation.covered(self.scene, n);
        let stack = &self.menus.stack;
        (self.companion).command_binding(self.scene, root, source, stack, covered)
    }

    /// The open popovers, and then the dialogs with `popover` that are open as modal dialogs.
    pub fn open(&self) -> impl Iterator<Item = Mount> + '_ {
        let menus = self.menus.stack.iter();
        let menus = menus.map(|b| (b.root.node, b.root.generation));
        let modals = self.companion.open_modals.iter().filter_map(|id| {
            let dialog = self.companion.dialog(id)?;
            self.companion.node(dialog)?.popover.as_ref()?;
            Some((dialog, self.scene.item(dialog)?.node.generation))
        });
        menus.chain(modals)
    }
}

/// Keep what was pressed with each popover that its action opened since `serial`.
pub(crate) fn note_presser(menus: &mut Menus, presser: Option<Mount>, serial: u64) {
    let commands = menus.stack.iter_mut().flat_map(|b| &mut b.command);
    for command in commands.filter(|c| c.serial > serial) {
        command.by = presser;
    }
}

/// What the app was last told of its popovers, and what its commands changed since then.
#[derive(Default)]
pub(crate) struct Told {
    /// The open popovers, by node and generation.
    open: Vec<Mount>,
    /// What each command for a popover or a dialog opened (true) and closed, by `id`.
    moved: Vec<Vec<(String, bool)>>,
}

impl Told {
    /// Keep the place of a command among those that open and close popovers and dialogs. What a
    /// popover's command changes is known once it has run.
    pub fn note(&mut self, name: &str, arguments: &[Value]) {
        let opens = match name {
            "showModal" => Some(true),
            "close" => Some(false),
            "showPopover" | "hidePopover" | "togglePopover" => None,
            _ => return,
        };
        let id = arguments.first().and_then(Value::as_str).zip(opens);
        let change = id.map(|(id, opens)| (id.to_owned(), opens));
        self.moved.push(change.into_iter().collect());
    }

    /// The number of the command that [`Told::note`] kept last.
    pub fn last(&self) -> usize {
        self.moved.len() - 1
    }

    /// Keep what the command with the number `at` opened and closed. `before` are the nodes of the
    /// popovers that were open before it ran.
    pub fn ran(&mut self, at: usize, before: &[u32], page: &Page) {
        let after = || page.menus.stack.iter().map(|b| b.root.node);
        let closed = before.iter().copied().filter(|n| !after().any(|a| a == *n));
        let opened = after().filter(|n| !before.contains(n));
        let changes = closed.map(|n| (n, false)).chain(opened.map(|n| (n, true)));
        let named = changes.filter_map(|(node, opens)| {
            let id = page.companion.node(node)?.id.clone()?;
            Some((id, opens))
        });
        if let Some(moved) = self.moved.get_mut(at) {
            moved.extend(named);
        }
    }

    /// Whether a popover opened or closed since the app was last told.
    pub fn behind(&self, page: &Page) -> bool {
        !page.open().eq(self.open.iter().copied())
    }

    /// The popovers that opened (true) or closed since the last call, in the order of the commands
    /// that did it. With `waits`, a command has yet to run and say what it did.
    pub fn changes(&mut self, page: &Page, waits: bool) -> Vec<(Mount, bool)> {
        let moved = match waits {
            true => self.moved.clone(),
            false => std::mem::take(&mut self.moved),
        };
        if !self.behind(page) {
            return Vec::new();
        }
        let now: Vec<_> = page.open().collect();
        let told = std::mem::replace(&mut self.open, now.clone());
        let closed = told.iter().rev().filter(|p| !now.contains(p));
        let opened = now.iter().filter(|p| !told.contains(p));
        let changes = closed
            .map(|p| (*p, false))
            .chain(opened.map(|p| (*p, true)));
        let mut changes: Vec<_> = changes.collect();
        // A modal dialog closes the popovers that it makes inert, after it opened.
        let modals = &page.companion.open_modals;
        let opens = |(id, opens): &(String, bool)| *opens && modals.contains(id);
        let modal = moved.iter().position(|m| m.iter().any(opens));
        changes.sort_by_key(|&((node, _), open)| {
            let id = page.companion.node(node)?.id.as_ref()?;
            // The last command that changed it. One that found it so already does not count.
            let (mut shown, mut by) = (!open, None);
            let all = moved.iter().enumerate();
            let all = all.flat_map(|(i, changes)| changes.iter().map(move |c| (i, c)));
            for (i, (_, opens)) in all.filter(|(_, c)| c.0 == *id) {
                if *opens != shown {
                    (shown, by) = (*opens, Some(i));
                }
            }
            by.map(|i| (i, false))
                .or(modal.filter(|_| !open).map(|i| (i, true)))
        });
        changes
    }
}

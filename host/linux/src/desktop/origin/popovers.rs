//! Popovers that the actions of a collection's window open and close (LLP 1231.000).
use super::*;
use crate::host::popovers::{note_presser, Page, Pressed, Step, Told};

#[derive(Default)]
pub(super) struct Popovers {
    told: Told,
    /// What the input before the next turn pressed, by node and generation.
    presser: Option<(u32, u32)>,
    /// The commands that wait for the scene that their action made, each with what was pressed to
    /// run the action.
    waiting: Vec<(Option<(u32, u32)>, String, Vec<Value>)>,
    /// Whether the engine has a `toggle` to run.
    posted: bool,
    /// How many times in a row the actions of `toggle` opened or closed a popover.
    turns: u8,
}

/// As many as a window without a collection runs for one input.
const TURNS: u8 = 64;

impl Popovers {
    pub fn press(&mut self, action: &Action) {
        self.presser = match action {
            Action::Press(t) | Action::Click(t, _) | Action::Menu(t, ..) => Some(*t),
            #[cfg(feature = "commands")]
            Action::Check(t, _) | Action::Link(t, _) => Some(*t),
            _ => None,
        }
        .map(|t| (t.node, t.generation));
    }

    /// Take the commands of the turns that have run.
    pub fn hear(&mut self, engine: &mut Collecting) {
        let presser = self.presser.take();
        let commands = engine.take_popover_commands().into_iter();
        self.waiting
            .extend(commands.map(|(name, args)| (presser, name, args)));
    }
}

/// The page of a view. It borrows only these fields, so the view can write to the others.
macro_rules! page {
    ($view:expr) => {
        Page {
            scene: &$view.scene,
            companion: &$view.companion,
            navigation: &$view.nav,
            menus: &$view.menus,
        }
    };
}

impl Display {
    pub(super) fn run_popovers(&mut self) {
        for (presser, name, arguments) in std::mem::take(&mut self.popovers.waiting) {
            let serial = self.menus.serial;
            let open = self.menus.stack.iter().map(|b| b.root.node);
            let before: Vec<_> = open.collect();
            self.popovers.told.note(&name, &arguments);
            self.dirty |= self.run_popover(&name, &arguments);
            note_presser(&mut self.menus, presser, serial);
            let at = self.popovers.told.last();
            self.popovers.told.ran(at, &before, &page!(self));
        }
    }

    /// Run one command, and say whether it changed a popover.
    fn run_popover(&mut self, name: &str, arguments: &[Value]) -> bool {
        let page = page!(self);
        let (root, source) = match page.read(name, arguments) {
            Some(Step::Show(root, source)) => (root, source),
            Some(Step::Close(depth)) => {
                self.menus.dismiss_branch(depth);
                return true;
            }
            None => return false,
        };
        let Some(binding) = page.binding(root, source) else {
            return false;
        };
        let manual = |id| self.companion.panel(id).is_some_and(|p| p.manual);
        // GTK knows what had the focus.
        self.menus.show(binding, None, manual)
    }

    /// Whether the button of `menu` has left its open popover alone or closed it.
    pub(super) fn press_popover(&mut self, menu: &Binding) -> bool {
        match page!(self).pressed(menu) {
            Some(Pressed::Leave) => true,
            Some(Pressed::Close(depth)) => {
                self.menus.dismiss_branch(depth);
                self.dirty = true;
                true
            }
            None => false,
        }
    }

    /// Post `toggle` for each popover that opened or closed since the last call.
    pub(super) fn tell_popovers(&mut self, engine: &mut Collecting) -> Result<(), String> {
        let waits = !self.popovers.waiting.is_empty();
        let changes = self.popovers.told.changes(&page!(self), waits);
        for ((node, generation), open) in changes {
            let action = FieldAction::Popover { open };
            if engine.engine().terminal_handles_field(node, &action) {
                self.shown(engine, generation, Event::Field { node, action })?;
                self.popovers.posted = true;
            }
        }
        Ok(())
    }

    /// Whether the engine has a `toggle` to run before the window shows a frame.
    pub(in crate::desktop) fn told_popovers(&mut self) -> Result<bool, String> {
        let posted = std::mem::take(&mut self.popovers.posted);
        self.popovers.turns = if posted { self.popovers.turns + 1 } else { 0 };
        if self.popovers.turns > TURNS {
            return Err(
                "the actions of `toggle` opened and closed popovers 64 times without an end".into(),
            );
        }
        Ok(posted)
    }
}

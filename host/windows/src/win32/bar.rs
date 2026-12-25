//! The window's menu bar (LLP 1271.005 D8).
//!
//! Windows owns its keyboard navigation and its accessible items. A menu is
//! filled when it opens, so a change in the page costs nothing until then.
use super::*;
use display::host::bar::{menu, Command};
use std::{
    cell::{Cell, RefCell},
    sync::Mutex,
};

/// The engine has new commands.
const CHANGED: u32 = WM_APP + 50;
/// The app's rows, after the commands of a field.
const FIRST: usize = 0x1000;

/// What the engine's thread hands to the window's thread.
#[derive(Default)]
pub(crate) struct Slot(Mutex<Option<Vec<Command>>>);

/// The menus that a plan names, and whether it has a field for Edit.
#[derive(Clone)]
pub(crate) struct Menus {
    titles: Vec<String>,
    edits: bool,
}

/// The bar of a plan that places a button there.
pub(crate) fn menus(plan: &Plan) -> Option<Menus> {
    use exact_core_plan::{
        vocab::{NodeType, PropId},
        BindingKey,
    };
    let placed = plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::MenuPlacement));
    let named: Vec<_> = placed
        .filter_map(|b| Some(menu(b.direct_text(plan)?)?.0))
        .collect();
    let mut nodes = plan.nodes.iter();
    let edits = nodes.any(|n| n.node_type == NodeType::TextInput as u8);
    (!named.is_empty()).then(|| Menus {
        titles: order(named.iter(), edits),
        edits,
    })
}

/// The titles in the order of a Windows menu bar. The app's own stand before Window.
fn order<'a>(named: impl Iterator<Item = &'a String>, edits: bool) -> Vec<String> {
    let mut titles: Vec<_> = edits.then(|| "Edit".into()).into_iter().collect();
    for title in named {
        if !titles.contains(title) {
            titles.push(title.clone());
        }
    }
    let first = ["File", "Edit", "View", "Go"];
    titles.sort_by_key(|title| match &**title {
        "Window" => 5,
        "Help" => 6,
        title => first.iter().position(|t| *t == title).unwrap_or(4),
    });
    titles
}

/// Mark the first letter that no other row has taken as the access key.
fn access(name: &str, taken: &mut String) -> String {
    let free = |c: char| c.is_alphanumeric() && !taken.contains(c.to_ascii_uppercase());
    let at = name.find(free);
    let mut out = String::new();
    for (i, c) in name.char_indices() {
        if at == Some(i) {
            taken.push(c.to_ascii_uppercase());
            out.push('&');
        }
        out.push_str(if c == '&' { "&" } else { "" });
        out.push(c);
    }
    out
}

/// Hand the window the commands of the frame just shown.
pub(super) fn publish<C: crate::Sources>(
    host: &crate::Host<C>,
    slot: &Slot,
    shown: &mut Option<Vec<Command>>,
    window: usize,
) {
    let now = Some(host.bar());
    if *shown != now {
        shown.clone_from(&now);
        *slot.0.lock().unwrap() = now;
        unsafe { PostMessageW(window as HWND, CHANGED, 0, 0) };
    }
}

pub(super) struct Bar {
    hwnd: HWND,
    menus: RefCell<Menus>,
    commands: RefCell<Vec<Command>>,
    /// The commands that the open menu shows. Its answer arrives after it closes.
    offered: RefCell<Vec<Command>>,
    open: Cell<bool>,
}

impl Bar {
    pub(super) unsafe fn attach(hwnd: HWND, menus: Menus) -> Result<Self, String> {
        let bar = Self {
            hwnd,
            menus: RefCell::new(menus),
            commands: Default::default(),
            offered: Default::default(),
            open: Cell::new(false),
        };
        bar.build().ok_or_else(|| error("Opening the menu bar"))?;
        Ok(bar)
    }

    /// Replace the bar by one with the menus of now. Without a menu there is none.
    unsafe fn build(&self) -> Option<()> {
        let titles = &self.menus.borrow().titles;
        let old = GetMenu(self.hwnd);
        let mut bar = null_mut();
        if !titles.is_empty() {
            let mut taken = String::new();
            bar = CreateMenu();
            for title in titles {
                let text = access(title, &mut taken);
                menu::append(bar, CreatePopupMenu() as usize, &text, MF_POPUP)?;
            }
        }
        let set = SetMenu(self.hwnd, bar) != 0;
        // The window destroys the bar that it still has when it closes.
        DestroyMenu(if set { old } else { bar });
        set.then_some(())
    }

    /// Take the engine's commands, unless a menu is open. It ends with another call.
    unsafe fn update(&self, slot: &Slot) {
        if self.open.get() {
            return;
        }
        let Some(next) = slot.0.lock().unwrap().take() else {
            return;
        };
        let mut menus = self.menus.borrow_mut();
        let titles = order(next.iter().map(|c| &c.menu), menus.edits);
        self.commands.replace(next);
        if menus.titles != titles {
            menus.titles = titles;
            drop(menus);
            // The bar before stays if the system has no memory for this one.
            let _ = self.build();
        }
    }

    unsafe fn fill(&self, port: &Port, popup: HMENU, title: &str) -> Option<()> {
        while DeleteMenu(popup, 0, MF_BYPOSITION) != 0 {}
        // This ends a composition, so that a command of any menu sees the whole text.
        let field = port.edits();
        let commands = self.commands.borrow().clone();
        let edits = title == "Edit" && self.menus.borrow().edits;
        // The access keys of the field's commands.
        let mut taken = String::from(if edits { "URTCPA" } else { "" });
        let mut rows: Vec<_> = (0..commands.len())
            .filter(|&at| commands[at].menu == title)
            .collect();
        // A line goes before the next row, unless that is the first one.
        let gap = Cell::new(false);
        let add = |id, text: &str, flags| {
            if gap.take() && GetMenuItemCount(popup) > 0 {
                menu::append(popup, 0, "", MF_SEPARATOR)?;
            }
            menu::append(popup, id, text, flags)
        };
        let mut row = |at: usize| {
            let Command { row, keys, .. } = &commands[at];
            let mut text = access(&row.name, &mut taken);
            if let Some(keys) = keys.first() {
                text = format!("{text}\t{keys}");
            }
            let gray = if row.enabled { 0 } else { MF_GRAYED };
            let check = if row.checked { MF_CHECKED } else { 0 };
            add(FIRST + at, &text, gray | check)
        };
        for (id, text, enabled) in field.into_iter().filter(|_| edits) {
            let keys = text.split_once('\t').map(|(_, keys)| keys);
            if matches!(keys, Some("Ctrl+X" | "Ctrl+A")) {
                gap.set(true);
            }
            // The app's command stands in for the field's with the same keys.
            let same = |c: &Command| c.keys.iter().any(|k| Some(&**k) == keys);
            match commands.iter().position(same) {
                None => add(id, &text, if enabled { 0 } else { MF_GRAYED })?,
                Some(at) if rows.contains(&at) => {
                    rows.retain(|row| *row != at);
                    row(at)?;
                }
                Some(_) => (),
            }
        }
        gap.set(edits);
        for at in rows {
            if commands[at].section {
                gap.set(true);
            }
            row(at)?;
        }
        self.offered.replace(commands);
        Some(())
    }

    pub(super) unsafe fn handle(
        &self,
        port: &Port,
        message: u32,
        w: usize,
        l: isize,
    ) -> Option<isize> {
        match message {
            CHANGED => self.update(&port.targets.bar),
            WM_ENTERMENULOOP => {
                self.open.set(true);
                return None;
            }
            WM_EXITMENULOOP => {
                self.open.set(false);
                PostMessageW(self.hwnd, CHANGED, 0, 0);
                return None;
            }
            WM_INITMENUPOPUP => {
                // The menus of a field and of the window's icon arrive here too.
                let (popup, at) = (w as HMENU, l as u32);
                let title = self.menus.borrow().titles.get(at as usize)?.clone();
                if popup != GetSubMenu(GetMenu(self.hwnd), at as i32) {
                    return None;
                }
                // A menu without memory for every row shows those before it.
                let _ = self.fill(port, popup, &title);
            }
            WM_COMMAND if l == 0 && w >> 16 == 0 => match w.checked_sub(FIRST) {
                Some(at) => {
                    let interval = port.targets.copies.lock().unwrap().interval();
                    tray::press(port, &self.offered.borrow().get(at)?.row, interval);
                }
                None => {
                    if let Err(e) = port.edit(w as u32) {
                        eprintln!("Windows could not edit the field: {e}");
                    }
                }
            },
            _ => return None,
        }
        Some(0)
    }
}

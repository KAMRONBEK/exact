use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) struct Popup(pub(super) HMENU);

impl Popup {
    pub(super) fn new() -> Option<Self> {
        let raw = unsafe { CreatePopupMenu() };
        (!raw.is_null()).then_some(Self(raw))
    }

    pub(super) fn add(&self, id: usize, name: &str, flags: MENU_ITEM_FLAGS) -> Option<()> {
        append(self.0, id, &name.replace('&', "&&"), flags)
    }

    #[cfg(any(feature = "shortcut-menu", feature = "controls"))]
    pub(super) fn build(actions: &[(String, bool)]) -> Option<Self> {
        let menu = Self::new()?;
        for (index, (name, enabled)) in actions.iter().enumerate() {
            menu.add(index + 1, name, if *enabled { 0 } else { MF_GRAYED })?;
        }
        Some(menu)
    }
}

/// Add a row whose text can mark an access key with `&`.
pub(super) fn append(menu: HMENU, id: usize, text: &str, flags: MENU_ITEM_FLAGS) -> Option<()> {
    let text: Vec<_> = text.encode_utf16().chain([0]).collect();
    (unsafe { AppendMenuW(menu, flags, id, text.as_ptr()) } != 0).then_some(())
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

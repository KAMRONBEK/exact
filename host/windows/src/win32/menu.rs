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

    /// Add the rows of a menu that the page wrote. The command of a row is its place, from 1.
    #[cfg(feature = "tray")]
    pub(super) fn fill(
        &self,
        rows: &[Option<display::host::status::Row>],
        images: &mut Images,
    ) -> Option<()> {
        for (at, row) in rows.iter().enumerate() {
            match row {
                None => self.add(0, "", MF_SEPARATOR)?,
                Some(row) => {
                    self.row(at + 1, row, images)?;
                }
            }
        }
        Some(())
    }

    #[cfg(feature = "tray")]
    fn row(&self, id: usize, row: &display::host::status::Row, images: &mut Images) -> Option<()> {
        let gray = if row.enabled { 0 } else { MF_GRAYED };
        let check = if row.checked { MF_CHECKED } else { 0 };
        self.add(id, &row.name, gray | check)?;
        images.attach(self.0, row)
    }

    /// Command numbers identify leaves across the whole tree. Windows handles
    /// hover, Left, Right and Enter on each MF_POPUP row.
    #[cfg(feature = "tray")]
    pub(super) fn commands(
        &self,
        menu: &display::host::menus::Opened,
        choices: &mut Vec<(u32, u32)>,
        images: &mut Images,
    ) -> Option<()> {
        for row in &menu.rows {
            let Some(row) = row else {
                self.add(0, "", MF_SEPARATOR)?;
                continue;
            };
            if let Some(child) = menu.child(row.node) {
                let popup = Self::new()?;
                popup.commands(child, choices, images)?;
                let gray = if row.enabled { 0 } else { MF_GRAYED };
                self.add(popup.0 as usize, &row.name, MF_POPUP | gray)?;
                // DestroyMenu on the parent now releases the child too.
                std::mem::forget(popup);
                images.attach(self.0, row)?;
            } else {
                choices.push((row.node, row.generation));
                self.row(choices.len(), row, images)?;
            }
        }
        Some(())
    }

    #[cfg(feature = "shortcut-menu")]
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

#[cfg(feature = "tray")]
use windows_sys::Win32::Graphics::Gdi::*;

// The menu owns its submenus. The caller owns every item bitmap until
// tracking ends and DestroyMenu has released the whole tree.
#[cfg(feature = "tray")]
pub(super) struct Images<'a>(&'a crate::popover::Icons, Vec<HBITMAP>);

#[cfg(feature = "tray")]
impl<'a> Images<'a> {
    pub fn new(icons: &'a crate::popover::Icons) -> Self {
        Self(icons, Vec::new())
    }

    fn attach(&mut self, menu: HMENU, row: &display::host::status::Row) -> Option<()> {
        let Some(icon) = self.0.get(&row.node) else {
            return Some(());
        };
        if icon.width > 256
            || icon.height > 256
            || icon.pixels.len() != (icon.width * icon.height) as usize
        {
            return None;
        }
        unsafe {
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
            info.bmiHeader.biWidth = icon.width as i32;
            info.bmiHeader.biHeight = -(icon.height as i32);
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                std::ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() {
                return None;
            }
            self.1.push(bitmap);
            let [r, g, b, _] = GetSysColor(if row.enabled {
                COLOR_MENUTEXT
            } else {
                COLOR_GRAYTEXT
            })
            .to_le_bytes();
            for (i, pixel) in icon.pixels.iter().enumerate() {
                let a = *pixel as u8;
                let scale = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
                bits.cast::<[u8; 4]>()
                    .add(i)
                    .write([scale(b), scale(g), scale(r), a]);
            }
            let item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as _,
                fMask: MIIM_BITMAP,
                hbmpItem: bitmap,
                ..Default::default()
            };
            (SetMenuItemInfoW(menu, (GetMenuItemCount(menu) - 1) as u32, 1, &item) != 0)
                .then_some(())
        }
    }
}

#[cfg(feature = "tray")]
impl Drop for Images<'_> {
    fn drop(&mut self) {
        for bitmap in self.1.drain(..) {
            unsafe {
                DeleteObject(bitmap);
            }
        }
    }
}

#[cfg(all(test, feature = "tray"))]
#[test]
fn checked_menu_bitmap_keeps_the_native_check() {
    let row = display::host::status::Row {
        node: 7,
        generation: 1,
        name: "Add".into(),
        enabled: true,
        checked: true,
    };
    let icons = [(
        7,
        display::Picture {
            width: 32,
            height: 32,
            pixels: vec![0xffffffff; 1024],
        },
    )]
    .into();
    let mut images = Images::new(&icons);
    let popup = Popup::new().unwrap();
    popup.fill(&[Some(row)], &mut images).unwrap();
    let mut item = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as _,
        fMask: MIIM_BITMAP | MIIM_STATE,
        ..Default::default()
    };
    assert_ne!(unsafe { GetMenuItemInfoW(popup.0, 0, 1, &mut item) }, 0);
    assert_ne!(item.fState & MFS_CHECKED, 0);
    assert!(!item.hbmpItem.is_null());
}

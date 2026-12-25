use crate::Held;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::WM_SYSKEYDOWN};

pub fn name(message: u32, key: u16, held: Held) -> Option<&'static str> {
    let navigation = held.alt && matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN);
    Some(match key {
        _ if message == WM_SYSKEYDOWN && !navigation => return None,
        #[cfg(feature = "range-text")]
        VK_F2 => "F2",
        VK_F3 => "F3",
        VK_F4 => "F4",
        VK_F5 => "F5",
        // F10 is a system key, which opens the menu bar.
        #[cfg(feature = "tray")]
        VK_F1..=VK_F12 => {
            const NAMES: [&str; 12] = [
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
            ];
            NAMES[usize::from(key - VK_F1)]
        }
        VK_A..=VK_Z if held.control && !held.alt => {
            let index = usize::from(key - VK_A);
            &"abcdefghijklmnopqrstuvwxyz"[index..index + 1]
        }
        VK_0..=VK_9 | VK_NUMPAD0..=VK_NUMPAD9 if held == Held::default() => {
            let code = u32::from(key);
            if key <= VK_9 && unsafe { MapVirtualKeyW(code, MAPVK_VK_TO_CHAR) } != code {
                return None;
            }
            let base = if key <= VK_9 { VK_0 } else { VK_NUMPAD0 };
            let index = usize::from(key - base);
            &"0123456789"[index..index + 1]
        }
        VK_LEFT => "ArrowLeft",
        VK_RIGHT => "ArrowRight",
        VK_UP => "ArrowUp",
        VK_DOWN => "ArrowDown",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_DELETE => "Delete",
        VK_ESCAPE => "Escape",
        VK_SPACE => " ",
        VK_HOME => "Home",
        VK_END => "End",
        VK_NEXT => "PageDown",
        VK_PRIOR => "PageUp",
        VK_BROWSER_BACK => "BrowserBack",
        VK_BROWSER_FORWARD => "BrowserForward",
        #[cfg(feature = "tray")]
        _ if !held.alt => {
            use display::host::bar::TYPED;
            let (mut keyboard, mut typed) = ([0; 256], [0; 2]);
            keyboard[usize::from(VK_SHIFT)] = if held.shift { 0x80 } else { 0 };
            // The last argument keeps an accent that waits for its letter.
            let count =
                unsafe { ToUnicode(key.into(), 0, keyboard.as_ptr(), typed.as_mut_ptr(), 2, 4) };
            let typed = char::from_u32(typed[0].into()).filter(|_| count == 1)?;
            let at = TYPED.find(typed.to_ascii_lowercase())?;
            &TYPED[at..at + 1]
        }
        _ => return None,
    })
}

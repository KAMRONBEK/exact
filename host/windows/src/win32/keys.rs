use crate::Held;
#[cfg(any(feature = "surfaces", feature = "tray", feature = "forms"))]
use display::keymap::Value;
#[cfg(feature = "forms")]
use windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::WM_SYSKEYDOWN};
#[cfg(any(feature = "surfaces", feature = "tray"))]
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

/// What the key that the window hears now has typed. `TranslateMessage` put it into the window's
/// queue. An accent waits for its letter as [`Value::DEAD`]. None for a key that types nothing.
#[cfg(any(feature = "surfaces", feature = "tray"))]
pub fn typed(hwnd: HWND) -> Option<Value> {
    let (mut units, mut accent) = (Vec::new(), false);
    let mut msg = MSG::default();
    // Every key takes what it typed, so nothing is left for the next one.
    while unsafe { PeekMessageW(&mut msg, hwnd, WM_CHAR, WM_DEADCHAR, PM_REMOVE) } != 0 {
        match msg.message {
            WM_CHAR => units.push(msg.wParam as u16),
            WM_DEADCHAR => accent = true,
            // This one comes in spite of the range, and it is for the message loop.
            _ => {
                unsafe { PostQuitMessage(msg.wParam as i32) };
                break;
            }
        }
    }
    // An accent and a letter that do not combine come as two characters.
    let character = char::decode_utf16(units).last().and_then(Result::ok);
    let character = character.filter(|c| !c.is_control());
    let typed = character.map(Value::Character);
    typed.or(accent.then_some(Value::DEAD))
}

/// What the key types in the keyboard's layout with AltGr (`graph`), or without Control and Alt.
#[cfg(any(feature = "surfaces", feature = "forms"))]
pub fn layout(key: u16, held: Held, graph: bool) -> Option<Value> {
    let (mut keyboard, mut units) = ([0; 256], [0; 8]);
    keyboard[usize::from(VK_SHIFT)] = if held.shift { 0x80 } else { 0 };
    if graph {
        keyboard[usize::from(VK_CONTROL)] = 0x80;
        keyboard[usize::from(VK_MENU)] = 0x80;
    }
    // The low bit says that the lock is on.
    keyboard[usize::from(VK_CAPITAL)] = unsafe { GetKeyState(VK_CAPITAL.into()) } as u8 & 1;
    // The last argument keeps an accent that waits for its letter.
    let count = unsafe { ToUnicode(key.into(), 0, keyboard.as_ptr(), units.as_mut_ptr(), 8, 4) };
    let Ok(count) = usize::try_from(count) else {
        return Some(Value::DEAD);
    };
    let character = char::decode_utf16(units[..count].iter().copied()).last()?;
    let character = character.ok().filter(|c| !c.is_control());
    character.map(Value::Character)
}

/// Whether the right Alt is down for the message that the window hears now.
#[cfg(feature = "forms")]
pub fn right_alt() -> bool {
    unsafe { GetKeyState(VK_RMENU.into()) < 0 }
}

/// Whether a key types something with AltGr in the keyboard's layout.
#[cfg(feature = "forms")]
pub fn has_graph() -> bool {
    // The digits and letters, then the keys with signs, whose places differ between layouts.
    let mut keys = (VK_0..=VK_Z).chain(VK_OEM_1..=VK_OEM_102);
    keys.any(|key| layout(key, Held::default(), true).is_some())
}

/// What a key that goes to a field is, before the field has it. None for a key that stays with the
/// system or an input method, for a modifier alone and for an accent that waits for its letter.
#[cfg(feature = "forms")]
pub fn before_field(key: u16, held: Held) -> Option<Value> {
    if held.meta || matches!(key, VK_PROCESSKEY | VK_PACKET) {
        return None;
    }
    // AltGr comes as Control and Alt, and a chord of both can also type nothing.
    let graph = held.control && held.alt;
    if graph || held.types() {
        match layout(key, held, graph) {
            Some(Value::Character(' ')) | None => (),
            Some(Value::Character(typed)) => return Some(Value::Character(typed)),
            Some(Value::Name(_)) => return None,
        }
    }
    // Num Lock is on when the keypad types digits.
    name(WM_KEYDOWN, key, Held { locks: 0, ..held }).map(Value::Name)
}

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
        #[cfg(feature = "tray")]
        VK_BACK => "Backspace",
        #[cfg(feature = "tray")]
        VK_INSERT => "Insert",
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

/// Snapshot modifiers and toggles together on the thread that took the message.
pub unsafe fn message_keys() -> Held {
    let mut state = [0; 256];
    let ready = GetKeyboardState(state.as_mut_ptr()) != 0;
    let key = |vk: u16| {
        if ready {
            state[usize::from(vk)]
        } else {
            let value = GetKeyState(vk.into());
            (value as u8 & 1) | if value < 0 { 0x80 } else { 0 }
        }
    };
    let down = |vk| key(vk) & 0x80 != 0;
    let held = Held {
        shift: down(VK_SHIFT),
        control: down(VK_CONTROL),
        alt: down(VK_MENU),
        meta: down(VK_LWIN) || down(VK_RWIN),
        locks: 0,
    };
    crate::turns::with_locks(held, key(VK_CAPITAL), key(VK_NUMLOCK), key(VK_SCROLL))
}

pub unsafe fn modifiers() -> Held {
    Held {
        locks: 0,
        ..message_keys()
    }
}

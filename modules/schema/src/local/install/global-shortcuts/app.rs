//! Hears a shortcut of the app while the person works in any program.
use exact_app::{Error, Stream};
use exact_types::{GlobalShortcut, GlobalShortcutOptions};
use std::cell::RefCell;
use std::{
    ptr::null_mut,
    thread::{spawn, JoinHandle},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{GetLastError, ERROR_HOTKEY_ALREADY_REGISTERED, ERROR_SUCCESS},
        System::{Registry::*, Threading::GetCurrentThreadId},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

/// The sender and the thread of each shortcut that the page has opened. A shortcut that Windows
/// refused stays here too, so that the page keeps the reason.
#[derive(Default)]
struct Provider(RefCell<Vec<(Stream<GlobalShortcut>, JoinHandle<()>)>>);

exact_app::export!(Provider: globalShortcut);

impl Provider {
    async fn global_shortcut(
        &self,
        args: GlobalShortcutOptions,
        sender: Stream<GlobalShortcut>,
    ) -> Result<(), Error> {
        let mut listeners = self.0.borrow_mut();
        // A closed shortcut keeps its keys until its thread ends, and this one can ask for them.
        let opened = std::mem::take(&mut *listeners).into_iter();
        let (closed, open): (Vec<_>, _) = opened.partition(|(sender, _)| sender.is_closed());
        *listeners = open;
        for (_, thread) in closed {
            let _ = thread.join();
        }
        let listener = sender.clone();
        let thread = spawn(move || unsafe { listen(&listener, &args.keys) });
        listeners.push((sender, thread));
        Ok(())
    }
}

/// Hold the keys until the page closes the stream. Windows sends the presses to this thread.
unsafe fn listen(sender: &Stream<GlobalShortcut>, keys: &str) {
    let said = |reason: &str, presses| {
        let _ = sender.push(GlobalShortcut {
            registered: reason.is_empty(),
            reason: reason.into(),
            presses,
        });
    };
    let Some((modifiers, key)) = chord(keys) else {
        return said("unsupported", 0.);
    };
    if key == VK_SNAPSHOT && modifiers == 0 && captures_screen() {
        return said("reserved", 0.);
    }
    if RegisterHotKey(null_mut(), 1, modifiers | MOD_NOREPEAT, key.into()) == 0 {
        let taken = GetLastError() == ERROR_HOTKEY_ALREADY_REGISTERED;
        return said(if taken { "taken" } else { "unsupported" }, 0.);
    }
    // A thread can be sent messages once it has looked for one.
    let mut message = std::mem::zeroed();
    PeekMessageW(&mut message, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
    let thread = GetCurrentThreadId();
    sender.on_close(move || {
        PostThreadMessageW(thread, WM_QUIT, 0, 0);
    });
    let mut presses = 0.;
    said("", presses);
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        if message.message == WM_HOTKEY {
            presses += 1.;
            said("", presses);
        }
    }
    UnregisterHotKey(null_mut(), 1);
}

/// The modifiers and the key of a chord, written as in `aria-keyshortcuts`. A key that people
/// type or move with needs Control, Alt or Meta, because no other program hears it any more.
unsafe fn chord(keys: &str) -> Option<(u32, u16)> {
    let (held, key) = match keys.strip_suffix("++") {
        Some(held) => (Some(held), "+"),
        None => match keys.rsplit_once('+') {
            Some((held, key)) => (Some(held), key),
            None => (None, keys),
        },
    };
    let mut modifiers = 0;
    for name in held.into_iter().flat_map(|held| held.split('+')) {
        modifiers |= match name {
            "Control" | "Mod" => MOD_CONTROL,
            "Shift" => MOD_SHIFT,
            "Alt" => MOD_ALT,
            "Meta" => MOD_WIN,
            _ => return None,
        };
    }
    let function = key.strip_prefix('F').and_then(|n| n.parse::<u16>().ok());
    if let Some(n) = function.filter(|n| (1..=24).contains(n) && key == format!("F{n}")) {
        return Some((modifiers, VK_F1 + n - 1));
    }
    let key = match key {
        "PrintScreen" => return Some((modifiers, VK_SNAPSHOT)),
        "Pause" => return Some((modifiers, VK_PAUSE)),
        "Space" | " " => VK_SPACE,
        "Enter" => VK_RETURN,
        "Tab" => VK_TAB,
        "Escape" => VK_ESCAPE,
        "Backspace" => VK_BACK,
        "Delete" => VK_DELETE,
        "Insert" => VK_INSERT,
        "Home" => VK_HOME,
        "End" => VK_END,
        "PageUp" => VK_PRIOR,
        "PageDown" => VK_NEXT,
        "ArrowLeft" => VK_LEFT,
        "ArrowRight" => VK_RIGHT,
        "ArrowUp" => VK_UP,
        "ArrowDown" => VK_DOWN,
        typed => {
            let mut typed = if typed == "Plus" { "+" } else { typed }.chars();
            let (typed, None) = (typed.next()?, typed.next()) else {
                return None;
            };
            if typed.is_ascii_alphanumeric() {
                typed.to_ascii_uppercase() as u16
            } else {
                // Punctuation is on another key in each layout, often with Shift.
                let found = VkKeyScanW(u16::try_from(u32::from(typed)).ok()?);
                let shift = found >> 8;
                if found == -1 || shift > 1 {
                    return None;
                }
                modifiers |= if shift == 1 { MOD_SHIFT } else { 0 };
                (found & 0xff) as u16
            }
        }
    };
    (modifiers & !MOD_SHIFT != 0).then_some((modifiers, key))
}

/// Whether bare Print Screen opens the screen capture of Windows, which it does until the person
/// turns that off. Windows accepts the registration then and never sends the key.
unsafe fn captures_screen() -> bool {
    let mut enabled = 1u32;
    let known = RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Control Panel\\Keyboard"),
        w!("PrintScreenKeyForSnippingEnabled"),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&raw mut enabled).cast(),
        &mut 4,
    );
    known != ERROR_SUCCESS || enabled != 0
}

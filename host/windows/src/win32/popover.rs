//! The system menu of a button in the page (LLP 1271.005 D13).
//!
//! The engine's half, which says when, what and where, is `popover.rs`.
use super::*;
use crate::popover::{Edge, Shown};
use display::Rect;
use std::sync::{Arc, Mutex};

/// The engine has another menu to show, or none.
pub(super) const CHANGED: u32 = WM_APP + 56;

/// What the two threads tell each other.
#[derive(Default)]
pub(crate) struct Slot(Mutex<State>);

#[derive(Default)]
struct State {
    next: Option<Arc<Shown>>,
    tracking: Tracking,
}

#[derive(Default)]
enum Tracking {
    #[default]
    Idle,
    Open(Arc<Shown>),
    Refreshing,
    Closed(u64),
}

pub(crate) struct Closed {
    pub serial: u64,
    /// The node and the generation of the row that the person picked.
    pub picked: Option<(u32, u32)>,
    /// The button whose press closed the menu and did nothing else.
    pub button: Option<u32>,
}

/// Give the window the menu to show now.
pub(super) fn publish<C: crate::Sources>(
    handle: usize,
    display: &mut Display<C>,
    minimized: bool,
) -> Result<(), String> {
    let shown = display.settle_popover(minimized)?;
    let slot = display.view.targets.popover.clone();
    let mut state = slot.0.lock().unwrap();
    if state.next.as_deref() == shown.as_ref() {
        return Ok(());
    }
    state.next = shown.map(Arc::new);
    drop(state);
    match unsafe { PostMessageW(handle as HWND, CHANGED, 0, 0) } {
        0 => Err(error("posting a menu")),
        _ => Ok(()),
    }
}

/// Show the menu that the engine gave, and say how it closed. `foreground` tells whether a press
/// in the window can reach the clipboard.
pub(super) unsafe fn show(
    hwnd: HWND,
    targets: &Targets,
    foreground: impl Fn() -> bool,
) -> Option<Message> {
    let shown = {
        let mut state = targets.popover.0.lock().unwrap();
        match &state.tracking {
            Tracking::Open(open) => {
                let changed = state.next.as_ref() != Some(open);
                drop(state);
                // Only this window thread dispatches messages inside TrackPopupMenuEx.
                if changed && EndMenu() != 0 {
                    targets.popover.0.lock().unwrap().tracking = Tracking::Refreshing;
                }
                return None;
            }
            Tracking::Refreshing => return None,
            Tracking::Closed(serial) if state.next.as_ref()?.menu.serial == *serial => return None,
            _ => {}
        }
        let shown = state.next.clone()?;
        state.tracking = Tracking::Open(shown.clone());
        shown
    };
    // The menu loop dispatches window messages. It must own no locks.
    let row = track(hwnd, &shown);
    let serial = shown.menu.serial;
    let (waits, moved) = {
        let mut state = targets.popover.0.lock().unwrap();
        let ended = matches!(state.tracking, Tracking::Refreshing);
        let next = state.next.as_deref();
        let moved = row.is_none() && next.is_some_and(|n| n.resumes(&shown, ended));
        let waits = moved || next.is_some_and(|n| n.menu.serial != serial);
        state.tracking = if moved {
            Tracking::Idle
        } else {
            Tracking::Closed(serial)
        };
        (waits, moved)
    };
    if waits {
        PostMessageW(hwnd, CHANGED, 0, 0);
    }
    if moved {
        return None;
    }
    let button = match row {
        None => pass_over(hwnd, &shown),
        Some(_) => None,
    };
    let mut message = targets.capture(Input::Tick);
    message.popover = Some(Closed {
        serial,
        picked: row,
        button,
    });
    if row.is_some() && foreground() {
        message.press = Some(targets.copies.lock().unwrap().interval());
    }
    Some(message)
}

/// The node and generation of the chosen command.
unsafe fn track(hwnd: HWND, shown: &Shown) -> Option<(u32, u32)> {
    let focus = GetFocus();
    if focus != hwnd && IsChild(hwnd, focus) == 0 {
        return None;
    }
    let mut origin = POINT::default();
    if ClientToScreen(hwnd, &mut origin) == 0 {
        return None;
    }
    let mut images = menu::Images::new(&shown.icons);
    let popup = menu::Popup::new()?;
    let mut choices = Vec::new();
    popup.commands(&shown.menu, &mut choices, &mut images)?;
    let on_screen = |r: Rect| RECT {
        left: origin.x + r.x,
        top: origin.y + r.y,
        right: origin.x + r.x + r.w,
        bottom: origin.y + r.y + r.h,
    };
    let keep = shown.beside.map(|r| TPMPARAMS {
        cbSize: size_of::<TPMPARAMS>() as u32,
        rcExclude: on_screen(r),
    });
    let command = TrackPopupMenuEx(
        popup.0,
        TPM_RETURNCMD | TPM_NONOTIFY | flags(shown),
        origin.x + shown.across.0,
        origin.y + shown.down.0,
        hwnd,
        keep.as_ref().map_or(null(), |keep| keep),
    );
    choices
        .get(usize::try_from(command).ok()?.checked_sub(1)?)
        .copied()
}

/// How the system lays the menu against its point.
fn flags(shown: &Shown) -> TRACK_POPUP_MENU_FLAGS {
    let rtl = shown.menu.binding.rtl;
    // Not seen on a screen: a mirrored menu is expected to swap the left and the right edge.
    let across = match shown.across.1 {
        Edge::Middle => TPM_CENTERALIGN,
        edge if (edge == Edge::Far) != rtl => TPM_RIGHTALIGN,
        _ => TPM_LEFTALIGN,
    };
    let down = match shown.down.1 {
        Edge::Near => TPM_TOPALIGN,
        Edge::Middle => TPM_VCENTERALIGN,
        Edge::Far => TPM_BOTTOMALIGN,
    };
    let turn = if shown.sideways {
        TPM_HORIZONTAL
    } else {
        TPM_VERTICAL
    };
    let either = match shown.menu.binding.anchor {
        Some(_) => TPM_RIGHTBUTTON,
        None => TPM_LEFTBUTTON,
    };
    across | down | turn | either | if rtl { TPM_LAYOUTRTL } else { 0 }
}

/// Windows leaves the press that closed a menu in the queue. On a button of the menu it would
/// open the menu again. Returns that button.
unsafe fn pass_over(hwnd: HWND, shown: &Shown) -> Option<u32> {
    let mut press = MSG::default();
    let mut peek = |remove| {
        if PeekMessageW(&mut press, hwnd, WM_LBUTTONDOWN, WM_LBUTTONDOWN, remove) == 0 {
            return None;
        }
        let [x, y] = [press.lParam, press.lParam >> 16].map(|at| at as i16 as i32);
        shown.reopens(x, y)
    };
    peek(PM_NOREMOVE)?;
    peek(PM_REMOVE)
}

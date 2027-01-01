//! The travel of a finger and of a touchpad, in a window whose app has `refresh` (LLP 1271.005 D16).
use super::Port;
use crate::{
    pull::{Finger, Report},
    Input, Puller,
};
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ScreenToClient,
    System::SystemServices::{
        GC_PAN, GC_PAN_WITH_GUTTER, GC_PAN_WITH_INERTIA, GC_PAN_WITH_SINGLE_FINGER_HORIZONTALLY,
        GC_PAN_WITH_SINGLE_FINGER_VERTICALLY, MK_CONTROL, MK_SHIFT,
    },
    UI::{
        Input::{
            GetCurrentInputMessageSource,
            Touch::{
                CloseGestureInfoHandle, GetGestureInfo, SetGestureConfig, GESTURECONFIG,
                GESTUREINFO, GESTURENOTIFYSTRUCT, GID_PAN,
            },
            IMDT_TOUCHPAD, INPUT_MESSAGE_SOURCE,
        },
        WindowsAndMessaging::{
            PostQuitMessage, GF_BEGIN, GF_END, GF_INERTIA, USER_DEFAULT_SCREEN_DPI, WHEEL_DELTA,
            WM_GESTURE, WM_GESTURENOTIFY, WM_MOUSEWHEEL,
        },
    },
};

/// The finger that pans the window of an app with `refresh`.
#[derive(Default)]
pub(super) struct Pans(Cell<Option<Finger>>);

impl Pans {
    /// A window without a pull leaves its gestures and its touchpad as they are.
    pub(super) fn of(plan: &exact_plan::Plan) -> Option<Self> {
        display::host::pull::uses(plan).then(Self::default)
    }
}

pub(super) unsafe fn handle(port: &Port, message: u32, w: usize, l: isize) -> Option<isize> {
    let pans = port.pans.as_ref()?;
    match message {
        WM_GESTURENOTIFY => {
            // SAFETY: Windows lends this structure for the duration of the message.
            let start = (*(l as *const GESTURENOTIFYSTRUCT)).ptsLocation;
            let at = client(port.hwnd, start.x, start.y)?;
            let dpi = port.targets.look.dpi(port.hwnd) as i32;
            let layout = |n| n * USER_DEFAULT_SCREEN_DPI as i32 / dpi;
            config(port.hwnd, port.targets.pans(layout(at.x), layout(at.y)));
            // Windows asks that DefWindowProc sees the message too.
            None
        }
        WM_GESTURE => {
            let mut info = GESTUREINFO {
                cbSize: size_of::<GESTUREINFO>() as u32,
                ..Default::default()
            };
            if GetGestureInfo(l as _, &mut info) == 0 || info.dwID != GID_PAN {
                return None;
            }
            let at = client(port.hwnd, info.ptsLocation.x, info.ptsLocation.y)?;
            let has = |flag| info.dwFlags & flag != 0;
            let report = Report {
                at: (at.x, at.y),
                begins: has(GF_BEGIN),
                lifted: has(GF_INERTIA | GF_END),
                ends: has(GF_END),
            };
            let mut finger = pans.0.get();
            let input = Finger::pan(&mut finger, report, port.targets.look.dpi(port.hwnd));
            pans.0.set(finger);
            post(port, input);
            CloseGestureInfoHandle(l as _);
            Some(0)
        }
        WM_MOUSEWHEEL if w as u32 & (MK_SHIFT | MK_CONTROL) == 0 && touchpad() => {
            let at = client(port.hwnd, l as i16, (l >> 16) as i16)?;
            let delta = (w >> 16) as i16 as f32;
            let by = -delta * 48. / WHEEL_DELTA as f32;
            post(port, Input::Pull(at.x, at.y, by, Puller::Touchpad));
            Some(0)
        }
        _ => None,
    }
}

/// Let one finger pan up and down, or leave it to the mouse messages that Windows makes of it.
unsafe fn config(hwnd: HWND, pans: bool) {
    let up_and_down = GC_PAN | GC_PAN_WITH_SINGLE_FINGER_VERTICALLY | GC_PAN_WITH_INERTIA;
    let config = GESTURECONFIG {
        dwID: GID_PAN,
        dwWant: if pans { up_and_down } else { 0 },
        dwBlock: if pans {
            GC_PAN_WITH_SINGLE_FINGER_HORIZONTALLY | GC_PAN_WITH_GUTTER
        } else {
            GC_PAN
        },
    };
    SetGestureConfig(hwnd, 0, 1, &config, size_of::<GESTURECONFIG>() as u32);
}

unsafe fn touchpad() -> bool {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    GetCurrentInputMessageSource(&mut source) != 0 && source.deviceType == IMDT_TOUCHPAD
}

unsafe fn client(hwnd: HWND, x: i16, y: i16) -> Option<POINT> {
    let mut at = POINT {
        x: x.into(),
        y: y.into(),
    };
    (ScreenToClient(hwnd, &mut at) != 0).then_some(at)
}

/// A full queue would lose the end of a pull.
unsafe fn post(port: &Port, input: Input) {
    use std::sync::mpsc::TrySendError;
    if let Err(TrySendError::Full(_)) = port.tx.try_send(port.targets.capture(input)) {
        PostQuitMessage(2);
    }
}

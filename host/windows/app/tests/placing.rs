//! Where the installed `desktop-window` module puts a window (LLP 1271.008 D11). The tests call
//! nothing of Windows, so they run on every host.
#![cfg(feature = "modules")]
#![allow(dead_code)]
#[path = "../../../../modules/schema/src/local/install/desktop-window/placement.rs"]
mod provider;
use provider::{placed, Display};

use windows_sys::Win32::Foundation::HWND;
pub fn hold_shape(_: HWND, _: f64) {}
pub fn shaped(_: HWND, _: f64) -> Option<[i32; 2]> {
    None
}
pub struct SetBoundsOptions {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub animate: bool,
}
pub struct SetAspectRatioOptions {
    pub ratio: f64,
}
pub struct WindowBounds {
    pub screen_x: f64,
    pub screen_y: f64,
    pub outer_width: f64,
    pub outer_height: f64,
    pub avail_left: f64,
    pub avail_top: f64,
    pub avail_width: f64,
    pub avail_height: f64,
}
/// The primary display at 150 percent, and one at 100 percent on its left. Each has a taskbar.
fn displays() -> [Display; 2] {
    [
        Display {
            area: [0., 0., 2880., 1800.],
            work: [0., 0., 2880., 1728.],
            scale: 1.5,
        },
        Display {
            area: [-1920., 0., 0., 1080.],
            work: [-1920., 0., 0., 1032.],
            scale: 1.,
        },
    ]
}

#[test]
fn seeded_a_frame_has_the_scale_of_the_display_that_holds_it() {
    let displays = displays();
    for (asked, pixels, holder) in [
        ([100., 60., 900., 660.], [150., 90., 1350., 990.], 0),
        ([-1820., 60., -1020., 660.], [-1820., 60., -1020., 660.], 1),
        // The page's units end at 1920 by 1200 here, so this frame touches the corner.
        ([1520., 852., 1920., 1152.], [2280., 1278., 2880., 1728.], 0),
    ] {
        assert_eq!(placed(&displays, asked), pixels);
        assert_eq!(displays[holder].units(pixels), asked);
    }
}

#[test]
fn seeded_the_title_bar_stays_in_reach() {
    let displays = displays();
    for (asked, pixels) in [
        // Above the display, behind the taskbar and far to the right.
        ([100., -50., 900., 550.], [150., 0., 1350., 900.]),
        ([100., 1130., 900., 1730.], [150., 1680., 1350., 2580.]),
        ([1e6, 60., 1e6 + 800., 660.], [2580., 90., 3780., 990.]),
        // Far to the left, 200 units of the title bar remain. A narrow window stays whole.
        ([-1e6, 60., 800. - 1e6, 660.], [-2520., 60., -1720., 660.]),
        ([-1e6, 60., 150. - 1e6, 660.], [-1920., 60., -1770., 660.]),
        // Windows lets no window be wider than all displays together.
        ([-5e5, 60., 6e5, 660.], [-4500., 90., 300., 990.]),
        // A window may span the displays.
        ([-400., 60., 100., 660.], [-400., 60., 100., 660.]),
    ] {
        assert_eq!(placed(&displays, asked), pixels, "{asked:?}");
    }
}

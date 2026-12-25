//! Exercise the real executable. Only address the window owned by this child.
//!
//! A test may read the surface of a window that it opened itself on a private desktop that it made
//! itself. It never reads the screen's DC, nor the DC or surface of a window on the signed-in
//! desktop, and it sends no real pointer or key input. A person may be using the computer.
use exact_windows::{Display, Input, Program};
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT, RECT},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

#[cfg(all(feature = "reads", feature = "fields"))]
mod feed;
#[cfg(feature = "files")]
mod files;
#[cfg(feature = "global-shortcuts")]
mod hotkey;
#[cfg(any(
    feature = "player",
    feature = "files",
    feature = "global-shortcuts",
    all(feature = "reads", feature = "fields"),
    not(feature = "warp")
))]
mod isolated;
#[cfg(feature = "player")]
mod player;
#[cfg(not(feature = "warp"))]
mod presented;
#[cfg(any(
    feature = "player",
    feature = "files",
    all(feature = "reads", feature = "fields"),
    not(feature = "warp")
))]
mod process;

#[cfg(feature = "shortcut-menu")]
#[path = "../../src/win32/menu.rs"]
mod menu;

#[test]
fn seeded_rejected_window_releases_its_class_for_the_next_tally() {
    unsafe extern "system" fn refuse(_: HWND, _: u32, _: usize, _: isize) -> isize {
        0 // Reject WM_NCCREATE.
    }

    let plan = contract::compile(include_str!("../tally.contract")).unwrap();
    let name = w!("TallyWindow");
    let title = w!("Visitors");
    let size = (512, 384);
    unsafe {
        // Choose a different context from the preview's per-monitor v2.
        let dpi = DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE;
        let previous = SetThreadDpiAwarenessContext(dpi);
        assert!(!previous.is_null());
        let rejected = exact_windows::with_window_class(Some(refuse), name, title, 0, size, |_| {
            panic!("refused window entered the pump")
        });
        let error = rejected.unwrap_err();
        assert!(error.contains("CreateWindowExW"), "{error}");
        assert!(!error.contains("(os error 0)"), "{error}");
        let mut window = null_mut();
        let show = |hwnd| {
            window = hwnd;
            assert_ne!(
                AreDpiAwarenessContextsEqual(dpi, GetWindowDpiAwarenessContext(hwnd)),
                0
            );
            let mut text = [0; 32];
            let len = GetClassNameW(hwnd, text.as_mut_ptr(), text.len() as i32);
            assert_eq!(
                String::from_utf16_lossy(&text[..len as usize]),
                "TallyWindow"
            );
            let len = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
            assert_eq!(String::from_utf16_lossy(&text[..len as usize]), "Visitors");
            let mut rect = RECT::default();
            assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
            assert_eq!((rect.right - rect.left, rect.bottom - rect.top), size);
            assert_ne!(GetClientRect(hwnd, &mut rect), 0);
            let pixels = exact_windows::client_size(hwnd).unwrap();
            assert_eq!(pixels, (rect.right as u32, rect.bottom as u32));
            let display = reference(&plan.encode(), "/", pixels, GetDpiForWindow(hwnd));
            assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
            Err("pump stopped".to_owned())
        };
        let result =
            exact_windows::with_window_class(Some(DefWindowProcW), name, title, 0, size, show);
        assert!(!SetThreadDpiAwarenessContext(previous).is_null());
        assert_eq!(result.unwrap_err(), "pump stopped");
        assert_eq!(IsWindow(window), 0);
        exact_windows::with_window_class(Some(DefWindowProcW), name, title, 0, size, |_| Ok(()))
            .expect("the class must be reusable after a pump error");
    }
}

#[cfg(feature = "file-picker")]
#[test]
fn seeded_picker_teardown_keeps_the_startup_apartment_until_window_exit() {
    use windows::Win32::System::Com::*;
    std::thread::spawn(|| unsafe {
        exact_windows::run_desktop("Open", || {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let picker = CoGetContextToken().unwrap();
            CoUninitialize();
            assert_eq!(CoGetContextToken().unwrap(), picker);
            Ok(())
        })
        .unwrap();
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        CoUninitialize();
    })
    .join()
    .unwrap();
}

#[cfg(feature = "shortcut-menu")]
#[test]
fn seeded_native_menu_preserves_literal_names_and_disabled_commands() {
    let rows = [("A & B".to_owned(), false), ("お茶".to_owned(), true)];
    let menu = menu::Popup::build(&rows).unwrap();
    unsafe {
        let raw = menu.0;
        assert_eq!(GetMenuItemCount(raw), 2);
        assert_eq!(GetMenuItemID(raw, 0), 1);
        assert_ne!(GetMenuState(raw, 0, MF_BYPOSITION) & MF_GRAYED, 0);
        assert_eq!(GetMenuState(raw, 1, MF_BYPOSITION) & MF_GRAYED, 0);
        for (index, expected) in ["A && B", "お茶"].iter().enumerate() {
            let mut buf = [0u16; 32];
            let len = GetMenuStringW(raw, index as u32, buf.as_mut_ptr(), 32, MF_BYPOSITION);
            assert_eq!(&String::from_utf16(&buf[..len as usize]).unwrap(), expected);
        }
        drop(menu);
        assert_eq!(IsMenu(raw), 0);
    }
}

#[cfg_attr(feature = "warp", allow(dead_code))]
fn until<T>(what: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg_attr(feature = "warp", allow(dead_code))]
unsafe fn find_window(pid: u32) -> Option<HWND> {
    let mut hwnd = null_mut();
    loop {
        hwnd = FindWindowExW(null_mut(), hwnd, w!("ExactWindow"), null());
        if hwnd.is_null() {
            return None;
        }
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == pid && IsWindowVisible(hwnd) != 0 {
            return Some(hwnd);
        }
    }
}

#[cfg(any(feature = "player", feature = "files"))]
fn check_full_screen(exe: &str, argument: &std::path::Path) -> windows_core::Result<()> {
    use windows::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    use windows_sys::Win32::{Graphics::Gdi::*, UI::Input::KeyboardAndMouse::*};
    let desktop = isolated::enter()?;
    unsafe {
        let (process, pid) = process::start(
            desktop.as_ref(),
            exe,
            &format!(r#""{}""#, argument.display()),
        )?;
        let window = until("visible app window", || find_window(pid));
        let bounds = |r: RECT| [r.left, r.top, r.right, r.bottom];
        let frame = || {
            let mut rect = RECT::default();
            assert_ne!(GetWindowRect(window, &mut rect), 0);
            let style = GetWindowLongW(window, GWL_STYLE) as u32;
            (bounds(rect), style & WS_OVERLAPPEDWINDOW, IsZoomed(window))
        };
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        assert_ne!(GetMonitorInfoW(screen, &mut monitor), 0);
        let send = |msg, key, data| {
            let mut answer = 0;
            assert_ne!(
                SendMessageTimeoutW(window, msg, key, data, SMTO_ABORTIFHUNG, 5000, &mut answer),
                0
            );
        };
        let normal = frame();
        for exit in [VK_ESCAPE, VK_F11] {
            let before = frame();
            assert_eq!(before.1, WS_OVERLAPPEDWINDOW);
            send(WM_KEYDOWN, VK_F11 as usize, 1);
            let full = frame();
            assert_eq!(full.1, 0);
            assert_eq!(full.0, bounds(monitor.rcMonitor));
            send(WM_KEYDOWN, VK_F11 as usize, 1 | (1 << 30));
            assert_eq!(frame(), full);
            send(WM_KEYDOWN, exit as usize, 1);
            assert_eq!(frame(), before);
            if exit == VK_ESCAPE {
                send(WM_SYSCOMMAND, SC_MAXIMIZE as usize, 0);
                assert_ne!(IsZoomed(window), 0);
            }
        }
        send(WM_SYSCOMMAND, SC_RESTORE as usize, 0);
        assert_eq!(frame(), normal);
        assert_ne!(PostMessageW(window, WM_CLOSE, 0, 0), 0);
        assert_eq!(WaitForSingleObject(*process.0, 8000), WAIT_OBJECT_0);
    }
    Ok(())
}

// Sample near the centre of the source pixel in the stretched bitmap.
fn physical(v: i32, pixels: i32, units: i32) -> i32 {
    (2 * v + 1) * pixels / (2 * units)
}

fn reference(bytes: &[u8], route: &str, pixels: (u32, u32), dpi: u32) -> Display {
    let program = Program::decode(bytes, route).unwrap();
    #[cfg(feature = "directwrite")]
    let program = program.with_directwrite();
    let mut display = Display::open(&program, pixels, dpi, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    display
}

fn activate(display: &mut Display, at: POINT) {
    for input in [Input::Down(at.x, at.y), Input::Up(at.x, at.y)] {
        display.dispatch(input, |frame, _| Ok(frame)).unwrap();
    }
}

#[test]
fn seeded_desktop_reference_uses_the_executables_text_and_scale() {
    let plan = contract::compile(include_str!("../labels.contract")).unwrap();
    let mut display = reference(&plan.encode(), "/", (960, 720), 144);
    let first = display.host.presented().unwrap();
    let frame = &first.frame;
    let native = cfg!(feature = "directwrite");
    assert_eq!(
        (frame.width, frame.height),
        if native { (960, 720) } else { (640, 480) }
    );
    assert_eq!(
        frame.pixels.iter().any(|&p| {
            let [_, r, g, b] = p.to_be_bytes();
            r != g || g != b
        }),
        native
    );
    let button = first.controls[0].rect;
    activate(
        &mut display,
        POINT {
            x: physical(button.x + 8, 960, 640),
            y: physical(button.y + 8, 720, 480),
        },
    );
    assert_eq!(display.host.text("status").as_deref(), Some("أهلاً وسهلاً"));
}

//! Compare what a window shows with the CPU reference. The window opens on a private desktop and
//! the copy comes from its own surface. A DirectComposition build has no surface to read.
use super::*;
use exact_windows::Frame;
use std::path::PathBuf;
use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::{StationsAndDesktops::*, Threading::*},
};
use windows_core::{Result, HSTRING};
use windows_sys::Win32::{Graphics::Gdi::*, UI::Input::KeyboardAndMouse::*};

struct App {
    process: process::Process,
    plan: PathBuf,
}

impl Drop for App {
    fn drop(&mut self) {
        // The host may still read its plan.
        unsafe {
            let _ = TerminateProcess(*self.process.0, 1);
            WaitForSingleObject(*self.process.0, 10_000);
        }
        let _ = std::fs::remove_file(&self.plan);
    }
}

/// Whether this thread, and so the window it finds, is on the desktop that the test made.
fn private(made: &HSTRING) -> Result<bool> {
    let mut name = [0u16; 128];
    unsafe {
        let desktop = HANDLE(GetThreadDesktop(GetCurrentThreadId())?.0);
        let (into, bytes) = (name.as_mut_ptr().cast(), size_of_val(&name) as u32);
        GetUserObjectInformationW(desktop, UOI_NAME, Some(into), bytes, None)?;
    }
    Ok(name.split(|&unit| unit == 0).next() == Some(&made[..]))
}

fn expect(desktop: &HSTRING, hwnd: HWND, frame: &Frame, samples: &[usize], what: &str) {
    assert!(private(desktop).unwrap(), "not on the private desktop");
    let mut client = RECT::default();
    assert_ne!(unsafe { GetClientRect(hwnd, &mut client) }, 0);
    assert!(!samples.is_empty());
    until(what, || unsafe {
        let window = GetDC(hwnd);
        assert!(!window.is_null());
        let dc = CreateCompatibleDC(window);
        let bitmap = CreateCompatibleBitmap(window, client.right, client.bottom);
        let old = SelectObject(dc, bitmap);
        let (w, h) = (client.right, client.bottom);
        let copied = BitBlt(dc, 0, 0, w, h, window, 0, 0, SRCCOPY);
        ReleaseDC(hwnd, window);
        let matched = copied != 0
            && samples.iter().all(|&i| {
                let width = frame.width as i32;
                let x = physical(i as i32 % width, client.right, width);
                let y = physical(i as i32 / width, client.bottom, frame.height as i32);
                GetPixel(dc, x, y) == frame.pixels[i].swap_bytes() >> 8
            });
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        matched.then_some(())
    });
}

enum Drive {
    Hello,
    Routes,
    Fills,
    Posted,
}

fn run(desktop: &HSTRING, source: &str, drive: Drive) {
    let plan = contract::compile(source).unwrap();
    let path = std::env::temp_dir().join(format!(
        "exact-{}-{:?}-試験.plan",
        std::process::id(),
        std::thread::current().id()
    ));
    let bytes = plan.encode();
    std::fs::write(&path, &bytes).unwrap();
    let route = matches!(drive, Drive::Routes).then_some("/items/a");
    let arguments = format!(r#""{}" {}"#, path.display(), route.unwrap_or_default());
    let exe = env!("CARGO_BIN_EXE_exact-windows");
    let (process, pid) = unsafe { process::start(desktop, exe, &arguments) }.unwrap();
    let app = App {
        process,
        plan: path,
    };
    let ended = |wait| unsafe { WaitForSingleObject(*app.process.0, wait) } == WAIT_OBJECT_0;
    let hwnd = until("visible Exact window", || unsafe {
        assert!(!ended(0), "host exited early");
        find_window(pid)
    });
    let caption = |expected: &str| {
        until(expected, || {
            let mut text = [0; 64];
            let len = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
            (String::from_utf16_lossy(&text[..len as usize]) == expected).then_some(())
        })
    };
    if matches!(drive, Drive::Posted) {
        caption("来場者 0");
    }
    unsafe {
        assert_ne!(
            SetWindowPos(
                hwnd,
                null_mut(),
                16,
                16,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER
            ),
            0
        );
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
    assert!(dpi > 0);
    let mut rect = RECT::default();
    assert_ne!(unsafe { GetClientRect(hwnd, &mut rect) }, 0);
    let pixels = |units: f64| (units * dpi as f64 / 96.).round() as i32;
    assert_eq!((rect.right, rect.bottom), (pixels(640.), pixels(480.)));
    let mut display = reference(
        &bytes,
        route.unwrap_or("/"),
        (rect.right as u32, rect.bottom as u32),
        dpi as u32,
    );
    let host = &display.host;
    if matches!(drive, Drive::Fills) {
        let mut commands = Vec::new();
        let staged = host.stage_layers::<true>(Vec::new(), &mut commands, |_| Default::default());
        assert!(!commands.is_empty() && staged.frame.pixels.is_empty());
    }
    let shown = host.presented().unwrap();
    let initial = &shown.frame;
    let ink = initial
        .pixels
        .iter()
        .position(|&p| p != 0xffffffff)
        .unwrap();
    expect(
        desktop,
        hwnd,
        initial,
        // The desktop can clip the bottom corners of the window.
        &[
            ink,
            initial.pixels.len() - initial.width as usize / 2,
            initial.pixels.len() / 2 - 1,
        ],
        "first frame",
    );
    let post = |message, key, point| {
        assert_ne!(unsafe { PostMessageW(hwnd, message, key, point) }, 0);
    };
    if matches!(drive, Drive::Posted) {
        // A cancelled shutdown must leave the same window interactive.
        unsafe {
            let mut answer = 0;
            let replied = SendMessageTimeoutW(
                hwnd,
                WM_QUERYENDSESSION,
                0,
                ENDSESSION_CLOSEAPP as isize,
                SMTO_ABORTIFHUNG,
                2000,
                &mut answer,
            );
            assert_ne!(replied, 0);
            assert_ne!(answer, 0);
        }
        post(WM_ENDSESSION, 0, ENDSESSION_CLOSEAPP as isize);
    }
    if !matches!(drive, Drive::Hello) {
        let button = if route.is_some() {
            let id = host.find("about-link").unwrap();
            shown.controls.iter().find(|c| c.node == id).unwrap().rect
        } else {
            shown.controls[0].rect
        };
        let (x, y) = (button.x + button.w / 2, button.y + button.h / 2);
        let initial = initial.clone();
        let at = POINT {
            x: physical(x, rect.right, 640),
            y: physical(y, rect.bottom, 480),
        };
        activate(&mut display, at);
        let host = &display.host;
        if route.is_some() {
            assert_eq!(host.url(), "/about");
        } else if !matches!(drive, Drive::Fills) {
            assert_eq!(host.text("total").as_deref(), Some("Total: 1"));
        }
        let added = &host.presented().unwrap().frame;
        let changed: Vec<_> = (0..added.pixels.len())
            .filter(|&i| added.pixels[i] != initial.pixels[i])
            .collect();
        expect(desktop, hwnd, &initial, &changed, "before activation");
        let point = (at.y << 16 | at.x) as isize;
        post(WM_LBUTTONDOWN, 1, point);
        post(WM_LBUTTONUP, 0, point);
        expect(desktop, hwnd, added, &changed, "after activation");
        if matches!(drive, Drive::Posted) {
            caption("来場者 1");
        }
        unsafe {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            assert_ne!(
                GetGUIThreadInfo(GetWindowThreadProcessId(hwnd, null_mut()), &mut info),
                0
            );
            assert!(info.hwndCapture.is_null(), "lost capture release");
        }
        let keys: &[u16] = if matches!(drive, Drive::Fills) {
            post(WM_LBUTTONDOWN, 1, point);
            post(WM_LBUTTONUP, 0, point);
            &[]
        } else if route.is_some() {
            &[VK_BROWSER_BACK]
        } else {
            &[VK_TAB, VK_RETURN]
        };
        for &code in keys {
            post(WM_KEYDOWN, code as usize, 1);
        }
        expect(desktop, hwnd, &initial, &changed, "return to initial state");
        if matches!(drive, Drive::Posted) {
            caption("来場者 0");
        }
    }
    post(WM_CLOSE, 0, 0);
    assert!(ended(10_000), "waiting for clean shutdown");
    let mut code = 1;
    unsafe { GetExitCodeProcess(*app.process.0, &mut code) }.unwrap();
    assert_eq!(code, 0);
}

#[test]
fn seeded_a_copy_needs_the_desktop_that_the_test_made() -> Result<()> {
    let here = || unsafe { GetThreadDesktop(GetCurrentThreadId()) };
    let began = here()?;
    assert!(!private(&"ExactReflow0x0".into())?);
    let desktop = isolated::enter()?;
    assert!(private(desktop.as_ref())?);
    drop(desktop);
    assert_eq!(here()?, began);
    Ok(())
}

#[test]
#[ignore = "requires a signed-in Windows session"]
fn presented_hello_and_tally() -> Result<()> {
    let desktop = isolated::enter()?;
    let run = |source: &str, drive| run(desktop.as_ref(), source, drive);
    unsafe {
        assert!(
            !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null()
        );
    }
    run(
        include_str!("../../../../apps/hello/app.contract"),
        Drive::Hello,
    );
    run(&crate::tally_with(crate::TITLE), Drive::Posted);
    run(
        r##"component App:
  state on = false
  action toggle(e: MouseEvent):
    on = e.detail != 2
  view:
    button(aria-label="Toggle", width=80, height=64, press=toggle):
      box(width=80, height=64, background-color=(on ? "#553377" : "#225544"))
"##,
        Drive::Fills,
    );
    run(
        include_str!("../../../../apps/web-fixture/routes/links/app.contract"),
        Drive::Routes,
    );
    Ok(())
}

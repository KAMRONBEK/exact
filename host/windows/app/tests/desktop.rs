//! Operate packaged programs in real windows, on a desktop that nobody sees.
#![cfg(windows)]
use exact_windows_api::{admit, describe, encode, App, Art};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::{GetDC, GetPixel, ReleaseDC, CLR_INVALID},
    System::{Com::*, Threading::*},
    UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
};
use windows_core::{Interface, Result, BSTR, HSTRING};

#[cfg(feature = "standard")]
#[path = "support/actions.rs"]
mod actions;
#[cfg(feature = "modules")]
#[path = "support/bounds.rs"]
mod bounds;
#[cfg(feature = "standard")]
#[path = "support/fonts.rs"]
mod fonts;
#[cfg(feature = "standard")]
#[path = "support/hints.rs"]
mod hints;
#[path = "support/installed.rs"]
mod installed;
use installed::*;
#[path = "../../tests/desktop/isolated.rs"]
mod isolated;
#[cfg(feature = "standard")]
#[path = "support/keyboard.rs"]
mod keyboard_events;
#[cfg(feature = "standard")]
#[path = "support/menus.rs"]
mod menus;
#[cfg(feature = "standard")]
#[path = "support/pointers.rs"]
mod pointers;
#[path = "../../tests/desktop/process.rs"]
mod process;
#[cfg(feature = "standard")]
#[path = "support/screen.rs"]
mod screen;
#[cfg(feature = "standard")]
#[path = "support/taskbar.rs"]
mod taskbar;
#[cfg(feature = "standard")]
#[path = "support/textarea.rs"]
mod textarea;
#[cfg(feature = "standard")]
#[path = "support/toolbar.rs"]
mod toolbar;
#[cfg(feature = "web")]
#[path = "support/web.rs"]
mod web;

const LIMIT: Duration = Duration::from_secs(10);
/// How many milliseconds a process has to end. Another build can keep the computer busy.
const ENDS: u32 = 30_000;

#[track_caller]
fn until<T>(what: &str, read: impl FnMut() -> Option<T>) -> T {
    soon(read).unwrap_or_else(|| panic!("waiting for {what}"))
}

fn soon<T>(mut read: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        let value = read();
        if value.is_some() || start.elapsed() > LIMIT {
            return value;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Window {
    process: process::Process,
    hwnd: HWND,
    client: IUIAutomation,
    root: IUIAutomationElement,
    /// Keeps an app from `open_dev` running.
    _input: Option<std::io::PipeWriter>,
}

impl Window {
    unsafe fn open(desktop: &HSTRING, program: &Path) -> Result<Self> {
        Self::open_with(desktop, program, None)
    }

    /// An app that ends with an error names it on the test's output and shows no box.
    #[cfg(feature = "standard")]
    unsafe fn open_dev(desktop: &HSTRING, program: &Path) -> Result<Self> {
        assert!(isolated::private(desktop)?, "not on the private desktop");
        let (process, pid, input) = process::start_dev(desktop, program.to_str().unwrap())?;
        let mut window = Self::found(process, pid, true)?;
        window._input = Some(input);
        Ok(window)
    }

    unsafe fn open_with(
        desktop: &HSTRING,
        program: &Path,
        variables: Option<&[(&str, &str)]>,
    ) -> Result<Self> {
        assert!(isolated::private(desktop)?, "not on the private desktop");
        let program = program.to_str().unwrap();
        let (process, pid) = process::start_with(desktop, program, "", variables)?;
        Self::found(process, pid, true)
    }

    unsafe fn found(process: process::Process, pid: u32, visible: bool) -> Result<Self> {
        let hwnd = until("the app's window", || {
            let mut hwnd = None;
            loop {
                let class = windows_core::w!("ExactWindow");
                hwnd = Some(FindWindowExW(None, hwnd, class, None).ok()?);
                let mut owner = 0;
                GetWindowThreadProcessId(hwnd.unwrap(), Some(&mut owner));
                if owner == pid && IsWindowVisible(hwnd.unwrap()).as_bool() == visible {
                    return hwnd;
                }
            }
        });
        let client: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = client.ElementFromHandle(hwnd)?;
        Ok(Self {
            process,
            hwnd,
            client,
            root,
            _input: None,
        })
    }

    unsafe fn find(&self, name: &str) -> Option<IUIAutomationElement> {
        let name = BSTR::from(name).into();
        let named = self
            .client
            .CreatePropertyCondition(UIA_NamePropertyId, &name);
        self.root
            .FindFirst(TreeScope_Descendants, &named.ok()?)
            .ok()
    }

    unsafe fn pattern<T: Interface>(&self, name: &str, id: UIA_PATTERN_ID) -> T {
        let element = until(name, || self.find(name));
        element.GetCurrentPatternAs(id).unwrap()
    }

    unsafe fn shows(&self, name: &str) {
        let found = soon(|| self.find(name));
        assert!(found.is_some(), "no {name:?} in {:?}", self.names());
    }

    unsafe fn names(&self) -> Result<Vec<BSTR>> {
        let any = self.client.CreateTrueCondition()?;
        let all = self.root.FindAll(TreeScope_Descendants, &any)?;
        (0..all.Length()?.min(80))
            .map(|i| all.GetElement(i)?.CurrentName())
            .collect()
    }

    /// Close the window as its close button does, and expect a normal exit.
    unsafe fn close(self) -> Result<()> {
        PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        ended(&self.process)
    }

    #[cfg(feature = "standard")]
    unsafe fn press(&self, name: &str) -> Result<()> {
        let button: IUIAutomationInvokePattern = self.pattern(name, UIA_InvokePatternId);
        button.Invoke()
    }

    #[cfg(feature = "standard")]
    #[track_caller]
    unsafe fn wait_visible(&self, visible: bool) {
        until("the window to hide or return", || {
            (IsWindowVisible(self.hwnd).as_bool() == visible).then_some(())
        });
    }
}

#[cfg(feature = "standard")]
unsafe fn area(window: &Window, name: &str) -> RECT {
    let element = until(name, || window.find(name));
    element.CurrentBoundingRectangle().unwrap()
}

/// Post a key, given with its scan code, to one window. No other window can get it.
#[cfg(feature = "standard")]
unsafe fn key(to: HWND, (key, scan): (usize, isize)) -> Result<()> {
    let down = 1 | scan << 16;
    PostMessageW(Some(to), WM_KEYDOWN, WPARAM(key), LPARAM(down))?;
    PostMessageW(Some(to), WM_KEYUP, WPARAM(key), LPARAM(down | 3 << 30))
}

/// What the app's own thread knows of its focus and caret.
#[cfg(feature = "standard")]
unsafe fn thread_input(window: &Window) -> Option<GUITHREADINFO> {
    let mut process = 0;
    let thread = GetWindowThreadProcessId(window.hwnd, Some(&mut process));
    // Zero would ask about the window that the signed-in person uses.
    assert!(thread != 0 && process == GetProcessId(*window.process.0));
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    GetGUIThreadInfo(thread, &mut info).ok()?;
    Some(info)
}

/// Whether the app's own window has the keyboard, as its thread has it.
#[cfg(feature = "standard")]
unsafe fn keyboard(window: &Window) -> Option<()> {
    (thread_input(window)?.hwndFocus == window.hwnd).then_some(())
}

/// Expect a normal exit.
unsafe fn ended(process: &process::Process) -> Result<()> {
    assert_eq!(WaitForSingleObject(*process.0, ENDS), WAIT_OBJECT_0);
    let mut code = 1;
    GetExitCodeProcess(*process.0, &mut code)?;
    assert_eq!(code, 0);
    Ok(())
}

/// Whether nothing is drawn across the middle of a field.
unsafe fn blank(hwnd: HWND) -> bool {
    let mut area = RECT::default();
    GetClientRect(hwnd, &mut area).unwrap();
    let dc = GetDC(Some(hwnd));
    let across = area.right * 2 / 5..area.right * 3 / 5;
    let mut pixels = across.flat_map(|x| (4..area.bottom - 4).map(move |y| GetPixel(dc, x, y)));
    let first = pixels.next().unwrap();
    let same = first.0 != CLR_INVALID && pixels.all(|pixel| pixel == first);
    ReleaseDC(Some(hwnd), dc);
    same
}

#[cfg(feature = "video")]
#[test]
#[ignore = "requires a private Windows desktop and the H.264 decoder"]
fn seeded_ended_starts_the_next_part_in_the_packaged_program() -> Result<()> {
    const PAGE: &str = r#"component App:
  state start = 0
  state stop = 2.5
  state count = 0
  action next:
    count = count + 1
    start = 2.5
    stop = 4
  view:
    column:
      video "assets/numbers.mp4" muted=true autoplay=true startTime=start endTime=stop ended=next width=128 height=32
      text `Played ${count}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_dev(desktop, program)?;
        window.shows("Played 2");
        window.close()
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../web/tests/fixtures/video-part");
    installed_from(
        &root,
        env!("CARGO_BIN_EXE_exact-windows-video"),
        PAGE,
        Default::default(),
        check,
    )
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_smallest_program_names_its_page_and_takes_a_press() -> Result<()> {
    const PAGE: &str = r#"component App:
  state n = 0
  action more:
    n = n + 1
  view:
    column align-items="start":
      h1 "Counter"
      text `Count ${n}`
      button press=more:
        text "Add"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        window.shows("Counter");
        window.shows("Count 0");
        let add: IUIAutomationInvokePattern = window.pattern("Add", UIA_InvokePatternId);
        add.Invoke()?;
        window.shows("Count 1");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-plain"), PAGE, check)
}

#[cfg(feature = "modules")]
#[path = "support/capture.rs"]
mod capture;

#[cfg(feature = "standard")]
#[path = "support/scroll.rs"]
mod scroll;

#[cfg(feature = "standard")]
#[path = "support/dialog.rs"]
mod dialog;

#[cfg(feature = "standard")]
#[path = "../../tests/desktop/range.rs"]
mod range;

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_progress_reports_changes_but_refuses_writes() -> Result<()> {
    const PAGE: &str = r#"component App:
  state done = 0
  action slide(v: number):
    done = v
  view:
    column:
      input type="range" min=0 max=8 step=1 value=done input=slide aria-label="Files"
      progress value=done max=8 aria-label="Upload" width=200 height=20
      progress aria-label="Waiting" width=32 height=32
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_dev(desktop, program)?;
        let bar = |name: &str| until(name, || window.find(name));
        let waiting = bar("Waiting");
        assert_eq!(waiting.CurrentControlType()?, UIA_ProgressBarControlTypeId);
        assert!(waiting.GetCurrentPattern(UIA_RangeValuePatternId).is_err());
        let upload = bar("Upload");
        assert_eq!(upload.CurrentControlType()?, UIA_ProgressBarControlTypeId);
        let progress: IUIAutomationRangeValuePattern =
            upload.GetCurrentPatternAs(UIA_RangeValuePatternId)?;
        assert!(progress.CurrentIsReadOnly()?.as_bool());
        assert_eq!(progress.CurrentMinimum()?, 0.);
        assert_eq!(progress.CurrentMaximum()?, 100.);
        assert!(progress.CurrentSmallChange()?.is_nan());
        assert!(progress.CurrentLargeChange()?.is_nan());
        assert!(progress.SetValue(50.).is_err());
        assert_eq!(progress.CurrentValue()?, 0.);

        let files: IUIAutomationRangeValuePattern =
            window.pattern("Files", UIA_RangeValuePatternId);
        let (tx, rx) = std::sync::mpsc::channel();
        let changes: IUIAutomationPropertyChangedEventHandler = range::Changes(tx).into();
        window.client.AddPropertyChangedEventHandlerNativeArray(
            &upload,
            TreeScope_Element,
            None,
            &changes,
            &[UIA_RangeValueValuePropertyId],
        )?;
        files.SetValue(3.)?;
        let event = rx.recv_timeout(Duration::from_secs(8));
        window
            .client
            .RemovePropertyChangedEventHandler(&upload, &changes)?;
        assert_eq!(event.unwrap(), 37.5);
        assert_eq!(progress.CurrentValue()?, 37.5);
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_client_operates_every_control_and_a_setting_outlives_the_window() -> Result<()> {
    const PAGE: &str = r#"component App:
  state name = "Ada" persist
  state on = false
  state level = 20
  state size = "s"
  action rename(v: string):
    name = v
  action turn(v: bool):
    on = v
  action slide(v: number):
    level = v
  action pick(v: string):
    size = v
  view:
    column gap=8 align-items="start":
      input value=name input=rename aria-label="Name"
      text `Hello ${name}`
      input type="checkbox" checked=on change=turn aria-label="Loud"
      text `Loud ${on}`
      input type="range" min=0 max=100 step=10 value=level input=slide aria-label="Level"
      text `At ${level}`
      select value=size change=pick aria-label="Size":
        option "Small" value="s"
        option "Large" value="l"
      text `Size ${size}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        window.shows("Hello Ada");
        let field: IUIAutomationValuePattern = window.pattern("Name", UIA_ValuePatternId);
        assert_eq!(field.CurrentValue()?, BSTR::from("Ada"));
        field.SetValue(&BSTR::from("Grace"))?;
        window.shows("Hello Grace");
        let loud: IUIAutomationTogglePattern = window.pattern("Loud", UIA_TogglePatternId);
        assert_eq!(loud.CurrentToggleState()?, ToggleState_Off);
        loud.Toggle()?;
        window.shows("Loud true");
        let level: IUIAutomationRangeValuePattern =
            window.pattern("Level", UIA_RangeValuePatternId);
        level.SetValue(70.)?;
        window.shows("At 70");
        let size: IUIAutomationValuePattern = window.pattern("Size", UIA_ValuePatternId);
        assert_eq!(size.CurrentValue()?, BSTR::from("Small"));
        size.SetValue(&BSTR::from("Large"))?;
        window.shows("Size l");
        window.close()?;

        let window = Window::open(desktop, program)?;
        window.shows("Hello Grace");
        window.shows("At 20");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_saved_value_outlives_the_end_of_the_session() -> Result<()> {
    const PAGE: &str = r#"component App:
  state count = 0 persist
  action more:
    count = count + 1
  view:
    column align-items="start":
      text `Count ${count}`
      button press=more:
        text "Add"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        for count in 0..5 {
            let window = Window::open(desktop, program)?;
            window.shows(&format!("Count {count}"));
            let add: IUIAutomationInvokePattern = window.pattern("Add", UIA_InvokePatternId);
            add.Invoke()?;
            // Windows can end the process as soon as the window has answered.
            SendMessageW(window.hwnd, WM_ENDSESSION, Some(WPARAM(1)), None);
            TerminateProcess(*window.process.0, 0)?;
            WaitForSingleObject(*window.process.0, 8000);
        }
        let window = Window::open(desktop, program)?;
        window.shows("Count 5");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_an_app_goes_on_without_its_window_until_it_closes_itself() -> Result<()> {
    const PAGE: &str = r#"type Page = { visibilityState: string, restores: number }
component App:
  state unseen = 0
  state away = false
  resource page = exactPage() as shape Page
  task tick mount:
    every(50, step)
  task pause when away:
    after(200, back)
  action step:
    unseen = unseen + (page.visibilityState == "hidden" ? 1 : 0)
  action leave:
    away = true
    hideWindow()
  action back:
    away = false
    focus()
  action quit:
    close()
  view:
    column align-items="start":
      text `Went on ${unseen > 3}`
      text `Returns ${page.restores}`
      button press=leave:
        text "Leave"
      button press=quit:
        text "Quit"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        assert!(isolated::private(desktop)?, "not on the private desktop");
        let exe = program.to_str().unwrap();
        let again = || process::start(desktop, exe, "");
        let hidden = || -> Result<Window> {
            let (process, pid) = process::launch(desktop, exe, "", None, None, Some(SW_HIDE))?;
            let window = Window::found(process, pid, false)?;
            window.shows("Went on true");
            assert!(!IsWindowVisible(window.hwnd).as_bool());
            window.shows("Returns 0");
            assert!(!IsZoomed(window.hwnd).as_bool());
            Ok(window)
        };
        let reopen = |window: Window, maximized: bool| -> Result<()> {
            ended(&again()?.0)?;
            window.wait_visible(true);
            window.shows("Returns 1");
            assert_eq!(IsZoomed(window.hwnd).as_bool(), maximized);
            window.press("Quit")?;
            ended(&window.process)
        };
        // The launcher can hide the first window, with or without saved bounds.
        reopen(hidden()?, false)?;
        reopen(hidden()?, false)?;

        let window = Window::open(desktop, program)?;
        window.shows("Went on false");
        PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        window.wait_visible(false);
        window.shows("Went on true");

        ended(&again()?.0)?;
        window.wait_visible(true);
        window.shows("Returns 1");

        window.press("Leave")?;
        window.shows("Returns 2");
        window.wait_visible(true);

        // A minimized window comes back as well, and was never away.
        ShowWindowAsync(window.hwnd, SW_MINIMIZE).ok()?;
        let iconic = |wanted| {
            until("the window to change", || {
                (IsIconic(window.hwnd).as_bool() == wanted).then_some(())
            })
        };
        iconic(true);
        ended(&again()?.0)?;
        iconic(false);
        window.shows("Returns 2");

        let bounds = |hwnd| -> Result<RECT> {
            let mut place = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(hwnd, &mut place)?;
            Ok(place.rcNormalPosition)
        };
        SetWindowPos(
            window.hwnd,
            None,
            30,
            40,
            640,
            480,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        let saved = bounds(window.hwnd)?;
        ShowWindowAsync(window.hwnd, SW_MAXIMIZE).ok()?;
        until("the window to maximize", || {
            IsZoomed(window.hwnd).as_bool().then_some(())
        });
        window.press("Quit")?;
        ended(&window.process)?;
        // Quitting before the first open must preserve the maximized placement.
        let window = hidden()?;
        assert_eq!(bounds(window.hwnd)?, saved);
        window.press("Quit")?;
        ended(&window.process)?;
        let window = hidden()?;
        assert_eq!(bounds(window.hwnd)?, saved);
        reopen(window, true)?;

        // Request the window as soon as it can answer, before waiting for a frame.
        let (process, pid) = process::launch(desktop, exe, "", None, None, Some(SW_HIDE))?;
        until("the first accepted open", || {
            exact_windows::raise(pid).then_some(())
        });
        let window = Window::found(process, pid, true)?;
        window.shows("Returns 1");
        assert!(IsZoomed(window.hwnd).as_bool());
        window.press("Quit")?;
        ended(&window.process)?;

        // `exact dev windows` closes its input to end the app. This start has none.
        let (dev, _) = process::start(desktop, program.to_str().unwrap(), "--dev")?;
        ended(&dev)
    }
    installed(
        env!("CARGO_BIN_EXE_exact-windows-standard"),
        PAGE,
        exact_windows_api::Window {
            keep_running: true,
            ..Default::default()
        },
        check,
    )
}

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_an_overlay_covers_every_display_until_its_page_hides_it() -> Result<()> {
    const PAGE: &str = r##"component App:
  state note = ""
  action edit(v: string):
    note = v
  action leave:
    hideWindow()
  view:
    column align-items="start":
      input value=note input=edit aria-label="Note"
      text `Note ${note}.`
      button "Leave" -exact-menu="file" aria-keyshortcuts="Escape" press=leave
"##;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = Window::open(desktop, program)?;
        let hwnd = window.hwnd;
        let edge = |n| unsafe { GetSystemMetrics(n) };
        let (x, y) = (edge(SM_XVIRTUALSCREEN), edge(SM_YVIRTUALSCREEN));
        let (w, h) = (edge(SM_CXVIRTUALSCREEN), edge(SM_CYVIRTUALSCREEN));
        let over = || {
            let mut at = RECT::default();
            GetWindowRect(hwnd, &mut at).unwrap();
            [at.left, at.top, at.right, at.bottom] == [x, y, x + w, y + h]
        };
        let has = |style: WINDOW_EX_STYLE| GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & style.0 != 0;
        let whole = || over() && has(WS_EX_TOPMOST);
        assert!(whole() && has(WS_EX_TOOLWINDOW));
        let mut inside = RECT::default();
        GetClientRect(hwnd, &mut inside)?;
        assert_eq!((inside.right, inside.bottom), (w, h), "it has a frame");
        assert!(GetMenu(hwnd).is_invalid());

        until("the page", || window.find("Leave"));

        let small = |after, flags| SetWindowPos(hwnd, Some(after), 30, 40, 300, 200, flags);
        small(HWND_TOPMOST, SWP_NOACTIVATE)?;
        assert!(whole(), "another place was accepted");
        // Without a question to the window, as when its displays change.
        let shrink = || {
            small(HWND_NOTOPMOST, SWP_NOACTIVATE | SWP_NOSENDCHANGING).unwrap();
            assert!(!over() && !has(WS_EX_TOPMOST));
        };
        shrink();
        SendMessageW(hwnd, WM_DISPLAYCHANGE, None, None);
        assert!(whole(), "it does not follow the displays");

        let again = || ended(&process::start(desktop, program.to_str().unwrap(), "")?.0);
        shrink();
        PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(0x1b), LPARAM(1))?;
        window.wait_visible(false);
        again()?;
        window.wait_visible(true);
        assert!(whole(), "it came back in another place");
        ShowWindowAsync(hwnd, SW_MINIMIZE).ok()?;
        until("the icon", || IsIconic(hwnd).as_bool().then_some(()));
        // The window's thread answers after it has finished with the icon.
        SendMessageW(hwnd, WM_NULL, None, None);
        assert!(!over(), "the icon covers the displays");
        again()?;
        until("the window", || whole().then_some(()));
        until("the page", || window.find("Leave"));

        until("the field", || window.find("Note")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        let (mut alpha, mut flags) = (0, Default::default());
        GetLayeredWindowAttributes(editor, None, Some(&mut alpha), Some(&mut flags))?;
        assert_eq!(
            (alpha, flags),
            (255, LWA_ALPHA),
            "the desktop is in the field"
        );
        PostMessageW(Some(editor), WM_CHAR, WPARAM('a' as usize), LPARAM(1))?;
        window.shows("Note a.");
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(1), LPARAM(0))?;
        ended(&window.process)?;
        let folder = kept(&format!("test.exact.desktop{}", std::process::id()));
        assert!(folder.is_dir());
        assert!(
            !folder.join("window").exists(),
            "a framed window opens there"
        );
        Ok(())
    }
    installed(
        env!("CARGO_BIN_EXE_exact-windows-standard"),
        PAGE,
        exact_windows_api::Window {
            kind: exact_windows_api::WindowKind::Overlay,
            keep_running: true,
            ..Default::default()
        },
        check,
    )
}

/// No desktop but the person's own has a taskbar, so the test stands in for it.
#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_an_icon_opens_its_menu_and_brings_the_window_back() -> Result<()> {
    const PAGE: &str = r##"component App:
  state muted = false
  state placed = false
  action start:
    placed = true
    hideWindow()
  action done:
    hideWindow()
  action show:
    focus()
  action mute:
    muted = !muted
  view:
    column align-items="start":
      if placed:
        button -exact-menu="status" aria-label="Utility" popovertarget="tools" press=show:
          svg viewBox="0 0 16 16":
            path d="M0 0H16V8H0Z" fill=(muted ? "#ff0000" : "#0000ff")
      column id="tools" popover="auto" role="menu":
        button press=mute popovertarget="tools" popovertargetaction="hide" aria-checked=muted:
          text "Mute"
      text `Muted ${muted}`
      button press=start:
        text "Start"
      button press=done:
        text "Done"
"##;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        use taskbar::{Taskbar, CLICK, MENU};
        assert!(isolated::private(desktop)?);
        let taskbar = Taskbar::open(desktop);
        // No icon on the first frame, so the window must open.
        let (process, pid) = process::launch(
            desktop,
            program.to_str().unwrap(),
            "",
            None,
            None,
            Some(SW_HIDE),
        )?;
        let window = Window::found(process, pid, true)?;
        assert!(taskbar.icon().is_none());
        // The action that places the icon may hide the window too.
        window.press("Start")?;
        window.wait_visible(false);
        let icon = until("the icon", || taskbar.icon());
        icon.send(CLICK);
        window.wait_visible(true);
        window.shows("Muted false");
        assert!(
            window.find("Utility").is_none(),
            "the page shows the button"
        );
        assert_eq!((&*icon.tip, icon.version), ("Utility", 4));
        assert_eq!(icon.colours(), [0x0000ffff, 0]);

        // Without `keepRunning`: the icon brings the window back.
        PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        window.wait_visible(false);
        icon.send(CLICK);
        window.wait_visible(true);
        window.press("Done")?;
        window.wait_visible(false);

        // The person picks a row of the menu while the window is away.
        let menu = || {
            taskbar.icon().unwrap().send(MENU);
            until("the menu", || {
                let menu = FindWindowExW(None, None, windows_core::w!("#32768"), None).ok()?;
                IsWindowVisible(menu).as_bool().then_some(menu)
            })
        };
        let gone = |menu| {
            until("the menu to close", || {
                (!IsWindowVisible(menu).as_bool()).then_some(())
            })
        };
        let pick = |menu, keys: &[usize]| -> Result<()> {
            for key in keys {
                PostMessageW(Some(menu), WM_KEYDOWN, WPARAM(*key), LPARAM(1))?;
            }
            gone(menu);
            Ok(())
        };
        let (down, enter) = (0x28, 0x0d);
        let open = menu();
        assert_eq!(taskbar::rows(open), ["Mute", "", "Exit"]);
        pick(open, &[down, enter])?;
        window.shows("Muted true");
        until("the new picture", || {
            (taskbar.icon()?.colours() == [0xff0000ff, 0]).then_some(())
        });

        // Explorer restarted: its new taskbar knows no icon.
        taskbar.restart();
        until("the icon again", || taskbar.icon()).send(CLICK);
        window.wait_visible(true);

        // Closing the window closes an open menu, and the icon still answers.
        let open = menu();
        PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        window.wait_visible(false);
        gone(open);

        let open = menu();
        assert_eq!(taskbar::rows(open), ["* Mute", "", "Exit"]);
        pick(open, &[down, down, enter])?;
        ended(&window.process)?;
        assert!(taskbar.icon().is_none(), "the icon outlived its app");

        // The app ends while its menu is open.
        let window = Window::open(desktop, program)?;
        window.press("Start")?;
        until("the icon", || taskbar.icon());
        let open = menu();
        PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(1), LPARAM(0))?;
        gone(open);
        ended(&window.process)?;
        assert!(taskbar.icon().is_none(), "the icon outlived its app");
        Ok(())
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

/// A window station has a clipboard of its own, so the person's stays as it is. No window
/// there is ever in front.
#[cfg(feature = "standard")]
#[test]
#[ignore = "moves its process to another window station"]
fn seeded_a_click_on_the_icon_copies_text_without_a_window_in_front() -> Result<()> {
    use windows::Win32::System::{DataExchange::*, StationsAndDesktops::*};
    const PAGE: &str = r#"component App:
  action copy:
    copyText("From the icon")
  view:
    column:
      button -exact-menu="status" aria-label="Utility" press=copy:
        image "symbol:star"
"#;
    const CF_UNICODETEXT: u32 = 13;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let mut name = [0u16; 128];
        let station = HANDLE(GetProcessWindowStation()?.0);
        GetUserObjectInformationW(station, UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)?;
        let name = String::from_utf16_lossy(&name);
        let place = format!("{}\\{desktop}", name.trim_end_matches('\0')).into();

        let taskbar = taskbar::Taskbar::open(desktop);
        OpenClipboard(None)?;
        EmptyClipboard()?;
        CloseClipboard()?;
        let _app = process::start(&place, program.to_str().unwrap(), "")?;
        until("the icon", || taskbar.icon()).send(taskbar::CLICK);
        until("the text", || {
            IsClipboardFormatAvailable(CF_UNICODETEXT).ok()
        });
        Ok(())
    }
    struct Back(HWINSTA);
    impl Drop for Back {
        fn drop(&mut self) {
            let _ = unsafe { SetProcessWindowStation(self.0) };
        }
    }
    let _back = unsafe {
        let back = Back(GetProcessWindowStation()?);
        const EVERYTHING: u32 = 0xf037f;
        SetProcessWindowStation(CreateWindowStationW(None, 0, EVERYTHING, None)?)?;
        back
    };
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_password_keeps_its_limit_after_the_app_clears_it() -> Result<()> {
    const PAGE: &str = r#"component App:
  state secret = ""
  state sent = 0
  action edit(v: string):
    secret = v
  action send:
    secret = ""
    sent = sent + 1
  view:
    column gap=8 align-items="start":
      input type="password" maxlength=4 value=secret input=edit submit=send aria-label="Secret"
      text `Length ${secret.length} sent ${sent}`
      input type="password" readonly=true value="fixed" aria-label="Fixed"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        until("the field", || window.find("Secret")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        for sent in 0..2 {
            for _ in 0..9 {
                PostMessageW(Some(editor), WM_CHAR, WPARAM('a' as usize), LPARAM(1))?;
            }
            window.shows(&format!("Length 4 sent {sent}"));
            PostMessageW(Some(editor), WM_KEYDOWN, WPARAM(0x0d), LPARAM(1))?;
            window.shows(&format!("Length 0 sent {}", sent + 1));
        }
        // A read-only password takes the focus and shows no more text.
        until("the fixed field", || window.find("Fixed")).SetFocus()?;
        let fixed = until("the next editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            (child != editor && IsWindowVisible(child).as_bool()).then_some(child)
        });
        for _ in 0..12 {
            SendMessageW(fixed, WM_CHAR, Some(WPARAM('a' as usize)), Some(LPARAM(1)));
        }
        assert!(blank(fixed), "typing reached a read-only field");
        let element = window.client.ElementFromHandle(fixed)?;
        let value: IUIAutomationValuePattern = element.GetCurrentPatternAs(UIA_ValuePatternId)?;
        assert!(value.CurrentIsReadOnly()?.as_bool());
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_burst_of_typing_arrives_whole_and_f4_opens_a_select() -> Result<()> {
    const PAGE: &str = r#"component App:
  state name = ""
  state size = "s"
  action rename(v: string):
    name = v
  action pick(v: string):
    size = v
  view:
    column gap=8 align-items="start":
      input value=name input=rename aria-label="Name"
      text `Typed ${name.length}`
      select value=size change=pick aria-label="Size":
        option "Small" value="s"
        option "Large" value="l"
      text `Size ${size}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        until("the field", || window.find("Name")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        // More than the ordinary messages that can wait for the page.
        for _ in 0..2000 {
            PostMessageW(Some(editor), WM_CHAR, WPARAM('a' as usize), LPARAM(1))?;
        }
        window.shows("Typed 2000");

        until("the select", || window.find("Size")).SetFocus()?;
        until("the editor to close", || {
            FindWindowExW(Some(window.hwnd), None, None, None)
                .is_err()
                .then_some(())
        });
        const F4: usize = 0x73;
        PostMessageW(Some(window.hwnd), WM_KEYDOWN, WPARAM(F4), LPARAM(1))?;
        let menu = until("the list", || {
            let class = windows_core::w!("#32768");
            let menu = FindWindowExW(None, None, class, None).ok()?;
            IsWindowVisible(menu).as_bool().then_some(menu)
        });
        // A client reads that the list is open, and can close it.
        let list: IUIAutomationExpandCollapsePattern =
            window.pattern("Size", UIA_ExpandCollapsePatternId);
        assert_eq!(
            list.CurrentExpandCollapseState()?,
            ExpandCollapseState_Expanded
        );
        list.Collapse()?;
        until("the list to close", || {
            (!IsWindowVisible(menu).as_bool()).then_some(())
        });
        assert_eq!(
            list.CurrentExpandCollapseState()?,
            ExpandCollapseState_Collapsed
        );
        let menu = until("the list again", || {
            // The page answers one press at a time.
            list.Expand().ok()?;
            let class = windows_core::w!("#32768");
            let menu = FindWindowExW(None, None, class, None).ok()?;
            IsWindowVisible(menu).as_bool().then_some(menu)
        });
        // The first Down reaches Small and the second Large.
        for key in [0x28, 0x28, 0x0d] {
            PostMessageW(Some(menu), WM_KEYDOWN, WPARAM(key), LPARAM(1))?;
        }
        window.shows("Size l");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

/// Windows operates the menu bar. Its keys also work while a field has the focus.
#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_menu_bar_answers_its_keys_and_edits_the_focused_field() -> Result<()> {
    const PAGE: &str = r#"component App:
  state name = ""
  state said = "nothing"
  state more = false
  action rename(v: string):
    name = v
  action say(what: string):
    said = what
  action extend:
    more = true
  view:
    column gap=8 align-items="start":
      input value=name input=rename aria-label="Name"
      button "Save" -exact-menu="file" aria-keyshortcuts="Control+S" press=say("save")
      button "Save as" -exact-menu="file separator" disabled=(!more) press=say("as")
      button "Redo move" -exact-menu="edit" aria-keyshortcuts="Control+Y" press=say("redo")
      button "Cut out" -exact-menu="menu(Tools)" aria-keyshortcuts="Control+X" press=say("cut")
      button "Clear" -exact-menu="edit" aria-keyshortcuts="F2" press=say("clear")
      button "Extend" -exact-menu="menu(Tools)" press=extend
      if more:
        button "Index" -exact-menu="help" press=say("index")
      text `Typed ${name}.`
      text `Said ${said}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const ALT: isize = 1 << 29;
        let window = Window::open(desktop, program)?;
        let titles = || taskbar::listed(GetMenu(window.hwnd));
        // Until the first frame, the bar has every menu that the app can show.
        until("the bar", || {
            (titles() == ["&File", "&Edit", "&Tools"]).then_some(())
        });
        // The bar takes nothing from the page's own size.
        let mut page = RECT::default();
        GetClientRect(window.hwnd, &mut page)?;
        let dpi = GetDpiForWindow(window.hwnd) as i32;
        assert_eq!((page.right * 96 / dpi, page.bottom * 96 / dpi), (960, 720));

        until("the field", || window.find("Name")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        let popup = || {
            until("the menu", || {
                let menu = FindWindowExW(None, None, windows_core::w!("#32768"), None).ok()?;
                IsWindowVisible(menu).as_bool().then_some(menu)
            })
        };
        // Alt with a letter, as the focused editor receives it.
        let open = |letter: char| -> Result<_> {
            PostMessageW(
                Some(editor),
                WM_SYSCHAR,
                WPARAM(letter as usize),
                LPARAM(ALT | 1),
            )?;
            Ok(popup())
        };
        let pick = |menu, letter: char| -> Result<()> {
            PostMessageW(Some(menu), WM_CHAR, WPARAM(letter as usize), LPARAM(1))?;
            until("the menu to close", || {
                (!IsWindowVisible(menu).as_bool()).then_some(())
            });
            Ok(())
        };

        let menu = open('f')?;
        assert_eq!(taskbar::rows(menu), ["&Save\tCtrl+S", "", "S&ave as off"]);
        // A client reads the same menu.
        let list = window.client.ElementFromHandle(menu)?;
        let row = |name: &str| {
            let name = BSTR::from(name).into();
            let named = window
                .client
                .CreatePropertyCondition(UIA_NamePropertyId, &name)?;
            list.FindFirst(TreeScope_Descendants, &named)
        };
        let save = row("Save as")?;
        assert_eq!(save.CurrentControlType()?, UIA_MenuItemControlTypeId);
        assert!(!save.CurrentIsEnabled()?.as_bool());
        pick(menu, 's')?;
        window.shows("Said save");

        // F10 reaches the bar from the field, and Down opens its first menu.
        const F10: usize = 0x79;
        PostMessageW(Some(editor), WM_SYSKEYDOWN, WPARAM(F10), LPARAM(1))?;
        PostMessageW(Some(editor), WM_KEYUP, WPARAM(F10), LPARAM(0xc000_0001))?;
        PostMessageW(Some(window.hwnd), WM_KEYDOWN, WPARAM(0x28), LPARAM(1))?;
        assert_eq!(taskbar::rows(popup()).len(), 3);
        PostMessageW(Some(window.hwnd), WM_CANCELMODE, WPARAM(0), LPARAM(0))?;

        for letter in "ab".chars() {
            PostMessageW(Some(editor), WM_CHAR, WPARAM(letter as usize), LPARAM(1))?;
        }
        window.shows("Typed ab.");
        let menu = open('e')?;
        let rows = taskbar::rows(menu);
        let paste = rows[4].trim_end_matches(" off");
        // The app's own Redo stands in place of the field's, and its Cut is elsewhere.
        assert_eq!(
            [&rows[0], &rows[1], &rows[2], &rows[3], paste],
            [
                "&Undo\tCtrl+Z",
                "R&edo move\tCtrl+Y",
                "",
                "&Copy\tCtrl+C off",
                "&Paste\tCtrl+V"
            ]
        );
        assert_eq!(rows[5..], ["", "Select &All\tCtrl+A", "", "C&lear\tF2"]);
        pick(menu, 'a')?;
        // The letter replaces what the menu selected.
        PostMessageW(Some(editor), WM_CHAR, WPARAM('c' as usize), LPARAM(1))?;
        window.shows("Typed c.");
        let menu = open('e')?;
        pick(menu, 'u')?;
        window.shows("Typed ab.");

        // A menu that the page adds, and the Edit menu without a field.
        let menu = open('t')?;
        pick(menu, 'e')?;
        until("the new menu", || {
            (titles() == ["&File", "&Edit", "&Tools", "&Help"]).then_some(())
        });
        until("the button", || window.find("Clear")).SetFocus()?;
        // The page's own button tells its keys too.
        let save = until("the button", || window.find("Save"));
        assert_eq!(save.CurrentAcceleratorKey()?.to_string(), "Control+S");
        until("the editor to close", || {
            (!IsWindow(Some(editor)).as_bool()).then_some(())
        });
        PostMessageW(
            Some(window.hwnd),
            WM_SYSCHAR,
            WPARAM('e' as usize),
            LPARAM(ALT | 1),
        )?;
        let menu = popup();
        let rows = taskbar::rows(menu)
            .into_iter()
            .filter(|row| !row.is_empty());
        let on: Vec<_> = rows.filter(|row| !row.ends_with(" off")).collect();
        assert_eq!(on, ["R&edo move\tCtrl+Y", "C&lear\tF2"]);
        pick(menu, 'e')?;
        window.shows("Said redo");
        const F2: usize = 0x71;
        PostMessageW(Some(window.hwnd), WM_KEYDOWN, WPARAM(F2), LPARAM(1))?;
        window.shows("Said clear");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

/// A provider sees whether the app is in front. No window of a separate desktop ever is.
#[cfg(feature = "modules")]
#[test]
#[ignore = "requires a signed-in Windows session with a window in front"]
fn seeded_only_the_process_in_front_is_in_the_foreground() {
    let mut front = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front)) };
    assert_ne!(front, 0);
    assert!(exact_windows_app::modules::foreground(front));
    assert!(!exact_windows_app::modules::foreground(std::process::id()));
}

/// `exact build windows` compiles the meter’s `app.rs` into its program. The page
/// shows what the provider read from Windows, and closes while a call is running. `--verify`
/// checks the app code DLL shared by both modules.
#[cfg(feature = "modules")]
#[test]
#[ignore = "compiles a program with the exact.exe beside this test's programs"]
fn seeded_the_built_program_answers_from_the_apps_own_provider() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        window.shows("Nothing read");
        let press = |name| -> Result<()> {
            let button: IUIAutomationInvokePattern = window.pattern(name, UIA_InvokePatternId);
            button.Invoke()
        };
        press("Beat")?;
        window.shows("9 of 9, heard 123456789");
        press("Save")?;
        window.shows("1 shown");
        press("Spin")?;
        window.shows("Turning");
        press("Hold")?;
        window.close()?;

        let window = Window::open(desktop, program)?;
        let read: IUIAutomationInvokePattern = window.pattern("Read", UIA_InvokePatternId);
        read.Invoke()?;
        window.shows(&format!("Process {}", GetProcessId(*window.process.0)));
        window.close()
    }
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter"),
        root,
    );
    // The test deletes what the app keeps, so it needs an id that no other app has.
    let id = format!("test.exact.meter{}", std::process::id());
    let manifest = std::fs::read_to_string(root.join("app.json")).unwrap();
    let manifest = manifest.replace("test.exact.meter", &id);
    // Replace the boundary double with the compiled provider.
    let provider = root.join("modules/meter/windows/app.rs");
    std::fs::remove_file(root.join("modules/meter/windows/lib.rs")).unwrap();
    std::fs::write(&provider, include_str!("fixtures/compiled-meter/app.rs")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    manifest["packages"] = serde_json::json!(["local/meter", "local/pulse"]);
    manifest["link"] = serde_json::json!(["local/pulse"]);
    std::fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    std::fs::create_dir_all(root.join("modules/pulse")).unwrap();
    for (file, text) in PULSE {
        std::fs::write(root.join("modules/pulse").join(file), text).unwrap();
    }
    let build = || exact(root, "build windows");
    let (built, said) = build();
    assert!(built, "{said}");
    let program = root.join("target/exact-windows/build/Meter/Meter.exe");
    verified(&program, "exact_app_code.dll");
    operated(&program, &id, check)?;

    // A second provider cannot answer the meter's operation.
    let pulse = root.join("modules/pulse/app.rs");
    let source = std::fs::read_to_string(&pulse).unwrap();
    std::fs::write(&pulse, source.replace("pulse", "read")).unwrap();
    let (built, said) = build();
    assert!(
        !built && said.contains("read") && said.contains("pulse"),
        "{said}"
    );
    std::fs::write(&pulse, source).unwrap();

    let (installed, said) = exact(root, "module install global-shortcuts");
    assert!(installed, "{said}");
    let manifest = std::fs::read_to_string(root.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    manifest["grants"] = serde_json::json!(["device.global-shortcuts"]);
    manifest["host"]["windows"]["window"]["keepRunning"] = true.into();
    std::fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let page = include_str!("fixtures/shortcuts.contract");
    std::fs::write(root.join("app.contract"), page).unwrap();
    let (built, said) = build();
    assert!(built, "{said}");
    operated(&program, &id, shortcut)
}

#[cfg(feature = "modules")]
const PULSE: [(&str, &str); 2] = [
    ("module.contract", "module:\n  async pulse() -> string\n"),
    (
        "app.rs",
        r#"#[derive(Default)]
struct Pulse;
exact_app::export!(Pulse: pulse);
impl Pulse {
    async fn pulse(&self) -> Result<String, exact_app::Error> {
        Ok("Beating".into())
    }
}
"#,
    ),
];

/// `--verify` accepts the `library` of the build, and names a missing or changed one.
#[cfg(feature = "modules")]
fn verified(program: &Path, library: &str) {
    let verify = || {
        let ran = std::process::Command::new(program)
            .arg("--verify")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        (ran.status.code(), said)
    };
    let file = program.with_file_name(library);
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(verify(), (Some(0), String::new()));
    std::fs::remove_file(&file).unwrap();
    let (code, said) = verify();
    assert!(code == Some(1) && said.contains(library), "{said}");
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 1;
    std::fs::write(&file, changed).unwrap();
    let (code, said) = verify();
    assert!(code == Some(1) && said.contains(library), "{said}");
    std::fs::write(&file, bytes).unwrap();
    assert_eq!(verify(), (Some(0), String::new()));
}

/// Run the `exact.exe` beside this test's programs in `folder`.
#[cfg(feature = "modules")]
fn exact(folder: &Path, arguments: &str) -> (bool, String) {
    let cli = Path::new(env!("CARGO_BIN_EXE_exact-windows-plain")).with_file_name("exact.exe");
    let ran = std::process::Command::new(&cli)
        .args(arguments.split(' '))
        .current_dir(folder)
        .output()
        .unwrap_or_else(|e| panic!("{}: {e}", cli.display()));
    let said = String::from_utf8_lossy(&ran.stdout) + String::from_utf8_lossy(&ran.stderr);
    (ran.status.success(), said.into_owned())
}

#[cfg(feature = "modules")]
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if from.is_dir() {
            copy(&from, &to);
        } else {
            std::fs::copy(from, to).unwrap();
        }
    }
}

/// Windows sends a registered chord to the thread that asked for it. The keyboard belongs to the
/// person's own desktop, so the test sends the message to each thread of the program.
#[cfg(feature = "modules")]
unsafe fn chord(window: &Window) {
    use exact_windows_app::modules::windows_sys::Win32::{
        System::Diagnostics::ToolHelp::*, UI::WindowsAndMessaging::PostThreadMessageW,
    };
    let process = GetProcessId(*window.process.0);
    let list = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    let mut thread = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..std::mem::zeroed()
    };
    let mut more = Thread32First(list, &mut thread);
    while more != 0 {
        if thread.th32OwnerProcessID == process {
            PostThreadMessageW(thread.th32ThreadID, WM_HOTKEY, 1, 0);
        }
        more = Thread32Next(list, &mut thread);
    }
    CloseHandle(HANDLE(list)).unwrap();
}

#[cfg(feature = "modules")]
unsafe fn shortcut(desktop: &HSTRING, program: &Path) -> Result<()> {
    use exact_windows_app::modules::windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use std::ptr::null_mut;
    let window = Window::open(desktop, program)?;
    let press = || chord(&window);
    let take = || RegisterHotKey(null_mut(), 2, MOD_CONTROL | MOD_SHIFT, VK_F9.into()) != 0;
    window.shows("Ready");
    window.shows("Heard 0");
    // One of two spellings of the same keys gets them.
    window.shows("Refused unsupported unsupported taken");
    assert!(!take(), "the app holds its keys");
    press();
    window.shows("Heard 1");
    // The window comes back when the keys are pressed.
    PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    window.wait_visible(false);
    press();
    window.wait_visible(true);
    window.shows("Heard 2");

    window.press("Stop")?;
    window.shows("Off");
    until("the free keys", || take().then_some(()));
    window.press("Listen")?;
    window.shows("Choose other keys: taken");
    assert_ne!(UnregisterHotKey(null_mut(), 2), 0);
    window.press("Stop")?;
    window.press("Listen")?;
    window.shows("Ready");
    press();
    window.shows("Heard 3");
    // An action closes one shortcut and opens the next with the same keys.
    window.press("Respell")?;
    window.shows("Respelled 1, true");
    TerminateProcess(*window.process.0, 0)?;
    ended(&window.process)
}

#[cfg(feature = "modules")]
#[path = "support/queries.rs"]
mod queries;

#[cfg(feature = "standard")]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn visibility_removes_the_closed_drawer_from_automation() -> Result<()> {
    const PAGE: &str = r#"component Drawer:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Menu" press=toggle
      column visibility=(open ? "visible" : "hidden") transition="visibility 0s 600ms":
        button "Settings" press=toggle
      button "After" press=toggle
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_dev(desktop, program)?;
        window.shows("Settings");
        let top = area(&window, "After").top;
        window.press("Menu")?;
        until("Settings to leave the tree", || {
            let names = window.names().ok()?;
            (!names.iter().any(|n| n.to_string() == "Settings")
                && names.iter().any(|n| n.to_string() == "After"))
            .then_some(())
        });
        assert_eq!(area(&window, "After").top, top);
        window.press("Menu")?;
        window.shows("Settings");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

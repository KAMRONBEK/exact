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
    UI::{Accessibility::*, WindowsAndMessaging::*},
};
use windows_core::{Interface, Result, BSTR, HSTRING};

#[path = "../../tests/desktop/isolated.rs"]
mod isolated;
#[path = "../../tests/desktop/process.rs"]
mod process;

const LIMIT: Duration = Duration::from_secs(10);

fn until<T>(what: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(start.elapsed() < LIMIT, "waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Window {
    process: process::Process,
    hwnd: HWND,
    client: IUIAutomation,
    root: IUIAutomationElement,
}

impl Window {
    unsafe fn open(desktop: &HSTRING, program: &Path) -> Result<Self> {
        let (process, pid) = process::start(desktop, program.to_str().unwrap(), "")?;
        let hwnd = until("the app's window", || {
            let mut hwnd = None;
            loop {
                let class = windows_core::w!("ExactWindow");
                hwnd = Some(FindWindowExW(None, hwnd, class, None).ok()?);
                let mut owner = 0;
                GetWindowThreadProcessId(hwnd.unwrap(), Some(&mut owner));
                if owner == pid && IsWindowVisible(hwnd.unwrap()).as_bool() {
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
        until(name, || self.find(name));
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
    unsafe fn wait_visible(&self, visible: bool) {
        until("the window to hide or return", || {
            (IsWindowVisible(self.hwnd).as_bool() == visible).then_some(())
        });
    }
}

/// Expect a normal exit.
unsafe fn ended(process: &process::Process) -> Result<()> {
    assert_eq!(WaitForSingleObject(*process.0, 8000), WAIT_OBJECT_0);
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

/// Copy `program` beside a package of `source`, and run `check` against it.
fn packaged(
    program: &str,
    source: &str,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    installed(program, source, false, check)
}

fn installed(
    program: &str,
    source: &str,
    keep_running: bool,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("source");
    std::fs::create_dir(&root).unwrap();
    let plan = contract::compile(source).unwrap();
    let mut app = App {
        id: format!("test.exact.desktop{}", std::process::id()),
        ..describe(&root, false).unwrap()
    };
    app.window.keep_running = keep_running;
    let runner = admit(&plan, &app).unwrap();
    assert!(program.contains(&runner.program()), "{runner:?}");
    let art = Art::collect(&root, &plan).unwrap();
    let copy = folder.path().join("App.exe");
    std::fs::copy(program, &copy).unwrap();
    let bytes = encode(&app, &plan, &art).unwrap();
    std::fs::write(folder.path().join("app.exact"), bytes).unwrap();
    operated(&copy, &app.id, check)
}

/// Run `check` against `program` on a desktop of its own, and forget what the app keeps.
fn operated(
    program: &Path,
    id: &str,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    let data = std::env::var_os("LOCALAPPDATA").unwrap();
    let kept = Path::new(&data).join("Exact").join("apps").join(id);
    let desktop = isolated::enter()?;
    let result = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = check(desktop.as_ref(), program);
        CoUninitialize();
        result
    };
    let _ = std::fs::remove_dir_all(kept);
    result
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
        let window = Window::open(desktop, program)?;
        window.shows("Went on false");
        PostMessageW(Some(window.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        window.wait_visible(false);
        window.shows("Went on true");

        let again = || process::start(desktop, program.to_str().unwrap(), "");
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

        window.press("Quit")?;
        ended(&window.process)?;

        // `exact dev windows` closes its input to end the app. This start has none.
        let (dev, _) = process::start(desktop, program.to_str().unwrap(), "--dev")?;
        ended(&dev)
    }
    installed(
        env!("CARGO_BIN_EXE_exact-windows-standard"),
        PAGE,
        true,
        check,
    )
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

/// `exact build windows` compiles the app's own `windows/lib.rs` into its program. The page
/// shows what the provider read from Windows, and closes while a call is running.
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
    std::fs::write(root.join("app.json"), manifest).unwrap();
    let cli = Path::new(env!("CARGO_BIN_EXE_exact-windows-plain")).with_file_name("exact.exe");
    let build = || {
        let built = std::process::Command::new(&cli)
            .args(["build", "windows"])
            .current_dir(root)
            .output()
            .unwrap_or_else(|e| panic!("{}: {e}", cli.display()));
        let said = String::from_utf8_lossy(&built.stdout) + String::from_utf8_lossy(&built.stderr);
        (built.status.success(), said.into_owned())
    };
    let (built, said) = build();
    assert!(built, "{said}");
    let program = root.join("target/exact-windows/build/Meter/Meter.exe");
    operated(&program, &id, check)?;

    // A provider can read no other file into its program.
    let provider = root.join("modules/meter/windows/lib.rs");
    let source = std::fs::read_to_string(&provider).unwrap();
    let other = root.join("app.json");
    let reads = format!("{source}\npub const OTHER: &str = include_str!({other:?});\n");
    std::fs::write(&provider, reads).unwrap();
    let (built, said) = build();
    assert!(!built && said.contains("self-contained"), "{said}");
    Ok(())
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

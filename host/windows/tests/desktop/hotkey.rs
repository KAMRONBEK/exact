use super::isolated;

use exact_windows::{run_with_calls, Answer, Calls, Sources};
use std::{
    os::windows::io::AsRawHandle,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::Win32::{
    System::{Com::*, StationsAndDesktops::*, Threading::GetCurrentThreadId, Variant::VARIANT},
    UI::Accessibility::*,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::HWND,
        System::Threading::GetThreadId,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const BARE: usize = 0;
const MODIFIED: usize = 1;
const NO_GRANT: usize = 2;
const CUSTOM_TITLE: usize = 3;
const DECLINED: usize = 4;

struct App<const CASE: usize>;

impl<const CASE: usize> Calls for App<CASE> {
    fn call(&mut self, _: &str, _: &[exact_plan::Value], _: Answer) {
        unreachable!()
    }
}

impl<const CASE: usize> Sources for App<CASE> {
    fn shortcut_registered(&mut self) -> Result<(), String> {
        if CASE == DECLINED {
            return Err("Consent declined".into());
        }
        Ok(())
    }

    const NAMES: &'static [&'static str] = &[];
    const COMMAND_BUTTONS: bool = true;
    const MANIFEST: Option<&'static str> = if matches!(CASE, BARE | MODIFIED | DECLINED) {
        Some(r#"{"grants":["device.global-shortcuts"]}"#)
    } else {
        None
    };
    #[cfg(feature = "titlebar")]
    const TITLE_BAR: bool = CASE == CUSTOM_TITLE;
    const GLOBAL_SHORTCUT: Option<&'static str> = match CASE {
        CUSTOM_TITLE => None,
        MODIFIED | DECLINED => Some("Control+Shift+PrintScreen"),
        _ => Some("PrintScreen"),
    };
}

fn run<const CASE: usize>() -> Result<(), String> {
    // Each registration must pick its own name. The other one would add 100.
    let (key, other) = if matches!(CASE, MODIFIED | DECLINED) {
        ("Control+Shift+PrintScreen", "PrintScreen")
    } else {
        ("PrintScreen", "Control+Shift+PrintScreen")
    };
    let source = format!(
        r#"component App:
  state count = 0
  action add:
    count = count + 1
  action step:
    count = count + 10
  action wrong:
    count = count + 100
  view:
    column:
      head title=`Count ${{count}}`
      button "Add" press=add aria-keyshortcuts="{key} F7" disabled=(count == 11)
      button "Wrong" press=wrong aria-keyshortcuts="{other}"
      button "Step" press=step aria-keyshortcuts="F5"
      if count == 21:
        button "Other" press=add aria-keyshortcuts="{key}"
"#
    );
    run_with_calls(contract::compile(&source).unwrap(), App::<CASE>)
}

#[track_caller]
fn wait<T>(check: impl FnMut() -> Option<T>) -> T {
    poll(check).expect("private window did not settle")
}

fn poll<T>(mut check: impl FnMut() -> Option<T>) -> Option<T> {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(value) = check() {
            return Some(value);
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

const MODIFIERS: u32 = MOD_CONTROL | MOD_SHIFT;

/// Wait until the window's title shows `expected`.
#[track_caller]
unsafe fn shown(hwnd: HWND, expected: &str) {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let mut text = [0; 32];
        let n = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) as usize;
        let title = String::from_utf16_lossy(&text[..n]);
        if title == expected {
            return;
        }
        assert!(Instant::now() < until, "expected {expected}, found {title}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Reservation(i32);

impl Reservation {
    unsafe fn take(id: i32, modifiers: u32, key: u16) -> Option<Self> {
        (RegisterHotKey(std::ptr::null_mut(), id, modifiers, key.into()) != 0).then(|| Self(id))
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let freed = unsafe { UnregisterHotKey(std::ptr::null_mut(), self.0) };
        if !std::thread::panicking() {
            assert_ne!(freed, 0);
        }
    }
}

struct Worker(Option<JoinHandle<Result<(), String>>>);

impl Worker {
    unsafe fn window(&self) -> HWND {
        let worker = self.0.as_ref().unwrap();
        let thread = GetThreadId(worker.as_raw_handle());
        wait(|| {
            assert!(
                !worker.is_finished(),
                "window closed before its first frame"
            );
            let mut hwnd = std::ptr::null_mut();
            loop {
                hwnd = FindWindowExW(std::ptr::null_mut(), hwnd, w!("ExactWindow"), w!("Count 0"));
                if hwnd.is_null() {
                    return None;
                }
                if GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) == thread {
                    return Some(hwnd);
                }
            }
        })
    }

    fn finish(mut self) -> Result<(), String> {
        wait(|| self.0.as_ref().unwrap().is_finished().then_some(()));
        self.0.take().unwrap().join().unwrap()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Even a failed title check must release the chord and the process-wide class.
        let Some(worker) = self.0.take() else { return };
        let thread = unsafe { GetThreadId(worker.as_raw_handle()) };
        let mut posted = false;
        let stopped = poll(|| {
            if !posted && !worker.is_finished() {
                posted = unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0) } != 0;
            }
            worker.is_finished().then_some(())
        });
        if stopped.is_some() {
            let _ = worker.join();
        } else if !std::thread::panicking() {
            panic!("window did not close");
        }
    }
}

fn launch<const CASE: usize>() -> Worker {
    unsafe {
        let owner = GetCurrentThreadId();
        Worker(Some(std::thread::spawn(move || {
            SetThreadDesktop(GetThreadDesktop(owner).unwrap()).unwrap();
            run::<CASE>()
        })))
    }
}

fn refusal<const CASE: usize>() -> String {
    launch::<CASE>().finish().unwrap_err()
}

fn background<const CASE: usize>() {
    let modifiers = if CASE == MODIFIED { MODIFIERS } else { 0 };
    let worker = launch::<CASE>();
    unsafe {
        let hwnd = worker.window();
        assert!(
            Reservation::take(2, modifiers, VK_SNAPSHOT).is_none(),
            "the window holds its chord"
        );
        ShowWindowAsync(hwnd, SW_HIDE);
        wait(|| (IsWindowVisible(hwnd) == 0 && GetForegroundWindow() != hwnd).then_some(()));
        let chord = (VK_SNAPSHOT as isize) << 16 | modifiers as isize;
        let post = |msg, id, key| assert_ne!(PostMessageW(hwnd, msg, id, key), 0);
        post(WM_HOTKEY, 2, chord);
        post(WM_HOTKEY, 1, chord | MOD_ALT as isize);
        // The next ordinary shortcut is a barrier for both rejected messages.
        post(WM_KEYDOWN, VK_F5.into(), 0);
        shown(hwnd, "Count 10");
        post(WM_HOTKEY, 1, chord);
        shown(hwnd, "Count 11");
        post(WM_HOTKEY, 1, chord);
        post(WM_KEYDOWN, VK_F5.into(), 0);
        shown(hwnd, "Count 21");
        post(WM_HOTKEY, 1, chord);
        post(WM_KEYDOWN, VK_F5.into(), 0);
        shown(hwnd, "Count 31");
        // A modal dialog disables its owner. The key must not reach past it.
        // F5 still counts, because a posted key message skips that check.
        EnableWindow(hwnd, 0);
        post(WM_HOTKEY, 1, chord);
        post(WM_KEYDOWN, VK_F5.into(), 0);
        shown(hwnd, "Count 41");
        EnableWindow(hwnd, 1);
        assert_eq!(IsWindowVisible(hwnd), 0);
        post(WM_CLOSE, 0, 0);
        worker.finish().unwrap();
        Reservation::take(2, modifiers, VK_SNAPSHOT).expect("a closed window frees its chord");
    }
}

#[test]
#[ignore = "requires a Windows session for private desktop hotkey registration"]
fn seeded_global_print_screen_belongs_to_one_background_window() {
    let _desktop = isolated::enter().unwrap();
    let missing = refusal::<NO_GRANT>();
    assert!(missing.contains("device.global-shortcuts"), "{missing}");
    use windows_sys::Win32::System::Registry::*;
    let mut enabled = 1u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Keyboard"),
            w!("PrintScreenKeyForSnippingEnabled"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut enabled).cast(),
            &mut 4,
        )
    };
    if status == 0 && enabled == 0 {
        background::<BARE>();
    } else {
        let reserved = refusal::<BARE>();
        assert!(reserved.contains("screen capture"), "{reserved}");
    }
    // Abandon an open window as a failed assertion would. The next launch
    // needs both the same window class and the same chord.
    let abandoned = launch::<MODIFIED>();
    unsafe { abandoned.window() };
    drop(abandoned);
    background::<MODIFIED>();
    unsafe {
        let held = Reservation::take(2, MODIFIERS, VK_SNAPSHOT).unwrap();
        // The refusal would win here if the app were asked before the registration.
        let conflict = refusal::<DECLINED>();
        assert!(conflict.contains("Control+Shift+PrintScreen"), "{conflict}");
        drop(held);
        assert_eq!(refusal::<DECLINED>(), "Consent declined");
        let freed = Reservation::take(2, MODIFIERS, VK_SNAPSHOT);
        assert!(freed.is_some(), "declining must free the shortcut");
    }
}

#[windows_core::implement(IUIAutomationPropertyChangedEventHandler)]
struct Enabled(std::sync::mpsc::Sender<bool>);

impl IUIAutomationPropertyChangedEventHandler_Impl for Enabled_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        _: windows_core::Ref<IUIAutomationElement>,
        _: UIA_PROPERTY_ID,
        value: &VARIANT,
    ) -> windows_core::Result<()> {
        let _ = self.0.send(bool::try_from(value)?);
        Ok(())
    }
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_reader_hears_the_first_change_in_a_window_with_a_shortcut() {
    first_change::<MODIFIED>();
}

#[cfg(all(feature = "titlebar", not(feature = "warp")))]
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_reader_hears_the_first_change_with_a_title_bar_and_no_shortcut() {
    first_change::<CUSTOM_TITLE>();
}

fn first_change<const CASE: usize>() {
    let _desktop = isolated::enter().unwrap();
    let worker = launch::<CASE>();
    unsafe {
        let hwnd = worker.window();
        assert_ne!(PostMessageW(hwnd, WM_KEYDOWN, VK_F5.into(), 0), 0);
        shown(hwnd, "Count 10");
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let _apartment = Apartment;
        let client: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        let window = windows::Win32::Foundation::HWND(hwnd);
        let root = client.ElementFromHandle(window).unwrap();
        let name = windows_core::BSTR::from("Add").into();
        let named = client.CreatePropertyCondition(UIA_NamePropertyId, &name);
        let named = named.unwrap();
        let add = wait(|| root.FindFirst(TreeScope_Children, &named).ok());
        let (tx, changes) = std::sync::mpsc::channel();
        let handler: IUIAutomationPropertyChangedEventHandler = Enabled(tx).into();
        client
            .AddPropertyChangedEventHandlerNativeArray(
                &add,
                TreeScope_Element,
                None,
                &handler,
                &[UIA_IsEnabledPropertyId],
            )
            .unwrap();
        if CASE == CUSTOM_TITLE {
            let invoke: IUIAutomationInvokePattern =
                add.GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            invoke.Invoke().unwrap();
        } else {
            let chord = (VK_SNAPSHOT as isize) << 16 | MODIFIERS as isize;
            assert_ne!(PostMessageW(hwnd, WM_HOTKEY, 1, chord), 0);
        }
        shown(hwnd, "Count 11");
        let change = changes.recv_timeout(Duration::from_secs(8));
        client
            .RemovePropertyChangedEventHandler(&add, &handler)
            .unwrap();
        assert_ne!(PostMessageW(hwnd, WM_CLOSE, 0, 0), 0);
        worker.finish().unwrap();
        assert_eq!(change, Ok(false));
    }
}

unsafe fn send(vk: u16, flags: u32) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let sent = SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    if !std::thread::panicking() {
        assert_eq!(sent, 1);
    }
}

/// Releases the keys even when the test fails.
struct Keys;

impl Drop for Keys {
    fn drop(&mut self) {
        for vk in [VK_F24, VK_SNAPSHOT, VK_SHIFT, VK_CONTROL] {
            unsafe { send(vk, KEYEVENTF_KEYUP) };
        }
    }
}

#[test]
#[ignore = "uses the signed-in desktop: nobody runs it until it keeps to its own window on a private desktop"]
fn seeded_a_held_global_chord_runs_its_command_once_behind_other_windows() {
    let worker = launch::<MODIFIED>();
    unsafe {
        let hwnd = worker.window();
        ShowWindowAsync(hwnd, SW_HIDE);
        wait(|| (IsWindowVisible(hwnd) == 0 && GetForegroundWindow() != hwnd).then_some(()));
        let barrier_key = Reservation::take(3, MODIFIERS, VK_F24).unwrap();
        let keys = Keys;
        for vk in [VK_CONTROL, VK_SHIFT, VK_SNAPSHOT] {
            send(vk, 0);
        }
        shown(hwnd, "Count 1");
        // A second down without an up is a held key. Windows handles input in
        // order, so F24 arriving here proves any repeat is already posted.
        send(VK_SNAPSHOT, 0);
        send(VK_F24, 0);
        send(VK_F24, KEYEVENTF_KEYUP);
        let mut barrier = MSG::default();
        wait(|| {
            let found = PeekMessageW(&mut barrier, std::ptr::null_mut(), WM_HOTKEY, WM_HOTKEY, 1);
            (found != 0).then_some(())
        });
        drop(barrier_key);
        drop(keys);
        assert_ne!(PostMessageW(hwnd, WM_KEYDOWN, VK_F5.into(), 0), 0);
        shown(hwnd, "Count 11");
        assert_ne!(PostMessageW(hwnd, WM_CLOSE, 0, 0), 0);
        worker.finish().unwrap();
    }
}

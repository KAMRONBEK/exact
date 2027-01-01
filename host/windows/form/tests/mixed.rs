#![cfg(windows)]
//! Post keys and pointer messages to a separate application, then query it as a UIA client.
use exact_windows_form::{Form, FormPlan};
use std::{
    process::{Child, Command},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    Graphics::{DirectWrite::*, Gdi::*},
    System::{
        Com::*,
        Threading::{AttachThreadInput, GetCurrentThreadId},
    },
    UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows_core::{w, Result};

#[path = "../../tests/desktop/alone.rs"]
mod alone;
#[path = "desktop/conversion.rs"]
mod conversion;
#[path = "desktop/device.rs"]
mod device;
#[path = "desktop/hints.rs"]
mod hints;
#[path = "../../tests/desktop/isolated.rs"]
mod isolated;
#[path = "../../tests/desktop/process.rs"]
mod process;
#[path = "desktop/ranges.rs"]
mod ranges;
#[cfg(feature = "apps")]
#[path = "desktop/runner.rs"]
mod runner;

#[test]
fn seeded_only_a_desktop_that_a_test_made_is_private() -> Result<()> {
    // The desktop that this process started on has another name.
    let here = unsafe { GetCurrentThreadId() };
    assert!(!isolated::together(here)?);
    let _desktop = isolated::enter()?;
    assert!(isolated::together(here)?);
    Ok(())
}

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(v) = check() {
            return v;
        }
        assert!(Instant::now() < deadline, "waiting for {what}");
        std::thread::sleep(Duration::from_millis(16));
    }
}

unsafe fn find(pid: u32) -> Option<HWND> {
    owned(pid, w!("ExactWindow"))
}

/// The window of a program that this test started. No key goes to one on another desktop.
unsafe fn opened(app: &App) -> HWND {
    let root = until("the form's window", || find(app.0.id()));
    assert!(isolated::together(GetWindowThreadProcessId(root, None)).unwrap());
    root
}

/// Removes a UI Automation listener in every way out. Other programs in the session do extra
/// work while there is one.
struct Listening<F: FnMut()>(F);

impl<F: FnMut()> Drop for Listening<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

unsafe fn owned(pid: u32, class: windows_core::PCWSTR) -> Option<HWND> {
    let mut after = None;
    while let Ok(hwnd) = FindWindowExW(None, after, class, None) {
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner == pid && IsWindowVisible(hwnd).as_bool() {
            return Some(hwnd);
        }
        after = Some(hwnd);
    }
    None
}

unsafe fn focus(root: HWND) -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let thread = GetWindowThreadProcessId(root, None);
    GetGUIThreadInfo(thread, &mut info).ok()?;
    Some(info.hwndFocus)
}

/// Post a character, or else a key, to the focused field. No key goes down for anybody else.
#[track_caller]
unsafe fn press(root: HWND, field: HWND, key: VIRTUAL_KEY, unit: u16) {
    assert_eq!(focus(root), Some(field));
    let post = |message, w: u16, l| {
        PostMessageW(Some(field), message, WPARAM(w.into()), LPARAM(l)).unwrap();
    };
    if unit != 0 {
        return post(WM_CHAR, unit, 1);
    }
    let scan = MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_VSC) as isize;
    let once = scan << 16 | 1;
    post(WM_KEYDOWN, key.0, once);
    // It was down, and it goes up.
    post(WM_KEYUP, key.0, once | 0xc000_0000);
}

/// Wait until the program has handled the messages posted so far. It takes them in order, and the
/// last one changes a display state that no part of the form uses.
unsafe fn handled(root: HWND) {
    let state = || SendMessageW(root, WM_QUERYUISTATE, None, None).0 as u32 & UISF_ACTIVE;
    let before = state();
    let action = if before == 0 { UIS_SET } else { UIS_CLEAR };
    let change = WPARAM((UISF_ACTIVE << 16 | action) as usize);
    PostMessageW(Some(root), WM_UPDATEUISTATE, change, LPARAM(0)).unwrap();
    until("the posted keys", || (state() != before).then_some(()));
}

/// The program and this test share their input state, in which the given keys are down.
struct Held(u32);

impl Held {
    unsafe fn new(pid: u32, root: HWND, keys: &[VIRTUAL_KEY]) -> Self {
        let mut owner = 0;
        let program = GetWindowThreadProcessId(root, Some(&mut owner));
        assert_eq!(owner, pid, "another program's window");
        assert!(isolated::together(program).unwrap());
        AttachThreadInput(GetCurrentThreadId(), program, true).unwrap();
        let held = Self(program);
        let mut state = [0; 256];
        for key in keys {
            state[key.0 as usize] = 0x80;
        }
        SetKeyboardState(&state).unwrap();
        held
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        unsafe {
            let _ = SetKeyboardState(&[0; 256]);
            let _ = AttachThreadInput(GetCurrentThreadId(), self.0, false);
        }
    }
}

/// Post the last key while the program sees the others as down.
#[track_caller]
unsafe fn shortcut(pid: u32, root: HWND, field: HWND, chord: &[VIRTUAL_KEY]) {
    let (key, others) = chord.split_last().unwrap();
    handled(root);
    let _held = Held::new(pid, root, others);
    press(root, field, *key, 0);
    handled(root);
}

enum Click {
    Left,
    Word,
}

unsafe fn click(root: HWND, to: HWND, button: Click) {
    let dpi = GetDpiForWindow(to) as isize;
    let x = match button {
        Click::Left => 4,
        Click::Word => 21,
    };
    let at = LPARAM((20 * dpi / 96) << 16 | (x * dpi / 96));
    let post = |message, buttons| PostMessageW(Some(to), message, WPARAM(buttons), at).unwrap();
    let mut presses = vec![WM_LBUTTONDOWN];
    if matches!(button, Click::Word) {
        presses.push(WM_LBUTTONDBLCLK);
    }
    for press in presses {
        post(press, 1);
        post(WM_LBUTTONUP, 0);
    }
    until("focus after click", || {
        (focus(root) == Some(to)).then_some(())
    });
}

#[windows_core::implement(IUIAutomationPropertyChangedEventHandler)]
struct Changes(std::sync::mpsc::Sender<String>);

impl IUIAutomationPropertyChangedEventHandler_Impl for Changes_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        _: windows_core::Ref<IUIAutomationElement>,
        id: UIA_PROPERTY_ID,
        new: &windows::Win32::System::Variant::VARIANT,
    ) -> Result<()> {
        if [UIA_ValueValuePropertyId, UIA_HelpTextPropertyId].contains(&id) {
            let _ = self.0.send(windows_core::BSTR::try_from(new)?.to_string());
        }
        Ok(())
    }
}

unsafe fn ordinary_value(
    pid: u32,
    root: HWND,
    name: HWND,
    preview: &impl Fn() -> Vec<COLORREF>,
) -> Result<IUIAutomationValuePattern> {
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let field = automation.ElementFromHandle(name)?;
    assert_eq!(field.CurrentControlType()?, UIA_EditControlTypeId);
    assert!(!field.CurrentIsPassword()?.as_bool());
    assert_eq!(field.CurrentName()?.to_string(), "Display name");
    let value: IUIAutomationValuePattern = field.GetCurrentPatternAs(UIA_ValuePatternId)?;
    assert!(!value.CurrentIsReadOnly()?.as_bool());
    assert_eq!(value.CurrentValue()?.to_string(), "R");
    let original = preview();
    let (tx, rx) = std::sync::mpsc::channel();
    let changes: IUIAutomationPropertyChangedEventHandler = Changes(tx).into();
    automation.AddPropertyChangedEventHandlerNativeArray(
        &field,
        TreeScope_Element,
        None,
        &changes,
        &[UIA_ValueValuePropertyId],
    )?;
    let listening = Listening(|| {
        let _ = automation.RemovePropertyChangedEventHandler(&field, &changes);
    });
    let text: IUIAutomationTextPattern2 = field.GetCurrentPatternAs(UIA_TextPattern2Id)?;
    let full = text.DocumentRange()?;
    let at_limit = format!("🦊{}", "あ".repeat(46));
    value.SetValue(&at_limit.as_str().into())?;
    assert_eq!(value.CurrentValue()?.to_string(), at_limit);
    assert_eq!(rx.recv_timeout(Duration::from_secs(8)).unwrap(), at_limit);
    until("automation edit reached Contract", || {
        (preview() != original).then_some(())
    });
    assert_eq!(full.GetText(-1)?.to_string(), at_limit);
    let visible = text.GetVisibleRanges()?;
    assert_eq!(visible.Length()?, 1);
    let tail = visible.GetElement(0)?.GetText(-1)?.to_string();
    assert!(!tail.is_empty() && tail.chars().all(|c| c == 'あ'));
    full.ScrollIntoView(true)?;
    until("first character of long name", || {
        let first = text.GetVisibleRanges().ok()?.GetElement(0).ok()?;
        let part = first.GetText(-1).ok()?.to_string();
        (part.starts_with('🦊') && part.len() < at_limit.len()).then_some(())
    });
    for rejected in [format!("{at_limit}x"), "x\ny".into()] {
        assert!(value.SetValue(&rejected.as_str().into()).is_err());
        assert_eq!(value.CurrentValue()?.to_string(), at_limit);
    }
    shortcut(pid, root, name, &[VK_CONTROL, VK_Z]);
    assert_eq!(rx.recv_timeout(Duration::from_secs(8)).unwrap(), "R");
    drop(listening);
    until("undo automation edit", || {
        (preview() == original).then_some(())
    });
    let property = field.GetCurrentPropertyValueEx(UIA_ValueValuePropertyId, true)?;
    assert_eq!(windows_core::BSTR::try_from(&property)?.to_string(), "R");
    assert_eq!(full.GetText(-1)?.to_string(), "R");
    assert_eq!(value.CurrentValue()?.to_string(), "R");
    Ok(value)
}

unsafe fn private_value(pid: u32, code: HWND) -> Result<()> {
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let field = automation.ElementFromHandle(code)?;
    assert_eq!(field.CurrentProcessId()? as u32, pid);
    assert!(field.CurrentIsPassword()?.as_bool());
    assert_eq!(field.CurrentName()?.to_string(), "Private demo code");
    let value: IUIAutomationValuePattern = field.GetCurrentPatternAs(UIA_ValuePatternId)?;
    if focus(GetParent(code)?) == Some(code) {
        assert!(value.SetValue(&"rejected".into()).is_err());
    }
    match value.CurrentValue() {
        Ok(text) => assert!(text.is_empty()),
        Err(error) => assert_eq!(error.code(), E_ACCESSDENIED),
    }
    match field.GetCurrentPropertyValueEx(UIA_ValueValuePropertyId, true) {
        Ok(raw) => assert!(automation.CheckNotSupported(&raw)?.as_bool()),
        Err(error) => assert_eq!(error.code(), E_ACCESSDENIED),
    }
    assert!(field
        .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        .is_err());
    assert!(field
        .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
        .is_err());
    Ok(())
}

#[test]
#[ignore = "run alone in a signed-in Windows session with TSF"]
fn seeded_ordinary_and_private_fields_share_a_live_form() -> Result<()> {
    if !alone::alone(180) {
        return Ok(());
    }
    unsafe {
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        assert!(!previous.is_invalid());
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = exercise();
        CoUninitialize();
        SetThreadDpiAwarenessContext(previous);
        result
    }
}

unsafe fn sampler(root: HWND) -> Result<impl Fn(HWND, i32, i32) -> Vec<COLORREF>> {
    let px = move |n: i32| (n * GetDpiForWindow(root) as i32 + 48) / 96;
    let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let scratch = factory
        .GetGdiInterop()?
        .CreateBitmapRenderTarget(None, 72, px(20) as u32)?;
    Ok(move |hwnd, x, y| {
        let src = GetDC(Some(hwnd));
        assert!(!src.is_invalid());
        let dc = scratch.GetMemoryDC();
        let result = BitBlt(dc, 0, 0, 72, px(20), Some(src), px(x), px(y), SRCCOPY);
        ReleaseDC(Some(hwnd), src);
        result.unwrap();
        (0..px(20) * 72)
            .map(|i| GetPixel(dc, i % 72, i / 72))
            .collect::<Vec<_>>()
    })
}

unsafe fn draft_fields(app: &App) -> (HWND, HWND, HWND) {
    let root = opened(app);
    let child = |label| FindWindowExW(Some(root), None, w!("ExactField"), label).ok();
    let subject = until("Subject", || child(w!("Subject")));
    let message = until("Message", || child(w!("Message")));
    until("Subject focus", || {
        (focus(root) == Some(subject)).then_some(())
    });
    (root, subject, message)
}

unsafe fn check_supplied_plan() -> Result<()> {
    use std::{fs, io::Write};
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let bytes = contract::compile(include_str!("../letter.contract"))
        .unwrap()
        .encode();
    let page = FormPlan::decode(&bytes)
        .unwrap()
        .open((640, 480))
        .unwrap()
        .stage()
        .unwrap();
    let path = std::env::temp_dir().join(format!("Exact 草稿 {}.plan", std::process::id()));
    let mut out = fs::File::create_new(&path).unwrap();
    let fixture = Fixture(path);
    out.write_all(&bytes).unwrap();
    drop(out);
    let launch = || {
        App(Command::new(env!("CARGO_BIN_EXE_exact-windows-form"))
            .arg(&fixture.0)
            .spawn()
            .unwrap())
    };
    let mut app = launch();
    let pid = app.0.id();
    let (root, subject, message) = draft_fields(&app);
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let title = automation.ElementFromHandle(subject)?;
    let value: IUIAutomationValuePattern = title.GetCurrentPatternAs(UIA_ValuePatternId)?;
    assert_eq!(title.CurrentName()?.to_string(), "Subject");
    assert_eq!(value.CurrentValue()?.to_string(), "Weekend plans");
    let sample = &sampler(root)?;
    for (field, next, label) in [
        (subject, message, "Weekend plans"),
        (message, subject, "Draft only. Nothing is saved or sent."),
    ] {
        let r = page
            .labels
            .iter()
            .find(|item| item.text == label)
            .unwrap()
            .area;
        let pixels = || sample(root, r.x, r.y);
        press(root, field, VK_END, 0);
        until(&format!("caret after {label}"), || {
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(GetWindowThreadProcessId(root, None), &mut info).ok()?;
            (info.hwndCaret == field && info.rcCaret.left > 70).then_some(())
        });
        let original = pixels();
        assert!(original.iter().any(|p| *p != original[0]));
        let element = automation.ElementFromHandle(field)?;
        let help = if field == subject {
            "Add a subject"
        } else {
            "Write a message"
        };
        let text: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId)?;
        let document = || -> Result<String> { Ok(text.DocumentRange()?.GetText(-1)?.to_string()) };
        let initial = document()?;
        assert_eq!(element.CurrentHelpText()?.to_string(), help);
        let has_hint = || {
            let tint = if field == subject {
                [36, 109, 99]
            } else {
                [88, 105, 122]
            };
            sample(field, 14, 9)
                .iter()
                .filter(|pixel| {
                    let [r, g, b, _] = pixel.0.to_le_bytes();
                    [r, g, b]
                        .into_iter()
                        .zip(tint)
                        .all(|(channel, expected)| channel.abs_diff(expected) <= 12)
                })
                .count()
                >= 4
        };
        assert!(!has_hint());
        shortcut(pid, root, field, &[VK_CONTROL, VK_A]);
        press(root, field, VK_DELETE, 0);
        until("Contract label after clearing", || {
            (pixels() != original).then_some(())
        });
        until("placeholder ink in cleared field", || {
            has_hint().then_some(())
        });
        assert!(document()?.is_empty());
        assert_eq!(element.CurrentHelpText()?.to_string(), help);
        if field == subject {
            assert!(value.CurrentValue()?.is_empty());
        }
        shortcut(pid, root, field, &[VK_CONTROL, VK_Z]);
        until("restored initial value", || {
            (pixels() == original).then_some(())
        });
        assert_eq!(document()?, initial);
        assert!(!has_hint());
        press(root, field, VK_TAB, 0);
        until("draft tab order", || {
            (focus(root) == Some(next)).then_some(())
        });
        if field == subject {
            assert_eq!(value.CurrentValue()?.to_string(), "Weekend plans");
            assert_eq!(focus(root), Some(message));
            value.SetValue(&"Another day".into())?;
            until("automation changed the heading", || {
                (pixels() != original).then_some(())
            });
            // SetValue focuses the target, as it does on a native EDIT.
            assert_eq!(focus(root), Some(subject));
            assert_eq!(value.CurrentValue()?.to_string(), "Another day");
            press(root, subject, VK_TAB, 0);
            until("return to Message", || {
                (focus(root) == Some(message)).then_some(())
            });
        }
    }
    shortcut(pid, root, subject, &[VK_CONTROL, VK_Z]);
    until("undo change from the other field", || {
        (value.CurrentValue().ok()? == "Weekend plans").then_some(())
    });
    let range = ranges::draft(pid, root, subject, message, &automation)?;
    PostMessageW(Some(root), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    assert!(until("draft exit", || app.0.try_wait().unwrap()).success());
    assert!(range.GetText(-1).is_err());

    let body = format!(
        "{}{}Z",
        "row\\n".repeat(60),
        "Latin עברית كتب ".repeat(4096)
    );
    let source = include_str!("../letter.contract").replace("A walk by the river?", &body);
    fs::write(&fixture.0, contract::compile(&source).unwrap().encode()).unwrap();
    ranges::jump(launch(), &automation)
}

unsafe fn exercise() -> Result<()> {
    check_supplied_plan()?;
    hints::check()?;
    let page = Form::open((640, 480)).unwrap().stage().unwrap();
    let mut app = App(Command::new(env!("CARGO_BIN_EXE_exact-windows-form"))
        .spawn()
        .unwrap());
    let pid = app.0.id();
    let root = opened(&app);
    let child = |label| FindWindowExW(Some(root), None, w!("ExactField"), label).ok();
    let name = until("ordinary field", || child(w!("Display name")));
    let code = until("private field", || child(w!("Private demo code")));
    let notes = until("Notes field", || child(w!("Notes")));
    until("name focus", || (focus(root) == Some(name)).then_some(()));
    let px = |n: i32| (n * GetDpiForWindow(root) as i32 + 48) / 96;
    let sample = &sampler(root)?;
    let label = |text| {
        let r = page
            .labels
            .iter()
            .find(|item| item.text == text)
            .unwrap()
            .area;
        move || sample(root, r.x, r.y)
    };
    let preview = label("Name preview");
    let status = label("No code entered");
    let notes_status = label("No notes");
    let no_notes = notes_status();
    let blank = preview();
    let absent = status();
    assert!(absent.iter().any(|c| *c != absent[0]));
    press(root, name, VIRTUAL_KEY(0), 'R' as u16);
    until("name in the Contract preview", || {
        (preview() != blank).then_some(())
    });
    let letter = preview();
    let value = ordinary_value(pid, root, name, &preview)?;
    press(root, name, VK_TAB, 0);
    until("code focus", || (focus(root) == Some(code)).then_some(()));
    let ink = || sample(code, 6, 11);
    let empty = ink();
    for unit in "🦊".encode_utf16() {
        press(root, code, VIRTUAL_KEY(0), unit);
    }
    until("code status", || (status() != absent).then_some(()));
    let bullet = ink();
    assert!(bullet != empty);
    private_value(pid, code)?;
    assert_eq!(value.CurrentValue()?.to_string(), "R");
    press(root, code, VK_BACK, 0);
    until("emoji deleted in one step", || {
        (status() == absent && ink() == empty).then_some(())
    });
    press(root, code, VIRTUAL_KEY(0), 'T' as u16);
    until("same mask for another character", || {
        (status() != absent && ink() == bullet).then_some(())
    });
    shortcut(pid, root, code, &[VK_CONTROL, VK_A]);
    until("selected code", || (ink() != bullet).then_some(()));
    shortcut(pid, root, code, &[VK_CONTROL, VK_Z]);
    press(root, code, VK_END, 0);
    until("Undo kept the private code", || {
        (ink() == bullet).then_some(())
    });
    click(root, name, Click::Left);
    private_value(pid, code)?;
    press(root, name, VK_DELETE, 0);
    until("pointer placed the caret before the name", || {
        (preview() == blank).then_some(())
    });
    shortcut(pid, root, name, &[VK_CONTROL, VK_Z]);
    until("undo deletion", || (preview() == letter).then_some(()));
    shortcut(pid, root, name, &[VK_CONTROL, VK_Y]);
    until("redo deletion", || (preview() == blank).then_some(()));
    press(root, name, VIRTUAL_KEY(0), 'R' as u16);
    until("restored name", || (preview() == letter).then_some(()));
    for (i, prefix) in ["red ", "deep ", "fresh "].into_iter().enumerate() {
        press(root, name, VK_HOME, 0);
        for unit in prefix.encode_utf16() {
            press(root, name, VIRTUAL_KEY(0), unit);
        }
        until("word before the name", || {
            (preview() != letter).then_some(())
        });
        match i {
            0 => {
                press(root, name, VK_HOME, 0);
                shortcut(pid, root, name, &[VK_CONTROL, VK_SHIFT, VK_RIGHT]);
                press(root, name, VK_DELETE, 0);
            }
            1 => shortcut(pid, root, name, &[VK_CONTROL, VK_BACK]),
            _ => {
                click(root, name, Click::Word);
                press(root, name, VK_DELETE, 0);
            }
        }
        until(prefix, || (preview() == letter).then_some(()));
    }
    for c in "ose".encode_utf16() {
        press(root, name, VIRTUAL_KEY(0), c);
    }
    until("typing group", || (preview() != letter).then_some(()));
    shortcut(pid, root, name, &[VK_CONTROL, VK_Z]);
    until("undo a typing group", || {
        (preview() == letter).then_some(())
    });
    press(root, name, VK_TAB, 0);
    until("code refocused", || {
        (focus(root) == Some(code)).then_some(())
    });
    press(root, code, VIRTUAL_KEY(0), '2' as u16);
    until("longer code", || (ink() != bullet).then_some(()));
    shortcut(pid, root, code, &[VK_CONTROL, VK_Z]);
    shortcut(pid, root, code, &[VK_CONTROL, VK_BACK]);
    until("clear code as a single unit", || {
        (status() == absent && ink() == empty).then_some(())
    });
    shortcut(pid, root, code, &[VK_CONTROL, VK_Z]);
    press(root, code, VK_TAB, 0);
    until("notes focus", || (focus(root) == Some(notes)).then_some(()));
    // Leave out the line edges. The fallback caret can extend into the
    // adjacent line's sample by a pixel.
    let row = |index| {
        let pixels = sample(notes, 9, 8 + 22 * index);
        pixels[(px(3) * 72) as usize..(px(17) * 72) as usize].to_vec()
    };
    let white = row(1);
    let empty_row = until("visible first-line caret", || {
        let pixels = row(0);
        (pixels != white).then_some(pixels)
    });
    press(root, notes, VIRTUAL_KEY(0), 'X' as u16);
    until("note reached Contract", || {
        (notes_status() != no_notes).then_some(())
    });
    let x = row(0);
    assert!(x != empty_row);
    press(root, notes, VK_RETURN, 0);
    press(root, notes, VIRTUAL_KEY(0), 'X' as u16);
    until("caret and text on second line", || {
        (row(1) == x).then_some(())
    });
    let at_start = |line: i32| -> Option<()> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(GetWindowThreadProcessId(notes, None), &mut info).ok()?;
        let caret = info.rcCaret;
        (info.hwndCaret == notes
            && (caret.left - px(10)).abs() <= 1
            && (caret.top - px(8 + line * 22)).abs() <= 2)
            .then_some(())
    };
    shortcut(pid, root, notes, &[VK_CONTROL, VK_UP]);
    until("beginning of second paragraph", || at_start(1));
    shortcut(pid, root, notes, &[VK_CONTROL, VK_SHIFT, VK_UP]);
    press(root, notes, VK_DELETE, 0);
    until("delete the preceding paragraph", || {
        (row(1) == white).then_some(())?;
        at_start(0)
    });
    shortcut(pid, root, notes, &[VK_CONTROL, VK_Z]);
    shortcut(pid, root, notes, &[VK_CONTROL, VK_HOME]);
    until("beginning of first paragraph", || {
        (row(1) != white).then_some(())?;
        at_start(0)
    });
    press(root, notes, VK_NEXT, 0);
    until("page down to the end of a short note", || {
        (row(1) == x).then_some(())
    });
    shortcut(pid, root, notes, &[VK_SHIFT, VK_PRIOR]);
    press(root, notes, VK_DELETE, 0);
    until("page selection covered both paragraphs", || {
        (notes_status() == no_notes && row(0) == empty_row).then_some(())
    });
    shortcut(pid, root, notes, &[VK_CONTROL, VK_Z]);
    shortcut(pid, root, notes, &[VK_CONTROL, VK_HOME]);
    until("undo page deletion", || {
        (row(1) != white).then_some(())?;
        at_start(0)
    });
    shortcut(pid, root, notes, &[VK_CONTROL, VK_DOWN]);
    until("jump forward across a paragraph", || at_start(1));
    press(root, notes, VK_END, 0);
    until("end of second paragraph", || (row(1) == x).then_some(()));
    press(root, notes, VK_UP, 0);
    until("caret back on first line", || {
        (row(0) == x && row(1) != x).then_some(())
    });
    press(root, notes, VK_DELETE, 0);
    until("joined lines", || {
        (row(0) != x && row(1) == white).then_some(())
    });
    shortcut(pid, root, notes, &[VK_CONTROL, VK_Z]);
    until("undo line join", || {
        (row(0) == x && row(1) != white).then_some(())
    });
    shortcut(pid, root, notes, &[VK_CONTROL, VK_SHIFT, VK_Z]);
    until("redo line join", || {
        (row(1) == white && row(0) != x).then_some(())
    });
    press(root, notes, VK_BACK, 0);
    press(root, notes, VK_END, 0);
    until("one character remains", || (row(0) == x).then_some(()));
    press(root, notes, VK_BACK, 0);
    until("note cleared", || {
        (notes_status() == no_notes && row(0) == empty_row).then_some(())
    });
    shortcut(pid, root, notes, &[VK_SHIFT, VK_TAB]);
    until("reverse tab into code", || {
        (focus(root) == Some(code)).then_some(())
    });
    assert!(
        status() == absent && ink() == empty,
        "private undo exposed history"
    );
    private_value(pid, code)?;
    let mut outer = RECT::default();
    GetWindowRect(root, &mut outer)?;
    let mut original = RECT::default();
    GetClientRect(notes, &mut original)?;
    for extra in [px(64), 0] {
        SetWindowPos(
            root,
            None,
            0,
            0,
            outer.right - outer.left + extra,
            outer.bottom - outer.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        until("Notes follows the resized window", || {
            let mut current = RECT::default();
            GetClientRect(notes, &mut current).ok()?;
            (current.right == original.right + extra).then_some(())
        });
        assert_eq!(focus(root), Some(code));
        private_value(pid, code)?;
    }
    PostMessageW(Some(root), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    let exit = until("clean exit", || app.0.try_wait().unwrap());
    assert!(exit.success());
    assert!(value.CurrentValue().is_err());
    Ok(())
}

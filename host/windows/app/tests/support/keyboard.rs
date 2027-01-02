//! Keys that the window of the packaged program gives to `keydown` (LLP 1271.002 D6).
use super::*;

const PAGE: &str = r#"component App:
  state log = ""
  state name = ""
  action hear(k: string, e: KeyboardEvent):
    log = `${log}${k} `
  action pick(k: string):
    log = `${log}field:${k} `
  action rename(v: string):
    name = v
  view:
    column keydown=hear align-items="start":
      input value=name input=rename keydown=pick aria-label="Name"
      text `Heard ${log}.`
      text `Typed ${name}.`
"#;

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_page_hears_letters_and_a_field_keeps_its_own() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const A: (usize, isize) = (0x41, 0x1e);
        const BACKSPACE: (usize, isize) = (0x08, 0x0e);
        const LEFT: (usize, isize) = (0x25, 0x4b);
        const DOWN: (usize, isize) = (0x28, 0x50);
        const ESCAPE: (usize, isize) = (0x1b, 0x01);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Heard .");
        key(window.hwnd, A)?;
        key(window.hwnd, BACKSPACE)?;
        window.shows("Heard a Backspace .");

        until("the field", || window.find("Name")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        // The field takes the letter and the arrow that moves its caret.
        for stroke in [A, LEFT, DOWN, ESCAPE] {
            key(editor, stroke)?;
        }
        window.shows("Heard a Backspace field:ArrowDown field:Escape .");
        window.shows("Typed a.");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_capture_takes_a_key_before_the_field_and_keeps_their_order() -> Result<()> {
    const CAPTURE: &str = r#"component App:
  state log = ""
  state name = ""
  action hear(k: string, e: KeyboardEvent):
    log = `${log}${k} `
    if k == "b":
      preventDefault()
  action rename(v: string):
    name = v
  action done:
    log = `${log}done `
  view:
    column align-items="start":
      button "Done" aria-keyshortcuts="Escape" press=done
      column keycapture=hear:
        input value=name input=rename aria-label="Name"
      button "Next" press=done
      text `Heard ${log}.`
      text `Typed ${name}.`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const A: (usize, isize) = (0x41, 0x1e);
        const B: (usize, isize) = (0x42, 0x30);
        const C: (usize, isize) = (0x43, 0x2e);
        const BACKSPACE: (usize, isize) = (0x08, 0x0e);
        const ESCAPE: (usize, isize) = (0x1b, 0x01);
        const TAB: (usize, isize) = (0x09, 0x0f);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Heard .");
        until("the field", || window.find("Name")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        // The keys wait in the queue while the page hears the ones before them. The capture does
        // not hear the shortcut, which presses its button once.
        for stroke in [A, B, C, A, BACKSPACE, ESCAPE] {
            key(editor, stroke)?;
        }
        window.shows("Heard a b c a Backspace done .");
        window.shows("Typed ac.");
        // Tab moves the focus and is heard once.
        key(editor, TAB)?;
        window.shows("Heard a b c a Backspace done Tab .");
        until("the focus to leave the field", || {
            let focused = window.find("Next")?.CurrentHasKeyboardFocus().ok()?;
            focused.as_bool().then_some(())
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), CAPTURE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_key_comes_up_where_it_went_down() -> Result<()> {
    const RELEASES: &str = r#"component App:
  state log = ""
  state name = ""
  action down(k: string, e: KeyboardEvent):
    log = `${log}${k} `
  action up(k: string, e: KeyboardEvent):
    log = `${log}${k}:${name} `
  action rename(v: string):
    name = v
  view:
    column keydown=down keyup=up align-items="start":
      column keycapture=down:
        input value=name input=rename aria-label="Name"
      text `Heard ${log}.`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const A: (usize, isize) = (0x41, 0x1e);
        const B: (usize, isize) = (0x42, 0x30);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Heard .");
        key(window.hwnd, A)?;
        window.shows("Heard a a: .");
        // The window loses activation while this key is down.
        let down = 1 | B.1 << 16;
        PostMessageW(Some(window.hwnd), WM_KEYDOWN, WPARAM(B.0), LPARAM(down))?;
        PostMessageW(Some(window.hwnd), WM_ACTIVATE, WPARAM(0), LPARAM(0))?;
        let up = LPARAM(down | 3 << 30);
        PostMessageW(Some(window.hwnd), WM_KEYUP, WPARAM(B.0), up)?;
        window.shows("Heard a a: b .");

        until("the field", || window.find("Name")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        // The release waits until the field has the letter.
        key(editor, A)?;
        window.shows("Heard a a: b a a a:a .");
        window.close()
    }
    packaged(
        env!("CARGO_BIN_EXE_exact-windows-standard"),
        RELEASES,
        check,
    )
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_tab_comes_up_in_the_field_that_it_leaves() -> Result<()> {
    const FIELD: &str = r#"component App:
  state log = ""
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at}:${k}${e.repeat ? "+repeat" : ""}@${e.target} `
  view:
    column keydown=hear("down") keyup=hear("up") align-items="start":
      input id="name" aria-label="Name"
      input id="city" aria-label="City"
      button "Next" id="next"
      text `Heard ${log}.`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const TAB: (usize, isize) = (0x09, 0x0f);
        const ESCAPE: (usize, isize) = (0x1b, 0x01);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Heard .");
        until("the field", || window.find("Name")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        key(editor, ESCAPE)?;
        let escape = "Heard down:Escape@name up:Escape@name";
        window.shows(&format!("{escape} ."));
        let down = 1 | TAB.1 << 16;
        PostMessageW(Some(editor), WM_KEYDOWN, WPARAM(TAB.0), LPARAM(down))?;
        window.shows(&format!("{escape} down:Tab@name ."));
        // The key is held, and now the second field has the focus.
        let editor = until("the editor of the second field", || {
            let focused = window.find("City")?.CurrentHasKeyboardFocus().ok()?;
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            (focused.as_bool() && IsWindowVisible(child).as_bool()).then_some(child)
        });
        PostMessageW(
            Some(editor),
            WM_KEYDOWN,
            WPARAM(TAB.0),
            LPARAM(down | 1 << 30),
        )?;
        let held = "down:Tab@name up:Tab@name down:Tab+repeat@city";
        window.shows(&format!("{escape} {held} ."));
        let up = LPARAM(down | 3 << 30);
        PostMessageW(Some(window.hwnd), WM_KEYUP, WPARAM(TAB.0), up)?;
        window.shows(&format!("{escape} {held} up:Tab@city ."));
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), FIELD, check)
}

/// The editor of a field and its text service get the modifier too.
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn a_modifier_alone_reaches_the_page_and_a_field() -> Result<()> {
    const MODIFIERS: &str = r#"component App:
  state log = ""
  action hear(at: string, k: string, e: KeyboardEvent):
    log = `${log}${at}:${k}@${e.target} `
  view:
    column keydown=hear("down") keyup=hear("up") align-items="start":
      input id="name" aria-label="Name"
      input id="secret" type="password" aria-label="Secret"
      text `Heard ${log}.`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const SHIFT: (usize, isize) = (0x10, 0x2a);
        const CONTROL: (usize, isize) = (0x11, 0x1d);
        const ESCAPE: (usize, isize) = (0x1b, 0x01);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Heard .");
        key(window.hwnd, SHIFT)?;
        let page = "Heard down:Shift@ up:Shift@";
        window.shows(&format!("{page} ."));
        let editor = |name: &str| -> Result<HWND> {
            until("the field", || window.find(name)).SetFocus()?;
            Ok(until("the editor", || {
                let focused = window.find(name)?.CurrentHasKeyboardFocus().ok()?;
                let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
                (focused.as_bool() && IsWindowVisible(child).as_bool()).then_some(child)
            }))
        };
        key(editor("Name")?, CONTROL)?;
        let field = "down:Control@name up:Control@name";
        window.shows(&format!("{page} {field} ."));
        // A password field tells the page of no modifier. Escape shows that the others are done.
        let secret = editor("Secret")?;
        key(secret, SHIFT)?;
        key(secret, ESCAPE)?;
        let escape = "down:Escape@secret up:Escape@secret";
        window.shows(&format!("{page} {field} {escape} ."));
        window.close()
    }
    packaged(
        env!("CARGO_BIN_EXE_exact-windows-standard"),
        MODIFIERS,
        check,
    )
}

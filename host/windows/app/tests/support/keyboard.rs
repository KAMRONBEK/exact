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

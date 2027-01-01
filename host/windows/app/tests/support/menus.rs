//! The menu of a button in the page of the packaged program.
use super::*;

/// The menu that the app's own thread shows. Windows names no other window here.
unsafe fn open(window: &Window) -> Option<HWND> {
    menus(window).into_iter().next()
}

unsafe fn menus(window: &Window) -> Vec<HWND> {
    unsafe extern "system" fn keep(next: HWND, into: LPARAM) -> windows_core::BOOL {
        let mut class = [0; 16];
        let length = GetClassNameW(next, &mut class) as usize;
        let menu = String::from_utf16_lossy(&class[..length]) == "#32768";
        if menu && IsWindowVisible(next).as_bool() {
            (*(into.0 as *mut Vec<HWND>)).push(next);
        }
        true.into()
    }
    let mut process = 0;
    let thread = GetWindowThreadProcessId(window.hwnd, Some(&mut process));
    // Zero would ask about every thread of the desktop.
    assert!(thread != 0 && process == GetProcessId(*window.process.0));
    let mut menu = Vec::new();
    let _ = EnumThreadWindows(thread, Some(keep), LPARAM((&raw mut menu) as isize));
    menu
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_button_opens_a_menu_that_acts_once_and_returns_the_focus() -> Result<()> {
    const PAGE: &str = r##"component App:
  state result = "ready"
  state saves = 0
  state presses = 0
  action save:
    saves = saves + 1
    result = "saved"
  action count:
    presses = presses + 1
  view:
    column gap=12 padding=20 align-items="start":
      row anchor-name="--field" gap=8 width=300 height=60:
        text "Report.pdf"
        button "Actions" press=count popovertarget="actions"
      column id="actions" popover="auto" role="menu" position-anchor="--field":
        button "Save" press=save popovertarget="actions" popovertargetaction="hide"
        hr
        button "Pin" disabled=true aria-checked=true
      text `${result} ${saves} ${presses}`
"##;
    const TAB: (usize, isize) = (0x09, 0x0f);
    const DOWN: (usize, isize) = (0x28, 0x50);
    const ENTER: (usize, isize) = (0x0d, 0x1c);
    const ESCAPE: (usize, isize) = (0x1b, 0x01);
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let app = window.hwnd;
        let button = until("Actions", || window.find("Actions"));
        let fold: IUIAutomationExpandCollapsePattern =
            window.pattern("Actions", UIA_ExpandCollapsePatternId);
        let folded = |state| {
            until("the button's state", || {
                (fold.CurrentExpandCollapseState().ok()? == state).then_some(())
            })
        };
        let gone = || until("no menu", || open(&window).is_none().then_some(()));
        let focused = || {
            until("the focus on the button", || {
                (keyboard(&window).is_some() && button.CurrentHasKeyboardFocus().ok()?.as_bool())
                    .then_some(())
            })
        };
        folded(ExpandCollapseState_Collapsed);
        key(app, TAB)?;
        focused();

        // Escape runs nothing.
        key(app, ENTER)?;
        let menu = until("the menu", || open(&window));
        folded(ExpandCollapseState_Expanded);
        assert_eq!(taskbar::rows(menu), ["Save", "", "* Pin off"]);
        let mut place = RECT::default();
        GetWindowRect(menu, &mut place)?;
        let shown = area(&window, "Actions");
        // The named box is 60 high and holds the button at its top.
        assert!(place.top >= shown.bottom, "{place:?} {shown:?}");
        assert!(place.left < shown.left, "{place:?} {shown:?}");
        key(menu, ESCAPE)?;
        gone();
        folded(ExpandCollapseState_Collapsed);
        focused();
        window.shows("ready 0 1");

        // Save runs its action once.
        key(app, ENTER)?;
        let menu = until("the menu", || open(&window));
        key(menu, DOWN)?;
        key(menu, ENTER)?;
        gone();
        window.shows("saved 1 2");
        focused();

        // A reader opens and closes the menu.
        fold.Expand()?;
        until("the menu", || open(&window));
        folded(ExpandCollapseState_Expanded);
        fold.Collapse()?;
        gone();
        focused();
        // To collapse the menu is not a press of the button.
        window.shows("saved 1 3");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn a_submenu_opens_by_right_and_enter_and_closes_by_left() -> Result<()> {
    const PAGE: &str = r#"component App:
  state count = 0
  action save:
    count = count + 1
  view:
    column:
      button "File" popovertarget="file"
      column id="file" popover="auto" role="menu":
        button "More" popovertarget="more"
        column id="more" popover="auto" role="menu":
          button "Save" press=save
      text `Saved ${count}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let button = until("File", || window.find("File"));
        button.SetFocus()?;
        until("File has focus", || {
            button
                .CurrentHasKeyboardFocus()
                .ok()?
                .as_bool()
                .then_some(())
        });
        let enter = (0x0d, 0x1c);
        key(window.hwnd, enter)?;
        let parent = until("File menu", || open(&window));
        key(parent, (0x28, 0x50))?;
        let child = || {
            until("Save submenu", || {
                menus(&window)
                    .into_iter()
                    .find(|&m| m != parent && taskbar::rows(m) == ["Save"])
            })
        };
        key(parent, (0x27, 0x4d))?;
        key(child(), (0x25, 0x4b))?;
        until("File menu alone", || {
            (menus(&window) == [parent]).then_some(())
        });
        key(parent, enter)?;
        key(child(), enter)?;
        window.shows("Saved 1");
        until("the focus on File", || {
            button
                .CurrentHasKeyboardFocus()
                .ok()?
                .as_bool()
                .then_some(())
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn a_panel_field_takes_text_and_escape_returns_to_the_button() -> Result<()> {
    const PAGE: &str = r#"component App:
  state note = ""
  view:
    column padding=12:
      button "Filter" popovertarget="filter"
      column id="filter" popover="auto" width=220 padding=12:
        input bind=note aria-label="Note"
      text `Filter by ${note}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let button = until("Filter", || window.find("Filter"));
        window.press("Filter")?;
        let editor = textarea::focus(&window)?;
        PostMessageW(Some(editor), WM_CHAR, WPARAM(b'x' as usize), LPARAM(1))?;
        window.shows("Filter by x");
        key(editor, (0x1b, 0x01))?;
        until("the panel closed", || {
            (window.find("Note").is_none() && button.CurrentHasKeyboardFocus().ok()?.as_bool())
                .then_some(())
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

/// Windows makes `WM_CONTEXTMENU` from the right button, the Menu key and Shift+F10.
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_secondary_click_opens_the_named_menu_at_the_pointer() -> Result<()> {
    const PAGE: &str = r#"component App:
  state saves = 0
  state asks = 0
  action save:
    saves = saves + 1
  action ask:
    asks = asks + 1
  view:
    column padding=20 align-items="start":
      button "Report" press=ask contextmenu=ask contextPopover="actions" width=200 height=60
      column id="actions" popover="auto" role="menu":
        button "Save" press=save
      text `${asks} ${saves}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let app = window.hwnd;
        let button = until("Report", || window.find("Report"));
        button.SetFocus()?;
        until("Report has focus", || {
            let focus = button.CurrentHasKeyboardFocus().ok()?;
            focus.as_bool().then_some(())
        });
        let ask = |at: isize| {
            PostMessageW(
                Some(app),
                WM_CONTEXTMENU,
                WPARAM(app.0 as usize),
                LPARAM(at),
            )
        };
        let gone = || until("no menu", || open(&window).is_none().then_some(()));
        let corner = |menu| {
            let mut place = RECT::default();
            GetWindowRect(menu, &mut place).map(|()| (place.left, place.top))
        };
        let shown = area(&window, "Report");

        // The menu stands at the pointer, and Escape runs nothing.
        let (x, y) = (shown.left + 40, shown.top + 10);
        ask((y as isize) << 16 | (x as isize & 0xffff))?;
        let menu = until("the menu at the pointer", || open(&window));
        assert_eq!(taskbar::rows(menu), ["Save"]);
        let (left, top) = corner(menu)?;
        assert!(
            (left - x).abs() < 20 && (top - y).abs() < 20,
            "{left} {top}"
        );
        key(menu, (0x1b, 0x01))?;
        gone();
        window.shows("1 0");

        // A key opens it below the button, and the arrow and Enter choose its row.
        ask(-1)?;
        let menu = until("the menu of a key", || open(&window));
        assert!(corner(menu)?.1 >= shown.bottom - 4);
        key(menu, (0x28, 0x50))?;
        key(menu, (0x0d, 0x1c))?;
        gone();
        window.shows("2 1");
        assert!(button.CurrentHasKeyboardFocus()?.as_bool());
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn show_keeps_the_same_system_menu_open() -> Result<()> {
    const PAGE: &str = r#"component App:
  state presses = 0
  action count:
    presses = presses + 1
  view:
    column padding=20:
      row:
        button "Actions" popovertarget="actions" popovertargetaction="toggle"
        button "Show" press=count popovertarget="actions" popovertargetaction="show"
      column id="actions" popover="auto" role="menu":
        button "Save"
      text `Presses ${presses}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let bounds = area(&window, "Show");
        let mut point = POINT {
            x: bounds.left + 4,
            y: bounds.top + 4,
        };
        windows::Win32::Graphics::Gdi::ScreenToClient(window.hwnd, &mut point).ok()?;
        window.press("Actions")?;
        let menu = until("the menu", || open(&window));
        let at = LPARAM((point.y as isize) << 16 | (point.x as isize & 0xffff));
        // Drag away, then click twice. Only the releases on Show count.
        PostMessageW(Some(window.hwnd), WM_LBUTTONDOWN, WPARAM(1), at)?;
        PostMessageW(Some(window.hwnd), WM_LBUTTONUP, WPARAM(0), LPARAM(0))?;
        for (down, count) in [(WM_LBUTTONDOWN, 1), (WM_LBUTTONDBLCLK, 2)] {
            PostMessageW(Some(window.hwnd), down, WPARAM(1), at)?;
            PostMessageW(Some(window.hwnd), WM_LBUTTONUP, WPARAM(0), at)?;
            window.shows(&format!("Presses {count}"));
            assert_eq!(open(&window), Some(menu));
        }
        key(menu, (0x1b, 0x01))?;
        until("no menu", || open(&window).is_none().then_some(()));
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

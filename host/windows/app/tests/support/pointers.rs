//! Mouse messages to the window of the packaged program (LLP 1271.005 D12).
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetKeyboardState, VK_LBUTTON};

const PAGE: &str = r##"component App:
  state held = false
  state left = 0
  state top = 0
  state right = 0
  state bottom = 0
  state picked = "nothing"
  state ends = 0
  state presses = 0
  action start(e: PointerEvent):
    held = true
    left = e.offsetX
    top = e.offsetY
    right = e.offsetX
    bottom = e.offsetY
  action pull(e: PointerEvent):
    if held:
      right = e.offsetX
      bottom = e.offsetY
  action finish(e: PointerEvent):
    held = false
    picked = `${left},${top} to ${e.offsetX},${e.offsetY}`
    ends = ends + 1
  action go:
    presses = presses + 1
  view:
    column align-items="start":
      button press=go pointerdown=start pointermove=pull pointerup=finish aria-label="Area" position="relative" width=300 height=200:
        if held:
          box position="absolute" left=left top=top width=(right - left) height=(bottom - top) background-color="#3366ff"
      text `Picked ${picked}`
      text `Ends ${ends}, presses ${presses}`
"##;

/// Post a mouse message at a place in the area, in layout units.
unsafe fn mouse(window: &Window, message: u32, buttons: usize, x: i32, y: i32) -> Result<()> {
    let area = area(window, "Area");
    let mut origin = POINT::default();
    let _ = windows::Win32::Graphics::Gdi::ClientToScreen(window.hwnd, &mut origin);
    let dpi = GetDpiForWindow(window.hwnd) as i32;
    let at = |n: i32, edge: i32| (edge + n * dpi / 96) as u16 as isize;
    let point = at(y, area.top - origin.y) << 16 | at(x, area.left - origin.x);
    PostMessageW(Some(window.hwnd), message, WPARAM(buttons), LPARAM(point))
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_drag_selects_an_area_and_a_lost_mouse_ends_it_once() -> Result<()> {
    const HELD: usize = 1;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Ends 0, presses 0");
        // Every message is in the queue before the app reads the first moves.
        mouse(&window, WM_MOUSEMOVE, 0, 8, 8)?;
        mouse(&window, WM_LBUTTONDOWN, HELD, 16, 24)?;
        for step in 1..=20 {
            mouse(&window, WM_MOUSEMOVE, HELD, 16 + 8 * step, 24 + 4 * step)?;
        }
        // The release is outside the area.
        mouse(&window, WM_LBUTTONUP, 0, 400, 240)?;
        window.shows("Picked 16,24 to 400,240");
        window.shows("Ends 1, presses 0");

        mouse(&window, WM_LBUTTONDOWN, HELD, 16, 24)?;
        mouse(&window, WM_MOUSEMOVE, HELD, 80, 80)?;
        PostMessageW(Some(window.hwnd), WM_CANCELMODE, WPARAM(0), LPARAM(0))?;
        mouse(&window, WM_LBUTTONUP, 0, 96, 96)?;
        window.shows("Picked 16,24 to 80,80");
        window.shows("Ends 2, presses 0");

        mouse(&window, WM_LBUTTONDOWN, HELD, 40, 40)?;
        mouse(&window, WM_LBUTTONUP, 0, 40, 40)?;
        window.shows("Ends 3, presses 1");

        // A drag that returns is not a click, however many of its moves the app reads as one.
        mouse(&window, WM_LBUTTONDOWN, HELD, 40, 40)?;
        mouse(&window, WM_MOUSEMOVE, HELD, 80, 40)?;
        mouse(&window, WM_MOUSEMOVE, HELD, 40, 40)?;
        mouse(&window, WM_LBUTTONUP, 0, 40, 40)?;
        window.shows("Ends 4, presses 1");

        // No move came between this press and its distant release.
        mouse(&window, WM_LBUTTONDOWN, HELD, 40, 40)?;
        mouse(&window, WM_LBUTTONUP, 0, 80, 40)?;
        window.shows("Ends 5, presses 1");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

const DIVIDER: &str = r##"component App:
  state wide = 100
  state from = 100
  state drops = 0
  state undone = 0
  state quick = "still"
  action pull(dx: number, dy: number):
    wide = wide + dx
  action settle(vx: number, vy: number):
    from = wide
    drops = drops + 1
    quick = vx == 0 ? "still" : "quick"
  action undo:
    wide = from
    undone = undone + 1
  view:
    column align-items="start":
      box role="img" aria-label="Area" width=1 height=1
      row width=400 height=160:
        column width=wide flex-shrink=0:
          text "Files"
        column width=12 height=160 cursor="ew-resize" background-color="#3366ff" pan=pull panrelease=settle pancancel=undo
      text `Wide ${wide}`
      text `Drops ${drops}, undone ${undone}, ${quick}`
"##;

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_divider_follows_the_mouse_until_escape_or_a_lost_mouse() -> Result<()> {
    const HELD: usize = 1;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Drops 0, undone 0, still");
        // The app can read these moves as one. Their distances still add up.
        mouse(&window, WM_LBUTTONDOWN, HELD, 104, 80)?;
        for step in 1..=20 {
            mouse(&window, WM_MOUSEMOVE, HELD, 104 + 4 * step, 80)?;
        }
        window.shows("Wide 180");
        // Outside the window, and back to rest there.
        mouse(&window, WM_MOUSEMOVE, HELD, -40, 80)?;
        window.shows("Wide -44");
        mouse(&window, WM_MOUSEMOVE, HELD, 154, 80)?;
        window.shows("Wide 150");
        let wait = |time| std::thread::sleep(std::time::Duration::from_millis(time));
        // A pointer that rests for a tenth of a second has no speed.
        wait(150);
        mouse(&window, WM_LBUTTONUP, 0, 154, 80)?;
        window.shows("Drops 1, undone 0, still");

        mouse(&window, WM_LBUTTONDOWN, HELD, 154, 80)?;
        mouse(&window, WM_MOUSEMOVE, HELD, 174, 80)?;
        window.shows("Wide 170");
        PostMessageW(Some(window.hwnd), WM_KEYDOWN, WPARAM(0x1B), LPARAM(1))?;
        window.shows("Drops 1, undone 1, still");
        window.shows("Wide 150");
        mouse(&window, WM_LBUTTONUP, 0, 184, 80)?;

        mouse(&window, WM_LBUTTONDOWN, HELD, 154, 80)?;
        mouse(&window, WM_MOUSEMOVE, HELD, 174, 80)?;
        PostMessageW(Some(window.hwnd), WM_CANCELMODE, WPARAM(0), LPARAM(0))?;
        window.shows("Drops 1, undone 2, still");
        window.shows("Wide 150");

        mouse(&window, WM_LBUTTONDOWN, HELD, 154, 80)?;
        for step in 1..=5 {
            wait(15);
            mouse(&window, WM_MOUSEMOVE, HELD, 154 + 10 * step, 80)?;
        }
        mouse(&window, WM_LBUTTONUP, 0, 204, 80)?;
        window.shows("Drops 2, undone 2, quick");
        window.shows("Wide 200");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), DIVIDER, check)
}

const FIELDS: &str = r##"component App:
  state downs = 0
  state moved = false
  state ends = 0
  state lost = 0
  state name = "Written words"
  state secret = "hidden"
  action down:
    downs = downs + 1
  action move(e: PointerEvent):
    if e.buttons == 1:
      moved = true
  action up:
    ends = ends + 1
  action cancel:
    lost = lost + 1
  view:
    column align-items="start" pointerdown=down pointermove=move pointerup=up pointercancel=cancel width=300 height=200:
      box role="img" aria-label="Area" width=1 height=1
      input aria-label="Name" bind=name width=200 height=40
      input type="password" aria-label="Secret" bind=secret width=200 height=40
      button "Ask" id="ask" pointerdown=focus("code") pointerup=up pointercancel=cancel width=100 height=40
      input id="code" aria-label="Code" value="" width=200 height=40
      text `Downs ${downs}, ${moved}, ends ${ends}, lost ${lost}`
      text `Secret of ${secret.length}`
"##;

/// The app and this test share their input state, in which the main button of the mouse is down.
struct Held(u32);

impl Held {
    unsafe fn new(window: &Window) -> Result<Self> {
        let app = GetWindowThreadProcessId(window.hwnd, None);
        AttachThreadInput(GetCurrentThreadId(), app, true).ok()?;
        let held = Self(app);
        let mut state = [0; 256];
        state[usize::from(VK_LBUTTON.0)] = 0x80;
        SetKeyboardState(&state)?;
        Ok(held)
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

/// Post a mouse message, at a place in layout units from the corner of the page, to the window that
/// has it in `to`.
unsafe fn sent(
    window: &Window,
    to: HWND,
    message: u32,
    buttons: usize,
    (x, y): (i32, i32),
) -> Result<()> {
    let dpi = GetDpiForWindow(window.hwnd) as i32;
    let mut at = [POINT {
        x: x * dpi / 96,
        y: y * dpi / 96,
    }];
    windows::Win32::Graphics::Gdi::MapWindowPoints(Some(window.hwnd), Some(to), &mut at);
    let point = (at[0].y as u16 as isize) << 16 | at[0].x as u16 as isize;
    PostMessageW(Some(to), message, WPARAM(buttons), LPARAM(point))
}

/// Windows gives the press of a field to its editor, and to the page first if the field does not
/// have the focus yet.
#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_container_hears_one_end_of_each_press_in_a_field() -> Result<()> {
    const HELD: usize = 1;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = Window::open_dev(desktop, program)?;
        window.shows("Downs 0, false, ends 0, lost 0");
        let page = window.hwnd;
        // The window that holds the mouse gets the rest of a press, wherever the mouse is.
        let holder = |what: &str, editor: bool| {
            until(what, || {
                let to = thread_input(&window)?.hwndCapture;
                (!to.is_invalid() && (to != page) == editor).then_some(to)
            })
        };
        let free = || {
            until("the mouse to be free", || {
                let to = thread_input(&window)?.hwndCapture;
                to.is_invalid().then_some(())
            })
        };

        // The press gives the field the focus, and goes on in its new editor.
        let held = Held::new(&window)?;
        sent(&window, page, WM_LBUTTONDOWN, HELD, (20, 20))?;
        let editor = holder("the editor to take the mouse", true);
        window.shows("Downs 1, false, ends 0, lost 0");
        sent(&window, editor, WM_MOUSEMOVE, HELD, (120, 20))?;
        window.shows("Downs 1, true, ends 0, lost 0");
        drop(held);
        sent(&window, editor, WM_LBUTTONUP, 0, (600, 400))?;
        window.shows("Downs 1, true, ends 1, lost 0");
        free();

        // The field has the focus and hears the press alone.
        let held = Held::new(&window)?;
        sent(&window, editor, WM_LBUTTONDOWN, HELD, (20, 20))?;
        window.shows("Downs 2, true, ends 1, lost 0");
        PostMessageW(Some(editor), WM_CANCELMODE, WPARAM(0), LPARAM(0))?;
        window.shows("Downs 2, true, ends 1, lost 1");
        drop(held);
        free();

        // The second press in a password selects all of it, and ends outside the window.
        let held = Held::new(&window)?;
        sent(&window, page, WM_LBUTTONDOWN, HELD, (20, 60))?;
        let secret = holder("the password to take the mouse", true);
        drop(held);
        sent(&window, secret, WM_LBUTTONUP, 0, (20, 60))?;
        window.shows("Downs 3, true, ends 2, lost 1");
        free();
        let held = Held::new(&window)?;
        sent(&window, secret, WM_LBUTTONDBLCLK, HELD, (20, 60))?;
        window.shows("Downs 4, true, ends 2, lost 1");
        let to = holder("the password to keep the mouse", true);
        sent(&window, to, WM_MOUSEMOVE, HELD, (600, 400))?;
        drop(held);
        sent(&window, to, WM_LBUTTONUP, 0, (600, 400))?;
        window.shows("Downs 4, true, ends 3, lost 1");
        free();
        // The move left all of it selected.
        PostMessageW(Some(secret), WM_CHAR, WPARAM(b'a'.into()), LPARAM(1))?;
        window.shows("Secret of 1");

        // A button that moves the focus to a field keeps its own press.
        let held = Held::new(&window)?;
        sent(&window, page, WM_LBUTTONDOWN, HELD, (20, 100))?;
        until("the field to take the focus", || {
            let focus = thread_input(&window)?.hwndFocus;
            (focus != page && focus != secret).then_some(())
        });
        let to = holder("the page to keep the mouse", false);
        drop(held);
        sent(&window, to, WM_LBUTTONUP, 0, (20, 100))?;
        window.shows("Downs 4, true, ends 4, lost 1");
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), FIELDS, check)
}

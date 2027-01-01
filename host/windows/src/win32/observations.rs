//! Only the test program publishes the window and its painted targets.
use crate::authored::{refusal, Native};
use display::{frame::Grid, Rect};
use exact_scene::Kind;
use std::{fs, path::PathBuf};

/// Asks for a still window. `wparam` numbers the request.
pub(super) const HOLD: u32 = super::WM_APP + 0x700;
pub(super) const KEYBOARD: u32 = super::WM_APP + 0x701;

pub(super) type Delivery = Result<usize, serde_json::Value>;

pub(crate) enum Request {
    Hold(usize),
    Delivered,
    Refused(u32, Native, &'static str),
    #[cfg(feature = "surfaces")]
    Commit(u32, Native, String),
}

impl Request {
    pub(super) fn deliver(
        self,
        display: &crate::Display<impl crate::Sources>,
        count: usize,
    ) -> Delivery {
        let (node, native, reason) = match self {
            Self::Delivered => return Ok(count + 1),
            Self::Hold(_) => unreachable!("picture requests carry no input"),
            Self::Refused(node, native, reason) => (node, native, reason),
            #[cfg(feature = "surfaces")]
            Self::Commit(node, native, text) => {
                match display.view.surfaces.commit(&display.host, node, text) {
                    Ok(()) => return Ok(count + 1),
                    Err(why) => (node, native, why),
                }
            }
        };
        Err(refusal(display, Some(node), native, reason))
    }
}

pub(super) fn native(handle: usize) -> Native {
    use super::{GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO, GUI_INMENUMODE, HWND};
    use std::{mem::size_of, ptr::null_mut};
    let hwnd = handle as HWND;
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Query the test window's own thread, never the foreground desktop.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, null_mut()) };
    if thread == 0 || unsafe { GetGUIThreadInfo(thread, &mut info) } == 0 {
        return Native {
            keyboard: "unknown",
            ..Default::default()
        };
    }
    Native {
        active: Some(info.hwndActive == hwnd),
        keyboard: if info.hwndFocus == hwnd {
            "the app window"
        } else if info.hwndFocus.is_null() {
            "none"
        } else {
            "another window"
        },
        menu: info.flags & GUI_INMENUMODE != 0,
        captured: !info.hwndCapture.is_null(),
        ..Default::default()
    }
}

/// Only the case's window thread changes its keyboard state. A positive virtual key
/// presses it and a negative one releases it. Zero delivers the case's text.
pub(super) unsafe fn keyboard(port: &super::Port, node: u32, code: isize) -> Request {
    use super::*;
    let hwnd = GetFocus();
    let mut facts = native(port.hwnd as usize);
    facts.active = Some(GetActiveWindow() == port.hwnd);
    facts.captured = !GetCapture().is_null();
    #[cfg(feature = "forms")]
    let editor = port.children.forms.as_ref();
    #[cfg(feature = "forms")]
    let field = editor.and_then(|e| e.test_field(node, hwnd, &mut facts));
    let refused = |reason| Request::Refused(node, facts, reason);
    if code == 0 {
        #[cfg(any(feature = "forms", feature = "surfaces"))]
        {
            let Some(bytes) = directory()
                .ok()
                .and_then(|dir| fs::read(dir.join("edit")).ok())
            else {
                return refused("The window could not read the edit file.");
            };
            let Ok((text, append)) = serde_json::from_slice::<(String, bool)>(&bytes) else {
                return refused("The edit file has an invalid format.");
            };
            #[cfg(feature = "forms")]
            if let Some((editor, field)) = editor.zip(field) {
                return match editor.type_text(port, node, field, text, append) {
                    Ok(()) => Request::Delivered,
                    Err(why) => refused(why),
                };
            }
            #[cfg(feature = "surfaces")]
            if !append {
                return Request::Commit(node, facts, text);
            }
        }
        return refused("No native editor was installed for the target.");
    }
    let down = code > 0;
    let vk = code.unsigned_abs();
    let mut state = [0u8; 256];
    if vk >= state.len() || GetKeyboardState(state.as_mut_ptr()) == 0 {
        return refused("Windows could not read the state of this key.");
    }
    if hwnd != port.hwnd && !facts.focused_editor.is_some_and(|n| !down || n == node) {
        return refused("The requested key has no matching window with keyboard focus.");
    }
    let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX);
    let (message, flags) = crate::authored::key_message(&mut state, vk as u16, down, scan);
    if SetKeyboardState(state.as_ptr()) == 0 {
        return refused("Windows could not update the state of this key.");
    }
    let msg = MSG {
        hwnd,
        message,
        wParam: vk,
        lParam: flags,
        ..Default::default()
    };
    #[cfg(feature = "fields")]
    let handled = match port.field_key(&msg) {
        Ok(handled) => handled,
        Err(_) => return refused("The native editor could not handle the key."),
    };
    #[cfg(not(feature = "fields"))]
    let handled = false;
    // The receipt also covers a key that first waits until the page has heard it.
    #[cfg(feature = "forms")]
    while handled && editor.is_some_and(|e| e.waits()) {
        let mut other = MSG::default();
        if port.next_message(&mut other) <= 0 {
            PostQuitMessage(other.wParam as i32);
            return refused("The window closed while processing the key.");
        }
        TranslateMessage(&other);
        DispatchMessageW(&other);
    }
    if !handled {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    // A field receives the translated character separately. Queue the receipt after its edit.
    let mut typed = MSG::default();
    let (first, last) = if message == WM_SYSKEYDOWN {
        (WM_SYSCHAR, WM_SYSDEADCHAR)
    } else {
        (WM_CHAR, WM_DEADCHAR)
    };
    while PeekMessageW(&mut typed, hwnd, first, last, PM_REMOVE) != 0 {
        if typed.message == WM_QUIT {
            PostQuitMessage(typed.wParam as i32);
            return refused("The window closed while processing the key.");
        }
        DispatchMessageW(&typed);
    }
    Request::Delivered
}

/// The uniform presenter has no window bitmap. Windows can clip an overlay's
/// bitmap to the real displays even when the test supplies a larger desktop.
fn picture(
    display: &crate::Display<impl crate::Sources>,
    frame: &crate::Frame,
    request: &[u8],
) -> Option<Vec<u8>> {
    let shown = display.view.shown;
    #[cfg(feature = "uniform")]
    if let Some(uniform) = display
        .view
        .labels
        .as_ref()
        .and_then(|l| l.uniform.as_ref())
    {
        let (width, rgba) = uniform.picture()?;
        return crate::authored::uniform_crop(request, shown, width, &rgba);
    }
    crate::authored::overlay_crop(request, shown, frame)
}

/// Tell the driver what the window shows. False means that a newer frame is due first.
pub(super) fn publish<C: crate::Sources>(
    display: &crate::Display<C>,
    window: usize,
    delivered: &Delivery,
    bitmap: bool,
    held: Option<usize>,
    changes: &[[u32; 3]],
) -> Result<bool, String> {
    let host = &display.host;
    let Some(frame) = host.presented().filter(|_| !host.stale()) else {
        return Ok(false);
    };
    let grid = Grid::new(host.size(), display.view.shown);
    let edges = |r: Rect| [r.x, r.y, r.x + r.w, r.y + r.h];
    let mut targets: Vec<serde_json::Value> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    let mut covers = Vec::new();
    let mut passwords = Vec::new();
    let mut unpainted = crate::authored::mounted(host);
    #[cfg(feature = "surfaces")]
    let drawing: Vec<_> = display.view.surfaces.drawing().collect();
    #[cfg(feature = "surfaces")]
    let (ended, canvases): (Vec<_>, _) = (
        display.view.surfaces.ended().collect(),
        display.view.surfaces.reports(),
    );
    #[cfg(not(feature = "surfaces"))]
    let (drawing, ended, canvases) = (Vec::<u32>::new(), Vec::<u32>::new(), serde_json::json!([]));
    for place in &frame.places {
        let shown = place.rect.intersect(place.clip);
        let bounds = grid.rect(shown);
        let meta = host.companion().nodes.get(&place.node).map(AsRef::as_ref);
        if let Some(id) = meta
            .filter(|m| !m.secure)
            .and_then(|m| m.test_id.as_deref())
        {
            crate::authored::fragment(
                &mut unpainted,
                id,
                !bounds.is_empty(),
                place.rect.is_empty() || !shown.is_empty(),
            );
        }
        if bounds.is_empty() {
            continue;
        }
        let secure = meta.is_some_and(|m| m.secure);
        let item = host.snapshot().item(place.node);
        let kind = item.and_then(|i| Kind::of(i.node.kind));
        let cover = if secure {
            Some("password")
        } else if kind == Some(Kind::WebView) {
            Some("document")
        } else if ended.contains(&place.node) {
            Some("ended")
        } else {
            drawing.contains(&place.node).then_some("drawing")
        };
        covers.extend(cover.map(|why| (why, edges(shown))));
        let Some(id) = meta.and_then(|m| m.test_id.as_deref()) else {
            continue;
        };
        if secure {
            passwords.push(id);
            continue;
        }
        // A wrapped link has one hit rectangle per fragment. Tap inside
        // the first visible one, since the union can include another link.
        if let Some(&at) = seen.get(&place.node) {
            let target: &mut serde_json::Value = &mut targets[at];
            let boxes = target["boxes"].as_array_mut().unwrap();
            boxes.push(serde_json::json!([edges(place.rect), edges(shown)]));
            continue;
        }
        let flags = item.map_or(0, |i| i.node.flags);
        let editable = crate::authored::editable(kind, flags, meta);
        seen.insert(place.node, targets.len());
        targets.push(serde_json::json!({
            "id": id,
            "node": place.node,
            "focused": host.focus() == Some(place.node),
            "disabled": crate::authored::disabled(host, place.node),
            "editable": editable,
            "canvas": kind == Some(Kind::Canvas),
            "point": [bounds.x + bounds.w / 2, bounds.y + bounds.h / 2],
            "text": crate::tree::visible_text(host, place.node),
            "boxes": [[edges(place.rect), edges(shown)]],
        }));
    }
    let dir = directory()?;
    if let Some(request) = held.filter(|_| !bitmap) {
        let crop = fs::read(dir.join(format!("hold-{request}"))).map_err(|e| e.to_string())?;
        let rgb = picture(display, &frame.frame, &crop).unwrap_or_default();
        fs::write(dir.join("picture"), rgb).map_err(|e| e.to_string())?;
    }
    // A change of focus alone can move an editor, so both counts tell a page from the next.
    let version = display
        .view
        .targets
        .version
        .load(std::sync::atomic::Ordering::Acquire);
    // SAFETY: Both queries borrow the window for the duration of this call.
    let (visible, minimized) = unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
        (
            IsWindowVisible(window as _) != 0,
            IsIconic(window as _) != 0,
        )
    };
    let shown = serde_json::json!({
        "page": crate::authored::page(host, display.view.shown, &covers, visible, minimized, changes),
        "window": window,
        "delivered": delivered.as_ref().ok(),
        "refusal": delivered.as_ref().err(),
        "state": crate::authored::state(host, native(window).active),
        "hold": HOLD,
        "keyboard": KEYBOARD,
        "held": held,
        "version": version + display.view.installs,
        "bitmap": bitmap,
        "scale": grid.scale(),
        "targets": targets,
        "unpainted": unpainted,
        "last_error": host.last_call_error(),
        "passwords": passwords,
        "covers": covers,
        "canvases": canvases,
    });
    let next = dir.join("next");
    fs::write(&next, shown.to_string())
        .and_then(|()| replace(|| fs::rename(&next, dir.join("shown"))))
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// Write this program's errors to a file of the case, since the driver starts it with no handles.
pub fn keep_errors() {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};
    let Ok(file) =
        directory().and_then(|dir| fs::File::create(dir.join("stderr")).map_err(|e| e.to_string()))
    else {
        return;
    };
    // SAFETY: The process owns the handle until it ends.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) };
}

fn directory() -> Result<PathBuf, String> {
    std::env::var_os("EXACT_TEST_DIRECTORY")
        .map(PathBuf::from)
        .ok_or_else(|| "missing test directory".into())
}

/// Present nothing while the driver reads the window. It removes the request's file when it is done.
pub(super) fn keep_still(held: Option<usize>) -> Result<(), String> {
    use std::time::{Duration, Instant};
    let Some(request) = held else {
        return Ok(());
    };
    let file = directory()?.join(format!("hold-{request}"));
    let deadline = Instant::now() + Duration::from_secs(15);
    while file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn replace(mut rename: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match rename() {
            // The reader may still hold the previous frame. If the case times
            // out, leave the window alive for the driver to close.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                if Instant::now() >= deadline {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            result => return result,
        }
    }
}

#[test]
fn a_reader_cannot_abort_the_presentation() {
    let mut errors = [5, 32, 33].into_iter();
    replace(|| match errors.next() {
        Some(code) => Err(std::io::Error::from_raw_os_error(code)),
        None => Ok(()),
    })
    .unwrap();
    assert!(replace(|| Err(std::io::ErrorKind::NotFound.into())).is_err());
}

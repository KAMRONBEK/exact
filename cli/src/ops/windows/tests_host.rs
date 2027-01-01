//! One child on an invisible desktop, with its own storage and presentation receipts.
use super::{
    receipt::{self, Crop, Frame, Hold, Region},
    *,
};
use exact_session::cli::{
    web_test::{Problem, Unpublished},
    Shot, WindowsEnded, WindowsInput, WindowsStart, WindowsTestHost,
};
use std::{
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Security::*,
    Storage::Xps::{PrintWindow, PW_CLIENTONLY},
    System::{StationsAndDesktops::*, SystemServices::SECURITY_MANDATORY_MEDIUM_RID, Threading::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub(in crate::ops) fn publish(root: &Path, dir: &Path) -> Result<WindowsStart, Unpublished> {
    platform()?;
    let package = compile_for(root, false, true)?;
    let (exe, _) = package.host(root, package.tool(false)?, false, dir, false)?;
    fs::write(dir.join(PACKAGE), package.bytes).map_err(|e| e.to_string())?;
    let calls = package.display_calls;
    Ok(Box::new(move |display| {
        let display = match display {
            Some((name, path)) if calls.contains(name) => Some(path),
            Some((name, _)) => return Err(format!("Cannot answer {name:?}. Use captureScreens from local/screen-capture in the app and name that call in the test.")),
            None => None,
        };
        Ok(Box::new(
            Window::open(&exe, display).map_err(|e| e.to_string())?,
        ))
    }))
}

/// Whether the Vulkan loader ignores a variable that names a driver. It does so in a process
/// whose integrity level is above medium, which this program and the app that it starts share.
fn ignores_driver_variables() -> bool {
    let named = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"];
    named.iter().any(|name| std::env::var_os(name).is_some()) && integrity() > MEDIUM
}

const MEDIUM: u32 = SECURITY_MANDATORY_MEDIUM_RID as u32;

fn integrity() -> u32 {
    let mut token = null_mut();
    // The label and its SID, which is at most SECURITY_MAX_SID_SIZE bytes.
    let mut label = [0u64; 16];
    let mut size = size_of_val(&label) as u32;
    // SAFETY: The buffer is aligned for the label, and the SID that it points to lies in it.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return MEDIUM;
        }
        let at = label.as_mut_ptr().cast();
        let read = GetTokenInformation(token, TokenIntegrityLevel, at, size, &mut size) != 0;
        CloseHandle(token);
        if !read {
            return MEDIUM;
        }
        let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(sid)).saturating_sub(1);
        *GetSidSubAuthority(sid, last)
    }
}

struct Window {
    desktop: HDESK,
    process: PROCESS_INFORMATION,
    data: tempfile::TempDir,
    delivered: usize,
    seen: Option<receipt::State>,
    /// The preceding step's frame before it sent input, so a resize during a drag survives.
    since: usize,
    /// A key can outlive the element that took its press.
    pressed: std::collections::BTreeMap<u16, (String, u32)>,
    /// How many times the driver asked for a still window.
    holds: usize,
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Only this case owns these handles, including on a failed launch.
        unsafe {
            if !self.process.hProcess.is_null() {
                TerminateProcess(self.process.hProcess, 0);
                WaitForSingleObject(self.process.hProcess, 5000);
                CloseHandle(self.process.hThread);
                CloseHandle(self.process.hProcess);
            }
            CloseDesktop(self.desktop);
        }
    }
}

/// The most that a step waits for the window.
const LIMIT: Duration = Duration::from_secs(15);

impl Window {
    fn open(exe: &Path, display: Option<&Path>) -> io::Result<Self> {
        let data = tempfile::tempdir()?;
        let mut vars: Vec<_> = std::env::vars_os().collect();
        receipt::stage_displays(display, data.path(), &mut vars)?;
        let mut name: Vec<_> = format!(
            "ExactTest-{}",
            data.path().file_name().unwrap().to_string_lossy()
        )
        .encode_utf16()
        .chain([0])
        .collect();
        let program: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
        for key in ["LOCALAPPDATA", "APPDATA", "EXACT_TEST_DIRECTORY"] {
            vars.retain(|(name, _)| !name.eq_ignore_ascii_case(key));
            vars.push((key.into(), data.path().as_os_str().to_owned()));
        }
        vars.sort_by_key(|(name, _)| name.to_ascii_uppercase());
        let mut environment = Vec::new();
        for (key, value) in vars {
            environment.extend(key.encode_wide());
            environment.push(b'=' as u16);
            environment.extend(value.encode_wide());
            environment.push(0);
        }
        environment.push(0);
        // SAFETY: The desktop name, executable and Unicode environment live through
        // CreateProcessW. The child inherits no handles or input desktop.
        unsafe {
            let access = DESKTOP_CREATEWINDOW
                | DESKTOP_CREATEMENU
                | DESKTOP_READOBJECTS
                | DESKTOP_WRITEOBJECTS;
            let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, access, null());
            if desktop.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut window = Self {
                desktop,
                process: Default::default(),
                data,
                delivered: 0,
                seen: None,
                since: 0,
                pressed: Default::default(),
                holds: 0,
            };
            let startup = STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                lpDesktop: name.as_mut_ptr(),
                ..Default::default()
            };
            if CreateProcessW(
                program.as_ptr(),
                null_mut(),
                null(),
                null(),
                0,
                CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                null(),
                &startup,
                &mut window.process,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(window)
        }
    }

    /// Count input transitions even when they change no pixels. `read` gives a reason
    /// for what the frame lacks, or none when it has only to wait.
    fn wait<T>(
        &mut self,
        read: impl Fn(&Frame) -> Result<T, Option<String>>,
    ) -> Result<T, Problem> {
        let deadline = Instant::now() + LIMIT;
        let path = self.data.path().join("shown");
        let mut mismatch = None;
        loop {
            // SAFETY: This process handle stays open for the case.
            if unsafe { WaitForSingleObject(self.process.hProcess, 0) } != WAIT_TIMEOUT {
                return Err(Problem::Incomplete(
                    "The Windows app exited before presentation.".into(),
                ));
            }
            match fs::read(&path) {
                Ok(bytes) => {
                    let mut frame: Frame =
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    frame.since = self.since;
                    let delivered = frame.delivery(self.seen.as_ref())?;
                    if delivered == self.delivered {
                        match read(&frame) {
                            Ok(value) => {
                                self.seen = frame.state;
                                return Ok(value);
                            }
                            Err(None) => (),
                            Err(Some(reason)) => {
                                if receipt::unchanged(&mut mismatch, reason, Instant::now()) {
                                    return Err(Problem::Failed(mismatch.unwrap().0));
                                }
                            }
                        }
                    }
                }
                Err(e) if receipt::retry(&e) => (),
                Err(e) => return Err(Problem::Incomplete(e.to_string())),
            }
            if Instant::now() >= deadline {
                return Err(match mismatch {
                    Some((reason, _)) => Problem::Failed(reason),
                    None => {
                        Problem::Incomplete("Windows did not present the requested frame.".into())
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Run `act` on the case's desktop, with the window of its app.
    fn on_desktop<T: Send + 'static>(
        &self,
        window: usize,
        act: impl FnOnce(HWND) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        // Window handles are local to a desktop. Attach only a new thread and
        // join it before this case can close the desktop or process handle.
        let desktop = self.desktop as usize;
        let process = self.process.hProcess as usize;
        let child = self.process.dwProcessId;
        let run = move || {
            // SAFETY: The desktop and process remain live through the join.
            // Check the window owner before each use on that desktop.
            unsafe {
                if SetThreadDesktop(desktop as HDESK) == 0 {
                    return Err(io::Error::last_os_error().to_string());
                }
                let hwnd = window as HWND;
                let mut pid = 0;
                if hwnd.is_null()
                    || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                    || pid != child
                    || WaitForSingleObject(process as HANDLE, 0) != WAIT_TIMEOUT
                {
                    return Err("The app no longer owns the presented window.".into());
                }
                act(hwnd)
            }
        };
        let ended = std::thread::spawn(run).join();
        ended.map_err(|_| "The thread on the test's desktop stopped.".to_string())?
    }

    fn post(&self, window: usize, message: u32, wparam: usize, at: isize) -> Result<(), String> {
        self.on_desktop(window, move |hwnd| {
            // SAFETY: `on_desktop` has checked the window. The message carries no pointers.
            match unsafe { PostMessageW(hwnd, message, wparam, at) } {
                0 => Err(io::Error::last_os_error().to_string()),
                _ => Ok(()),
            }
        })
    }

    fn transition(
        &mut self,
        window: usize,
        message: u32,
        w: usize,
        l: isize,
    ) -> Result<(), Problem> {
        self.post(window, message, w, l)?;
        self.delivered += 1;
        self.wait(|_| Ok(()))
    }

    /// Read the crop while the window presents nothing. None if the page changed meanwhile.
    fn still(&mut self, seen: &Frame, id: &str, rect: [u32; 4]) -> Result<Option<Shot>, Problem> {
        let request = self.holds;
        self.post(seen.window, seen.hold, request, 0)
            .map_err(Problem::Incomplete)?;
        let held = self.wait(|frame| {
            let answered = frame.held == Some(request);
            answered.then(|| frame.clone()).ok_or(None)
        })?;
        // A newer page can still have a field to move or remove.
        if held.version != seen.version {
            return Ok(None);
        }
        let Region::Ready(crop) = receipt::region(&held, id, rect)? else {
            return Ok(None);
        };
        let drawn = (!held.bitmap).then(|| self.data.path().join("picture"));
        self.on_desktop(held.window, move |hwnd| Ok(picture(hwnd, crop, drawn)))
            .unwrap_or_else(|why| Err(unread(&why)))
            .map(Some)
    }
}

fn unread(why: &str) -> Problem {
    Problem::Incomplete(format!("Windows gave no picture of the window: {why}"))
}

/// Copy a part of the client area as the window's own bitmap has it, with its child windows. `drawn` is the
/// file with what is under these, of a window whose bitmap lacks it.
fn picture(hwnd: HWND, crop: Crop, drawn: Option<PathBuf>) -> Result<Shot, Problem> {
    let failed = |what: &str| unread(&format!("{what}: {}", io::Error::last_os_error()));
    // SAFETY: `on_desktop` has checked the window and gives this thread to the copy alone. The
    // bitmap outlives the slice, and each object is freed once.
    unsafe {
        // Without this, Windows scales the picture for a program that does not know the density.
        if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
            return Err(failed("SetThreadDpiAwarenessContext"));
        }
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client) == 0 {
            return Err(failed("GetClientRect"));
        }
        let (width, height) = (client.right, client.bottom);
        if width <= 0 || height <= 0 {
            return Err(unread("The window is minimized."));
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let shot = if dc.is_null() || bitmap.is_null() {
            Err(failed("CreateDIBSection"))
        } else {
            let old = SelectObject(dc, bitmap);
            let (width, height) = (width as usize, height as usize);
            let shot = receipt::printed(|fill| {
                let rows = std::slice::from_raw_parts_mut(bits.cast::<u32>(), width * height);
                for range in receipt::crop_rows(rows.len(), width, crop)? {
                    rows[range].fill(fill);
                }
                if PrintWindow(hwnd, dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT) == 0
                    || GdiFlush() == 0
                {
                    return Err(failed("PrintWindow"));
                }
                let rows = std::slice::from_raw_parts_mut(bits.cast::<u32>(), width * height);
                if let Some(file) = &drawn {
                    let drawn = fs::read(file).map_err(|e| unread(&e.to_string()))?;
                    let children = Children::of(hwnd).map_err(|why| unread(&why))?;
                    receipt::under(rows, width, &drawn, |x, y| children.cover(x, y))
                        .map_err(|why| unread(&why))?;
                }
                receipt::cut(rows, width, crop)
            })
            .map(|rgb| Shot {
                width: crop.size.0,
                rgb,
            });
            SelectObject(dc, old);
            shot
        };
        DeleteObject(bitmap);
        DeleteDC(dc);
        shot
    }
}

/// The part of a client area that child windows show.
struct Children(HRGN);

impl Children {
    /// # Safety
    /// The window outlives the call.
    unsafe fn of(hwnd: HWND) -> Result<Self, String> {
        unsafe extern "system" fn add(child: HWND, all: LPARAM) -> windows_sys::core::BOOL {
            let all = all as HRGN;
            let mut edges = RECT::default();
            if IsWindowVisible(child) == 0 || GetWindowRect(child, &mut edges) == 0 {
                return 1;
            }
            let mut corner = POINT {
                x: edges.left,
                y: edges.top,
            };
            ScreenToClient(GetAncestor(child, GA_ROOT), &mut corner);
            let own = CreateRectRgn(0, 0, 0, 0);
            if GetWindowRgn(child, own) == RGN_ERROR {
                let (width, height) = (edges.right - edges.left, edges.bottom - edges.top);
                SetRectRgn(own, 0, 0, width, height);
            }
            OffsetRgn(own, corner.x, corner.y);
            CombineRgn(all, all, own, RGN_OR);
            DeleteObject(own);
            1
        }
        let all = CreateRectRgn(0, 0, 0, 0);
        if all.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        EnumChildWindows(hwnd, Some(add), all as LPARAM);
        Ok(Self(all))
    }

    fn cover(&self, x: usize, y: usize) -> bool {
        // SAFETY: The region is this value's own.
        unsafe { PtInRegion(self.0, x as i32, y as i32) != 0 }
    }
}

impl Drop for Children {
    fn drop(&mut self) {
        // SAFETY: As above.
        unsafe { DeleteObject(self.0) };
    }
}

impl WindowsTestHost for Window {
    fn end(&mut self, errors: Option<&Path>) -> WindowsEnded {
        let canvases =
            receipt::canvases(&self.data.path().join("shown"), ignores_driver_variables());
        // The app can still be writing, and a line that comes later is no part of this case.
        let from = self.data.path().join("stderr");
        let stderr = errors.is_some_and(|to| receipt::keep_errors(&from, to).unwrap_or(false));
        WindowsEnded { canvases, stderr }
    }

    fn input(&mut self, id: &str, input: WindowsInput<'_>) -> Result<(), Problem> {
        use receipt::Event;
        if let WindowsInput::Key {
            code,
            phase: Some("up"),
            ..
        } = input
        {
            if let Some(&(_, node)) = self.pressed.get(&code).filter(|(name, _)| name == id) {
                let (window, keyboard, count) =
                    self.wait(|frame| Ok((frame.window, frame.keyboard, frame.change_count())))?;
                self.since = count;
                self.transition(window, keyboard, node as usize, -(code as isize))?;
                self.pressed.remove(&code);
                return Ok(());
            }
        }
        let hold_key = matches!(
            input,
            WindowsInput::Key {
                phase: Some("down"),
                ..
            }
        );
        let read = |frame: &Frame, tapped| {
            let tap = receipt::ready(frame, id, &input, tapped)?;
            Ok((frame.clone(), tap))
        };
        let (mut frame, tap) = self.wait(|frame| read(frame, false))?;
        self.since = frame.change_count();
        if tap {
            self.input(id, WindowsInput::Tap)?;
            frame = self.wait(|frame| read(frame, true))?.0;
        }
        receipt::drive(&frame, id, input, |event| {
            let (message, w, l) = match event {
                Event::Down(at) => (WM_LBUTTONDOWN, 1, at),
                Event::Up(at) => (WM_LBUTTONUP, 0, at),
                Event::Move(at) => (WM_MOUSEMOVE, 1, at),
                Event::Edit(node, text, append) => {
                    let data = serde_json::to_vec(&(text, append)).map_err(|e| e.to_string())?;
                    fs::write(self.data.path().join("edit"), data).map_err(|e| e.to_string())?;
                    (frame.keyboard, node as usize, 0)
                }
                Event::Key(node, code) => {
                    if hold_key {
                        self.pressed.insert(code as u16, (id.into(), node));
                    } else if code < 0 {
                        self.pressed.remove(&(-code as u16));
                    }
                    (frame.keyboard, node as usize, code)
                }
            };
            self.transition(frame.window, message, w, l)
        })
    }

    fn expect(
        &mut self,
        id: &str,
        check: &dyn Fn(&str, bool, bool) -> Option<String>,
    ) -> Result<(), Problem> {
        self.since = self.wait(|frame| {
            let t = receipt::target(frame, id)?;
            match check(&t.text, t.focused, t.disabled) {
                None => Ok(frame.change_count()),
                why => Err(why),
            }
        })?;
        Ok(())
    }

    fn screenshot(&mut self, id: &str, rect: [u32; 4]) -> Result<Shot, Problem> {
        let deadline = Instant::now() + LIMIT;
        loop {
            // A region that has no picture is a verdict. One that is missing can still arrive.
            let seen = self.wait(|frame| match receipt::region(frame, id, rect) {
                Err(Problem::Failed(why)) => Err(Some(why)),
                _ => Ok(frame.clone()),
            })?;
            receipt::region(&seen, id, rect)?;
            self.holds += 1;
            let hold = Hold::new(self.data.path(), self.holds).map_err(|e| e.to_string())?;
            let shot = self.still(&seen, id, rect);
            hold.release().map_err(|e| e.to_string())?;
            if let Some(shot) = shot? {
                self.since = seen.change_count();
                return Ok(shot);
            }
            if Instant::now() >= deadline {
                return Err(Problem::Incomplete(
                    "The screenshot region kept changing for 15 seconds. Compare a region that comes to rest.".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

//! Places the app's window and holds the shape of its page.
use super::{hold_shape, shaped, SetAspectRatioOptions, SetBoundsOptions, WindowBounds};
use std::{
    array::from_fn,
    io::Error,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
    thread::{sleep, spawn, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::{Dwm::*, Gdi::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

const STEP: Duration = Duration::from_millis(16);
const MOVE: Duration = Duration::from_millis(200);
/// What a person needs of the title bar to drag the window: its buttons take 138 of the width.
const GRIP: [f64; 2] = [200., 32.];

/// An animated move, and what stops it.
#[derive(Default)]
pub struct Provider(Option<(JoinHandle<Result<bool, String>>, Arc<AtomicBool>)>);

impl Provider {
    pub fn get_window_bounds(&mut self, window: HWND) -> Result<WindowBounds, String> {
        let displays = unsafe { displays() }?;
        let frame = match unsafe { restored(window, &displays) } {
            Some(frame) => frame,
            None => unsafe { frames(window) }?.0,
        };
        let display = nearest(&displays, frame, |d| d.area);
        let [left, top, right, bottom] = display.units(frame);
        let free = display.units(display.work);
        Ok(WindowBounds {
            screen_x: left,
            screen_y: top,
            outer_width: right - left,
            outer_height: bottom - top,
            avail_left: free[0],
            avail_top: free[1],
            avail_width: free[2] - free[0],
            avail_height: free[3] - free[1],
        })
    }

    /// False if a newer call or the person's hand ends the move early.
    pub fn set_bounds(
        &mut self,
        window: HWND,
        cancelled: impl Fn() -> bool,
        args: SetBoundsOptions,
    ) -> Result<bool, String> {
        for (name, value) in [("width", args.width), ("height", args.height)] {
            if value <= 0. {
                return Err(format!("{name}: Give a size above 0."));
            }
        }
        // The newest call wins, from where the window is now.
        if let Some((thread, stop)) = self.0.take() {
            stop.store(true, Relaxed);
            let _ = thread.join();
        }
        if unsafe { taken(window) } {
            return Ok(false);
        }
        let [x, y] = [args.x, args.y].map(|n| n.clamp(-1e6, 1e6));
        // Windows widens a smaller window after it is placed.
        let least = unsafe { least(window) }?;
        let width = args.width.clamp(least[0], 1e6);
        let height = args.height.clamp(least[1], 1e6);
        let displays = unsafe { displays() }?;
        let to = placed(&displays, [x, y, x + width, y + height]);
        unsafe { normal(window) };
        if !args.animate || !unsafe { animates(window) } {
            return unsafe { settle(window, &displays, to) };
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (told, handle) = (stop.clone(), window as usize);
        let thread = spawn(move || unsafe { glide(handle as HWND, &displays, to, &told) });
        while !thread.is_finished() {
            // The page has left this call. The window still arrives, unless the next call moves it.
            if cancelled() {
                self.0 = Some((thread, stop));
                return Ok(false);
            }
            sleep(Duration::from_millis(2));
        }
        thread
            .join()
            .unwrap_or_else(|_| Err("The move ended.".into()))
    }

    /// Holds the width of the page at `ratio` times its height while a person resizes the window.
    /// 0 lets go. False if the display has no room for the shape.
    pub fn set_aspect_ratio(
        &mut self,
        window: HWND,
        args: SetAspectRatioOptions,
    ) -> Result<bool, String> {
        if args.ratio < 0. {
            return Err("ratio: Give the width divided by the height, or 0 to let go.".into());
        }
        if let Some((thread, _)) = self.0.take() {
            let _ = thread.join();
        }
        if unsafe { taken(window) } {
            return Ok(false);
        }
        if args.ratio == 0. {
            hold_shape(window, 0.);
            return Ok(true);
        }
        // Without room for the shape, a maximized window stays so.
        let Some(fits) = shaped(window, args.ratio) else {
            return Ok(false);
        };
        unsafe { normal(window) };
        let [width, height] = shaped(window, args.ratio).unwrap_or(fits);
        hold_shape(window, args.ratio);
        let displays = unsafe { displays() }?;
        let (seen, border) = unsafe { frames(window) }?;
        let display = nearest(&displays, seen, |d| d.area);
        let right = seen[0] + f64::from(width) + border[0] - border[2];
        let bottom = seen[1] + f64::from(height) + border[1] - border[3];
        let to = reachable(&displays, display, [seen[0], seen[1], right, bottom]);
        unsafe { settle(window, &displays, to) }
    }
}

/// Left, top, right and bottom: in pixels, or in the page's units of 96 to the inch.
type Edges = [f64; 4];

pub struct Display {
    pub area: Edges,
    /// The part that the taskbar leaves free.
    pub work: Edges,
    /// Pixels for each unit, never below 1.
    pub scale: f64,
}

impl Display {
    /// A display keeps its corner in both units, so no two of them share a position.
    pub fn units(&self, pixels: Edges) -> Edges {
        from_fn(|n| self.area[n % 2] + (pixels[n] - self.area[n % 2]) / self.scale)
    }

    fn pixels(&self, units: Edges) -> Edges {
        from_fn(|n| (self.area[n % 2] + (units[n] - self.area[n % 2]) * self.scale).round())
    }
}

/// The display that shows most of `frame`, else the one whose middle is nearest.
fn nearest(displays: &[Display], frame: Edges, area: fn(&Display) -> Edges) -> &Display {
    let rank = |display: &Display| {
        let area = area(display);
        let part = |n: usize| (frame[n + 2].min(area[n + 2]) - frame[n].max(area[n])).max(0.);
        let away = |n: usize| (frame[n] + frame[n + 2] - area[n] - area[n + 2]) / 2.;
        [part(0) * part(1), -away(0).hypot(away(1))]
    };
    let ranked = displays.iter().map(|display| (rank(display), display));
    let best = ranked.reduce(|a, b| if b.0 > a.0 { b } else { a });
    best.expect("a display").1
}

/// The pixels of the frame that a page asks for.
pub fn placed(displays: &[Display], asked: Edges) -> Edges {
    let display = nearest(displays, asked, |d| d.units(d.area));
    reachable(displays, display, display.pixels(asked))
}

/// `frame`, moved onto `display` if a person can reach the title bar on none. A page can ask for
/// any number, and nobody has to press anything first.
fn reachable(displays: &[Display], display: &Display, frame: Edges) -> Edges {
    let [left, top, ..] = frame;
    // Windows makes no window larger than all displays together.
    let [width, height] = from_fn(|n| {
        let far = displays
            .iter()
            .map(|d| d.area[n + 2])
            .fold(f64::MIN, f64::max);
        let near = displays.iter().map(|d| d.area[n]).fold(f64::MAX, f64::min);
        (frame[n + 2] - frame[n]).min(far - near)
    });
    let right = left + width;
    let grip = |d: &Display| [(GRIP[0] * d.scale).min(width), GRIP[1] * d.scale];
    let reaches = |d: &Display| {
        let ([across, down], work) = (grip(d), d.work);
        right.min(work[2]) - left.max(work[0]) >= across && top >= work[1] && top + down <= work[3]
    };
    if displays.iter().any(reaches) {
        return [left, top, right, top + height];
    }
    let ([across, down], work) = (grip(display), display.work);
    let left = left.min(work[2] - across).max(work[0] + across - width);
    let top = top.min(work[3] - down).max(work[1]);
    [left, top, left + width, top + height]
}

fn edges(r: RECT) -> Edges {
    [r.left, r.top, r.right, r.bottom].map(f64::from)
}

unsafe fn displays() -> Result<Vec<Display>, String> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut same) = (0, 0);
        if GetMonitorInfoW(monitor, &mut info) != 0
            && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) == 0
        {
            (*(list as *mut Vec<Display>)).push(Display {
                area: edges(info.rcMonitor),
                work: edges(info.rcWork),
                scale: f64::from(dpi) / 96.,
            });
        }
        1
    }
    let mut list = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(add), &raw mut list as LPARAM);
    match list.is_empty() {
        true => Err("No display is connected.".into()),
        false => Ok(list),
    }
}

/// Where a minimized window comes back.
unsafe fn restored(window: HWND, displays: &[Display]) -> Option<Edges> {
    let mut place = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let read = IsIconic(window) != 0 && GetWindowPlacement(window, &mut place) != 0;
    let frame = edges(place.rcNormalPosition);
    let display = nearest(displays, frame, |d| d.area);
    // Windows counts this frame from the work area.
    read.then(|| from_fn(|n| frame[n] + display.work[n % 2] - display.area[n % 2]))
}

unsafe fn rect(window: HWND) -> Result<RECT, String> {
    let mut rect = RECT::default();
    match GetWindowRect(window, &mut rect) {
        0 => Err(failed("GetWindowRect")),
        _ => Ok(rect),
    }
}

/// The frame that a person sees, and how far each edge of the window lies from it. Windows adds an
/// invisible border, where a person drags the edges.
unsafe fn frames(window: HWND) -> Result<(Edges, Edges), String> {
    let outer = rect(window)?;
    let mut seen = outer;
    let (bounds, size) = (DWMWA_EXTENDED_FRAME_BOUNDS as u32, size_of::<RECT>() as u32);
    // A hidden window has no such frame.
    if DwmGetWindowAttribute(window, bounds, (&raw mut seen).cast(), size) != 0 {
        seen = outer;
    }
    let (outer, seen) = (edges(outer), edges(seen));
    Ok((seen, from_fn(|n| outer[n] - seen[n])))
}

/// The smallest frame that a person can give the window, in units.
unsafe fn least(window: HWND) -> Result<[f64; 2], String> {
    let mut info = MINMAXINFO::default();
    SendMessageW(window, WM_GETMINMAXINFO, 0, &raw mut info as isize);
    let least = [info.ptMinTrackSize.x, info.ptMinTrackSize.y].map(f64::from);
    let (border, scale) = (frames(window)?.1, f64::from(GetDpiForWindow(window)) / 96.);
    Ok(from_fn(|n| (least[n] + border[n] - border[n + 2]) / scale))
}

/// An overlay, a minimized window and one in the person's hand stay as they are.
unsafe fn taken(window: HWND) -> bool {
    let mut thread = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    GetGUIThreadInfo(GetWindowThreadProcessId(window, null_mut()), &mut thread);
    GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_THICKFRAME == 0
        || IsIconic(window) != 0
        || IsZoomed(window) != 0 && IsWindowVisible(window) == 0
        || thread.flags & GUI_INMOVESIZE != 0
}

/// Takes a maximized window back to its size.
unsafe fn normal(window: HWND) {
    if IsZoomed(window) != 0 {
        ShowWindow(window, SW_SHOWNOACTIVATE);
    }
}

/// Whether a person sees the window, and lets windows move by themselves.
unsafe fn animates(window: HWND) -> bool {
    let mut on: BOOL = 1;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0);
    on != 0 && IsWindowVisible(window) != 0
}

unsafe fn put(window: HWND, to: Edges) -> Result<(), String> {
    let border = frames(window)?.1;
    let [left, top, right, bottom] = from_fn(|n| (to[n] + border[n]).round() as i32);
    let quiet = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
    let size = (right - left, bottom - top);
    match SetWindowPos(window, null_mut(), left, top, size.0, size.1, quiet) {
        0 => Err(failed("SetWindowPos")),
        _ => Ok(()),
    }
}

/// Windows resizes a window that arrives on a display of another scale. So the window is placed
/// again until it had that scale before.
unsafe fn settle(window: HWND, displays: &[Display], to: Edges) -> Result<bool, String> {
    let scale = nearest(displays, to, |d| d.area).scale;
    for _ in 0..10 {
        let arrived = f64::from(GetDpiForWindow(window)) / 96. == scale;
        put(window, to)?;
        if arrived {
            break;
        }
        sleep(STEP);
    }
    Ok(true)
}

unsafe fn glide(
    window: HWND,
    displays: &[Display],
    to: Edges,
    stop: &AtomicBool,
) -> Result<bool, String> {
    let (from, begun) = (frames(window)?.0, Instant::now());
    let place = || Ok::<_, String>((GetDpiForWindow(window), edges(rect(window)?)));
    let mut last = place()?;
    loop {
        sleep(STEP);
        // Another scale changes the frame too.
        let now = place()?;
        let moved = now.0 == last.0 && now.1 != last.1;
        if moved || stop.load(Relaxed) || taken(window) {
            return Ok(false);
        }
        let passed = begun.elapsed().as_secs_f64() / MOVE.as_secs_f64();
        if passed >= 1. {
            return settle(window, displays, to);
        }
        let part = passed * passed * (3. - 2. * passed);
        put(window, from_fn(|n| from[n] + (to[n] - from[n]) * part))?;
        last = place()?;
    }
}

fn failed(call: &str) -> String {
    format!("{call}: {}", Error::last_os_error())
}

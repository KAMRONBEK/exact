//! `@exact/screen-capture` on Windows (LLP 1178 D3, D6): GDI `BitBlt` for the
//! plain all-display freeze, Windows.Graphics.Capture for targeted displays,
//! regions, windows, and cursor-inclusive stills, plus window lookups.

use exact_painted::desktop::HeadlessCapture;
use exact_painted::package::{json, Context, Json, Package, Reply};
use exact_painted::screen_capture::{selection, sizes, Captures, Display, Failure, FixtureCapture};
#[cfg(any(windows, test))]
use {
    crate::displays::Monitor, exact_painted::desktop::Screen,
    exact_painted::screen_capture::random_handle,
};

#[cfg(windows)]
pub(crate) mod os;
#[cfg(any(windows, test))]
pub(crate) mod wgc;

/// Upper bound on opaque window handles retained per session.
#[cfg(any(windows, test))]
pub(crate) const WINDOW_HANDLES_MAX: usize = 256;

/// Stable identity of one live top-level window across minimize/restore.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct WindowKey {
    pub(crate) hwnd: isize,
    pub(crate) pid: u32,
    /// Process creation `FILETIME` (`0` when `OpenProcess` is denied) to catch PID reuse.
    pub(crate) created: u64,
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WindowInfo {
    pub(crate) key: WindowKey,
    pub(crate) title: String,
    pub(crate) app_name: String,
    pub(crate) process_name: Option<String>,
    /// `GetWindowRect` physical rectangle (may include invisible DWM resize borders).
    pub(crate) window_rect: [i32; 4],
    /// `DWMWA_EXTENDED_FRAME_BOUNDS` visual physical rectangle.
    pub(crate) ext_bounds: [i32; 4],
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowCheck {
    GoneOrHidden,
    Present([i32; 4]),
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HitTarget {
    /// No window at the point, or desktop/shell background.
    DesktopOrNone,
    /// Hit window resolved to a capturable top-level `HWND`.
    Capturable(isize),
    /// Hit a non-capturable non-shell overlay (e.g. zero-alpha layered window);
    /// walk Z-order with region checks to find the window underneath.
    SkipOverlay,
}

#[cfg(any(windows, test))]
pub(crate) fn resolve_window_at_point(
    hit: HitTarget,
    fallback: impl FnOnce() -> Option<isize>,
) -> Option<isize> {
    match hit {
        HitTarget::DesktopOrNone => None,
        HitTarget::Capturable(hwnd) => Some(hwnd),
        HitTarget::SkipOverlay => fallback(),
    }
}

/// True when physical point `at` falls inside both `ext_bounds` and the
/// window's region (tested lazily via `in_region`).
#[cfg(any(windows, test))]
pub(crate) fn point_in_window(
    [l, t, r, b]: [i32; 4],
    [px, py]: [i32; 2],
    in_region: impl FnOnce() -> bool,
) -> bool {
    px >= l && px < r && py >= t && py < b && in_region()
}

/// Per-session opaque handle table retaining each handle's bound capture item
/// `T` (`Arc<wgc::BoundItem>` on Windows). Raw `HWND` values never cross the
/// package boundary; handles survive minimize/restore and are pruned once the
/// bound capture item closes, preventing same-process `HWND` reuse from
/// capturing a replacement window.
#[cfg(any(windows, test))]
pub(crate) struct WindowHandles<T> {
    entries: Vec<(WindowKey, String, T)>,
}

#[cfg(any(windows, test))]
impl<T> Default for WindowHandles<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

#[cfg(any(windows, test))]
impl<T: Clone> WindowHandles<T> {
    pub(crate) fn prune(&mut self, mut is_live: impl FnMut(WindowKey, &T) -> bool) {
        self.entries.retain(|(key, _, item)| is_live(*key, item));
    }

    pub(crate) fn issue_with(
        &mut self,
        key: WindowKey,
        is_live: impl FnMut(WindowKey, &T) -> bool,
        bind: impl FnOnce(WindowKey) -> Result<T, Failure>,
        make_handle: impl FnOnce() -> Result<String, Failure>,
    ) -> Result<String, Failure> {
        self.prune(is_live);
        if let Some(pos) = self.entries.iter().position(|(k, _, _)| *k == key) {
            let entry = self.entries.remove(pos);
            let handle = entry.1.clone();
            self.entries.push(entry);
            return Ok(handle);
        }
        if self.entries.len() >= WINDOW_HANDLES_MAX {
            return Err((
                "QuotaExceededError",
                "too many open window capture handles".into(),
            ));
        }
        let item = bind(key)?;
        let handle = make_handle()?;
        self.entries.push((key, handle.clone(), item));
        debug_assert!(self.entries.len() <= WINDOW_HANDLES_MAX);
        Ok(handle)
    }

    pub(crate) fn issue(
        &mut self,
        key: WindowKey,
        is_live: impl FnMut(WindowKey, &T) -> bool,
        bind: impl FnOnce(WindowKey) -> Result<T, Failure>,
    ) -> Result<String, Failure> {
        self.issue_with(key, is_live, bind, random_handle)
    }

    pub(crate) fn resolve(
        &mut self,
        handle: &str,
        is_live: impl FnMut(WindowKey, &T) -> bool,
    ) -> Option<(WindowKey, T)> {
        self.prune(is_live);
        self.entries
            .iter()
            .find(|(_, h, _)| h == handle)
            .map(|(k, _, item)| (*k, item.clone()))
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Split a Windows executable path into `(display_name, Some(process_name))`.
#[cfg(any(windows, test))]
pub(crate) fn process_name_parts(path: &str) -> (String, Option<String>) {
    let base = path.rsplit(['\\', '/']).next().unwrap_or("").trim();
    if base.is_empty() {
        return (String::new(), None);
    }
    let name = match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.eq_ignore_ascii_case("exe") => stem,
        _ => base,
    };
    (name.to_owned(), Some(base.to_owned()))
}

#[cfg(any(windows, test))]
fn window_json(handle: &str, info: &WindowInfo, [x, y, width, height]: [f64; 4]) -> Json {
    let mut app = json!({
        "name": info.app_name,
        "pid": info.key.pid,
    });
    if let Some(ref process_name) = info.process_name {
        app["processName"] = json!(process_name);
    }
    json!({
        "handle": handle,
        "title": info.title,
        "frame": { "x": x, "y": y, "width": width, "height": height },
        "app": app,
    })
}

/// The package's session instance, composed only by apps that import it.
pub struct ScreenCapture {
    context: Context,
    captures: Captures,
    fixture: FixtureCapture,
    #[cfg(windows)]
    handles: WindowHandles<std::sync::Arc<wgc::BoundItem>>,
    #[cfg(windows)]
    cancels: Vec<(u64, std::sync::Weak<wgc::CaptureSignal>)>,
}

impl Package for ScreenCapture {
    fn new(context: Context) -> Self {
        Self {
            fixture: FixtureCapture::new(context.clone()),
            context,
            captures: Captures::default(),
            #[cfg(windows)]
            handles: WindowHandles::default(),
            #[cfg(windows)]
            cancels: Vec::new(),
        }
    }

    fn later(&mut self, name: &str, args: &Json, preferred: Option<&Json>, reply: Reply) {
        if self.context.agent() {
            return self.fixture.later(name, args, preferred, reply);
        }
        match name {
            "screenRecordingStatus" | "requestScreenRecording" => {
                let available = cfg!(windows) || exact_painted::desktop::is_headless_displays();
                reply.send(json!({
                    "available": available,
                    "state": if available { "granted" } else { "denied" },
                }))
            }
            "getWindowAtPoint" => match self.lookup_window(Some(args)) {
                Ok(window) => reply.send(window),
                Err((code, why)) => reply.error(code, Some(&why)),
            },
            "getFrontmostWindow" => match self.lookup_window(None) {
                Ok(window) => reply.send(window),
                Err((code, why)) => reply.error(code, Some(&why)),
            },
            "captureScreens" => match self.snapshot(args) {
                Ok(displays) => self.captures.start(&self.context, args, displays, reply),
                Err((code, why)) => reply.error(code, Some(&why)),
            },
            _ => reply.error("NotSupportedError", None),
        }
    }

    fn preferred(&mut self, values: &Json, previous: &Json) {
        self.fixture.preferred(values, previous);
    }

    fn cancel(&mut self, request: u64) {
        self.fixture.cancel(request);
        self.captures.cancel(request);
        #[cfg(windows)]
        {
            self.cancels.retain(|(id, weak)| {
                if *id == request {
                    if let Some(sig) = weak.upgrade() {
                        sig.cancel();
                    }
                    false
                } else {
                    weak.strong_count() != 0
                }
            });
        }
    }

    fn exact_numbers(&self) -> bool {
        true
    }

    fn destroy(&mut self) {
        self.fixture.destroy();
        self.captures = Captures::default();
        #[cfg(windows)]
        self.handles.clear();
        #[cfg(windows)]
        {
            for (_, weak) in self.cancels.drain(..) {
                if let Some(sig) = weak.upgrade() {
                    sig.cancel();
                }
            }
        }
    }
}

impl ScreenCapture {
    fn lookup_window(&mut self, point_args: Option<&Json>) -> Result<Json, Failure> {
        let point = match point_args {
            Some(args) => Some(parse_point(args)?),
            None => None,
        };
        #[cfg(windows)]
        {
            let monitors =
                crate::displays::monitors_best_effort().map_err(|e| ("EncodingError", e))?;
            let info = match point {
                Some(css) => {
                    let phys = crate::displays::css_point_to_physical(&monitors, css)
                        .ok_or_else(selection::missing)?;
                    os::window_at_physical_point(phys).ok_or_else(selection::missing)?
                }
                None => os::frontmost_window().ok_or_else(selection::missing)?,
            };
            let (frame, _) = crate::displays::window_frame_and_screen(
                &monitors,
                crate::displays::current_client(),
                info.ext_bounds,
            )
            .ok_or_else(selection::missing)?;
            let handle = self.handles.issue(
                info.key,
                |k, item| !item.is_closed() && os::is_window_live(k),
                |k| wgc::BoundItem::for_window(k.hwnd),
            )?;
            Ok(window_json(&handle, &info, frame))
        }
        #[cfg(not(windows))]
        {
            let _ = point;
            Err((
                "NotSupportedError",
                "this host has no Windows desktop".into(),
            ))
        }
    }

    fn snapshot(&mut self, args: &Json) -> Result<Vec<Display>, Failure> {
        let headless = exact_painted::desktop::take_headless_capture();
        selection::validate(args)?;
        if !matches!(headless, HeadlessCapture::Inactive) {
            return headless_snapshot(args, self.context.displays(), headless);
        }
        #[cfg(test)]
        if let Some(displays) = test_physical_capture(args) {
            return displays;
        }
        #[cfg(windows)]
        {
            self.cancels.retain(|(_, weak)| weak.strong_count() != 0);
            let req_id = self.context.request().unwrap_or(0);
            let cursor = args["cursor"] == "always";
            let point = selection::point(&args["point"])?;
            if let Some(handle) = args["window"].as_str() {
                return self.snapshot_window(handle, cursor, point, req_id);
            }
            let named = !args["screen"].is_null();
            let use_wgc = named || cursor;
            let displays =
                crate::displays::capture_snapshot(named).map_err(|e| ("EncodingError", e))?;
            let selected = select_displays(&displays, args)?;
            let mapped_points = map_selected_points(&displays, &selected, point)?;
            sizes(selected.iter().map(|s| (s.crop[2], s.crop[3])))?;
            if !use_wgc {
                return Ok(selected
                    .into_iter()
                    .zip(mapped_points)
                    .map(|(sel, mapped)| {
                        let [_, _, width, height] = sel.crop;
                        let rect = sel.desktop_rect;
                        Display {
                            screen: sel.screen,
                            frame: None,
                            point: mapped,
                            width,
                            height,
                            read: Box::new(move || os::capture_gdi(rect, (width, height))),
                        }
                    })
                    .collect());
            }
            let same = |m: &Monitor| {
                crate::displays::verify_tracked_monitor(m).map_err(|e| ("EncodingError", e))
            };
            let mut out = Vec::with_capacity(selected.len());
            for (sel, mapped) in selected.into_iter().zip(mapped_points) {
                let bound = wgc::BoundItem::for_monitor(sel.monitor.id.0)?;
                let pool_size = bound.current_size()?;
                if pool_size != sel.full_size {
                    return Err(selection::missing());
                }
                let signal = bound.new_signal()?;
                self.cancels
                    .push((req_id, std::sync::Arc::downgrade(&signal)));
                let [_, _, width, height] = sel.crop;
                let expected = sel.full_size;
                let crop = sel.crop;
                let named_mon = sel.named.then_some(sel.monitor);
                let read = Box::new(move || {
                    read_checked(
                        || {
                            if bound.is_closed() {
                                return Ok(false);
                            }
                            named_mon.as_ref().map_or(Ok(true), same)
                        },
                        || {
                            bound.capture_frame(
                                &signal,
                                pool_size,
                                |content| wgc::monitor_texture_crop(crop, expected, content),
                                cursor,
                                false,
                            )
                        },
                    )
                });
                out.push(Display {
                    screen: sel.screen,
                    frame: None,
                    point: mapped,
                    width,
                    height,
                    read,
                });
            }
            Ok(out)
        }
        #[cfg(not(windows))]
        Err((
            "NotSupportedError",
            "this host has no Windows desktop".into(),
        ))
    }

    #[cfg(windows)]
    fn snapshot_window(
        &mut self,
        handle: &str,
        cursor: bool,
        point: Option<[f64; 2]>,
        req_id: u64,
    ) -> Result<Vec<Display>, Failure> {
        let (key, bound) = self
            .handles
            .resolve(handle, |k, item| !item.is_closed() && os::is_window_live(k))
            .ok_or_else(selection::missing)?;
        let info = os::window_info_for_key(key).ok_or_else(selection::missing)?;
        let monitors = crate::displays::monitors_best_effort().map_err(|e| ("EncodingError", e))?;
        let (frame_css, screen) = crate::displays::window_frame_and_screen(
            &monitors,
            crate::displays::current_client(),
            info.ext_bounds,
        )
        .ok_or_else(selection::missing)?;
        let (width, height) = dimensions(info.ext_bounds)?;
        let mapped = point
            .map(|css| {
                crate::displays::map_css_point_to_physical_origin(
                    &monitors,
                    css,
                    [info.ext_bounds[0], info.ext_bounds[1]],
                )
            })
            .transpose()?
            .flatten();
        sizes([(width, height)])?;
        if bound.is_closed() {
            return Err(selection::missing());
        }
        let pool_size = wgc::window_pool_size(info.window_rect, info.ext_bounds)?;
        let signal = bound.new_signal()?;
        self.cancels
            .push((req_id, std::sync::Arc::downgrade(&signal)));
        let (win_rect, ext_bounds) = (info.window_rect, info.ext_bounds);
        let read = Box::new(move || {
            read_checked_window(
                || {
                    if bound.is_closed() {
                        WindowCheck::GoneOrHidden
                    } else {
                        os::window_state(key)
                    }
                },
                ext_bounds,
                || {
                    bound.capture_frame(
                        &signal,
                        pool_size,
                        |content| wgc::window_texture_crop(win_rect, ext_bounds, content),
                        cursor,
                        true,
                    )
                },
            )
        });
        let [fx, fy, fw, fh] = frame_css;
        Ok(vec![Display {
            screen: screen.json(true),
            frame: Some(json!({ "x": fx, "y": fy, "width": fw, "height": fh })),
            point: mapped,
            width,
            height,
            read,
        }])
    }
}

fn parse_point(args: &Json) -> Result<[f64; 2], Failure> {
    let coord = |k: &str| {
        args[k].as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
            (
                "TypeError",
                "getWindowAtPoint requires finite x and y".into(),
            )
        })
    };
    Ok([coord("x")?, coord("y")?])
}

/// Resolve a named-screen capture in a headless run where `@exact/window-management`
/// is bound to the painted headless buffer.
fn headless_snapshot(
    args: &Json,
    displays: Option<std::rc::Rc<dyn exact_painted::desktop::Displays>>,
    capture: HeadlessCapture,
) -> Result<Vec<Display>, Failure> {
    let displays = displays.ok_or_else(|| {
        (
            "EncodingError",
            "headless display source is unavailable".into(),
        )
    })?;
    let want = &args["screen"];
    let matched: Vec<Json> = displays
        .screens()
        .screens
        .into_iter()
        .map(|s| s.json(true))
        .filter(|s| selection::matches(s, want))
        .collect();
    if matched.len() != 1 {
        return Err(selection::missing());
    }
    let screen = matched.into_iter().next().unwrap();
    match capture {
        HeadlessCapture::PaintFailed => {
            Err(("EncodingError", "headless frame paint failed".into()))
        }
        HeadlessCapture::QueueFull => Err((
            "QuotaExceededError",
            "too many captures queued for encoding".into(),
        )),
        HeadlessCapture::Ready(crop) => {
            let point = selection::point(&args["point"])?
                .map(|css| {
                    let scale = screen["devicePixelRatio"].as_f64().unwrap_or(1.);
                    let left = screen["left"].as_f64().unwrap_or(0.);
                    let top = screen["top"].as_f64().unwrap_or(0.);
                    selection::map_point(css, [left, top], scale, crop.origin)
                })
                .transpose()?;
            let (width, height, rgba) = (crop.width, crop.height, crop.rgba);
            Ok(vec![Display {
                screen,
                frame: None,
                point,
                width,
                height,
                read: Box::new(move || Ok(rgba)),
            }])
        }
        HeadlessCapture::NoFrame | HeadlessCapture::Inactive => {
            let scale = screen["devicePixelRatio"].as_f64().unwrap_or(1.);
            let fw = ((screen["width"].as_f64().unwrap_or(0.) * scale).round() as u32).max(1);
            let fh = ((screen["height"].as_f64().unwrap_or(0.) * scale).round() as u32).max(1);
            let [cx, cy, cw, ch] = selection::crop(&screen, &args["rect"], fw, fh)?;
            if let Some(css) = selection::point(&args["point"])? {
                let left = screen["left"].as_f64().unwrap_or(0.);
                let top = screen["top"].as_f64().unwrap_or(0.);
                let _ = selection::map_point(css, [left, top], scale, [cx, cy])?;
            }
            sizes([(cw, ch)])?;
            if !exact_painted::screen_capture::frame_within_budget(fw, fh) {
                return Err((
                    "QuotaExceededError",
                    "capture exceeds the pixel limit".into(),
                ));
            }
            Err(("EncodingError", "headless frame is unavailable".into()))
        }
    }
}

/// A named display's WGC still is kept only if its monitor is unchanged both
/// before and after the capture (including after a capture failure).
#[cfg(any(windows, test))]
fn read_checked(
    mut check: impl FnMut() -> Result<bool, Failure>,
    capture: impl FnOnce() -> Result<Vec<u8>, Failure>,
) -> Result<Vec<u8>, Failure> {
    if !check()? {
        return Err(selection::missing());
    }
    let out = capture();
    if !check()? {
        return Err(selection::missing());
    }
    out
}

/// A window still is kept only if the window remained live, visible, and at the
/// same `DWMWA_EXTENDED_FRAME_BOUNDS` rectangle across capture.
#[cfg(any(windows, test))]
fn read_checked_window(
    mut check: impl FnMut() -> WindowCheck,
    expected: [i32; 4],
    capture: impl FnOnce() -> Result<Vec<u8>, Failure>,
) -> Result<Vec<u8>, Failure> {
    let verify = |state: WindowCheck| match state {
        WindowCheck::GoneOrHidden => Err(selection::missing()),
        WindowCheck::Present(rect) if rect == expected => Ok(()),
        WindowCheck::Present(_) => Err(("EncodingError", "window moved during capture".into())),
    };
    verify(check())?;
    let out = capture();
    verify(check())?;
    out
}

/// `m` is still the same live monitor instance at the same rectangle, scale,
/// and name.
#[cfg(test)]
fn unchanged(displays: &[(Screen, Monitor)], m: &Monitor) -> bool {
    displays
        .iter()
        .any(|(_, n)| crate::displays::same_monitor(n, m))
}

#[cfg(any(windows, test))]
#[derive(Debug)]
struct SelectedDisplay {
    screen: Json,
    monitor: Monitor,
    named: bool,
    full_size: (u32, u32),
    crop: [u32; 4],
    desktop_rect: [i32; 4],
}

/// The displays `args` selects, each with its monitor-local crop and desktop rect.
/// `args` has passed `selection::validate`.
#[cfg(any(windows, test))]
fn select_displays(
    displays: &[(Screen, Monitor)],
    args: &Json,
) -> Result<Vec<SelectedDisplay>, Failure> {
    let want = &args["screen"];
    let pairs: Vec<_> = displays
        .iter()
        .map(|(s, m)| (s.json(true), m))
        .filter(|(s, _)| want.is_null() || selection::matches(s, want))
        .collect();
    if !want.is_null() && pairs.len() != 1 {
        return Err(selection::missing());
    }
    pairs
        .into_iter()
        .map(|(screen, monitor)| {
            let (w, h) = dimensions(monitor.rect)?;
            let crop = selection::crop(&screen, &args["rect"], w, h)?;
            if !want.is_null() && monitor.instance == 0 {
                return Err((
                    "EncodingError",
                    "monitor removal notifications are unavailable".into(),
                ));
            }
            let [x, y, cw, ch] = crop;
            let at = |i: usize, d: u32| monitor.rect[i].wrapping_add_unsigned(d);
            let desktop_rect = [at(0, x), at(1, y), at(0, x + cw), at(1, y + ch)];
            Ok(SelectedDisplay {
                screen,
                monitor: monitor.clone(),
                named: !want.is_null(),
                full_size: (w, h),
                crop,
                desktop_rect,
            })
        })
        .collect()
}

/// Map an optional desktop CSS `point` once through the pre-sort layout in
/// `displays`, then translate into each selected capture's physical origin,
/// rejecting non-finite overflow with `TypeError`.
#[cfg(any(windows, test))]
fn map_selected_points(
    displays: &[(Screen, Monitor)],
    selected: &[SelectedDisplay],
    point: Option<[f64; 2]>,
) -> Result<Vec<Option<[f64; 2]>>, Failure> {
    let Some(css) = point else {
        return Ok(vec![None; selected.len()]);
    };
    let phys = crate::displays::displays_css_point_to_physical(displays, css)?;
    selected
        .iter()
        .map(|sel| {
            phys.map(|[px, py]| {
                selection::finite_point([
                    px - f64::from(sel.desktop_rect[0]),
                    py - f64::from(sel.desktop_rect[1]),
                ])
            })
            .transpose()
        })
        .collect()
}

#[cfg(any(windows, test))]
pub(crate) fn dimensions([left, top, right, bottom]: [i32; 4]) -> Result<(u32, u32), Failure> {
    let dimension = |a, b| {
        u32::try_from(i64::from(b) - i64::from(a))
            .ok()
            .filter(|n| *n != 0)
            .ok_or_else(|| ("EncodingError", "invalid monitor rectangle".into()))
    };
    Ok((dimension(left, right)?, dimension(top, bottom)?))
}

#[cfg(any(windows, test))]
pub(crate) fn rgba(bytes: &mut [u8]) {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        // BI_RGB and opaque desktop monitor stills carry no alpha channel.
        pixel[3] = 255;
    }
}

/// Convert top-down premultiplied `BGRA8` rows (WGC window surfaces) into
/// premultiplied `RGBA8`, preserving alpha and clamping channels to alpha so
/// `tiny_skia::Pixmap` invariants hold.
#[cfg(any(windows, test))]
pub(crate) fn rgba_premultiplied(bytes: &mut [u8]) {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let a = pixel[3];
        pixel[0] = pixel[0].min(a);
        pixel[1] = pixel[1].min(a);
        pixel[2] = pixel[2].min(a);
    }
}

#[cfg(test)]
type PhysicalCaptureFn = Box<dyn FnMut(&Json) -> Result<Vec<Display>, Failure>>;

#[cfg(test)]
std::thread_local! {
    static TEST_PHYSICAL_CAPTURE: std::cell::RefCell<Option<PhysicalCaptureFn>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) struct PhysicalCaptureGuard(Option<PhysicalCaptureFn>);

#[cfg(test)]
impl Drop for PhysicalCaptureGuard {
    fn drop(&mut self) {
        let prev = self.0.take();
        TEST_PHYSICAL_CAPTURE.with(|slot| *slot.borrow_mut() = prev);
    }
}

#[cfg(test)]
pub(crate) fn with_test_physical_capture(
    reader: impl FnMut(&Json) -> Result<Vec<Display>, Failure> + 'static,
) -> PhysicalCaptureGuard {
    let prev = TEST_PHYSICAL_CAPTURE.with(|slot| slot.borrow_mut().replace(Box::new(reader)));
    PhysicalCaptureGuard(prev)
}

#[cfg(test)]
fn test_physical_capture(args: &Json) -> Option<Result<Vec<Display>, Failure>> {
    TEST_PHYSICAL_CAPTURE.with(|slot| slot.borrow_mut().as_mut().map(|f| f(args)))
}

#[cfg(test)]
mod tests;

//! The window thread owns the STA and posts input, including during native
//! move and resize loops. It neither calls the engine nor borrows its state.
use crate::{
    Animation, Display, Frame, Held, Input, Message, PointerType, Program, Quad, Targets, TextLayer,
};
#[cfg(feature = "tray")]
use display::keymap::Value;
use exact_plan::Plan;
use std::{
    ptr::{null, null_mut},
    sync::mpsc::{self, RecvTimeoutError, TrySendError},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Ole::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[cfg(feature = "button-access")]
pub(super) mod access;
#[cfg(feature = "post-attention")]
pub(crate) mod attention;
mod class;
#[cfg(feature = "before-unload")]
mod closing;
#[cfg(feature = "drops")]
mod drops;
mod engine;
#[cfg(feature = "app-windows")]
mod family;
#[cfg(feature = "app-windows")]
pub use family::run_windows;
#[cfg(feature = "global-shortcuts")]
mod hotkey;
#[cfg(feature = "surfaces")]
pub(crate) mod ime;
pub(crate) mod keys;
use keys::{message_keys, modifiers};
#[cfg(feature = "authored-tests")]
pub(super) mod observations;
#[cfg(feature = "authored-tests")]
pub use observations::keep_errors;
#[cfg(feature = "full-screen")]
mod screen;
#[cfg(feature = "sounds")]
mod speaker;
#[cfg(feature = "text-drag")]
use crate::clipboard;
#[cfg(feature = "text-drag")]
pub(crate) mod lift;
#[cfg(any(feature = "shortcut-menu", feature = "controls", feature = "tray"))]
mod menu;
#[cfg(feature = "text-drag")]
mod ole;
#[cfg(feature = "text-drag")]
mod outgoing;
#[cfg(feature = "shortcut-menu")]
pub(crate) mod shortcut;

#[cfg(feature = "appearance")]
pub(crate) mod appearance;
#[cfg(feature = "place")]
mod clock;
#[cfg(feature = "controls")]
mod colour;
#[cfg(feature = "fields")]
pub(crate) mod entry;
#[cfg(feature = "forms")]
pub(crate) mod forms;
#[cfg(feature = "web")]
pub(crate) mod frames;
#[cfg(feature = "hints")]
pub(crate) mod hints;
#[cfg(feature = "controls")]
pub(crate) mod options;
#[cfg(feature = "place")]
pub use clock::place;
#[cfg(feature = "tray")]
pub(crate) mod bar;
#[cfg(feature = "resident")]
pub mod resident;
#[cfg(feature = "modules")]
mod shape;
#[cfg(feature = "modules")]
pub use shape::{app_window, hold_shape, shaped};
#[cfg(feature = "tray")]
pub(crate) mod popover;
#[cfg(feature = "shell")]
pub mod shell;
#[cfg(feature = "custom-sidebar")]
pub(super) mod sidebar;
#[cfg(feature = "taskbar-badge")]
pub(crate) mod taskbar;
#[cfg(feature = "system-theme")]
mod theme;
#[cfg(feature = "tray")]
pub(crate) mod tray;
#[cfg(feature = "system-theme")]
pub use theme::app_dark_mode;

use class::{create, Class, CLASS};
use engine::engine;

const STOPPED: u32 = WM_APP + 1;
const CAPTION: u32 = WM_APP + 4;
#[cfg(feature = "app-code")]
const PLATFORM_MAIN: u32 = WM_APP + 59;
#[cfg(feature = "post-attention")]
const ATTENTION: u32 = WM_APP + 10;
#[cfg(feature = "copy-text")]
const WRITE: u32 = WM_APP + 2;
#[cfg(feature = "copy-text")]
pub(crate) mod copies;
#[cfg(feature = "folder-drop")]
mod incoming;
#[cfg(feature = "player")]
pub(super) mod playback;
#[cfg(feature = "outside")]
mod preview;
#[cfg(feature = "pull-refresh")]
mod pull;
#[cfg(feature = "text-export")]
pub(crate) mod save;
#[cfg(feature = "share")]
pub(crate) mod share;
#[cfg(feature = "player")]
mod transport;
#[cfg(feature = "semantics")]
pub(crate) mod tree;
const INITIAL: (i32, i32) = (640, 480);

#[cfg(any(feature = "custom-sidebar", feature = "titlebar"))]
pub(crate) unsafe fn extend_frame(hwnd: HWND, (left, top): (i32, i32)) -> bool {
    use windows_sys::Win32::{Graphics::Dwm::DwmExtendFrameIntoClientArea, UI::Controls::MARGINS};
    let margins = MARGINS {
        cxLeftWidth: left,
        cyTopHeight: top,
        ..Default::default()
    };
    DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0
}

#[cfg(any(feature = "appearance", feature = "titlebar"))]
pub(crate) fn high_contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut state = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let target = (&raw mut state).cast();
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, state.cbSize, target, 0) };
    read != 0 && state.dwFlags & HCF_HIGHCONTRASTON != 0
}

/// The window of `process` that shows its page. Its dialogs have other classes.
#[cfg(any(feature = "modules", feature = "resident"))]
fn window_of(process: u32) -> Option<HWND> {
    windows_of(process).next()
}

#[cfg(any(feature = "modules", feature = "resident"))]
fn windows_of(process: u32) -> impl Iterator<Item = HWND> {
    let mut hwnd = null_mut();
    std::iter::from_fn(move || loop {
        hwnd = unsafe { FindWindowExW(null_mut(), hwnd, w!("ExactWindow"), null()) };
        if hwnd.is_null() {
            return None;
        }
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == process {
            return Some(hwnd);
        }
    })
}

fn error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}

#[cfg(feature = "warp")]
mod composition;
#[cfg(feature = "app-code")]
mod main_queue;
#[cfg(feature = "quads")]
mod quads;
mod retained;
mod start;
#[cfg(feature = "app-code")]
use main_queue::Win32MainQueue;
pub use start::*;
#[cfg(feature = "storage")]
mod wake;

#[cfg(any(feature = "warp", feature = "motion"))]
mod alarm;
#[cfg(feature = "fields")]
mod input;
#[cfg(all(any(feature = "warp", feature = "motion"), not(feature = "fields")))]
use alarm::{channel, Receiver, Sender};
#[cfg(feature = "fields")]
use input::{Receiver, Sender};
#[cfg(not(any(feature = "warp", feature = "motion", feature = "fields")))]
use mpsc::{sync_channel as channel, Receiver, SyncSender as Sender};

struct App<C: crate::Sources> {
    calls: C,
    program: Program,
    animation: Option<Animation<C>>,
    #[cfg(feature = "picker-result")]
    choice: Option<(&'static str, mpsc::SyncSender<String>)>,
    #[cfg(feature = "shell")]
    shell: Option<shell::Shell>,
    /// Its place among the windows of an app that can open more.
    #[cfg(feature = "app-windows")]
    seat: Option<crate::app_windows::Seat>,
}

fn window_style() -> WINDOW_EX_STYLE {
    if cfg!(feature = "warp") {
        WS_EX_NOREDIRECTIONBITMAP
    } else {
        0
    }
}

fn launch<C: crate::Sources>(app: App<C>) -> Result<(), String> {
    unsafe {
        let _class = Class::register(Some(procedure), CLASS)?;
        window(window_style(), |hwnd| pump(hwnd, app))
    }
}

/// Run one window on an OLE STA.
///
/// # Safety
/// Supply a window procedure that handles callbacks from creation through
/// destruction, including messages before the pump starts. It must never
/// unwind across the Win32 boundary.
pub unsafe fn with_window(
    proc: WNDPROC,
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    let _class = Class::register(proc, CLASS)?;
    window(0, pump)
}

#[cfg(feature = "file-picker")]
/// Keep the UI thread initialized from the startup dialog through window exit.
pub fn run_desktop(title: &str, launch: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
    let result = apartment().and_then(|_ui| launch());
    result.inspect_err(|error| unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(error.as_str()),
            &HSTRING::from(title),
            MB_ICONERROR,
        );
    })
}

fn apartment() -> Result<impl Drop, String> {
    let result = unsafe { OleInitialize(null()) };
    if result < 0 {
        return Err(format!("OleInitialize failed ({result:#x})"));
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { OleUninitialize() }
        }
    }
    Ok(Apartment)
}

/// Run one window of the registered `CLASS`.
unsafe fn window(
    style: WINDOW_EX_STYLE,
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    let _apartment = apartment()?;
    if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
        return Err(error("SetThreadDpiAwarenessContext"));
    }
    let sized = |hwnd| prepare_preview(hwnd).and_then(|()| pump(hwnd));
    create(CLASS, w!("Exact"), style, INITIAL, sized)
}

/// Own the hidden top-level window for a custom message pump. The caller
/// chooses the thread's DPI and apartment policy before the window is created.
/// `size` includes the window frame in the caller's coordinate system.
///
/// # Safety
/// Reserve the class for this window alone. Keep the NUL-terminated UTF-16
/// name and caption valid and unchanged until this returns.
/// The procedure must handle creation through destruction without unwinding.
/// The pump must return with no live callbacks borrowing its state.
pub unsafe fn with_window_class(
    proc: WNDPROC,
    name: PCWSTR,
    caption: PCWSTR,
    style: WINDOW_EX_STYLE,
    size: (i32, i32),
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    let _class = Class::register(proc, name)?;
    create(name, caption, style, size, pump)
}

/// Read the client extent in the calling thread's coordinate system.
///
/// # Safety
/// Pass the live window on the owning thread.
pub unsafe fn client_size(hwnd: HWND) -> Result<(u32, u32), String> {
    let mut rect = RECT::default();
    if GetClientRect(hwnd, &mut rect) == 0 {
        return Err(error("GetClientRect"));
    }
    Ok((rect.right as u32, rect.bottom as u32))
}

#[cfg(feature = "slider")]
pub(super) type Drag = std::sync::Arc<std::sync::Mutex<Option<i32>>>;

struct Port {
    #[cfg(feature = "storage")]
    kept_mutations: bool,
    #[cfg(feature = "app-code")]
    platform_main: Win32MainQueue,
    #[cfg(feature = "appearance")]
    settings: Option<windows::UI::ViewManagement::UISettings>,
    #[cfg(feature = "taskbar-badge")]
    taskbar: taskbar::Taskbar,
    #[cfg(feature = "surfaces")]
    ime: Box<ime::Ime>,
    #[cfg(feature = "shell")]
    kind: Option<shell::WindowKind>,
    #[cfg(feature = "app-windows")]
    windows: Option<crate::app_windows::AppWindows>,
    #[cfg(feature = "resident")]
    keep: bool,
    #[cfg(feature = "tray")]
    tray: Option<tray::Tray>,
    #[cfg(feature = "tray")]
    bar: Option<bar::Bar>,
    #[cfg(feature = "shell")]
    moved: shell::Moves,
    #[cfg(feature = "pull-refresh")]
    pans: Option<pull::Pans>,
    #[cfg(feature = "global-shortcuts")]
    hotkey: Option<hotkey::Hotkey>,
    #[cfg(feature = "full-screen")]
    screen: Option<screen::Screen>,
    #[cfg(feature = "text-drag")]
    outgoing: Option<outgoing::Window>,
    #[cfg(feature = "button-access")]
    access: Option<access::Provider>,
    #[cfg(feature = "semantics")]
    tree: Option<tree::Provider>,
    #[cfg(feature = "slider")]
    drag: std::cell::RefCell<Drag>,
    #[cfg(feature = "app-windows")]
    middle: crate::viewport::Middle,
    #[cfg(feature = "before-unload")]
    guard: Option<closing::Guard>,
    #[cfg(feature = "folder-drop")]
    folders: Option<incoming::Folders>,
    #[cfg(feature = "player")]
    media_keys: bool,
    #[cfg(feature = "fields")]
    find_keys: bool,
    #[cfg(feature = "fields")]
    children: entry::Children,
    #[cfg(feature = "web")]
    frames: frames::Frames,
    #[cfg(feature = "hints")]
    hint: hints::Tooltip,
    #[cfg(feature = "custom-sidebar")]
    sidebar: Box<sidebar::Sidebar>,
    hwnd: HWND,
    targets: Targets,
    tx: Sender<Message>,
}

#[cfg(feature = "surfaces")]
impl Port {
    /// Tells the canvases before a mouse message when its device or its modifiers are new.
    unsafe fn points(&self, message: u32) {
        if !matches!(
            message,
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEHWHEEL
        ) {
            return;
        }
        let flags = crate::surfaces::pointing(GetMessageExtraInfo() as u32, modifiers());
        if self.moved.points(flags) {
            let event = self.targets.capture(Input::Pointing(flags));
            if let Err(TrySendError::Full(_)) = self.tx.try_send(event) {
                PostQuitMessage(2);
            }
        }
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        #[cfg(feature = "app-code")]
        self.platform_main.close();
        // Free the chord first, while the window can still answer it.
        #[cfg(feature = "global-shortcuts")]
        drop(self.hotkey.take());
        #[cfg(feature = "taskbar-badge")]
        unsafe {
            taskbar::detach(self.hwnd)
        };
        unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
        #[cfg(feature = "button-access")]
        drop(self.access.take());
        #[cfg(feature = "semantics")]
        drop(self.tree.take());
        #[cfg(feature = "fields")]
        unsafe {
            self.close_fields();
        }
    }
}

unsafe fn prepare_preview(hwnd: HWND) -> Result<(), String> {
    #[cfg(feature = "system-theme")]
    theme::title_bar(hwnd, true);
    let dpi = GetDpiForWindow(hwnd);
    if dpi == 0 {
        return Err("GetDpiForWindow returned no DPI".into());
    }
    let physical = |n| (n * dpi as i32 + 48) / USER_DEFAULT_SCREEN_DPI as i32;
    let mut rect = RECT {
        right: physical(INITIAL.0),
        bottom: physical(INITIAL.1),
        ..Default::default()
    };
    if AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW, 0, 0, dpi) == 0 {
        return Err(error("AdjustWindowRectExForDpi"));
    }
    position(hwnd, rect, SWP_NOMOVE)
}

unsafe fn position(hwnd: HWND, r: RECT, flags: SET_WINDOW_POS_FLAGS) -> Result<(), String> {
    let size = (r.right - r.left, r.bottom - r.top);
    let flags = flags | SWP_NOZORDER | SWP_NOACTIVATE;
    if SetWindowPos(hwnd, null_mut(), r.left, r.top, size.0, size.1, flags) == 0 {
        return Err(error("SetWindowPos"));
    }
    Ok(())
}

unsafe fn pump<C: crate::Sources>(hwnd: HWND, app: App<C>) -> Result<(), String> {
    // The window's size leaves room for the bar.
    #[cfg(feature = "tray")]
    let bar = app.program.bar.clone().filter(|_| app.framed());
    #[cfg(feature = "tray")]
    let bar = bar.map(|menus| bar::Bar::attach(hwnd, menus)).transpose()?;
    #[cfg(feature = "resident")]
    let launcher_hidden = resident::starts_hidden(&app);
    #[cfg(feature = "resident")]
    let hidden = launcher_hidden;
    #[cfg(feature = "login-item")]
    let hidden = hidden || (app.program.tray.is_some() && crate::launched_at_login());
    #[cfg(not(feature = "resident"))]
    let hidden = false;
    #[cfg(feature = "shell")]
    let maximized = match &app.shell {
        Some(shell) => shell.open(hwnd)?,
        None => false,
    };
    #[cfg(feature = "shell")]
    let place = app.shell.as_ref().and_then(|s| s.kept());
    #[cfg(feature = "resident")]
    let framed =
        matches!(&app.shell, Some(s) if matches!(s.kind, shell::WindowKind::Framed { .. }));
    #[cfg(all(feature = "full-screen", not(feature = "resident")))]
    let framed = false;
    let handle = hwnd as usize;
    let targets = Targets {
        #[cfg(feature = "picker-result")]
        picker: app.choice.as_ref().and(C::PICKER_SHORTCUT),
        #[cfg(feature = "player")]
        playback: app
            .calls
            .media()
            .filter(|_| C::SYSTEM_PLAYBACK && C::MEDIA_KEYS)
            .map(|files| {
                std::sync::Arc::new(
                    playback::Status::new(
                        C::SYSTEM_TRACKS,
                        match files {
                            crate::MediaFiles::Snapshots(items) => items.len(),
                            crate::MediaFiles::Selected(items) => items.len(),
                            #[cfg(feature = "video-feed")]
                            crate::MediaFiles::Online(items, _) => items.len(),
                        },
                    )
                    .into(),
                )
            }),
        caption: app.program.caption.then(Default::default),
        #[cfg(feature = "post-attention")]
        attention: C::POST_ATTENTION.is_some().then(Default::default),
        ..Targets::for_program::<C>(&app.program)
    };
    #[cfg(all(feature = "titlebar", not(feature = "warp")))]
    let cutout = const {
        assert!(crate::buttons::exposed::<C>() || !C::TITLE_BAR);
        assert!(cfg!(feature = "directwrite"), "clicks match painted pixels");
        C::TITLE_BAR
    }
    .then(crate::titlebar::Cutout::default);
    #[cfg(all(feature = "titlebar", not(feature = "warp")))]
    let _titlebar = if let Some(cutout) = cutout.clone() {
        let shown = targets.watch_buttons();
        let draggable = move |x, y| !shown.covers(x, y);
        Some(crate::titlebar::TitleBar::install(hwnd, cutout, draggable)?)
    } else {
        None
    };
    #[cfg(feature = "player")]
    if C::TEXT_EXPORT {
        targets.copies.lock().unwrap().playlist = app.calls.playlist_names().cloned();
    }
    #[cfg(not(feature = "fields"))]
    let (tx, rx) = channel(256);
    #[cfg(feature = "fields")]
    let (tx, rx) = input::channel(256, |event: &Message| {
        event.field.as_ref().is_some_and(crate::field::Event::small)
    });
    #[cfg(feature = "before-unload")]
    let (guard, decisions) = closing::pair(app.program.guarded);
    #[cfg(feature = "global-shortcuts")]
    let mut app = app;
    #[cfg(feature = "app-code")]
    let platform_main = {
        let queue = Win32MainQueue::new(hwnd);
        app.calls.attach_platform_main(queue.hook());
        queue
    };
    #[cfg(feature = "system-theme")]
    let settings = theme::settings().ok();
    let port = Box::new(Port {
        #[cfg(feature = "storage")]
        kept_mutations: app.program.app.plan().has_kept_mutations(),
        #[cfg(feature = "app-code")]
        platform_main,
        #[cfg(feature = "appearance")]
        settings: settings.clone(),
        #[cfg(feature = "taskbar-badge")]
        taskbar: taskbar::Taskbar::new(hwnd)?,
        #[cfg(feature = "surfaces")]
        ime: Default::default(),
        #[cfg(feature = "shell")]
        kind: app.shell.as_ref().map(|s| s.kind),
        #[cfg(feature = "app-windows")]
        windows: app.seat.as_ref().map(|seat| seat.windows().clone()),
        #[cfg(feature = "resident")]
        keep: app.shell.as_ref().is_some_and(|s| s.keep),
        #[cfg(feature = "tray")]
        tray: app
            .program
            .tray
            .map(|exit| tray::Tray::open(&targets.tray, exit))
            .transpose()?,
        #[cfg(feature = "tray")]
        bar,
        #[cfg(feature = "shell")]
        moved: Default::default(),
        #[cfg(feature = "pull-refresh")]
        pans: pull::Pans::of(app.program.app.plan()),
        #[cfg(feature = "global-shortcuts")]
        hotkey: C::GLOBAL_SHORTCUT
            .map(|key| {
                let registration = hotkey::Hotkey::register(hwnd, key, &targets)?;
                app.calls.shortcut_registered()?;
                Ok::<_, String>(registration)
            })
            .transpose()?,
        #[cfg(feature = "full-screen")]
        screen: (C::FULL_SCREEN || framed).then(|| screen::Screen::new(C::FULL_SCREEN)),
        #[cfg(feature = "text-drag")]
        outgoing: C::DRAG_TEXT.then(outgoing::Window::default),
        #[cfg(feature = "button-access")]
        access: access::provider::<C>(),
        #[cfg(feature = "semantics")]
        tree: Some(tree::Provider::new()),
        #[cfg(feature = "slider")]
        drag: Default::default(),
        #[cfg(feature = "app-windows")]
        middle: Default::default(),
        #[cfg(feature = "before-unload")]
        guard,
        #[cfg(feature = "folder-drop")]
        folders: C::OPEN_FOLDER.map(incoming::Folders::new),
        #[cfg(feature = "player")]
        media_keys: C::MEDIA_KEYS && app.calls.media().is_some(),
        #[cfg(feature = "fields")]
        find_keys: C::FIND_KEYS,
        #[cfg(feature = "fields")]
        children: entry::Children::new(&app.calls),
        #[cfg(feature = "web")]
        frames: frames::Frames::new(app.calls.web().cloned(), tx.clone(), targets.clone()),
        #[cfg(feature = "hints")]
        hint: Default::default(),
        #[cfg(feature = "custom-sidebar")]
        sidebar: Box::new(sidebar::Sidebar::new(
            hwnd,
            #[cfg(all(feature = "titlebar", not(feature = "warp")))]
            _titlebar,
        )),
        hwnd,
        targets: targets.clone(),
        tx,
    });
    #[cfg(feature = "resident")]
    if hidden {
        // Consume SW_HIDE before a second start can reach the port. At login a
        // different startup command could make the first ShowWindow show the window.
        if launcher_hidden {
            ShowWindow(hwnd, SW_HIDE);
        }
        port.targets.look.kept.hide(maximized);
    }
    #[cfg(feature = "surfaces")]
    ime::detach(hwnd);
    SetLastError(0);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*port as *const Port as isize);
    if GetLastError() != 0 {
        return Err(error("SetWindowLongPtrW"));
    }
    // Explorer can announce the taskbar button as soon as the window appears.
    #[cfg(feature = "shell")]
    if maximized && !hidden {
        ShowWindow(hwnd, SW_SHOWMAXIMIZED);
    }
    let size = client_size(hwnd)?;
    #[cfg(feature = "tray")]
    if let Some(tray) = &port.tray {
        tray.listen(&port);
    }
    #[cfg(feature = "folder-drop")]
    if port.folders.is_some() {
        windows::Win32::UI::Shell::DragAcceptFiles(windows::Win32::Foundation::HWND(hwnd), true);
    }
    // A late answer must not keep the input channel connected after close.
    let platform_events = targets.platform_events();
    #[cfg(feature = "player")]
    let platform_events = platform_events || app.calls.media().is_some();
    #[cfg(feature = "controls")]
    let platform_events =
        platform_events || exact_core_plan::needs_file_picker(app.program.app.plan());
    #[cfg(feature = "app-windows")]
    let platform_events = platform_events || app.seat.is_some();
    let notifier = app.program.notifier(&port.tx, platform_events);
    let sender = notifier.as_ref().map(std::sync::Arc::downgrade);
    #[cfg(feature = "app-windows")]
    if let Some(seat) = &app.seat {
        family::join(seat, hwnd, &targets, &sender);
    }
    #[cfg(feature = "drops")]
    let _drops = targets
        .tree
        .drops
        .is_some()
        .then(|| drops::register(hwnd, &targets, sender.clone()))
        .transpose()?;
    #[cfg(feature = "system-theme")]
    let _theme = theme::watch(settings.as_ref(), targets.clone(), sender.clone().unwrap());
    #[cfg(feature = "appearance")]
    let _look = targets.look.watch(
        settings,
        hwnd,
        exact_core_plan::plan_reads_orientation(app.program.app.plan()),
    );
    #[cfg(feature = "dialog-blur")]
    let _effects = (!cfg!(feature = "uniform")
        && exact_core_plan::backdrops::has_blur(app.program.app.plan()))
    .then(|| appearance::EffectWatch::watch(hwnd, &targets.look));
    #[cfg(feature = "appearance")]
    let dpi = targets.look.dpi(hwnd);
    #[cfg(not(feature = "appearance"))]
    let dpi = GetDpiForWindow(hwnd);
    if !hidden && IsWindowVisible(hwnd) == 0 {
        ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    // The private desktop never becomes the input desktop. Its thread still owns focus.
    #[cfg(feature = "authored-tests")]
    if !hidden {
        SetFocus(hwnd);
    }
    let worker = thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            // A panic ends this thread, and the app it owns with it.
            let app = std::panic::AssertUnwindSafe(app);
            let result = std::panic::catch_unwind(move || {
                engine(
                    handle,
                    { app }.0,
                    size,
                    dpi,
                    targets,
                    rx,
                    sender,
                    #[cfg(feature = "before-unload")]
                    decisions,
                    #[cfg(all(feature = "titlebar", not(feature = "warp")))]
                    cutout,
                )
            });
            PostMessageW(handle as HWND, STOPPED, 0, 0);
            result.map_err(|_| "engine panicked".to_string())?
        })
        .map_err(|e| format!("engine thread: {e}"))?;
    #[cfg(feature = "player")]
    let mut panel = None;
    let mut msg = MSG::default();
    let status = loop {
        #[cfg(feature = "forms")]
        let next = port.next_message(&mut msg);
        #[cfg(not(feature = "forms"))]
        let next = GetMessageW(&mut msg, null_mut(), 0, 0);
        match next {
            -1 => break Err(error("GetMessageW")),
            0 if msg.wParam == 0 => break Ok(()),
            0 if msg.wParam == 2 => break Err("Windows input queue exceeded 256 messages".into()),
            0 => break Err("window procedure failed".into()),
            #[cfg(feature = "player")]
            _ if msg.hwnd == hwnd && msg.message == transport::UPDATE => {
                transport::update(&mut panel, &port);
            }
            // A field or a document can have the focus.
            #[cfg(feature = "resident")]
            _ if msg.message == WM_KEYDOWN
                && msg.wParam == VK_ESCAPE as usize
                && modifiers() == Held::default()
                && resident::escape(&port.targets.look, hwnd, msg.lParam & (1 << 30) != 0) => {}
            _ => {
                #[cfg(all(feature = "authored-tests", feature = "forms"))]
                if msg.hwnd == hwnd
                    && matches!(msg.message, WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP)
                {
                    if let Some(sent) = port.children.forms.as_ref().and_then(|editor| {
                        editor.test_pointer(&port, msg.message, msg.wParam, msg.lParam)
                    }) {
                        if let Err(e) = sent {
                            break Err(e.to_string());
                        }
                        continue;
                    }
                }
                #[cfg(feature = "fields")]
                match port.field_key(&msg) {
                    Ok(true) => continue,
                    Ok(false) => (),
                    Err(e) => break Err(e.to_string()),
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    };
    #[cfg(feature = "player")]
    drop(panel);
    // Leave the saved maximized placement alone if the window never came up.
    #[cfg(feature = "resident")]
    let place = place.filter(|_| !port.targets.look.kept.maximize());
    #[cfg(feature = "shell")]
    if let Some(file) = &place {
        #[cfg(feature = "resident")]
        let before = port.screen.as_ref().and_then(|s| s.before());
        #[cfg(not(feature = "resident"))]
        let before = None;
        shell::leave(hwnd, file, before);
    }
    drop(notifier);
    drop(port);
    worker.join().map_err(|_| "worker failed")??;
    status
}

/// Windows can end the process once WM_ENDSESSION returns, and waits about five
/// seconds for that. Let the engine finish what the app saves first.
#[cfg(feature = "storage")]
unsafe fn finish(hwnd: HWND) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(4);
    let mut msg = MSG::default();
    while std::time::Instant::now() < limit {
        if PeekMessageW(&mut msg, hwnd, STOPPED, STOPPED, PM_REMOVE) != 0 {
            return PostQuitMessage(0);
        }
        thread::sleep(std::time::Duration::from_millis(5));
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, message, wparam, lparam)).unwrap_or_else(|_| {
        PostQuitMessage(1);
        0
    })
}

#[cfg(feature = "copy-text")]
unsafe fn in_foreground(hwnd: HWND) -> bool {
    GetForegroundWindow() == hwnd && holds(hwnd, GetFocus()) && IsWindowVisible(hwnd) != 0
}

/// The text editor is a child that holds the focus while its field does.
#[cfg(feature = "copy-text")]
unsafe fn holds(hwnd: HWND, focus: HWND) -> bool {
    focus == hwnd || cfg!(feature = "forms") && IsChild(hwnd, focus) != 0
}

unsafe fn handle(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let sender = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Port;
    if sender.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    #[cfg(feature = "taskbar-badge")]
    if hwnd == (*sender).hwnd && (*sender).taskbar.handle(hwnd, message, wparam) {
        return 0;
    }
    #[cfg(any(
        feature = "clipboard-image",
        feature = "clipboard-read-image",
        feature = "clipboard-read-text",
        feature = "clipboard-rich",
        feature = "clipboard-rgba"
    ))]
    if hwnd == (*sender).hwnd
        && (matches!(message, WM_KILLFOCUS | WM_CLOSE | WM_ENDSESSION)
            || message == WM_ACTIVATE && wparam as u32 & 0xffff == WA_INACTIVE)
    {
        crate::clipboard::lost_focus(windows::Win32::Foundation::HWND(hwnd));
    }
    #[cfg(feature = "clipboard-kinds")]
    if hwnd == (*sender).hwnd && message == WM_ACTIVATE && wparam as u32 & 0xffff != WA_INACTIVE {
        crate::clipboard::kinds::activated();
    }
    #[cfg(feature = "hints")]
    if hwnd == (*sender).hwnd {
        hints::handle(&*sender, message);
    }
    #[cfg(feature = "surfaces")]
    if hwnd == (*sender).hwnd {
        if let Some(result) = (*sender).composition(message, wparam, lparam) {
            return result;
        }
        (*sender).points(message);
    }
    #[cfg(feature = "custom-sidebar")]
    if hwnd == (*sender).hwnd {
        if let Some(result) = (*sender).sidebar.handle(&*sender, message, wparam, lparam) {
            return result;
        }
    }
    #[cfg(feature = "shell")]
    if hwnd == (*sender).hwnd {
        #[cfg(feature = "pull-refresh")]
        if let Some(result) = pull::handle(&*sender, message, wparam, lparam) {
            return result;
        }
        if let Some(result) = shell::handle(&*sender, message, wparam, lparam) {
            return result;
        }
    }
    #[cfg(feature = "share")]
    if hwnd == (*sender).hwnd && share::handle(&*sender, message, wparam) {
        return 0;
    }
    #[cfg(feature = "text-drag")]
    if hwnd == (*sender).hwnd {
        if let Some(window) = &(*sender).outgoing {
            if window.handle(&*sender, message, wparam, lparam) {
                return 0;
            }
        }
    }
    #[cfg(feature = "button-access")]
    if hwnd == (*sender).hwnd {
        if let Some(result) = access::handle(&*sender, message, wparam, lparam) {
            return result;
        }
    }
    #[cfg(feature = "semantics")]
    if hwnd == (*sender).hwnd {
        if let Some(result) = tree::handle(&*sender, message, wparam, lparam) {
            return result;
        }
    }
    #[cfg(feature = "post-attention")]
    if hwnd == (*sender).hwnd
        && matches!(
            message,
            ATTENTION | WM_SIZE | WM_CLOSE | WM_ENDSESSION | WM_NCDESTROY
        )
    {
        if let Some(slot) = (*sender).targets.attention.clone() {
            let start = message == ATTENTION;
            let act = if start {
                let skip = IsIconic(hwnd) == 0 || GetForegroundWindow() == hwnd;
                slot.lock().unwrap().take(skip)
            } else {
                slot.lock()
                    .unwrap()
                    .resize(message == WM_SIZE && wparam == SIZE_MINIMIZED as usize)
            };
            if act {
                FlashWindowEx(&FLASHWINFO {
                    cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                    hwnd,
                    dwFlags: if start { FLASHW_TRAY } else { FLASHW_STOP },
                    uCount: 1,
                    dwTimeout: 0,
                });
            }
        }
        if message == ATTENTION {
            return 0;
        }
    }
    #[cfg(feature = "before-unload")]
    if hwnd == (*sender).hwnd && closing::handle(&*sender, message) {
        return 0;
    }
    #[cfg(feature = "folder-drop")]
    if message == WM_DROPFILES {
        incoming::receive(hwnd, wparam, (*sender).folders.as_ref());
        return 0;
    }
    if message == CAPTION {
        if let Some(slot) = &(*sender).targets.caption {
            let title = slot.lock().unwrap().take();
            if let Some(title) = title {
                if SetWindowTextW(hwnd, title.as_ptr()) == 0 {
                    PostQuitMessage(1);
                }
            }
        }
        return 0;
    }
    #[cfg(feature = "web")]
    if hwnd == (*sender).hwnd && (*sender).frames.handle(&*sender, message, wparam) {
        return 0;
    }
    #[cfg(feature = "fields")]
    if let Some(result) = (*sender).field_message(hwnd, message, wparam, lparam) {
        return result.unwrap_or_else(|e| {
            eprintln!("Windows input failed: {e}");
            PostQuitMessage(1);
            0
        });
    }
    #[cfg(feature = "tray")]
    if let Some(bar) = (*sender).bar.as_ref().filter(|_| hwnd == (*sender).hwnd) {
        if let Some(result) = bar.handle(&*sender, message, wparam, lparam) {
            return result;
        }
    }
    let tx = (*sender).tx.clone();
    let targets = (*sender).targets.clone();
    #[cfg(feature = "player")]
    if matches!(message, WM_SIZE | WM_CLOSE) || message == WM_ENDSESSION && wparam != 0 {
        transport::minimize(
            &*sender,
            message == WM_SIZE && wparam == SIZE_MINIMIZED as usize,
        );
    }
    #[cfg(feature = "copy-text")]
    let foreground = || in_foreground(hwnd);
    #[cfg(feature = "drops")]
    if message == drops::FAILED {
        drops::report(hwnd, &targets);
        return 0;
    }
    #[cfg(feature = "controls")]
    if message == options::FAILED {
        options::report(hwnd, wparam);
        return 0;
    }
    #[cfg(feature = "controls")]
    if message == options::SHOW {
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        if let Some(mut event) = options::show(hwnd, &targets) {
            #[cfg(feature = "copy-text")]
            if foreground() {
                event.press = Some(targets.copies.lock().unwrap().interval());
            }
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
        }
        return 0;
    }
    #[cfg(feature = "tray")]
    if message == popover::PRESS {
        return popover::press(&targets, wparam as u32, lparam, |mut event| {
            if foreground() {
                event.press = Some(targets.copies.lock().unwrap().interval());
            }
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
        }) as LRESULT;
    }
    #[cfg(feature = "tray")]
    if message == popover::CHANGED {
        if let Some(event) = popover::show(hwnd, &targets, foreground) {
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
        }
        return 0;
    }
    #[cfg(feature = "shortcut-menu")]
    if message == shortcut::SHOW {
        if let Some(mut event) = shortcut::show(hwnd, &targets) {
            #[cfg(feature = "copy-text")]
            if foreground() {
                event.press = Some(targets.copies.lock().unwrap().interval());
            }
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
        }
        return 0;
    }
    #[cfg(feature = "copy-text")]
    match message {
        _ if copies::expires(message, wparam, |focus| holds(hwnd, focus as HWND)) => {
            let mut pending = targets.copies.lock().unwrap();
            pending.cancel();
            #[cfg(feature = "text-export")]
            if message == WM_CLOSE || message == WM_ENDSESSION && wparam != 0 {
                pending.closed = true;
            }
        }
        #[cfg(feature = "text-export")]
        save::PICK | save::FAILED => {
            save::handle(&*sender, message, foreground());
            return 0;
        }
        WRITE => {
            let mut pending = targets.copies.lock().unwrap();
            #[cfg(feature = "tray")]
            let outside = pending.outside();
            #[cfg(not(feature = "tray"))]
            let outside = false;
            let output = pending.take();
            drop(pending);
            match output.and_then(|write| write.for_window(outside || foreground())) {
                Some(copies::Output::Copy(text)) => {
                    let owner = windows::Win32::Foundation::HWND(hwnd);
                    let text = std::iter::once(text.as_str());
                    if let Err(error) = crate::clipboard::write(owner, text) {
                        eprintln!("Windows could not copy text: {error}");
                    }
                }
                #[cfg(feature = "outside")]
                Some(copies::Output::Open(address)) => shell::browse(address),
                #[cfg(feature = "outside")]
                Some(copies::Output::Preview(launch)) => launch(),
                None => (),
            }
            return 0;
        }
        _ => {}
    }
    let post = |input| {
        let event = targets.capture(input);
        #[cfg(feature = "pointers")]
        let event = match input {
            Input::MouseUp(x, y, _) => {
                event.with_speed((*sender).moved.speed((x, y), targets.look.dpi(hwnd)))
            }
            _ => event,
        };
        #[cfg(feature = "forms")]
        let event = match message {
            WM_KEYDOWN | WM_SYSKEYDOWN => event.with_key(crate::key_code(wparam, lparam)),
            _ => event,
        };
        #[cfg(feature = "copy-text")]
        let event = {
            let mut event = event;
            #[cfg(feature = "text-drag")]
            if let (Input::Down(x, y), Some(window)) = (input, &(*sender).outgoing) {
                event.lift = window.down(hwnd, x, y);
            }
            #[cfg(feature = "tray")]
            let typed = matches!(input, Input::Typed(_, _, false));
            #[cfg(not(feature = "tray"))]
            let typed = false;
            let presses = matches!(
                input,
                Input::Up(..) | Input::MouseUp(..) | Input::Stroke(_, _, false)
            );
            if (typed || presses) && foreground() {
                event.press = Some(targets.copies.lock().unwrap().interval());
            }
            event
        };
        // Losing an up or cancel can leave a different control armed.
        if let Err(TrySendError::Full(_)) = tx.try_send(event) {
            PostQuitMessage(2);
        }
    };
    #[cfg(feature = "storage")]
    if hwnd == (*sender).hwnd && (*sender).kept_mutations && wake::wakes(message, wparam) {
        post(Input::Tick);
    }
    #[cfg(feature = "forms")]
    if hwnd == (*sender).hwnd
        && targets.keys.releases
        && message == WM_ACTIVATE
        && wparam as u32 & 0xffff == WA_INACTIVE
    {
        post(Input::KeysLeft);
    }
    #[cfg(feature = "dialog-blur")]
    if hwnd == (*sender).hwnd {
        if let Some(result) =
            targets
                .look
                .blur
                .message(message, wparam, lparam, appearance::read_effects, || {
                    post(Input::EffectsChanged)
                })
        {
            return result;
        }
    }
    #[cfg(feature = "appearance")]
    if hwnd == (*sender).hwnd
        && targets
            .look
            .message(hwnd, message, wparam, (*sender).settings.as_ref())
    {
        post(Input::Tick);
    }
    let x = lparam as i16 as i32;
    let y = (lparam >> 16) as i16 as i32;
    match message {
        WM_CLOSE => post(Input::Close),
        WM_QUERYENDSESSION => return 1,
        #[cfg(feature = "before-unload")]
        WM_ENDSESSION if wparam != 0 && (*sender).guard.is_some() => PostQuitMessage(0),
        WM_ENDSESSION if wparam != 0 => {
            post(Input::Close);
            #[cfg(feature = "storage")]
            finish(hwnd);
        }
        #[cfg(feature = "app-code")]
        PLATFORM_MAIN => {
            (*sender).platform_main.drain(hwnd);
            return 0;
        }
        STOPPED => {
            // The loop of an open menu does not end with the thread's own.
            EndMenu();
            PostQuitMessage(0);
        }
        WM_NCDESTROY => {
            #[cfg(feature = "app-code")]
            (*sender).platform_main.close();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut paint);
            EndPaint(hwnd, &paint);
            // DirectComposition retains the visual across exposure.
            #[cfg(not(feature = "warp"))]
            post(Input::Expose);
        }
        #[cfg(feature = "authored-tests")]
        observations::KEYBOARD => {
            let mut event = targets.capture(Input::Tick);
            event.request = Some(observations::keyboard(&*sender, wparam as u32, lparam));
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
        }
        #[cfg(feature = "authored-tests")]
        observations::HOLD => {
            // Paint what a removed field uncovered. The engine reads the request after that.
            RedrawWindow(hwnd, null(), null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN);
            let mut event = targets.capture(Input::Tick);
            event.request = Some(observations::Request::Hold(wparam));
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
        }
        WM_SIZE if wparam == SIZE_MINIMIZED as usize => post(Input::Size(0, 0)),
        #[cfg(feature = "appearance")]
        appearance::RESCALE => {
            #[cfg(feature = "forms")]
            forms::renew(&targets);
            match client_size(hwnd) {
                // A minimized window is measured when it returns.
                Ok((0, _) | (_, 0)) => (),
                Ok(size) => post(Input::Resize(size, targets.look.dpi(hwnd))),
                Err(_) => PostQuitMessage(1),
            }
        }
        WM_SIZE | WM_DPICHANGED => {
            if message == WM_DPICHANGED && position(hwnd, *(lparam as *const RECT), 0).is_err() {
                PostQuitMessage(1);
                return 0;
            }
            // A DPI change need not resize the client. A nested WM_SIZE
            // may report the same extent and DPI, which dispatch ignores.
            match client_size(hwnd) {
                #[cfg(feature = "appearance")]
                Ok(size) => post(Input::Resize(size, targets.look.dpi(hwnd))),
                #[cfg(not(feature = "appearance"))]
                Ok(size) => post(Input::Resize(size, GetDpiForWindow(hwnd))),
                Err(_) => PostQuitMessage(1),
            }
        }
        WM_LBUTTONDOWN => {
            #[cfg(feature = "slider")]
            (*sender).drag.take();
            #[cfg(feature = "pointers")]
            post(Input::MouseDown(x, y, message_keys()));
            #[cfg(not(feature = "pointers"))]
            post(Input::Down(x, y));
            SetCapture(hwnd);
        }
        // With `pointers`, a slider follows the moves that the elements hear.
        #[cfg(all(feature = "slider", not(feature = "pointers")))]
        WM_MOUSEMOVE if GetCapture() == hwnd => {
            // One replaceable sample per capture. A release carries its own final position.
            let drag = (*sender).drag.borrow().clone();
            let mut sample = drag.lock().unwrap();
            if sample.replace(x).is_none() {
                let mut event = targets.capture(Input::Drag(x));
                event.drag = Some(drag.clone());
                if tx.try_send(event).is_err() {
                    *sample = None;
                }
            }
        }
        WM_LBUTTONUP => {
            const MK_SHIFT: usize = 0x0004;
            const MK_CONTROL: usize = 0x0008;
            let held = Held {
                shift: wparam & MK_SHIFT != 0,
                control: wparam & MK_CONTROL != 0,
                ..message_keys()
            };
            post(Input::MouseUp(x, y, held));
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        #[cfg(feature = "app-windows")]
        WM_MBUTTONDOWN => (*sender).middle.down(&targets, (x, y)),
        #[cfg(feature = "app-windows")]
        WM_MBUTTONUP => {
            let click = (*sender).middle.up((x, y)).map(|click| tx.try_send(click));
            if let Some(Err(TrySendError::Full(_))) = click {
                PostQuitMessage(2);
            }
        }
        WM_CAPTURECHANGED | WM_KILLFOCUS | WM_CANCELMODE => {
            #[cfg(feature = "app-windows")]
            (*sender).middle.cancel();
            #[cfg(feature = "surfaces")]
            if message == WM_KILLFOCUS {
                post(Input::BlurCanvas);
            }
            #[cfg(all(feature = "pointers", feature = "copy-text"))]
            if message != WM_CAPTURECHANGED {
                post(Input::ClearSelection);
            }
            // The press that gave a field the focus goes on in the field.
            #[cfg(all(feature = "pointers", feature = "forms"))]
            let goes_on = {
                let to = match message {
                    WM_KILLFOCUS => wparam as isize,
                    WM_CAPTURECHANGED => lparam,
                    _ => 0,
                };
                let editor = (*sender).children.forms.as_ref();
                editor.is_some_and(|editor| editor.takes_over(to))
            };
            #[cfg(not(all(feature = "pointers", feature = "forms")))]
            let goes_on = false;
            if !goes_on {
                post(Input::Cancel);
            }
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_CONTEXTMENU if wparam == hwnd as usize => {
            if (x, y) == (-1, -1) {
                post(Input::Context(None, message_keys(), PointerType::Mouse));
            } else {
                let mut point = POINT { x, y };
                let mut client = RECT::default();
                if ScreenToClient(hwnd, &mut point) == 0
                    || GetClientRect(hwnd, &mut client) == 0
                    || PtInRect(&client, point) == 0
                {
                    return DefWindowProcW(hwnd, message, wparam, lparam);
                }
                let pointer = crate::turns::pointer(GetMessageExtraInfo() as u32);
                post(Input::Context(
                    Some((point.x, point.y)),
                    message_keys(),
                    pointer,
                ));
            }
        }
        WM_MOUSEWHEEL => {
            let mut point = POINT { x, y };
            if ScreenToClient(hwnd, &mut point) != 0 {
                let delta = (wparam >> 16) as i16 as f32;
                post(Input::Wheel(
                    point.x,
                    point.y,
                    -delta * 48.0 / WHEEL_DELTA as f32,
                ));
            }
        }
        #[cfg(feature = "player")]
        WM_APPCOMMAND if (*sender).media_keys => {
            let Some(key) = playback::media_key(lparam) else {
                return DefWindowProcW(hwnd, message, wparam, lparam);
            };
            if matches!(key, "MediaTrackNext" | "MediaTrackPrevious")
                && targets
                    .playback
                    .as_ref()
                    .is_some_and(|slot| slot.lock().unwrap().navigation().strong_count() != 0)
            {
                return 1;
            }
            let event = targets.capture(Input::Stroke(key, Held::default(), false));
            if let Err(TrySendError::Full(_)) = tx.try_send(event) {
                PostQuitMessage(2);
            }
            return 1;
        }
        #[cfg(feature = "surfaces")]
        WM_KEYUP | WM_SYSKEYUP => {
            if let Some(key) = crate::surfaces::physical(lparam) {
                let held = modifiers();
                let graph = || keys::layout(wparam as u16, held, true).is_some();
                post(crate::surfaces::release(key, held, graph));
            }
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let sample = message_keys();
            let held = Held { locks: 0, ..sample };
            #[cfg(any(feature = "surfaces", feature = "tray"))]
            let typed = keys::typed(hwnd);
            #[cfg(feature = "surfaces")]
            if let Some(key) = crate::surfaces::physical(lparam) {
                let layout = || keys::layout(wparam as u16, held, false);
                post(crate::surfaces::press(key, typed, held, layout));
            }
            let repeat = lparam & (1 << 30) != 0;
            #[cfg(feature = "full-screen")]
            if message == WM_KEYDOWN && held == Held::default() && hwnd == (*sender).hwnd {
                if let Some(screen) = &(*sender).screen {
                    if screen.key(&*sender, wparam as u16, repeat) {
                        return 0;
                    }
                }
            }
            #[cfg(feature = "tray")]
            match typed.filter(|_| held.types()) {
                Some(Value::Character(' ')) | None => {}
                Some(Value::Character(typed)) => {
                    post(Input::Typed(typed, sample, repeat));
                    return 0;
                }
                Some(Value::Name(_)) => return 0,
            }
            #[cfg(feature = "forms")]
            if let Some((name, sample)) = targets.modifier(wparam, lparam, sample) {
                post(Input::Stroke(name, sample, repeat));
            }
            let Some(name) = keys::name(message, wparam as u16, held) else {
                return DefWindowProcW(hwnd, message, wparam, lparam);
            };
            post(Input::Stroke(name, sample, repeat));
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

#[cfg(not(feature = "warp"))]
fn blit(
    hwnd: HWND,
    frame: &Frame,
    pixels: (u32, u32),
    #[cfg(feature = "titlebar")] cutout: Option<&crate::titlebar::Cutout>,
) -> Result<(), String> {
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err(error("GetDC"));
        }
        #[cfg(feature = "titlebar")]
        if let Some(cutout) = cutout {
            cutout.clear(dc);
        }
        let painted = draw_frame(dc, frame, pixels);
        ReleaseDC(hwnd, dc);
        let painted = painted?;
        if !painted && IsIconic(hwnd) == 0 && IsWindowVisible(hwnd) != 0 {
            return Err("could not display the window frame".into());
        }
        #[cfg(feature = "titlebar")]
        if let Some(cutout) = cutout.filter(|_| painted) {
            cutout.tint(hwnd, frame, pixels.0);
        }
    }
    Ok(())
}

/// Copy a full CPU frame to the origin of a window or memory DC. GDI
/// applies the destination clip. A false result means it copied no rows.
///
/// # Safety
/// The caller owns a live DC on this thread for the duration of the call.
pub unsafe fn draw_frame(dc: HDC, frame: &Frame, pixels: (u32, u32)) -> Result<bool, String> {
    retained::pitch(frame.width, frame.height, frame.pixels.len())?;
    let (w, h) = (pixels.0 as i32, pixels.1 as i32);
    if w <= 0 || h <= 0 {
        return Err("invalid destination extent".into());
    }
    // Negative height selects top-down rows. Opaque 0xFFRRGGBB needs no conversion.
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = frame.width as i32;
    info.bmiHeader.biHeight = -(frame.height as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let previous = SetStretchBltMode(dc, COLORONCOLOR);
    if previous == 0 {
        return Err(error("SetStretchBltMode"));
    }
    let rows = StretchDIBits(
        dc,
        0,
        0,
        w,
        h,
        0,
        0,
        frame.width as i32,
        frame.height as i32,
        frame.pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    if SetStretchBltMode(dc, previous) == 0 {
        return Err(error("restore stretch mode"));
    }
    Ok(rows > 0)
}

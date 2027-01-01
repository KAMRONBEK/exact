//! The C boundary of an app on OpenHarmony (LLP 1284). `include/ExactOhos.h` documents it.
mod text;

use exact_core_link::dynamic_window;
use exact_core_plan::StyleColumn;
use exact_linux::frame::Grid;
use exact_linux::paint::Effect;
use exact_linux::worker::Worker;
use exact_linux::{After, Answer, Calls, Key, Rect};
use exact_plan::{Plan, Value};
use exact_scene::{flag, Kind, Role};
use std::cell::RefCell;
use std::ffi::{c_char, c_void, CString};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use text::{Fonts, Labels, Measurer, Wanted};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactOhosText {
    pub bytes: *const c_char,
    pub length: usize,
}

impl ExactOhosText {
    fn of(text: &str) -> Self {
        Self {
            bytes: text.as_ptr().cast(),
            length: text.len(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactOhosRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
pub struct ExactOhosFont {
    pub bytes: *const u8,
    pub length: usize,
    pub index: u32,
}

#[repr(C)]
pub struct ExactOhosField {
    pub node: u32,
    pub text: ExactOhosText,
    pub rect: ExactOhosRect,
    pub secure: bool,
    pub multiline: bool,
}

#[repr(C)]
pub struct ExactOhosButton {
    pub node: u32,
    pub label: ExactOhosText,
}

#[repr(C)]
pub struct ExactOhosDialog {
    pub node: u32,
    pub alert: bool,
    pub title: ExactOhosText,
    pub message: ExactOhosText,
    pub buttons: *const ExactOhosButton,
    pub button_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactOhosShell {
    pub context: *mut c_void,
    pub wake: unsafe extern "C" fn(*mut c_void),
    pub font: unsafe extern "C" fn(*mut c_void, u32, u16, u16, bool, *mut ExactOhosFont) -> bool,
    pub text_input: unsafe extern "C" fn(*mut c_void, *const ExactOhosField),
    pub dialog: unsafe extern "C" fn(*mut c_void, *const ExactOhosDialog) -> bool,
}

impl ExactOhosShell {
    fn font(&self, wanted: Wanted) -> Option<text::Lent> {
        let mut font = ExactOhosFont {
            bytes: std::ptr::null(),
            length: 0,
            index: 0,
        };
        let (character, family) = (wanted.character.into(), wanted.family);
        // SAFETY: The shell gave this function for this context. It lends the bytes until the
        // session closes, and only the session's fonts keep them.
        unsafe {
            let found = (self.font)(
                self.context,
                character,
                family,
                wanted.weight,
                wanted.italic,
                &mut font,
            );
            (found && !font.bytes.is_null()).then(|| {
                let bytes = std::slice::from_raw_parts(font.bytes, font.length);
                (bytes, font.index)
            })
        }
    }
}

/// The shell's `wake`, until the session closes. Workers can hold it for longer.
struct Wake(Mutex<Option<ExactOhosShell>>);

// SAFETY: Only `wake` is called through it, which the shell lets any thread do.
unsafe impl Send for Wake {}
// SAFETY: As above, and the lock lets one thread at a time do it.
unsafe impl Sync for Wake {}

impl Wake {
    fn call(&self) {
        if let Some(shell) = &*self.0.lock().unwrap() {
            // SAFETY: The shell is there, because closing takes it out first.
            unsafe { (shell.wake)(shell.context) }
        }
    }
}

/// The app's script, if it has one.
struct Script(Option<Worker<false>>);

impl Calls for Script {
    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer) {
        match &mut self.0 {
            Some(worker) => worker.call(source, arguments, answer),
            None => ().call(source, arguments, answer),
        }
    }
}

type Host = exact_linux::Host<Script>;

struct App {
    host: Host,
    labels: Labels,
    shell: ExactOhosShell,
    wake: Arc<Wake>,
    origin: Instant,
    foreground: bool,
    /// The shell needs a picture even if nothing changed.
    again: bool,
    spare: Vec<u32>,
    field: Option<(u32, String, Rect)>,
    dialog: Option<(u32, u64)>,
}

/// The layout size of so many pixels, and the map between the two.
fn grid(width: u32, height: u32, scale: f32) -> Result<((u32, u32), Grid), String> {
    let side = |pixels: u32| (pixels as f32 / scale).round() as u32;
    let layout = (side(width), side(height));
    let fits = |side: u32| (1..=16384).contains(&side);
    if ![width, height, layout.0, layout.1].into_iter().all(fits) {
        return Err(format!(
            "no surface is {width} by {height} at scale {scale}"
        ));
    }
    Ok((layout, Grid::new(layout, (width, height))))
}

impl App {
    fn open(
        plan: &[u8],
        script: &[u8],
        shell: ExactOhosShell,
        wake: Arc<Wake>,
        (width, height, scale): (u32, u32, f32),
    ) -> Result<Self, String> {
        let plan = Plan::decode(plan).map_err(|why| format!("the plan: {why:?}"))?;
        let (layout, grid) = grid(width, height, scale)?;
        let script = match script {
            [] => None,
            code => Some(Worker::verified(&plan, code.to_vec(), &[])?),
        };
        let fonts = Fonts::new(Box::new(move |wanted| shell.font(wanted)));
        let fonts = Rc::new(RefCell::new(fonts));
        let mut host = Host::boot_measured(
            plan,
            "/",
            Script(script),
            (),
            layout,
            dynamic_window(StyleColumn::Neutral, true),
            Box::new(Measurer(fonts.clone())),
        )?;
        let origin = host.origin().unwrap_or_else(Instant::now);
        host.lend_clock(Box::new(move || origin.elapsed().as_secs_f64() * 1000.))?;
        let worker = wake.clone();
        host.wake_with(Box::new(move || worker.call()));
        let app = Self {
            host,
            labels: Labels::new(fonts, grid),
            shell,
            wake,
            origin,
            foreground: true,
            again: true,
            spare: Vec::new(),
            field: None,
            dialog: None,
        };
        app.check()?;
        Ok(app)
    }

    fn check(&self) -> Result<(), String> {
        let why = self.labels.fonts.borrow().failure.clone();
        why.map_or(Ok(()), Err)
    }

    fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<(), String> {
        let (layout, grid) = grid(width, height, scale)?;
        self.labels.grid = grid;
        self.again = true;
        self.host.resize(layout)
    }

    fn show(&mut self, foreground: bool) -> Result<(), String> {
        self.foreground = foreground;
        self.again = true;
        if !foreground {
            self.host.touch_cancel();
        }
        self.host.follow_window(foreground, !foreground)
    }

    fn frame(&mut self, pixels: &mut [u8], stride: usize) -> Result<bool, String> {
        if !self.foreground {
            return Ok(false);
        }
        self.host.settle()?;
        self.host
            .wake(self.origin.elapsed().as_secs_f64() * 1000.)?;
        self.tell_dialog();
        if !self.again && !self.host.stale() {
            self.tell_field();
            return Ok(false);
        }
        let spare = std::mem::take(&mut self.spare);
        let host = &self.host;
        let mut painted = host.stage_native(spare, &mut self.labels, |_| Effect::default());
        self.check()?;
        painted.frame.materialize();
        let frame = &painted.frame;
        let row = frame.width as usize * 4;
        let needed = stride.checked_mul(frame.height as usize - 1);
        let needed = needed.and_then(|above| above.checked_add(row));
        if stride < row || needed.is_none_or(|needed| pixels.len() < needed) {
            return Err(format!("{} bytes cannot hold the picture", pixels.len()));
        }
        let rows = frame.pixels.chunks_exact(frame.width as usize);
        for (from, to) in rows.zip(pixels.chunks_mut(stride)) {
            for (argb, rgba) in from.iter().zip(to.as_chunks_mut().0) {
                *rgba = argb.rotate_left(8).to_be_bytes();
            }
        }
        self.spare = self.host.present_recycling(painted)?;
        self.again = false;
        // What changed since the picture before waited until this one was there.
        self.host.settle()?;
        if self.host.stale() {
            self.wake.call();
        }
        self.tell_field();
        Ok(true)
    }

    fn tell_field(&mut self) {
        let host = &self.host;
        let field = host.focused_field().and_then(|node| {
            let (rect, _) = host.field_box(node)?;
            Some((node, host.field_text(node).to_owned(), rect))
        });
        if field == self.field {
            return;
        }
        self.field = field;
        let told = self.field.as_ref().map(|(node, text, rect)| {
            let flags = host
                .snapshot()
                .item(*node)
                .map_or(0, |item| item.node.flags);
            ExactOhosField {
                node: *node,
                text: ExactOhosText::of(text),
                rect: ExactOhosRect {
                    x: rect.x as f32,
                    y: rect.y as f32,
                    width: rect.w as f32,
                    height: rect.h as f32,
                },
                secure: host.companion().node(*node).is_some_and(|meta| meta.secure),
                multiline: flags & flag::FIELDMULTILINE != 0,
            }
        });
        let told = told
            .as_ref()
            .map_or(std::ptr::null(), |field| field as *const _);
        // SAFETY: The shell gave this function for this context, and the field outlives the call.
        unsafe { (self.shell.text_input)(self.shell.context, told) }
    }

    fn tell_dialog(&mut self) {
        let host = &self.host;
        let top = host.dialog_openings().last();
        let top = top.and_then(|(id, opening)| Some((host.dialog_node(id)?, opening)));
        if top == self.dialog {
            return;
        }
        self.dialog = top;
        let shows = |told: *const ExactOhosDialog| {
            // SAFETY: The shell gave this function for this context, and what `told` names outlives
            // the call.
            unsafe { (self.shell.dialog)(self.shell.context, told) }
        };
        let Some((node, _)) = top else {
            self.labels.elsewhere = None;
            shows(std::ptr::null());
            return;
        };
        let scene = host.snapshot();
        let (mut message, mut buttons, mut other) = (String::new(), Vec::new(), false);
        let mut inside = vec![node];
        while let Some(id) = inside.pop() {
            let Some(item) = scene.item(id) else { continue };
            match Kind::of(item.node.kind) {
                _ if scene.display_none(id) => continue,
                Some(Kind::Button | Kind::Pressable) => {
                    buttons.push((id, scene.name(id).unwrap_or_default()));
                    continue;
                }
                Some(Kind::Text) => {
                    if !message.is_empty() {
                        message.push('\n');
                    }
                    message += &scene.name(id).unwrap_or_default();
                    continue;
                }
                Some(Kind::Box) => (),
                _ => other = true,
            }
            inside.extend(item.children.iter().rev());
        }
        let title = scene.name(node).unwrap_or_default();
        let alert = scene.role(node) == Some(Role::Alertdialog) && !other && !buttons.is_empty();
        let buttons = buttons.iter().map(|(node, label)| ExactOhosButton {
            node: *node,
            label: ExactOhosText::of(label),
        });
        let buttons = buttons.collect::<Vec<_>>();
        let shown = shows(&ExactOhosDialog {
            node,
            alert,
            title: ExactOhosText::of(&title),
            message: ExactOhosText::of(&message),
            buttons: buttons.as_ptr(),
            button_count: buttons.len(),
        });
        // Only an alert is all in what the shell was told.
        self.labels.elsewhere = (shown && alert).then_some(node);
        self.again = true;
    }

    fn touch(&mut self, phase: i32, finger: i32, x: f32, y: f32) -> Result<(), String> {
        if !self.foreground {
            return Ok(());
        }
        let (x, y) = self.labels.grid.logical(x as i32, y as i32);
        match phase {
            0 => self.host.touch_down(finger, x, y),
            1 => self.host.touch_move(finger, x, y)?,
            2 => self.host.touch_up(finger)?,
            _ => self.host.touch_cancel(),
        }
        Ok(())
    }
}

/// One app, or why it stopped.
pub struct ExactOhosSession {
    app: Result<App, CString>,
    wake: Arc<Wake>,
}

impl ExactOhosSession {
    fn run<T>(&mut self, turn: impl FnOnce(&mut App) -> Result<T, String>) -> Option<T> {
        match turn(self.app.as_mut().ok()?) {
            Ok(value) => Some(value),
            Err(why) => {
                self.app = Err(reason(why));
                None
            }
        }
    }
}

fn reason(why: String) -> CString {
    CString::new(why.replace('\0', " ")).unwrap_or_default()
}

/// # Safety
/// `bytes` is null or has `length` bytes that nothing changes during `'a`.
unsafe fn slice<'a>(bytes: *const u8, length: usize) -> &'a [u8] {
    match bytes.is_null() {
        true => &[],
        // SAFETY: The caller says so.
        false => unsafe { std::slice::from_raw_parts(bytes, length) },
    }
}

/// # Safety
/// The plan and the script have the lengths given. The functions of `shell` take its context, and
/// both outlive the session.
#[no_mangle]
pub unsafe extern "C" fn exact_ohos_open(
    plan: *const u8,
    plan_length: usize,
    script: *const u8,
    script_length: usize,
    shell: &ExactOhosShell,
    width: u32,
    height: u32,
    scale: f32,
) -> Box<ExactOhosSession> {
    let wake = Arc::new(Wake(Mutex::new(Some(*shell))));
    // SAFETY: The caller says so.
    let (plan, script) = unsafe { (slice(plan, plan_length), slice(script, script_length)) };
    let app = App::open(plan, script, *shell, wake.clone(), (width, height, scale));
    Box::new(ExactOhosSession {
        app: app.map_err(reason),
        wake,
    })
}

#[no_mangle]
pub extern "C" fn exact_ohos_close(session: Option<Box<ExactOhosSession>>) {
    if let Some(session) = session {
        session.wake.0.lock().unwrap().take();
    }
}

#[no_mangle]
pub extern "C" fn exact_ohos_error(session: &ExactOhosSession) -> *const c_char {
    let why = session.app.as_ref().err();
    why.map_or(std::ptr::null(), |why| why.as_ptr())
}

/// # Safety
/// `pixels` has `length` bytes that only this call uses.
#[no_mangle]
pub unsafe extern "C" fn exact_ohos_frame(
    session: &mut ExactOhosSession,
    pixels: *mut u8,
    length: usize,
    stride: usize,
) -> i32 {
    // SAFETY: The caller says so.
    let pixels = match pixels.is_null() {
        true => &mut [],
        false => unsafe { std::slice::from_raw_parts_mut(pixels, length) },
    };
    session
        .run(|app| app.frame(pixels, stride))
        .map_or(-1, i32::from)
}

#[no_mangle]
pub extern "C" fn exact_ohos_next_frame(session: &mut ExactOhosSession) -> f64 {
    let wait = session.run(|app| {
        let due = app.host.deadline().filter(|_| app.foreground);
        Ok(due.map(|due| (due - app.origin.elapsed().as_secs_f64() * 1000.).max(0.)))
    });
    wait.flatten().unwrap_or(-1.)
}

#[no_mangle]
pub extern "C" fn exact_ohos_resize(
    session: &mut ExactOhosSession,
    width: u32,
    height: u32,
    scale: f32,
) {
    session.run(|app| app.resize(width, height, scale));
}

#[no_mangle]
pub extern "C" fn exact_ohos_foreground(session: &mut ExactOhosSession, foreground: bool) {
    session.run(|app| app.show(foreground));
}

#[no_mangle]
pub extern "C" fn exact_ohos_touch(
    session: &mut ExactOhosSession,
    phase: i32,
    finger: i32,
    x: f32,
    y: f32,
) {
    session.run(|app| app.touch(phase, finger, x, y));
}

#[no_mangle]
pub extern "C" fn exact_ohos_back(session: &mut ExactOhosSession) -> bool {
    let after = session.run(|app| app.host.key(Key::Back));
    after.is_some_and(|after| after == After::Stay)
}

/// # Safety
/// `text` has `length` bytes.
#[no_mangle]
pub unsafe extern "C" fn exact_ohos_text(
    session: &mut ExactOhosSession,
    node: u32,
    text: *const c_char,
    length: usize,
    marked: bool,
) {
    // SAFETY: The caller says so.
    let text = unsafe { slice(text.cast(), length) };
    session.run(|app| {
        let text = std::str::from_utf8(text).map_err(|why| format!("the typed text: {why}"))?;
        match marked {
            true => app.host.enter_marked(node, text.into()),
            false => app.host.enter(node, text.into()),
        }
    });
}

#[no_mangle]
pub extern "C" fn exact_ohos_text_end(session: &mut ExactOhosSession, node: u32, submit: bool) {
    session.run(|app| {
        if submit {
            return app.host.submit(node);
        }
        if app.host.focused_field() == Some(node) {
            app.host.set_focus(None);
        }
        Ok(())
    });
}

#[no_mangle]
pub extern "C" fn exact_ohos_press(session: &mut ExactOhosSession, node: u32) {
    session.run(|app| app.host.press(node));
}

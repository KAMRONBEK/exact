//! The one native editor over the focused field (LLP 1271.002 D1 to D3).
//!
//! The painter draws every field. This thread covers the focused field's text
//! with an editor, and keeps the draft and undo history of the others.
use super::{entry::INSTALL, keys, message_keys, Display, Message, Port};
use crate::{
    field::{Control, Copied, Face, FieldHost, Offered},
    forms::{append, Active, Commands, Shown, Style, MOST},
    labels, Fonts,
};
use display::{EditorCommand, Rect};
use exact_windows_editor::{
    draft::Draft,
    tsf::{EditTarget, FontList, HintFace, Line, Parked, Typeface},
    Edit, Field, Top,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

#[derive(Default)]
pub(crate) struct Pending {
    last: Option<Shown>,
    next: Option<(Shown, Vec<EditorCommand>)>,
}

/// Send the editor again. It takes the person's text size when it is placed.
#[cfg(feature = "appearance")]
pub(super) fn renew(targets: &crate::Targets) {
    targets.forms.lock().unwrap().last = None;
}

/// Give the window the editor that the frame just shown needs.
pub(super) fn publish<C: crate::Sources>(
    handle: usize,
    display: &mut Display<C>,
) -> std::result::Result<(), String> {
    let shown = display.forms();
    let mut commands = display.field_commands();
    let mut pending = display.view.targets.forms.lock().unwrap();
    if commands.is_empty() && pending.last.as_ref() == Some(&shown) {
        return Ok(());
    }
    pending.last = Some(shown.clone());
    // A newer frame may reach the window before it installs the last one's commands.
    let earlier = pending.next.take();
    let notify = earlier.is_none();
    if let Some((old, mut kept)) = earlier {
        if let Some((a, b)) = old
            .active
            .zip(shown.active.as_ref())
            .filter(|(a, b)| a.face.field == b.face.field)
        {
            append(&mut kept, commands, a.published == b.published);
            commands = kept;
        }
    }
    pending.next = Some((shown, commands));
    drop(pending);
    if notify {
        #[cfg(feature = "authored-tests")]
        {
            display.view.installs += 1;
        }
        unsafe { PostMessageW(Some(HWND(handle as _)), INSTALL, WPARAM(0), LPARAM(0)) }
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A field the person has edited. A password has no parked document.
struct Kept {
    draft: Draft,
    parked: Option<Saved>,
    /// Where a field of several lines was scrolled to when it was left.
    top: Option<Top>,
}

enum Saved {
    Text(Parked),
    Password(std::ops::Range<usize>),
}

struct Open {
    control: Control,
    active: RefCell<Active>,
    /// What the app asked of the field, until the editor can do it.
    commands: Commands,
    /// The scroll position that the painter was last given.
    top: Cell<Option<Top>>,
    /// Whether the next report brings the caret into view on the page.
    follow: Cell<bool>,
}

/// The answer to the key that the window holds, in `wparam`.
const ANSWER: u32 = WM_APP + 70;

#[derive(Default)]
pub(super) struct Editor {
    /// The key that waits until the page has heard it. The keys after it stay in the queue.
    waits: Cell<Option<super::MSG>>,
    /// The answer to the key being handled, if that key waited. It is not offered again.
    answer: Cell<Option<Offered>>,
    /// The fonts that the app packs.
    fonts: Option<Arc<Fonts>>,
    open: RefCell<Option<Rc<Open>>>,
    kept: RefCell<HashMap<Field, Kept>>,
    /// The window has the focus only while the editor changes.
    moving: Cell<bool>,
    busy: Cell<bool>,
    /// The last press on the page, in case it gives a field the focus.
    click: Cell<Option<(i32, i32)>>,
    /// The field repeats a press that the page has heard.
    #[cfg(feature = "pointers")]
    repeats: Cell<bool>,
    /// The field holds the mouse in a press that the page hears too.
    #[cfg(feature = "pointers")]
    pressed: Cell<bool>,
    /// What the next edit pastes, for a field that hears of it.
    copied: RefCell<Option<Copied>>,
    /// The focused field and its selection when the Edit menu opened.
    #[cfg(feature = "tray")]
    target: Cell<Option<(HWND, EditTarget)>>,
}

struct Window<'a> {
    port: &'a Port,
    editor: &'a Editor,
}

/// Whether one control can show both faces.
fn alike(a: &Face, b: &Face) -> bool {
    let shape = |f: &Face| (f.field, f.read_only, f.secure, f.multiline, f.submit);
    shape(a) == shape(b)
}

/// Whether the control also says the same about them. It is made with these. An open one can
/// change the words of its hint, and another is made when a hint comes or goes.
fn worded(a: &Face, b: &Face) -> bool {
    let hint = |f: &Face| f.placeholder.as_ref().map(|hint| (hint.colour, hint.size));
    let words = |f: &Face| (f.keyboard, f.spellcheck, hint(f));
    words(a) == words(b) && a.label == b.label
}

/// A font of this style at `size`, and the packed fonts that draw it.
fn font(
    style: &Style,
    size: f32,
    fonts: &Option<Arc<Fonts>>,
) -> Result<(labels::Face, Option<FontList>)> {
    let face = labels::Face {
        size,
        weight: style.weight,
        italic: style.italic,
        family: style.family,
        spacing: style.spacing,
        tabular: style.tabular,
        decoration: 0,
    };
    let list = fonts
        .as_ref()
        .map(|fonts| fonts.list(face.family, face.weight, face.italic, face.size))
        .transpose()?;
    Ok((face, list))
}

/// The type of a hint with its own size, as the painter draws it over an idle field.
fn hint_face(line: &Line, active: &Active, fonts: &Option<Arc<Fonts>>) -> Result<Option<HintFace>> {
    let hint = active.face.placeholder.as_ref();
    let Some(size) = hint.and_then(|hint| hint.size) else {
        return Ok(None);
    };
    let (face, list) = font(&active.style, size.into(), fonts)?;
    let height = active.style.line_height;
    let line_box = || labels::line_box(line.factory(), &face, height, list.as_ref());
    Ok(Some(HintFace {
        size: face.size,
        line: active.face.multiline.then(line_box).transpose()?,
        list,
    }))
}

fn typeface(line: &Line, active: &Active, fonts: &Option<Arc<Fonts>>) -> Result<Typeface> {
    let style = &active.style;
    let (face, list) = font(style, style.size, fonts)?;
    let (height, baseline) =
        labels::line_box(line.factory(), &face, style.line_height, list.as_ref())?;
    Ok(Typeface {
        family: face.family(),
        list,
        size: face.size,
        weight: face.weight.into(),
        italic: face.italic,
        spacing: face.spacing,
        tabular: face.tabular,
        height,
        baseline,
        rtl: style.rtl,
        wrap: style.wrap,
    })
}

impl Editor {
    pub fn new(fonts: Option<Arc<Fonts>>) -> Self {
        Self {
            fonts,
            ..Self::default()
        }
    }

    /// Hold the editor through its own callback, which can end in its removal.
    fn current(&self) -> Option<Rc<Open>> {
        self.open.borrow().clone()
    }

    #[cfg(feature = "semantics")]
    pub fn window(&self) -> Option<super::tree::Editor> {
        let open = self.current()?;
        Some(super::tree::Editor {
            window: open.control.hwnd,
            node: open.control.id.node,
            text: open.control.automation().ok(),
        })
    }

    pub unsafe fn message(
        &self,
        port: &Port,
        hwnd: super::HWND,
        msg: u32,
        w: usize,
        l: isize,
    ) -> Option<Result<isize>> {
        let open = self.current();
        if hwnd == port.hwnd {
            return match msg {
                INSTALL => Some(self.install(port).map(|_| 0)),
                ANSWER => Some(self.answered(port, w).map(|_| 0)),
                WM_SETFOCUS if !self.moving.get() => {
                    let _ = SetFocus(Some(open?.control.hwnd));
                    Some(Ok(0))
                }
                WM_LBUTTONDOWN => {
                    let at = (l as i16 as i32, (l >> 16) as i16 as i32);
                    if let Some(open) = open.filter(|o| o.active.borrow().takes(at)) {
                        // The field already has the focus. Only its caret moves.
                        #[cfg(all(feature = "pointers", feature = "copy-text"))]
                        if let Err(error) =
                            port.post_field(port.targets.capture(crate::Input::ClearSelection))
                        {
                            return Some(Err(error));
                        }
                        open.press(at);
                        return Some(Ok(0));
                    }
                    self.click.set(Some(at));
                    None
                }
                _ => None,
            };
        }
        let open = open.filter(|o| o.control.hwnd.0 == hwnd)?;
        // As over a scroll view, the page takes a turn that this text cannot.
        let up = (w >> 16) as i16 > 0;
        if msg == WM_MOUSEWHEEL && open.control.multiline && !open.control.store().scrolls(up) {
            return Some(Ok(DefWindowProcW(
                open.control.hwnd,
                msg,
                WPARAM(w),
                LPARAM(l),
            )
            .0));
        }
        #[cfg(feature = "pointers")]
        if let Err(error) = self.tell(port, &open, msg, w, l) {
            return Some(Err(error));
        }
        let window = Window { port, editor: self };
        let outer = !self.busy.replace(true);
        let result = open.control.handle(&window, msg, WPARAM(w), LPARAM(l));
        if outer {
            self.busy.set(false);
        }
        Some(result.and_then(|v| {
            // A menu over the field can outlast it. Settle the field there now.
            if let Some(open) = self.current().filter(|_| outer) {
                self.finish_edit(port, &open)?;
            }
            Ok(v.0)
        }))
    }

    /// Whether `hwnd` is the field, and the mouse still holds the press that the page heard. The
    /// field takes the mouse over and tells its end, or the window keeps the mouse and does.
    #[cfg(feature = "pointers")]
    pub unsafe fn takes_over(&self, hwnd: isize) -> bool {
        let field = self
            .current()
            .is_some_and(|o| o.control.hwnd.0 as isize == hwnd);
        field && GetKeyState(VK_LBUTTON.0.into()) < 0
    }

    /// Tell the page of a press in the field, which Windows sends to the field alone.
    #[cfg(feature = "pointers")]
    unsafe fn tell(&self, port: &Port, open: &Open, msg: u32, w: usize, l: isize) -> Result<()> {
        use crate::Input;
        let post = |input| port.post_field(port.targets.capture(input));
        let area = open.control.area.get();
        let (x, y) = (
            l as i16 as i32 + area.left,
            (l >> 16) as i16 as i32 + area.top,
        );
        match msg {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if self.repeats.get() => {
                // A released press is over for the page too.
                self.pressed.set(GetKeyState(VK_LBUTTON.0.into()) < 0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                super::shell::begin(port, (x, y));
                self.pressed.set(true);
                post(Input::FieldDown(x, y, super::message_keys()))?;
            }
            WM_MOUSEMOVE if self.pressed.get() => super::shell::follow(port, (x, y), w),
            WM_LBUTTONUP if self.pressed.take() => {
                super::shell::lift(port, (x, y), w);
                post(Input::Lift(x, y, super::message_keys()))?;
            }
            // The field takes the mouse again for its own drag.
            WM_CAPTURECHANGED if l == open.control.hwnd.0 as isize => (),
            WM_CAPTURECHANGED | WM_KILLFOCUS | WM_CANCELMODE if self.pressed.take() => {
                post(Input::Cancel)?;
            }
            _ => (),
        }
        Ok(())
    }

    /// The driver posts to the parent even when the editor holds the mouse.
    /// Dispatch once to the child and count the presentation after its handlers return.
    #[cfg(feature = "authored-tests")]
    pub unsafe fn test_pointer(
        &self,
        port: &Port,
        msg: u32,
        w: usize,
        l: isize,
    ) -> Option<Result<()>> {
        // Posted messages leave the physical mouse alone. An editor installed after
        // the press consults this thread's button state before replaying it.
        if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) {
            let mut state = [0; 256];
            if let Err(error) = GetKeyboardState(&mut state).and_then(|()| {
                state[usize::from(VK_LBUTTON.0)] = if msg == WM_LBUTTONDOWN { 0x80 } else { 0 };
                SetKeyboardState(&state)
            }) {
                return Some(Err(error));
            }
        }
        let open = self.current()?;
        let at = (l as i16 as i32, (l >> 16) as i16 as i32);
        let hwnd = open.control.hwnd;
        match msg {
            WM_LBUTTONDOWN if open.active.borrow().takes(at) => (),
            WM_MOUSEMOVE if w & 1 != 0 && GetCapture() == hwnd => (),
            WM_LBUTTONUP if GetCapture() == hwnd => (),
            _ => return None,
        }
        SendMessageW(hwnd, msg, Some(WPARAM(w)), Some(open.client_point(at)));
        let mut event = port.targets.capture(crate::Input::Tick);
        event.request = Some(super::observations::Request::Delivered);
        Some(port.post_field(event))
    }

    #[cfg(feature = "authored-tests")]
    pub(super) fn test_field(
        &self,
        node: u32,
        focus: super::HWND,
        facts: &mut crate::authored::Native,
    ) -> Option<crate::authored::Edit> {
        let open = self.current()?;
        let control = &open.control;
        let private = control.is_private();
        if control.hwnd.0 == focus {
            if private {
                facts.keyboard = "private";
            } else {
                facts.focused_editor = Some(control.id.node);
            }
        }
        let store = control.store();
        facts.composing = !private && store.is_composing();
        if control.id.node != node {
            return None;
        }
        if !private {
            facts.limit = open.active.borrow().face.max_length;
        }
        Some(crate::authored::Edit {
            private,
            focused: facts.focused_editor == Some(node),
            read_only: store.is_read_only(),
            composing: facts.composing,
            pending: store.has_pending_edits(),
            writable: control.writable(),
        })
    }

    #[cfg(feature = "authored-tests")]
    pub unsafe fn type_text(
        &self,
        port: &Port,
        node: u32,
        field: crate::authored::Edit,
        text: String,
        append: bool,
    ) -> std::result::Result<(), &'static str> {
        field.check()?;
        let open = self
            .current()
            .filter(|open| open.control.id.node == node)
            .ok_or("No native editor was installed for the target.")?;
        let control = &open.control;
        let store = control.store();
        let end = store
            .value()
            .map_err(|_| "The native editor could not read the draft.")?
            .encode_utf16()
            .count() as u32;
        let edit = display::TextReplacement {
            text,
            range: Some([if append { end } else { 0 }, end]),
            selection: display::ReplacementSelection::End,
        };
        let replaced = control
            .replace_range(&Window { port, editor: self }, None, &edit)
            .map_err(|_| "The native editor could not apply the replacement.")?;
        self.finish_edit(port, &open)
            .map_err(|_| "The native editor could not finish the edit.")?;
        if !replaced {
            let limit = open.active.borrow().face.max_length.unwrap_or(MOST as u32);
            return Err(crate::authored::Edit::replacement_failure(
                end, append, &edit.text, limit,
            ));
        }
        Ok(())
    }

    pub unsafe fn key(&self, port: &Port, msg: &super::MSG) -> Result<bool> {
        let Some(open) = self.current().filter(|o| o.control.hwnd.0 == msg.hwnd) else {
            return Ok(false);
        };
        let down = matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN);
        if down {
            self.click.take();
        }
        let window = Window { port, editor: self };
        let control = &open.control;
        let composing = control.store().is_composing();
        let key = MSG {
            hwnd: control.hwnd,
            message: msg.message,
            wParam: WPARAM(msg.wParam),
            lParam: LPARAM(msg.lParam),
            ..Default::default()
        };
        // A text area with nothing to submit leaves Ctrl+Enter to the page.
        let sample = message_keys();
        let held = crate::Held { locks: 0, ..sample };
        let enter = msg.wParam == usize::from(VK_RETURN.0) && held.control && !held.alt;
        let chord = down && enter && !composing && {
            let face = &open.active.borrow().face;
            face.multiline && !face.submit
        };
        if down
            && !composing
            && self.answer.get().is_none()
            && self.offer(port, &open, msg, sample)?
        {
            return Ok(true);
        }
        if down && !composing && self.answer.get().is_none() {
            self.modifier(port, control, msg, sample)?;
        }
        let at = control.store().caret_offset();
        if !chord && control.key(&window, &key)? {
            // An arrow can leave the part of a tall field that the page shows.
            if control.store().caret_offset() != at {
                open.follow.set(true);
            }
            self.finish_edit(port, &open)?;
            return Ok(true);
        }
        if !down || composing {
            return Ok(false);
        }
        let Some(name) = keys::name(msg.message, msg.wParam as u16, held) else {
            return Ok(false);
        };
        // A character arrives as WM_CHAR once the keyboard layout has made it.
        if name.len() == 1 && !held.control && !held.meta {
            return Ok(false);
        }
        control.finish_input(&window)?;
        let repeat = msg.lParam & (1 << 30) != 0;
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        let mut message = self
            .left(port, control.id, name, sample, repeat)
            .with_key(crate::key_code(msg.wParam, msg.lParam));
        // A shortcut presses its button, which can save a file or copy text.
        #[cfg(feature = "copy-text")]
        if !repeat {
            message.press = Some(port.targets.copies.lock().unwrap().interval());
        }
        port.post_field(message)?;
        Ok(true)
    }

    /// Tell the page of a modifier key pressed alone. The editor and its text service get it too. A
    /// password field tells the page of no key that it uses, and Shift types its capitals.
    unsafe fn modifier(
        &self,
        port: &Port,
        control: &Control,
        msg: &super::MSG,
        held: crate::Held,
    ) -> Result<()> {
        let Some((name, held)) = port.targets.modifier(msg.wParam, msg.lParam, held) else {
            return Ok(());
        };
        if control.is_private() {
            return Ok(());
        }
        control.finish_input(&Window { port, editor: self })?;
        let repeat = msg.lParam & (1 << 30) != 0;
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        let mut message = (port.targets)
            .field_key(control.id, name, held, repeat)
            .with_key(crate::key_code(msg.wParam, msg.lParam));
        #[cfg(feature = "copy-text")]
        if !repeat {
            message.press = Some(port.targets.copies.lock().unwrap().interval());
        }
        port.post_field(message)
    }

    /// The message for a key that the editor leaves to the page, which may have heard it already.
    fn left(
        &self,
        port: &Port,
        field: Field,
        key: &'static str,
        held: crate::Held,
        repeat: bool,
    ) -> Message {
        match self.answer.get() {
            Some(Offered::Heard) => port.targets.field_left(field, key, held, repeat),
            _ => port.targets.field_key(field, key, held, repeat),
        }
    }

    /// Hold a key that the page hears before this field. True if the key now waits.
    unsafe fn offer(
        &self,
        port: &Port,
        open: &Open,
        msg: &super::MSG,
        held: crate::Held,
    ) -> Result<bool> {
        let hears = open.active.borrow().captures && !self.waits();
        // The system has the chords with Alt. Those that it leaves go to the page as they are.
        if !hears || msg.message != WM_KEYDOWN {
            return Ok(false);
        }
        let Some(key) = keys::before_field(msg.wParam as u16, held) else {
            return Ok(false);
        };
        let control = &open.control;
        if control.claimed(WPARAM(msg.wParam), LPARAM(msg.lParam))? {
            return Ok(false);
        }
        // The page has the text before this key when it hears the key.
        control.finish_input(&Window { port, editor: self })?;
        let window = port.hwnd as usize;
        let repeat = msg.lParam & (1 << 30) != 0;
        #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
        let mut message = (port.targets)
            .field_offer(control.id, key, held, repeat, move |offered| {
                let answer = WPARAM(offered as usize);
                // It fails only when the window is gone.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), ANSWER, answer, LPARAM(0)) };
            })
            .with_key(crate::key_code(msg.wParam, msg.lParam));
        #[cfg(feature = "copy-text")]
        if !repeat {
            message.press = Some(port.targets.copies.lock().unwrap().interval());
        }
        // A message that cannot be sent answers as well, and that answer must find no key.
        port.post_field(message)?;
        self.waits.set(Some(*msg));
        Ok(true)
    }

    /// Whether a key waits until the page has heard it.
    pub fn waits(&self) -> bool {
        let msg = self.waits.take();
        self.waits.set(msg);
        msg.is_some()
    }

    /// Give the key that waited to the editor, unless the page kept it.
    unsafe fn answered(&self, port: &Port, offered: usize) -> Result<()> {
        let Some(msg) = self.waits.take() else {
            return Ok(());
        };
        let here = self.current().is_some_and(|o| o.control.hwnd.0 == msg.hwnd);
        if offered == Offered::Taken as usize || !here || GetFocus().0 != msg.hwnd {
            return Ok(());
        }
        let heard = offered == Offered::Heard as usize;
        let answer = if heard {
            Offered::Heard
        } else {
            Offered::Unheard
        };
        self.answer.set(Some(answer));
        let taken = self.key(port, &msg);
        self.answer.set(None);
        if !taken? {
            super::TranslateMessage(&msg);
            super::DispatchMessageW(&msg);
            // A program can post keys. Those already in the queue are before the character of
            // this one, which the editor needs first.
            let mut typed = MSG::default();
            let hwnd = Some(HWND(msg.hwnd));
            while PeekMessageW(&mut typed, hwnd, WM_CHAR, WM_DEADCHAR, PM_REMOVE).as_bool() {
                if typed.message == WM_QUIT {
                    PostQuitMessage(typed.wParam.0 as i32);
                    break;
                }
                DispatchMessageW(&typed);
            }
        }
        Ok(())
    }

    /// The Edit menu's commands, and whether the focused field accepts each one now.
    #[cfg(feature = "tray")]
    pub unsafe fn edits(&self, port: &Port) -> Vec<(usize, String, bool)> {
        self.target.take();
        let window = Window { port, editor: self };
        let open = self.current().filter(|open| {
            let ready = open.control.prepare_command(&window);
            ready.unwrap_or(false)
        });
        if let Some(control) = open.as_ref().map(|open| &open.control) {
            let target = control.store().edit_target();
            self.target.set(target.map(|t| (control.hwnd, t)));
        }
        let store = open.as_ref().map(|open| open.control.store());
        let private = open.as_ref().is_some_and(|o| o.control.is_private());
        let store = store.as_ref().map(|s| s.get());
        let items = Control::edit_items(store, private, || window.can_paste());
        // Delete has no key of its own here. The field's menu shows it.
        let items = items.into_iter().filter(|item| item.0 != WM_CLEAR);
        items
            .map(|(id, text, _, on)| (id as usize, text.to_string().unwrap_or_default(), on))
            .collect()
    }

    /// Run a command of the Edit menu, if the field is still as the menu showed it.
    #[cfg(feature = "tray")]
    pub unsafe fn edit(&self, port: &Port, id: u32) -> Result<()> {
        let (Some(open), Some((hwnd, target))) = (self.current(), self.target.take()) else {
            return Ok(());
        };
        let (window, control) = (Window { port, editor: self }, &open.control);
        let same = || control.hwnd == hwnd && control.store().edit_target() == Some(target);
        control.menu_with(&window, LPARAM(-1), |_, _| if same() { id } else { 0 })?;
        self.finish_edit(port, &open)
    }

    /// The window has already stopped handling messages.
    pub unsafe fn destroy(&self) {
        if let Some(open) = self.open.take() {
            SetWindowLongPtrW(open.control.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(open.control.hwnd);
        }
    }

    unsafe fn install(&self, port: &Port) -> Result<()> {
        let next = port.targets.forms.lock().unwrap().next.take();
        let Some((
            Shown {
                mounted,
                mut active,
            },
            mut commands,
        )) = next
        else {
            return Ok(());
        };
        let parent = HWND(port.hwnd);
        let focus = GetFocus();
        let mut current = self.current();
        let ours = focus == parent || current.as_ref().is_some_and(|o| o.control.hwnd == focus);
        let same = match (&current, &mut active) {
            (Some(open), Some(next)) => {
                let shown = open.active.borrow();
                let reworded = !worded(&shown.face, &next.face);
                // Another control would end the composition. The frame that
                // follows it still finds the old words here.
                let composing = open.control.store().is_composing();
                if reworded && composing {
                    let old = shown.face.clone();
                    next.face.keyboard = old.keyboard;
                    next.face.spellcheck = old.spellcheck;
                    next.face.placeholder = old.placeholder;
                    next.face.label = old.label;
                }
                alike(&shown.face, &next.face) && (composing || !reworded)
            }
            _ => false,
        };
        // New words need another editor, and the person keeps their place in it.
        let mut renewed = false;
        if !same {
            if let Some(open) = current.take() {
                if let Some(next) = active.as_ref() {
                    let old = open.active.borrow();
                    renewed = next.face.field == open.control.id;
                    if alike(&old.face, &next.face) {
                        commands = open
                            .commands
                            .renew(commands, old.published == next.published);
                    }
                }
                self.close(port, &open)?;
            }
        }
        self.kept
            .borrow_mut()
            .retain(|field, _| mounted.contains(field));
        let Some(active) = active else {
            return Ok(());
        };
        let opened = current.is_none();
        let open = match current {
            Some(open) => open,
            None => self.open(port, active.clone())?,
        };
        // The page is laid out for the person's text size, so the editor draws at it.
        #[cfg(feature = "appearance")]
        open.control
            .store()
            .set_text_scale(port.targets.look.text_scale())?;
        open.place(&active, same, &self.fonts)?;
        open.control.set_limit(active.face.max_length);
        open.control
            .store()
            .set_writing_suggestions(active.writing_suggestions)?;
        if open.active.borrow().published != active.published {
            open.commands.forget_places();
        }
        open.commands.held.set(true);
        open.active.replace(active);
        if !self.busy.get() {
            self.settle(port, &open)?;
        }
        if opened && open.active.borrow().face.multiline {
            let store = open.control.store();
            match open.top.get() {
                Some(top) => store.scroll_to(top)?,
                // Typing goes on after a write that also changed the words.
                None if renewed => (),
                // The caret of a text that is new here starts where the reader does.
                None => {
                    store.select_span(0..0)?;
                    store.scroll_to(Top::default())?;
                }
            }
        }
        if ours && GetFocus() != open.control.hwnd {
            let _ = SetFocus(Some(open.control.hwnd));
        }
        // A field can also have the focus for another reason, and be at that place later.
        let pressed = open.active.borrow().pressed;
        let click = pressed.filter(|_| self.click.get() == pressed);
        if click.is_some() {
            self.click.take();
        }
        if let Some(at) = click.filter(|&at| open.active.borrow().takes(at)) {
            #[cfg(feature = "pointers")]
            self.repeats.set(true);
            open.press(at);
            #[cfg(feature = "pointers")]
            self.repeats.set(false);
        }
        open.commands
            .install(commands, open.control.store().is_composing());
        // An app write is painted by now, and no message to the editor has to follow.
        if !self.busy.get() {
            self.report(port, &open)?;
        }
        Ok(())
    }

    unsafe fn open(&self, port: &Port, active: Active) -> Result<Rc<Open>> {
        port.children.register()?;
        let face = Face {
            initial: "".into(),
            ..active.face.clone()
        };
        let control = Control::new(HWND(port.hwnd), &face, 0, Line::interactive)?;
        control.line.set_form_contrast(active.high_contrast);
        control
            .store()
            .set_typeface(Some(typeface(&control.line, &active, &self.fonts)?))?;
        let hint = hint_face(&control.line, &active, &self.fonts)?;
        control.line.set_hint_face(hint);
        let hwnd = control.hwnd;
        let open = Rc::new(Open {
            control,
            active: RefCell::new(active),
            commands: Commands::default(),
            top: Cell::default(),
            follow: Cell::default(),
        });
        let field = face.field;
        let (text, parked, top) = {
            let mut kept = self.kept.borrow_mut();
            let kept = kept.entry(field).or_insert_with(|| Kept {
                draft: Draft::new(field, &open.active.borrow().published),
                parked: None,
                top: None,
            });
            // Text that the app wrote since is shown from its start.
            let published = &open.active.borrow().published;
            let stays = kept.draft.serial() == published.serial || kept.draft.restores(published);
            let top = kept.top.filter(|_| stays);
            (kept.draft.text(), kept.parked.take(), top)
        };
        if face.secure {
            let end = text.encode_utf16().count();
            open.control.rewrite(&text, end)?;
            if let Some(Saved::Password(range)) = parked {
                open.control.restore_mask(range)?;
            }
        } else {
            let parked = match parked {
                Some(Saved::Text(parked)) => parked,
                _ => Parked::new(field, &text).map_err(|_| E_INVALIDARG)?,
            };
            open.control.store().resume(parked);
        }
        open.control.set_limit(face.max_length);
        open.top.set(top);
        self.open.replace(Some(open.clone()));
        SetLastError(WIN32_ERROR(0));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, port as *const Port as isize);
        if GetLastError().is_err() {
            return Err(Error::from_thread());
        }
        Ok(open)
    }

    /// Finish the text service while the editor still receives messages.
    unsafe fn close(&self, port: &Port, open: &Open) -> Result<()> {
        let control = &open.control;
        if GetFocus() == control.hwnd {
            self.moving.set(true);
            let _ = SetFocus(Some(HWND(port.hwnd)));
            self.moving.set(false);
        }
        control.finish_input(&Window { port, editor: self })?;
        self.open.take();
        let saved = if open.active.borrow().face.secure {
            Saved::Password(control.store().selection())
        } else {
            Saved::Text(control.store().park()?)
        };
        if let Some(kept) = self.kept.borrow_mut().get_mut(&control.id) {
            kept.parked = Some(saved);
            kept.top = Some(open.top.get().unwrap_or_default());
        }
        SetWindowLongPtrW(control.hwnd, GWLP_USERDATA, 0);
        DestroyWindow(control.hwnd)
    }

    /// Give the editor the engine's answer. A composition holds it back.
    unsafe fn settle(&self, port: &Port, open: &Open) -> Result<()> {
        // The field can have lost its editor while a menu was open over it.
        let live = self.current().is_some_and(|now| std::ptr::eq(&*now, open));
        if !live {
            return Ok(());
        }
        let composing = open.control.store().is_composing();
        if !open.commands.can_settle(composing) {
            return Ok(());
        }
        let window = Window { port, editor: self };
        open.control.finish_input(&window)?;
        if !open.control.writable() {
            return Ok(());
        }
        if !open.commands.held.take() {
            return Ok(());
        }
        let limit = open.active.borrow().face.max_length;
        let mut written = match self.kept.borrow_mut().get_mut(&open.control.id) {
            Some(kept) => {
                let typed = kept.draft.waits();
                let limit = limit.map_or(usize::MAX, |n| n as usize);
                kept.draft
                    .receive(&open.active.borrow().published, limit)
                    .map(|w| (w, typed))
            }
            None => None,
        };
        if let Some((written, typed)) = &mut written {
            match written.restored.take() {
                Some(selection) => open.control.take_back(&written.text, selection)?,
                None => {
                    open.control.rewrite(&written.text, written.caret)?;
                    // The engine shows a written text from its start.
                    open.top.take();
                }
            }
            // The report that followed the edit has the old serial. The page stays
            // where it is when the app writes on its own.
            if *typed {
                open.follow.set(true);
            }
            open.control.set_limit(limit);
            if let Some(sent) = written.sent.take() {
                port.post_field(port.targets.draft(sent))?;
            }
            if written.submit {
                window.submit(open.control.id, 0, 0)?;
            }
        }
        #[cfg(feature = "field-decorations")]
        {
            let active = open.active.borrow();
            let runs = active.decorations.as_deref().unwrap_or_default();
            let (text, runs) = crate::forms::decorations::replay(
                &active.published.text,
                written.as_ref().map(|(w, _)| w.text.as_str()),
                runs,
            );
            open.control.store().decorate(text, runs)?;
        }
        Ok(())
    }

    /// Apply the app's answer before reporting the painted caret and scroll position.
    unsafe fn finish_edit(&self, port: &Port, open: &Open) -> Result<()> {
        self.settle(port, open)?;
        self.report(port, open)
    }

    /// Run the app's commands on the text that the app gave them for.
    unsafe fn obey(&self, port: &Port, open: &Open) -> Result<()> {
        // A menu can pump INSTALL while the editor is busy. Wait for
        // its draft to settle before consuming the matching commands.
        if !open.commands.ready() {
            return Ok(());
        }
        let current = self
            .kept
            .borrow()
            .get(&open.control.id)
            .is_some_and(|kept| {
                !kept.draft.waits() && kept.draft.serial() == open.active.borrow().published.serial
            });
        if !current {
            open.commands.forget_places();
        }
        let control = &open.control;
        if GetFocus() != control.hwnd || !control.writable() {
            return Ok(());
        }
        open.commands.obey(
            &open.follow,
            |offsets, backward| control.select_range(offsets, backward),
            |edit| {
                // `maxlength` limits the person, not the app.
                control.set_limit(Some(MOST as u32));
                let window = Window { port, editor: self };
                let replaced = control.replace_range(&window, None, edit);
                control.set_limit(open.active.borrow().face.max_length);
                replaced
            },
            |_words| {
                #[cfg(feature = "field-markdown")]
                return control.toolbar(&Window { port, editor: self }, _words);
                #[cfg(not(feature = "field-markdown"))]
                Ok(false)
            },
        )
    }

    /// Tell the painter where a field of several lines is scrolled to. Tell an app that points at
    /// text how far a single line is scrolled.
    unsafe fn report(&self, port: &Port, open: &Open) -> Result<()> {
        self.obey(port, open)?;
        if !open.control.multiline && !open.active.borrow().points {
            return Ok(());
        }
        let store = open.control.store();
        let Some(top) = store.top()? else {
            return Ok(());
        };
        let caret = if open.follow.replace(false) && open.control.multiline {
            store.field_caret()?
        } else {
            None
        };
        if caret.is_none() && top == open.top.get().unwrap_or_default() {
            return Ok(());
        }
        let field = open.control.id;
        if let Some(kept) = self.kept.borrow().get(&field) {
            open.top.set(Some(top));
            let serial = kept.draft.serial();
            port.post_field(port.targets.field_scroll(field, serial, top, caret))?;
        }
        Ok(())
    }
}

/// Show only `clip` of the window at `area`, without what the page draws over it.
pub(super) unsafe fn cut(hwnd: HWND, area: Rect, clip: Rect, covers: &[Rect]) -> Result<()> {
    let part = |r: Rect| {
        let (x, y) = (r.x - area.x, r.y - area.y);
        CreateRectRgn(x, y, x + r.w, y + r.h)
    };
    let region = part(clip);
    for &cover in covers {
        let cover = part(cover);
        CombineRgn(Some(region), Some(region), Some(cover), RGN_DIFF);
        let _ = DeleteObject(cover.into());
    }
    // The window owns the region from here.
    if SetWindowRgn(hwnd, Some(region), true) == 0 {
        let _ = DeleteObject(region.into());
        return Err(E_FAIL.into());
    }
    Ok(())
}

impl Active {
    /// Whether a press here belongs to this field.
    fn takes(&self, (x, y): (i32, i32)) -> bool {
        self.outer.contains(x, y) && !self.covers.iter().any(|r| r.contains(x, y))
    }
}

impl Open {
    fn client_point(&self, (x, y): (i32, i32)) -> LPARAM {
        let area = self.control.area.get();
        let (x, y) = (x - area.left, y - area.top);
        LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize)
    }

    /// Repeat a press that landed beside the text, so that a drag selects too.
    unsafe fn press(&self, at: (i32, i32)) {
        let at = self.client_point(at);
        const MK_SHIFT: usize = 4;
        let held = usize::from(GetKeyState(VK_SHIFT.0.into()) < 0) * MK_SHIFT;
        let hwnd = self.control.hwnd;
        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(held)), Some(at));
        if GetKeyState(VK_LBUTTON.0.into()) >= 0 {
            SendMessageW(hwnd, WM_LBUTTONUP, Some(WPARAM(held)), Some(at));
        }
    }

    unsafe fn place(&self, next: &Active, placed: bool, fonts: &Option<Arc<Fonts>>) -> Result<()> {
        let control = &self.control;
        let hwnd = control.hwnd;
        let now = self.active.borrow();
        let area = next.face.area;
        let colors = next.face.contrast();
        control.line.set_caret_colour(next.caret_colour)?;
        let recolor = now.caret_colour != next.caret_colour
            || control.line.contrast() != colors
            || now.high_contrast != next.high_contrast;
        control.line.set_form_contrast(next.high_contrast);
        control.line.set_contrast(colors);
        if now.style != next.style {
            control
                .store()
                .set_typeface(Some(typeface(&control.line, next, fonts)?))?;
            control
                .line
                .set_hint_face(hint_face(&control.line, next, fonts)?);
        }
        if !placed || (now.face.area, now.clip, &now.covers) != (area, next.clip, &next.covers) {
            cut(hwnd, area, next.clip, &next.covers)?;
        }
        let bounds = RECT {
            left: area.x,
            top: area.y,
            right: area.x + area.w,
            bottom: area.y + area.h,
        };
        if control.area.replace(bounds) != bounds || !placed {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(hwnd, None, area.x, area.y, area.w, area.h, flags)?;
        }
        if recolor {
            control.invalidate(WM_SIZE)?;
        }
        control.set_hint(next.face.placeholder.as_ref())
    }
}

impl Window<'_> {
    /// Enter and a paste let the app copy text, as a press on its button does.
    #[cfg_attr(not(feature = "copy-text"), allow(unused_mut))]
    fn pressed(&self, mut message: Message) -> Message {
        #[cfg(feature = "copy-text")]
        {
            message.press = Some(self.port.targets.copies.lock().unwrap().interval());
        }
        message
    }
}

impl FieldHost for Window<'_> {
    fn closing(&self) -> bool {
        self.port.closing()
    }

    fn composition_start(&self, field: Field) -> Result<()> {
        let serial = self
            .editor
            .kept
            .borrow()
            .get(&field)
            .ok_or(E_UNEXPECTED)?
            .draft
            .serial();
        self.port
            .post_field(self.port.targets.composition_start(field, serial))
    }

    fn edit(&self, edit: Edit) -> Result<()> {
        let (field, composing) = (edit.field, edit.composing);
        let copied = self.editor.copied.take();
        let sent = {
            let mut kept = self.editor.kept.borrow_mut();
            let kept = kept.get_mut(&field).ok_or(E_UNEXPECTED)?;
            match copied {
                Some(_) => kept.draft.paste(edit),
                None => kept.draft.record(edit),
            }
        };
        if let Some(open) = self.editor.current() {
            open.follow.set(true);
        }
        let targets = &self.port.targets;
        self.port.post_field(match copied {
            Some(copied) => self.pressed(targets.paste(field, copied, Some(sent))),
            None => targets.field_input(sent, composing),
        })
    }

    fn hears_paste(&self) -> Option<bool> {
        self.editor.current()?.active.borrow().pastes
    }

    fn pasting(&self, copied: Copied) {
        self.editor.copied.replace(Some(copied));
    }

    fn pasted(&self, field: Field) -> Result<()> {
        let Some(copied) = self.editor.copied.take() else {
            return Ok(());
        };
        let message = self.port.targets.paste(field, copied, None);
        self.port.post_field(self.pressed(message))
    }

    fn submit(&self, field: Field, displayed: u64, _: u64) -> Result<()> {
        let revision = match self.editor.kept.borrow_mut().get_mut(&field) {
            Some(kept) => kept.draft.submit(),
            None => return Ok(()),
        };
        let message = self.port.targets.submit(field, displayed, revision);
        self.port.post_field(self.pressed(message))
    }

    unsafe fn focused(&self, _: HWND) -> Result<()> {
        // The page gave this field the focus before the editor existed.
        #[cfg(feature = "semantics")]
        super::tree::entered(self.port);
        Ok(())
    }

    unsafe fn reveal_area(&self, _: RECT, _: Option<bool>) -> Result<()> {
        // The page scrolls to a field that is edited out of view.
        Ok(())
    }

    unsafe fn traverse(&self, _: HWND, shift: bool, key: LPARAM) -> Result<()> {
        let Some(open) = self.editor.current() else {
            return Ok(());
        };
        let held = crate::Held {
            shift,
            locks: message_keys().locks,
            ..Default::default()
        };
        let repeat = key.0 & (1 << 30) != 0;
        let message = (self.editor)
            .left(self.port, open.control.id, "Tab", held, repeat)
            .with_key(crate::key_code(VK_TAB.0.into(), key.0));
        self.port.post_field(message)
    }

    unsafe fn install(&self) -> Result<()> {
        self.editor.install(self.port)
    }
}

#[cfg(all(test, feature = "authored-tests"))]
mod tests {
    struct Page;

    impl crate::Calls for Page {
        fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
            ().call(source, args, answer);
        }
    }

    impl crate::Sources for Page {
        const NAMES: &'static [&'static str] = &[];
        const FORMS: bool = true;
    }

    /// The page keeps its version, so the driver could copy an editor that is about to leave.
    #[test]
    fn a_change_of_focus_counts_the_message_that_moves_the_editor() {
        let source = r#"component App:
  state words = ""
  view:
    input value=words width=100 height=30 aria-label="Words"
"#;
        let plan = contract::compile(source).unwrap();
        let mut display = crate::Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap();
        let mut counts = |input| {
            let message = display.targets().capture(input);
            display.deliver(message, |frame, _| Ok(frame)).unwrap();
            // Without a window, Windows posts the message to this thread.
            super::publish(0, &mut display).unwrap();
            // The window takes what it was told to show.
            display.view.targets.forms.lock().unwrap().next.take();
            let version = &display.view.targets.version;
            let version = version.load(std::sync::atomic::Ordering::Acquire);
            (version, display.view.installs)
        };
        let (version, installs) = counts(crate::Input::Expose);
        let tab = || crate::Input::Stroke("Tab", Default::default(), false);
        assert_eq!(counts(tab()), (version, installs + 1));
        assert_eq!(counts(crate::Input::Tick), (version, installs + 1));
    }
}

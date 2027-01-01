//! The app's Vulkan canvases. Each generation owns its thread and its return channel (LLP 1009).
pub(crate) mod composition;
#[cfg(any(windows, test))]
pub(crate) mod imm;
#[cfg(any(windows, test))]
mod keys;
use super::{Host, Input, Sources};
use display::surface_worker as thread;
use display::{frame::Grid, Picture};
#[cfg(any(windows, test))]
pub(super) use keys::{physical, press, release};
use std::sync::{mpsc, Arc};
use thread::{Inbox, Input as Pass, Key, Output, Point, Said};

type Wake = Arc<dyn Fn() + Send + Sync>;

enum Reply {
    Caret([f32; 3]),
    Words(Said),
    Picture(Picture),
    #[cfg(feature = "authored-tests")]
    Report(thread::Report),
}

struct Out {
    name: String,
    send: mpsc::Sender<Reply>,
    wake: Wake,
}

impl Out {
    fn send(&self, said: Reply) {
        if self.send.send(said).is_ok() {
            (self.wake)();
        }
    }
}
impl Output for Out {
    fn name(&self) -> &str {
        &self.name
    }

    fn say(&self, said: Said) {
        self.send(Reply::Words(said));
    }

    #[cfg(feature = "authored-tests")]
    fn report(&self, report: thread::Report) {
        self.send(Reply::Report(report));
    }

    fn picture(&self, width: u32, height: u32, rgba: &[u8]) {
        let pixels = rgba
            .chunks_exact(4)
            .map(|p| u32::from_be_bytes([p[0], p[1], p[2], 255]))
            .collect();
        self.send(Reply::Picture(Picture {
            width,
            height,
            pixels,
        }));
    }

    fn describe(&self, _text: String) {
        // The Windows accessibility tree uses the canvas's aria-label.
    }

    fn caret(&self, place: [f32; 3]) {
        self.send(Reply::Caret(place));
    }
}

struct Live {
    node: u32,
    generation: u32,
    name: String,
    args: Vec<u8>,
    inbox: Arc<Inbox>,
    replies: mpsc::Receiver<Reply>,
    text: Option<Box<composition::Text>>,
    focused: bool,
    shown: bool,
    captured: bool,
    last: Option<Point>,
    keys: Vec<&'static str>,
    pans: u32,
    pending: bool,
    ended: bool,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.inbox.close();
    }
}

impl Live {
    fn focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !focused {
            self.cancel();
            for code in self.keys.drain(..) {
                self.inbox.push(Pass::Key(Key::up(code, 0)));
            }
        }
        self.inbox.push(Pass::Focus(focused));
    }

    fn leave(&mut self, cancel: bool) {
        if let Some(mut p) = self.last.take() {
            p.phase = if cancel { 3 } else { 5 };
            self.inbox.push(Pass::Point(p));
        }
        self.captured = false;
    }
}

#[cfg(feature = "outside")]
fn reader((folder, grants): (std::path::PathBuf, String)) -> thread::OpenFile {
    Arc::new(move |name| {
        exact_fs::open_granted_file(&folder, &grants, name).map_err(|error| match error {
            exact_fs::FsError::Denied { .. } => thread::FileError::Denied,
            _ => thread::FileError::Unavailable,
        })
    })
}

pub(super) struct Canvases {
    open_file: Option<thread::OpenFile>,
    library: Option<super::SurfaceLibrary>,
    minimized: bool,
    /// The flags of [`Input::Pointing`].
    pointing: u8,
    live: Vec<Live>,
    /// What each canvas of the case reported last, by its mount. It outlives the canvas, which
    /// the page can take away when it fails.
    #[cfg(feature = "authored-tests")]
    reports: Vec<((u32, u32), String, thread::Report)>,
    #[cfg(feature = "canvas-capture")]
    pub(super) writer: super::canvas_capture::Writer,
    wake: Wake,
}

impl Canvases {
    pub fn new(wake: Wake, calls: &impl Sources) -> Self {
        Self {
            library: calls.surface_library(),
            #[cfg(feature = "outside")]
            open_file: calls
                .preview_files()
                .filter(|(_, grants)| !grants.is_empty())
                .map(reader),
            #[cfg(not(feature = "outside"))]
            open_file: None,
            minimized: false,
            pointing: 0,
            live: Vec::new(),
            #[cfg(feature = "authored-tests")]
            reports: Vec::new(),
            #[cfg(feature = "canvas-capture")]
            writer: super::canvas_capture::Writer::new(calls.capture_files(), wake.clone()),
            wake,
        }
    }

    fn mount(
        &self,
        node: u32,
        generation: u32,
        name: String,
        args: Vec<u8>,
        pans: u32,
    ) -> (Live, Out) {
        let mut inbox = Inbox::default();
        inbox.open_file = self.open_file.clone();
        let inbox = Arc::new(inbox);
        inbox.push(Pass::Args(args.clone()));
        let (send, replies) = mpsc::channel();
        let out = Out {
            name: name.clone(),
            send,
            wake: self.wake.clone(),
        };
        let live = Live {
            node,
            generation,
            name,
            args,
            inbox,
            replies,
            pans,
            text: None,
            focused: false,
            shown: false,
            captured: false,
            last: None,
            keys: Vec::new(),
            pending: false,
            ended: false,
        };
        (live, out)
    }

    #[cfg(feature = "canvas-capture")]
    pub(super) fn read(
        &self,
        node: u32,
        generation: u32,
    ) -> Option<mpsc::Receiver<thread::Snapshot>> {
        self.live
            .iter()
            .find(|live| {
                live.shown && !live.ended && (live.node, live.generation) == (node, generation)
            })?
            .inbox
            .snapshot()
    }

    pub fn drain<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        mut log: impl std::io::Write,
    ) -> Result<(), String> {
        #[cfg(feature = "canvas-capture")]
        self.writer.drain(host)?;
        for live in &mut self.live {
            let (node, generation) = (live.node, live.generation);
            if host
                .surface_engine()
                .surface_name(node, generation)
                .is_none()
            {
                continue;
            }
            while let Ok(said) = live.replies.try_recv() {
                match said {
                    Reply::Caret(place) => {
                        live.text.get_or_insert_with(Default::default).caret = place;
                        continue;
                    }
                    #[cfg(feature = "authored-tests")]
                    Reply::Report(report) => {
                        keep(&mut self.reports, (node, generation), &live.name, report);
                        continue;
                    }
                    Reply::Picture(picture) => {
                        host.surface_picture(node, generation, Some(picture));
                        live.pending = true;
                    }
                    Reply::Words(Said::Record(json)) => {
                        let set = host
                            .surface_engine()
                            .set_surface_record(&live.name, Some(&json));
                        thread::report_record(&live.name, set, &mut log);
                    }
                    Reply::Words(Said::Message(message)) => host.surface_engine().surface_event(
                        node,
                        generation,
                        false,
                        &message.text,
                    )?,
                    Reply::Words(Said::Failed(why)) => {
                        live.ended = true;
                        live.inbox.close();
                        live.focus(false);
                        if host.focus() == Some(node) {
                            host.set_focus(None);
                        }
                        if live.captured {
                            host.pointer_cancel()?;
                        }
                        live.leave(true);
                        let _ = writeln!(log, "exact: surface {}: {why}", live.name);
                        host.surface_engine()
                            .surface_event(node, generation, true, &why)?;
                    }
                }
                host.settle()?;
            }
        }
        Ok(())
    }

    pub fn sync<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        pixels: (u32, u32),
        client: (u32, u32),
    ) -> Result<(), String> {
        let shown = host.shown_surfaces();
        self.live.retain(|live| {
            let keep = shown
                .iter()
                .any(|(node, generation, ..)| (*node, *generation) == (live.node, live.generation));
            if !keep {
                host.surface_picture(live.node, live.generation, None);
            }
            keep
        });
        let grid = Grid::new(host.size(), pixels);
        for (node, generation, name, args) in shown {
            let place = host
                .presented()
                .and_then(|p| p.controls.iter().find(|c| c.node == node))
                .copied();
            let live = if let Some(live) = self.live.iter_mut().find(|l| l.node == node) {
                if args != live.args {
                    live.inbox.push(Pass::Args(args.clone()));
                    live.args = args;
                }
                live
            } else {
                let pans = host
                    .surface_engine()
                    .surface_pans(node, generation)
                    .unwrap_or(0);
                let (live, out) = self.mount(node, generation, name, args, pans);
                let worker = live.inbox.clone();
                if self.live.iter().filter(|l| !l.ended).count() >= 4 {
                    #[cfg(feature = "authored-tests")]
                    out.report(thread::Report::failed("module", "limit"));
                    out.say(Said::Failed(format!(
                        "At most 4 app surfaces can be mounted at a time. Remove one before showing {:?}.",
                        live.name
                    )));
                } else if let Some(library) = self.library.clone() {
                    std::thread::Builder::new()
                        .spawn(move || {
                            // SAFETY: The worker holds the verified file open against replacement.
                            unsafe { thread::run(&library.0, || Ok(()), worker, out) }
                        })
                        .map_err(|e| e.to_string())?;
                } else {
                    #[cfg(feature = "authored-tests")]
                    out.report(thread::Report::failed("module", "missing"));
                    out.say(Said::Failed(
                        "The program has no verified surface.dll.".into(),
                    ));
                }
                self.live.push(live);
                self.live.last_mut().unwrap()
            };
            if live.ended {
                if host.focus() == Some(node) {
                    host.set_focus(None);
                }
                continue;
            }
            let visible = place.filter(|c| !self.minimized && !c.rect.intersect(c.clip).is_empty());
            if live.shown && visible.is_none() {
                live.leave(live.captured);
                live.focus(false);
            }
            if live.shown != visible.is_some() {
                live.shown = visible.is_some();
                live.inbox.push(Pass::Show(live.shown));
            }
            let types = host
                .companion()
                .nodes
                .get(&node)
                .and_then(|m| m.preferences.as_ref())
                .and_then(|p| p.input_mode.as_deref())
                .is_some_and(|m| m.eq_ignore_ascii_case("text"));
            live.accepts_text(types);
            live.focus(live.shown && host.focus() == Some(node));
            if let Some(place) = visible {
                let rect = grid.rect(place.rect);
                if let Some(text) = live.text.as_mut().filter(|t| t.enabled) {
                    // The software frame can be stretched to fit the client.
                    let client = Grid::new(host.size(), client);
                    let origin = client.rect(place.rect);
                    text.place(origin.x, origin.y, client.scale());
                }
                if rect.w > 0 && rect.h > 0 {
                    live.inbox
                        .resize(([rect.w as u32, rect.h as u32], grid.scale().0));
                }
            } else {
                live.inbox.suspend();
            }
            if std::mem::take(&mut live.pending) {
                live.inbox.painted(16_666_667);
            }
        }
        Ok(())
    }

    #[cfg(feature = "authored-tests")]
    pub fn commit<C: Sources>(
        &self,
        host: &Host<C>,
        node: u32,
        text: String,
    ) -> Result<(), &'static str> {
        let Some(live) = self.live.iter().find(|l| l.node == node) else {
            return Err("No native editor or canvas was installed for the target.");
        };
        if live.ended || !live.shown {
            return Err("The canvas closed or left the screen.");
        }
        if host.focus() != Some(node) || !live.focused {
            return Err("The canvas lost focus.");
        }
        if !live.typing() {
            return Err("Set inputmode=\"text\" on the canvas to receive text.");
        }
        live.inbox.push(Pass::Commit(text));
        Ok(())
    }

    /// The canvases whose picture in the window can still change without another input.
    #[cfg(feature = "authored-tests")]
    pub fn drawing(&self) -> impl Iterator<Item = u32> + '_ {
        let live = self.live.iter();
        live.filter(|l| l.shown && !l.ended && !l.inbox.resting())
            .map(|l| l.node)
    }

    /// The canvases that stopped drawing and are still on the page.
    #[cfg(feature = "authored-tests")]
    pub fn ended(&self) -> impl Iterator<Item = u32> + '_ {
        self.live.iter().filter(|l| l.ended).map(|l| l.node)
    }

    #[cfg(feature = "authored-tests")]
    pub fn reports(&self) -> serde_json::Value {
        let rows = self.reports.iter().map(|(_, name, report)| {
            serde_json::json!({
                "name": name, "adapter": report.adapter, "step": report.step, "reason": report.reason
            })
        });
        rows.collect()
    }

    pub fn post<C: Sources>(&mut self, host: &mut Host<C>) {
        for message in host.surface_engine().take_surface_messages() {
            for live in self.live.iter().filter(|l| l.name == message.target) {
                live.inbox.push(Pass::Message(message.text.clone()));
            }
        }
    }

    /// An ended canvas can still have an authored tabindex. Stop after one circuit
    /// even when all the stops on the page are ended canvases.
    pub fn skip_ended<C: Sources>(&self, host: &mut Host<C>, back: bool) {
        for _ in &self.live {
            if !self
                .live
                .iter()
                .any(|l| l.ended && host.focus() == Some(l.node))
            {
                return;
            }
            host.tab(back);
        }
    }

    fn hit<C: Sources>(host: &Host<C>, x: f32, y: f32) -> Option<u32> {
        host.presented()?
            .controls
            .iter()
            .rev()
            .find(|c| c.covers(x.floor() as i32, y.floor() as i32))
            .map(|c| c.node)
    }

    pub fn takes_wheel<C: Sources>(&self, host: &Host<C>, x: f32, y: f32) -> bool {
        Self::hit(host, x, y).is_some_and(|node| self.keeps_turns(node))
    }

    /// Whether this is a canvas whose `touch-action` keeps vertical travel from the page.
    pub fn keeps_turns(&self, node: u32) -> bool {
        self.live
            .iter()
            .any(|l| !l.ended && l.node == node && l.pans & 2 == 0)
    }

    pub fn input<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        input: Input,
        position: impl Fn(i32, i32) -> (f32, f32),
    ) -> bool {
        let (x, y, phase, held, delta) = match input {
            Input::MouseDown(x, y, h) => (x, y, 0, h, None),
            Input::Down(x, y) => (x, y, 0, Default::default(), None),
            Input::MouseMove(x, y, h, _) => (x, y, 1, h, None),
            Input::Move(x, y) => (x, y, 1, Default::default(), None),
            Input::MouseUp(x, y, h) | Input::Lift(x, y, h) => (x, y, 2, h, None),
            Input::Up(x, y) => (x, y, 2, Default::default(), None),
            Input::Wheel(x, y, d) => (x, y, 255, Default::default(), Some([0., d])),
            Input::Pan(x, y, d) => (x, y, 255, Default::default(), Some([d, 0.])),
            Input::Size(w, h) | Input::Resize((w, h), _) => {
                self.minimized = w == 0 || h == 0;
                return false;
            }
            Input::Leave | Input::Cancel | Input::BlurCanvas => {
                for live in &mut self.live {
                    if matches!(input, Input::BlurCanvas) {
                        // A reply drained before this message can already have focused a field.
                        if live.focused && host.focus() == Some(live.node) {
                            host.set_focus(None);
                        }
                        live.focus(false);
                    }
                    if live.captured != matches!(input, Input::Leave) {
                        live.leave(live.captured);
                    }
                }
                return false;
            }
            Input::Physical(key) => {
                if let Some(live) = self.live.iter_mut().find(|l| l.focused) {
                    if !key.down && live.typing() && !live.keys.contains(&key.code) {
                        return false;
                    }
                    live.keys.retain(|&code| code != key.code);
                    if key.down {
                        live.keys.push(key.code);
                    }
                    live.inbox.push(Pass::Key(key));
                }
                return false;
            }
            Input::Pointing(flags) => {
                self.pointing = flags;
                return false;
            }
            _ => return false,
        };
        let (x, y) = position(x, y);
        let Some(painted) = host.presented() else {
            return false;
        };
        let target = self
            .live
            .iter()
            .find(|l| l.captured && delta.is_none())
            .map(|l| l.node)
            .or_else(|| Self::hit(host, x, y));
        for live in &mut self.live {
            if target != Some(live.node) && phase == 1 && !live.captured {
                live.leave(false);
            }
        }
        let Some(live) = self.live.iter_mut().find(|l| Some(l.node) == target) else {
            return false;
        };
        if live.ended {
            return delta.is_none();
        }
        let Some(area) = painted.controls.iter().find(|c| c.node == live.node) else {
            return false;
        };
        if let Some([dx, dy]) = delta {
            if (dx != 0. && live.pans & 1 != 0) || (dy != 0. && live.pans & 2 != 0) {
                return false;
            }
        }
        // A turn of the wheel has no modifiers of its own.
        let flags = if delta.is_some() {
            self.pointing & 15
        } else {
            flags(held) | self.pointing & !15
        };
        let point = Point {
            kind: delta.is_some() as u8,
            phase: if phase == 1 && !live.captured {
                thread::HOVER
            } else {
                phase
            },
            at: [x - area.rect.x as f32, y - area.rect.y as f32],
            flags,
            delta: delta.unwrap_or_default(),
            ..Default::default()
        };
        if phase == 0 {
            live.focus(true);
            live.captured = true;
        }
        if phase == 2 {
            if !live.captured {
                return false;
            }
            live.captured = false;
        }
        if delta.is_none() {
            live.last = Some(point);
        }
        live.inbox.push(Pass::Point(point));
        // A pointer also goes to the page's handlers. A scroll has just one owner.
        delta.is_some()
    }
}

#[cfg(feature = "authored-tests")]
fn keep(
    reports: &mut Vec<((u32, u32), String, thread::Report)>,
    mount: (u32, u32),
    name: &str,
    report: thread::Report,
) {
    const MOST: usize = 32;
    if let Some((.., last)) = reports.iter_mut().find(|(at, ..)| *at == mount) {
        *last = report;
    } else if reports.len() < MOST {
        reports.push((mount, name.into(), report));
    }
}

fn flags(held: crate::Held) -> u8 {
    held.shift as u8 | (held.control as u8) << 1 | (held.alt as u8) << 2 | (held.meta as u8) << 3
}

/// The flags of [`Input::Pointing`].
#[cfg(any(windows, test))]
pub(super) fn pointing(extra: u32, held: crate::Held) -> u8 {
    flags(held) | (crate::turns::pointer(extra) as u8) << 4
}

#[cfg(all(test, feature = "outside"))]
#[path = "surface_files.rs"]
mod surface_files;

#[cfg(test)]
mod tests;

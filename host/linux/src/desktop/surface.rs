//! The canvases that an app's own types draw, from the `surface.so` beside the app
//! (LLP 1009, LLP 1231.000 D11).
mod input;
#[cfg(feature = "surface-models")]
mod models;
#[cfg(all(test, feature = "origin"))]
mod tests;
#[cfg(all(test, feature = "origin", feature = "context-menus"))]
mod typing_tests;
use crate::surface_worker as thread;
#[cfg(all(test, feature = "origin"))]
use thread::Message;

use super::{
    api::surfaces,
    backend::{Backend, Surface},
    worker::Frame,
    Action, Control,
};
use crate::paint::Palette;
use exact_core_plan::paint::ScopeColor;
use exact_scene::ColourRole;
use futures_channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use futures_util::StreamExt;
use gtk4::{
    accessible::Property, gdk, glib, graphene, prelude::*, subclass::prelude::*, Fixed, Overflow,
    Widget, Window,
};
use std::{
    cell::{Cell, LazyCell, OnceCell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use thread::{Inbox, Input, Output, Said};

/// Where the surface's words and pictures go.
struct Out {
    pub key: Key,
    pub name: Arc<str>,
    pub folder: Option<PathBuf>,
    pub app: Sender<Action>,
    pub window: UnboundedSender<Shown>,
}
impl Output for Out {
    fn name(&self) -> &str {
        &self.name
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }
    fn say(&self, said: Said) {
        let (key, name) = (self.key, self.name.clone());
        let _ = self
            .app
            .send(Action::Drawn(Box::new(Event::Said { key, name, said })));
    }

    fn picture(&self, w: u32, h: u32, rgba: &[u8]) {
        let bytes = glib::Bytes::from(rgba);
        let (format, stride) = (gdk::MemoryFormat::R8g8b8x8, w as usize * 4);
        let picture = gdk::MemoryTexture::new(w as i32, h as i32, format, &bytes, stride);
        let _ = self.window.unbounded_send(Shown::Picture(picture.upcast()));
    }
    fn describe(&self, text: String) {
        let _ = self.window.unbounded_send(Shown::Description(text));
    }
    fn caret(&self, place: [f32; 3]) {
        let _ = self.window.unbounded_send(Shown::Caret(place));
    }
}

/// The node of a canvas and its generation. A surface lives as long as they do, also while
/// another page covers the canvas.
type Key = (u32, u32);

/// The surfaces that run at a time, each with its own device and thread (LLP 1009 D18).
const MOST: usize = 4;

/// What the app asks of the surface that draws a canvas.
#[derive(Clone, PartialEq)]
pub(super) struct Packet {
    name: String,
    args: Vec<u8>,
    /// The scrolls that `touch-action` leaves to the page: 1 for left and right, plus 2 for up
    /// and down.
    pans: u32,
    /// Whether the canvas has elements inside it.
    pub(super) holds: bool,
    /// Whether the app clips those elements.
    clips: bool,
}

/// The nearest `accent-color`. `auto` gives none, and the design's own accent then counts.
fn accent(surface: &Surface, node: u32) -> Option<[u32; 2]> {
    let view = &surface.view;
    let mut path = std::iter::successors(Some(node), |&id| view.snapshot.parent(id));
    let nearest = path.find_map(|id| {
        let accent = view.companion.colour_scope(id)?.accent;
        (accent != ScopeColor::Inherit).then_some(accent)
    });
    match nearest? {
        ScopeColor::Pair(pair) => Some(pair),
        _ => None,
    }
}

/// The arguments of a canvas, with the colours that a box in its place shows, and whether it has
/// such colours.
fn args(surface: &Surface, palette: Palette, (node, generation): Key) -> Option<(Vec<u8>, bool)> {
    let view = &surface.view;
    let place = LazyCell::new(|| palette.at(view.snapshot, view.companion, Some(node)));
    let coloured = Cell::new(false);
    let read = |key| {
        coloured.set(true);
        let colour = match key {
            0 => return place.dark.into(),
            u32::MAX => accent(surface, node).map(|pair| place.pick(pair)),
            role => ColourRole::of(role).and_then(|role| place.role(role)),
        };
        colour.map_or(u64::MAX, u64::from)
    };
    let args = (surface.engine).placed_surface_args(node, generation, read)?;
    Some((args, coloured.get()))
}

impl Packet {
    pub fn read(
        surface: &Surface,
        palette: Palette,
        node: exact_scene::Node,
        [holds, clips]: [bool; 2],
    ) -> Option<Box<Self>> {
        let (node, generation) = (node.node, node.generation);
        let engine = surface.engine;
        Some(Box::new(Self {
            name: engine.surface_name(node, generation)?.into(),
            args: args(surface, palette, (node, generation))?.0,
            pans: engine.surface_pans(node, generation).unwrap_or(0),
            holds,
            clips,
        }))
    }
}

/// What a turn of the app changed for its surfaces, in the order in which they hear it.
pub(super) enum Pass {
    Close(Key),
    Args(Key, Vec<u8>),
    #[cfg(feature = "surface-models")]
    Model(Key, thread::Model),
    /// A text of `postMessage` for the surface of this name.
    Text(String, String),
}

/// The canvases that the window has been told of, as the worker keeps them.
pub(super) struct Told {
    canvases: Vec<(Key, Vec<u8>)>,
    #[cfg(feature = "surface-models")]
    models: models::Models,
}

impl Told {
    /// The worker hears `_app`.
    pub fn new(_app: &Sender<Action>) -> Self {
        Self {
            canvases: Vec::new(),
            #[cfg(feature = "surface-models")]
            models: models::Models::new(_app),
        }
    }

    /// Takes the canvases that a frame is about to show first. Their surfaces open with the
    /// arguments of the frame, and [`Told::turn`] passes later ones on.
    ///
    /// Answers what the window hears before that frame: the canvases that are gone, whose surfaces
    /// leave their places to the new ones.
    pub fn stage(&mut self, surface: &Surface, controls: &[Control]) -> Option<Frame> {
        let gone = self.retire(surface);
        for c in controls {
            let (key, Some(packet)) = ((c.target.node, c.target.generation), &c.drawn) else {
                continue;
            };
            if self.canvases.iter().all(|(told, _)| *told != key) {
                self.canvases.push((key, packet.args.clone()));
            }
        }
        frame(gone)
    }

    fn retire(&mut self, surface: &Surface) -> Vec<Pass> {
        let gone = |&mut (key, _): &mut (Key, Vec<u8>)| {
            let item = surface.view.snapshot.item(key.0);
            item.is_none_or(|item| item.node.generation != key.1)
        };
        let gone = self.canvases.extract_if(.., gone);
        gone.map(|(key, _)| Pass::Close(key)).collect()
    }

    /// What the window has yet to pass on. `postMessage` waits while the page of the same turn
    /// has yet to go out, which can show the canvas that it names.
    ///
    /// `flying` says that the display still has an earlier page. The app can be ahead of the colour
    /// scheme and accent of that page, so arguments with a colour wait for the next one, and so do
    /// the messages after them.
    pub fn turn(
        &mut self,
        host: &mut impl Backend,
        palette: Palette,
        flying: bool,
    ) -> Result<Option<Frame>, String> {
        let surface = host.surface();
        let mut drawn = self.retire(&surface);
        let mut waits = false;
        for (key, told) in &mut self.canvases {
            match args(&surface, palette, *key) {
                Some((new, coloured)) if new != *told => {
                    if flying && coloured {
                        waits = true;
                        continue;
                    }
                    told.clone_from(&new);
                    drawn.push(Pass::Args(*key, new));
                }
                _ => {}
            }
        }
        if !waits && !host.stale() {
            let messages = host.take_surface_messages().into_iter();
            drawn.extend(messages.map(|m| Pass::Text(m.target, m.text)));
        }
        // While an earlier page flies, the engine can have a canvas that no page has shown.
        #[cfg(feature = "surface-models")]
        if !flying && !host.stale() {
            drawn.extend(self.models.turn(host, &self.canvases)?);
        }
        Ok(frame(drawn))
    }

    /// Passes on what a surface tells the app.
    #[cfg_attr(not(feature = "surface-models"), expect(unused_mut))]
    pub fn hear(&mut self, host: &mut impl Backend, mut event: Box<Event>) -> Result<(), String> {
        #[cfg(feature = "surface-models")]
        if let Event::Model(answer) = &mut *event {
            return self.models.answer(host, answer.take());
        }
        host.input(Action::Drawn(event))
    }
}

fn frame(drawn: Vec<Pass>) -> Option<Frame> {
    (!drawn.is_empty()).then(|| Frame {
        drawn,
        ..Default::default()
    })
}

/// What a surface tells its app.
pub(super) enum Event {
    Said {
        key: Key,
        name: Arc<str>,
        said: Said,
    },
    /// What a game did with a model. [`Told`] has the request.
    #[cfg(feature = "surface-models")]
    Model(models::Answer),
}
/// The engine of a window, which hears its surfaces.
pub(super) trait Hears {
    fn surface_event(&mut self, key: Key, ended: bool, text: &str) -> Result<(), String>;
    fn surface_record(&mut self, name: &str, json: &str) -> exact_engine_api::Verdict;
}
macro_rules! hears {
    ($engine:ty) => {
        impl Hears for $engine {
            fn surface_event(&mut self, key: Key, ended: bool, text: &str) -> Result<(), String> {
                self.surface_event(key.0, key.1, ended, text)
            }
            fn surface_record(&mut self, name: &str, json: &str) -> exact_engine_api::Verdict {
                self.set_surface_record(name, Some(json))
            }
        }
    };
}
hears!(exact_core_engine::CoreEngine);
#[cfg(feature = "origin")]
hears!(exact_engine_origin::Collecting);

impl Event {
    /// Runs the action of `message=` or `error=`, or keeps the record that `exactSurface` reads.
    pub fn apply(self, engine: &mut impl Hears) -> Result<(), String> {
        let (key, name, said) = match self {
            Self::Said { key, name, said } => (key, name, said),
            #[cfg(feature = "surface-models")]
            Self::Model(_) => return Ok(()),
        };
        match said {
            Said::Message(message) => engine.surface_event(key, false, &message.text),
            Said::Failed(why) => {
                eprintln!("exact: surface {name}: {why}");
                engine.surface_event(key, true, &why)
            }
            Said::Record(json) => {
                let set = engine.surface_record(&name, &json);
                thread::report_record(&name, set, std::io::stderr());
                Ok(())
            }
        }
    }
}

/// What a surface shows in its window.
enum Shown {
    Picture(gdk::Texture),
    Description(String),
    Caret([f32; 3]),
}

/// A surface as its window keeps it. The state itself is on the surface's thread.
struct Live {
    key: Key,
    name: Arc<str>,
    /// Unset for a canvas that found [`MOST`] others.
    runs: bool,
    /// Closed once the surface has ended, which leaves its place to another.
    inbox: Arc<Inbox>,
    ended: RefCell<Option<Ended>>,
    view: glib::WeakRef<View>,
    picture: RefCell<Option<gdk::Texture>>,
    description: RefCell<Option<String>>,
    pans: Cell<u32>,
    held: RefCell<input::Held>,
    composer: input::Composer,
    /// Set for a canvas with `inputmode="text"`.
    typing: RefCell<Option<Rc<input::Typing>>>,
    /// The left edge, the top and the height of the text cursor in points.
    caret: Cell<Option<[f32; 3]>>,
}
impl Live {
    async fn follow(live: Rc<Self>, mut shown: UnboundedReceiver<Shown>) {
        while let Some(shown) = shown.next().await {
            let view = live.view.upgrade();
            match shown {
                Shown::Picture(picture) => {
                    live.picture.replace(Some(picture));
                    match view.filter(|view| view.is_mapped()) {
                        Some(view) => view.redraw(),
                        None => live.inbox.painted(PERIOD),
                    }
                }
                Shown::Description(text) => {
                    if let Some(view) = view {
                        view.update_property(&[Property::Description(&text)]);
                    }
                    live.description.replace(Some(text));
                }
                Shown::Caret(place) => {
                    live.caret.set(Some(place));
                    live.place_caret();
                }
            }
        }
    }
}
/// Disconnects when the thread of a surface has ended, and with it the save of a game.
type Ended = Receiver<()>;

/// How long a closing window, or the next surface of the same name, waits for that.
const ENDS: Duration = Duration::from_secs(5);

fn wait(ended: Vec<Ended>) {
    let until = Instant::now() + ENDS;
    for ended in ended {
        let _ = ended.recv_timeout(until.saturating_duration_since(Instant::now()));
    }
}

/// The surfaces whose canvas is gone, by name.
pub(super) type Closing = Rc<RefCell<Vec<(Arc<str>, Ended)>>>;

/// The surfaces of one window.
#[derive(Default)]
pub(super) struct App {
    surfaces: Option<surfaces::Surfaces>,
    /// Where the games keep their saves.
    folder: Option<PathBuf>,
    live: RefCell<Vec<Rc<Live>>>,
    /// Those of the other windows of the launch too, because they share the saves.
    closing: Closing,
}
impl Drop for App {
    fn drop(&mut self) {
        let mut ended: Vec<_> = self.closing.take().into_iter().map(|(_, e)| e).collect();
        for live in self.live.get_mut() {
            live.inbox.close();
            ended.extend(live.ended.take());
        }
        wait(ended);
    }
}
impl App {
    pub fn new(app: &super::api::App) -> Self {
        Self::beside(app, Closing::default())
    }

    pub fn beside(app: &super::api::App, closing: Closing) -> Self {
        Self {
            surfaces: app.surfaces.clone(),
            folder: app.surfaces.as_ref().and_then(|_| {
                let folder = super::data_dir(app);
                let folder = folder.inspect_err(|why| eprintln!("exact: {why}"));
                Some(folder.ok()?.join("games"))
            }),
            live: RefCell::default(),
            closing,
        }
    }

    pub fn pass(&self, drawn: Vec<Pass>) {
        for pass in drawn {
            let mut live = self.live.borrow_mut();
            match pass {
                Pass::Close(key) => live.retain(|live| {
                    if live.key == key {
                        live.inbox.close();
                        let ended = live.ended.take();
                        let ended = ended.map(|ended| (live.name.clone(), ended));
                        self.closing.borrow_mut().extend(ended);
                    }
                    live.key != key
                }),
                Pass::Args(key, args) => {
                    if let Some(live) = live.iter().find(|live| live.key == key) {
                        live.inbox.push(Input::Args(args));
                    }
                }
                #[cfg(feature = "surface-models")]
                Pass::Model(key, model) => {
                    if let Some(live) = live.iter().find(|live| live.key == key) {
                        live.inbox.push(Input::Model(model));
                    }
                }
                Pass::Text(name, text) => {
                    for live in live.iter().filter(|live| *live.name == *name) {
                        live.inbox.push(Input::Message(text.clone()));
                    }
                }
            }
        }
    }

    pub fn mount(&self, c: &Control, packet: &Packet, app: &Sender<Action>) -> View {
        let key = (c.target.node, c.target.generation);
        let mut all = self.live.borrow_mut();
        let found = all.iter().find(|live| live.key == key).cloned();
        let live = found.unwrap_or_else(|| {
            let running = all.iter().filter(|live| !live.inbox.closed()).count();
            let live = self.open(key, packet, app, running < MOST);
            all.push(live.clone());
            live
        });
        let view: View = glib::Object::builder().property("focusable", true).build();
        live.view.set(Some(&view));
        if let Some(text) = &*live.description.borrow() {
            view.update_property(&[Property::Description(text)]);
        }
        input::listen(&view, &live);
        let _ = view.imp().live.set(live);
        view
    }

    /// The surfaces of this name that may still write their save.
    fn before(&self, name: &str) -> Vec<Ended> {
        let mut closing = self.closing.borrow_mut();
        let before = closing.extract_if(.., |(closed, _)| **closed == *name);
        before.map(|(_, ended)| ended).collect()
    }

    fn open(&self, key: Key, packet: &Packet, app: &Sender<Action>, runs: bool) -> Rc<Live> {
        let inbox = Arc::<Inbox>::default();
        let name: Arc<str> = packet.name.as_str().into();
        let (window, shown) = unbounded();
        let out = Out {
            key,
            name: name.clone(),
            folder: self.folder.clone(),
            app: app.clone(),
            window,
        };
        let mut ended = None;
        if !runs {
            inbox.close();
            out.say(Said::Failed(format!(
                "At most {MOST} app surfaces can be mounted at a time. Remove one before showing {name:?}."
            )));
        } else {
            inbox.push(Input::Args(packet.args.clone()));
            let (surfaces, inbox) = (self.surfaces.clone(), inbox.clone());
            let before = self.before(&name);
            let (ends, waits) = channel::<()>();
            ended = Some(waits);
            std::thread::spawn(move || {
                let _ends = ends;
                // A game continues the save that the canvas before it writes at its end.
                wait(before);
                let file = std::env::current_exe().unwrap_or_default();
                let file = file.with_file_name(surfaces::FILE);
                let check = || {
                    let surfaces = surfaces.ok_or("The app has no surfaces.")?;
                    surfaces.check(&file)
                };
                // SAFETY: The package verifies the library's digest before the first call.
                unsafe { thread::run(&file, check, inbox, out) };
            });
        }
        let live = Rc::new(Live {
            key,
            name,
            runs,
            inbox,
            ended: RefCell::new(ended),
            view: glib::WeakRef::new(),
            picture: RefCell::default(),
            description: RefCell::default(),
            pans: Cell::default(),
            held: RefCell::default(),
            composer: Default::default(),
            typing: RefCell::default(),
            caret: Cell::default(),
        });
        if runs {
            glib::MainContext::default().spawn_local(Live::follow(live.clone(), shown));
        }
        live
    }
}

/// The time between two updates of a display that does not tell it.
const PERIOD: u64 = 1_000_000_000 / 60;

glib::wrapper! {
    /// Shows the last picture of a surface, under the elements inside its canvas.
    pub(super) struct View(ObjectSubclass<ViewData>)
        @extends Fixed, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
pub(super) struct ViewData {
    live: OnceCell<Rc<Live>>,
    size: Cell<(i32, i32)>,
    snapped: Cell<bool>,
    /// Where the picture goes in this view, in points.
    placed: Cell<[f32; 4]>,
    signals: RefCell<Vec<(glib::Object, glib::SignalHandlerId)>>,
}

#[glib::object_subclass]
impl ObjectSubclass for ViewData {
    const NAME: &'static str = "ExactSurface";
    type Type = View;
    type ParentType = Fixed;
}
impl ObjectImpl for ViewData {}
impl FixedImpl for ViewData {}
impl WidgetImpl for ViewData {
    fn map(&self) {
        self.parent_map();
        let view = self.obj();
        let Some(live) = self.live().filter(|live| live.runs) else {
            return;
        };
        live.inbox.push(Input::Show(true));
        self.resize();
        let mut signals = self.signals.borrow_mut();
        if let Some(surface) = view.native().and_then(|native| native.surface()) {
            // GTK shows what it drew before when only the scale changes.
            let weak = view.downgrade();
            let scaled = surface.connect_scale_notify(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.redraw();
                }
            });
            signals.push((surface.upcast(), scaled));
        }
        if let Some(clock) = view.frame_clock() {
            let weak = view.downgrade();
            let painted = clock.connect_after_paint(move |clock| {
                let Some(view) = weak.upgrade() else { return };
                // It also does when the canvas only moves.
                if view.imp().place() {
                    view.redraw();
                }
                if view.imp().snapped.replace(false) {
                    let (interval, _) = clock.refresh_info(clock.frame_time());
                    let period = u64::try_from(interval).unwrap_or(0) * 1000;
                    let period = if period == 0 { PERIOD } else { period };
                    view.imp().live.get().unwrap().inbox.painted(period);
                }
            });
            signals.push((clock.upcast(), painted));
        }
        if let Some(window) = view.root().and_downcast::<Window>() {
            let focus = |window: &Window, live: &Live| {
                if !window.is_active() {
                    live.let_go();
                }
                live.inbox.push(Input::Focus(window.is_active()));
            };
            focus(&window, live);
            let to = live.clone();
            let active = window.connect_is_active_notify(move |window| focus(window, &to));
            signals.push((window.clone().upcast(), active));
            // Keys reach the canvas at once when nothing else asks for them.
            let weak = view.downgrade();
            glib::idle_add_local_once(move || {
                if let Some(view) = weak.upgrade() {
                    if gtk4::prelude::GtkWindowExt::focus(&window).is_none() {
                        view.grab_focus();
                    }
                }
            });
        }
    }

    fn unmap(&self) {
        for (object, signal) in self.signals.take() {
            object.disconnect(signal);
        }
        if let Some(live) = self.live() {
            live.let_go();
            live.inbox.push(Input::Show(false));
            live.inbox.painted(PERIOD);
        }
        self.parent_unmap();
    }

    fn snapshot(&self, frame: &gtk4::Snapshot) {
        // The stage of the uniform renderer shows it.
        if !cfg!(feature = "uniform") {
            self.obj().paint(frame);
        }
        self.parent_snapshot(frame);
    }
}
impl ViewData {
    /// The surface, unless a newer view of the same canvas shows it.
    fn live(&self) -> Option<&Rc<Live>> {
        let live = self.live.get()?;
        (live.view.upgrade().as_ref() == Some(&*self.obj())).then_some(live)
    }

    /// Notes where the picture goes, and says whether that is a new place.
    fn place(&self) -> bool {
        let bounds = self.bounds();
        let moved = self.placed.replace(bounds) != bounds;
        if let Some(live) = self.live().filter(|_| moved) {
            live.place_caret();
        }
        moved
    }

    /// The place and size of the picture in points. At a scale such as 1.25 the edges of a canvas
    /// can lie between two pixels of the display, where its picture would blur. The picture starts
    /// at the nearest pixel and keeps its own size.
    fn bounds(&self) -> [f32; 4] {
        let (view, (w, h)) = (self.obj(), self.size.get());
        let size = [w as f32, h as f32];
        let on_pixels = || {
            let native = view.native()?;
            let scale = native.surface()?.scale();
            let at = |[x, y]: [f32; 2]| view.compute_point(&native, &graphene::Point::new(x, y));
            let (start, end) = (at([0.; 2])?, at(size)?);
            let shown = [end.x() - start.x(), end.y() - start.y()];
            // A canvas that a transform turns or scales has no pixels to keep.
            if (0..2).any(|i| (shown[i] - size[i]).abs() > 0.01) {
                return None;
            }
            let whole = |points: f64| (points * scale).round() / scale;
            let (left, top) = native.surface_transform();
            let (x, y) = (f64::from(start.x()) + left, f64::from(start.y()) + top);
            let [w, h] = size.map(|side| whole(side.into()) as f32);
            Some([(whole(x) - x) as f32, (whole(y) - y) as f32, w, h])
        };
        on_pixels().unwrap_or([0., 0., size[0], size[1]])
    }

    fn resize(&self) {
        let (view, (w, h)) = (self.obj(), self.size.get());
        let Some(surface) = view.native().and_then(|native| native.surface()) else {
            return;
        };
        let scale = surface.scale();
        let pixels = [w, h].map(|side| (f64::from(side) * scale).round() as u32);
        if let Some(live) = self.live().filter(|_| pixels.iter().all(|&side| side > 0)) {
            live.inbox.resize((pixels, scale as f32));
        }
    }
}
impl View {
    pub fn paint(&self, frame: &gtk4::Snapshot) {
        let data = self.imp();
        // The scale can change without a new layout.
        data.resize();
        data.place();
        if let Some(picture) = data.live().and_then(|live| live.picture.borrow().clone()) {
            let [x, y, w, h] = data.placed.get();
            frame.append_texture(&picture, &graphene::Rect::new(x, y, w, h));
            data.snapped.set(true);
        }
    }

    /// Draws the view again, or the stage that shows it.
    fn redraw(&self) {
        self.queue_draw();
        #[cfg(feature = "uniform")]
        super::uniform::redraw(self);
    }

    pub fn apply(&self, c: &Control) {
        let data = self.imp();
        data.size.set((c.rect.w, c.rect.h));
        if let (Some(live), Some(packet)) = (data.live(), &c.drawn) {
            live.pans.set(packet.pans);
            let preferences = c.meta.preferences.as_deref();
            let mode = preferences.and_then(|p| p.input_mode.as_deref());
            let types = mode.is_some_and(|mode| mode.eq_ignore_ascii_case("text"));
            live.types(self, types && live.runs);
            // A clip at the edge of a canvas between two pixels cuts through the last one.
            self.set_overflow(if packet.clips || c.meta.height_owner {
                Overflow::Hidden
            } else {
                Overflow::Visible
            });
        }
        if self.is_mapped() {
            data.resize();
        }
    }
}

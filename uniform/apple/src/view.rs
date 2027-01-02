//! One view: the scene it is given, and the parts of the page that are drawn of it.
use crate::{
    courses::Courses,
    encoded::{Encoded, Raster},
    fonts::{Drawn, Fonts, Lend, drawn},
    layers::{Gpu, Layers},
};
use exact_gpu_device::{Capabilities, Size};
use exact_gpu_metal::MetalDevice;
use exact_motion::{Easing, TimingFunction, Transition, TransitionProperty, native};
use exact_painted::{APART, Part, Read, shows, sources};
use exact_scene::{
    ClipRect, Dialog, Effect, Gesture, KeyframeAnim, Material, MenuCommand, ParagraphLinks,
    PressFeedback, Revision, ScrollExtent, Site, Snapshot, Transform, flag, motion::press_flag,
};
use exact_uniform::{
    Colours, Face, Layer, Letter, LetterKey, Lettering, Look, Manner, Other, Page, Pictures,
    RasterKey, RowLine, Said, Scheme, State, Texts, Tiles, Use, Vectors, Workers, before, hovered,
    in_scene, link_bytes, lower_rest, outlined,
};
use exact_vector::shapes;
use objc2::rc::Retained;
use objc2_core_graphics::CGColorSpace;
use objc2_quartz_core::{CACurrentMediaTime, CALayer};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::c_void,
    sync::Mutex,
    thread::JoinHandle,
};

mod ahead;
mod caster;
mod still;
#[cfg(test)]
pub(crate) mod tests;

use ahead::Asks;

/// `QOS_CLASS_USER_INITIATED` of `<sys/qos.h>`, as the host's own decoder has: a person waits for
/// the pictures of a page that opens.
const USER_INITIATED: u32 = 0x19;

unsafe extern "C" {
    safe fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
}

#[cfg(not(target_os = "macos"))]
unsafe extern "C" {
    /// Whether a person has asked for less motion (UIKit).
    #[link_name = "UIAccessibilityIsReduceMotionEnabled"]
    safe fn reduces_motion() -> bool;
}

/// AppKit's build has no drawing with a transition.
#[cfg(target_os = "macos")]
fn reduces_motion() -> bool {
    false
}

/// Without it a thread is slower and nothing else changes.
fn wanted_soon() {
    let _ = pthread_set_qos_class_self_np(USER_INITIATED, 0);
}

/// After how many bytes of copied pictures a refresh leaves the others for the next. They are in the
/// GPU's memory before the refresh ends, a megabyte in about a millisecond, and a frame of a scroll
/// can have two refreshes.
const GIVEN: usize = 1 << 20;

/// How many pixels are kept of pictures that the scene no longer names, for a list that is scrolled
/// back. They would take 64 MB if the host had given each decoded.
const SPARE: u64 = 1 << 24;

/// How long a press takes to come and to go, in seconds. The host scales the pressed view as long.
const PRESS: f64 = 0.12;

/// The number of the part that is the whole page, but for the parts beside it.
pub const PAGE: u32 = 0;

/// A part of the scene in a layer of its own. The parts share the scene, the GPU and the pictures.
struct Surface {
    /// What the part draws, with the links in their colour for the scheme.
    read: Option<(Read, Scheme)>,
    tiles: Tiles,
    layers: Layers,
    /// The layer of the view that has the node, and whether it casts the node's shadow.
    whole: Retained<CALayer>,
    casts: bool,
    /// Where the corner of the part's top is in its layer, in points. None is where the scene has it.
    corner: Option<[f32; 2]>,
    /// Whether the scene changed since `read`, and how the page of it was lowered. None when that
    /// has changed since.
    changed: bool,
    lowered: Option<(Scheme, f32)>,
    /// The scheme of the last page, and whether a drawing in it was on its way to another look.
    shown: Option<Scheme>,
    moves: bool,
    /// Whether another window than the part's has the keyboard.
    idle: bool,
    /// That page, while something that a state sets in it is on its way.
    turning: Option<Page>,
    /// What views of their own show and what is in this part is over, in paint order: other parts, and
    /// nodes that the host shows itself.
    apart: Vec<u32>,
    /// The pictures that it waits for.
    asked: HashSet<RasterKey>,
    /// What the last plan has it show.
    plan: Vec<Layer>,
    /// Whether it shows something else, or the host has placed the layers that its own are beside or in.
    placed: bool,
    /// Whether a picture has come since it was last made.
    came: bool,
    /// How many plans of it another thread has made since the host last asked for it.
    unseen: u32,
    /// How the host last asked for it.
    asks: Option<Asks>,
}

/// Where a scroller's content is.
#[derive(Default)]
struct Scroller {
    /// How far it has scrolled, in points.
    by: [f32; 2],
    /// How much farther its view goes than the scene says, to the left, top, right and bottom.
    wider: [f32; 4],
    /// The layer that the view moves its content with, and that of the whole view.
    layers: Option<[Retained<CALayer>; 2]>,
}

impl Scroller {
    /// How far, in device pixels, its content has moved right and down.
    fn offset(&self, scale: f32) -> [i32; 2] {
        std::array::from_fn(|i| -((self.by[i] + self.wider[i]) * scale).round() as i32)
    }
}

/// How far, in device pixels, what a scroller holds has moved right and down.
fn offset(scrollers: &HashMap<u32, Scroller>, node: u32, scale: f32) -> [i32; 2] {
    let scroller = scrollers.get(&node);
    scroller.map_or([0, 0], |scroller| scroller.offset(scale))
}

/// The host's views. `layer` gives the layer of the view that shows a node, or null.
pub struct Views {
    pub context: *mut c_void,
    pub layer: unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void,
}

impl Views {
    fn layer(&self, node: u32) -> Option<Retained<CALayer>> {
        // SAFETY: The host gives a layer that it holds.
        unsafe { Retained::retain((self.layer)(self.context, node).cast()) }
    }
}

/// When to refresh a part that nothing changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Again {
    No,
    Next,
    /// At the next frame, because a drawing moves.
    Moves,
    /// Only [`View::tidy`], a little later.
    Later,
}

pub struct View {
    gpu: Gpu,
    scene: Snapshot,
    system: System,
    vectors: Vectors,
    pictures: Pictures,
    texts: Texts,
    kept: Lettering,
    fonts: Option<Fonts>,
    views: Option<Views>,
    workers: Workers<Encoded, Raster>,
    surfaces: HashMap<u32, Surface>,
    /// The parts that are too far from the screen to be drawn.
    far: HashSet<u32>,
    /// The nodes to be drawn in their own views, in order.
    apart: Vec<u32>,
    /// Those that scroll.
    scroll_nodes: Vec<u32>,
    /// Those whose view casts the shadow of what scrolls in them.
    casters: Vec<u32>,
    /// What parts that ended drew with, for the next parts.
    spare: Vec<Tiles>,
    /// The parts that ended, while the GPU still draws their last frames or the host still shows them.
    closing: Vec<Surface>,
    scrollers: HashMap<u32, Scroller>,
    /// What states change in the scene, and the elements that are in them.
    looks: Vec<Look>,
    /// Those between the rows of its grouped lists.
    lines: Vec<RowLine>,
    /// Whether the person asks for visible borders, which the cards of grouped lists get.
    bordered: bool,
    states: Vec<(State, u32)>,
    /// The elements that ended in a revision that the host does not have yet.
    gone: Vec<u32>,
    courses: Courses,
    /// The images whose picture came over the one before, which is still here.
    before: Vec<u32>,
    /// What the view has said that it does not draw.
    said: Said,
    /// Whether the page was refreshed or scrolled since the last [`Self::tidy`].
    moved: bool,
    /// Whether another thread calls [`Self::plan`], and whether the last refreshes leave it something.
    pub is_helped: bool,
    leaves: bool,
    /// Whether the host is to have all of the page now, and plans it itself.
    pub hurries: bool,
}

impl Surface {
    fn open(tiles: Tiles, root: Retained<CALayer>, whole: Retained<CALayer>) -> Self {
        Self {
            read: None,
            tiles,
            layers: Layers::new(root),
            whole,
            casts: false,
            corner: None,
            changed: true,
            lowered: None,
            shown: None,
            moves: false,
            idle: false,
            turning: None,
            apart: vec![],
            asked: HashSet::new(),
            plan: vec![],
            placed: false,
            came: false,
            unseen: 0,
            asks: None,
        }
    }

    /// How far, in points, the part is from where the scene has it.
    fn shift(&self, scene: &Snapshot, top: u32) -> [f32; 2] {
        let node = match top {
            PAGE => scene.roots().first(),
            _ => Some(&top),
        };
        let from = node.and_then(|node| scene.window_frame(*node));
        let (Some(to), Some((x, y, ..))) = (self.corner, from) else {
            return [0.; 2];
        };
        [to[0] - x, to[1] - y]
    }

    /// Whether it shows all that it has to for what it was last made of, and a plan would change nothing.
    fn rests(&self, asks: Asks, scrolled: impl Fn(u32) -> [i32; 2]) -> bool {
        !(self.came || self.layers.is_drawing())
            && self.tiles.rests(asks.size, asks.ground, scrolled)
    }
}

/// Gives a colour of the system's, by its number in the scene, for a page that is dark or not, in a window
/// that is idle, so another has the keyboard, or not.
pub type SystemColour = extern "C" fn(u32, bool, bool) -> u32;

/// Changes both forms of a colour to those of a raised contrast.
pub type RaisedPair = unsafe extern "C" fn(*mut c_void, *mut [u32; 2]);

/// The system's colours, which are UIKit's if the host does not give them.
#[derive(Default)]
struct System {
    #[cfg(exact_platform_paint)]
    named: Option<Box<Named>>,
    ask: Option<SystemColour>,
    raise: Option<(*mut c_void, RaisedPair)>,
    /// Both forms of those that a page has asked for, in an idle window or not.
    known: RefCell<HashMap<(u32, bool), [u32; 2]>>,
}

#[cfg(exact_platform_paint)]
#[derive(Default, PartialEq)]
struct Named {
    pairs: HashMap<(u32, bool), [u32; 2]>,
    lines: HashMap<u32, [Option<[u32; 2]>; 2]>,
    gradients: HashMap<u32, Vec<exact_painted::Gradient>>,
}

#[cfg(exact_platform_paint)]
impl Named {
    fn has_decor(&self) -> bool {
        !self.lines.is_empty() || !self.gradients.is_empty()
    }
}

enum PaintPass {
    Resting { idle: bool },
    Feedback,
}

impl System {
    fn colour(&self, role: u32, idle: bool) -> Option<[u32; 2]> {
        let nth = usize::try_from(role).ok()?.checked_sub(1)?;
        let own = exact_schema::COLOR_ROLES.get(nth)?;
        let Some(ask) = self.ask else {
            return Some(self.raised([own.light, own.dark]));
        };
        let mut known = self.known.borrow_mut();
        let both = known.entry((role, idle));
        Some(*both.or_insert_with(|| [false, true].map(|dark| ask(role, dark, idle))))
    }

    /// Asks the host for every colour that a page can have, on its own thread.
    fn learn(&self) {
        if self.ask.is_some() && !self.is_known() {
            for role in 1..=exact_schema::COLOR_ROLES.len() as u32 {
                self.colour(role, false);
                self.colour(role, true);
            }
        }
    }

    /// Whether no page can have a colour that the host is still to be asked for.
    fn is_known(&self) -> bool {
        let all = 2 * exact_schema::COLOR_ROLES.len();
        self.raise.is_none() && (self.ask.is_none() || self.known.borrow().len() == all)
    }

    fn raised(&self, mut both: [u32; 2]) -> [u32; 2] {
        if let Some((context, raise)) = self.raise {
            unsafe { raise(context, &mut both) };
        }
        both
    }

    /// [`in_scene`] with these colours.
    fn of<'a>(
        &'a self,
        scene: &'a Snapshot,
        pass: PaintPass,
    ) -> (
        impl Fn(u32, Use, u32, [u32; 2]) -> Option<[u32; 2]> + 'a,
        bool,
    ) {
        let idle = matches!(pass, PaintPass::Resting { idle: true });
        #[cfg(exact_platform_paint)]
        let named = match pass {
            PaintPass::Resting { .. } => self
                .named
                .as_ref()
                .map(|n| &n.pairs)
                .filter(|p| !p.is_empty()),
            PaintPass::Feedback => None,
        };
        let (of, all) = in_scene(scene, move |_, role| self.colour(role, idle));
        let of = move |node, what, role, own| {
            #[cfg(exact_platform_paint)]
            if let Some(named) = named
                && matches!(what, Use::Ink | Use::Ground)
                && let Some(&pair) = named.get(&(node, what == Use::Ink))
            {
                return of(node, what, 0, pair);
            }
            // The system has no colour that is only the app's.
            let both = if what == Use::Own {
                own
            } else {
                self.raised(own)
            };
            of(node, what, role, both)
        };
        #[cfg(exact_platform_paint)]
        let all = all || named.is_some();
        (of, all || self.raise.is_some())
    }
}

fn grouped(scene: &Snapshot, node: u32) -> u32 {
    let site = scene.row::<Site>(node);
    site.map_or(0, |(row, _)| row.grouped_edges)
}

fn lines(scene: &Snapshot, system: &System) -> Vec<RowLine> {
    let bits = |node| grouped(scene, node);
    // Few scenes have a row in a grouped list.
    let mut sites = scene.rows::<Site>().values();
    if !sites.any(|(row, _)| row.grouped_edges & 1 != 0) {
        return vec![];
    }
    let mut roles = exact_schema::COLOR_ROLES.iter();
    let separator = roles.position(|role| role.name == "separator");
    let colours = match cfg!(target_os = "macos") {
        // AppKit's drawing has these in a card.
        true => Some([0x0000000c, 0xffffff0c]),
        false => separator.and_then(|at| system.colour(at as u32 + 1, false)),
    };
    colours.map_or(vec![], |colours| RowLine::of_scene(scene, colours, bits))
}

/// What states change in a scene, in the order of the nodes. The host says of each node with a press of
/// its own whether that shows, also where another control is pressed.
fn looks(scene: &Snapshot, system: &System) -> Vec<Look> {
    let (of, all) = system.of(scene, PaintPass::Feedback);
    let colours = Colours { of: &of, all };
    let ground = |node, own| colours.pair(node, Use::Ground, 0, own).unwrap_or(own);
    let rest = |node| scene.row::<Effect>(node).map_or(1., |it| it.0.opacity);
    let mut looks = hovered(scene, colours);
    #[cfg(exact_focus_look)]
    for (row, _) in scene.rows::<exact_scene::FocusFeedback>().values() {
        use exact_scene::motion::hover_flag;
        let mut add = |other| {
            looks.push(Look {
                node: row.node,
                state: State::Keyed,
                element: row.node,
                other,
            })
        };
        if row.flags & hover_flag::HAS_BG != 0 {
            add(Other::Background(ground(
                row.node,
                [row.bg_light, row.bg_dark],
            )));
        }
        if row.flags & hover_flag::HAS_OPACITY != 0 {
            add(Other::Opacity(row.opacity));
        }
    }
    for (row, _) in scene.rows::<PressFeedback>().values() {
        let mut add = |other| {
            looks.push(Look {
                node: row.node,
                state: State::Held,
                element: row.node,
                other,
            });
        };
        if row.flags & press_flag::HAS_BG != 0 {
            add(Other::Background(ground(
                row.node,
                [row.bg_light, row.bg_dark],
            )));
        }
        if row.flags & press_flag::HAS_OPACITY != 0 {
            let whole = row.flags & press_flag::OPACITY_ABSOLUTE != 0;
            let rest = if whole { 1. } else { rest(row.node) };
            add(Other::Opacity(row.opacity * rest));
        }
    }
    for (row, place) in scene.rows::<MenuCommand>().values() {
        // A button that the app has disabled looks so already.
        let flags = scene.item(row.node).map_or(0, |item| item.node.flags);
        if flags & flag::DISABLED == 0 && place.starts_with("24:capture-text-from-camera") {
            let off = Other::Opacity(0.4 * rest(row.node));
            looks.push(Look {
                state: State::Off,
                ..Look::played(row.node, off)
            });
        }
    }
    looks.sort_by_key(|look| look.node);
    looks
}

/// The nodes of a scene that clip what they hold and scroll it.
fn scroll_nodes(scene: &Snapshot) -> Vec<u32> {
    let scrolls = |node: &u32| {
        let item = scene.item(*node);
        item.is_some_and(|item| item.node.flags & flag::SCROLLS != 0)
            || scene.row::<ScrollExtent>(*node).is_some()
    };
    let clippers = scene.rows::<ClipRect>().values().map(|(row, _)| row.node);
    clippers.filter(scrolls).collect()
}

const HOST: exact_scene::Host = if cfg!(target_os = "macos") {
    exact_scene::Host::Appkit
} else {
    exact_scene::Host::Uikit
};

/// Let the surrounding part paint many translated siblings in the scene's order.
/// Keep the platform's layers for mixed content and interactive or named boxes.
fn together(scene: &Snapshot, nodes: &[u32]) -> bool {
    use exact_scene::{Authored, Kind, Label, Paint};
    if nodes.len() < 100 || !scene.rows::<Gesture>().is_empty() {
        return false;
    }
    let Some(parent) = scene.parent(nodes[0]) else {
        return false;
    };
    let plain = |&node: &u32| {
        scene.item(node).is_some_and(|i| {
            i.children.is_empty()
                && i.node.kind == Kind::Box as u32
                && i.node.flags & (flag::FOCUSABLE | flag::PRESSABLE | flag::EDITABLE) == 0
        }) && scene.row::<Paint>(node).is_some()
            && scene.row::<Label>(node).is_none()
            && scene.row::<Authored>(node).is_none()
            && scene.row::<Effect>(node).is_none()
    };
    nodes.iter().all(|&node| {
        scene.parent(node) == Some(parent)
            && scene
                .row::<Transform>(node)
                .is_some_and(|(t, _)| scene.plain_leaf(node, HOST, [t.tx, t.ty]))
    }) && scene
        .item(parent)
        .is_some_and(|p| p.children.iter().all(plain))
}

/// The nodes that [`View::apart`] gives.
fn apart(scene: &Snapshot, casters: &[u32]) -> Vec<u32> {
    let moved = scene.rows::<Transform>().values().map(|(row, _)| row);
    let moved = moved.filter(|row| !exact_painted::stays(row));
    let animated = scene.rows::<KeyframeAnim>().values();
    let dragged = scene
        .rows::<Gesture>()
        .values()
        .filter_map(|(row, clauses)| {
            // The app itself answers any other gesture. A handle moves a box around it.
            let programs = ["swipe", "detents", "height-drag", "photo-transform"];
            let moves = row.target_depth != 0 || programs.iter().any(|it| clauses.contains(it));
            let mut around = std::iter::successors(Some(row.node), |&node| scene.parent(node));
            around.nth(row.target_depth as usize).filter(|_| moves)
        });
    let mut nodes: Vec<u32> = moved.map(|row| row.node).collect();
    let transforms = nodes.len();
    nodes.extend(casters);
    nodes.extend(animated.map(|(row, _)| row.node));
    nodes.extend(dragged);
    nodes.extend(scene.rows::<Material>().values().map(|(row, _)| row.node));
    #[cfg(exact_canvas_images)]
    {
        let styles = scene.rows::<exact_scene::ImageStyle>().values();
        let continued = styles.filter(|(row, _)| row.extend != 0);
        nodes.extend(continued.map(|(row, _)| row.node));
    }
    #[cfg(exact_box_edges)]
    nodes.extend(
        scene
            .rows::<exact_scene::BoxEdges>()
            .values()
            .map(|(row, _)| row.node),
    );
    // An animation, gesture, material or continuation still needs its own layer.
    if transforms == nodes.len() && together(scene, &nodes) {
        return Vec::new();
    }
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}

/// The thread that [`View::prepare`] has started.
static PREPARES: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

impl View {
    /// Makes the GPU's device and its pipelines on another thread and drops them, while the app starts. Metal
    /// keeps what it takes long for, the process's connection to the GPU and the compiled shaders, so
    /// [`Self::open`] is quick after that. It takes as long as before where this was not called.
    pub fn prepare() {
        let thread = std::thread::spawn(|| {
            wanted_soon();
            // What fails here fails in `open` too, which says why.
            if let Ok(mut gpu) = Self::gpu() {
                gpu.prepare_display();
            }
        });
        *PREPARES.lock().unwrap() = Some(thread);
    }

    fn gpu() -> Result<Gpu, String> {
        let shader = include_bytes!(concat!(env!("OUT_DIR"), "/page.shader"));
        let shaders =
            exact_gpu_manifest::decode_metal_manifest(shader).map_err(|why| format!("{why:?}"))?;
        let has = |entry: &str| {
            let mut shaders = shaders.iter().map(|shader| &shader.reflection);
            let found = shaders.find(|it| it.entries.iter().any(|held| held.name == entry));
            found.map(|it| it.key).ok_or("the build has no shader")
        };
        let used = [has("fs_main")?, has("fs_display")?];
        let has = MetalDevice::supported_capabilities()?;
        // Some simulators do not have it.
        let asked = Capabilities(has.0 & Capabilities::BASE_INSTANCE.0);
        let mut device = MetalDevice::new(asked)?;
        device.register_shaders(shaders)?;
        Ok(Gpu::open(device, used, asked))
    }

    pub fn open(root: Retained<CALayer>) -> Result<Self, String> {
        if let Some(thread) = PREPARES.lock().unwrap().take() {
            let _ = thread.join();
        }
        let mut gpu = Self::gpu()?;
        let tiles = gpu.tiles();
        Ok(Self {
            gpu,
            scene: Snapshot::default(),
            system: System::default(),
            vectors: Vectors::default(),
            pictures: Pictures::default(),
            texts: Texts::default(),
            fonts: None,
            views: None,
            workers: Workers::start(wanted_soon),
            surfaces: HashMap::from([(PAGE, Surface::open(tiles, root.clone(), root))]),
            far: HashSet::new(),
            apart: vec![],
            scroll_nodes: vec![],
            casters: vec![],
            spare: vec![],
            closing: vec![],
            scrollers: HashMap::new(),
            looks: vec![],
            lines: vec![],
            bordered: false,
            states: vec![],
            gone: vec![],
            kept: Lettering::default(),
            courses: Courses::default(),
            before: vec![],
            said: Said::default(),
            moved: false,
            is_helped: false,
            leaves: false,
            hurries: false,
        })
    }

    /// Shows the node `top` and what is in it in a layer of its own from now on, and leaves it out
    /// of the part around it. `moves` says whether the platform turns or scales that layer. The second
    /// layer is that of the view that has the node. Without layers, leaves out what moves while it is far
    /// from the screen, and ends any other part. That shows what it does until the host removes its layer.
    pub fn part(&mut self, top: u32, layers: Option<[Retained<CALayer>; 2]>, moves: bool) {
        let mut was_apart = self.far.remove(&top);
        if let Some(closed) = self.surfaces.remove(&top) {
            was_apart = true;
            self.closing.push(closed);
            self.end_closed();
        }
        if let Some([root, whole]) = layers {
            let tiles = self.spare.pop().unwrap_or_else(|| self.gpu.tiles());
            let mut surface = Surface::open(tiles, root, whole);
            surface.layers.moves = moves;
            self.surfaces.insert(top, surface);
        } else if moves {
            self.far.insert(top);
        }
        let is_apart = self.surfaces.contains_key(&top) || self.far.contains(&top);
        for surface in self.surfaces.values_mut() {
            surface.changed |= was_apart != is_apart;
            surface.placed = true;
        }
    }

    /// The nodes to be drawn in their own views, in order: those that the platform moves, animates or
    /// continues into the safe area, those with a `backgroundMaterial`, which their view has, and those whose
    /// view casts the shadow of what scrolls in them.
    pub fn apart(&self) -> &[u32] {
        &self.apart
    }

    /// The nodes that scroll.
    pub fn scroll_nodes(&self) -> &[u32] {
        &self.scroll_nodes
    }

    /// Says where the corner of a part's top is in its layer, in points.
    pub fn place(&mut self, top: u32, corner: [f32; 2]) {
        let Some(surface) = self.surfaces.get_mut(&top) else {
            return;
        };
        surface.placed = true;
        if surface.corner != Some(corner) {
            (surface.corner, surface.lowered) = (Some(corner), None);
        }
    }

    /// Says whether another window than a part's has the keyboard.
    pub fn idle(&mut self, top: u32, idle: bool) {
        if let Some(surface) = self.surfaces.get_mut(&top)
            && surface.idle != idle
        {
            (surface.idle, surface.lowered) = (idle, None);
        }
    }

    /// Says whether the person asks for visible borders.
    pub fn bordered(&mut self, bordered: bool) {
        if self.bordered != bordered {
            self.bordered = bordered;
            self.surfaces.values_mut().for_each(|it| it.lowered = None);
        }
    }

    /// Applies a revision of the scene. Fails when it is not based on the scene that is held, and
    /// then takes only a whole one.
    pub fn apply(&mut self, revision: &Revision) -> Result<(), String> {
        self.letters(revision, true);
        // The first page need not wait for this.
        if revision.header.whole == 0 {
            self.system.learn();
        }
        self.take(revision)
    }

    fn take(&mut self, revision: &Revision) -> Result<(), String> {
        for surface in self.surfaces.values_mut() {
            surface.changed = true;
        }
        let elements: Vec<_> = self.states.iter().map(|it| self.element(it.1)).collect();
        let course = self.vectors.course.borrow();
        let drawn: HashMap<_, _> = course
            .nodes()
            .map(|node| (node, self.element(node)))
            .collect();
        drop(course);
        let applied = self.texts.apply(&mut self.scene, revision);
        applied.inspect_err(|why| {
            self.scene = Snapshot::default();
            // The host answers any other failure with a whole scene.
            if revision.header.whole != 0 {
                eprintln!("The uniform renderer cannot read the scene: {why}");
            }
        })?;
        self.looks = looks(&self.scene, &self.system);
        self.lines = lines(&self.scene, &self.system);
        self.scroll_nodes = scroll_nodes(&self.scene);
        self.casters = caster::casters(&self.scene, &self.scroll_nodes);
        self.apart = apart(&self.scene, &self.casters);
        // The host says nothing more of an element that is gone, and another can get its number.
        let (mut states, mut elements) = (std::mem::take(&mut self.states), elements.into_iter());
        states.retain(|it| elements.next() == Some(self.element(it.1)));
        self.states = states;
        let mut course = self.vectors.course.borrow_mut();
        course.retain(|node| drawn[&node] == self.element(node));
        drop(course);
        Ok(())
    }

    /// Which of the elements that have had this number has it now.
    fn element(&self, node: u32) -> Option<u32> {
        self.scene.item(node).map(|item| item.node.generation)
    }

    /// Says whether an element is in a state, and whether what that changes may take its time. Whether
    /// that asks for a refresh.
    pub fn state(&mut self, state: State, element: u32, on: bool, moves: bool) -> bool {
        // Another element can have its number.
        if self.gone.contains(&element) {
            return false;
        }
        let known = self.states.iter().position(|it| *it == (state, element));
        match known {
            None if on => self.states.push((state, element)),
            Some(at) if !on => _ = self.states.swap_remove(at),
            _ => return false,
        }
        let now = CACurrentMediaTime();
        let mut changes = false;
        let looks = self.looks.iter();
        for look in looks.filter(|look| (look.state, look.element) == (state, element)) {
            let timing = if moves { self.timing(look) } else { None };
            self.courses.turn(look, on, timing, now);
            changes = true;
        }
        if changes {
            self.again();
        }
        changes
    }

    /// Has the picture of an image, which was given late, come over what stood in for it.
    pub fn arrives(&mut self, node: u32, seconds: f32) {
        // Another element can have its number.
        if self.gone.contains(&node) {
            return;
        }
        let look = Look::played(node, Other::Arrival(1.));
        let timing = TimingFunction::Easing(Easing::Linear);
        let timing = Transition::new(TransitionProperty::All, seconds.into(), timing);
        let now = CACurrentMediaTime();
        // Another picture of the image can be on its way.
        self.courses.turn(&look, false, None, now);
        self.courses.turn(&look, true, Some(timing), now);
        self.again();
    }

    /// How what a look changes comes and goes. None is at once.
    fn timing(&self, look: &Look) -> Option<Transition> {
        if look.state == State::Held {
            let timing = TimingFunction::Easing(Easing::EaseOut);
            return Some(Transition::new(TransitionProperty::All, PRESS, timing));
        }
        let (row, _) = self.scene.row::<Transform>(look.node)?;
        let timing = match look.other {
            Other::Background(_) => row.background_timing,
            Other::Opacity(_) => row.opacity_timing,
            _ => return None,
        };
        let parameters = match timing.curve {
            5 => [timing.stiffness, timing.damping, timing.mass, 0.],
            _ => [timing.x1, timing.y1, timing.x2, timing.y2],
        };
        native::transition(
            TransitionProperty::All,
            timing.curve as i32,
            timing.duration.into(),
            timing.delay.into(),
            parameters.map(f64::from),
        )
    }

    pub fn fonts(&mut self, context: *mut c_void, lend: Lend) {
        if self.fonts.as_ref().is_none_or(|it| it.context != context) {
            self.fonts = Some(Fonts::new(context, lend));
        }
    }

    pub fn views(&mut self, views: Views) {
        self.views = Some(views);
    }

    /// Takes what the revision's new lines have in the platform's fonts. Fails if the host has not given
    /// one of these, unless it `can_ask`.
    fn letters(&mut self, revision: &Revision, can_ask: bool) -> bool {
        let Some(fonts) = &self.fonts else {
            return can_ask;
        };
        for row in &revision.glyph_lines {
            let start = row.wire_offset as usize;
            let wire = revision.utf8.get(start..start + row.wire_count as usize);
            let wire = wire.and_then(|wire| std::str::from_utf8(wire).ok());
            let Some(wire) = wire.filter(|wire| !wire.is_empty()) else {
                continue;
            };
            // Applying the scene reports lines that cannot be read.
            let Some(text) = self.texts.coming(row.node, wire) else {
                continue;
            };
            let lent = |face| Face::of(face).platform().is_some();
            let runs = text.lines.iter().flat_map(|line| &line.runs);
            for run in runs.filter(|run| lent(run.face_index)) {
                let mut font = None;
                for glyph in &run.glyphs {
                    let key = LetterKey {
                        face: run.face_index,
                        size: run.size_bits,
                        glyph: glyph.gid,
                    };
                    if self.pictures.find_letter(&key).is_some() {
                        continue;
                    }
                    if font.is_none() {
                        if !can_ask && !fonts.has(key.face, key.size) {
                            return false;
                        }
                        font = fonts.font(key.face, key.size);
                    }
                    let Some(font) = &font else { break };
                    let letter = match drawn(font, key.glyph) {
                        Drawn::Form(form) => Letter::Form(form.into()),
                        Drawn::Picture(picture, edges) => {
                            let source = format!("letter {key:?}");
                            let number = self.pictures.insert(&source, picture.size());
                            self.workers.insert(number, picture);
                            Letter::Picture(number, edges)
                        }
                    };
                    self.pictures.letter(key, letter);
                }
            }
        }
        true
    }

    /// Lowers the page again at the next refresh.
    fn again(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.lowered = None;
        }
    }

    /// The host resolves names on its thread, including when contrast changes
    /// without a revision. Keep the scene's authored stops for the next change.
    #[cfg(exact_platform_paint)]
    pub fn platform_paint(
        &mut self,
        pair: impl Fn(u32, &str) -> Option<[u32; 2]>,
        gradient: impl Fn(u32, &mut exact_scene::LinearGradient),
    ) {
        use exact_scene::{PlatformBackground, PlatformInk, PlatformLines, PlatformStops};
        let mut next = Named::default();
        for (row, name) in self.scene.rows::<PlatformInk>().values() {
            if let Some(both) = pair(row.node, name) {
                next.pairs.insert((row.node, true), both);
            }
        }
        for (row, name) in self.scene.rows::<PlatformBackground>().values() {
            if let Some(both) = pair(row.node, name) {
                next.pairs.insert((row.node, false), both);
            }
        }
        for (row, names) in self.scene.rows::<PlatformLines>().values() {
            if let Some((under, through)) = names.split_once('\0') {
                let inks = [under, through].map(|name| match name {
                    "" => None,
                    name => pair(row.node, name),
                });
                next.lines.insert(row.node, inks);
            }
        }
        for (row, _) in self.scene.rows::<PlatformStops>().values() {
            if let Some(&(mut layer, _)) = self.scene.row::<exact_scene::LinearGradient>(row.node) {
                gradient(row.node, &mut layer);
                next.gradients
                    .insert(row.node, exact_painted::gradient_layers(&layer));
            }
        }
        let old = self.system.named.as_deref();
        let decor = next.has_decor() || old.is_some_and(Named::has_decor);
        let next = (next.has_decor() || !next.pairs.is_empty()).then_some(next);
        if old == next.as_ref() {
            return;
        }
        self.system.named = next.map(Box::new);
        // Lines and stops belong to the display list. Other colours enter at lowering.
        for surface in self.surfaces.values_mut() {
            surface.changed |= decor;
            surface.lowered = None;
        }
    }

    /// The surrounding part can draw a plain translated leaf. A box with
    /// its own layer or too far away reads as APART.
    fn translate_leaf(&self, drawing: &mut exact_painted::Drawing) {
        let node = drawing.node;
        if let Some((row, _)) = self.scene.row::<Transform>(node)
            && self.scene.plain_leaf(node, HOST, [row.tx, row.ty])
        {
            drawing.rectangle.0 += row.tx;
            drawing.rectangle.1 += row.ty;
            drawing.unread = None;
        }
    }

    /// A snapshot of one element and the live page use the same resolved paint.
    fn read(&mut self, part: Part) -> Result<Read, String> {
        #[cfg_attr(not(exact_platform_paint), allow(unused_mut))]
        let mut read = self.texts.read(&self.scene, part)?;
        #[cfg(exact_platform_paint)]
        if let Some(named) = self.system.named.as_deref().filter(|n| n.has_decor()) {
            for drawing in &mut read.display {
                let Some(decor) = &mut drawing.decor else {
                    continue;
                };
                for ink in &mut decor.lines {
                    if let Some(&[under, through]) = named.lines.get(&ink.node) {
                        ink.under = under.or(ink.under);
                        ink.through = through.or(ink.through);
                    }
                }
                if let Some(layers) = named.gradients.get(&drawing.node) {
                    decor.gradients.clone_from(layers);
                }
            }
        }
        Ok(read)
    }

    /// Asks `ask` for the system's colours, also for those that the page has already.
    pub fn colours(&mut self, ask: SystemColour) {
        self.system = System {
            #[cfg(exact_platform_paint)]
            named: self.system.named.take(),
            ask: Some(ask),
            ..Default::default()
        };
        self.looks = looks(&self.scene, &self.system);
        self.again();
    }

    /// Shows the colours as `raise` changes them.
    pub fn contrast(&mut self, raise: Option<(*mut c_void, RaisedPair)>) {
        self.system = System {
            #[cfg(exact_platform_paint)]
            named: self.system.named.take(),
            raise,
            ..Default::default()
        };
        self.looks = looks(&self.scene, &self.system);
        self.lines = lines(&self.scene, &self.system);
        self.again();
    }

    /// Gives the app's drawings, as the build encodes them.
    pub fn drawings(&mut self, catalogue: &[u8]) -> Result<(), &'static str> {
        for (site, drawing) in shapes::Drawing::read_catalogue(catalogue)? {
            self.vectors.insert(site, drawing);
        }
        self.again();
        Ok(())
    }

    pub fn picture(&mut self, source: &str, picture: Encoded) {
        // Until it is here, an image has its last one by this name, and that stays beneath while this one
        // comes.
        let comes = |look: &Look| {
            matches!(look.other, Other::Arrival(_)) && shows(&self.scene, look.node, source)
        };
        let coming = { self.courses.played().find(comes) }.map(|look| look.node);
        if let Some(node) = coming {
            self.let_go_before(node);
            self.before.push(node);
        }
        let last = match coming {
            Some(node) => self.pictures.keep_before(source, node),
            None => self.pictures.remove(source),
        };
        if let Some(last) = last {
            if coming.is_none() {
                self.workers.remove(last);
            }
            // A part lowers its page again for one that it lacks.
            self.again();
        }
        self.surfaces.values_mut().for_each(|it| it.came = true);
        let number = self.pictures.insert(source, picture.size());
        self.workers.insert(number, picture);
    }

    /// Lets go of the pictures that others have come over.
    fn end_arrivals(&mut self) {
        let comes: HashSet<u32> = self.courses.played().map(|look| look.node).collect();
        for node in std::mem::take(&mut self.before) {
            if comes.contains(&node) {
                self.before.push(node);
            } else {
                self.let_go_before(node);
            }
        }
    }

    fn let_go_before(&mut self, node: u32) {
        if let Some(number) = self.pictures.remove(&before(node)) {
            self.workers.remove(number);
        }
    }

    /// Lets go of the pictures that the scene no longer names, but for those that came last, and tells
    /// `gone` the source of each.
    pub fn forget(&mut self, mut gone: impl FnMut(&str)) {
        self.end_arrivals();
        let named = sources(&self.scene);
        for (number, source) in self.pictures.let_go(&named, SPARE) {
            self.workers.remove(number);
            gone(&source);
        }
    }

    /// Says how far a scroller has scrolled. Whether that asks for a refresh: a view that moves its
    /// content asks for none while the page has the tiles to show.
    pub fn scroll(&mut self, node: u32, to: [f32; 2]) -> bool {
        self.moved = true;
        let scroller = self.scrollers.entry(node).or_default();
        scroller.by = to;
        if scroller.layers.is_none() {
            return true;
        }
        let mut surfaces = self.surfaces.values();
        surfaces.any(|surface| {
            let Some((_, scale)) = surface.lowered.filter(|_| !surface.changed) else {
                return true;
            };
            let holds = || !surface.placed && surface.tiles.holds(node, scroller.offset(scale));
            surface.tiles.scrolls(node) && !holds()
        })
    }

    /// Shows what a scroller holds in the layer that its view moves, which goes `wider` than the
    /// scene says. Without a layer, moves it itself.
    pub fn carry(&mut self, node: u32, layers: Option<[Retained<CALayer>; 2]>, wider: [f32; 4]) {
        let scroller = self.scrollers.entry(node).or_default();
        scroller.layers = layers;
        self.surfaces.values_mut().for_each(|it| it.placed = true);
        if scroller.wider != wider {
            scroller.wider = wider;
            self.again();
        }
    }

    /// Ends the parts that closed, each once the GPU has drawn its last frame.
    fn end_closed(&mut self) {
        if self.closing.is_empty() {
            return;
        }
        let done = self.gpu.poll();
        for mut closed in std::mem::take(&mut self.closing) {
            closed.layers.hear(&mut closed.tiles, done);
            let stays = closed.layers.is_up();
            if !stays {
                closed.layers.clear();
                closed.cast(&self.scene, None, Scheme::Light);
            }
            if stays || closed.layers.is_drawing() {
                self.closing.push(closed);
                continue;
            }
            let (mut layers, mut tiles) = (closed.layers, closed.tiles);
            layers.let_go(&mut self.gpu);
            self.gpu.end(&tiles.clear());
            self.gpu.submit(tiles.forget().commands);
            self.gpu.take_back(tiles.returned());
            tiles.trim();
            self.spare.push(tiles);
        }
    }

    /// Lets the system have the memory that nothing on the screen needs. Whether to call it again.
    pub fn tidy(&mut self) -> bool {
        self.end_closed();
        let done = self.gpu.poll();
        // A scroll takes back at once what is let go in the middle of it.
        let moves = std::mem::take(&mut self.moved);
        let mut is_drawing = moves || !self.closing.is_empty();
        for surface in self.surfaces.values_mut() {
            surface.layers.hear(&mut surface.tiles, done);
            is_drawing |= surface.layers.is_drawing();
        }
        if !is_drawing {
            for surface in self.surfaces.values_mut() {
                self.gpu.submit(surface.tiles.forget().commands);
                self.gpu.take_back(surface.tiles.returned());
            }
        }
        let waits = self.gpu.tidy(is_drawing) || moves || !self.closing.is_empty();
        if !waits {
            self.end_arrivals();
            for surface in self.surfaces.values_mut() {
                surface.tiles.trim();
            }
            self.gpu.device.trim();
        }
        waits
    }

    /// Lets the system have the memory of what the parts show, while none is on a screen. The next
    /// refresh of each draws again what the system took.
    pub fn hide(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.layers.hide(&mut self.gpu, &mut surface.tiles);
        }
        self.gpu.hide();
        self.kept = Lettering::default();
        exact_uniform::forget_letters();
    }

    /// Draws what the refreshes since the last call asked for. Whether they leave a plan to
    /// [`Self::plan`].
    pub fn draw(&mut self) -> bool {
        let leaves = std::mem::take(&mut self.leaves);
        if !leaves {
            self.gpu.flush();
        }
        leaves
    }

    /// Shows a part of the page as it is now, over `ground` or over what is behind its layer, in
    /// a window with the colours of `display`. What it lacks is there once [`Self::draw`] has drawn it.
    pub fn refresh(
        &mut self,
        top: u32,
        size: Size,
        scale: f32,
        scheme: Scheme,
        ground: Option<[u8; 3]>,
        display: &CGColorSpace,
    ) -> Again {
        // The host can show its view before the first scene.
        if self.scene.header.revision == 0 {
            return Again::No;
        }
        self.moved = true;
        self.end_closed();
        if self.gpu.show_on(display) {
            for surface in self.surfaces.values() {
                surface.layers.relabel(&self.gpu);
            }
        }
        let asks = Asks {
            size,
            scale,
            scheme,
            ground,
        };
        // A scroll alone shows what the other thread has planned, unless that is not enough any more.
        let goes_on = self.is_helped && !self.hurries && self.goes_on(top, asks);
        if goes_on {
            self.system.learn();
        }
        let made = match goes_on {
            true => Some((false, self.surfaces[&top].shift(&self.scene, top))),
            false => self.make(top, asks),
        };
        let Some((moves, shift)) = made else {
            return Again::No;
        };
        let (surfaces, gpu) = (&mut self.surfaces, &mut self.gpu);
        surfaces.get_mut(&top).expect("a part that is up").unseen = 0;
        let (scrollers, scene) = (&self.scrollers, &self.scene);
        let scrolled = |node: u32| offset(scrollers, node, scale);
        let later = |gpu: &Gpu| match gpu.waits() {
            _ if moves => Again::Moves,
            true => Again::Later,
            false => Again::No,
        };
        let surface = &surfaces[&top];
        if !surface.placed && surface.rests(asks, scrolled) {
            return later(gpu);
        }
        if goes_on && !surface.placed {
            self.leaves = true;
            return Again::Next;
        }
        let carrier = |node: u32| {
            let [layer, whole] = scrollers.get(&node)?.layers.clone()?;
            let (x, y, ..) = scene.window_frame(node)?;
            Some((layer, whole, [x + shift[0], y + shift[1]].map(f64::from)))
        };
        let views = &self.views;
        let whole = |node: &u32| match surfaces.get(node) {
            Some(part) => Some(part.whole.clone()),
            None => views.as_ref()?.layer(*node),
        };
        let parts: Vec<_> = surfaces[&top].apart.iter().map(whole).collect();
        let surface = surfaces.get_mut(&top).expect("a part that is shown");
        surface.placed = false;
        let (layers, tiles) = (&mut surface.layers, &mut surface.tiles);
        if goes_on {
            layers.show(gpu, &surface.plan, ground, carrier, &parts);
            if surface.rests(asks, scrolled) {
                return later(gpu);
            }
            self.leaves = true;
            return Again::Next;
        }
        layers.fit(size, scale.into());
        let plan = layers.plan(gpu, tiles, ground, scrolled);
        layers.show(gpu, &plan.layers, ground, carrier, &parts);
        surface.plan = plan.layers;
        surface.asked.extend(&plan.wanted);
        let waits = !surface.asked.is_empty();
        let busy = plan.busy || plan.late || waits || surface.layers.is_drawing();
        self.workers.ask(plan.wanted);
        match busy {
            true => Again::Next,
            false if !moves && !self.closing.is_empty() => Again::Later,
            false => later(&self.gpu),
        }
    }

    /// Makes the page of a part again if it changed. Whether something in it moves, and how far it is
    /// from where the scene has it.
    fn make(&mut self, top: u32, asks: Asks) -> Option<(bool, [f32; 2])> {
        let Asks {
            size,
            scale,
            scheme,
            ..
        } = asks;
        let now = CACurrentMediaTime();
        self.courses.settle(now);
        let mut surface = self.surfaces.remove(&top)?;
        (surface.asks, surface.came) = (Some(asks), false);
        self.kept.swap();
        let links = !self.scene.rows::<ParagraphLinks>().is_empty();
        let turned = |(_, was): &(_, Scheme)| links && *was != scheme;
        if surface.changed || surface.read.as_ref().is_some_and(turned) {
            let apart: Vec<u32> = self.surfaces.keys().chain(&self.far).copied().collect();
            let varied = self.varied();
            let inner = self.surfaces.iter().filter(|(_, it)| it.layers.moves);
            let inner = inner.map(|(top, _)| *top);
            let inner = inner.chain(surface.layers.moves.then_some(top));
            let stays = |node: &u32| {
                self.scene.row::<Material>(*node).is_some()
                    && self.scene.row::<Transform>(*node).is_none()
                    && self.scene.row::<KeyframeAnim>(*node).is_none()
            };
            let materials: Vec<u32> = inner.filter(stays).collect();
            let part = Part {
                top: (top != PAGE).then_some(top),
                apart: &apart,
                casts: surface.layers.moves && self.casters.contains(&top),
                varied: &varied,
                materials: Some(&materials),
                ..Part::default()
            };
            match self.read(part) {
                Ok(mut read) => {
                    // An open dialog is over what comes after it in the page too (HTML, "top layer").
                    let covers = |node| {
                        let presented = |part: &Surface| !part.layers.moves;
                        self.surfaces.get(&node).is_some_and(presented)
                            && self.scene.row::<Dialog>(node).is_some()
                    };
                    read.display.retain_mut(|it| match it.unread {
                        Some(APART) => !covers(it.node),
                        Some(exact_painted::TRANSFORM) => {
                            self.translate_leaf(it);
                            true
                        }
                        _ => true,
                    });
                    if cfg!(target_os = "ios") {
                        read.place_pages(&self.scene);
                    }
                    read.raise();
                    if links {
                        self.mark(&mut read, scheme);
                    }
                    surface.read = Some((read, scheme));
                }
                Err(why) => self.say(why),
            }
            (surface.changed, surface.lowered) = (false, None);
        }
        let shift = surface.shift(&self.scene, top);
        let scrolled = |node: u32| offset(&self.scrollers, node, scale);
        let mut page = surface.turning.take();
        // An image whose picture has come needs the one before it no longer.
        let has_come =
            |look: &Look| look.state == State::Played && self.courses.by(look, now).is_none();
        let come = page.iter().flat_map(|page| &page.changes);
        let come = come.map(|change| &change.look).any(has_come);
        if come
            || surface.moves
            || surface.lowered != Some((scheme, scale))
            || surface.tiles.lacks(size, [0; 2], &self.pictures, scrolled)
        {
            // The colours of the other scheme are there at once.
            let is_still = surface.shown != Some(scheme) || reduces_motion();
            let course = self.vectors.course.get_mut();
            course.seek(now, is_still);
            let read = surface.read.as_ref();
            let lowered = read.map(|(read, _)| self.page(read, shift, scheme, scale, surface.idle));
            page = lowered.map(|(page, refused)| {
                refused.into_iter().for_each(|why| self.say(why));
                page
            });
            let caster = (surface.layers.moves && self.casters.contains(&top)).then_some(top);
            surface.cast(&self.scene, caster, scheme);
            surface.lowered = Some((scheme, scale));
            surface.shown = Some(scheme);
            surface.moves = self.vectors.course.get_mut().moves();
        }
        if let Some(page) = page {
            surface.apart = page.apart.iter().map(|part| part.node).collect();
            let goes = |look: &Look| self.courses.by(look, now);
            let mut looks = page.changes.iter().map(|change| &change.look);
            let turns = looks.any(|look| goes(look).is_some());
            surface.turning = turns.then(|| page.clone());
            let turned = page.turned(|look| self.by(look, now));
            if let Err(why) = surface.tiles.show(&turned) {
                self.say(why);
            }
        }
        self.kept.swap();
        let moves = surface.moves || surface.turning.is_some();
        self.surfaces.insert(top, surface);
        self.give(GIVEN, None);
        Some((moves, shift))
    }

    /// Gives the parts what the workers have made for them, and `still` what it asked for.
    fn give(&mut self, most: usize, mut still: Option<(&mut Tiles, &mut HashSet<RasterKey>)>) {
        let (surfaces, gpu) = (&mut self.surfaces, &mut self.gpu);
        self.workers.give(most, |key, pixels| {
            let asked = surfaces.values_mut();
            let asked = asked.map(|it| (&mut it.tiles, &mut it.asked));
            let asked = asked.chain(
                still
                    .as_mut()
                    .map(|(tiles, asked)| (&mut **tiles, &mut **asked)),
            );
            let mut asked = asked.filter_map(|(tiles, asked)| asked.remove(&key).then_some(tiles));
            match pixels {
                Raster::Copied(pixels) => {
                    let Some(first) = asked.next() else { return };
                    asked.for_each(|tiles| tiles.give(key, pixels.clone()));
                    first.give(key, pixels);
                }
                Raster::Lent(lease) => asked.for_each(|tiles| {
                    if let Some(texture) = tiles.lend(key, lease.is_opaque()) {
                        gpu.lend(texture, lease.clone());
                    }
                }),
            }
        });
    }

    /// The nodes whose opacity a state can change, in order.
    fn varied(&self) -> Vec<u32> {
        let mut varied: Vec<_> = self.looks.iter().filter_map(Look::fades).collect();
        varied.dedup();
        varied
    }

    /// How much of a look shows at `now`, from 0 to 1.
    fn by(&self, look: &Look, now: f64) -> f32 {
        let is_in = || self.states.contains(&(look.state, look.element));
        let on_its_way = self.courses.by(look, now);
        on_its_way.unwrap_or_else(|| f32::from(u8::from(is_in())))
    }

    /// Gives the links of the texts their look.
    fn mark(&mut self, read: &mut Read, scheme: Scheme) {
        for drawing in &mut read.display {
            let links = self.scene.row::<ParagraphLinks>(drawing.node);
            if let (Some((_, links)), Some(text)) = (links, &mut drawing.glyphs) {
                let bytes = link_bytes(&text.source_text, links);
                let is_dark = scheme == Scheme::Dark;
                self.texts.mark(drawing.node, text, &bytes, is_dark, None);
            }
        }
    }

    /// The page without what this renderer does not draw, and why.
    fn page(
        &self,
        read: &Read,
        by: [f32; 2],
        scheme: Scheme,
        scale: f32,
        idle: bool,
    ) -> (Page, Vec<String>) {
        let (pictures, vectors) = (&self.pictures, &self.vectors);
        let mut looks = Cow::Borrowed(&self.looks[..]);
        if self.courses.played().next().is_some() {
            let looks = looks.to_mut();
            looks.extend(self.courses.played());
            looks.sort_by_key(|look| look.node);
        }
        let mut clippers = read.clippers.clone();
        for clipper in &mut clippers {
            let scroller = self.scrollers.get(&clipper.node);
            let [left, top, right, bottom] = scroller.map_or([0.; 4], |it| it.wider);
            let (x, y, width, height) = clipper.clip;
            clipper.clip = (
                x + by[0] - left,
                y + by[1] - top,
                width + left + right,
                height + top + bottom,
            );
        }
        let (of, all) = self.system.of(&self.scene, PaintPass::Resting { idle });
        let outlined = self.bordered.then(|| {
            let bits = |node| grouped(&self.scene, node);
            // AppKit's drawing has these.
            let ink = [0x00000080, 0xffffff8c];
            outlined(&read.display, &self.scene, &self.looks, ink, bits)
        });
        lower_rest(
            outlined.as_ref().unwrap_or(&read.display),
            &clippers,
            pictures,
            vectors,
            Manner {
                scheme,
                scale,
                by,
                looks: &looks,
                lines: &self.lines,
                colours: Colours { of: &of, all },
            },
        )
    }

    fn say(&mut self, why: String) {
        if self.said.is_new(&why) {
            eprintln!("The uniform renderer leaves this out: {why}");
        }
    }
}

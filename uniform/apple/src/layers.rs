//! Shows tiles in Core Animation's layers.
use crate::{
    display::{self, Display},
    encoded::Lease,
};
use exact_gpu_device::*;
use exact_gpu_metal::{LayerMemory, MetalDevice};
use exact_uniform::{Layer, LayerKey, Memory, Plan, Renderer, Shape, Shows, Tile, Tiles};
use objc2::{class, msg_send, rc::Retained, runtime::NSObject};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColorSpace;
use objc2_quartz_core::{
    CACornerMask, CAEdgeAntialiasingMask, CALayer, CATransaction, kCACornerCurveCircular,
    kCACornerCurveContinuous, kCAFilterLinear, kCAFilterNearest,
};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

/// The handles of what every renderer draws with, those of the first renderer, how far apart those of
/// two are, and those of what converts colours and of the tiles.
const KIT: u32 = 1;
const FIRST: u32 = 16;
const RANGE: u32 = 1 << 20;
const DISPLAY: u32 = TILES - RANGE;
const TILES: u32 = 1 << 30;
/// How many textures wait to be drawn into again.
const IDLE: usize = 3;
/// How long the window system can read a texture after the last layer showed it. It says for up to
/// two seconds more that it uses one, as it keeps those that it has read.
const READS: Duration = Duration::from_millis(250);
/// How long a picture of a part of the page waits for the GPU.
const PATIENCE: Duration = Duration::from_secs(1);

/// The GPU, with what every part of a view draws with and into.
pub struct Gpu {
    pub device: MetalDevice,
    submissions: Submissions,
    display: Display,
    textures: Textures,
    /// The memory of pictures, by the texture that is in it, and that of textures that ended, with
    /// the number of the last work that can read each.
    pub lent: HashMap<u32, Lease>,
    returning: Vec<(u64, Lease)>,
    /// What the parts have for the GPU, and the textures in lent memory that end with it.
    frame: Frame,
    ended: Vec<u32>,
    /// Whether it has submitted anything since the last call of [`Self::tidy`].
    drew: bool,
    /// The shaders of a page and of [`DISPLAY_WGSL`](display::DISPLAY_WGSL).
    shaders: [ShaderKey; 2],
    asked: Capabilities,
    renderers: u32,
}

impl Gpu {
    /// `shaders` are those of a page and of [`DISPLAY_WGSL`](display::DISPLAY_WGSL), which the device has.
    /// `asked` is what the renderers use of what it was opened with.
    pub fn open(mut device: MetalDevice, shaders: [ShaderKey; 2], asked: Capabilities) -> Self {
        let mut submissions = Submissions::default();
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        Renderer::make(&mut frame, shaders[0], Format::Bgra8Unorm, KIT, true);
        submissions.submit(&mut device, &frame);
        Self {
            device,
            submissions,
            display: Display::new(DISPLAY),
            textures: Textures {
                held: HashMap::new(),
                idle: vec![],
                next: TILES,
                leaving: vec![],
                keeps: keeps(),
            },
            lent: HashMap::new(),
            returning: vec![],
            frame: Frame {
                commands: vec![],
                bytes: vec![],
            },
            ended: vec![],
            drew: false,
            shaders,
            asked,
            renderers: 0,
        }
    }

    /// Makes what the first tile that is drawn in the colours of a display takes (D11).
    pub fn prepare_display(&mut self) {
        self.display.create(&mut self.frame, self.shaders[1]);
        self.flush();
    }

    /// The tiles of one more page.
    pub fn tiles(&mut self) -> Tiles {
        let first = FIRST + self.renderers * RANGE;
        self.renderers += 1;
        let renderer = Renderer::new(self.shaders[0], Format::Bgra8Unorm, first);
        Tiles::new(renderer.with(KIT).on(self.asked).packed())
    }

    /// Hears what the GPU has done. Gives the number of the last work that is.
    pub fn poll(&mut self) -> u64 {
        for reply in self.device.poll() {
            match reply.body {
                ReplyBody::Committed | ReplyBody::PassTime { .. } | ReplyBody::PipelineReady(_) => {
                }
                other => panic!("{other:?}"),
            }
        }
        let done = self.device.completion_serial().1;
        self.returning.retain(|(last, _)| *last > done);
        done
    }

    /// Gives the GPU what the parts have for it since the last call, as one piece of work. The driver
    /// takes memory for each, and the device waits for the first of a few.
    pub fn flush(&mut self) {
        if !self.frame.commands.is_empty() {
            self.submissions.submit(&mut self.device, &self.frame);
            self.drew = true;
            self.frame.commands.clear();
            self.frame.bytes.clear();
        }
        let last = self.device.completion_serial().0;
        for texture in self.ended.drain(..) {
            let lease = self.lent.remove(&texture);
            self.returning.extend(lease.map(|lease| (last, lease)));
        }
    }

    #[cfg(test)]
    pub fn submitted(&self) -> u64 {
        self.device.completion_serial().0
    }

    /// Gives the memory of a picture to the texture that the next frame makes with this handle.
    pub fn lend(&mut self, texture: u32, lease: Lease) {
        self.device
            .draw_into(Handle::new(texture, 1), lease.memory());
        self.lent.insert(texture, lease);
    }

    /// Takes back the memory of textures that ended, once the GPU has done the next piece of work.
    pub fn take_back(&mut self, textures: Vec<u32>) {
        self.ended.extend(textures);
    }

    /// Adds commands that draw nothing to the next piece of work.
    pub fn submit(&mut self, commands: Vec<Command>) {
        self.frame.commands.extend(commands);
    }

    /// Draws tiles in the colours of the window from now on, which its display shows as they are. Whether
    /// that changes something: each part then calls [`Layers::relabel`].
    pub fn show_on(&mut self, display: &CGColorSpace) -> bool {
        let (before, bare) = self.display.space();
        let Some(ended) = self.display.set(display, self.shaders[1]) else {
            return false;
        };
        for held in self.textures.held.values_mut() {
            if std::mem::take(&mut held.current) && bare {
                held.memory.label(&before).unwrap();
            }
        }
        self.submit(ended);
        true
    }

    /// Ends the textures that have waited longest, past the few that a scroll takes up again.
    fn trim(&mut self) {
        let over = self.textures.idle.len().saturating_sub(IDLE);
        let commands = self.textures.idle.drain(..over).flat_map(|at| {
            self.textures.held.remove(&at);
            display::end(at)
        });
        let commands = commands.collect();
        self.submit(commands);
    }

    /// Draws once into memory of its own, and waits until that has the pixels. None when the GPU has not
    /// drawn them in time, as in the background.
    pub fn still(
        &mut self,
        size: Size,
        draw: impl FnOnce(Handle<TextureView>) -> Frame,
    ) -> Option<LayerMemory> {
        let memory = LayerMemory::new([size.width, size.height]).ok()?;
        let at = self.textures.next;
        self.textures.next += 1;
        self.device.draw_into(Handle::new(at, 1), &memory);
        self.submit(target(at, size).into());
        self.flush();
        let frame = draw(Handle::new(at, 1));
        self.submissions.submit(&mut self.device, &frame);
        self.submit(display::end(at).into());
        let (last, begun) = (self.device.completion_serial().0, Instant::now());
        while self.poll() < last {
            if begun.elapsed() > PATIENCE {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Some(memory)
    }

    /// Ends the textures of a page that is gone.
    pub fn end(&mut self, views: &[Handle<TextureView>]) {
        let commands = views.iter().flat_map(|view| {
            self.textures.held.remove(&view.index);
            display::end(view.index)
        });
        let commands = commands.collect();
        self.submit(commands);
    }

    /// Whether there is memory left that [`Self::tidy`] can let the system have.
    pub fn waits(&self) -> bool {
        let pictures = !self.lent.is_empty() || !self.returning.is_empty();
        pictures || !self.textures.leaving.is_empty() || self.display.waits() || self.drew
    }

    /// Lets the system have the memory that nothing on the screen needs. Whether to call it again a
    /// little later.
    pub fn tidy(&mut self, is_drawing: bool) -> bool {
        let drew = std::mem::take(&mut self.drew);
        if !is_drawing {
            let ended = self.display.rest();
            self.submit(ended);
        }
        self.trim();
        self.flush();
        self.frame.bytes = vec![];
        // The GPU has nothing to do for a frame that only ends textures.
        self.poll();
        let returns = !self.returning.is_empty();
        self.textures.let_go() || returns || self.display.waits() || drew
    }

    /// Lets the system have the memory of what every part has shown, once each is hidden.
    pub fn hide(&mut self) {
        self.flush();
        self.frame.bytes = vec![];
        self.device.trim();
        // The window system reads none of them either.
        for (at, _) in self.textures.leaving.drain(..) {
            if let Some(held) = self.textures.held.get_mut(&at) {
                held.lent = held.memory.let_go();
            }
        }
    }
}

/// The memory that tiles are drawn into, by the number of the texture.
struct Textures {
    held: HashMap<u32, Held>,
    idle: Vec<u32>,
    next: u32,
    /// Those whose memory the system may take once the window system no longer reads them, and when
    /// no layer showed them any more.
    leaving: Vec<(u32, Instant)>,
    /// How many pixels of them are kept.
    keeps: i64,
}

/// A thirty-second of the machine's memory. The system takes it before it takes any that is in use.
fn keeps() -> i64 {
    // SAFETY: Both are public in Foundation, which every app links, and have these types.
    let memory: u64 = unsafe {
        let info: Retained<NSObject> = msg_send![class!(NSProcessInfo), processInfo];
        msg_send![&info, physicalMemory]
    };
    (memory / 32 / 4) as i64
}

struct Held {
    memory: LayerMemory,
    size: [u32; 2],
    /// Whether its colours are those that tiles are drawn in now.
    current: bool,
    /// Whether the system may take it now.
    lent: bool,
}

impl Held {
    /// Whether it has the pixels that were drawn into it.
    fn hold(&mut self) -> bool {
        !std::mem::take(&mut self.lent) || self.memory.hold()
    }
}

impl Textures {
    /// Lets the system take what nothing reads any longer. Whether to look again later.
    fn let_go(&mut self) -> bool {
        let mut again = false;
        self.leaving.retain(|(at, since)| {
            let Some(held) = self.held.get_mut(at) else {
                return false;
            };
            if held.memory.is_in_use() && since.elapsed() < READS {
                again = true;
                return true;
            }
            held.lent = held.memory.let_go();
            false
        });
        again
    }
}

/// What makes the texture and the view of memory that is drawn into.
fn target(at: u32, size: Size) -> [Command; 2] {
    let desc = TextureDesc {
        size,
        format: Format::Bgra8Unorm,
        usage: TextureUsage::RENDER_ATTACHMENT,
        samples: SampleCount::One,
        layers: 0,
    };
    [
        Command::CreateTexture(Handle::new(at, 1), desc),
        Command::CreateTextureView(Handle::new(at, 1), Handle::new(at, 1)),
    ]
}

/// The textures during a plan, and what makes the new ones.
struct Planning<'a> {
    textures: &'a mut Textures,
    device: &'a mut MetalDevice,
    /// What says which colours a tile has. It is read again each time that a tile is shown, and a
    /// display's own take long to read.
    label: Option<CFRetained<CGColorSpace>>,
    made: Vec<Command>,
}

impl Memory for Planning<'_> {
    fn keeps(&self) -> i64 {
        self.textures.keeps
    }

    fn target(&mut self, size: [u32; 2]) -> Handle<TextureView> {
        let textures = &mut *self.textures;
        let ready = |at: &u32| {
            let held = &textures.held[at];
            held.size == size && held.current && !held.memory.is_in_use()
        };
        if let Some(at) = textures.idle.iter().position(ready) {
            let view = Handle::new(textures.idle.remove(at), 1);
            self.back(view);
            return view;
        }
        let at = textures.next;
        textures.next += 1;
        let memory = LayerMemory::new(size).unwrap();
        if let Some(space) = &self.label {
            memory.label(space).unwrap();
        }
        self.device.draw_into(Handle::new(at, 1), &memory);
        let held = Held {
            memory,
            size,
            current: true,
            lent: false,
        };
        textures.held.insert(at, held);
        let [width, height] = size;
        self.made.extend(target(at, Size { width, height }));
        Handle::new(at, 1)
    }

    fn aside(&mut self, view: Handle<TextureView>) {
        self.textures.leaving.push((view.index, Instant::now()));
    }

    fn back(&mut self, view: Handle<TextureView>) -> bool {
        self.textures.leaving.retain(|(at, _)| *at != view.index);
        let held = self.textures.held.get_mut(&view.index);
        held.expect("a texture of a tile").hold()
    }
}

/// The layers that show one layer of the page: `body` in `round` in `clip`, which is `beside` one
/// of the host's or in the root.
struct Panel {
    clip: Retained<CALayer>,
    round: Retained<CALayer>,
    body: Retained<CALayer>,
    beside: Option<Beside>,
    /// What the layers were last told.
    z: Option<f64>,
    masks: Option<bool>,
    at: Option<([i32; 2], [i32; 4], Option<Shape>, [f64; 2])>,
    tiles: HashMap<[i32; 2], (Retained<CALayer>, Tile)>,
}

type Carrier = (Retained<CALayer>, Retained<CALayer>, [f64; 2]);

/// A layer of a view of the host's, by which the page's own are placed.
#[derive(Clone, PartialEq)]
enum Beside {
    /// Below all that a scroller's view holds, and moved with it.
    In(Retained<CALayer>),
    /// Over a view, or over a layer that is over one.
    Over(Retained<CALayer>),
}

/// The layers from this one out to one that is in `around`, if it is somewhere in that.
fn path(mut layer: Retained<CALayer>, around: &CALayer) -> Option<Vec<Retained<CALayer>>> {
    let mut path = vec![];
    loop {
        let parent = layer.superlayer()?;
        path.push(layer);
        if &*parent == around {
            return Some(path);
        }
        layer = parent;
    }
}

/// What to be above in `around` to be over `view` and under the views after it: the view, or the outermost
/// layer around it that would cut off or fade what is in it. But never one that holds the first of `nexts`
/// in `around`, which would then be under it too.
fn above(
    view: &Retained<CALayer>,
    mut nexts: impl Iterator<Item = Retained<CALayer>>,
    around: &CALayer,
) -> Option<Retained<CALayer>> {
    let mut out = path(view.clone(), around)?;
    if let Some(next) = nexts.find_map(|next| path(next, around)) {
        let shared = out.iter().position(|layer| next.contains(layer));
        out.truncate(shared.unwrap_or(out.len()).max(1));
    }
    let cuts = |layer: &Retained<CALayer>| {
        layer.masksToBounds() || layer.opacity() < 1. || layer.mask().is_some()
    };
    let at = out.iter().rposition(cuts).unwrap_or(0);
    Some(out.swap_remove(at))
}

/// Whether a layer is after another in the layer that holds both.
fn is_over(layer: &CALayer, under: &CALayer) -> bool {
    let around = layer.superlayer();
    if around.is_none() || around != under.superlayer() {
        return false;
    }
    let layers = unsafe { around.and_then(|around| around.sublayers()) };
    let mut layers = layers.iter().flatten();
    // The first of the two is the one under.
    layers
        .find(|it| &**it == layer || &**it == under)
        .as_deref()
        == Some(under)
}

/// Below every layer of the host's.
const BELOW: f64 = -((1 << 20) as f64);

/// Shows the tiles of a page in layers.
pub struct Layers {
    /// Whether the platform turns or scales the root, so that its pixels are not the screen's.
    pub moves: bool,
    root: Retained<CALayer>,
    size: Size,
    scale: f64,
    panels: HashMap<LayerKey, Panel>,
    /// The plans whose frames the GPU has not done, the oldest first, each with the number of its work.
    flying: VecDeque<(u64, u64)>,
    /// The textures that no layer shows once the last plan is shown.
    freed: Vec<Handle<TextureView>>,
}

fn layer() -> Retained<CALayer> {
    let layer = CALayer::new();
    layer.setAnchorPoint(CGPoint::ZERO);
    // SAFETY: Core Animation's names for its filters live as long as the process.
    unsafe {
        layer.setMagnificationFilter(kCAFilterNearest);
        layer.setMinificationFilter(kCAFilterNearest);
    }
    layer
}

/// Shows a tile that is turned or scaled without steps, and without a line to the next tile.
fn smooth(tile: &CALayer) {
    // SAFETY: Core Animation's names for its filters live as long as the process.
    unsafe {
        tile.setMagnificationFilter(kCAFilterLinear);
        tile.setMinificationFilter(kCAFilterLinear);
    }
    tile.setEdgeAntialiasingMask(CAEdgeAntialiasingMask::empty());
}

impl Layers {
    /// Shows a page in `root`, whose sublayers nothing else changes. Its y axis runs down.
    pub fn new(root: Retained<CALayer>) -> Self {
        // In a layer that is on a screen, this would fade in all that it holds.
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        root.setMasksToBounds(true);
        CATransaction::commit();
        Self {
            moves: false,
            root,
            size: Size {
                width: 0,
                height: 0,
            },
            scale: 1.,
            panels: HashMap::new(),
            flying: VecDeque::new(),
            freed: vec![],
        }
    }

    /// Shows a screen of `size` device pixels from the next refresh on, `scale` of them to a point.
    pub fn fit(&mut self, size: Size, scale: f64) {
        self.size = size;
        if self.scale != scale {
            self.scale = scale;
            self.clear();
        }
    }

    /// Shows each tile again, as a layer reads the label of its colours with its contents.
    pub fn relabel(&self, gpu: &Gpu) {
        let tiles = self.panels.values().flat_map(|panel| panel.tiles.values());
        for (layer, tile) in tiles {
            match tile.shows {
                Shows::Drawn(view) => {
                    // SAFETY: A layer may have no contents.
                    unsafe { layer.setContents(None) };
                    gpu.textures.held[&view.index].memory.show_in(layer);
                }
                Shows::Colour(colour) => {
                    layer.setBackgroundColor(Some(&gpu.display.colour(colour)));
                }
            }
        }
    }

    /// Whether the GPU has not done all that it was given for this page.
    pub fn is_drawing(&self) -> bool {
        !self.flying.is_empty()
    }

    /// Whether the host has the root in a layer of its own.
    pub fn is_up(&self) -> bool {
        self.root.superlayer().is_some()
    }

    /// Hears from [`Gpu::poll`] what is done.
    pub fn hear(&mut self, tiles: &mut Tiles, done: u64) {
        while let Some((number, _)) = self.flying.pop_front_if(|(_, work)| *work <= done) {
            tiles.done(number);
        }
    }

    fn place(&self, layer: &CALayer, edges: [i32; 4]) {
        let [left, top, right, bottom] = edges.map(|edge| f64::from(edge) / self.scale);
        layer.setPosition(CGPoint::new(left, top));
        layer.setBounds(CGRect::new(
            CGPoint::ZERO,
            CGSize::new(right - left, bottom - top),
        ));
    }

    /// Shows the layers of the last plan over `ground`. `carrier` gives the layer that a scroller's view
    /// moves and clips its content with, if any, that of the whole view, and where that content begins in
    /// the root, in points. `parts` has the layer of the view of each of [`Page::apart`](exact_uniform::Page) that is shown.
    pub fn show(
        &mut self,
        gpu: &mut Gpu,
        plan: &[Layer],
        ground: Option<[u8; 3]>,
        carrier: impl Fn(u32) -> Option<Carrier>,
        parts: &[Option<Retained<CALayer>>],
    ) {
        self.put_all(gpu, plan, ground, carrier, parts);
        self.let_go(gpu);
    }

    /// Gives back the tiles that no plan shows any more, once no layer does.
    pub fn let_go(&mut self, gpu: &mut Gpu) {
        for view in self.freed.drain(..) {
            gpu.textures.idle.push(view.index);
            gpu.textures.leaving.push((view.index, Instant::now()));
        }
        gpu.textures.let_go();
    }

    /// Plans a refresh over `ground`, on any thread. [`Gpu::flush`] draws what it asks for.
    pub fn plan(
        &mut self,
        gpu: &mut Gpu,
        tiles: &mut Tiles,
        ground: Option<[u8; 3]>,
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Plan {
        self.hear(tiles, gpu.poll());
        gpu.trim();
        while let Some(frame) = tiles.feed() {
            gpu.flush();
            gpu.submissions.submit(&mut gpu.device, &frame);
            gpu.drew = true;
            tiles.reuse(frame);
        }
        let mut memory = Planning {
            textures: &mut gpu.textures,
            device: &mut gpu.device,
            label: match gpu.display.space() {
                (_, true) => None,
                (space, false) => Some(space),
            },
            made: vec![],
        };
        let frame = &mut gpu.frame;
        let before = frame.commands.len();
        let (plan, number) = tiles.plan_in(frame, self.size, ground, scrolled, &mut memory);
        let made = memory.made;
        if let Some(number) = number {
            let draws = frame.commands[before..].contains(&Command::EndRenderPass);
            let Textures { held, next, .. } = &mut gpu.textures;
            let size = |at| held.get(&at).map(|held: &Held| held.size);
            gpu.display.convert(frame, before, size, || {
                *next += 1;
                *next - 1
            });
            frame.commands.splice(before..before, made);
            if draws {
                let next = gpu.device.completion_serial().0 + 1;
                self.flying.push_back((number, next));
            }
        }
        gpu.take_back(tiles.returned());
        self.freed.extend(&plan.free);
        plan
    }

    /// Lets the system have the memory of every tile, while none is on a screen. Uses no GPU.
    pub fn hide(&mut self, gpu: &mut Gpu, tiles: &mut Tiles) {
        tiles.hide(&mut Planning {
            textures: &mut gpu.textures,
            device: &mut gpu.device,
            label: None,
            made: vec![],
        });
        tiles.trim();
    }

    /// Shows nothing until the next refresh.
    pub fn clear(&mut self) {
        for (_, panel) in self.panels.drain() {
            panel.clip.removeFromSuperlayer();
        }
    }

    fn put(&self, panel: &mut Panel, beside: Option<Beside>) {
        // The host reorders its views, which can bring one over a layer that was above it.
        let stays = match &beside {
            Some(Beside::Over(layer)) => is_over(&panel.clip, layer),
            _ => panel.clip.superlayer().is_some(),
        };
        if panel.beside == beside && stays {
            return;
        }
        match &beside {
            None => self.root.addSublayer(&panel.clip),
            Some(Beside::In(layer)) => layer.addSublayer(&panel.clip),
            Some(Beside::Over(layer)) => {
                if let Some(around) = layer.superlayer() {
                    around.insertSublayer_above(&panel.clip, Some(layer));
                }
            }
        }
        (panel.beside, panel.at) = (beside, None);
    }

    fn put_all(
        &mut self,
        gpu: &Gpu,
        layers: &[Layer],
        ground: Option<[u8; 3]>,
        carrier_of: impl Fn(u32) -> Option<Carrier>,
        parts: &[Option<Retained<CALayer>>],
    ) {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.panels.retain(|key, panel| {
            let stays = layers.iter().any(|layer| layer.key == *key);
            if !stays {
                panel.clip.removeFromSuperlayer();
            }
            stays
        });
        // The last view that a layer is over, the layer that is over it, and how many parts were before that.
        let (mut view, mut top) = (None, None::<Retained<CALayer>>);
        let mut over = 0;
        for (order, page) in layers.iter().enumerate() {
            let mut panel = self.panels.remove(&page.key).unwrap_or_else(|| {
                let (clip, round, body) = (layer(), layer(), layer());
                clip.addSublayer(&round);
                round.addSublayer(&body);
                Panel {
                    clip,
                    round,
                    body,
                    beside: None,
                    z: None,
                    masks: None,
                    at: None,
                    tiles: HashMap::new(),
                }
            });
            let carrier = carrier_of(page.key.node);
            let within = carrier.as_ref().map(|(layer, ..)| layer.clone());
            let around = within.clone().or_else(|| self.root.superlayer());
            // A page that UIKit has not begun to push is in no window yet.
            let is_in = |part: &&Retained<CALayer>| {
                let around = around.as_deref();
                around.is_some_and(|around| path((*part).clone(), around).is_some())
            };
            let mut new = parts[over..page.over].iter().rev().flatten();
            if let Some(part) = new.find(is_in) {
                (view, top) = (Some(part.clone()), None);
            }
            over = page.over;
            let nexts = (order + 1..=layers.len()).flat_map(|at| {
                let next = layers.get(at);
                let until = next.map_or(parts.len(), |next| next.over);
                let views = parts[layers[at - 1].over..until].iter().flatten();
                let scroller = next.and_then(|next| carrier_of(next.key.node));
                views.cloned().chain(scroller.map(|(_, whole, _)| whole))
            });
            let under = view.as_ref().zip(around.as_deref());
            let under = under.and_then(|(view, around)| above(view, nexts, around));
            let mut to = CGPoint::ZERO;
            let (beside, z) = match (&within, under) {
                (_, Some(layer)) => {
                    let from = within.as_deref().unwrap_or(&self.root);
                    to = from.convertPoint_toLayer(to, layer.superlayer().as_deref());
                    let z = layer.zPosition();
                    let under = top.replace(panel.clip.clone()).unwrap_or(layer);
                    (Some(Beside::Over(under)), z)
                }
                (Some(layer), None) => (Some(Beside::In(layer.clone())), BELOW + order as f64),
                (None, None) => (None, order as f64),
            };
            self.put(&mut panel, beside);
            if panel.z != Some(z) {
                panel.clip.setZPosition(z);
                panel.z = Some(z);
            }
            // Only the ground is behind the lowest tiles, and it shows the same.
            let same = ground
                .filter(|_| (order, page.over) == (0, 0))
                .map(Shows::Colour);
            let shown = |tile: &&Tile| Some(tile.shows) != same;
            let (offset, clip, round) = match carrier {
                Some((_, whole, begins)) => {
                    (view, top) = (Some(whole), None);
                    let [x, y] = begins.map(|edge| -(edge * self.scale).round() as i32);
                    ([0, 0], [x, y, x, y], None)
                }
                None => (page.offset, page.clip, page.round),
            };
            let masks = clip[0] < clip[2];
            if panel.masks != Some(masks) {
                panel.clip.setMasksToBounds(masks);
                panel.masks = Some(masks);
            }
            let at = Some((offset, clip, round, [to.x, to.y]));
            if panel.at != at {
                let edges = round.map_or(clip, |it| it.edges.map(|edge| edge as i32));
                self.place(&panel.clip, clip);
                let CGPoint { x, y } = panel.clip.position();
                panel.clip.setPosition(CGPoint::new(x + to.x, y + to.y));
                self.place(
                    &panel.round,
                    std::array::from_fn(|i| edges[i] - clip[i % 2]),
                );
                let corners = round.unwrap_or_default().corners;
                let continuous = corners != corners.round();
                let corners = corners.round().x;
                let radius = corners.into_iter().fold(0., f32::max);
                let masks = [
                    CACornerMask::LayerMinXMinYCorner,
                    CACornerMask::LayerMaxXMinYCorner,
                    CACornerMask::LayerMaxXMaxYCorner,
                    CACornerMask::LayerMinXMaxYCorner,
                ];
                let round_ones = masks.into_iter().zip(corners).filter(|(_, by)| *by > 0.);
                panel.round.setMasksToBounds(radius > 0.);
                panel.round.setCornerRadius(f64::from(radius) / self.scale);
                panel.round.setCornerCurve(match continuous {
                    true => unsafe { kCACornerCurveContinuous },
                    false => unsafe { kCACornerCurveCircular },
                });
                panel
                    .round
                    .setMaskedCorners(round_ones.map(|(corner, _)| corner).collect());
                // A carried body has its place in `clip` already.
                let from = if clip[0] < clip[2] { edges } else { [0; 4] };
                let by = [0, 1].map(|i| f64::from(offset[i] - from[i]) / self.scale);
                panel.body.setPosition(CGPoint::new(by[0], by[1]));
                panel.at = at;
            }
            // The layers of the tiles that leave show the ones that come.
            let mut spare = vec![];
            panel.tiles.retain(|at, (layer, _)| {
                let stays = page.tiles.iter().filter(shown).any(|tile| tile.at == *at);
                if !stays {
                    spare.push(layer.clone());
                }
                stays
            });
            for tile in page.tiles.iter().filter(shown) {
                let held = panel.tiles.get(&tile.at);
                if held.is_some_and(|(_, held)| held == tile) {
                    continue;
                }
                let (layer, before) = match panel.tiles.remove(&tile.at) {
                    Some((layer, before)) => (layer, Some(before)),
                    None => (spare.pop().unwrap_or_else(|| self.tile(&panel.body)), None),
                };
                let before = before.as_ref();
                if before.is_none_or(|before| before.edges != tile.edges) {
                    self.place(&layer, tile.edges);
                }
                if before.is_none_or(|before| before.opaque != tile.opaque) {
                    layer.setOpaque(tile.opaque);
                }
                if before.is_none_or(|before| before.shows != tile.shows) {
                    match tile.shows {
                        Shows::Drawn(view) => {
                            layer.setBackgroundColor(None);
                            gpu.textures.held[&view.index].memory.show_in(&layer);
                        }
                        Shows::Colour(colour) => {
                            layer.setBackgroundColor(Some(&gpu.display.colour(colour)));
                            // SAFETY: A layer may have no contents.
                            unsafe { layer.setContents(None) };
                        }
                    }
                }
                panel.tiles.insert(tile.at, (layer, tile.clone()));
            }
            spare.iter().for_each(|layer| layer.removeFromSuperlayer());
            self.panels.insert(page.key, panel);
        }
        CATransaction::commit();
    }

    /// A layer for a tile in `body`.
    fn tile(&self, body: &CALayer) -> Retained<CALayer> {
        let layer = layer();
        if self.moves {
            smooth(&layer);
        }
        body.addSublayer(&layer);
        layer
    }
}

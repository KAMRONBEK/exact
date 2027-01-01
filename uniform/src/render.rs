use crate::{
    Bytes, Corners, Gradient, Group, Image, Item, Page, Quad, QuickMap, QuickSet, RasterKey,
    Shadow, Shape, Wash,
    atlas::{Atlas, Place},
    lower::{Placed, placed},
    parts::{Cross, Edges, Making, Needs, Part, meet, parts_of, splits_pixels},
};
use exact_gpu_device::*;
use exact_uniform_text::Mask;
use std::{
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

mod instances;
mod pictures;
use {
    instances::{Instances, KeptTexts, Room},
    pictures::Kept,
};

pub const PAGE_WGSL: &str = include_str!("page.wgsl");

const STRIDE: u32 = 108;
/// How many vectors hold the places of a page's instances, or of as many as have no more. Every
/// device's uniform buffers hold this many after the viewport.
const PLACES: usize = 1023;
const UNIFORM: u64 = 16 * (1 + PLACES as u64);
/// A pass can take its places from any multiple of this in the uniform buffer.
const STEP: u64 = 256;
/// How many instances share one test of whether they are on the screen.
const CHUNK: u32 = 64;
/// The atlas's sides in texels. [`MANY`] holds over a thousand glyphs of a 34-pixel font, and is the
/// first one for a page with more than [`FEW`] masks. The label of a button takes 64 KB, not 1 MB.
const SIDES: [u32; 5] = [256, 512, MANY, 2048, 4096];
const MANY: u32 = 1024;
const FEW: usize = 64;
/// Marks an instance that shows no texels, one that shows its own texture's from their first, and
/// one that shows those at its own pixels.
pub(crate) const NO_MASK: u32 = u32::MAX;
const PICTURE: u32 = u32::MAX - 1;
pub(crate) const DRAWN: u32 = u32::MAX - 2;
/// Pictures this many screens away or nearer are wanted, and those this far or nearer kept.
const WANTED: f32 = 1.;
const KEPT: f32 = 2.;

pub fn vertex_layout() -> VertexLayout {
    let format = |location| match location {
        6 => VertexFormat::Unorm8x4,
        7 | 8 => VertexFormat::Uint32,
        _ => VertexFormat::Float32x4,
    };
    VertexLayout {
        stride: u64::from(STRIDE),
        step: VertexStep::Instance,
        attributes: (0..9u32)
            .map(|location| VertexAttribute {
                format: format(location),
                offset: u64::from(location.min(6) * 16 + location.saturating_sub(6) * 4),
                location,
            })
            .collect(),
    }
}

impl Quad {
    /// What the shader reads. `mask` is the texel of the atlas that the quad's first pixel shows.
    #[inline(always)]
    fn bytes(&self, mask: u32) -> [u8; STRIDE as usize] {
        let parts = [
            self.outer.edges,
            self.outer.corners.x,
            self.outer.corners.y,
            self.hole.edges,
            self.hole.corners.x,
            self.hole.corners.y,
        ];
        let mut out = [0; STRIDE as usize];
        let words = out.as_chunks_mut::<4>().0;
        for (word, value) in words.iter_mut().zip(parts.as_flattened()) {
            *word = value.to_le_bytes();
        }
        [words[24], words[25], words[26]] =
            [self.colour, mask.to_le_bytes(), self.group.to_le_bytes()];
        out
    }
}

impl Image {
    /// What enlarges it is in place of a hole's corners. A tinted one is drawn as the shadow inside a box
    /// is, whose mask says too where nothing shows: here a cell is a pixel, and none repeats.
    fn quad(&self) -> Quad {
        let corners = match (self.tint, self.enlarged) {
            (Some(_), _) => {
                let [width, height] = self.key.size;
                Corners {
                    x: [0.; 4],
                    y: [1., 0., 0., (width + height * 4096) as f32],
                }
            }
            (None, enlarged) => enlarged.map(|it| it.corners()).unwrap_or_default(),
        };
        Quad {
            outer: self.shape,
            hole: Shape {
                edges: [0.; 4],
                corners,
            },
            group: self.group,
            colour: self.tint.unwrap_or([255; 4]),
        }
    }
}

impl Gradient {
    /// The line and the ramp's length, which a gradient has in place of a hole's corners.
    fn quad(&self) -> Quad {
        Quad {
            outer: self.shape,
            hole: Shape {
                edges: [0.; 4],
                corners: Corners {
                    x: self.line.map(|part| part as f32),
                    y: [self.ramp.length as f32, 0., 0., 0.],
                },
            },
            group: self.group,
            colour: [255; 4],
        }
    }
}

impl Shadow {
    /// Which cells repeat and how large a cell is are in place of the corners of the mask's box, or
    /// of the hole that a shadow inside its box does not have.
    fn quad(&self) -> Quad {
        let ([column, row], [across, down]) = (self.middle, self.again);
        if self.inset {
            let [x, y, ..] = self.of.edges;
            let [right, down_to] = [
                self.origin[0] - x.floor() as i32,
                self.origin[1] - y.floor() as i32,
            ];
            let [width, height] = self.mask.size;
            return Quad {
                outer: self.of,
                hole: Shape {
                    edges: [0.; 4],
                    corners: Corners {
                        x: [column, row, across, down].map(|cells| cells as f32),
                        y: [
                            self.cell as f32,
                            right as f32,
                            down_to as f32,
                            (width + height * 4096) as f32,
                        ],
                    },
                },
                group: self.group,
                colour: self.colour,
            };
        }
        Quad {
            outer: Shape {
                edges: self.edges(),
                corners: Corners {
                    x: [column, row, across, down].map(|cells| cells as f32),
                    y: [self.cell as f32, 0., 0., 0.],
                },
            },
            hole: self.of,
            group: self.group,
            colour: self.colour,
        }
    }
}

/// The texture that an instance shows a part of.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shows {
    None,
    /// By its index in the atlas.
    Atlas(usize),
    Picture(RasterKey),
    /// What was drawn of a fade, by its index in the page.
    Fade(usize),
}

/// Consecutive instances of one group in one fade, and the box around them. What does not show
/// the atlas is alone in its own, and what the exact shader draws only the edges of.
pub(crate) struct Chunk {
    needs: Needs,
    /// What is around the pixels that the exact shader does not draw, if it is for one instance: its
    /// box, or its hole.
    around: Option<Shape>,
    pub instances: Range<u32>,
    /// Whether they are boxes of colours that nothing shows through.
    opaque: bool,
    pub group: usize,
    /// The group that decides which layer this is in. A fade is in one layer, with all in it.
    pub mover: usize,
    pub bounds: [f32; 4],
    pub shows: Shows,
    /// The innermost fade around it.
    pub fade: Option<usize>,
    /// How many of [`Page::apart`] it is over.
    pub over: usize,
}

/// A fade among the instances.
struct Drawn {
    /// The nearest fade around it.
    within: Option<usize>,
    /// The chunk that lays it on what is around it, if it draws anything.
    chunk: Option<usize>,
}

/// An opaque box with square corners. Where one covers the screen, nothing under it shows.
pub(crate) struct Cover {
    /// The instance after it.
    pub end: u32,
    pub group: usize,
    pub edges: [f32; 4],
    pub colour: [u8; 3],
}

/// An instance's edges, and a hash of what it draws there that no place on the atlas changes.
#[derive(Clone, Copy)]
pub(crate) struct Mark {
    pub edges: [f32; 4],
    pub hash: u64,
}

/// The texture that a range of instances shows a part of: a picture by its handle, or a texture of the
/// atlas or a sheet by its index. `Any` is for those that show none, which draw with whatever texture is bound.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Texels {
    Any,
    Atlas(usize),
    Picture(u32),
    Sheet(usize),
}

/// Instances to draw together, with the box of the pixels that they touch.
pub(crate) type Draws = Vec<(Texels, Part, Range<u32>, Edges)>;

/// What is drawn into a target: the colour it is cleared to, premultiplied, and ranges of
/// instances.
pub(crate) struct Pass {
    pub clear: [u8; 4],
    pub draws: Draws,
    /// What is drawn before, each into a clear sheet as large as the target. One shows only those
    /// after it, so the last is drawn first.
    pub sheets: Vec<Draws>,
}

impl Chunk {
    pub fn picture(&self) -> Option<RasterKey> {
        match self.shows {
            Shows::Picture(key) => Some(key),
            _ => None,
        }
    }

    /// Where it shows on a screen of this size.
    fn shown(&self, screen: [f32; 2], placed: &[Placed]) -> Option<[f32; 4]> {
        let Placed { offset, clip, .. } = placed[self.group];
        let edges: [f32; 4] = std::array::from_fn(|i| {
            let edge = self.bounds[i] + offset[i % 2];
            match i {
                0 | 1 => edge.max(clip[i]).max(0.),
                _ => edge.min(clip[i]).min(screen[i - 2]),
            }
        });
        (edges[0] < edges[2] && edges[1] < edges[3]).then_some(edges)
    }

    /// How far it is from where it would show, in screens. Zero when it touches there.
    fn away(&self, screen: [f32; 2], placed: &[Placed]) -> f32 {
        placed[self.group].away(self.bounds, screen)
    }
}

/// Keeps a page and draws it into a texture view of one format, scrolled or not. It owns the
/// handles of each kind from `first_handle` up, so the host's own are below, and submits
/// nothing: the host submits the frames in order.
pub struct Renderer {
    key: ShaderKey,
    format: Format,
    first_handle: u32,
    /// The first handle of the pipelines that it draws with and of what they need.
    kit: u32,
    /// Whether the device draws from an instance other than the first.
    base_instance: bool,
    /// Whether the kit was made for passes that have their places side by side in the uniform buffer,
    /// and from which byte on the next one has them.
    packs: bool,
    from: u32,
    /// The instance buffer's handle and how many quads it holds. A larger list takes a new
    /// buffer, because a destroyed handle cannot be used again.
    buffer: Option<(u32, u32)>,
    next_buffer: u32,
    ready: bool,
    pub(crate) atlas: Atlas,
    /// The handle and side of each of the atlas's textures. A texture, its view and the bind group that
    /// shows it to the first room share one handle.
    textures: Vec<(u32, u32)>,
    pictures: QuickMap<RasterKey, Kept>,
    /// The pictures of the page that it makes by itself.
    washes: QuickMap<RasterKey, Wash>,
    /// How many times [`Self::forget`] was called.
    forgets: u64,
    next_texture: u32,
    /// The number of what [`Self::show`] was given last, which no other renderer's has.
    pub(crate) drawing: u64,
    pub(crate) groups: Vec<Group>,
    /// All instances, in one room unless the places of the page are more than a uniform buffer holds.
    rooms: Vec<Room>,
    /// The uniform buffer of each room: its handle, and its bytes as last written.
    uniforms: Vec<(u32, Vec<u8>)>,
    /// The bind group that shows a texture to a room after the first.
    binds: QuickMap<(usize, u32), u32>,
    pub(crate) chunks: Vec<Chunk>,
    pub(crate) covers: Vec<Cover>,
    pub(crate) marks: Vec<Mark>,
    kept: KeptTexts,
    /// The page's fades, each after the one it is in.
    fades: Vec<Drawn>,
    /// The handle and size of each texture that fades are drawn into, and those outgrown.
    sheets: Vec<(u32, [u32; 2])>,
    outgrown: Vec<u32>,
    /// What the next frame writes: masks of the atlas, and the page's instances.
    masks: Vec<(Place, Mask)>,
    instances: Option<Vec<u8>>,
    /// The textures in memory of the host's that ended since [`Self::returned`].
    returned: Vec<u32>,
    /// An empty frame that holds memory.
    spare: Frame,
}

/// The use of a texture that the CPU writes.
const WRITTEN: TextureUsage =
    TextureUsage(TextureUsage::TEXTURE_BINDING.0 | TextureUsage::COPY_DST.0);

const EMPTY: Frame = Frame {
    commands: vec![],
    bytes: vec![],
};

/// Draws that are over so many of [`Page::apart`], and in the scroller that is pulled or not.
pub(crate) struct Shown {
    pub over: usize,
    pub held: bool,
    pub draws: Draws,
}

static DRAWINGS: AtomicU64 = AtomicU64::new(1);
/// In device pixels, as much as a 64th of a CSS pixel has at a scale of 4.
const STRIP: f32 = 1. / 16.;
/// The most bytes of pictures that a frame of [`Renderer::feed`] writes, unless a row has more.
const PART: usize = 2 << 20;
/// The most bytes of a frame that are kept for the next.
const SPARE: usize = 8 << 20;
/// About as many bytes as a frame writes after its pictures.
const REST: usize = 1 << 16;

pub(crate) fn append(frame: &mut Frame, bytes: &[u8]) -> ByteRange {
    let offset = frame.bytes.len() as u32;
    frame.bytes.extend_from_slice(bytes);
    ByteRange {
        offset,
        length: bytes.len() as u32,
    }
}

/// Whether a group cuts something with these edges.
pub(crate) fn cuts(Group { clip, corners, .. }: &Group, edges: [f32; 4]) -> bool {
    let out = |i: usize, by: f32| match i {
        0 | 1 => edges[i] < clip[i] + by,
        _ => edges[i] > clip[i] - by,
    };
    let corners = corners.reaches();
    // Each corner's side in x and in y, in the order of the edges.
    let sides = [[0, 1], [2, 1], [2, 3], [0, 3]];
    (0..4).any(|i| out(i, 0.))
        || (0..4).any(|i| {
            let ([x, y], [rx, ry]) = (sides[i], [corners.x[i], corners.y[i]]);
            rx > 0. && ry > 0. && out(x, rx) && out(y, ry)
        })
}

/// The nearest group around something with these edges that moves it or cuts it, from the one it
/// is in. Most boxes that clip cut nothing, and what is in them can share the group around.
fn clipping(groups: &[Group], mut group: usize, edges: [f32; 4]) -> usize {
    while group != 0 && !groups[group].scrolls && !cuts(&groups[group], edges) {
        group = groups[group].within;
    }
    group
}

/// Ends a texture with its view and bind group.
pub(crate) fn destroy(frame: &mut Frame, index: u32) {
    frame.commands.extend([
        Command::Destroy(Kind::BindGroup, Handle::new(index, 1)),
        Command::Destroy(Kind::TextureView, Handle::new(index, 1)),
        Command::Destroy(Kind::Texture, Handle::new(index, 1)),
    ]);
}

/// Makes a shader's module, the layout of its one bind group and a pipeline for each of `drawn`, which has the
/// entries and the target of one that draws a strip. The handles of each kind are from `first` on.
pub(crate) fn program<const N: usize>(
    frame: &mut Frame,
    first: u32,
    key: ShaderKey,
    kinds: &[(Stages, BindingKind)],
    drawn: [(&str, &str, ColorTarget); N],
) {
    let layout = (0..).zip(kinds.iter().copied());
    let layout = layout.map(|(binding, (visibility, kind))| BindingLayout {
        binding,
        visibility,
        kind,
    });
    frame.commands.extend([
        Command::CreateBakedShaderModule(Handle::new(first, 1), key, Capabilities::default()),
        Command::CreateBindGroupLayout(Handle::new(first, 1), layout.collect()),
        Command::CreatePipelineLayout(Handle::new(first, 1), vec![Handle::new(first, 1)]),
    ]);
    for (at, (vertex, entry, target)) in (first..).zip(drawn) {
        let [vertex_entry, fragment_entry] =
            [vertex, entry].map(|entry| append(frame, entry.as_bytes()));
        let pipeline = PipelineDesc {
            layout: Handle::new(first, 1),
            shader: Handle::new(first, 1),
            vertex_entry,
            fragment_entry: Some(fragment_entry),
            vertices: vec![],
            targets: vec![target],
            depth: None,
            topology: Topology::TriangleStrip,
            strip_index: None,
            samples: SampleCount::One,
            cull: Cull::None,
            front: FrontFace::Ccw,
        };
        let pipeline = Command::CreateRenderPipeline(Handle::new(at, 1), pipeline);
        frame.commands.push(pipeline);
    }
}

/// A target that what is drawn, which is premultiplied, goes over.
pub(crate) fn over(format: Format) -> ColorTarget {
    let over = BlendComponent {
        src: BlendFactor::One,
        dst: BlendFactor::OneMinusSrcAlpha,
        operation: BlendOp::Add,
    };
    ColorTarget {
        format,
        blend: Some(BlendState {
            color: over.clone(),
            alpha: over,
        }),
        write_mask: 15,
    }
}

impl Renderer {
    /// `key` names [`PAGE_WGSL`] baked for the device.
    pub fn new(key: ShaderKey, format: Format, first_handle: u32) -> Self {
        Self {
            key,
            format,
            first_handle,
            kit: first_handle,
            base_instance: false,
            packs: false,
            from: 0,
            buffer: None,
            next_buffer: first_handle,
            ready: false,
            atlas: Atlas::new(SIDES[0]),
            textures: vec![],
            pictures: QuickMap::default(),
            washes: QuickMap::default(),
            forgets: 0,
            next_texture: first_handle,
            drawing: 0,
            groups: vec![],
            rooms: vec![Room::default()],
            uniforms: vec![],
            binds: QuickMap::default(),
            chunks: vec![],
            covers: vec![],
            marks: vec![],
            kept: KeptTexts::default(),
            fades: vec![],
            sheets: vec![],
            outgrown: vec![],
            masks: vec![],
            instances: None,
            returned: vec![],
            spare: EMPTY,
        }
    }

    /// Has it draw with what [`Self::make`] made, not with its own.
    pub fn with(mut self, kit: u32) -> Self {
        self.kit = kit;
        self
    }

    /// Has it draw on a device that was opened with these capabilities.
    pub fn on(mut self, has: Capabilities) -> Self {
        self.base_instance = has.contains(Capabilities::BASE_INSTANCE);
        self
    }

    /// Has it write the places of all tiles of a frame before the first pass, with a kit that was made
    /// for that. Else a tile's places replace those of the one before, and that takes a copy between
    /// their passes.
    pub fn packed(mut self) -> Self {
        self.packs = true;
        self
    }

    /// The chunks that show on a screen, where, and whether the renderer has the picture of each.
    pub(crate) fn shown(
        &self,
        screen: [f32; 2],
        placed: &[Placed],
    ) -> Vec<(usize, [f32; 4], bool)> {
        let shown = self.chunks.iter().enumerate().filter_map(|(at, chunk)| {
            let has = chunk.picture().is_none_or(|key| self.has(&key));
            Some((at, chunk.shown(screen, placed)?, has))
        });
        shown.collect()
    }

    /// Draws `page` from the next frame on. Fails, and then draws no page, when more rounded boxes cut
    /// one thing than a uniform buffer holds, or when a mask is larger than a texture.
    pub fn show(&mut self, page: &Page) -> Result<(), String> {
        self.drawing = DRAWINGS.fetch_add(1, Ordering::Relaxed);
        self.chunks.clear();
        self.covers.clear();
        self.marks.clear();
        self.fades.clear();
        self.groups.clone_from(&page.groups);
        let washes = page.washes.iter().map(|wash| (wash.key, wash.clone()));
        self.washes = washes.collect();
        let made = self.instances(page)?;
        if made.rooms.iter().any(|room| room.places() > PLACES) {
            return Err("more rounded boxes in each other cut one thing than the uniform renderer has room for; fix: take rounded corners from some of them".into());
        }
        self.rooms = made.rooms;
        self.chunks = made.chunks;
        self.covers = made.covers;
        self.marks = made.marks;
        self.fades = made.fades;
        self.instances = Some(made.data);
        self.kept = made.kept;
        Ok(())
    }

    /// The pictures near the screen that the renderer has no pixels for, the nearest first. The
    /// host answers each with [`Renderer::give`], from any thread it likes; until then a frame
    /// is drawn without it.
    pub fn wanted(&self, size: Size, scrolled: impl Fn(u32) -> [i32; 2]) -> Vec<RasterKey> {
        let screen = [size.width as f32, size.height as f32];
        self.wanted_in(screen, &placed(&self.groups, scrolled))
    }

    pub(crate) fn wanted_in(&self, screen: [f32; 2], placed: &[Placed]) -> Vec<RasterKey> {
        let mut near: Vec<(f32, RasterKey)> = self
            .chunks
            .iter()
            .filter_map(|chunk| Some((chunk.away(screen, placed), chunk.picture()?)))
            .filter(|(away, key)| *away <= WANTED && !self.has(key))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut seen = QuickSet::default();
        near.retain(|(_, key)| seen.insert(*key));
        near.into_iter().map(|(_, key)| key).collect()
    }

    /// The frame that clears `target` to `background`, an opaque colour, and draws the page
    /// over it. `scrolled` gives how far, in device pixels, a node's content has moved right
    /// and down. A frame that only scrolls writes the groups that moved and no instance.
    pub fn draw(
        &mut self,
        target: Handle<TextureView>,
        size: Size,
        background: [u8; 3],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Frame {
        let screen = [size.width as f32, size.height as f32];
        let placed = placed(&self.groups, scrolled);
        let near = self.near(screen, &placed);
        let near = near.filter_map(Chunk::picture).collect();
        let mut frame = self.begin();
        self.forget(&mut frame, &near, 0);
        self.make_shown(screen, &placed);
        self.upload(&mut frame);
        let [red, green, blue] = background;
        let pass = self.pass(
            screen,
            &placed,
            0..u32::MAX,
            0..self.chunks.len(),
            [red, green, blue, 255],
        );
        self.encode(&mut frame, target, screen, &placed, pass);
        frame
    }

    /// Takes back a frame that was submitted. The next one is made in its memory: a frame that
    /// writes pictures is large, and allocators keep what is freed of that size.
    pub fn reuse(&mut self, mut frame: Frame) {
        let held = self.spare.bytes.capacity()..=SPARE;
        if held.contains(&frame.bytes.capacity()) {
            frame.commands.clear();
            frame.bytes.clear();
            self.spare = frame;
        }
    }

    /// Lets go of what it keeps of the texts on its page, which only makes the next page slower.
    pub(crate) fn forget_texts(&mut self) {
        self.kept = KeptTexts::default();
    }

    /// Lets go of the memory kept for the next frame, which then takes new.
    pub fn trim(&mut self) {
        self.spare = EMPTY;
    }

    /// The chunks of pictures that are kept where they are now.
    pub(crate) fn near(&self, screen: [f32; 2], placed: &[Placed]) -> impl Iterator<Item = &Chunk> {
        let pictures = self.chunks.iter().filter(|chunk| chunk.picture().is_some());
        pictures.filter(move |chunk| chunk.away(screen, placed) <= KEPT)
    }

    /// An empty frame in the memory of the last one that was submitted.
    pub(crate) fn memory(&mut self) -> Frame {
        std::mem::replace(&mut self.spare, EMPTY)
    }

    /// A frame that makes what the renderer keeps and does not have yet.
    pub(crate) fn begin(&mut self) -> Frame {
        let mut frame = self.memory();
        self.prepare(&mut frame);
        frame
    }

    /// Adds what makes that to a frame.
    pub(crate) fn prepare(&mut self, frame: &mut Frame) {
        if let Some(data) = self.instances.take().filter(|data| !data.is_empty()) {
            let buffer = self.buffer(frame, data.len() as u32 / STRIDE);
            // An empty frame takes them where they are: those of a long page are more than a megabyte.
            let bytes = match frame.bytes.is_empty() {
                true => {
                    let length = data.len() as u32;
                    frame.bytes = data;
                    ByteRange { offset: 0, length }
                }
                false => append(frame, &data),
            };
            frame.commands.push(Command::WriteBuffer {
                buffer,
                offset: 0,
                bytes,
            });
        }
        if !self.ready {
            self.create(frame);
            self.ready = true;
        }
        if self.fades.is_empty() {
            let unused = self.sheets.drain(..).map(|(index, _)| index);
            self.outgrown.extend(unused);
        }
        for index in std::mem::take(&mut self.outgrown) {
            destroy(frame, index);
        }
        self.make_textures(frame);
        let mut new = std::mem::take(&mut self.masks);
        new.sort_unstable_by_key(|(place, _)| (place.texture, place.at[1], place.at[0]));
        // A write is a copy of its own for the driver and the GPU, and new masks are mostly side by side.
        for run in new.chunk_by(|(left, _), (right, _)| left.is_beside(right)) {
            let (Place { texture, at, .. }, _) = run[0];
            let width: u32 = run.iter().map(|(place, _)| place.size[0]).sum();
            let height = run.iter().map(|(place, _)| place.size[1]).max();
            let (offset, length) = (frame.bytes.len() as u32, width * height.unwrap_or(0));
            frame.bytes.resize((offset + length) as usize, 0);
            for (place, mask) in run {
                let left = offset + place.at[0] - at[0];
                let rows = frame.bytes[left as usize..].chunks_mut(width as usize);
                for (row, part) in rows.zip(mask.coverage.chunks_exact(mask.width as usize)) {
                    row[..part.len()].copy_from_slice(part);
                }
            }
            let region = Rect {
                x: at[0],
                y: at[1],
                width,
                height: length / width,
            };
            let texture = Handle::new(self.textures[texture].0, 1);
            let bytes = ByteRange { offset, length };
            let write = Command::WriteTexture(texture, region, bytes, width, 0);
            frame.commands.push(write);
        }
    }

    /// What a pass draws of `instances`, which are in `chunks`, on a target of this size, over
    /// `behind`, premultiplied. Clearing to a colour costs a GPU less than blending it over every pixel.
    pub(crate) fn pass(
        &self,
        screen: [f32; 2],
        placed: &[Placed],
        instances: Range<u32>,
        chunks: impl Iterator<Item = usize>,
        behind: [u8; 4],
    ) -> Pass {
        let cover = self.cover(screen, placed, &instances);
        let (first, clear) = cover.map_or((instances.start, behind), |cover| {
            let [red, green, blue] = cover.colour;
            (cover.end, [red, green, blue, 255])
        });
        let (draws, sheets) =
            self.visible(screen, placed, first..instances.end, chunks, &(0..0), None);
        Pass {
            clear,
            draws: draws.into_iter().flat_map(|shown| shown.draws).collect(),
            sheets,
        }
    }

    /// Adds a pass to a frame that [`Renderer::begin`] made.
    pub(crate) fn encode(
        &mut self,
        frame: &mut Frame,
        target: Handle<TextureView>,
        screen: [f32; 2],
        placed: &[Placed],
        Pass {
            clear,
            draws,
            sheets,
        }: Pass,
    ) {
        self.place(frame, screen, placed);
        self.draw_sheets(frame, screen, sheets);
        self.draw_into(frame, target, clear, None, draws);
    }

    /// The same for some tiles, each with its target and its size.
    pub(crate) fn encode_all(
        &mut self,
        frame: &mut Frame,
        tiles: Vec<(Handle<TextureView>, [u32; 2], Vec<Placed>, Pass)>,
    ) {
        let vectors = self.rooms.iter().map(|room| 1 + room.places()).max();
        let step = (16 * vectors.unwrap_or(1) as u64).next_multiple_of(STEP);
        // Each buffer has room for all that begin in its first half.
        if !self.packs || tiles.len() < 2 || (tiles.len() as u64 - 1) * step > UNIFORM {
            for (view, sides, within, pass) in tiles {
                self.encode(frame, view, sides.map(|side| side as f32), &within, pass);
            }
            return;
        }
        self.make_uniforms(frame);
        for (nth, (_, sides, within, _)) in tiles.iter().enumerate() {
            for room in 0..self.rooms.len() {
                let places = self.places(room, sides.map(|side| side as f32), within);
                let bytes = append(frame, &places);
                let uniform = &mut self.uniforms[room];
                frame.commands.push(Command::WriteBuffer {
                    buffer: Handle::new(uniform.0, 1),
                    offset: nth as u64 * step,
                    bytes,
                });
                if nth == 0 {
                    uniform.1 = places;
                }
            }
        }
        for (nth, (view, sides, _, pass)) in tiles.into_iter().enumerate() {
            self.from = nth as u32 * step as u32;
            self.draw_sheets(frame, sides.map(|side| side as f32), pass.sheets);
            self.draw_into(frame, view, pass.clear, None, pass.draws);
        }
        self.from = 0;
    }

    pub(crate) fn draw_sheets(&mut self, frame: &mut Frame, screen: [f32; 2], sheets: Vec<Draws>) {
        self.make_sheets(frame, sheets.len(), screen.map(|side| side as u32));
        self.bind_rooms(frame);
        for (sheet, draws) in sheets.into_iter().enumerate().rev() {
            let view = Handle::new(self.sheets[sheet].0, 1);
            self.draw_into(frame, view, [0; 4], Some(screen), draws);
        }
    }

    /// Makes at least so many sheets that hold a target of this size.
    fn make_sheets(&mut self, frame: &mut Frame, count: usize, size: [u32; 2]) {
        for nth in 0..count {
            let has = self.sheets.get(nth).copied();
            let has = has.filter(|(_, has)| has[0] >= size[0] && has[1] >= size[1]);
            if has.is_some() {
                continue;
            }
            let index = self.next_texture;
            self.next_texture += 1;
            match self.sheets.get_mut(nth) {
                Some(sheet) => {
                    let grown = [0, 1].map(|axis| sheet.1[axis].max(size[axis]));
                    // This frame may have drawn with the one before.
                    self.outgrown.push(sheet.0);
                    *sheet = (index, grown);
                }
                None => self.sheets.push((index, size)),
            }
            let size = self.sheets[nth].1;
            let usage = TextureUsage::TEXTURE_BINDING | TextureUsage::RENDER_ATTACHMENT;
            self.create_texture(frame, index, size, self.format, usage, None);
        }
    }

    /// One pass. `part` is how much of the target it draws, from the top left, if not all.
    fn draw_into(
        &self,
        frame: &mut Frame,
        target: Handle<TextureView>,
        clear: [u8; 4],
        part: Option<[f32; 2]>,
        draws: Draws,
    ) {
        let (mut commands, mut reads) = (vec![], vec![]);
        if let (Some([width, height]), false) = (part, draws.is_empty()) {
            let [zero, one, width, height] = [0., 1., width, height].map(Scalar::new);
            commands.push(Command::SetViewport(Viewport {
                x: zero,
                y: zero,
                width,
                height,
                min_depth: zero,
                max_depth: one,
            }));
        }
        self.add(&draws, None, &mut commands, &mut reads);
        reads.sort_unstable();
        reads.dedup();
        frame.commands.push(Command::BeginRenderPass(PassDesc {
            colors: vec![ColorAttachment {
                view: target,
                resolve: None,
                load: ColorLoad::Clear(clear.map(|part| Scalar::new(f32::from(part) / 255.))),
                store: Store::Store,
            }],
            depth: None,
            reads: reads
                .into_iter()
                .map(|index| Handle::new(index, 1))
                .collect(),
            pass: 0,
        }));
        frame.commands.append(&mut commands);
        frame.commands.push(Command::EndRenderPass);
    }

    /// Adds draws to a pass, or those that touch the box `within`, and the textures that they read.
    pub(crate) fn add(
        &self,
        draws: &Draws,
        within: Option<Edges>,
        commands: &mut Vec<Command>,
        reads: &mut Vec<u32>,
    ) {
        let Some((buffer, holds)) = self.buffer else {
            return;
        };
        let (mut bound, mut shown, mut with, mut has_buffer) = (None, None, None, false);
        let buffer = Handle::new(buffer, 1);
        let named = |texels| match texels {
            Texels::Any => None,
            Texels::Atlas(nth) => Some(self.textures[nth].0),
            Texels::Picture(index) => Some(index),
            Texels::Sheet(sheet) => Some(self.sheets[sheet].0),
        };
        for &(texels, part, Range { start, end }, touched) in draws {
            if within.is_some_and(|within| !meet(touched, within)) {
                continue;
            }
            // A box takes the texture that is bound, or else the first one that will be.
            let next = || draws.iter().find_map(|(texels, ..)| named(*texels));
            let texture = named(texels).or(bound).or_else(next);
            let texture = texture.unwrap_or(self.textures[0].0);
            bound = Some(texture);
            reads.push(texture);
            let (pipeline, vertices) = part.drawn();
            if with.replace(pipeline) != Some(pipeline) {
                commands.push(Command::SetPipeline(Handle::new(self.kit + pipeline, 1)));
            }
            for (group, Range { start, end }) in self.in_rooms(texture, start..end) {
                if shown.replace(group) != Some(group) {
                    let group = Handle::new(group, 1);
                    commands.push(match self.packs {
                        true => Command::SetBindGroupOffsets(0, group, vec![self.from]),
                        false => Command::SetBindGroup(0, group),
                    });
                }
                let instances = if self.base_instance {
                    if !std::mem::replace(&mut has_buffer, true) {
                        let bytes = u64::from(holds * STRIDE);
                        commands.push(Command::SetVertexBuffer(0, buffer, 0, bytes));
                    }
                    Span { start, end }
                } else {
                    let [offset, bytes] =
                        [start, end - start].map(|count| u64::from(count * STRIDE));
                    commands.push(Command::SetVertexBuffer(0, buffer, offset, bytes));
                    Span {
                        start: 0,
                        end: end - start,
                    }
                };
                commands.push(Command::Draw(
                    Span {
                        start: 0,
                        end: vertices,
                    },
                    instances,
                ));
            }
        }
    }

    /// The parts of a range of instances that are in one room each, with the bind group that shows the
    /// texture there.
    fn in_rooms(
        &self,
        texture: u32,
        Range { start, end }: Range<u32>,
    ) -> impl Iterator<Item = (u32, Range<u32>)> {
        let after = self.rooms.partition_point(|room| room.first <= start);
        let rooms = after - 1..self.rooms.len();
        let rooms = rooms.take_while(move |room| self.rooms[*room].first < end);
        rooms.map(move |room| {
            let next = self.rooms.get(room + 1).map_or(end, |next| next.first);
            let group = match room {
                0 => texture,
                _ => self.binds[&(room, texture)],
            };
            (group, start.max(self.rooms[room].first)..end.min(next))
        })
    }

    /// Makes the bind groups that show every texture to each room after the first, and ends those that
    /// show one that has ended.
    fn bind_rooms(&mut self, frame: &mut Frame) {
        if self.rooms.len() == 1 && self.binds.is_empty() {
            return;
        }
        let atlas = self.textures.iter().map(|(index, _)| *index);
        let sheets = self.sheets.iter().map(|(index, _)| *index);
        let pictures = self.pictures.values().filter(|kept| kept.is_made());
        let pictures = pictures.map(|kept| kept.texture);
        let mut textures: Vec<u32> = atlas.chain(sheets).chain(pictures).collect();
        textures.sort_unstable();
        let rooms = self.rooms.len();
        let ended = self.binds.extract_if(|(room, texture), _| {
            *room >= rooms || textures.binary_search(texture).is_err()
        });
        let mut ended: Vec<u32> = ended.map(|(_, group)| group).collect();
        ended.sort_unstable();
        let end = |group| Command::Destroy(Kind::BindGroup, Handle::new(group, 1));
        frame.commands.extend(ended.into_iter().map(end));
        for room in 1..rooms {
            for texture in &textures {
                if self.binds.contains_key(&(room, *texture)) {
                    continue;
                }
                let group = self.next_texture;
                self.next_texture += 1;
                self.binds.insert((room, *texture), group);
                frame.commands.push(self.bind(group, *texture, room));
            }
        }
    }

    /// Makes a bind group that shows a texture to a room.
    fn bind(&self, group: u32, texture: u32, room: usize) -> Command {
        let uniform = Handle::new(self.uniforms[room].0, 1);
        let resources = [
            BindingResource::Buffer(uniform, 0, UNIFORM),
            BindingResource::Texture(Handle::new(texture, 1)),
        ];
        let bindings = (0..).zip(resources);
        let bindings = bindings.map(|(binding, resource)| Binding { binding, resource });
        Command::CreateBindGroup(
            Handle::new(group, 1),
            Handle::new(self.kit, 1),
            bindings.collect(),
        )
    }

    /// What the shader reads of the places of a room's groups on a target of this size.
    fn places(&self, room: usize, screen: [f32; 2], placed: &[Placed]) -> Vec<u8> {
        let Room { slots, rounds, .. } = &self.rooms[room];
        let mut now = Vec::with_capacity(self.uniforms[room].1.len());
        let mut write = |values: [f32; 4]| now.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        write([screen[0], screen[1], 0., 0.]);
        let mut starts = vec![0.; placed.len()];
        for (nth, round) in rounds.iter().enumerate() {
            starts[*round] = (2 * slots.len() + 4 * nth) as f32;
        }
        for slot in slots {
            let Placed {
                offset,
                clip,
                round,
                ..
            } = placed[*slot];
            write([offset[0], offset[1], starts[round], 0.]);
            write(clip);
        }
        for round in rounds {
            let Corners { x, y } = self.groups[*round].corners;
            let Placed { edges, next, .. } = placed[*round];
            for part in [edges, x, y, [starts[next], 0., 0., 0.]] {
                write(part);
            }
        }
        now
    }

    /// Writes what differs from the present bytes of the uniform buffers.
    pub(crate) fn place(&mut self, frame: &mut Frame, screen: [f32; 2], placed: &[Placed]) {
        self.make_uniforms(frame);
        for room in 0..self.rooms.len() {
            let now = self.places(room, screen, placed);
            let (buffer, bytes) = &mut self.uniforms[room];
            bytes.resize(now.len(), 0xff);
            let differs = |at: &usize| now[at * 16..at * 16 + 16] != bytes[at * 16..at * 16 + 16];
            let vectors = 0..now.len() / 16;
            let Some(first) = vectors.clone().find(differs) else {
                continue;
            };
            let last = vectors.rev().find(differs).unwrap_or(first);
            *bytes = now;
            let bytes = append(frame, &bytes[first * 16..last * 16 + 16]);
            frame.commands.push(Command::WriteBuffer {
                buffer: Handle::new(*buffer, 1),
                offset: first as u64 * 16,
                bytes,
            });
        }
    }

    /// The uppermost box among `instances` that covers the screen. It may lack a [`STRIP`], as the layout's unit, a 64th of
    /// a CSS pixel, seldom ends where the screen does.
    pub(crate) fn cover(
        &self,
        screen: [f32; 2],
        placed: &[Placed],
        instances: &Range<u32>,
    ) -> Option<&Cover> {
        self.covers.iter().rev().find(|cover| {
            if cover.end <= instances.start || cover.end > instances.end {
                return false;
            }
            let Placed {
                offset,
                clip,
                round,
                ..
            } = placed[cover.group];
            round == 0
                && (0..2).all(|axis| {
                    let [start, end] = [axis, axis + 2].map(|i| cover.edges[i] + offset[axis]);
                    start.max(clip[axis]) < STRIP && end.min(clip[axis + 2]) > screen[axis] - STRIP
                })
        })
    }

    /// Those of `among` in `chunks` that reach the screen, as few ranges as they make: what is drawn on
    /// it, by how many of [`Page::apart`] it is over and whether it is in `held`, and what is drawn
    /// before into each sheet. What only shows in `copied` is left out.
    pub(crate) fn visible(
        &self,
        screen: [f32; 2],
        placed: &[Placed],
        among: Range<u32>,
        chunks: impl Iterator<Item = usize>,
        held: &Range<u32>,
        copied: Option<[i32; 4]>,
    ) -> (Vec<Shown>, Vec<Draws>) {
        let copied = copied.map_or([0.; 4], |copied| copied.map(|edge| edge as f32));
        let hidden = |shown: &[f32; 4]| {
            (0..2).all(|i| shown[i] >= copied[i] && shown[i + 2] <= copied[i + 2])
        };
        // The sheet of each fade: the first after those of the fades around it where nothing else
        // is in its place.
        let mut sheet: Vec<Option<usize>> = vec![None; self.fades.len()];
        let mut taken: Vec<Vec<[f32; 4]>> = vec![];
        for (nth, fade) in self.fades.iter().enumerate() {
            let first = match fade.within {
                Some(around) => sheet[around].map(|around| around + 1),
                None => Some(0),
            };
            let chunk = fade.chunk.map(|chunk| &self.chunks[chunk]);
            let chunk = chunk.filter(|chunk| among.contains(&chunk.instances.start));
            let shown = chunk.and_then(|chunk| chunk.shown(screen, placed));
            let (Some(first), Some(shown)) = (first, shown) else {
                continue;
            };
            let shown: [f32; 4] = std::array::from_fn(|i| match i {
                0 | 1 => shown[i].floor(),
                _ => shown[i].ceil(),
            });
            let apart = |other: &[f32; 4]| {
                (0..2).any(|i| shown[i] >= other[i + 2] || other[i] >= shown[i + 2])
            };
            let free = (first..taken.len()).find(|at| taken[*at].iter().all(apart));
            let at = free.unwrap_or(taken.len());
            if at == taken.len() {
                taken.push(vec![]);
            }
            taken[at].push(shown);
            sheet[nth] = Some(at);
        }
        let mut out: Vec<((usize, bool), Making)> = vec![];
        let mut sheets: Vec<_> = taken.iter().map(|_| Making::default()).collect();
        for nth in chunks {
            let chunk = &self.chunks[nth];
            let instances =
                chunk.instances.start.max(among.start)..chunk.instances.end.min(among.end);
            let shown = chunk.shown(screen, placed);
            let shown = shown.filter(|shown| !instances.is_empty() && !hidden(shown));
            let Some(shown) = shown else {
                continue;
            };
            let texels = match chunk.shows {
                Shows::None => Some(Texels::Any),
                Shows::Atlas(nth) => Some(Texels::Atlas(nth)),
                Shows::Picture(key) => {
                    let known = self.pictures.get(&key);
                    known.map(|kept| Texels::Picture(kept.texture))
                }
                Shows::Fade(fade) => sheet[fade].map(Texels::Sheet),
            };
            let into = match chunk.fade {
                None => {
                    let place = (chunk.over, held.contains(&instances.start));
                    if out.last().is_none_or(|(last, _)| *last != place) {
                        out.push((place, Making::default()));
                    }
                    out.last_mut().map(|(_, making)| making)
                }
                Some(fade) => sheet[fade].map(|sheet| &mut sheets[sheet]),
            };
            let (Some(texels), Some(into)) = (texels, into) else {
                continue;
            };
            // A picture of the same shape comes right over it.
            let covered = self.chunks.get(nth + 1).is_some_and(|next| {
                let kept = next.picture().and_then(|key| self.pictures.get(&key));
                kept.is_some_and(|kept| kept.opaque)
                    && chunk.around.is_some()
                    && next.around == chunk.around
                    && (next.group, next.fade, next.over) == (chunk.group, chunk.fade, chunk.over)
                    && next.instances.start < among.end
            });
            let cut = || splits_pixels(&self.groups, placed, chunk.group, chunk.bounds);
            let parts = parts_of(chunk.needs, chunk.around.is_some(), covered, cut);
            let cross = match &chunk.around {
                Some(around) if parts != [Part::Whole] => {
                    Cross::of(around, (&self.groups, placed, chunk.group), shown)
                }
                _ => Cross::none(shown),
            };
            let kept = chunk.picture().and_then(|key| self.pictures.get(&key));
            let opaque = chunk.opaque || kept.is_some_and(|kept| kept.opaque);
            for part in parts {
                let part = if opaque { part.opaque() } else { *part };
                into.draw(texels, part, instances.clone(), &cross);
            }
        }
        let sheets = sheets.into_iter().map(Making::finish).collect();
        let out = out.into_iter().map(|((over, held), making)| Shown {
            over,
            held,
            draws: making.finish(),
        });
        (out.collect(), sheets)
    }

    /// The page's instances, with a place in the atlas for every mask. An atlas that is full starts
    /// again, with twice the side while it can grow, holding these masks alone. One of the largest side
    /// that does not hold them has more textures.
    fn instances<'a>(&mut self, page: &'a Page) -> Result<Instances<'a>, String> {
        if self.atlas.masks.is_empty() {
            let masks = |item: &Item| match item {
                Item::Quad(_) | Item::Image(_) => 0,
                Item::Letters(index) => page.texts[*index as usize].letters.items.len(),
                _ => 1,
            };
            if page.items.iter().map(masks).sum::<usize>() > FEW {
                self.atlas.side = self.atlas.side.max(MANY);
            }
        }
        let [.., largest] = SIDES;
        let next = largest.min(self.atlas.side * 2);
        let one = self.atlas.textures() == 1;
        let mut sides = SIDES.into_iter().filter(|side| one && *side >= next);
        loop {
            // In the memory of those that no frame took, or of a frame that came back.
            let old = self.instances.take();
            let data = old.unwrap_or_else(|| std::mem::take(&mut self.spare.bytes));
            let kept = std::mem::take(&mut self.kept);
            let made = Instances::of(page, &mut self.atlas, &mut self.masks, data, kept);
            if let Some(made) = made {
                self.atlas.close();
                return Ok(made);
            }
            self.masks.clear();
            let failed = self.atlas.is_open();
            self.atlas = match sides.next() {
                Some(side) => Atlas::new(side),
                None => Atlas::open(largest),
            };
            if failed {
                return Err("a letter or a part of a vector is larger than a texture of the uniform renderer; fix: draw this page with the platform's renderer".into());
            }
        }
    }

    /// Makes the atlas's textures, again when the atlas has grown.
    fn make_textures(&mut self, frame: &mut Frame) {
        let used = !self.atlas.masks.is_empty();
        let side = if used { self.atlas.side } else { 1 };
        let count = self.atlas.textures();
        let same = self.textures.first().is_some_and(|(_, made)| *made == side);
        let kept = if same { count } else { 0 };
        for (index, _) in self.textures.drain(kept.min(self.textures.len())..) {
            destroy(frame, index);
        }
        while self.textures.len() < count {
            let index = self.next_texture;
            self.next_texture += 1;
            self.textures.push((index, side));
            self.create_texture(frame, index, [side; 2], Format::R8Unorm, WRITTEN, None);
        }
    }

    /// Makes a texture, its view and the bind group that shows it.
    fn create_texture(
        &self,
        frame: &mut Frame,
        index: u32,
        [width, height]: [u32; 2],
        format: Format,
        usage: TextureUsage,
        initial: Option<Command>,
    ) {
        let view = Handle::new(index, 1);
        frame.commands.push(Command::CreateTexture(
            Handle::new(index, 1),
            TextureDesc {
                size: Size { width, height },
                format,
                usage,
                samples: SampleCount::One,
                layers: 0,
            },
        ));
        // Metal skips the clear only if the upload covers the texture before its first view.
        frame.commands.extend(initial);
        frame.commands.extend([
            Command::CreateTextureView(view, Handle::new(index, 1)),
            self.bind(index, index, 0),
        ]);
    }

    /// The instance buffer, replaced by one twice as large as needed when it is too small.
    fn buffer(&mut self, frame: &mut Frame, count: u32) -> Handle<Buffer> {
        if let Some((index, holds)) = self.buffer {
            if holds >= count {
                return Handle::new(index, 1);
            }
            frame
                .commands
                .push(Command::Destroy(Kind::Buffer, Handle::new(index, 1)));
        }
        let index = self.next_buffer;
        self.next_buffer += 1;
        let holds = count.next_power_of_two().max(64);
        self.buffer = Some((index, holds));
        frame.commands.push(Command::CreateBuffer(
            Handle::new(index, 1),
            BufferDesc {
                size: u64::from(holds) * u64::from(STRIDE),
                usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
            },
        ));
        Handle::new(index, 1)
    }

    /// Makes the uniform buffers of the rooms that have none.
    fn make_uniforms(&mut self, frame: &mut Frame) {
        while self.uniforms.len() < self.rooms.len() {
            let buffer = self.next_buffer;
            self.next_buffer += 1;
            self.uniforms.push((buffer, vec![]));
            frame.commands.push(Command::CreateBuffer(
                Handle::new(buffer, 1),
                BufferDesc {
                    size: UNIFORM << u32::from(self.packs),
                    usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
                },
            ));
        }
    }

    fn create(&mut self, frame: &mut Frame) {
        self.make_uniforms(frame);
        if self.kit == self.first_handle {
            Self::make(frame, self.key, self.format, self.kit, self.packs);
        }
    }

    /// Makes the pipelines, with the handles of each kind from `kit` up, that any renderer of this key and
    /// format on the device can draw with, if it is [`Self::packed`] as the kit is.
    pub fn make(frame: &mut Frame, key: ShaderKey, format: Format, kit: u32, packs: bool) {
        let bindings = vec![
            BindingLayout {
                binding: 0,
                visibility: Stages::VertexFragment,
                kind: BindingKind::Uniform,
            },
            BindingLayout {
                binding: 1,
                visibility: Stages::Fragment,
                kind: BindingKind::Texture,
            },
        ];
        frame.commands.extend([
            Command::CreateBakedShaderModule(Handle::new(kit, 1), key, Capabilities::default()),
            match packs {
                true => {
                    Command::CreateDynamicBindGroupLayout(Handle::new(kit, 1), bindings, vec![0])
                }
                false => Command::CreateBindGroupLayout(Handle::new(kit, 1), bindings),
            },
            Command::CreatePipelineLayout(Handle::new(kit, 1), vec![Handle::new(kit, 1)]),
        ]);
        for (nth, entries) in (0..).zip(Part::ENTRIES) {
            let [vertex_entry, fragment_entry] =
                entries.map(|entry| append(frame, entry.as_bytes()));
            let mut target = over(format);
            if nth == Part::OPAQUE {
                target.blend = None;
            }
            let pipeline = PipelineDesc {
                layout: Handle::new(kit, 1),
                shader: Handle::new(kit, 1),
                vertex_entry,
                fragment_entry: Some(fragment_entry),
                vertices: vec![vertex_layout()],
                targets: vec![target],
                depth: None,
                topology: Topology::TriangleStrip,
                strip_index: None,
                samples: SampleCount::One,
                cull: Cull::None,
                front: FrontFace::Ccw,
            };
            frame.commands.push(Command::CreateRenderPipeline(
                Handle::new(kit + nth, 1),
                pipeline,
            ));
        }
    }
}

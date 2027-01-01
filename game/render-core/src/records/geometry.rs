//! Registered geometry buffers and per-view world geometry tracking.

use crate::gpu::{Gpu, Writer};
use crate::mirror::{Dirty, GeometryMirror, Mirror};
use crate::poses::{ScopeKey, ViewKey};
use crate::renderer::{RenderCounters, RenderFault};
use exact_game_core::data::{KeyMap, KeySet};
use exact_gpu_device::{Buffer, BufferUsage, Handle, IndexFormat, Kind, VertexFormat};
use std::cell::OnceCell;

/// The bytes of one vertex attribute.
pub(crate) fn bytes_of(format: VertexFormat) -> u64 {
    match format {
        VertexFormat::Float32 | VertexFormat::Uint32 | VertexFormat::Unorm8x4 => 4,
        VertexFormat::Float32x2 => 8,
        VertexFormat::Float32x3 => 12,
        VertexFormat::Float32x4 => 16,
    }
}

/// The views whose last frames drew one geometry from the world scope: one
/// inline, and a set only while two or more do.
pub(crate) enum WorldUsers {
    Empty,
    One(ViewKey),
    Many(KeySet<ViewKey>),
}

impl WorldUsers {
    fn insert(&mut self, view: ViewKey, _counters: &mut RenderCounters) {
        match self {
            Self::Empty => *self = Self::One(view),
            Self::One(one) if *one == view => {}
            Self::One(one) => {
                let mut views = KeySet::new();
                views.insert(*one);
                views.insert(view);
                *self = Self::Many(views);
                #[cfg(debug_assertions)]
                {
                    _counters.geometry_user_set_ops += 2;
                    _counters.geometry_user_sets[0] += 1;
                }
            }
            Self::Many(views) => {
                views.insert(view);
                #[cfg(debug_assertions)]
                {
                    _counters.geometry_user_set_ops += 1;
                }
            }
        }
    }

    /// Removes `view`; a set left with one view or none gives way to it, unless
    /// `keep` (a seeded fault).
    fn remove(&mut self, view: ViewKey, keep: bool, _counters: &mut RenderCounters) {
        match self {
            Self::One(one) if *one == view => *self = Self::Empty,
            Self::Many(views) => {
                views.remove(view);
                #[cfg(debug_assertions)]
                {
                    _counters.geometry_user_set_ops += 1;
                }
                if views.len() < 2 && !keep {
                    let rest = views.iter().next();
                    *self = rest.map_or(Self::Empty, Self::One);
                    #[cfg(debug_assertions)]
                    {
                        _counters.geometry_user_sets[1] += 1;
                    }
                }
            }
            _ => {}
        }
    }

    fn iter(&self) -> impl Iterator<Item = ViewKey> + '_ {
        let (one, many) = match self {
            Self::Empty => (None, None),
            Self::One(view) => (Some(*view), None),
            Self::Many(views) => (None, Some(views)),
        };
        one.into_iter()
            .chain(many.into_iter().flat_map(KeySet::iter))
    }
}

/// Which views' last frames drew each world-scope geometry. A host installs it
/// once a second view draws ([`crate::Renderer::track_view_geometry`]); until
/// then a rewrite wakes the world scope. Scheduled frames of one view, and plain
/// frames once a host that can seat a second view asks
/// ([`crate::Renderer::record_view_geometry`]), record what they drew in it,
/// with no set operation; a renderer that draws only plain frames of one view
/// for a host that never asks links none of it.
pub(crate) trait GeometryViews {
    /// Sets the world geometries `view`'s frame draws in `planned`: each
    /// geometry it gained or lost changes once, whatever passes draw it.
    fn update(
        &mut self,
        view: ViewKey,
        planned: &[Vec<crate::frame::Plan>],
        faults: [bool; 2],
        counters: &mut RenderCounters,
    );
    /// Drops `view` from every geometry it drew.
    fn forget(&mut self, view: ViewKey, keep: bool, counters: &mut RenderCounters);
    /// Wakes each view whose last frame drew one of `producer`'s geometries.
    fn wake(&self, producer: u32, geometry: u32, shared: &mut KeySet<ScopeKey>);
    /// Whether rewrites wake only the views that drew them.
    fn tracking(&self) -> bool;
    /// The world geometries `view`'s last frame drew, if one was recorded.
    fn drawn(&self, view: ViewKey) -> Option<&[(u32, u32)]>;
}

/// [`GeometryViews`]: each view's distinct world geometries, in order, and each
/// geometry's users. Bounded by the attached views and registered geometries.
#[derive(Default)]
struct WorldViews {
    drawn: KeyMap<ViewKey, Vec<(u32, u32)>>,
    users: Vec<Vec<WorldUsers>>,
    /// The list a frame builds, kept for its room.
    scratch: Vec<(u32, u32)>,
    /// Until tracking starts, frames record only what they drew, with no set
    /// operation, and a rewrite wakes the world scope.
    tracking: bool,
}

impl WorldViews {
    fn users(&mut self, (producer, geometry): (u32, u32)) -> &mut WorldUsers {
        let (producer, geometry) = (producer as usize, geometry as usize);
        if self.users.len() <= producer {
            self.users.resize_with(producer + 1, Vec::new);
        }
        let row = &mut self.users[producer];
        if row.len() <= geometry {
            row.resize_with(geometry + 1, || WorldUsers::Empty);
        }
        &mut row[geometry]
    }
}

impl GeometryViews for WorldViews {
    fn update(
        &mut self,
        view: ViewKey,
        planned: &[Vec<crate::frame::Plan>],
        [rebuild, keep]: [bool; 2],
        counters: &mut RenderCounters,
    ) {
        let mut now = std::mem::take(&mut self.scratch);
        now.clear();
        for plan in planned.iter().flatten() {
            let world = plan.batches.iter().filter(|batch| {
                batch.emits() && batch.geometry != u32::MAX && batch.scope.is_none()
            });
            now.extend(world.map(|batch| (plan.producer as u32, batch.geometry)));
        }
        now.sort_unstable();
        now.dedup();
        let old = self.drawn.remove(view).unwrap_or_default();
        if !self.tracking {
            self.drawn.set(view, now);
            self.scratch = old;
            return;
        }
        let (mut a, mut b) = (0, 0);
        while a < old.len() || b < now.len() {
            #[cfg(debug_assertions)]
            {
                counters.geometry_user_visits += 1;
            }
            match (old.get(a), now.get(b)) {
                (Some(was), Some(is)) if was == is => {
                    if rebuild {
                        self.users(*was).remove(view, keep, counters);
                        self.users(*was).insert(view, counters);
                    }
                    (a, b) = (a + 1, b + 1);
                }
                (Some(was), is) if is.is_none_or(|is| was < is) => {
                    self.users(*was).remove(view, keep, counters);
                    a += 1;
                }
                (_, is) => {
                    self.users(*is.expect("one list has an entry"))
                        .insert(view, counters);
                    b += 1;
                }
            }
        }
        self.drawn.set(view, now);
        self.scratch = old;
    }

    fn forget(&mut self, view: ViewKey, keep: bool, counters: &mut RenderCounters) {
        let drawn = self.drawn.remove(view).unwrap_or_default();
        if !self.tracking {
            return;
        }
        for drawn in drawn {
            #[cfg(debug_assertions)]
            {
                counters.geometry_user_visits += 1;
            }
            self.users(drawn).remove(view, keep, counters);
        }
    }

    fn wake(&self, producer: u32, geometry: u32, shared: &mut KeySet<ScopeKey>) {
        if !self.tracking {
            shared.insert(ScopeKey(None));
            return;
        }
        let users = self.users.get(producer as usize);
        let users = users.and_then(|row| row.get(geometry as usize));
        shared.extend(
            users
                .into_iter()
                .flat_map(WorldUsers::iter)
                .map(|view| ScopeKey(Some(view.0))),
        );
    }

    fn tracking(&self) -> bool {
        self.tracking
    }

    fn drawn(&self, view: ViewKey) -> Option<&[(u32, u32)]> {
        self.drawn.get(view).map(Vec::as_slice)
    }
}

/// Wakes the views whose last frames drew a producer's world geometry; untracked,
/// the world scope, which one view draws.
pub(crate) fn wake_world(
    views: Option<&dyn GeometryViews>,
    (producer, geometry): (u32, u32),
    shared: &mut KeySet<ScopeKey>,
) {
    match views {
        Some(views) => views.wake(producer, geometry, shared),
        None => {
            shared.insert(ScopeKey(None));
        }
    }
}

impl crate::Renderer {
    /// [`crate::Renderer::new`] for a host that seats one view: its plain
    /// frames record nothing, so it links no geometry-user tracking.
    pub fn single(
        capabilities: exact_gpu_device::Capabilities,
        generation: u32,
        identity: u64,
    ) -> crate::Renderer {
        let plain = Some(&crate::frame::PLAIN);
        Self::empty(capabilities, generation, identity, plain)
    }

    /// Records the world geometries each frame draws, plain or scheduled,
    /// without tracking users, so tracking started later begins from them.
    /// [`crate::Renderer::new`] and [`crate::Renderer::frame_scheduled`] call
    /// it; a host that seats a second view on a single renderer calls it first.
    #[doc(hidden)]
    pub fn record_view_geometry(&mut self) {
        if self.world_views.is_none() {
            self.world_views = Some(Box::<WorldViews>::default());
        }
    }

    pub(crate) fn tracks_view_geometry(&self) -> bool {
        self.world_views
            .as_ref()
            .is_some_and(|views| views.tracking())
    }

    /// Tracks which views draw each world geometry, so a rewrite of one wakes
    /// only those views. A host that draws plain frames calls it once a second
    /// view is attached; [`crate::Renderer::frame_scheduled`] calls it once two
    /// views are seated. A seated view whose last frame was recorded counts as
    /// drawing what that frame drew; any other counts as drawing every geometry
    /// until its next frame.
    #[doc(hidden)]
    pub fn track_view_geometry(&mut self) {
        if self.tracks_view_geometry() {
            return;
        }
        let recorded = self.world_views.take();
        let recorded = recorded.filter(|_| !self.fault(RenderFault::TrackingFromEveryGeometry));
        let mut views = WorldViews {
            tracking: true,
            ..WorldViews::default()
        };
        let all: Vec<(u32, u32)> = (self.slots.iter().enumerate())
            .flat_map(|(p, slot)| {
                (0..slot.registered.geometry.len() as u32).map(move |g| (p as u32, g))
            })
            .collect();
        for seat in self.seats.keys() {
            let drawn = recorded.as_ref().and_then(|recorded| recorded.drawn(seat));
            let drawn = drawn.map_or_else(|| all.clone(), <[_]>::to_vec);
            for &geometry in &drawn {
                #[cfg(debug_assertions)]
                {
                    self.counters.geometry_user_visits += 1;
                }
                views.users(geometry).insert(seat, &mut self.counters);
            }
            views.drawn.set(seat, drawn);
        }
        self.world_views = Some(Box::new(views));
    }
}

/// Vertices a producer registered, and the indices that draw them.
pub(crate) struct Geometry {
    /// Overlay scopes with a batch that draws this geometry.
    pub scopes: KeySet<ScopeKey>,
    pub layout: Vec<VertexFormat>,
    pub vertices: GeometryMirror,
    pub indices: Option<GeometryMirror>,
    /// Number of drawable indices or vertices, excluding any upload padding.
    pub elements: u32,
    pub arrival: Option<Box<[Dirty; 2]>>,
    pub vertex: Option<(Handle<Buffer>, u64)>,
    pub index: Option<(Handle<Buffer>, IndexFormat, u64)>,
    /// Built during preparation or on the first draw with a base vertex.
    extremes: OnceCell<Extremes>,
}

fn index_binding(indices: &GeometryMirror, elements: u32) -> (IndexFormat, u64) {
    match indices.stride() {
        2 => (IndexFormat::Uint16, u64::from(elements) * 2),
        _ => (IndexFormat::Uint32, u64::from(elements) * 4),
    }
}

impl Geometry {
    pub fn stride(producer: &'static str, layout: &[VertexFormat]) -> u64 {
        let stride = layout.iter().map(|format| bytes_of(*format)).sum::<u64>();
        if stride > crate::gpu::IMAGE_BYTES as u64 {
            crate::refusal::vertex_stride(producer, stride);
        }
        stride
    }

    /// Refuses, with the fix, vertices that are not whole or indices past them.
    pub fn new(
        producer: &'static str,
        layout: &[VertexFormat],
        vertices: Vec<u8>,
        indices: Option<Vec<u32>>,
    ) -> Geometry {
        let stride = Self::checked_stride(producer, layout, &vertices);
        let count = (vertices.len() / stride) as u32;
        let elements = indices.as_ref().map_or(count, |v| v.len() as u32);
        let indices = indices.map(|indices| {
            let Some(highest) = indices.iter().copied().max() else {
                crate::refusal::geometry_empty_indices(producer);
            };
            if highest >= count {
                crate::refusal::geometry_index(producer, highest, count);
            }
            // Triangle lists can address vertex 0xffff. Only strips reserve it for restart.
            let width = if highest <= u16::MAX as u32 { 2 } else { 4 };
            let mut bytes = vec![0; (indices.len() * width).next_multiple_of(4)];
            pack(&mut bytes, width, &indices);
            Mirror::of(width, bytes)
        });
        Self::from_buffers(layout, Mirror::of(stride, vertices), indices, elements)
    }

    fn checked_stride(producer: &'static str, layout: &[VertexFormat], vertices: &[u8]) -> usize {
        let stride = Self::stride(producer, layout) as usize;
        if stride == 0 || vertices.is_empty() || !vertices.len().is_multiple_of(stride) {
            crate::refusal::geometry_vertices(producer, vertices.len(), stride);
        }
        stride
    }

    pub fn borrowed(
        producer: &'static str,
        layout: &[VertexFormat],
        vertices: &'static [u8],
        indices: Option<(IndexFormat, u32, &'static [u8])>,
    ) -> Geometry {
        let stride = Self::checked_stride(producer, layout, vertices);
        if vertices.len() > u32::MAX as usize {
            crate::refusal::static_buffer(producer, "vertex", vertices.len());
        }
        let count = (vertices.len() / stride) as u32;
        let elements = indices.map_or(count, |(_, n, _)| n);
        let indices = indices.map(|(format, n, bytes)| {
            if n == 0 {
                crate::refusal::geometry_empty_indices(producer);
            }
            let width = match format {
                IndexFormat::Uint16 => 2,
                IndexFormat::Uint32 => 4,
            };
            let size = (u64::from(n) * width).next_multiple_of(4);
            if size > u64::from(u32::MAX) || size != bytes.len() as u64 {
                crate::refusal::static_buffer(producer, "index", bytes.len());
            }
            let mirror = Mirror::of(width as usize, bytes);
            let highest = index_range(&mirror, 0, n).1;
            if highest >= count {
                crate::refusal::geometry_index(producer, highest, count);
            }
            mirror
        });
        Self::from_buffers(layout, Mirror::of(stride, vertices), indices, elements)
    }

    fn from_buffers(
        layout: &[VertexFormat],
        vertices: GeometryMirror,
        indices: Option<GeometryMirror>,
        elements: u32,
    ) -> Geometry {
        Geometry {
            scopes: KeySet::new(),
            layout: layout.to_vec(),
            vertices,
            indices,
            elements,
            arrival: None,
            vertex: None,
            index: None,
            extremes: OnceCell::new(),
        }
    }

    /// Build the range index on the worker so the first draw with a base
    /// vertex never has to scan the full mesh.
    pub fn prepare_indexed(&mut self) {
        let indices = self.indices.as_ref().expect("prepare an indexed mesh");
        self.extremes
            .get_or_init(|| Extremes::of(indices, self.elements));
        self.replay();
    }

    pub fn replay(&mut self) {
        self.vertex = None;
        self.index = None;
        self.vertices.replay(self.arrival.as_ref().map(|a| &a[0]));
        if let Some(indices) = &mut self.indices {
            indices.replay(self.arrival.as_ref().map(|a| &a[1]));
        }
    }

    pub fn allocate(&mut self, gpu: &mut Gpu, w: &mut Writer) {
        if self.vertex.is_some() {
            return;
        }
        let size = self.vertices.byte_len();
        self.vertex = Some((gpu.buffer(w, size, BufferUsage::VERTEX), size));
        self.index = self.indices.as_ref().map(|m| {
            let handle = gpu.buffer(w, m.byte_len(), BufferUsage::INDEX);
            let (format, bytes) = index_binding(m, self.elements);
            (handle, format, bytes)
        });
    }

    pub fn upload(&mut self, gpu: &mut Gpu, w: &mut Writer, limit: usize) -> bool {
        let (mut vertex, size) = self.vertex.unwrap();
        let wanted = self.vertices.byte_len();
        if size != wanted {
            w.destroy(Kind::Buffer, vertex);
            vertex = gpu.buffer(w, wanted, BufferUsage::VERTEX);
            self.vertex = Some((vertex, wanted));
        }
        if !self.vertices.upload_geometry(w, vertex, limit) {
            return false;
        }
        let Some(m) = &mut self.indices else {
            return true;
        };
        let (mut buffer, _, size) = self.index.unwrap();
        let (format, bytes) = index_binding(m, self.elements);
        if size.next_multiple_of(4) != m.byte_len() {
            w.destroy(Kind::Buffer, buffer);
            buffer = gpu.buffer(w, m.byte_len(), BufferUsage::INDEX);
        }
        self.index = Some((buffer, format, bytes));
        m.upload_geometry(w, buffer, limit)
    }

    pub fn remember(&mut self, which: usize, first: u32, count: u32) {
        if let Some(arrival) = &mut self.arrival {
            arrival[which].mark(first, first + count);
        }
    }

    /// The lowest and the highest vertex that `count` elements from `first` draw,
    /// before a base vertex is added. The range is inside the geometry.
    pub fn reach(&self, first: u32, count: u32) -> (u32, u32) {
        let Some(indices) = &self.indices else {
            return (first, (first + count).saturating_sub(1));
        };
        let extremes = self
            .extremes
            .get_or_init(|| Extremes::of(indices, self.elements));
        extremes.reach(indices, first, first + count)
    }

    pub fn write_indices(&mut self, first: u32, values: &[u32]) -> u64 {
        let Some(m) = &mut self.indices else {
            crate::refusal::geometry_empty_indices("asset")
        };
        if u64::from(first) + values.len() as u64 > u64::from(self.elements) {
            crate::refusal::vertices_range("asset indices", values.len() * 4, first, self.elements);
        }
        let Some(&highest) = values.iter().max() else {
            return 0;
        };
        if highest >= self.vertices.len() {
            crate::refusal::geometry_index("asset", highest, self.vertices.len());
        }
        if m.stride() == 2 && highest > u16::MAX as u32 {
            let (words, _) = m.bytes(0, self.elements).as_chunks::<2>();
            let mut bytes: Vec<_> = words.iter().flat_map(|&[a, b]| [a, b, 0, 0]).collect();
            pack(&mut bytes[first as usize * 4..], 4, values);
            *m = Mirror::of(4, bytes);
            m.mark_all();
            self.refresh(first, values.len() as u32);
            return u64::from(self.elements) * 4;
        }
        // A partial write shares a four-byte word with either neighbour.
        let width = m.stride();
        let align = (4 / width) as u32;
        let start = first - first % align;
        let end = (first + values.len() as u32).next_multiple_of(align);
        let marked = m.write_run(start, end - start, |out| {
            pack(&mut out[(first - start) as usize * width..], width, values);
        });
        self.refresh(first, values.len() as u32);
        marked
    }

    fn refresh(&mut self, first: u32, count: u32) {
        if let (Some(extremes), Some(indices)) = (self.extremes.get_mut(), &self.indices) {
            extremes.refresh(indices, first, first + count);
        }
    }
}

/// The lowest and the highest index of each whole block of [`BLOCK`] indices. A
/// range joins those of the blocks it covers and reads the indices only at its ends.
struct Extremes {
    blocks: Vec<(u32, u32)>,
    /// How many indices were read.
    #[cfg(test)]
    read: std::cell::Cell<u64>,
}

const BLOCK: u32 = 128;
/// The extremes of no index.
const NONE: (u32, u32) = (u32::MAX, 0);

fn join(a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
    (a.0.min(b.0), a.1.max(b.1))
}

fn index_range(indices: &GeometryMirror, start: u32, end: u32) -> (u32, u32) {
    let bytes = indices.bytes(start, end);
    let fold = |reach, index| join(reach, (index, index));
    if indices.stride() == 2 {
        let words = bytes.as_chunks().0.iter();
        words
            .map(|w| u16::from_le_bytes(*w).into())
            .fold(NONE, fold)
    } else {
        let words = bytes.as_chunks().0.iter();
        words.map(|w| u32::from_le_bytes(*w)).fold(NONE, fold)
    }
}

impl Extremes {
    /// `elements` leaves out the padding, which widening the indices drops.
    fn of(indices: &GeometryMirror, elements: u32) -> Extremes {
        let mut extremes = Extremes {
            blocks: vec![NONE; (elements / BLOCK) as usize],
            #[cfg(test)]
            read: Default::default(),
        };
        extremes.refresh(indices, 0, elements);
        extremes
    }

    fn scan(&self, indices: &GeometryMirror, start: u32, end: u32) -> (u32, u32) {
        #[cfg(test)]
        self.read.set(self.read.get() + u64::from(end - start));
        index_range(indices, start, end)
    }

    fn reach(&self, indices: &GeometryMirror, start: u32, end: u32) -> (u32, u32) {
        let (from, to) = (start.div_ceil(BLOCK), end / BLOCK);
        if from >= to {
            return self.scan(indices, start, end);
        }
        let head = self.scan(indices, start, from * BLOCK);
        let ends = join(head, self.scan(indices, to * BLOCK, end));
        let covered = &self.blocks[from as usize..to as usize];
        covered.iter().copied().fold(ends, join)
    }

    /// Reads again the whole blocks that hold the indices `start..end`.
    fn refresh(&mut self, indices: &GeometryMirror, start: u32, end: u32) {
        let to = end.div_ceil(BLOCK).min(self.blocks.len() as u32);
        for block in start / BLOCK..to {
            let start = block * BLOCK;
            self.blocks[block as usize] = self.scan(indices, start, start + BLOCK);
        }
    }
}

fn pack(mut out: &mut [u8], width: usize, values: &[u32]) {
    for index in values {
        let (to, rest) = out.split_at_mut(width);
        to.copy_from_slice(&index.to_le_bytes()[..width]);
        out = rest;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/extremes.rs"]
mod tests;

//! One frame that shows a page and the boxes in it that have pages of their own, each in its place
//! among what the page draws (LLP 1172.023.007 D17).
use crate::{
    Group, Page, Posed, Quad, RasterKey, Shape,
    again::Again,
    copy::{Copier, Pull},
    lower::{Placed, base, placed_in},
    parts::{Edges, meet},
    quick::QuickSet,
    render::{Chunk, Draws, Renderer, Shown},
    tiles::{Place, Port, SPARE, Tiles},
};
use exact_gpu_device::*;
use std::ops::Range;

/// What a pass draws, and the textures that it reads.
#[derive(Default)]
struct Drawn {
    commands: Vec<Command>,
    reads: Vec<u32>,
}

/// A frame while pages are added to it, in the order they are painted.
pub struct Whole {
    size: Size,
    frame: Frame,
    /// Red, green, blue and alpha, premultiplied.
    clear: [u8; 4],
    /// The boxes in which anything is drawn over that.
    touched: Vec<Edges>,
    /// What is drawn in each box of the frame: in all of it, or in those around what is copied.
    drawn: Vec<([i32; 4], Drawn)>,
    /// The scroller that is stretched, what is drawn of it, and how much of `drawn` is under it.
    pull: Option<Pull>,
    /// What the frame before has, and the texture that has it.
    again: Option<(Again, u32)>,
    held: Drawn,
    under: usize,
    /// Whether what is drawn now is in that scroller.
    holds: bool,
}

impl Whole {
    /// A frame of a size over `background`, in the memory that `page` has for one.
    pub fn new(size: Size, [red, green, blue]: [u8; 3], page: &mut Tiles) -> Self {
        let clear = [red, green, blue, 255];
        Self {
            clear,
            ..Self::clear(size, page.renderer.memory())
        }
    }

    /// A frame of a size over nothing, which is drawn after what `frame` has.
    pub fn clear(size: Size, frame: Frame) -> Self {
        Self {
            size,
            frame,
            clear: [0; 4],
            touched: vec![],
            drawn: vec![(all(size), Drawn::default())],
            pull: None,
            again: None,
            held: Drawn::default(),
            under: 0,
            holds: false,
        }
    }

    /// Whether nothing in `clip` has another colour than [`Page::veil`] yet.
    pub fn is_plain(&self, clip: [i32; 4]) -> bool {
        let clip = clip.map(|edge| edge as f32);
        !self.touched.iter().any(|touched| meet(*touched, clip))
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Draws with `commands` what the texture `read` has. Nothing of the frame is a copy then.
    pub(crate) fn put(&mut self, commands: [Command; 3], read: u32) {
        let (_, drawn) = &mut self.drawn[0];
        drawn.commands.extend(commands);
        drawn.reads.push(read);
    }

    /// What is done before anything of it is drawn.
    pub fn frame(&mut self) -> &mut Frame {
        &mut self.frame
    }

    /// Stretches the content of a scroller that is pulled past its end.
    pub fn stretch(&mut self, pull: Pull) {
        self.pull = Some(pull);
    }

    /// Copies what the frame before has, whose texture and view are `from` and which [`Copier::bind`] was
    /// given. To be called before anything is drawn.
    pub fn copy(&mut self, again: Again, from: u32) {
        let around = around(again.clip, self.size);
        self.drawn = around.map(|edges| (edges, Drawn::default())).collect();
        self.again = Some((again, from));
    }

    /// Says whether what is drawn next is a part that [`Spans::holds`].
    pub fn hold(&mut self, holds: bool) {
        self.holds = holds;
    }

    /// Draws, in what is stretched if they are `held`, and otherwise in each box that they touch.
    fn add(&mut self, renderer: &Renderer, draws: &Draws, held: bool) {
        self.touched.extend(draws.iter().map(|draw| draw.3));
        if !held && !self.holds {
            for (edges, Drawn { commands, reads }) in &mut self.drawn {
                let edges = edges.map(|edge| edge as f32);
                renderer.add(draws, Some(edges), commands, reads);
            }
            return;
        }
        if self.held.commands.is_empty() {
            self.under = self.drawn[0].1.commands.len();
        }
        let Drawn { commands, reads } = &mut self.held;
        renderer.add(draws, None, commands, reads);
    }

    /// The frame that draws it all into `target`, where it copies nothing.
    pub fn end(mut self, target: Handle<TextureView>) -> Frame {
        let (_, drawn) = self.drawn.remove(0);
        let clear = self.clear.map(|part| f32::from(part) / 255.);
        pass(&mut self.frame, target, clear, drawn);
        self.frame
    }

    /// The frame that draws it all into `target`.
    pub fn finish(self, target: Handle<TextureView>, copier: &mut Copier) -> Frame {
        let mut frame = self.frame;
        let mut drawn = Drawn::default();
        for (edges, mut part) in self.drawn {
            if self.again.is_some() && !part.commands.is_empty() {
                drawn.commands.push(Command::SetScissor(rect(edges)));
            }
            drawn.commands.append(&mut part.commands);
            drawn.reads.append(&mut part.reads);
        }
        match self.pull.filter(|_| !self.held.commands.is_empty()) {
            Some(pull) => {
                let (texture, draw) = copier.stretch(&mut frame, self.size, &pull);
                if !pull.again {
                    pass(&mut frame, Handle::new(texture, 1), [0.; 4], self.held);
                }
                drawn.commands.splice(self.under..self.under, draw);
                drawn.reads.push(texture);
            }
            None => copier.rest(&mut frame),
        }
        if let Some((again, from)) = self.again {
            let all = rect(all(self.size));
            drawn.commands.push(Command::SetScissor(all));
            let copy = copier.again(&mut frame, self.size, &again, from);
            drawn.commands.extend(copy);
            drawn.reads.push(from);
        }
        let clear = self.clear.map(|part| f32::from(part) / 255.);
        pass(&mut frame, target, clear, drawn);
        frame
    }
}

fn rect([left, top, right, bottom]: [i32; 4]) -> Rect {
    Rect {
        x: left as u32,
        y: top as u32,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    }
}

fn all(size: Size) -> [i32; 4] {
    [0, 0, size.width as i32, size.height as i32]
}

/// What of a frame is around a box in it: above, below, left and right.
fn around([left, top, right, bottom]: [i32; 4], size: Size) -> impl Iterator<Item = [i32; 4]> {
    let [_, _, width, height] = all(size);
    let parts = [
        [0, 0, width, top],
        [0, bottom, width, height],
        [0, top, left, bottom],
        [right, top, width, bottom],
    ];
    parts
        .into_iter()
        .filter(|part| part[0] < part[2] && part[1] < part[3])
}

fn pass(frame: &mut Frame, target: Handle<TextureView>, clear: [f32; 4], mut drawn: Drawn) {
    drawn.reads.sort_unstable();
    drawn.reads.dedup();
    let begin = Command::BeginRenderPass(PassDesc {
        colors: vec![ColorAttachment {
            view: target,
            resolve: None,
            load: ColorLoad::Clear(clear.map(Scalar::new)),
            store: Store::Store,
        }],
        depth: None,
        reads: drawn.reads.iter().map(|at| Handle::new(*at, 1)).collect(),
        pass: 0,
    });
    frame.commands.push(begin);
    frame.commands.append(&mut drawn.commands);
    frame.commands.push(Command::EndRenderPass);
}

/// What a page draws of a frame.
pub struct Spans {
    draws: Vec<Shown>,
    /// A box that covers the screen: how many of the page's parts it is over, and its colour.
    cover: Option<(usize, [u8; 3])>,
    /// Those of the page's parts that are in the scroller that is stretched, or between two things in
    /// it: the first, and the one after the last.
    held: Range<usize>,
}

impl Spans {
    pub fn holds(&self, part: usize) -> bool {
        self.held.contains(&part)
    }
}

impl Page {
    /// The colour that is under all of a frame, in a box on the screen.
    pub fn veil(whole: &Whole, clip: [i32; 4], opaque: u8) -> Self {
        let [red, green, blue, _] = whole.clear;
        let mut page = Self {
            groups: vec![Group::PAGE],
            ..Self::default()
        };
        page.push_quad(Quad {
            outer: Shape {
                edges: clip.map(|edge| edge as f32),
                ..Shape::default()
            },
            colour: [red, green, blue, opaque],
            ..Quad::default()
        });
        page
    }

    /// How far a turned box of the page is moved, and what of the screen it can show in, when the page is
    /// placed as [`Tiles::places`] says.
    pub fn place(
        &self,
        posed: &Posed,
        at: [i32; 2],
        clip: [i32; 4],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> ([i32; 2], [i32; 4]) {
        let placed = placed_in(&self.groups, base(at, clip), scrolled);
        let Placed { offset, clip, .. } = placed[self.images[posed.image].group as usize];
        let clip = std::array::from_fn(|edge| match edge {
            0 | 1 => clip[edge].floor() as i32,
            _ => clip[edge].ceil() as i32,
        });
        (offset.map(|by| by as i32), clip)
    }
}

impl Tiles {
    /// Where the page's parts are when it is moved by `at` and shows only in `clip`, both on the
    /// screen. `scrolled` is as for [`Self::plan`].
    pub fn places(
        &self,
        at: [i32; 2],
        clip: [i32; 4],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Vec<Place> {
        match self.apart.is_empty() {
            true => vec![],
            false => {
                let window = placed_in(&self.renderer.groups, base(at, clip), scrolled);
                self.parts(&window, clip)
            }
        }
    }

    /// Where a scroller of the page is then, if it is in it.
    pub fn port(
        &self,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Option<Port> {
        let group = self.scroller(node)?;
        let window = placed_in(&self.renderer.groups, base(at, clip), scrolled);
        Some(self.port_of(group, &window, clip))
    }

    /// The group of what scrolls in a node.
    fn scroller(&self, node: u32) -> Option<usize> {
        let mut groups = self.renderer.groups.iter();
        groups.position(|group| group.scrolls && group.node == node)
    }

    /// The pictures that [`Self::whole`] wants for a frame of this size.
    pub fn wanted(
        &self,
        size: Size,
        at: [i32; 2],
        clip: [i32; 4],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Vec<RasterKey> {
        let placed = placed_in(&self.renderer.groups, base(at, clip), scrolled);
        let screen = [size.width as f32, size.height as f32];
        self.renderer.wanted_in(screen, &placed)
    }

    /// Adds to a frame what drawing the page needs, and gives the draws, which are to be added in their
    /// order with [`Self::draw`]. Also the pictures that it wants. No tile changes.
    pub fn whole(
        &mut self,
        whole: &mut Whole,
        at: [i32; 2],
        clip: [i32; 4],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> (Spans, Vec<RasterKey>) {
        let placed = placed_in(&self.renderer.groups, base(at, clip), scrolled);
        let screen = [whole.size.width as f32, whole.size.height as f32];
        let spare = SPARE * i64::from(whole.size.width) * i64::from(whole.size.height);
        let wanted = match self.renderer.has_all(spare) {
            true => vec![],
            false => {
                let near = self.renderer.near(screen, &placed);
                let near: QuickSet<RasterKey> = near.filter_map(Chunk::picture).collect();
                self.renderer.forget(&mut whole.frame, &near, spare);
                self.renderer.wanted_in(screen, &placed)
            }
        };
        self.renderer.make_shown(screen, &placed);
        self.renderer.prepare(&mut whole.frame);
        self.renderer.upload(&mut whole.frame);
        let pulled = whole.pull.and_then(|pull| self.scroller(pull.node));
        let (held, parts) = match pulled {
            Some(group) => self.held(group),
            None => (0..0, 0..0),
        };
        let covers = !whole.holds;
        let copied = whole.again.map(|(again, _)| again.clip);
        let frame = &mut whole.frame;
        let (draws, cover) = self
            .renderer
            .spans(frame, screen, &placed, &held, covers, copied);
        let spans = Spans {
            draws,
            cover,
            held: parts,
        };
        (spans, wanted)
    }

    /// The instances, and the page's parts, from the first that is in a scroller to the last.
    fn held(&self, scroller: usize) -> (Range<u32>, Range<usize>) {
        let groups = &self.renderer.groups;
        let within = |group: usize| {
            let around = |group: &usize| (*group != 0).then(|| groups[*group].within);
            std::iter::successors(Some(group), around).any(|group| group == scroller)
        };
        // Everything in the order it is drawn: its group, and its instances unless it is a part.
        let mut order = vec![];
        let mut parts = self.apart.iter().map(|part| (part.group, None));
        let mut over = 0;
        for chunk in &self.renderer.chunks {
            order.extend(parts.by_ref().take(chunk.over - over));
            over = chunk.over;
            order.push((chunk.group, Some(chunk.instances.clone())));
        }
        order.extend(parts);
        let first = order.iter().position(|(group, _)| within(*group));
        let last = order.iter().rposition(|(group, _)| within(*group));
        let (Some(first), Some(last)) = (first, last) else {
            return (0..0, 0..0);
        };
        let count = |order: &[(usize, Option<Range<u32>>)]| {
            order
                .iter()
                .filter(|(_, instances)| instances.is_none())
                .count()
        };
        let (before, held) = (count(&order[..first]), &order[first..=last]);
        let mut instances = held.iter().filter_map(|(_, instances)| instances.as_ref());
        let start = instances
            .clone()
            .next()
            .map_or(0, |instances| instances.start);
        let end = instances.next_back().map_or(0, |instances| instances.end);
        (start..end, before..before + count(held))
    }

    /// The frame that draws the page into `target` over nothing, without the parts that views of
    /// their own show. For a picture of it: no tile changes.
    pub fn still(
        &mut self,
        target: Handle<TextureView>,
        size: Size,
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Frame {
        let mut whole = Whole::clear(size, self.renderer.memory());
        let (mut spans, _) = self.whole(&mut whole, [0; 2], all(size), scrolled);
        for over in 0..=self.apart.len() {
            self.draw(&mut whole, &mut spans, over);
        }
        whole.end(target)
    }

    /// Adds the draws that are over `over` of the page's parts and under the others.
    pub fn draw(&self, whole: &mut Whole, spans: &mut Spans, over: usize) {
        if let Some((_, colour)) = spans.cover.take_if(|(at, _)| *at == over) {
            for (_, drawn) in &mut whole.drawn {
                *drawn = Drawn::default();
            }
            whole.held = Drawn::default();
            whole.touched.clear();
            let [red, green, blue] = colour;
            whole.clear = [red, green, blue, 255];
        }
        for shown in spans.draws.extract_if(.., |shown| shown.over == over) {
            whole.add(&self.renderer, &shown.draws, shown.held);
        }
    }
}

impl Renderer {
    /// Everything on the screen, but for what a box that covers it hides.
    fn spans(
        &mut self,
        frame: &mut Frame,
        screen: [f32; 2],
        placed: &[Placed],
        held: &Range<u32>,
        covers: bool,
        copied: Option<[i32; 4]>,
    ) -> (Vec<Shown>, Option<(usize, [u8; 3])>) {
        let last = if held.is_empty() {
            u32::MAX
        } else {
            held.start
        };
        let cover = covers
            .then(|| self.cover(screen, placed, &(0..last)))
            .flatten();
        let cover = cover.map(|cover| (cover.end, cover.colour));
        let from = cover.map_or(0, |(end, _)| end);
        let (draws, sheets) = self.visible(
            screen,
            placed,
            from..u32::MAX,
            0..self.chunks.len(),
            held,
            copied,
        );
        self.place(frame, screen, placed);
        self.draw_sheets(frame, screen, sheets);
        let over = |end: u32| {
            let at = self
                .chunks
                .partition_point(|chunk| chunk.instances.end < end);
            self.chunks[at].over
        };
        (draws, cover.map(|(end, colour)| (over(end), colour)))
    }
}

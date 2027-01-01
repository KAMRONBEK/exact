//! What the GPU draws of a page, an instance for each item.
use super::{
    CHUNK, Chunk, Cover, DRAWN, Drawn, Mark, NO_MASK, PICTURE, PLACES, STRIDE, Shows, clipping,
};
use crate::{
    Corners, Glyph, Group, Image, Item, Lettered, Page, Quad, QuickMap, Shade, Shape,
    atlas::{Atlas, Held, MaskKey, Place},
    border::Part,
    lower::UNCLIPPED,
    parts::Needs,
    quick::Quick,
};
use exact_uniform_text::Mask;
use std::ops::Range;

/// The box around both.
fn around(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| match i {
        0 | 1 => a[i].min(b[i]),
        _ => a[i].max(b[i]),
    })
}

/// The edges of a mask.
#[inline(always)]
fn edges(origin: [i32; 2], place: Place) -> [f32; 4] {
    let [x, y] = [0, 1].map(|i| (origin[i] + place.from[i]) as f32);
    let [width, height] = place.size.map(|side| side as f32);
    [x, y, x + width, y + height]
}

/// The name of what has no corners.
#[inline(always)]
fn plain(name: u64, edges: [f32; 4], colour: [u8; 4]) -> u64 {
    let [from, to] = [[0, 1], [2, 3]].map(|at| {
        let [x, y] = at.map(|i: usize| u64::from(edges[i].to_bits()));
        x | y << 32
    });
    Quick::of((name, from, to, u32::from_ne_bytes(colour)))
}

/// The box of a mask.
fn masked(origin: [i32; 2], group: u32, colour: [u8; 4], place: Place) -> Quad {
    Quad {
        outer: Shape {
            edges: edges(origin, place),
            ..Shape::default()
        },
        hole: Shape::default(),
        group,
        colour,
    }
}

/// Consecutive instances whose places are in one uniform buffer.
#[derive(Default)]
pub(super) struct Room {
    pub(super) first: u32,
    /// The groups that they are in, and those with rounded clips that cut them, in the order of the
    /// buffer.
    pub(super) slots: Vec<usize>,
    pub(super) rounds: Vec<usize>,
}

impl Room {
    /// How many vectors the places take.
    pub(super) fn places(&self) -> usize {
        2 * self.slots.len() + 4 * self.rounds.len()
    }
}

/// A page's instances while they are made.
pub(super) struct Instances<'a> {
    page: &'a Page,
    pub(super) rooms: Vec<Room>,
    /// Where each group is among the slots of the last room, and whether that has its rounded clips.
    slot: Vec<Option<u32>>,
    seen: Vec<bool>,
    pub(super) data: Vec<u8>,
    pub(super) chunks: Vec<Chunk>,
    pub(super) covers: Vec<Cover>,
    pub(super) marks: Vec<Mark>,
    pub(super) fades: Vec<Drawn>,
    /// The fades around the next item, the outermost first: which, its first instance, and the
    /// box around what is in it.
    open: Vec<(usize, u32, Option<[f32; 4]>)>,
    /// How many of [`Page::apart`] are before the next item.
    over: usize,
    pub(super) kept: KeptTexts,
}

/// The instances of the texts that a page has as [`Letters`], by the number of those.
#[derive(Default)]
pub(super) struct KeptTexts {
    texts: QuickMap<u64, KeptText>,
    /// How many pages were made of them.
    pages: u32,
}

/// The instances of one text.
struct KeptText {
    data: Vec<u8>,
    marks: Vec<Mark>,
    parts: Vec<KeptPart>,
    /// The text's group and those around it as they were.
    around: Vec<Around>,
    /// The last page that had them.
    page: u32,
}

/// Consecutive instances of a text that one chunk can hold.
struct KeptPart {
    instances: Range<usize>,
    /// How many groups around the text's own the one is that cuts these.
    out: usize,
    /// Where that was among the slots.
    slot: u32,
    needs: Needs,
    bounds: [f32; 4],
    /// The texture of the atlas that has the letters. None for a line.
    texture: Option<usize>,
}

/// What says of a group which of the things in it that cuts.
#[derive(Clone, Copy, PartialEq)]
struct Around(bool, [f32; 4], Corners);

impl KeptTexts {
    /// Forgets the texts that this page does not have.
    fn end(&mut self) {
        let page = self.pages;
        self.texts.retain(|_, text| text.page == page);
    }
}

/// A group and those around it, the page's own last.
fn outward(groups: &[Group], group: usize) -> impl Iterator<Item = usize> {
    std::iter::successors(Some(group), |group| {
        (*group != 0).then(|| groups[*group].within)
    })
}

impl<'a> Instances<'a> {
    fn new(page: &'a Page, mut data: Vec<u8>, kept: KeptTexts) -> Self {
        let letters = page.texts.iter().map(|text| text.letters.items.len());
        let count = page.items.len() + page.fades.len() + letters.sum::<usize>();
        // With room for new masks, which the frame has behind them.
        let holds = count * STRIDE as usize * 5 / 4;
        data.clear();
        if data.capacity() < holds {
            data = Vec::with_capacity(holds);
        }
        Self {
            page,
            rooms: vec![Room::default()],
            slot: vec![None; page.groups.len()],
            seen: vec![false; page.groups.len()],
            data,
            chunks: vec![],
            covers: vec![],
            marks: Vec::with_capacity(count),
            fades: vec![],
            open: vec![],
            over: 0,
            kept,
        }
    }

    /// None when `atlas` is full, and then `kept` is lost, whose places were in that one. `masks` gets those
    /// that are new there. `data` is the memory to make them in.
    pub(super) fn of(
        page: &'a Page,
        atlas: &mut Atlas,
        masks: &mut Vec<(Place, Mask)>,
        data: Vec<u8>,
        mut kept: KeptTexts,
    ) -> Option<Self> {
        kept.pages = kept.pages.wrapping_add(1);
        let mut made = Self::new(page, data, kept);
        let mut fades = page.fades.iter().enumerate().peekable();
        let mut apart = page.apart.iter().peekable();
        let mut nth = 0;
        while let Some(item) = page.items.get(nth) {
            while apart.next_if(|part| part.over <= nth).is_some() {
                made.over += 1;
            }
            while let Some((fade, _)) = fades.next_if(|(_, fade)| fade.items.start <= nth) {
                made.open(fade);
            }
            if let (Some(first), true) = (item.letter(), made.open.is_empty()) {
                let end = fades
                    .peek()
                    .map_or(page.items.len(), |(_, fade)| fade.items.start);
                let end = apart.peek().map_or(end, |part| part.over.min(end));
                nth += made.letters(first, &page.items[nth..end], atlas, masks)?;
                continue;
            }
            if let Item::Letters(index) = item {
                made.text(&page.texts[*index as usize], atlas, masks)?;
                nth += 1;
                while made.ends(nth) {
                    made.close();
                }
                continue;
            }
            let held = match (MaskKey::of(page, item), item) {
                (Some(key), _) => Some(atlas.hold(key, masks)?),
                (None, Item::Border(index)) => {
                    made.border(*index, atlas, masks)?;
                    None
                }
                (None, Item::Shade(index)) => {
                    made.shade(&page.shades[*index as usize], atlas, masks)?;
                    None
                }
                (None, _) => None,
            };
            made.item(item, held);
            nth += 1;
            while made.ends(nth) {
                made.close();
            }
        }
        made.kept.end();
        Some(made)
    }

    fn next(&self) -> u32 {
        self.data.len() as u32 / STRIDE
    }

    /// Finds a group a place in the last room, or in a new one when that is full.
    fn place(&mut self, group: usize) -> u32 {
        let groups = &self.page.groups;
        loop {
            let first = self.next();
            let room = self.rooms.last_mut().expect("a room");
            let before = room.rounds.len();
            let around = std::iter::successors(Some(group), |group| Some(groups[*group].within));
            let seen = &mut self.seen;
            room.rounds.extend(
                around
                    .take_while(|group| *group != 0 && !std::mem::replace(&mut seen[*group], true))
                    .filter(|group| groups[*group].corners != Corners::default()),
            );
            if room.places() + 2 <= PLACES || room.slots.is_empty() {
                let slot = room.slots.len() as u32;
                room.slots.push(group);
                self.slot[group] = Some(slot);
                return slot;
            }
            room.rounds.truncate(before);
            self.slot.fill(None);
            self.seen.fill(false);
            self.rooms.push(Room {
                first,
                ..Room::default()
            });
        }
    }

    fn open(&mut self, fade: usize) {
        self.fades.push(Drawn {
            within: self.open.last().map(|(fade, ..)| *fade),
            chunk: None,
        });
        self.open.push((fade, self.next(), None));
    }

    /// Whether the innermost open fade ends before this item.
    fn ends(&self, item: usize) -> bool {
        let last = self.open.last();
        last.is_some_and(|(fade, ..)| self.page.fades[*fade].items.end <= item)
    }

    /// Ends the innermost open fade: what was drawn of it is laid on what is around it.
    fn close(&mut self) {
        let Some((nth, first, bounds)) = self.open.pop() else {
            return;
        };
        let Some(edges) = bounds else {
            return;
        };
        let fade = &self.page.fades[nth];
        let quad = Quad {
            outer: Shape {
                edges,
                ..Shape::default()
            },
            hole: Shape::default(),
            group: fade.group,
            colour: [255, 255, 255, fade.opacity],
        };
        let name = Quick::of(self.next() - first);
        self.fades[nth].chunk = Some(self.chunks.len());
        self.add(quad, DRAWN, name, Shows::Fade(nth));
    }

    /// Adds the letters that `items` begin with, those of one group and colour as `first`, and says how
    /// many they are. Most of a page is letters, so they skip what [`Self::add`] asks of other items.
    /// None when `atlas` is full.
    fn letters(
        &mut self,
        first: &Glyph,
        items: &[Item],
        atlas: &mut Atlas,
        masks: &mut Vec<(Place, Mask)>,
    ) -> Option<usize> {
        let quad = Quad {
            colour: first.colour,
            ..Quad::default()
        };
        let mut bytes = quad.bytes(0);
        let mut last = None;
        for (nth, item) in items.iter().enumerate() {
            let same = |it: &&Glyph| (it.group, it.colour) == (first.group, first.colour);
            let Some(it) = item.letter().filter(same) else {
                return Some(nth);
            };
            let Held { place, name } = atlas.letter(&it.key, masks)?;
            let Some(place) = place else { continue };
            let edges = edges(it.origin, place);
            let group = clipping(&self.page.groups, first.group as usize, edges);
            let [.., mask, slot] = bytes.as_chunks_mut::<4>().0 else {
                unreachable!()
            };
            *mask = place.word().to_le_bytes();
            if last != Some(group) {
                last = Some(group);
                *slot = self.slot(group).to_le_bytes();
            }
            for (word, edge) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(edges) {
                *word = edge.to_le_bytes();
            }
            let at = self.next();
            self.data.extend_from_slice(&bytes);
            self.marks.push(Mark {
                edges,
                hash: plain(name, edges, first.colour),
            });
            self.chunk(Chunk {
                needs: Needs::None,
                around: None,
                instances: at..at + 1,
                opaque: false,
                group,
                mover: group,
                bounds: edges,
                shows: Shows::Atlas(place.texture),
                fade: None,
                over: self.over,
            });
        }
        Some(items.len())
    }

    /// Adds a text, as it was on the last page if nothing around it has changed. None when `atlas` is full.
    fn text(
        &mut self,
        text: &Lettered,
        atlas: &mut Atlas,
        masks: &mut Vec<(Place, Mask)>,
    ) -> Option<()> {
        if !self.open.is_empty() {
            let group = text.group;
            for item in &text.letters.items {
                match item {
                    Item::Glyph(it) => {
                        let held = atlas.letter(&it.key, masks)?;
                        self.item(&Item::Glyph(Glyph { group, ..*it }), Some(held));
                    }
                    Item::Outlined(it) => {
                        let held = atlas.hold(MaskKey::Outline(it.outline.clone()), masks)?;
                        if let Some(place) = held.place {
                            let quad = masked(it.origin, group, it.colour, place);
                            self.add(quad, place.word(), held.name, Shows::Atlas(place.texture));
                        }
                    }
                    Item::Quad(nth) => {
                        let quad = text.letters.quads[*nth as usize];
                        self.quad(Quad { group, ..quad });
                    }
                    _ => {}
                }
            }
            return Some(());
        }
        let page = self.kept.pages;
        let groups = &self.page.groups;
        let around = || {
            outward(groups, text.group as usize)
                .map(|at| Around(groups[at].scrolls, groups[at].clip, groups[at].corners))
        };
        let known = self.kept.texts.remove(&text.letters.number);
        let mut known = match known.filter(|known| around().eq(known.around.iter().copied())) {
            Some(known) => known,
            None => KeptText::of(text, groups, around().collect(), atlas, masks)?,
        };
        known.page = page;
        for part in &mut known.parts {
            let group = outward(groups, text.group as usize)
                .nth(part.out)
                .expect("as many groups as before");
            let slot = self.slot(group);
            let bytes =
                part.instances.start * STRIDE as usize..part.instances.end * STRIDE as usize;
            if slot != part.slot {
                part.slot = slot;
                for instance in known.data[bytes.clone()].chunks_exact_mut(STRIDE as usize) {
                    instance[STRIDE as usize - 4..].copy_from_slice(&slot.to_le_bytes());
                }
            }
            let at = self.next();
            self.data.extend_from_slice(&known.data[bytes]);
            self.marks
                .extend_from_slice(&known.marks[part.instances.clone()]);
            self.chunk(Chunk {
                needs: part.needs,
                around: (part.texture.is_none() && part.instances.len() == 1).then_some(Shape {
                    edges: part.bounds,
                    ..Shape::default()
                }),
                instances: at..self.next(),
                opaque: false,
                group,
                mover: group,
                bounds: part.bounds,
                shows: part.texture.map_or(Shows::None, Shows::Atlas),
                fade: None,
                over: self.over,
            });
        }
        self.kept.texts.insert(text.letters.number, known);
        Some(())
    }

    /// Where a group is in the last room.
    fn slot(&mut self, group: usize) -> u32 {
        self.slot[group].unwrap_or_else(|| self.place(group))
    }

    /// Adds an instance to the last chunk if that can hold it.
    #[inline(always)]
    fn chunk(&mut self, next: Chunk) {
        let joins = |last: &Chunk| {
            (last.group, last.fade, last.over) == (next.group, next.fade, next.over)
                && last.needs == next.needs
                && next.needs != Needs::Edges
                && last.instances.len() + next.instances.len() <= CHUNK as usize
                && last.shows == next.shows
                && matches!(next.shows, Shows::None | Shows::Atlas(_))
        };
        match self.chunks.last_mut() {
            Some(last) if joins(last) => {
                last.instances.end = next.instances.end;
                last.opaque &= next.opaque;
                last.around = None;
                last.bounds = around(last.bounds, next.bounds);
            }
            _ => self.chunks.push(next),
        }
    }

    /// None when `atlas` is full.
    fn border(
        &mut self,
        index: u32,
        atlas: &mut Atlas,
        masks: &mut Vec<(Place, Mask)>,
    ) -> Option<()> {
        let border = &self.page.borders[index as usize];
        for part in border.parts() {
            match part {
                Part::Box(quad) => self.add(quad, NO_MASK, 0, Shows::None),
                Part::Mask(origin, colour, covering) => {
                    let Held { place, name } = atlas.hold(MaskKey::Border(covering), masks)?;
                    if let Some(place) = place {
                        let quad = masked(origin, border.group, colour, place);
                        self.add(quad, place.word(), name, Shows::Atlas(place.texture));
                    }
                }
            }
        }
        Some(())
    }

    /// `held` is the mask of an item that has one.
    fn item(&mut self, item: &Item, held: Option<Held>) {
        let (place, name) = match held {
            Some(Held { place: None, .. }) => return,
            Some(Held { place, name }) => (place, name),
            None => (None, 0),
        };
        let mask = place.map_or(NO_MASK, Place::word);
        let place = || place.expect("it has a mask");
        let quad = match item {
            Item::Quad(index) => return self.quad(self.page.quads[*index as usize]),
            Item::Image(index) => return self.image(&self.page.images[*index as usize]),
            Item::Glyph(it) => masked(it.origin, it.group, it.colour, place()),
            Item::Outlined(it) => masked(it.origin, it.group, it.colour, place()),
            Item::Gradient(index) => self.page.gradients[*index as usize].quad(),
            Item::Shadow(index) => self.page.shadows[*index as usize].quad(),
            Item::Border(_) | Item::Shade(_) | Item::Letters(_) => return,
        };
        self.add(quad, mask, name, Shows::Atlas(place().texture));
    }

    fn quad(&mut self, quad: Quad) {
        // Clear until a state gives it a colour.
        if quad.colour[3] > 0 {
            self.add(quad, NO_MASK, 0, Shows::None);
        }
    }

    /// An instance for each of its masks and pictures. None when `atlas` is full.
    fn shade(
        &mut self,
        shade: &Shade,
        atlas: &mut Atlas,
        masks: &mut Vec<(Place, Mask)>,
    ) -> Option<()> {
        for (key, origin) in &shade.masks {
            let Held { place, name } = atlas.hold(key.clone(), masks)?;
            if let Some(place) = place {
                let quad = masked(*origin, shade.group, shade.colour, place);
                self.add(quad, place.word(), name, Shows::Atlas(place.texture));
            }
        }
        shade.images.iter().for_each(|image| self.image(image));
        Some(())
    }

    fn image(&mut self, image: &Image) {
        // A box that is posed, and not near the screen.
        if image.shape.is_empty() {
            return;
        }
        // The mask is all of its texture.
        let mask = match image.tint {
            Some([.., 0]) => return,
            Some(_) => 0,
            None => PICTURE,
        };
        let shows = Shows::Picture(image.key);
        self.add(image.quad(), mask, Quick::of(image.key), shows);
    }

    /// `name` is that of the mask, the picture or the fade that the quad shows.
    fn add(&mut self, mut quad: Quad, mask: u32, name: u64, shows: Shows) {
        let at = self.next();
        let edges = quad.outer.edges;
        let groups = &self.page.groups;
        let fade = self.open.last_mut().map(|(fade, _, bounds)| {
            let here = reach(
                groups,
                quad.group as usize,
                self.page.fades[*fade].group,
                edges,
            );
            *bounds = Some(bounds.map_or(here, |bounds| around(bounds, here)));
            *fade
        });
        let group = clipping(groups, quad.group as usize, edges);
        quad.group = self.slot(group);
        let bytes = quad.bytes(mask);
        self.data.extend_from_slice(&bytes);
        let square = quad.outer.corners == Corners::default() && quad.hole == Shape::default();
        // Where the mask is in the atlas and which group this is can change while it looks the same.
        let hash = match square {
            true => plain(name, edges, quad.colour),
            false => Quick::of((name, bytes.split_at(STRIDE as usize - 8).0)),
        };
        self.marks.push(Mark { edges, hash });
        if let (NO_MASK, None, [red, green, blue, 255]) = (mask, fade, quad.colour)
            && square
        {
            self.covers.push(Cover {
                end: at + 1,
                group,
                edges,
                colour: [red, green, blue],
            });
        }
        let needs = Needs::of(&quad, mask);
        self.chunk(Chunk {
            needs,
            around: match needs {
                // A glyph has edges only where a clip cuts it, and the shader of a box's draws none.
                Needs::None if mask != NO_MASK && mask != PICTURE => None,
                Needs::None | Needs::Edges => Some(quad.outer),
                Needs::Box | Needs::All => Some(quad.hole).filter(|hole| !hole.is_empty()),
            },
            instances: at..at + 1,
            opaque: mask == NO_MASK && quad.colour[3] == 255,
            group,
            mover: match self.open.first() {
                Some((fade, ..)) => self.page.fades[*fade].group as usize,
                None => group,
            },
            bounds: edges,
            shows,
            fade,
            over: self.over,
        });
    }
}

/// A line has no mask.
const LINE: Held = Held {
    place: None,
    name: 0,
};

impl KeptText {
    /// None when `atlas` is full.
    fn of(
        text: &Lettered,
        groups: &[Group],
        around: Vec<Around>,
        atlas: &mut Atlas,
        masks: &mut Vec<(Place, Mask)>,
    ) -> Option<Self> {
        let items = &text.letters.items;
        let mut out = Self {
            data: Vec::with_capacity(items.len() * STRIDE as usize),
            marks: Vec::with_capacity(items.len()),
            parts: vec![],
            around,
            page: 0,
        };
        for item in items {
            let (held, origin, colour) = match item {
                Item::Glyph(it) => (atlas.letter(&it.key, masks)?, it.origin, it.colour),
                Item::Outlined(it) => {
                    let key = MaskKey::Outline(it.outline.clone());
                    (atlas.hold(key, masks)?, it.origin, it.colour)
                }
                _ => (LINE, [0; 2], [0; 4]),
            };
            let (quad, mask, texture) = match (item, held.place) {
                (Item::Quad(nth), _) => (text.letters.quads[*nth as usize], NO_MASK, None),
                (_, Some(place)) => {
                    let quad = masked(origin, 0, colour, place);
                    (quad, place.word(), Some(place.texture))
                }
                _ => continue,
            };
            if texture.is_none() && quad.colour[3] == 0 {
                continue;
            }
            let name = held.name;
            let edges = quad.outer.edges;
            let group = clipping(groups, text.group as usize, edges);
            let steps = outward(groups, text.group as usize).take_while(|at| *at != group);
            let next = KeptPart {
                instances: out.marks.len()..out.marks.len() + 1,
                out: steps.count(),
                slot: 0,
                needs: Needs::of(&quad, mask),
                bounds: edges,
                texture,
            };
            out.data.extend_from_slice(&quad.bytes(mask));
            out.marks.push(Mark {
                edges,
                hash: plain(name, edges, quad.colour),
            });
            match out.parts.last_mut() {
                Some(last)
                    if (last.out, last.texture, last.needs)
                        == (next.out, next.texture, next.needs)
                        && next.needs != Needs::Edges
                        && last.instances.len() < CHUNK as usize =>
                {
                    last.instances.end += 1;
                    last.bounds = self::around(last.bounds, edges);
                }
                _ => out.parts.push(next),
            }
        }
        Some(out)
    }
}

/// What a box in `group` can reach, as the group `from` around it places it: its own edges, or
/// the clip that it moves in.
fn reach(groups: &[Group], mut group: usize, from: u32, mut edges: [f32; 4]) -> [f32; 4] {
    while group != from as usize {
        if group == 0 {
            return UNCLIPPED;
        }
        edges = groups[group].clip;
        group = groups[group].within;
    }
    edges
}

#[cfg(test)]
#[path = "instances_tests.rs"]
mod tests;

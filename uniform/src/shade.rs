//! The shadow of a text, that of all that a box shows, and a blur of what an element shows (LLP
//! 1172.023.007 D14).
use crate::{
    BorderPart, Image, Item, Manner, Outline, Page, Quad, Shadow, Shape, Use, Wash,
    atlas::MaskKey,
    blur::{blur, reach},
    lower::{Fade, Group},
    render::cuts,
};
use exact_painted::Faded;
use exact_uniform_text::Mask;
use std::{ops::Range, sync::Arc};

/// The most columns and rows of one mask. A larger shadow is cut into several.
const SIDE: i32 = 1024;

/// Masks and pictures in one colour, which are drawn where a page has their item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shade {
    /// Each with the device pixel that its own positions are from.
    pub(crate) masks: Vec<(MaskKey, [i32; 2])>,
    /// Pictures can have clear parts, which only their pixels tell. So each has a shadow of its own.
    pub images: Vec<Image>,
    /// The index of its group in the page.
    pub group: u32,
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

impl Shade {
    /// Its masks, each with the device pixel of its first texel.
    pub fn masks(&self) -> impl Iterator<Item = ([i32; 2], Mask)> {
        let masks = self.masks.iter();
        masks.filter_map(|(key, at)| {
            let mask = key.rasterize()?;
            Some(([at[0] + mask.left, at[1] + mask.top], mask))
        })
    }
}

/// How the shadow of something differs from it, in device pixels.
#[derive(Clone, Copy)]
pub(crate) struct Cast {
    pub offset: [i32; 2],
    pub deviation: f64,
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

/// What several masks cover together, blurred, and then cut.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct Piece {
    size: [u32; 2],
    /// The bits of the blur's deviation.
    deviation: u64,
    parts: Vec<Part>,
    /// Outlines that it is cut to, each with the pixel that its own positions are from.
    within: Vec<(Arc<Outline>, [i32; 2])>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Part {
    mask: MaskKey,
    /// The pixel that the mask's own positions are from, right and down of the first one.
    at: [i32; 2],
    opacity: u8,
}

/// The nearest whole number to a 255th.
pub(crate) fn part_of_255(product: u32) -> u8 {
    ((product + 127) / 255) as u8
}

impl Piece {
    pub fn mask(&self) -> Mask {
        let deviation = f64::from_bits(self.deviation);
        // What is outside of it and blurs into it is drawn too.
        let around = reach(deviation) as i32;
        let [width, height] = self.size.map(|side| side as usize + 2 * around as usize);
        let mut covers = vec![0u8; width * height];
        for Part { mask, at, opacity } in &self.parts {
            let Some(mask) = mask.rasterize() else {
                continue;
            };
            let opacity = u32::from(*opacity);
            let from = [at[0] + mask.left + around, at[1] + mask.top + around];
            over_each(&mut covers, width, from, &mask, |cover, part| {
                let left = 255 * 255 - u32::from(part) * opacity;
                255 - part_of_255(u32::from(255 - cover) * u32::from(part_of_255(left)))
            });
        }
        if around > 0 {
            let mut pixels: Vec<_> = covers.iter().map(|at| [u16::from(*at) << 8]).collect();
            blur(&mut pixels, width, deviation);
            let rows = pixels.chunks_exact(width).skip(around as usize);
            let rows = rows.take(self.size[1] as usize);
            let own = around as usize..width - around as usize;
            let own = rows.flat_map(|row| &row[own.clone()]);
            covers = own.map(|[value]| ((value + 128) >> 8) as u8).collect();
        }
        let [width, height] = self.size;
        for (outline, at) in &self.within {
            let mut cut = vec![0u8; covers.len()];
            if let Some(mask) = outline.rasterize() {
                let from = [at[0] + mask.left, at[1] + mask.top];
                over_each(&mut cut, width as usize, from, &mask, |_, part| part);
            }
            for (cover, part) in covers.iter_mut().zip(cut) {
                *cover = part_of_255(u32::from(*cover) * u32::from(part));
            }
        }
        Mask {
            left: 0,
            top: 0,
            width,
            height,
            coverage: covers,
        }
    }
}

/// Changes those of rows of `width` values that a mask whose first texel is at `from` lies over.
pub(crate) fn over_each(
    values: &mut [u8],
    width: usize,
    from: [i32; 2],
    mask: &Mask,
    change: impl Fn(u8, u8) -> u8,
) {
    let clear = |at: i32| (-at).max(0) as usize;
    let [left, top] = from.map(|at| at.max(0) as usize);
    let columns = clear(from[0]).min(mask.width as usize)..mask.width as usize;
    let rows = mask.coverage.chunks_exact(mask.width.max(1) as usize);
    let values = values.chunks_exact_mut(width).skip(top);
    for (row, values) in rows.skip(clear(from[1])).zip(values) {
        let row = &row[columns.clone()];
        for (value, part) in values[left.min(width)..].iter_mut().zip(row) {
            *value = change(*value, *part);
        }
    }
}

fn around(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    std::array::from_fn(|i| match i {
        0 | 1 => a[i].min(b[i]),
        _ => a[i].max(b[i]),
    })
}

fn moved([left, top, right, bottom]: [i32; 4], [x, y]: [i32; 2]) -> [i32; 4] {
    [left + x, top + y, right + x, bottom + y]
}

/// The box that a mask lies in, from the pixel that its positions are from. None for one that covers
/// nothing.
fn bounds(key: &MaskKey) -> Option<[i32; 4]> {
    match key {
        MaskKey::Outline(outline) => outline.bounds(),
        MaskKey::Piece(piece) => Some([0, 0, piece.size[0] as i32, piece.size[1] as i32]),
        // The atlas draws the same letters again from what this thread keeps of them.
        _ => key.rasterize().map(|mask| {
            let size = [mask.width as i32, mask.height as i32];
            moved([0, 0, size[0], size[1]], [mask.left, mask.top])
        }),
    }
}

impl Part {
    fn bounds(&self) -> Option<[i32; 4]> {
        Some(moved(bounds(&self.mask)?, self.at))
    }

    /// The whole box of a shape, or what is left of it beside a hole.
    fn of(shape: &Shape, hole: &Shape, opacity: u8) -> Self {
        let (outline, at) = Outline::of_box(shape, hole);
        Self {
            mask: MaskKey::Outline(Arc::new(outline)),
            at,
            opacity,
        }
    }

    /// Parts as one mask, cut to these shapes.
    fn together(parts: Vec<Self>, within: &[Shape], opacity: u8) -> Option<Self> {
        let all = parts.iter().filter_map(Self::bounds).reduce(around)?;
        let within: Vec<_> = within
            .iter()
            .map(|shape| Outline::of_box(shape, &Shape::default()))
            .collect();
        // No larger than what is left of it.
        let all = within.iter().try_fold(all, |all, (outline, at)| {
            let cut = moved(outline.bounds()?, *at);
            let left = std::array::from_fn(|i| match i {
                0 | 1 => all[i].max(cut[i]),
                _ => all[i].min(cut[i]),
            });
            (left[0] < left[2] && left[1] < left[3]).then_some(left)
        })?;
        let at = [all[0], all[1]];
        let back = |place: [i32; 2]| [place[0] - at[0], place[1] - at[1]];
        let part = |part: Self| Self {
            at: back(part.at),
            ..part
        };
        let piece = Piece {
            size: [(all[2] - at[0]) as u32, (all[3] - at[1]) as u32],
            deviation: 0f64.to_bits(),
            parts: parts.into_iter().map(part).collect(),
            within: within
                .into_iter()
                .map(|(outline, at)| (Arc::new(outline), back(at)))
                .collect(),
        };
        Some(Self {
            mask: MaskKey::Piece(Arc::new(piece)),
            at,
            opacity,
        })
    }
}

/// The masks of what parts cover together, blurred.
fn blurred(parts: Vec<Part>, deviation: f64) -> Vec<(MaskKey, [i32; 2])> {
    let parts: Vec<_> = parts
        .into_iter()
        .filter_map(|part| Some((part.bounds()?, part)))
        .collect();
    if let ([(bounds, part)], 0.) = (&parts[..], deviation)
        && part.opacity == 255
        && (0..2).all(|i| bounds[i + 2] - bounds[i] <= SIDE)
    {
        return vec![(part.mask.clone(), part.at)];
    }
    let grown = |[left, top, right, bottom]: [i32; 4]| {
        let by = reach(deviation) as i32;
        [left - by, top - by, right + by, bottom + by]
    };
    let all = parts.iter().map(|(bounds, _)| grown(*bounds));
    let Some([left, top, right, bottom]) = all.reduce(around) else {
        return vec![];
    };
    let mut out = vec![];
    for top in (top..bottom).step_by(SIDE as usize) {
        for left in (left..right).step_by(SIDE as usize) {
            let own = [left, top, right.min(left + SIDE), bottom.min(top + SIDE)];
            let near = parts.iter().filter(|(bounds, _)| {
                let bounds = grown(*bounds);
                (0..2).all(|i| bounds[i] < own[i + 2] && own[i] < bounds[i + 2])
            });
            let near = near.map(|(_, part)| Part {
                at: [part.at[0] - left, part.at[1] - top],
                ..part.clone()
            });
            let piece = Piece {
                size: [(own[2] - left) as u32, (own[3] - top) as u32],
                deviation: deviation.to_bits(),
                parts: near.collect(),
                within: vec![],
            };
            if !piece.parts.is_empty() {
                out.push((MaskKey::Piece(Arc::new(piece)), [left, top]));
            }
        }
    }
    out
}

/// Whether nothing of a shape is outside another.
fn holds(outer: &Shape, inner: &Shape) -> bool {
    let by = |i: usize| match i {
        0 | 1 => inner.edges[i] - outer.edges[i],
        _ => outer.edges[i] - inner.edges[i],
    };
    let sides = [[0, 1], [2, 1], [2, 3], [0, 3]];
    let corner = |(i, side): (usize, &[usize; 2])| {
        let [x, y] = side.map(by);
        let (around, own) = (outer.corners.reaches(), inner.corners.round());
        let ([rx, ry], [own_x, own_y]) = ([around.x[i], around.y[i]], [own.x[i], own.y[i]]);
        x >= rx || y >= ry || (own_x + x >= rx && own_y + y >= ry)
    };
    (0..4).all(|i| by(i) >= 0.) && sides.iter().enumerate().all(corner)
}

/// The shadow of a box, as parts of what another shadow is of.
fn of_shadow(shadow: &crate::Shadow) -> Vec<Part> {
    let caster = Part::of(&shadow.caster(), &Shape::default(), 255);
    let masks = blurred(vec![caster], shadow.deviation()).into_iter();
    let part = |(mask, at)| Part {
        mask,
        at,
        opacity: shadow.colour[3],
    };
    masks.map(part).collect()
}

impl Cast {
    /// None when it is clear.
    fn new(cast: &exact_painted::Cast, Manner { scheme, scale, .. }: Manner) -> Option<Self> {
        let colour = cast.colours[scheme as usize].to_be_bytes();
        (colour[3] > 0).then(|| Self {
            offset: cast.offset.map(|by| (by * scale).round() as i32),
            deviation: f64::from(cast.deviation * scale),
            colour,
        })
    }
}

/// Puts the shadow of the letters that are the last items of a page in the item before them, `at`.
pub(crate) fn cast_text(
    page: &mut Page,
    at: usize,
    cast: &exact_painted::Cast,
    group: u32,
    manner: Manner,
) {
    let Some(cast) = Cast::new(cast, manner) else {
        return;
    };
    let casting = Casting {
        page,
        groups: &[],
        fades: &[],
        items: at + 1..page.items.len(),
        group: group as usize,
    };
    let shade = casting.of_text(cast);
    page.put(at, shade);
}

/// The same for the shadows of all that a box shows, whose items are from `at` on, and all that is after them.
pub(crate) fn cast_content(
    page: &mut Page,
    at: usize,
    Faded { node, casts, .. }: &Faded,
    (groups, fades, group): (&[Group], &[Fade], usize),
    manner: Manner,
) {
    let end = page.items.len();
    // The last one is under the others.
    for (nth, shadow) in casts.iter().rev().enumerate() {
        let own = manner.colours.pair(*node, Use::Own, 0, shadow.colours);
        let shadow = exact_painted::Cast {
            colours: own.unwrap_or(shadow.colours),
            ..*shadow
        };
        let Some(cast) = Cast::new(&shadow, manner) else {
            continue;
        };
        let casting = Casting {
            page,
            groups,
            fades,
            items: at + casts.len()..end,
            group,
        };
        if let Some(shape) = casting.whole() {
            let shadow = exact_painted::Shadow {
                inset: false,
                offset: shadow.offset,
                blur: shadow.deviation * 2.,
                spread: 0.,
                colours: shadow.colours,
            };
            let Manner { scheme, scale, .. } = manner;
            crate::lower::cast(&shadow, shape, scheme, scale, group as u32, page);
            if page.items.len() > end {
                page.items.swap_remove(at + nth);
            }
            continue;
        }
        let shade = casting.of_content(cast);
        page.put(at + nth, shade);
    }
}

/// Blurs the items of a page from `first` on, which are all that one node draws, or says what of them it does
/// not blur. Of an image with a border, only the picture is blurred.
pub(crate) fn soften(
    page: &mut Page,
    first: usize,
    deviation: f64,
    is_image: bool,
) -> Result<(), String> {
    let items = page.items.split_off(first);
    let is_framed = is_image
        && items.iter().any(|item| match item {
            Item::Quad(index) => !page.quads[*index as usize].hole.is_empty(),
            Item::Border(_) => true,
            _ => false,
        });
    let mut under = [0; 4];
    let mut at = 0;
    while let [item, after @ ..] = &items[at..] {
        at += 1;
        match item {
            Item::Quad(_) | Item::Border(_) if is_framed => page.items.push(item.clone()),
            Item::Quad(index) => {
                let quad = page.quads[*index as usize];
                if !quad.hole.is_empty() {
                    return Err("a blur of a border".into());
                }
                // Blurred apart, the box would show through the edges of a picture that is over all of it. A
                // tinted one is a mask, which holds one colour.
                let has_picture = whole_picture(page, after)
                    .is_some_and(|(image, _)| image.tint.is_none() && image.shape == quad.outer);
                if has_picture {
                    under = quad.colour;
                } else if quad.colour[3] > 0 {
                    let Quad { outer, group, .. } = quad;
                    page.push_shadow(Shadow::blurred(outer, deviation, group, quad.colour));
                }
            }
            Item::Image(index) if page.wash(&page.images[*index as usize]).is_some() => {
                return Err("a blur of a gradient".into());
            }
            Item::Image(index) => {
                let Some((image, parts)) = whole_picture(page, &items[at - 1..]) else {
                    continue;
                };
                at += parts - 1;
                let under = (!is_framed).then(|| std::mem::take(&mut under));
                let soft = image.blurred(deviation, under);
                page.images[*index as usize] = soft.ok_or("a blur of so large a picture")?;
                page.items.push(item.clone());
            }
            Item::Glyph(_) | Item::Outlined(_) => {
                let look = |item: &Item| match item {
                    Item::Glyph(it) => Some((it.group, it.colour)),
                    Item::Outlined(it) => Some((it.group, it.colour)),
                    _ => None,
                };
                let same = after.iter().take_while(|next| look(next) == look(item));
                let run = &items[at - 1..at + same.count()];
                at += run.len() - 1;
                let mut parts: Vec<_> = run.iter().flat_map(|item| parts_of(page, item)).collect();
                parts.iter_mut().for_each(|part| part.opacity = 255);
                let (group, colour) = look(item).unwrap_or_default();
                page.push_shade(Shade {
                    masks: blurred(parts, deviation),
                    images: vec![],
                    group,
                    colour,
                });
            }
            Item::Gradient(_) => return Err("a blur of a gradient".into()),
            Item::Border(_) => return Err("a blur of a border".into()),
            Item::Shadow(_) | Item::Shade(_) => return Err("a blur of a shadow".into()),
            // A text that is blurred is not kept.
            Item::Letters(_) => return Err("a blur of a kept text".into()),
        }
    }
    Ok(())
}

/// The picture that the first of these items are parts of, and how many are.
fn whole_picture(page: &Page, items: &[Item]) -> Option<(Image, usize)> {
    let mut images = items.iter().map_while(|item| match item {
        Item::Image(index) => Some(page.images[*index as usize]),
        _ => None,
    });
    let (mut all, mut parts) = (images.next()?, 1);
    while let Some(both) = images.next().and_then(|next| all.with(&next)) {
        (all, parts) = (both, parts + 1);
    }
    Some((all, parts))
}

/// Items of a page while it is lowered, which cast a shadow together.
struct Casting<'a> {
    page: &'a Page,
    groups: &'a [Group],
    fades: &'a [Fade],
    items: Range<usize>,
    /// The index of the group that the shadow is in.
    group: usize,
}

/// What an item covers.
fn parts_of(page: &Page, item: &Item) -> Vec<Part> {
    let none = Shape::default();
    let mask = |mask, at, opacity| vec![Part { mask, at, opacity }];
    match item {
        Item::Quad(index) => {
            let quad = &page.quads[*index as usize];
            vec![Part::of(&quad.outer, &quad.hole, quad.colour[3])]
        }
        Item::Glyph(it) => mask(MaskKey::Glyph(it.key), it.origin, it.colour[3]),
        // What casts a shadow has no kept texts.
        Item::Letters(_) => vec![],
        Item::Outlined(it) => mask(
            MaskKey::Outline(it.outline.clone()),
            it.origin,
            it.colour[3],
        ),
        Item::Border(index) => {
            let parts = page.borders[*index as usize].parts().into_iter();
            let part = |part| match part {
                BorderPart::Box(quad) => Part::of(&quad.outer, &quad.hole, quad.colour[3]),
                BorderPart::Mask(at, colour, covering) => Part {
                    mask: MaskKey::Border(covering),
                    at,
                    opacity: colour[3],
                },
            };
            parts.map(part).collect()
        }
        Item::Image(index) => {
            let image = &page.images[*index as usize];
            let opacity = page.wash(image).map_or(255, Wash::opacity);
            vec![Part::of(&image.shape, &none, opacity)]
        }
        Item::Gradient(index) => {
            let gradient = &page.gradients[*index as usize];
            let opacity = gradient.ramp.opacity();
            match gradient.outline() {
                Some((it, at)) => mask(MaskKey::Outline(Arc::new(it)), at, opacity),
                None => vec![Part::of(&gradient.shape, &none, opacity)],
            }
        }
        Item::Shadow(index) => match &page.shadows[*index as usize] {
            shadow if shadow.inset => vec![],
            shadow => of_shadow(shadow),
        },
        Item::Shade(index) => {
            let shade = &page.shades[*index as usize];
            let masks = shade.masks.iter().cloned();
            let part = |(mask, at)| Part {
                mask,
                at,
                opacity: shade.colour[3],
            };
            masks.map(part).collect()
        }
    }
}

impl Casting<'_> {
    /// The shadow of letters and their lines, as dark for those that are clear.
    fn of_text(&self, cast: Cast) -> Shade {
        let mut parts = self.gather(self.items.clone(), 0, 255, &mut vec![]);
        parts.iter_mut().for_each(|part| part.opacity = 255);
        let masks = match cast.deviation > 0. {
            true => blurred(parts, cast.deviation),
            // The letters again.
            false => parts
                .into_iter()
                .flat_map(|part| blurred(vec![part], 0.))
                .collect(),
        };
        self.shade(masks, vec![], cast)
    }

    fn of_content(&self, cast: Cast) -> Shade {
        let mut pictures = vec![];
        let mut parts = self.gather(self.items.clone(), 0, 255, &mut pictures);
        let mut images = vec![];
        for (picture, opacity) in pictures {
            match picture.cast(cast, opacity) {
                Some(image) => images.push(image),
                None => parts.push(Part::of(&picture.shape, &Shape::default(), opacity)),
            }
        }
        self.shade(blurred(parts, cast.deviation), images, cast)
    }

    fn shade(&self, mut masks: Vec<(MaskKey, [i32; 2])>, images: Vec<Image>, cast: Cast) -> Shade {
        for (_, at) in &mut masks {
            *at = [at[0] + cast.offset[0], at[1] + cast.offset[1]];
        }
        Shade {
            masks,
            images,
            group: self.group as u32,
            colour: cast.colour,
        }
    }

    /// What the items cover. `fades` is the first fade that can be among them, and `opacity` that of those
    /// around them. Pictures go to `images`, each with its opacity.
    fn gather(
        &self,
        items: Range<usize>,
        fades: usize,
        opacity: u8,
        images: &mut Vec<(Image, u8)>,
    ) -> Vec<Part> {
        let mut out = vec![];
        let mut at = items.start;
        while at < items.end {
            let starts = |fade: &Fade| {
                fade.items.start == at && (at + 1..=items.end).contains(&fade.items.end)
            };
            if let Some(nth) = self.fades[fades..].iter().position(starts) {
                let nth = fades + nth;
                let Fade {
                    items,
                    opacity: own,
                    ..
                } = &self.fades[nth];
                let both = part_of_255(u32::from(opacity) * u32::from(*own));
                let parts = self.gather(items.clone(), nth + 1, both, images);
                out.extend(Part::together(parts, &[], *own));
                at = items.end;
                continue;
            }
            let item = &self.page.items[at];
            let group = self.page.group_of(item) as usize;
            at += 1;
            let Some(edges) = self.edges(item) else {
                continue;
            };
            // What scrolls would take its shadow along.
            let Some(clips) = self.clips(group, edges) else {
                continue;
            };
            if let (Item::Image(index), []) = (item, &clips[..])
                && let image = self.page.images[*index as usize]
                && self.page.wash(&image).is_none()
            {
                match images.last_mut().map(|(last, _)| (last.with(&image), last)) {
                    Some((Some(both), last)) => *last = both,
                    _ => images.push((image, opacity)),
                }
                continue;
            }
            let parts = parts_of(self.page, item);
            match clips.is_empty() {
                true => out.extend(parts),
                false => out.extend(Part::together(parts, &clips, 255)),
            }
        }
        out
    }

    /// The box that an item shows in. None for one that does not show.
    fn edges(&self, item: &Item) -> Option<[f32; 4]> {
        let of =
            |mask: &MaskKey, at: [i32; 2]| Some(moved(bounds(mask)?, at).map(|edge| edge as f32));
        match item {
            Item::Quad(index) => {
                let quad = &self.page.quads[*index as usize];
                (quad.colour[3] > 0).then_some(quad.outer.edges)
            }
            Item::Glyph(it) => of(&MaskKey::Glyph(it.key), it.origin),
            Item::Letters(_) => None,
            Item::Outlined(it) => of(&MaskKey::Outline(it.outline.clone()), it.origin),
            Item::Border(index) => Some(self.page.borders[*index as usize].outer.edges),
            Item::Image(index) => {
                // A box that is posed is not in the shadow.
                let shape = &self.page.images[*index as usize].shape;
                (!shape.is_empty()).then_some(shape.edges)
            }
            Item::Gradient(index) => Some(self.page.gradients[*index as usize].shape.edges),
            Item::Shadow(index) => {
                let shadow = &self.page.shadows[*index as usize];
                Some(if shadow.inset {
                    shadow.of.edges
                } else {
                    shadow.edges()
                })
            }
            Item::Shade(index) => {
                let masks = self.page.shades[*index as usize].masks.iter();
                let all = masks.filter_map(|(mask, at)| Some(moved(bounds(mask)?, *at)));
                all.reduce(around).map(|all| all.map(|edge| edge as f32))
            }
        }
    }

    /// The clips between a group and that of the shadow that cut something with these edges. None when
    /// one of them scrolls, or is not in that group.
    fn clips(&self, mut group: usize, edges: [f32; 4]) -> Option<Vec<Shape>> {
        let mut out = vec![];
        while group != self.group {
            let around = &self.groups[group];
            if group == 0 || around.scrolls {
                return None;
            }
            if cuts(around, edges) {
                out.push(around.shape());
            }
            group = around.within;
        }
        Some(out)
    }

    /// The opaque box that all the others are in, if there is one.
    fn whole(&self) -> Option<Shape> {
        let start = self.items.start;
        let Item::Quad(index) = self.page.items[self.items.clone()].first()? else {
            return None;
        };
        let quad = &self.page.quads[*index as usize];
        let is_own =
            quad.hole.is_empty() && quad.colour[3] == 255 && quad.group as usize == self.group;
        let fades = |fade: &Fade| fade.items.start == start && !fade.items.is_empty();
        if !is_own || self.fades.iter().any(fades) {
            return None;
        }
        // What is in a clip is held by the outermost one.
        let held = |item: &Item| {
            let mut group = self.page.group_of(item) as usize;
            let mut clip = None;
            while group != self.group && group != 0 {
                clip = Some(self.groups[group].shape());
                group = self.groups[group].within;
            }
            let shape = clip.or_else(|| match item {
                Item::Quad(index) => Some(self.page.quads[*index as usize].outer),
                Item::Border(index) => Some(self.page.borders[*index as usize].outer),
                Item::Image(index) => Some(self.page.images[*index as usize].shape),
                Item::Gradient(index) => Some(self.page.gradients[*index as usize].shape),
                _ => None,
            });
            match shape {
                Some(shape) => holds(&quad.outer, &shape),
                None => self.edges(item).is_none_or(|edges| {
                    let corners = Default::default();
                    holds(&quad.outer, &Shape { edges, corners })
                }),
            }
        };
        self.page.items[start + 1..self.items.end]
            .iter()
            .all(held)
            .then_some(quad.outer)
    }
}

impl Page {
    /// Puts a shadow in the place of the item that stands for it.
    fn put(&mut self, at: usize, shade: Shade) {
        if let Item::Shade(index) = self.items[at] {
            self.shades[index as usize] = shade;
        }
    }
}

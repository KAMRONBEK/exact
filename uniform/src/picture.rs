use crate::{
    Bytes, Corners, Group, Image, Item, Letter, LetterKey, Outline, Page, Shape,
    blur::{blur, reach},
    lower,
    shade::{Cast, part_of_255},
};
#[cfg(target_arch = "x86_64")]
use fearless_simd::{Level, Simd};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

/// A decoded picture: rows of red, green, blue and alpha, not premultiplied.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub size: [u32; 2],
    pub pixels: Bytes,
}

/// Whether every pixel is opaque.
pub(crate) fn is_opaque(pixels: &[[u8; 4]]) -> bool {
    pixels.chunks(256).all(|pixels| {
        let bits = pixels.iter().map(|pixel| u32::from_ne_bytes(*pixel));
        bits.fold(!0, |all, bits| all & bits).to_ne_bytes()[3] == 255
    })
}

impl Picture {
    /// A picture whose colours are multiplied by its alpha.
    pub fn from_premultiplied(size: [u32; 2], mut pixels: Bytes) -> Self {
        if pixels.opaque || is_opaque(pixels.as_chunks::<4>().0) {
            pixels.opaque = true;
            return Self { size, pixels };
        }
        let rgba = pixels.as_chunks_mut::<4>().0;
        for [red, green, blue, alpha] in rgba {
            if !matches!(*alpha, 0 | 255) {
                let alpha = u32::from(*alpha);
                for channel in [red, green, blue] {
                    *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        Self { size, pixels }
    }

    /// Whether every pixel is opaque.
    pub fn is_opaque(&self) -> bool {
        self.pixels.opaque || is_opaque(self.pixels.as_chunks::<4>().0)
    }
}

impl Page {
    /// A page of pictures alone, each as it is, with its left top corner at a pixel.
    pub fn of_pictures(pictures: impl Iterator<Item = (RasterKey, [i32; 2])>) -> Self {
        let images: Vec<Image> = pictures
            .map(|(key, [left, top])| {
                let [right, bottom] = [left + key.size[0] as i32, top + key.size[1] as i32];
                Image {
                    key,
                    enlarged: None,
                    tint: None,
                    shape: Shape {
                        edges: [left, top, right, bottom].map(|edge| edge as f32),
                        corners: Corners::default(),
                    },
                    group: 0,
                }
            })
            .collect();
        let items = (0..images.len() as u32).map(Item::Image).collect();
        Self {
            items,
            images,
            groups: vec![Group::PAGE],
            ..Self::default()
        }
    }
}

const BEFORE: char = '\0';

/// The name of the picture that an image showed before the one that comes over it. No source has it.
pub fn before(node: u32) -> String {
    format!("{BEFORE}{node}")
}

/// The pictures a host has, by the source that a page names. A page is drawn without a picture
/// that is not here, until the host adds it and lowers the page again. The host's fonts give
/// letters as pictures or outlines, and those are here too.
#[derive(Default)]
pub struct Pictures {
    sizes: HashMap<String, Size>,
    next: u32,
    letters: HashMap<LetterKey, Letter>,
    renewed: u32,
}

#[derive(Clone, Copy)]
struct Size {
    number: u32,
    natural: [u32; 2],
    #[cfg(feature = "reduced-pictures")]
    pixels: [u32; 2],
}

impl Pictures {
    /// Adds a picture of `size` pixels, in place of the source's last one. The host keeps the
    /// picture itself, decoded or not, by the number this gives, which a [`RasterKey`] names.
    ///
    /// # Panics
    /// When a side is zero.
    pub fn insert(&mut self, source: &str, size: [u32; 2]) -> u32 {
        assert!(size[0] > 0 && size[1] > 0, "{source}: an empty picture");
        let picture = self.next;
        self.next += 1;
        self.sizes.insert(
            source.into(),
            Size {
                number: picture,
                natural: size,
                #[cfg(feature = "reduced-pictures")]
                pixels: size,
            },
        );
        picture
    }

    #[cfg(feature = "reduced-pictures")]
    pub(crate) fn reduced(&mut self, source: &str, pixels: [u32; 2]) {
        let size = self.sizes.get_mut(source).unwrap();
        assert!(pixels.iter().all(|&side| side > 0));
        size.pixels = pixels;
    }

    /// The size of a source's picture.
    pub fn size(&self, source: &str) -> Option<[u32; 2]> {
        self.sizes.get(source).map(|size| size.natural)
    }

    /// Forgets a picture, and gives its number.
    pub fn remove(&mut self, source: &str) -> Option<u32> {
        self.sizes.remove(source).map(|size| size.number)
    }

    /// Forgets the pictures that are not `named`, but for the last that have `spare` pixels together,
    /// and gives the number and the source of each. Letters stay, and so does what is [`before`]
    /// another.
    pub fn let_go(&mut self, named: &HashSet<String>, spare: u64) -> Vec<(u32, String)> {
        let letters = self.letters.values().filter_map(|letter| match letter {
            Letter::Picture(number, _) => Some(*number),
            _ => None,
        });
        let letters: HashSet<u32> = letters.collect();
        let idle = self.sizes.iter().filter(|(source, size)| {
            !source.starts_with(BEFORE)
                && !named.contains(source.as_str())
                && !letters.contains(&size.number)
        });
        let mut idle: Vec<_> = idle
            .map(|(source, of)| (of.number, source.clone()))
            .collect();
        idle.sort_unstable_by(|one, other| other.cmp(one));
        let mut pixels = 0;
        idle.retain(|(_, source)| {
            let [width, height] = self.sizes[source].natural;
            pixels += u64::from(width) * u64::from(height);
            pixels > spare
        });
        for (_, source) in &idle {
            self.sizes.remove(source);
        }
        idle
    }

    /// Keeps the picture of a source as the one that an image showed before. Gives its number.
    pub fn keep_before(&mut self, source: &str, node: u32) -> Option<u32> {
        let size = self.sizes.remove(source)?;
        self.sizes.insert(before(node), size);
        Some(size.number)
    }

    /// Adds what a glyph of one of the platform's fonts draws.
    pub fn letter(&mut self, key: LetterKey, letter: Letter) {
        let before = self.letters.insert(key, letter);
        self.renewed += u32::from(before.is_some());
    }

    /// Lets go of the letters, whose faces have other numbers now.
    pub fn forget_letters(&mut self) {
        self.letters.clear();
        self.renewed += 1;
    }

    /// How often a letter that a page can have was replaced.
    pub(crate) fn renewed(&self) -> u32 {
        self.renewed
    }

    pub fn find_letter(&self, key: &LetterKey) -> Option<&Letter> {
        self.letters.get(key)
    }

    pub(crate) fn find(&self, source: &str) -> Option<(u32, [u32; 2], [u32; 2])> {
        let size = self.sizes.get(source)?;
        #[cfg(feature = "reduced-pictures")]
        let pixels = size.pixels;
        #[cfg(not(feature = "reduced-pictures"))]
        let pixels = size.natural;
        Some((size.number, size.natural, pixels))
    }
}

/// How a picture fits its box (CSS Images 3 §5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    Fill,
    Contain,
    Cover,
    None,
    ScaleDown,
}

/// The shader enlarges a picture when what a box shows of it has at least so many pixels, and more than
/// the picture, which then takes less memory than the box's own.
const LARGE: i64 = 1 << 14;
/// The bits after the point of a place in a picture, and those of them that a pixel's part has. The
/// places of a picture with sides under [`WIDEST`] have 32 bits, and so has a mean of four pixels.
const PLACE: u32 = 20;
const PART: u32 = 11;
const WIDEST: u32 = 1 << (32 - PLACE);

/// Where a box shows the pixels of a picture that the shader enlarges, right and down. Each pixel of
/// the box is a mean of the two nearest on each axis, as [`RasterKey::resample`] weighs them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enlarged {
    /// How far the middle of the first pixel that the box touches is from that of the pixel before
    /// the picture's first.
    from: [u32; 2],
    /// How far it is from there to the middle of the next.
    step: [u32; 2],
    size: [u32; 2],
}

impl Enlarged {
    /// For a picture that has the box's first pixel, and then one of so many on each axis, or one for all.
    pub(crate) fn every(every: [u32; 2], size: [u32; 2]) -> Self {
        let one = 1 << PLACE;
        Self {
            from: [one; 2],
            step: every.map(|every| one.checked_div(every).unwrap_or(0)),
            size,
        }
    }

    /// For a pixel of the box on one axis: the two of the picture, and the part of the second in 2048.
    pub fn at(&self, axis: usize, pixel: u32) -> ([u32; 2], u32) {
        let place = self.from[axis] + pixel * self.step[axis];
        let second = place >> PLACE;
        let pixels = [second.max(1) - 1, second.min(self.size[axis] - 1)];
        (pixels, place >> (PLACE - PART) & ((1 << PART) - 1))
    }

    /// The same in the numbers of a quad, which have 24 bits.
    pub(crate) fn corners(&self) -> Corners {
        let part = (1 << PLACE) - 1;
        let [x, y] = self.from;
        let [right, down] = self.step;
        let [width, height] = self.size;
        Corners {
            x: [x >> PLACE, y >> PLACE, x & part, y & part].map(|part| part as f32),
            y: [right, down, width, height].map(|part| part as f32),
        }
    }
}

/// A picture as one box shows it, resampled once to the device pixels that the box touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RasterKey {
    /// The number that [`Pictures::insert`] gave it.
    pub picture: u32,
    pub size: [u32; 2],
    /// The box's and the whole picture's left, top, right and bottom edges from the raster's
    /// first pixel, in device pixels, as the bits of an `f32`.
    shape: [u32; 4],
    whole: [u32; 4],
    /// Whether the raster is only how clear the picture is.
    mask: bool,
    soft: Soft,
}

/// What a raster has beside the pixels of its picture: a colour under it, round corners that cut both, and
/// then a blur, which fades out beyond them. All of it is zero for a picture as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Soft {
    /// The bits of the blur's deviation, in pixels of the raster.
    deviation: u32,
    /// The radii of the box's corners in x and in y, in eighths of a pixel of the raster.
    corners: [[u16; 4]; 2],
    /// Red, green, blue and alpha, not premultiplied.
    under: [u8; 4],
    /// Whether there is only a blur, and it ends where the picture does: beyond its edges it has the pixels
    /// that are there again.
    ends: bool,
}

/// A blur with twice this deviation or more, in device pixels, is made of larger pixels, at least so many to a
/// deviation. The shader enlarges them, and no channel is a step from what it is without that.
const FINE: f64 = 4.;
/// The mean square of how far resampling to larger pixels and enlarging them move what they show, in
/// squares of such a pixel.
const MOVED: f64 = 1. / 3.;

/// A picture before its blur.
struct Sharp {
    shape: Shape,
    /// The whole picture's edges from the first pixel that the box touches.
    whole: [f32; 4],
    deviation: f64,
}

impl Image {
    /// This and `next` as one, if both are parts of one picture in one box (see [`RasterKey::pieces`]). It is
    /// as large as both, which can be too large to draw.
    pub(crate) fn with(&self, next: &Self) -> Option<Self> {
        // A part says where the whole picture is from its own first pixel.
        let whole = |image: &Self| -> [f32; 4] {
            let whole = image.key.whole.map(f32::from_bits);
            std::array::from_fn(|i| image.shape.edges[i % 2].floor() + whole[i])
        };
        let near = whole(self).into_iter().zip(whole(next));
        let is_part = self.key.picture == next.key.picture
            && (self.group, self.tint) == (next.group, next.tint)
            && self.enlarged.or(next.enlarged).is_none()
            && near.clone().all(|(a, b)| (a - b).abs() < 0.01);
        let (a, b) = (&self.shape, &next.shape);
        let larger = |a: [f32; 4], b: [f32; 4]| {
            std::array::from_fn(|i| if a[i].abs() > b[i].abs() { a[i] } else { b[i] })
        };
        is_part.then(|| Self {
            shape: Shape {
                edges: std::array::from_fn(|i| match i {
                    0 | 1 => a.edges[i].min(b.edges[i]),
                    _ => a.edges[i].max(b.edges[i]),
                }),
                corners: Corners {
                    x: larger(a.corners.x, b.corners.x),
                    y: larger(a.corners.y, b.corners.y),
                },
            },
            ..*self
        })
    }

    /// Its shadow, for a picture that is drawn with this opacity. None when that is too large for a mask.
    pub(crate) fn cast(&self, cast: Cast, opacity: u8) -> Option<Self> {
        let [red, green, blue, alpha] = cast.colour;
        let own = self.tint.map_or(255, |tint| tint[3]);
        let part = |all: u8, part: u8| part_of_255(u32::from(all) * u32::from(part));
        let tint = Some([red, green, blue, part(part(alpha, own), opacity)]);
        let of = Self { tint, ..*self };
        let mut shadow = of.blurred(cast.deviation, Some(self.key.soft.under))?;
        for (i, edge) in shadow.shape.edges.iter_mut().enumerate() {
            *edge += cast.offset[i % 2] as f32;
        }
        Some(shadow)
    }

    /// The picture over a box of its shape in this colour, blurred, or without a colour the picture alone, with
    /// a blur that ends where it does. None when it is too large for a texture.
    pub(crate) fn blurred(&self, deviation: f64, under: Option<[u8; 4]>) -> Option<Self> {
        let sharp = self.sharp();
        let deviation = (deviation * deviation + sharp.deviation * sharp.deviation).sqrt();
        // What is there again beyond an edge is a whole pixel, so those are to be smaller. The shader does not
        // enlarge a mask.
        let fine = if under.is_some() { FINE } else { 2. * FINE };
        let cell = match self.tint {
            None => (deviation / fine).floor().max(1.) as u32,
            Some(_) => 1,
        };
        let moved = if cell > 1 { MOVED } else { 0. };
        let deviation = deviation / f64::from(cell);
        let deviation = (deviation * deviation - moved).sqrt() as f32;
        let far = under.map_or(0, |_| reach(deviation.into()));

        let small = |edges: [f32; 4]| edges.map(|edge| edge / cell as f32);
        let start = [0, 1].map(|axis| sharp.shape.edges[axis].floor());
        let shape = small(std::array::from_fn(|i| sharp.shape.edges[i] - start[i % 2]));
        let size = [2, 3].map(|i| shape[i].ceil() as u32 + 2 * far);
        if size.iter().any(|side| *side > lower::WIDEST) {
            return None;
        }
        let eighths = |radii| small(radii).map(|radius| (radius * 8.) as u16);
        let Corners { x, y } = match under {
            Some(_) => sharp.shape.corners.round(),
            None => Corners::default(),
        };
        let from = start.map(|start| start - (far * cell) as f32);
        let one = 1 << PLACE;
        Some(Self {
            key: RasterKey {
                size,
                shape: shape.map(f32::to_bits),
                whole: small(sharp.whole).map(f32::to_bits),
                mask: self.tint.is_some(),
                soft: Soft {
                    deviation: deviation.to_bits(),
                    corners: [x, y].map(eighths),
                    under: under.unwrap_or_default(),
                    ends: under.is_none(),
                },
                ..self.key
            },
            enlarged: (cell > 1).then_some(Enlarged {
                from: [(one / cell + one) / 2; 2],
                step: [one / cell; 2],
                size,
            }),
            shape: match under {
                Some(_) => Shape {
                    edges: std::array::from_fn(|i| match i {
                        0 | 1 => from[i],
                        _ => from[i - 2] + (size[i - 2] * cell) as f32,
                    }),
                    corners: Corners::default(),
                },
                None => sharp.shape,
            },
            ..*self
        })
    }

    fn sharp(&self) -> Sharp {
        let RasterKey {
            shape, whole, soft, ..
        } = self.key;
        let one = f64::from(1 << PLACE);
        if soft == Soft::default() {
            let whole = match self.enlarged {
                None => whole.map(f32::from_bits),
                Some(Enlarged { from, step, size }) => std::array::from_fn(|i| {
                    let [from, step] = [from[i % 2], step[i % 2]].map(f64::from);
                    let start = 0.5 - (from - one / 2.) / step;
                    let side = f64::from(size[i % 2]) * one / step;
                    if i < 2 {
                        start as f32
                    } else {
                        (start + side) as f32
                    }
                }),
            };
            return Sharp {
                shape: self.shape,
                whole,
                deviation: 0.,
            };
        }
        let cell = self.enlarged.map_or(1, |it| (1 << PLACE) / it.step[0]);
        let large = |edges: [f32; 4]| edges.map(|edge| edge * cell as f32);
        let deviation = f64::from(f32::from_bits(soft.deviation));
        let far = (reach(deviation) * cell) as f32;
        let edges = large(shape.map(f32::from_bits));
        let [x, y] = soft
            .corners
            .map(|radii| radii.map(|radius| f32::from(radius) / 8.));
        let moved = if cell > 1 { MOVED } else { 0. };
        let whole = large(whole.map(f32::from_bits));
        if soft.ends {
            // Its edges are as they were.
            return Sharp {
                shape: self.shape,
                whole,
                deviation: 0.,
            };
        }
        Sharp {
            shape: Shape {
                edges: std::array::from_fn(|i| self.shape.edges[i % 2] + far + edges[i]),
                corners: Corners {
                    x: large(x),
                    y: large(y),
                },
            },
            whole,
            deviation: (deviation * deviation + moved).sqrt() * f64::from(cell),
        }
    }
}

impl RasterKey {
    /// All of a picture in its own size. The number names it in one renderer.
    pub fn whole(picture: u32, size: [u32; 2]) -> Self {
        let edges = [0., 0., size[0] as f32, size[1] as f32].map(f32::to_bits);
        Self {
            picture,
            size,
            shape: edges,
            whole: edges,
            mask: false,
            soft: Soft::default(),
        }
    }

    /// Of a picture that the renderer makes by itself, by the name of what it looks like.
    pub(crate) fn wash(name: [u32; 4], size: [u32; 2]) -> Self {
        Self {
            picture: u32::MAX,
            size,
            shape: name,
            whole: [0; 4],
            mask: false,
            soft: Soft::default(),
        }
    }

    /// The same for a picture that a colour is drawn in: its raster has one byte a pixel, which is 0
    /// where the picture is opaque and 255 where it is clear.
    pub(crate) fn mask(self) -> Self {
        Self { mask: true, ..self }
    }

    pub fn is_mask(&self) -> bool {
        self.mask
    }

    /// How many bytes a pixel of its raster has.
    pub(crate) fn depth(&self) -> usize {
        if self.mask { 1 } else { 4 }
    }

    pub(crate) fn pixels(&self) -> i64 {
        self.size.map(i64::from).iter().product()
    }

    /// A picture of `natural` size in points, in the middle of the box.
    pub(crate) fn new(
        picture: u32,
        natural: [u32; 2],
        fit: Fit,
        shape: &Shape,
        scale: f32,
    ) -> Self {
        let [left, top, right, bottom] = shape.edges;
        let start = [left.floor(), top.floor()];
        let edges = [
            left - start[0],
            top - start[1],
            right - start[0],
            bottom - start[1],
        ];
        let natural = natural.map(|side| side as f32);
        let ratio = [(right - left) / natural[0], (bottom - top) / natural[1]];
        let contain = ratio[0].min(ratio[1]);
        let by = match fit {
            Fit::Fill => ratio,
            Fit::Contain => [contain; 2],
            Fit::Cover => [ratio[0].max(ratio[1]); 2],
            Fit::None => [scale; 2],
            Fit::ScaleDown => [contain.min(scale); 2],
        };
        // A side that the picture fills has the box's own edges.
        let whole = std::array::from_fn(|i| {
            let (from, to) = (edges[i % 2], edges[i % 2 + 2]);
            let spare = to - from - natural[i % 2] * by[i % 2];
            match (by[i % 2] == ratio[i % 2], i < 2) {
                (true, _) => edges[i],
                (false, true) => from + spare / 2.,
                (false, false) => to - spare / 2.,
            }
        });
        Self {
            picture,
            size: [edges[2].ceil() as u32, edges[3].ceil() as u32],
            shape: edges.map(f32::to_bits),
            whole: whole.map(f32::to_bits),
            mask: false,
            soft: Soft::default(),
        }
    }

    /// The raster of `shape` and that box, or parts of them of at most so many pixels to a side.
    pub(crate) fn pieces(self, shape: &Shape, most: u32) -> Vec<(Self, Shape)> {
        let [width, height] = self.size;
        if width.max(height) <= most {
            return vec![(self, *shape)];
        }
        // Of nearly one size. So each is at least half of `most`, and has room for a round corner.
        let most = self.size.map(|side| side.div_ceil(side.div_ceil(most)));
        let from = |axis: usize| (0..self.size[axis]).step_by(most[axis] as usize);
        let corners = from(1).flat_map(|y| from(0).map(move |x| [x, y]));
        let piece = |at: [u32; 2]| {
            let size = [0, 1].map(|axis| most[axis].min(self.size[axis] - at[axis]));
            let moved = |edges: [u32; 4]| -> [f32; 4] {
                std::array::from_fn(|i| f32::from_bits(edges[i]) - at[i % 2] as f32)
            };
            let own = moved(self.shape);
            let edges: [f32; 4] = std::array::from_fn(|i| match i {
                0 | 1 => own[i].max(0.),
                _ => own[i].min(size[i - 2] as f32),
            });
            let start = [0, 1].map(|axis| shape.edges[axis].floor() + at[axis] as f32);
            // Each has the corners that it reaches.
            let has = |corner: usize| {
                let ends = [[0, 1], [2, 1], [2, 3], [0, 3]][corner];
                ends.iter().all(|i| edges[*i] == own[*i])
            };
            let radii = |radii: [f32; 4]| {
                std::array::from_fn(|corner| if has(corner) { radii[corner] } else { 0. })
            };
            let shape = Shape {
                edges: std::array::from_fn(|i| start[i % 2] + edges[i]),
                corners: Corners {
                    x: radii(shape.corners.x),
                    y: radii(shape.corners.y),
                },
            };
            let key = Self {
                size,
                shape: edges.map(f32::to_bits),
                whole: moved(self.whole).map(f32::to_bits),
                ..self
            };
            (key, shape)
        };
        corners.map(piece).collect()
    }

    /// The key for the supplied pixels, and how the shader enlarges them to this
    /// raster. None where the raster is as good: it is small, or no larger than the picture, or the
    /// picture does not fill the box.
    pub(crate) fn enlarged(&self, pixels: [u32; 2]) -> Option<(Self, Enlarged)> {
        let [shape, whole] = [self.shape, self.whole].map(|edges| edges.map(f32::from_bits));
        let [width, height] = pixels.map(|side| (side as f32).to_bits());
        let edges = [0, 0, width, height];
        let own = Self {
            picture: self.picture,
            size: pixels,
            shape: edges,
            whole: edges,
            mask: false,
            soft: Soft::default(),
        };
        let one = f64::from(1 << PLACE);
        let step = [0, 1].map(|axis| {
            let long = f64::from(whole[axis + 2]) - f64::from(whole[axis]);
            f64::from(pixels[axis]) / long * one
        });
        let from = [0, 1].map(|axis| (0.5 - f64::from(whole[axis])) * step[axis] + one / 2.);
        let fills = (0..2).all(|i| whole[i] <= shape[i] && whole[i + 2] >= shape[i + 2]);
        (fills
            && self.pixels() >= LARGE.max(own.pixels() + 1)
            && step.iter().all(|step| *step <= one)
            && pixels.iter().all(|side| *side < WIDEST))
        .then(|| {
            let [from, step] = [from, step].map(|places| places.map(|it| it.round() as u32));
            let size = pixels;
            (own, Enlarged { from, step, size })
        })
    }

    /// How many pixels of this raster the whole picture has, for a host that draws it at any size.
    pub fn picture_size(&self) -> [f32; 2] {
        let whole = self.whole.map(f32::from_bits);
        [whole[2] - whole[0], whole[3] - whole[1]]
    }

    /// Rows of red, green, blue and alpha, premultiplied, clear where the picture does not
    /// reach. Each pixel is a mean of the picture, weighted by a triangle that reaches one
    /// pixel of the picture or of the raster to each side, whichever is wider. The weights are
    /// whole parts of [`ONE`], so every machine gives the same bytes. [`Self::is_mask`] says whether only
    /// how clear each pixel is is kept.
    ///
    /// # Panics
    /// When `picture` does not have four bytes for each pixel.
    pub fn resample(&self, picture: &Picture) -> Bytes {
        if self.mask {
            let pixels = Self {
                mask: false,
                ..*self
            }
            .resample(picture);
            let pixels = pixels.as_chunks::<4>().0.iter();
            return pixels.map(|pixel| 255 - pixel[3]).collect();
        }
        if self.soft != Soft::default() {
            return self.soften(picture);
        }
        if self.is_as_it_is(picture) {
            return picture.pixels.clone();
        }
        let mut out = Bytes::zeros(self.pixels() as usize * 4);
        self.resample_into(picture, &mut out, self.size[0] as usize * 4);
        out
    }

    /// As [`Self::resample`], of a picture that nothing else needs.
    pub(crate) fn take(&self, picture: Picture) -> Bytes {
        match !self.mask && self.is_as_it_is(&picture) {
            true => picture.pixels,
            false => self.resample(&picture),
        }
    }

    /// The raster of a [`Soft`] key.
    fn soften(&self, picture: &Picture) -> Bytes {
        let Soft {
            deviation,
            corners,
            under,
            ends,
        } = self.soft;
        let deviation = f64::from(f32::from_bits(deviation));
        let far = reach(deviation) as usize;
        let near = |channel: u16| ((channel + 128) >> 8) as u8;
        if ends {
            let soft = Soft::default();
            let pixels = Self { soft, ..*self }.resample(picture);
            let [columns, rows] = self.size.map(|side| side as usize);
            let width = columns + 2 * far;
            let last = |at: usize, side: usize| at.saturating_sub(far).min(side - 1);
            let wider = (0..width * (rows + 2 * far)).map(|at| {
                let at = last(at / width, rows) * columns + last(at % width, columns);
                std::array::from_fn(|i| u16::from(pixels[at * 4 + i]) << 8)
            });
            let mut wider: Vec<[u16; 4]> = wider.collect();
            blur(&mut wider, width, deviation);
            let rows = wider.chunks(width).skip(far).take(rows);
            let own = rows.flat_map(|row| &row[far..far + columns]);
            return own.flatten().map(|channel| near(*channel)).collect();
        }
        let [width, height] = self.size.map(|side| side as usize);
        let sharp = Self {
            size: self.size.map(|side| side - 2 * far as u32),
            soft: Soft::default(),
            ..*self
        };
        let pixels = sharp.resample(picture);
        let [x, y] = corners.map(|radii| radii.map(|radius| f32::from(radius) / 8.));
        let shape = Shape {
            edges: self.shape.map(f32::from_bits),
            corners: Corners { x, y },
        };
        let (outline, _) = Outline::of_box(&shape, &Shape::default());
        let cover = outline.rasterize().unwrap_or_default();
        let [red, green, blue, alpha] = under.map(u32::from);
        let under = [red * alpha, green * alpha, blue * alpha, 255 * alpha].map(part_of_255);
        let mut soft = vec![[0u16; 4]; width * height];
        let row = sharp.size[0] as usize;
        let covers = cover.coverage.chunks(cover.width.max(1) as usize);
        for (y, covers) in (cover.top as usize..).zip(covers) {
            for (x, cover) in (cover.left as usize..).zip(covers) {
                let pixel = &pixels[(y * row + x) * 4..][..4];
                let clear = u32::from(255 - pixel[3]);
                let to = &mut soft[(y + far) * width + x + far];
                for ((to, over), under) in to.iter_mut().zip(pixel).zip(under) {
                    let both = u32::from(*over) + u32::from(part_of_255(u32::from(under) * clear));
                    *to = ((both.min(255) * u32::from(*cover) * 256 + 127) / 255) as u16;
                }
            }
        }
        if far > 0 {
            blur(&mut soft, width, deviation);
        }
        soft.into_iter().flatten().map(near).collect()
    }

    /// Whether the raster has the pixels of the picture.
    fn is_as_it_is(&self, picture: &Picture) -> bool {
        let [width, height] = self.size.map(|side| (side as f32).to_bits());
        let edges = [0, 0, width, height];
        self.size == picture.size && [self.whole, self.shape] == [edges; 2] && picture.is_opaque()
    }

    /// All four bytes of each pixel into `out`, whose rows have `pitch` bytes. Gives whether every pixel is opaque.
    ///
    /// # Panics
    /// When `picture` does not have four bytes for each pixel, or `out` too few.
    pub fn resample_into(&self, picture: &Picture, out: &mut [u8], pitch: usize) -> bool {
        let area = picture.size.map(|side| side as usize);
        assert_eq!(picture.pixels.len(), area[0] * area[1] * 4);
        if self.soft != Soft::default() {
            let row = self.size[0] as usize * 4;
            let soft = self.soften(picture);
            for (to, from) in out.chunks_mut(pitch).zip(soft.chunks(row)) {
                to[..row].copy_from_slice(from);
            }
            return false;
        }
        if self.is_as_it_is(picture) {
            let row = area[0] * 4;
            for (to, from) in out.chunks_mut(pitch).zip(picture.pixels.chunks(row)) {
                to[..row].copy_from_slice(from);
            }
            return true;
        }
        #[cfg(target_arch = "x86_64")]
        if let Some(avx2) = Level::new().as_avx2() {
            return avx2.vectorize(
                #[inline(always)]
                || self.mean_into(picture, out, pitch),
            );
        }
        self.mean_into(picture, out, pitch)
    }

    /// As [`Self::resample_into`], for a raster that has other pixels than the picture. This and what
    /// it calls is inlined, so that it has the instructions of its caller.
    #[inline(always)]
    pub(crate) fn mean_into(&self, picture: &Picture, out: &mut [u8], pitch: usize) -> bool {
        let area = picture.size.map(|side| side as usize);
        let pixels = picture.pixels.as_chunks::<4>().0;
        let [across, down] = [0, 1].map(|axis| {
            let side = |edges: &[u32; 4]| [axis, axis + 2].map(|i| f32::from_bits(edges[i]));
            let sides = (side(&self.shape), side(&self.whole));
            weights(self.size[axis], sides, picture.size[axis])
        });
        if picture.is_opaque() {
            let lines = |lines: Range<usize>| {
                let bytes = lines.start * area[0] * 4..lines.end * area[0] * 4;
                Cow::Borrowed(&picture.pixels[bytes])
            };
            mean::<_, { SHIFT - 8 }>(lines, area[0], &across, &down, out, pitch);
        } else {
            let multiplied = |lines: Range<usize>| -> Cow<[u16]> {
                let lines = &pixels[lines.start * area[0]..lines.end * area[0]];
                let mut parts = vec![0u16; lines.len() * 4];
                for (to, &[red, green, blue, alpha]) in
                    parts.as_chunks_mut::<4>().0.iter_mut().zip(lines)
                {
                    let alpha = u16::from(alpha);
                    let part = |c: u8| {
                        let whole = u16::from(c) * alpha;
                        // The nearest to a 255th of it, without a division.
                        let near = whole + 128;
                        whole + ((near + (near >> 8)) >> 8)
                    };
                    *to = [part(red), part(green), part(blue), alpha << 8];
                }
                parts.into()
            };
            mean::<_, SHIFT>(multiplied, area[0], &across, &down, out, pitch);
        }
        let mut rows = out.chunks(pitch).take(down.len());
        rows.all(|pixels| is_opaque(pixels[..across.len() * 4].as_chunks::<4>().0))
    }
}

/// The whole of a mean.
const ONE: u32 = 1 << SHIFT;
const SHIFT: u32 = 14;

/// How many rows are weighted across at a time, and how many columns are kept before they go to them.
const ROWS: usize = 16;

/// The weighted means of a picture `width` pixels wide, down and then across. `lines` gives rows of
/// it. A sum down, shifted right by `BY`, is 256 times a channel of the result.
#[inline(always)]
fn mean<'a, T: Copy + Into<u32> + 'a, const BY: u32>(
    lines: impl Fn(Range<usize>) -> Cow<'a, [T]>,
    width: usize,
    across: &[Weights],
    down: &[Weights],
    out: &mut [u8],
    pitch: usize,
) where
    [T]: ToOwned<Owned = Vec<T>>,
{
    let shown = across.iter().filter(|column| !column.parts.is_empty());
    let first = shown.clone().map(|column| column.first).min().unwrap_or(0);
    let end = shown.map(|column| column.first + column.parts.len()).max();
    let end = end.unwrap_or(first);
    let taken = 4 * (end - first);
    let mut sums = vec![0u32; taken];
    let mut row = vec![0u16; taken];
    let mut weighed = vec![[[0u16; 4]; ROWS]; end - first];
    for (rows, out) in down.chunks(ROWS).zip(out.chunks_mut(pitch * ROWS)) {
        let used = rows.iter().filter(|row| !row.parts.is_empty());
        let top = used.clone().map(|row| row.first).min().unwrap_or(0);
        let bottom = used.map(|row| row.first + row.parts.len()).max();
        let picture = lines(top..bottom.unwrap_or(top));
        for (at, Weights { first: line, parts }) in rows.iter().enumerate() {
            if parts.is_empty() {
                row.fill(0);
            } else {
                let lines = picture[(line - top) * width * 4..].chunks(width * 4);
                let lines = lines.map(|line| &line[first * 4..][..taken]);
                add(
                    &mut sums,
                    1 << (BY - 1),
                    parts,
                    lines,
                    |sum| (sum >> BY) as u16,
                    &mut row,
                );
            }
            for (pixel, sum) in weighed.iter_mut().zip(row.as_chunks::<4>().0) {
                pixel[at] = *sum;
            }
        }
        for (x, columns) in across.chunks(ROWS).enumerate() {
            // Sixteen columns are a few cache lines, which go to their rows at once.
            let mut square = [[[0u8; 4]; ROWS]; ROWS];
            for (x, column) in columns.iter().enumerate() {
                let parts = &column.parts;
                if parts.is_empty() {
                    continue;
                }
                let from = weighed[column.first - first..].iter();
                let from = from.map(|pixels| pixels.as_flattened());
                let (mut sums, mut bytes) = ([0; 4 * ROWS], [0; 4 * ROWS]);
                add(
                    &mut sums,
                    1 << (SHIFT + 7),
                    parts,
                    from,
                    |sum| (sum >> (SHIFT + 8)) as u8,
                    &mut bytes,
                );
                for (row, pixel) in square.iter_mut().zip(bytes.as_chunks::<4>().0) {
                    row[x] = *pixel;
                }
            }
            for (row, pixels) in out.chunks_mut(pitch).zip(&square).take(rows.len()) {
                let row = &mut row[x * ROWS * 4..][..columns.len() * 4];
                row.copy_from_slice(pixels[..columns.len()].as_flattened());
            }
        }
    }
}

/// Adds the weighted values of `lines` to `from`, and gives `out` what `end` makes of each sum. It takes four
/// lines at a time, whose values a processor weighs side by side. `sums` is room for those of more lines.
#[inline(always)]
fn add<'a, T: Copy + Into<u32> + 'a, U>(
    sums: &mut [u32],
    from: u32,
    parts: &[u16],
    mut lines: impl Iterator<Item = &'a [T]>,
    end: impl Fn(u32) -> U,
    out: &mut [U],
) {
    let mut line = || lines.next().expect("a line for each part");
    let (fours, rest) = parts.split_at((parts.len() - 1) / 4 * 4);
    for (four, parts) in fours.as_chunks::<4>().0.iter().enumerate() {
        let lines = [line(), line(), line(), line()].map(|line| &line[..sums.len()]);
        for (at, sum) in sums.iter_mut().enumerate() {
            let before = if four == 0 { from } else { *sum };
            *sum = before + weighed(parts, &lines, at);
        }
    }
    match fours.is_empty() {
        true => finish(rest, line, |_| from, end, out),
        false => finish(rest, line, |at| sums[at], end, out),
    }
}

/// Adds the last one to four lines to what `before` gives for each place.
#[inline(always)]
fn finish<'a, T: Copy + Into<u32> + 'a, U>(
    parts: &[u16],
    mut line: impl FnMut() -> &'a [T],
    before: impl Fn(usize) -> u32,
    end: impl Fn(u32) -> U,
    out: &mut [U],
) {
    match *parts {
        [a] => last([a], [line()], before, end, out),
        [a, b] => last([a, b], [line(), line()], before, end, out),
        [a, b, c] => last([a, b, c], [line(), line(), line()], before, end, out),
        [a, b, c, d] => {
            let lines = [line(), line(), line(), line()];
            last([a, b, c, d], lines, before, end, out);
        }
        _ => unreachable!("one to four parts are left"),
    }
}

#[inline(always)]
fn last<T: Copy + Into<u32>, U, const N: usize>(
    parts: [u16; N],
    lines: [&[T]; N],
    before: impl Fn(usize) -> u32,
    end: impl Fn(u32) -> U,
    out: &mut [U],
) {
    let lines = lines.map(|line| &line[..out.len()]);
    for (at, out) in out.iter_mut().enumerate() {
        *out = end(before(at) + weighed(&parts, &lines, at));
    }
}

#[inline(always)]
fn weighed<T: Copy + Into<u32>, const N: usize>(
    parts: &[u16; N],
    lines: &[&[T]; N],
    at: usize,
) -> u32 {
    let mut sum = 0;
    for (part, line) in parts.iter().zip(lines) {
        sum += u32::from(*part) * line[at].into();
    }
    sum
}

/// What a pixel of a raster shows along one axis: a part of each picture pixel from `first`.
struct Weights {
    first: usize,
    parts: Vec<u16>,
}

/// The weights of `count` raster pixels, where a box and the whole picture, of `pixels`
/// pixels, have these start and end edges. They sum to how much of the box's part of the
/// raster pixel the picture reaches, in parts of [`ONE`]. The box's own coverage is the renderer's to apply.
fn weights(count: u32, (shape, whole): ([f32; 2], [f32; 2]), pixels: u32) -> Vec<Weights> {
    let step = pixels as f32 / (whole[1] - whole[0]);
    let reach = step.max(1.);
    let weight = |at: u32| {
        let from = (at as f32).max(shape[0]);
        let to = (at as f32 + 1.).min(shape[1]);
        let shown = (to.min(whole[1]) - from.max(whole[0])) / (to - from);
        if shown.is_nan() || shown <= 0. {
            return Weights {
                first: 0,
                parts: vec![],
            };
        }
        let centre = (at as f32 + 0.5 - whole[0]) * step;
        let first = ((centre - reach).floor().max(0.) as u32).min(pixels - 1);
        let end = ((centre + reach).ceil().max(0.) as u32).clamp(first + 1, pixels);
        let near = |pixel: u32| (reach - (pixel as f32 + 0.5 - centre).abs()).max(0.);
        let sum: f32 = (first..end).map(near).sum();
        // Each part ends at the rounded sum of those before it and itself, so that together they
        // are all that is shown.
        let (mut before, mut given) = (0., 0);
        let parts = (first..end).map(|pixel| {
            before += near(pixel);
            let part = match sum > 0. {
                true => before / sum,
                // Past the picture's edge, its nearest pixel.
                false => 1.,
            };
            let to = (part * shown * ONE as f32 + 0.5) as u16;
            to - std::mem::replace(&mut given, to)
        });
        let mut parts: Vec<u16> = parts.collect();
        // Most of the outer pixels have a part that rounds to nothing.
        let end = parts.iter().rposition(|part| *part > 0);
        parts.truncate(end.map_or(0, |last| last + 1));
        let none = parts.iter().take_while(|part| **part == 0).count();
        parts.drain(..none);
        Weights {
            first: first as usize + none,
            parts,
        }
    };
    (0..count).map(weight).collect()
}

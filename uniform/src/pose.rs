//! A box that a transform turns, scales or moves. It is a page of its own, which is drawn upright into a
//! texture, and the page around it shows that as a picture (LLP 1172.023.007 D19).
use crate::render::{append, program};
use exact_gpu_device::*;

pub const POSE_WGSL: &str = include_str!("pose.wgsl");

const UNIFORM: u64 = 48;
/// Keeps edges far from the end of their type.
const FAR: f64 = (1 << 28) as f64;
/// How near to whole a place counts as whole, in pixels.
const NEAR: f64 = 1. / 256.;

/// `x` and `y` of a place become `a·x + c·y + e` and `b·x + d·y + f`, as with CSS's `matrix(a, b, c, d, e, f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose(pub [f64; 6]);

impl Pose {
    pub fn moved([x, y]: [f64; 2]) -> Self {
        Self([1., 0., 0., 1., x, y])
    }

    pub fn scaled(by: f64) -> Self {
        Self([by, 0., 0., by, 0., 0.])
    }

    pub fn at(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d, e, f] = self.0;
        [a * x + c * y + e, b * x + d * y + f]
    }

    /// This one after `first`.
    pub fn after(self, first: Self) -> Self {
        let [a, b, c, d, e, f] = first.0;
        let [x, y] = self.at([0.; 2]);
        let [right, down] = [[a, b], [c, d]].map(|to| self.at(to));
        let [e, f] = self.at([e, f]);
        Self([right[0] - x, right[1] - y, down[0] - x, down[1] - y, e, f])
    }

    /// The way back. None for one that leaves no area.
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let area = a * d - b * c;
        let [a, b, c, d] = [d / area, -b / area, -c / area, a / area];
        let back = [a, b, c, d, -a * e - c * f, -b * e - d * f];
        back.iter()
            .all(|part| part.is_finite())
            .then_some(Self(back))
    }

    /// The whole pixels around where a box goes.
    pub fn around(self, [left, top, right, bottom]: [i32; 4]) -> [i32; 4] {
        let corners = [[left, top], [right, top], [left, bottom], [right, bottom]];
        let corners = corners.map(|corner| self.at(corner.map(f64::from)));
        std::array::from_fn(|edge| {
            let sides = corners.iter().map(|corner| corner[edge % 2]);
            // A turn can leave a whole edge just beyond itself.
            let whole = match edge {
                0 | 1 => (sides.fold(f64::MAX, f64::min) + NEAR).floor(),
                _ => (sides.fold(f64::MIN, f64::max) - NEAR).ceil(),
            };
            whole.clamp(-FAR, FAR) as i32
        })
    }

    /// How many whole pixels it moves everything, if that is all it does.
    pub fn shift(self) -> Option<[i32; 2]> {
        let [a, b, c, d, e, f] = self.0;
        let whole = |place: f64| (place - place.round()).abs() < NEAR && place.abs() < FAR;
        // Over the widest texture this is less than a pixel's 256th.
        let same = [a - 1., b, c, d - 1.];
        let same = same.iter().all(|part| part.abs() < NEAR / 16384.);
        (same && whole(e) && whole(f)).then(|| [e, f].map(|place| place.round() as i32))
    }

    /// How dense the page is to be drawn upright: how many of its pixels are for one of the page around it.
    /// `rests` says that the box will not have another size in the next frame. One that is turned has
    /// twice as many, so that its letters are not blurred. One that grows is not drawn again for each size.
    pub fn density(self, rests: bool) -> f64 {
        let [a, b, c, d, ..] = self.0;
        let by = a.hypot(b).max(c.hypot(d));
        let turned = [a.min(d), b.abs().max(c.abs())];
        let by = match turned[0] <= 0. || turned[1] > by / 1024. {
            true => by * 2.,
            false => by,
        };
        let by = if rests { by } else { by.log2().ceil().exp2() };
        by.clamp(LEAST, MOST)
    }
}

/// The least and most of that.
const LEAST: f64 = 1. / 64.;
const MOST: f64 = 32.;

/// Draws a texture under a pose. Its handles of each kind are from `first` on.
pub struct Poser {
    key: ShaderKey,
    format: Format,
    first: u32,
}

impl Poser {
    /// `key` names [`POSE_WGSL`] baked for the device, and `format` is the targets'.
    pub fn new(key: ShaderKey, format: Format, first: u32) -> Self {
        Self { key, format, first }
    }

    fn handle<K>(&self) -> Handle<K> {
        Handle::new(self.first, 1)
    }

    /// Makes what every pose needs.
    pub fn create(&self, frame: &mut Frame) {
        let bindings = [
            (Stages::Fragment, BindingKind::Uniform),
            (Stages::Fragment, BindingKind::Texture),
        ];
        let drawn = ColorTarget {
            format: self.format,
            blend: None,
            write_mask: 15,
        };
        let drawn = [("vs_pose", "fs_pose", drawn)];
        program(frame, self.first, self.key, &bindings, drawn);
    }

    /// Makes what a texture that is to be drawn needs. The handle `index` names it, and its view too, and
    /// from then on a buffer and a bind group.
    pub fn bind(&self, frame: &mut Frame, index: u32) {
        let buffer = BufferDesc {
            size: UNIFORM,
            usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        };
        let resources = [
            BindingResource::Buffer(Handle::new(index, 1), 0, UNIFORM),
            BindingResource::Texture(Handle::new(index, 1)),
        ];
        let bindings = (0..).zip(resources);
        let bindings = bindings.map(|(binding, resource)| Binding { binding, resource });
        frame.commands.extend([
            Command::CreateBuffer(Handle::new(index, 1), buffer),
            Command::CreateBindGroup(Handle::new(index, 1), self.handle(), bindings.collect()),
        ]);
    }

    /// Fills the target `into` of a size with the page that the texture `index` has. `edges` are those of
    /// that texture's part of the page, `corner` is the place in the page around it that the target's left
    /// top corner shows, and `pose` goes from the page to the one around it.
    pub fn draw(
        &self,
        frame: &mut Frame,
        (index, edges): (u32, [i32; 4]),
        (into, size, corner): (Handle<TextureView>, [u32; 2], [i32; 2]),
        pose: Pose,
    ) {
        let Some(back) = pose.inverse() else {
            return;
        };
        let [left, top, right, bottom] = edges.map(f64::from);
        let [x, y] = back.at(corner.map(f64::from));
        let [a, b, c, d, ..] = back.0;
        let [width, height] = size.map(f64::from);
        let numbers = [
            [width, height],
            [right - left, bottom - top],
            [x - left, y - top],
            [a, b],
            [c, d],
            [0.; 2],
        ];
        let numbers = numbers.as_flattened().iter();
        let bytes: Vec<u8> = numbers.flat_map(|n| (*n as f32).to_le_bytes()).collect();
        let bytes = append(frame, &bytes);
        let all = |end| Span { start: 0, end };
        frame.commands.extend([
            Command::WriteBuffer {
                buffer: Handle::new(index, 1),
                offset: 0,
                bytes,
            },
            Command::BeginRenderPass(PassDesc {
                colors: vec![ColorAttachment {
                    view: into,
                    resolve: None,
                    load: ColorLoad::Clear([0.; 4].map(Scalar::new)),
                    store: Store::Store,
                }],
                depth: None,
                reads: vec![Handle::new(index, 1)],
                pass: 0,
            }),
            Command::SetPipeline(self.handle()),
            Command::SetBindGroup(0, Handle::new(index, 1)),
            Command::Draw(all(4), all(1)),
            Command::EndRenderPass,
        ]);
    }
}

#[cfg(test)]
#[path = "pose_tests.rs"]
mod tests;

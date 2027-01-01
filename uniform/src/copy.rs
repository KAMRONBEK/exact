//! Draws what a texture has: the content of a scroller that is pulled past its end, as Android stretches
//! it, and what of the last frame only moved (LLP 1172.023.007 D17).
use crate::{
    again::Again,
    render::{append, over, program},
};
use exact_gpu_device::*;

pub const COPY_WGSL: &str = include_str!("copy.wgsl");

/// After how many frames without a stretch the texture for one is let go of.
const LINGERS: u32 = 60;
/// What each of three draws reads of the buffer: that of a stretch or of what moved, and those of two pages. Each begins at a
/// multiple of the second number.
const UNIFORM: u64 = 112;
const ALIGNED: u64 = 256;
/// The pipelines, from the first handle on.
const STRETCH: u32 = 0;
const MOVED: u32 = 1;
pub(crate) const PREVIEW: u32 = 2;

/// How a scroller is stretched, in device pixels of the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub node: u32,
    pub corner: [f32; 2],
    pub size: [f32; 2],
    /// How much is added to the scale of its content at its left and its top, or below 0 at its right
    /// and its bottom.
    pub by: [f32; 2],
    /// The left, top, right and bottom of what shows of it.
    pub clip: [i32; 4],
    /// Whether the frame before stretched the same content, which is then not drawn again.
    pub again: bool,
}

/// What copies from textures. Its handles are from `first` on, and none is used twice.
pub struct Copier {
    key: ShaderKey,
    format: Format,
    first: u32,
    next: u32,
    texture: Option<(u32, Size)>,
    unused: u32,
    /// The textures that have the pages of a [`crate::Card`], and the left, top, right and bottom of each in it.
    pub(crate) pages: [Option<((u32, Size), [f32; 4])>; 2],
}

impl Copier {
    /// `key` names [`COPY_WGSL`] baked for the device, and `format` is the target's.
    pub fn new(key: ShaderKey, format: Format, first: u32) -> Self {
        Self {
            key,
            format,
            first,
            next: first,
            texture: None,
            unused: 0,
            pages: [None; 2],
        }
    }

    fn handle<K>(&self) -> Handle<K> {
        Handle::new(self.first, 1)
    }

    /// Says that a frame has no stretch.
    pub(crate) fn rest(&mut self, frame: &mut Frame) {
        self.unused += 1;
        if self.unused == LINGERS {
            self.let_go(frame);
        }
    }

    /// Lets go of the texture that has the stretched content. The next stretch draws that again.
    pub fn let_go(&mut self, frame: &mut Frame) {
        if let Some((index, _)) = self.texture.take() {
            crate::render::destroy(frame, index);
        }
    }

    /// Adds to a frame what a pass needs that draws the stretched content of `size`: gives the texture
    /// that has the content by then, and the commands of that pass. It has it already if `pull` is again.
    pub(crate) fn stretch(
        &mut self,
        frame: &mut Frame,
        size: Size,
        pull: &Pull,
    ) -> (u32, [Command; 3]) {
        self.create(frame);
        self.unused = 0;
        let index = self.made(frame, self.texture, size, 0);
        self.texture = Some((index, size));
        self.write_copy(frame, size, [pull.corner, pull.size, pull.by], pull.clip);
        (index, self.draw(STRETCH, index))
    }

    /// Gives the texture `before` if that has the size, or makes one in its place.
    pub(crate) fn made(
        &mut self,
        frame: &mut Frame,
        before: Option<(u32, Size)>,
        size: Size,
        slot: usize,
    ) -> u32 {
        match before {
            Some((index, made)) if made == size => index,
            before => {
                if let Some((index, _)) = before {
                    crate::render::destroy(frame, index);
                }
                self.next += 1;
                self.texture(frame, self.next, size, slot);
                self.next
            }
        }
    }

    /// Adds to a frame what a pass needs that draws again what the texture `from` of `size` has, which
    /// [`Self::bind`] was given, and gives the commands of that pass.
    pub(crate) fn again(
        &mut self,
        frame: &mut Frame,
        size: Size,
        again: &Again,
        from: u32,
    ) -> [Command; 3] {
        let by = again.by.map(|by| by as f32);
        self.write_copy(frame, size, [[0.; 2], [0.; 2], by], again.clip);
        self.draw(MOVED, from)
    }

    /// Lets later frames draw again what a texture has, which has the same handle as its view. So has
    /// the bind group that this makes, which the host destroys with them.
    pub fn bind(&mut self, frame: &mut Frame, index: u32) {
        self.create(frame);
        self.group(frame, index, 0);
    }

    fn write_copy(&self, frame: &mut Frame, size: Size, numbers: [[f32; 2]; 3], clip: [i32; 4]) {
        let screen = [size.width, size.height].map(|side| side as f32);
        let clip = clip.map(|edge| edge as f32);
        let numbers = screen.iter().chain(numbers.as_flattened()).chain(&clip);
        self.write(frame, 0, &numbers.copied().collect::<Vec<_>>());
    }

    pub(crate) fn write(&self, frame: &mut Frame, slot: usize, numbers: &[f32]) {
        let bytes = numbers.iter().flat_map(|number| number.to_le_bytes());
        let bytes = append(frame, &bytes.collect::<Vec<u8>>());
        frame.commands.push(Command::WriteBuffer {
            buffer: self.handle(),
            offset: slot as u64 * ALIGNED,
            bytes,
        });
    }

    pub(crate) fn draw(&self, pipeline: u32, from: u32) -> [Command; 3] {
        let all = |end| Span { start: 0, end };
        [
            Command::SetPipeline(Handle::new(self.first + pipeline, 1)),
            Command::SetBindGroup(0, Handle::new(from, 1)),
            Command::Draw(all(4), all(1)),
        ]
    }

    fn texture(&self, frame: &mut Frame, index: u32, size: Size, slot: usize) {
        let desc = TextureDesc {
            size,
            format: self.format,
            usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::TEXTURE_BINDING,
            samples: SampleCount::One,
            layers: 0,
        };
        frame.commands.extend([
            Command::CreateTexture(Handle::new(index, 1), desc),
            Command::CreateTextureView(Handle::new(index, 1), Handle::new(index, 1)),
        ]);
        self.group(frame, index, slot);
    }

    fn group(&self, frame: &mut Frame, index: u32, slot: usize) {
        let resources = [
            BindingResource::Buffer(self.handle(), slot as u64 * ALIGNED, UNIFORM),
            BindingResource::Texture(Handle::new(index, 1)),
            BindingResource::Sampler(self.handle()),
        ];
        let bindings = (0..).zip(resources);
        let bindings = bindings.map(|(binding, resource)| Binding { binding, resource });
        let made =
            Command::CreateBindGroup(Handle::new(index, 1), self.handle(), bindings.collect());
        frame.commands.push(made);
    }

    /// Makes what every copy needs, once. The first frame that copies does it otherwise.
    pub fn create(&mut self, frame: &mut Frame) {
        if self.next != self.first {
            return;
        }
        self.next += 1;
        let kinds = [
            (Stages::VertexFragment, BindingKind::Uniform),
            (Stages::Fragment, BindingKind::Texture),
            (Stages::Fragment, BindingKind::Sampler),
        ];
        frame.commands.extend([
            Command::CreateBuffer(
                self.handle(),
                BufferDesc {
                    size: 2 * ALIGNED + UNIFORM,
                    usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
                },
            ),
            Command::CreateSampler(
                self.handle(),
                SamplerDesc {
                    address: AddressMode::ClampToEdge,
                    mag: Filter::Linear,
                    min: Filter::Linear,
                    mipmap: Filter::Nearest,
                    compare: None,
                },
            ),
        ]);
        let moved = ColorTarget {
            blend: None,
            ..over(self.format)
        };
        // In the order of their handles.
        let drawn = [
            ("vs_copy", "fs_stretch", over(self.format)),
            ("vs_copy", "fs_moved", moved),
            ("vs_preview", "fs_preview", over(self.format)),
        ];
        program(frame, self.first, self.key, &kinds, drawn);
    }
}

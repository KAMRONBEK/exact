//! One GPU of this machine, and a page drawn on it into bytes.
use exact_gpu_device::*;
use exact_uniform::{
    Again, Card, Copier, Page, Picture, Pull, Renderer, Shows, Stand, Stood, Tiles, Whole, again,
};
#[cfg(not(target_os = "android"))]
use exact_uniform::{COPY_WGSL, PAGE_WGSL, vertex_layout};

#[path = "../../../../gpu/measurements/readback.rs"]
mod readback;

/// A device, and the keys of [`PAGE_WGSL`] and [`COPY_WGSL`].
#[cfg(target_os = "macos")]
pub fn open() -> (exact_gpu_metal::MetalDevice, [ShaderKey; 2]) {
    let target = exact_gpu_metal::target();
    let math = exact_gpu_manifest::MetalMathMode::Safe;
    let bake = |wgsl, layout| exact_gpu_bake::bake_metal(wgsl, layout, target, math).unwrap();
    let shaders = [bake(PAGE_WGSL, &[vertex_layout()]), bake(COPY_WGSL, &[])];
    let mut device = exact_gpu_metal::MetalDevice::new(Capabilities::BASE_INSTANCE).unwrap();
    let keys = shaders.each_ref().map(|shader| shader.reflection.key);
    device.register_shaders(shaders.into()).unwrap();
    (device, keys)
}

#[cfg(target_os = "windows")]
fn open() -> (exact_gpu_d3d11::D3d11Device, [ShaderKey; 2]) {
    use exact_gpu_d3d11::{D3d11Device, compile};
    let bake = |wgsl, layout| exact_gpu_bake::bake_dxbc(wgsl, &[layout], compile).unwrap();
    let shaders = [bake(PAGE_WGSL, &[vertex_layout()]), bake(COPY_WGSL, &[])];
    let keys = shaders.each_ref().map(|shader| shader.reflection.key);
    let mut device = D3d11Device::open(false).unwrap();
    eprintln!("drawing on {:?}", device.adapter());
    device.register_shaders(shaders.into()).unwrap();
    (device, keys)
}

#[cfg(target_os = "linux")]
fn open() -> (exact_gpu_vulkan::VulkanDevice, [ShaderKey; 2]) {
    let validator = std::env::var_os("EXACT_SPIRV_VAL").unwrap_or_else(|| "spirv-val".into());
    let validator = exact_gpu_bake::SpirvValidator::open(validator).unwrap();
    let bake = |wgsl, layout| exact_gpu_bake::bake_vulkan(wgsl, &[layout], &validator).unwrap();
    let mut shaders = [bake(PAGE_WGSL, &[vertex_layout()]), bake(COPY_WGSL, &[])];
    let keys = shaders.each_ref().map(|shader| shader.reflection.key);
    shaders.sort_by_key(|shader| shader.reflection.key);
    let bundle = exact_gpu_manifest::encode_vulkan_manifest(&shaders).unwrap();
    // The executor admits only the bundle whose digest it was built with.
    let digest = exact_gpu_manifest::sha256(&bundle)
        .map(|b| format!("{b:02x}"))
        .concat();
    assert_eq!(
        include_str!("../vulkan.sha256").trim(),
        digest,
        "the shader changed; fix: write the digest on the right to uniform/checks/tests/vulkan.sha256"
    );
    (admit(&bundle), keys)
}

/// With the shaders that Android's library is built with.
#[cfg(target_os = "android")]
fn open() -> (exact_gpu_vulkan::VulkanDevice, [ShaderKey; 2]) {
    let bundle = exact_uniform_android::MANIFEST;
    let shaders = exact_gpu_manifest::decode_vulkan_manifest(bundle).unwrap();
    let key = |entry: &str| {
        let shaders = shaders.iter().map(|shader| &shader.reflection);
        let mut has = shaders.filter(|it| it.entries.iter().any(|it| it.name == entry));
        has.next().unwrap().key
    };
    let keys = [key("fs_core"), key("vs_copy")];
    (admit(bundle), keys)
}

/// A device that draws with the shaders of `bundle`.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn admit(bundle: &[u8]) -> exact_gpu_vulkan::VulkanDevice {
    let mut device =
        exact_gpu_vulkan::VulkanDevice::for_readback(Capabilities::BASE_INSTANCE).unwrap();
    eprintln!("drawing on {}", device.name());
    device.register_manifest(bundle).unwrap();
    device
}

#[cfg(target_os = "macos")]
type Gpu = exact_gpu_metal::MetalDevice;
#[cfg(any(target_os = "android", target_os = "linux"))]
type Gpu = exact_gpu_vulkan::VulkanDevice;
#[cfg(target_os = "windows")]
type Gpu = exact_gpu_d3d11::D3d11Device;

pub struct Screen {
    device: Gpu,
    renderer: Renderer,
    /// Numbers textures and submissions, which are never used twice.
    next: u32,
}

impl Screen {
    pub fn open() -> Self {
        let (device, [key, _]) = open();
        Self {
            device,
            renderer: Renderer::new(key, Format::Rgba8Unorm, 1).on(Capabilities::BASE_INSTANCE),
            // Above the handles that the renderer takes.
            next: 4096,
        }
    }

    /// The page's pixels over a background, as rows of red, green, blue and alpha, with each
    /// scroller's content moved by what `scrolled` gives.
    pub fn draw(
        &mut self,
        [width, height]: [u32; 2],
        background: [u8; 3],
        page: &Page,
        pictures: &[Picture],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Vec<u8> {
        let (texture, view) = (Handle::new(self.next, 1), Handle::new(self.next, 1));
        let size = Size { width, height };
        let mut frame = Frame {
            bytes: vec![],
            commands: vec![
                Command::CreateTexture(
                    texture,
                    TextureDesc {
                        size,
                        format: Format::Rgba8Unorm,
                        usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
                        samples: SampleCount::One,
                        layers: 0,
                    },
                ),
                Command::CreateTextureView(view, texture),
            ],
        };
        let mut submit = |frame: &Frame| {
            let id = SubmissionId(self.next.into());
            self.next += 1;
            readback::run(&mut self.device, id, frame)
        };
        submit(&frame);
        self.renderer.show(page).unwrap();
        for key in self.renderer.wanted(size, &scrolled) {
            self.renderer
                .give(key, key.resample(&pictures[key.picture as usize]));
        }
        frame = self.renderer.draw(view, size, background, scrolled);
        frame
            .commands
            .push(Command::ReadTexture { texture, into: 1 });
        submit(&frame)
    }
}

/// A page and the boxes in it that have pages of their own, drawn as one frame.
pub struct Pages {
    device: Gpu,
    keys: [ShaderKey; 2],
    next: u32,
}

impl Pages {
    pub fn open() -> Self {
        let (device, keys) = open();
        let next = 1 << 20;
        Self { device, keys, next }
    }

    /// `page` with each of `parts`, by its node, in its place, as frames that follow one another: the
    /// pixels of each, and what of them the frame before had. None where a rounded box cuts a part.
    pub fn draw(
        &mut self,
        [width, height]: [u32; 2],
        background: [u8; 3],
        page: &Page,
        parts: &[(u32, Page)],
        pictures: &[Picture],
        frames: &[Step],
    ) -> Option<Vec<(Vec<u8>, Option<Again>)>> {
        // No two of them, nor two calls, share a handle.
        let mut next = || {
            self.next += 1 << 10;
            self.next
        };
        let mut of = |page: &Page| {
            let mut tiles = Tiles::new(
                Renderer::new(self.keys[0], Format::Rgba8Unorm, next())
                    .on(Capabilities::BASE_INSTANCE),
            );
            tiles.show(page).unwrap();
            tiles
        };
        let mut tiles = of(page);
        let mut parts: Vec<_> = parts.iter().map(|(node, page)| (*node, of(page))).collect();
        let mut copier = Copier::new(self.keys[1], Format::Rgba8Unorm, next());
        let size = Size { width, height };
        let screen = [0, 0, width as i32, height as i32];
        // Each frame is drawn into one of two textures, and can copy from the other.
        let buffers = [next(), next()];
        let desc = TextureDesc {
            size,
            format: Format::Rgba8Unorm,
            usage: TextureUsage::RENDER_ATTACHMENT
                | TextureUsage::TEXTURE_BINDING
                | TextureUsage::COPY_SRC,
            samples: SampleCount::One,
            layers: 0,
        };
        let mut start = Frame {
            commands: vec![],
            bytes: vec![],
        };
        for at in buffers {
            let (texture, view) = (Handle::new(at, 1), Handle::new(at, 1));
            let made = [
                Command::CreateTexture(texture, desc.clone()),
                Command::CreateTextureView(view, texture),
            ];
            start.commands.extend(made);
            copier.bind(&mut start, at);
        }
        let mut submit = |frame: &Frame| {
            self.next += 1;
            readback::run(&mut self.device, SubmissionId(self.next.into()), frame)
        };
        submit(&start);
        let mut before: Vec<Stand> = vec![];
        let mut pulled = false;
        let mut out = vec![];
        // The first frame asks for the pictures.
        for (nth, Step { scrolled, pull }) in frames.iter().take(1).chain(frames).enumerate() {
            let places = tiles.places([0; 2], screen, scrolled);
            if places.iter().any(|place| place.round.is_some()) {
                return None;
            }
            let mut pages = vec![(&tiles, [0; 2], screen)];
            for place in &places {
                let (_, part) = parts.iter().find(|(node, _)| *node == place.node)?;
                pages.push((part, place.offset, place.clip));
            }
            let stand = |(page, at, clip): &(&Tiles, _, _)| page.stand(size, *at, *clip, scrolled);
            let stands: Vec<Stand> = pages.iter().map(stand).collect();
            let stood = pages
                .iter()
                .zip(&stands)
                .enumerate()
                .map(|(at, ((page, ..), now))| Stood {
                    page,
                    now,
                    was: before.get(at),
                });
            let copies = again(size, &stood.collect::<Vec<_>>(), &[]);
            let mut whole = Whole::new(size, background, &mut tiles);
            let pulls = pull.is_some();
            match (pull, copies) {
                (Some(pull), copies) => {
                    let again = pulled && copies.is_some_and(|copies| copies.is_all(size));
                    whole.stretch(Pull { again, ..*pull });
                }
                (None, Some(copies)) if !pulled => whole.copy(copies, buffers[(nth + 1) % 2]),
                _ => {}
            }
            (before, pulled) = (stands, pulls);
            let (mut spans, wanted) = tiles.whole(&mut whole, [0; 2], screen, scrolled);
            let give = |tiles: &mut Tiles, wanted: Vec<exact_uniform::RasterKey>| {
                for key in wanted {
                    tiles.give(key, key.resample(&pictures[key.picture as usize]));
                }
            };
            give(&mut tiles, wanted);
            for (over, place) in places.iter().enumerate() {
                tiles.draw(&mut whole, &mut spans, over);
                whole.hold(spans.holds(over));
                let (_, part) = parts.iter_mut().find(|(node, _)| *node == place.node)?;
                let (mut inner, wanted) =
                    part.whole(&mut whole, place.offset, place.clip, scrolled);
                give(part, wanted);
                part.draw(&mut whole, &mut inner, 0);
                whole.hold(false);
            }
            tiles.draw(&mut whole, &mut spans, places.len());
            let shows = buffers[nth % 2];
            let mut frame = whole.finish(Handle::new(shows, 1), &mut copier);
            let read = Command::ReadTexture {
                texture: Handle::new(shows, 1),
                into: 1,
            };
            frame.commands.push(read);
            let pixels = submit(&frame);
            if nth > 0 {
                out.push((pixels, copies));
            }
        }
        Some(out)
    }

    /// Two pages without pictures, first the one beneath, which are each drawn once and then show as `frames` say. Each has a
    /// box, and the one beneath stays in its own. Only Android shows pages like this. On Windows there are none, as
    /// Direct3D 11 takes no constants from the middle of a buffer.
    pub fn cards(
        &mut self,
        [width, height]: [u32; 2],
        pages: [(&Page, [f32; 4]); 2],
        frames: &[[Card; 2]],
    ) -> Vec<Vec<u8>> {
        if cfg!(windows) {
            return vec![];
        }
        let mut next = || {
            self.next += 1 << 10;
            self.next
        };
        let (size, all) = (Size { width, height }, [0, 0, width as i32, height as i32]);
        let mut copier = Copier::new(self.keys[1], Format::Rgba8Unorm, next());
        let target = next();
        let desc = TextureDesc {
            size,
            format: Format::Rgba8Unorm,
            usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
            samples: SampleCount::One,
            layers: 0,
        };
        let mut frame = Frame::default();
        frame.commands.extend([
            Command::CreateTexture(Handle::new(target, 1), desc),
            Command::CreateTextureView(Handle::new(target, 1), Handle::new(target, 1)),
        ]);
        for (nth, (page, edges)) in pages.into_iter().enumerate() {
            let mut tiles = Tiles::new(
                Renderer::new(self.keys[0], Format::Rgba8Unorm, next())
                    .on(Capabilities::BASE_INSTANCE),
            );
            tiles.show(page).unwrap();
            let mut own = Whole::clear(size, frame);
            let into = copier.page(own.frame(), nth, size, edges);
            let (mut spans, _) = tiles.whole(&mut own, [0; 2], all, |_| [0; 2]);
            tiles.draw(&mut own, &mut spans, 0);
            frame = own.end(into);
        }
        let mut shown = vec![];
        for cards in frames {
            let mut whole = Whole::clear(size, std::mem::take(&mut frame));
            for (nth, card) in cards.iter().enumerate() {
                copier.show_page(&mut whole, nth, card, all, nth == 0);
            }
            let mut drawn = whole.finish(Handle::new(target, 1), &mut copier);
            drawn.commands.push(Command::ReadTexture {
                texture: Handle::new(target, 1),
                into: 1,
            });
            self.next += 1;
            let number = SubmissionId(self.next.into());
            shown.push(readback::run(&mut self.device, number, &drawn));
        }
        shown
    }
}

/// How a frame shows a page: how far each scroller's content has moved, and the scroller that is
/// stretched.
pub struct Step<'a> {
    pub scrolled: &'a dyn Fn(u32) -> [i32; 2],
    pub pull: Option<Pull>,
}

/// A page kept as tiles, and put together as a window system does it.
pub struct Window {
    device: Gpu,
    tiles: Tiles,
    next: u32,
    /// How many tiles were drawn.
    pub drawn: usize,
}

impl Window {
    pub fn open() -> Self {
        let (device, [key, _]) = open();
        Self {
            device,
            tiles: Tiles::new(
                Renderer::new(key, Format::Rgba8Unorm, 1).on(Capabilities::BASE_INSTANCE),
            ),
            next: 4096,
            drawn: 0,
        }
    }

    pub fn show(&mut self, page: &Page) {
        self.tiles.show(page).unwrap();
    }

    fn submit(&mut self, frame: &Frame) -> Vec<u8> {
        let id = SubmissionId(self.next.into());
        self.next += 1;
        readback::run(&mut self.device, id, frame)
    }

    /// What the window shows once every tile is drawn, as [`Screen::draw`] gives it.
    pub fn look(
        &mut self,
        [width, height]: [u32; 2],
        background: [u8; 3],
        pictures: &[Picture],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Vec<u8> {
        let size = Size { width, height };
        let layers = loop {
            let (next, mut made) = (&mut self.next, vec![]);
            let plan = self.tiles.plan(
                size,
                Some(background),
                &scrolled,
                &mut |[width, height]: [u32; 2]| {
                    *next += 1;
                    let desc = TextureDesc {
                        size: Size { width, height },
                        format: Format::Rgba8Unorm,
                        usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
                        samples: SampleCount::One,
                        layers: 0,
                    };
                    made.push(Command::CreateTexture(Handle::new(*next, 1), desc));
                    let texture = Handle::new(*next, 1);
                    made.push(Command::CreateTextureView(Handle::new(*next, 1), texture));
                    Handle::new(*next, 1)
                },
            );
            if let Some((number, mut frame)) = plan.frame {
                self.drawn += made.len() / 2;
                frame.commands.splice(0..0, made);
                self.submit(&frame);
                self.tiles.done(number);
            }
            if !plan.busy && plan.wanted.is_empty() {
                break plan.layers;
            }
            for key in plan.wanted {
                self.tiles
                    .give(key, key.resample(&pictures[key.picture as usize]));
            }
        };
        let [red, green, blue] = background;
        let mut out = [red, green, blue, 255].repeat((width * height) as usize);
        for layer in layers {
            for tile in layer.tiles {
                let wide = (tile.edges[2] - tile.edges[0]) as usize;
                let pixels = match tile.shows {
                    Shows::Colour([red, green, blue]) => {
                        let tall = (tile.edges[3] - tile.edges[1]) as usize;
                        [red, green, blue, 255].repeat(wide * tall)
                    }
                    Shows::Drawn(view) => {
                        let texture = Handle::new(view.index, 1);
                        self.submit(&Frame {
                            bytes: vec![],
                            commands: vec![Command::ReadTexture { texture, into: 1 }],
                        })
                    }
                };
                for (at, pixel) in (0..).zip(pixels.chunks(4)) {
                    let x = tile.edges[0] + layer.offset[0] + at % wide as i32;
                    let y = tile.edges[1] + layer.offset[1] + at / wide as i32;
                    let [left, top, right, bottom] = layer.clip;
                    if (left..right).contains(&x) && (top..bottom).contains(&y) {
                        assert!(!tile.opaque || pixel[3] == 255);
                        let part = layer.round.map_or(1., |round| {
                            super::area::covered(&round, [0.; 2], x as u32, y as u32)
                        });
                        let part = (part * 255.).round() as u32;
                        let start = (y as usize * width as usize + x as usize) * 4;
                        let under = &mut out[start..start + 4];
                        let over: [u8; 4] = std::array::from_fn(|channel| {
                            ((u32::from(pixel[channel]) * part + 127) / 255) as u8
                        });
                        for (under, colour) in under.iter_mut().zip(over) {
                            let left = u32::from(*under) * u32::from(255 - over[3]);
                            *under = colour + ((left + 127) / 255) as u8;
                        }
                    }
                }
            }
        }
        out
    }
}

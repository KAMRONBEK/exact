//! A page as tiles in Core Animation's layers, put together by Core Animation.
use super::device::open;
use exact_gpu_device::*;
use exact_uniform::{Page, Picture, Tiles};
use exact_uniform_apple::{
    Lease,
    display::{DISPLAY_WGSL, srgb},
    layers::{Gpu, Layers as Shown},
};
use objc2::{
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGColorSpace};
use objc2_foundation::{NSDictionary, NSString};
use objc2_metal::*;
use objc2_quartz_core::{
    CACurrentMediaTime, CALayer, CARenderer, CATransaction, CATransform3D, kCARendererColorSpace,
    kCARendererMetalCommandQueue,
};
use std::{ptr::NonNull, time::Duration};

pub struct Layers {
    gpu: Gpu,
    /// The page, and what else the GPU draws in the same work, in layers that nothing shows.
    pages: Vec<(Tiles, Shown)>,
    renderer: Retained<CARenderer>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    seen: Retained<ProtocolObject<dyn MTLTexture>>,
    size: [u32; 2],
    /// Whether the GPU reads a picture where the CPU wrote it, as an app's view has it.
    pub lends: bool,
}

impl Layers {
    /// Layers for a white screen of `size` pixels, `scale` of them to a point.
    pub fn open(size: [u32; 2], scale: u32) -> Self {
        Self::on(&srgb(), false, size, scale)
    }

    /// The same on a display with the colours of `space`, and whether tiles are drawn in them.
    pub fn on(space: &CGColorSpace, converted: bool, size: [u32; 2], scale: u32) -> Self {
        let (mut device, [key, _]) = open();
        let target = exact_gpu_metal::target();
        let math = exact_gpu_manifest::MetalMathMode::Safe;
        let display = exact_gpu_bake::bake_metal(DISPLAY_WGSL, &[], target, math).unwrap();
        let shader = display.reflection.key;
        device.register_shaders(vec![display]).unwrap();
        let gpu = MTLCreateSystemDefaultDevice().unwrap();
        let queue = gpu.newCommandQueue().unwrap();
        let [width, height] = size.map(|side| side as usize);
        // SAFETY: The size is not empty, and one level is wanted.
        let wanted = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::RGBA8Unorm,
                width,
                height,
                false,
            )
        };
        wanted.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        wanted.setStorageMode(MTLStorageMode::Shared);
        let seen = gpu.newTextureWithDescriptor(&wanted).unwrap();

        // One unit of `screen` is a pixel, and one of `root` a point.
        let bounds = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
        let (screen, root) = (CALayer::new(), CALayer::new());
        let scale_by = f64::from(scale);
        for (layer, by) in [(&screen, 1.), (&root, scale_by)] {
            layer.setAnchorPoint(CGPoint::ZERO);
            let size = CGSize::new(width as f64 / by, height as f64 / by);
            layer.setBounds(CGRect::new(CGPoint::ZERO, size));
        }
        screen.setBackgroundColor(Some(&CGColor::new_srgb(1., 1., 1., 1.)));
        screen.setSublayerTransform(CATransform3D::new_scale(scale_by, scale_by, 1.));
        screen.addSublayer(&root);
        root.setGeometryFlipped(true);

        // SAFETY: The keys are Core Animation's own, and each value has the type of its key.
        let renderer = unsafe {
            let keys: [&NSString; 2] = [kCARendererColorSpace, kCARendererMetalCommandQueue];
            let values: [&AnyObject; 2] = [space.as_ref(), queue.as_ref()];
            let options = NSDictionary::from_slices(&keys, &values);
            CARenderer::rendererWithMTLTexture_options(
                &seen,
                Some(options.cast_unchecked::<AnyObject, AnyObject>()),
            )
        };
        renderer.setLayer(Some(&screen));
        renderer.setBounds(bounds);
        // From here on `root` is on the screen, where a change to it can start an animation.
        CATransaction::flush();
        let [width, height] = size;
        let mut gpu = Gpu::open(device, [key, shader], Capabilities::default());
        let mut shown = Shown::new(root);
        shown.fit(Size { width, height }, scale_by);
        if converted {
            gpu.show_on(space);
        }
        Self {
            pages: vec![(gpu.tiles(), shown)],
            gpu,
            renderer,
            queue,
            seen,
            size,
            lends: false,
        }
    }

    pub fn show(&mut self, page: &Page) {
        self.pages[0].0.show(page).unwrap();
    }

    /// Draws another page of `size` pixels in the same work.
    pub fn draw_too(&mut self, page: &Page, size: [u32; 2], scale: u32) {
        let (mut tiles, mut shown) = (self.gpu.tiles(), Shown::new(CALayer::new()));
        tiles.show(page).unwrap();
        let [width, height] = size;
        shown.fit(Size { width, height }, scale.into());
        self.pages.push((tiles, shown));
    }

    /// What the layers show once every tile is drawn, as `Screen::draw` gives it.
    pub fn look(&mut self, pictures: &[Picture], scrolled: impl Fn(u32) -> [i32; 2]) -> Vec<u8> {
        loop {
            let (gpu, mut done) = (&mut self.gpu, true);
            for (tiles, shown) in self.pages.iter_mut().rev() {
                let ground = Some([255; 3]);
                let plan = shown.plan(gpu, tiles, ground, &scrolled);
                shown.show(gpu, &plan.layers, ground, |_| None, &[]);
                done &= !plan.busy && plan.wanted.is_empty();
                for key in plan.wanted {
                    let picture = &pictures[key.picture as usize];
                    // An app's view copies the mask of a tinted picture.
                    if !self.lends || key.is_mask() {
                        tiles.give(key, key.resample(picture));
                        continue;
                    }
                    let lease = Lease::new(&key, picture).unwrap();
                    if let Some(texture) = tiles.lend(key, lease.is_opaque()) {
                        gpu.lend(texture, lease);
                    }
                }
            }
            gpu.flush();
            if done {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        CATransaction::flush();
        // SAFETY: No time stamp is given, which the SDK allows.
        unsafe {
            self.renderer
                .beginFrameAtTime_timeStamp(CACurrentMediaTime(), std::ptr::null_mut());
        }
        self.renderer.addUpdateRect(self.renderer.bounds());
        self.renderer.render();
        self.renderer.endFrame();
        // The renderer's work is before this in the queue.
        let last = self.queue.commandBuffer().unwrap();
        last.commit();
        last.waitUntilCompleted();
        let [width, height] = self.size.map(|side| side as usize);
        let mut pixels = vec![0u8; width * height * 4];
        let region = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size: MTLSize {
                width,
                height,
                depth: 1,
            },
        };
        // SAFETY: The vector holds every row of the region.
        unsafe {
            self.seen.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                NonNull::new(pixels.as_mut_ptr().cast()).unwrap(),
                width * 4,
                region,
                0,
            );
        }
        // Its first row is the bottom one, where the y axis of a Mac's layers starts.
        pixels.chunks(width * 4).rev().flatten().copied().collect()
    }
}

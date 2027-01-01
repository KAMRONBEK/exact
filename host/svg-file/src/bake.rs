//! Static image files baked for a native bundle (LLP 1240.003 D4).
use resvg::{tiny_skia, usvg};

/// An SVG with a bounded viewport and no external resources.
pub struct Drawing {
    tree: usvg::Tree,
    size: tiny_skia::IntSize,
}

impl Drawing {
    /// Use the default viewport when the image reports its natural size.
    pub fn parse(xml: &[u8], load_sizes: bool) -> Result<Self, String> {
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _, _| None),
                resolve_string: Box::new(|_, _, _| None),
            },
        };

        let tree = usvg::Tree::from_data(xml, &usvg::Options::default(), &resolvers)
            .map_err(|e| e.to_string())?;
        // Without a viewport the renderer crops to the paint bounds. The image owns
        // the default viewport even when its contents fill only a corner of it.
        let size = if load_sizes && crate::natural(xml) == Some(Default::default()) {
            let (width, height) = crate::DEFAULT_SIZE;
            usvg::Size::from_wh(width, height).unwrap()
        } else {
            tree.size()
        }
        .to_int_size();

        if size.width().max(size.height()) > 4096 {
            return Err("reduce the longest edge to 4096 pixels".into());
        }
        Ok(Self { tree, size })
    }

    /// Larger drawings already cover the loader's largest thumbnail.
    pub fn scale(&self) -> u32 {
        if self.size.width().max(self.size.height()) < 768 {
            3
        } else {
            1
        }
    }

    /// Rasterize at natural size or at the scale the loader can undo.
    pub fn png(&self, scaled: bool) -> Result<Vec<u8>, String> {
        let scale = if scaled { self.scale() } else { 1 };
        let mut pixels =
            tiny_skia::Pixmap::new(self.size.width() * scale, self.size.height() * scale)
                .ok_or("invalid image size")?;
        let transform = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
        resvg::render(&self.tree, transform, &mut pixels.as_mut());
        pixels.encode_png().map_err(|e| e.to_string())
    }
}

//! Characters from Pango, which also draws the window's text (LLP 1244 D1).
use exact_gpu_surface::{Bitmap, Font, Glyphs, Metrics, Pixels};
use pangocairo::{
    cairo,
    pango::{self, prelude::*},
};

const SCALE: f32 = pango::SCALE as f32;
/// The longest side of a bitmap, so that one character cannot fill the memory.
const MAX_SIDE: i32 = 2048;

struct Text(pango::Context);

pub(super) fn glyphs() -> Box<dyn Glyphs> {
    let context = pangocairo::FontMap::new().create_context();
    if let Ok(mut options) = cairo::FontOptions::new() {
        // A mask can be drawn over any background. Coverage of parts of a pixel cannot.
        options.set_antialias(cairo::Antialias::Gray);
        pangocairo::functions::context_set_font_options(&context, Some(&options));
    }
    Box::new(Text(context))
}

/// Fontconfig's name for a CSS generic family.
fn family(name: &str) -> &str {
    match name {
        "ui-monospace" => "monospace",
        "system-ui" | "ui-sans-serif" | "ui-rounded" => "sans-serif",
        "ui-serif" => "serif",
        name => name,
    }
}

impl Text {
    fn layout(&self, text: &str, font: &Font<'_>) -> pango::Layout {
        let mut face = pango::FontDescription::new();
        face.set_family(family(font.family));
        face.set_weight(match font.weight.saturating_add(50) / 100 {
            0 | 1 => pango::Weight::Thin,
            2 => pango::Weight::Ultralight,
            3 => pango::Weight::Light,
            4 => pango::Weight::Normal,
            5 => pango::Weight::Medium,
            6 => pango::Weight::Semibold,
            7 => pango::Weight::Bold,
            8 => pango::Weight::Ultrabold,
            _ => pango::Weight::Heavy,
        });
        if font.italic {
            face.set_style(pango::Style::Italic);
        }
        face.set_absolute_size(f64::from(font.size * SCALE));
        let layout = pango::Layout::new(&self.0);
        layout.set_font_description(Some(&face));
        layout.set_text(text);
        layout
    }
}

impl Glyphs for Text {
    fn metrics(&mut self, font: &Font<'_>) -> Metrics {
        let layout = self.layout("0", font);
        let (width, height) = layout.size();
        let (width, height) = (width as f32 / SCALE, height as f32 / SCALE);
        let ascent = layout.baseline() as f32 / SCALE;
        Metrics {
            advance: width,
            ascent,
            descent: height - ascent,
        }
    }

    fn rasterize(&mut self, cluster: &str, font: &Font<'_>) -> Option<Bitmap> {
        let layout = self.layout(cluster, font);
        if layout.unknown_glyphs_count() > 0 {
            return None;
        }
        let line = layout.line_readonly(0)?;
        let (ink, _) = line.extents();
        let low = |at: i32| at.div_euclid(pango::SCALE);
        let high = |at: i32| -(-at).div_euclid(pango::SCALE);
        let (left, top) = (low(ink.x()), low(ink.y()));
        let width = high(ink.x() + ink.width()) - left;
        let height = high(ink.y() + ink.height()) - top;
        if width.max(height) > MAX_SIDE {
            return None;
        }
        // A space has no ink.
        if width.min(height) <= 0 {
            return Some(Bitmap {
                size: [0; 2],
                left: 0,
                top: 0,
                pixels: Pixels::Alpha(Vec::new()),
            });
        }
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).ok()?;
        {
            let cr = cairo::Context::new(&image).ok()?;
            cr.move_to(f64::from(-left), f64::from(-top));
            cr.set_source_rgb(1.0, 1.0, 1.0);
            pangocairo::functions::show_layout_line(&cr, &line);
            cr.status().ok()?;
        }
        let bytes = image.data().ok()?;
        // Cairo keeps a premultiplied pixel in one word of the machine.
        let pixels = bytes.as_chunks::<4>().0.iter();
        let pixels: Vec<_> = pixels
            .map(|pixel| u32::from_ne_bytes(*pixel).to_be_bytes())
            .collect();
        // White ink stays grey at every coverage, and only an emoji has a colour.
        let color = pixels.iter().any(|[_, r, g, b]| r != g || g != b);
        let pixels = if color {
            let rgba = pixels.iter().flat_map(|&[a, r, g, b]| [r, g, b, a]);
            Pixels::Color(rgba.collect())
        } else {
            Pixels::Alpha(pixels.iter().map(|pixel| pixel[0]).collect())
        };
        Some(Bitmap {
            size: [width as u32, height as u32],
            left,
            top: -top,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE: Font<'static> = Font {
        family: "ui-monospace",
        weight: 400,
        italic: false,
        size: 20.0,
    };

    fn alpha(bitmap: &Bitmap) -> &[u8] {
        match &bitmap.pixels {
            Pixels::Alpha(alpha) => alpha,
            Pixels::Color(_) => panic!("a letter has no colour"),
        }
    }

    #[test]
    fn a_letter_is_coverage_that_sits_on_the_baseline() {
        let mut text = glyphs();
        let metrics = text.metrics(&FACE);
        assert!(metrics.advance > 0.0 && metrics.ascent > metrics.descent);
        let letter = text.rasterize("H", &FACE).unwrap();
        assert_eq!(
            alpha(&letter).len(),
            letter
                .size
                .map(|side| side as usize)
                .iter()
                .product::<usize>()
        );
        assert!(alpha(&letter).contains(&255));
        assert_eq!(letter.top, letter.size[1] as i32, "an H has no descender");
        assert!((letter.top as f32) < metrics.ascent);
        let low = text.rasterize("g", &FACE).unwrap();
        assert!(low.top < low.size[1] as i32, "a g has one");
        let space = text.rasterize(" ", &FACE).unwrap();
        assert_eq!(space.size, [0; 2]);
    }

    #[test]
    fn a_face_follows_its_weight_slant_size_and_family() {
        let mut text = glyphs();
        let plain = text.rasterize("H", &FACE).unwrap();
        let other = [
            Font {
                weight: 700,
                ..FACE
            },
            Font {
                italic: true,
                ..FACE
            },
            Font { size: 40.0, ..FACE },
        ];
        for font in other {
            assert_ne!(text.rasterize("H", &font).unwrap(), plain, "{font:?}");
        }
        let large = Font { size: 40.0, ..FACE };
        let ratio = text.metrics(&large).advance / text.metrics(&FACE).advance;
        assert!((ratio - 2.0).abs() < 0.05, "{ratio}");
        // Every character of a monospaced face is as wide as another.
        let widths = |text: &Text, family| {
            let font = Font { family, ..FACE };
            ["i", "M"].map(|letter| text.layout(letter, &font).size().0)
        };
        let text = Text(pangocairo::FontMap::new().create_context());
        let [thin, wide] = widths(&text, "ui-monospace");
        assert_eq!(thin, wide);
        let [thin, wide] = widths(&text, "system-ui");
        assert!(thin < wide);
    }

    #[test]
    #[ignore = "requires Noto Color Emoji"]
    fn an_emoji_keeps_its_colours() {
        let emoji = glyphs().rasterize("🔥", &FACE).unwrap();
        let Pixels::Color(rgba) = emoji.pixels else {
            panic!("an emoji has colours")
        };
        let pixels = rgba.as_chunks::<4>().0;
        assert!(pixels
            .iter()
            .any(|[r, _, b, a]| *r > 210 && *b < 80 && *a > 220));
        assert!(pixels.iter().all(|[r, g, b, a]| r.max(g).max(b) <= a));
    }
}

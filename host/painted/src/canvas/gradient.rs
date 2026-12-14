//! Gradients for the reader to shade (`SHADER`, op 43): a box's
//! `background-image` and an SVG fill or stroke ink, each drawn by the next
//! shape op with an Android `Shader` in place of its colour (LLP 1115.003 D2).
//!
//! `[43, len, kind, spread, g×6, m×6, n, (offset, ARGB)×n]`, `len` the words
//! after it. `kind` 0 linear (`g` = x0 y0 x1 y1), 1 two-point radial (`g` =
//! the start circle's x y r, then the end circle's), 2 sweep (`g` = cx cy,
//! clockwise from +x as Android's `SweepGradient`); `spread` 0 pad, 1
//! repeat, 2 reflect (`Shader.TileMode` CLAMP, REPEAT, MIRROR). `m` (a b c d
//! e f, as `MATRIX`) maps gradient space to the shape's coordinates. The
//! next RRECT, PATH or STROKE paints with it and opaque black; its own colour
//! word is that black.
//!
//! Kind 3 is an SVG pattern (LLP 1055.000 D7): its tile, rendered as every
//! painted host renders it, is a picture (`IMAGE_DEF`) whose id is `g`'s
//! first word, an integer; the reader repeats it (`BitmapShader`, REPEAT
//! both ways) under `m`, which maps the tile's pixels to the shape's
//! coordinates. There are no stops (`n` 0), and the shape's colour word is
//! black at the paint's opacity, which the reader's paint applies to the
//! shader as a whole.
use super::picture::Picture;
use super::{Recorder, Shape, RRECT};
use crate::paint::{GradientPaint, Ink};
use exact_kernel::gradient::{premultiplied_ramp, Geometry};
use exact_kernel::svg::server::{ServerKind, Spread};
use tiny_skia::Transform;

pub(super) const SHADER: u32 = 43;

/// The colour word of a shaded shape: its shader's colours at full alpha.
pub(super) const SHADED: u32 = 0xFF00_0000;

impl Recorder {
    /// A box gradient over `s`'s rounded rect.
    pub(super) fn gradient_rect(&mut self, s: &Shape, g: &GradientPaint, ts: Transform) {
        if s.rect.2 <= 0.0 || s.rect.3 <= 0.0 || g.stops.is_empty() {
            return;
        }
        let bounds = self.on_page(s.rect, ts);
        if self.culled(bounds) {
            return;
        }
        self.need(bounds);
        self.transform(ts);
        // Android, like tiny-skia, mixes stops unpremultiplied; CSS mixes
        // premultiplied (CSS Images 4 §3.5.2).
        let stops: Vec<(f32, [u8; 4])> = premultiplied_ramp(&g.stops)
            .into_iter()
            .map(|(at, c)| (at, crate::paint::rgba(c)))
            .collect();
        let spread = u32::from(g.repeat);
        match g.geometry {
            Geometry::Linear { start, end } => self.shader(
                0,
                spread,
                [start.0, start.1, end.0, end.1, 0.0, 0.0],
                IDENTITY,
                &stops,
            ),
            // The unit circle, scaled to the ellipse; CSS pads a radial.
            Geometry::Radial { center, radii } => self.shader(
                1,
                0,
                [0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
                [radii.0, 0.0, 0.0, radii.1, center.0, center.1],
                &stops,
            ),
            // Turned so the sweep starts where CSS's `from` does (0 is up),
            // rather than started there, so it never wraps mid-turn.
            Geometry::Conic { center, from } => {
                let r = Transform::from_rotate_at(from - 90.0, center.0, center.1);
                let m = [r.sx, r.ky, r.kx, r.sy, r.tx, r.ty];
                self.shader(2, 0, [center.0, center.1, 0.0, 0.0, 0.0, 0.0], m, &stops)
            }
        }
        self.ops.extend([RRECT, SHADED]);
        self.rect_radii(s);
    }

    /// Record `ink` for the shape op that follows and return that op's
    /// colour word, or `None` when this host leaves the ink unpainted.
    pub(super) fn ink(&mut self, ink: &Ink<'_>) -> Option<u32> {
        match ink {
            Ink::Solid(c) => Some(Self::color(*c)),
            Ink::Gradient {
                server,
                stops,
                transform,
            } => {
                let spread = match server.spread {
                    Spread::Pad => 0,
                    Spread::Repeat => 1,
                    Spread::Reflect => 2,
                };
                let (kind, g) = match server.kind {
                    ServerKind::Linear { x1, y1, x2, y2 } => (0, [x1, y1, x2, y2, 0.0, 0.0]),
                    ServerKind::Radial {
                        cx,
                        cy,
                        r,
                        fx,
                        fy,
                        fr,
                    } => (1, [fx, fy, fr, cx, cy, r]),
                };
                self.shader(kind, spread, g, *transform, stops);
                Some(SHADED)
            }
            Ink::Pattern {
                tile,
                transform,
                opacity,
            } => {
                let id = self.image_id(&Picture::Canvas(tile.clone()));
                self.ops.extend([SHADER, 15, PATTERN, 1, id]);
                for v in [0.0; 5].into_iter().chain(*transform) {
                    self.f(v);
                }
                self.ops.push(0);
                let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
                Some(alpha << 24)
            }
        }
    }

    fn shader(
        &mut self,
        kind: u32,
        spread: u32,
        g: [f32; 6],
        m: [f32; 6],
        stops: &[(f32, [u8; 4])],
    ) {
        self.ops
            .extend([SHADER, (15 + 2 * stops.len()) as u32, kind, spread]);
        for v in g.into_iter().chain(m) {
            self.f(v);
        }
        self.ops.push(stops.len() as u32);
        for (at, c) in stops {
            self.f(*at);
            self.ops.push(Self::color(*c));
        }
    }
}

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `SHADER`'s kind for an SVG pattern's tile.
const PATTERN: u32 = 3;

#[cfg(test)]
mod tests {
    use super::super::stream::drawing;
    use super::super::IMAGE_DEF;
    use super::*;
    use crate::paint::Backend;
    use exact_kernel::Color;

    fn recorder() -> Recorder {
        let mut r = Recorder::new();
        r.begin(200.0, 200.0, 1.0);
        r
    }

    #[test]
    fn a_box_gradient_shades_its_rounded_rect() {
        let mut r = recorder();
        let g = GradientPaint {
            geometry: Geometry::Linear {
                start: (0.0, 0.0),
                end: (0.0, 40.0),
            },
            repeat: false,
            stops: vec![
                (0.0, Color::rgba(255, 0, 0, 255)),
                (1.0, Color::rgba(0, 0, 255, 255)),
            ],
        };
        r.fill_gradient(
            &Shape::new((0.0, 0.0, 80.0, 40.0), [6.0; 4]),
            &g,
            Transform::identity(),
        );
        let at = r.ops.iter().position(|&w| w == SHADER).expect("a shader");
        let len = r.ops[at + 1] as usize;
        assert_eq!(r.ops[at + 2..at + 4], [0, 0], "linear, padded");
        let n = r.ops[at + 16] as usize;
        assert_eq!(len, 15 + 2 * n);
        // Opaque stops need no premultiplied expansion.
        assert_eq!(n, 2);
        assert_eq!(r.ops[at + 18], 0xFFFF_0000);
        assert_eq!(r.ops[at + 2 + len..at + 4 + len], [RRECT, SHADED]);
        let (ops, definitions) = drawing(&r.ops).expect("a walkable stream");
        assert!(!definitions);
        assert_eq!(ops, r.ops);
    }

    #[test]
    fn a_fade_to_transparent_keeps_its_hue() {
        let mut r = recorder();
        let g = GradientPaint {
            geometry: Geometry::Linear {
                start: (0.0, 0.0),
                end: (0.0, 40.0),
            },
            repeat: false,
            stops: vec![
                (0.0, Color::rgba(255, 255, 255, 240)),
                (1.0, Color::TRANSPARENT),
            ],
        };
        r.fill_gradient(
            &Shape::rect((0.0, 0.0, 80.0, 40.0)),
            &g,
            Transform::identity(),
        );
        let at = r.ops.iter().position(|&w| w == SHADER).expect("a shader");
        // The transparent stop takes its neighbour's hue, so the fade never
        // passes through grey.
        assert_eq!(r.ops[at + 16], 2);
        assert_eq!(r.ops[at + 20], 0x00FF_FFFF);
    }

    #[test]
    fn a_pattern_ink_shades_with_its_tile_as_a_picture() {
        let mut r = recorder();
        let tile = std::sync::Arc::new(tiny_skia::Pixmap::new(4, 2).unwrap());
        let m = [0.5, 0.0, 0.0, 0.5, 3.0, 7.0];
        let ink = Ink::Pattern {
            tile: tile.clone(),
            transform: m,
            opacity: 0.5,
        };
        assert_eq!(
            r.ink(&ink),
            Some(0x8000_0000),
            "black at the paint's opacity"
        );
        let def = r
            .ops
            .iter()
            .position(|&w| w == IMAGE_DEF)
            .expect("the tile's picture");
        let id = r.ops[def + 1];
        assert_eq!(r.ops[def + 2..def + 4], [4, 2], "the tile's pixels");
        let at = r.ops.iter().position(|&w| w == SHADER).expect("a shader");
        assert!(
            def < at,
            "the picture is defined before the shader names it"
        );
        assert_eq!(r.ops[at + 1..at + 5], [15, PATTERN, 1, id]);
        let words: Vec<f32> = r.ops[at + 10..at + 16]
            .iter()
            .map(|&w| f32::from_bits(w))
            .collect();
        assert_eq!(words, m);
        assert_eq!(r.ops[at + 16], 0, "no stops");
        assert_eq!(r.ops.len(), at + 17);
        // The same tile again is the same picture, defined once.
        let again = r.ink(&ink);
        assert_eq!(again, Some(0x8000_0000));
        assert_eq!(r.ops.iter().filter(|&&w| w == IMAGE_DEF).count(), 1);
        let (ops, definitions) = drawing(&r.ops).expect("a walkable stream");
        assert!(definitions);
        assert!(!ops.contains(&IMAGE_DEF));
    }
}

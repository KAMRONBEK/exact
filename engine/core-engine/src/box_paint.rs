//! The scene rows of what a box shows beside its colours: the layers of its background, its shadows and
//! its blur. A build without the other rows of `exact_native` asks for these with `exact_box_paint`.
use crate::publication::{insert, side};
use exact_core::{scene_delta::TextNode, style_ir::ComputedStyle};
use exact_core_plan::paint::{PaintInputs, ShadowColour};
use exact_scene::Sides;

mod gradient;

pub(super) fn publish(
    sides: &mut Sides,
    node: u32,
    [w, h]: [f32; 2],
    row: &TextNode,
    style: Option<&ComputedStyle>,
    paint: &PaintInputs<'_>,
) {
    if let Some(radius) = paint.foreground_blur {
        side(sides, exact_scene::ForegroundBlur::new(node, radius));
    }
    if let Some(fill) = &paint.gradient {
        if w > 0. && h > 0. {
            let border = style.map_or([0.; 4], |s| s.layout_border());
            let bottom = gradient::layer(fill, [w, h], border);
            let ([x, y, u, v], [light, dark]) = (bottom.ends, bottom.ramps);
            #[cfg_attr(not(exact_background_layers), allow(unused_mut))]
            let mut row = exact_scene::LinearGradient::new(node, x, y, u, v, light, dark);
            #[cfg(exact_background_layers)]
            {
                let above = fill.above();
                row.above_count = above.len() as u32;
                row.stop_source[0] = fill.stop_source();
                [row.radial, row.conic, row.repeating] = bottom.forms;
                for (i, (dest, fill)) in row.above.iter_mut().zip(above).enumerate() {
                    row.stop_source[i + 1] = fill.stop_source();
                    let layer = gradient::layer(fill, [w, h], border);
                    let ([x, y, u, v], [light, dark]) = (layer.ends, layer.ramps);
                    *dest = exact_scene::GradientLayer::new(x, y, u, v, light, dark);
                    let [radial, conic, repeating] = layer.forms.map(|set| set << (i + 1));
                    row.radial |= radial;
                    row.conic |= conic;
                    row.repeating |= repeating;
                }
            }
            #[cfg(all(exact_platform_paint, not(feature = "uniform")))]
            {
                let layers = core::iter::once(fill.as_ref()).chain(fill.above());
                if layers.clone().any(|layer| !layer.platform.is_empty()) {
                    let names: Vec<_> = layers.map(|layer| layer.platform.as_ref()).collect();
                    insert(
                        sides,
                        exact_scene::PlatformStops::new(node),
                        names.join("\n"),
                    );
                }
            }
            side(sides, row);
        }
    }
    if let Some((shadow, wire)) = shadows(node, row, paint) {
        insert(sides, shadow, wire);
    }
}

/// Box layers and the view’s alpha shadow share one record (LLP 1258.003 D2).
fn shadows(
    node: u32,
    row: &TextNode,
    paint: &PaintInputs<'_>,
) -> Option<(exact_scene::BoxShadow, String)> {
    let mut out = Vec::new();
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    for (layer, glyph) in paint
        .shadows
        .iter()
        .map(|l| (l, false))
        .chain(paint.text_shadow.map(|l| (l, true)))
        .chain(paint.drop_shadows.iter().map(|l| (l, false)))
    {
        let [light_rgba, dark_rgba] = match layer.colour {
            // UIKit resolves text roles to light and dark ink before scene publication.
            ShadowColour::Current => row
                .layout
                .filter(|l| l.text.colour() && !l.text.role_ink())
                .map_or([0x000000ff, 0xffffffff], |l| l.text.ink(l.color, l.dark)),
            ShadowColour::Fixed(c) => [c, c],
            ShadowColour::Pair(pair) => pair,
        };
        if (light_rgba | dark_rgba) & 0xff == 0 {
            continue;
        }
        let [x, y, blur, spread] = layer.geometry.map(f32::from_bits);
        out.push(exact_scene::shadow::ShadowLayer {
            inset: layer.inset,
            drop: layer.drop,
            glyph,
            offset_x: finite(x),
            offset_y: finite(y),
            blur: finite(blur).max(0.0),
            spread: finite(spread),
            light_rgba,
            dark_rgba,
        });
    }
    (!out.is_empty()).then(|| {
        exact_scene::shadow::encode_base64_wire(&out)
            .ok()
            .map(|wire| (exact_scene::BoxShadow::new(node), wire))
    })?
}

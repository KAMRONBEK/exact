//! The geometry of a background's layers in a box of a known size (LLP 1066).
use exact_scene::{GradientRamp, GradientStop};

/// A layer as the host paints it.
pub(super) struct Layer {
    /// The start and the end, as fractions of the box.
    pub ends: [f32; 4],
    /// The light and dark stops.
    pub ramps: [GradientRamp; 2],
    /// One for each of radial, conic and repeating that the layer is.
    #[cfg(exact_background_layers)]
    pub forms: [u32; 3],
}

/// CSS aims and sizes a gradient in the padding box, inside the `border` widths of the top,
/// right, bottom and left. A radial layer starts at its centre and ends at the corner of the
/// box its shape fills. A conic one starts at its centre and ends toward the start of its turn.
#[inline]
pub(super) fn layer(
    fill: &exact_core_plan::paint::LinearFill,
    [w, h]: [f32; 2],
    [top, right, bottom, left]: [f32; 4],
) -> Layer {
    let inner = [(w - left - right).max(0.), (h - top - bottom).max(0.)];
    let axis = fill.axis.map(f32::from_bits);
    #[allow(unused_mut)]
    let mut line = exact_schema::gradient::line(inner, axis, fill.corner);
    #[allow(unused_mut)]
    let mut ramps = fill.ramps.each_ref().map(|stops| {
        let mut ramp = GradientRamp {
            count: stops.len() as u32,
            ..Default::default()
        };
        for (dest, [pos, c]) in ramp.stops.iter_mut().zip(stops.iter().copied()) {
            *dest = GradientStop::new(f32::from_bits(pos), c);
        }
        ramp
    });
    #[cfg(exact_background_layers)]
    let mut place_stops = !fill.stops().is_empty();
    #[cfg(exact_background_layers)]
    if let Some(shape) = fill.shape() {
        let [(x, y), radii] = shape.place(inner, f32::hypot);
        // A shape without an area paints its last colour (CSS Images 3 §3.2.3).
        let (rx, ry) = match radii {
            (rx, ry) if rx > 0. && ry > 0. => (rx, ry),
            _ => {
                last_colour(fill, &mut ramps);
                place_stops = false;
                (1e-3, 1e-3)
            }
        };
        line = [(x, y), (x + rx, y + ry)];
    } else if let Some([x, y]) = fill.centre() {
        let (x, y) = (x.resolve(inner[0]), y.resolve(inner[1]));
        let reach = w.max(h);
        line = [(x, y), (x + axis[0] * reach, y + axis[1] * reach)];
    }
    #[cfg(exact_background_layers)]
    if place_stops {
        place(fill, &mut line, &mut ramps);
    }
    let [(x, y), (u, v)] = line.map(|(x, y)| (x + left, y + top));
    let ends = [x / w, y / h, u / w, v / h];
    #[cfg(exact_background_layers)]
    let (ends, repeating) = if fill.repeats() && ends[..2] == ends[2..] {
        // A zero period or borders that consume the box leave no line to repeat.
        last_colour(fill, &mut ramps);
        ([0., 0., 1., 0.], false)
    } else {
        (ends, fill.repeats())
    };
    // The uniform renderer paints the fallback without a native gradient layer.
    #[cfg(all(feature = "uniform", exact_platform_paint))]
    if !fill.platform.is_empty() {
        for (row, method) in ramps.iter_mut().zip(fill.platform.split('\0')) {
            crate::mix_gradient(row, method);
        }
    }
    Layer {
        ends,
        ramps,
        #[cfg(exact_background_layers)]
        forms: [fill.shape().is_some(), fill.centre().is_some(), repeating].map(u32::from),
    }
}

/// Gives the evenly spaced stops of `ramps` their places on the line, and moves the end of the
/// line to a stop that lies past it. The line of a repeating layer runs from its first stop to
/// its last.
#[cfg(exact_background_layers)]
fn place(
    fill: &exact_core_plan::paint::LinearFill,
    line: &mut [(f32, f32); 2],
    ramps: &mut [GradientRamp; 2],
) {
    let [start, end] = *line;
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let length = if fill.shape().is_some() {
        dx
    } else {
        dx.hypot(dy)
    };
    let mut stops: Vec<_> = (fill.stops().iter())
        .map(|&(at, unit)| (f32::from_bits(at), unit))
        .collect();
    exact_schema::gradient::resolve_stops(&mut stops, length.max(1e-6), |s| (&mut s.0, &mut s.1));
    let last = stops.len() - 1;
    let (mut low, mut high) = (stops[0].0, stops[last].0);
    if fill.repeats() && high <= low {
        *line = [start; 2];
        return;
    }
    if !fill.repeats() {
        (low, high) = (low.min(0.), high.max(100.));
    }
    for ramp in ramps {
        let mut least = 0f32;
        for stop in &mut ramp.stops[..ramp.count as usize] {
            let even = stop.at * last as f32;
            let index = (even as usize).min(last - 1);
            let (from, to) = (stops[index].0, stops[index + 1].0);
            let at = from + (to - from) * (even - index as f32);
            least = ((at - low) / (high - low)).clamp(least, 1.);
            stop.at = least;
        }
    }
    let at = |percent: f32| (start.0 + dx * percent / 100., start.1 + dy * percent / 100.);
    *line = [at(low), at(high)];
}

#[cfg(exact_background_layers)]
fn last_colour(_fill: &exact_core_plan::paint::LinearFill, ramps: &mut [GradientRamp; 2]) {
    for ramp in ramps {
        let color = ramp.stops[ramp.count as usize - 1].rgba;
        ramp.stops[0] = GradientStop::new(0., color);
        ramp.stops[1] = GradientStop::new(1., color);
        ramp.count = 2;
        // A named ramp must tell the host to resolve only its last stop,
        // even when it started with two identical fallback colours.
        #[cfg(exact_platform_paint)]
        if !_fill.platform.is_empty() {
            ramp.count = 1;
        }
    }
}

#[cfg(all(test, exact_platform_paint, feature = "uniform"))]
#[test]
fn uniform_paint_samples_the_platform_fallback() {
    let stops = [[0.25f32.to_bits(), 0xff00ffff], [0.75f32.to_bits(), 0]];
    let fill = exact_core_plan::paint::LinearFill::linear(
        [1f32.to_bits(), 0],
        false,
        [Box::new(stops), Box::new(stops)],
    )
    .platform_stops("\0\0systemTealColor\0");
    let painted = layer(&fill, [200., 100.], [0.; 4]);
    for ramp in painted.ramps {
        assert_eq!(ramp.stops[1], GradientStop::new(0.25, 0xff00ffff));
        assert_eq!(ramp.stops[2], GradientStop::new(0.75, 0xff00ff00));
    }
}

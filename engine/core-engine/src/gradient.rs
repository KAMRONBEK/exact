//! Resolve the colour between authored stops only after the host has supplied its colours.
use alloc::vec::Vec;
use exact_color::{ramp, Interpolation, Space, Wide};
use exact_scene::{GradientRamp, GradientStop};

/// Mix the resolved colours in the layer's interpolation space.
pub fn mix_gradient(row: &mut GradientRamp, method: &str) {
    let Some(stops) = row.stops.get(..row.count as usize) else {
        return;
    };
    if let [last] = stops {
        row.stops[1] = GradientStop::new(1., last.rgba);
        row.count = 2;
        return;
    }
    let max = row.stops.len();
    let baked = if method.is_empty() {
        let mut colours = Vec::with_capacity(stops.len() + 2);
        if let Some(first) = stops.first().filter(|s| s.at > 0.) {
            colours.push((0., first.rgba));
        }
        colours.extend(stops.iter().map(|s| (s.at, s.rgba)));
        if let Some(last) = stops.last().filter(|s| s.at < 1.) {
            colours.push((1., last.rgba));
        }
        ramp::thinned(
            &ramp::premultiplied(&colours),
            stops.iter().map(|s| s.at),
            max,
        )
    } else {
        let Some((how, _)) = Interpolation::parse(&method.split_whitespace().collect::<Vec<_>>())
        else {
            return;
        };
        let colours: Vec<_> = stops
            .iter()
            .map(|s| {
                let [r, g, b, a] = s.rgba.to_be_bytes().map(|v| f64::from(v) / 255.);
                (s.at, Wide::new(Space::Srgb, [r, g, b], a))
            })
            .collect();
        ramp::baked(&colours, how, max)
    };
    if let Some(baked) = baked {
        row.count = baked.len() as u32;
        for (stop, &[at, rgba]) in row.stops.iter_mut().zip(baked.iter()) {
            *stop = GradientStop::new(f32::from_bits(at), rgba);
        }
    }
}

#[test]
fn a_named_fade_extends_to_the_edges_and_keeps_its_hue() {
    let mut row = GradientRamp {
        count: 2,
        ..Default::default()
    };
    row.stops[0] = GradientStop::new(0.25, 0x00c3d0ff);
    row.stops[1] = GradientStop::new(0.75, 0);
    mix_gradient(&mut row, "");
    let stops = &row.stops[..row.count as usize];
    assert_eq!(stops.first().unwrap().at, 0.);
    assert_eq!(stops.last().unwrap().at, 1.);
    assert_eq!(stops[1], GradientStop::new(0.25, 0x00c3d0ff));
    assert_eq!(stops[2], GradientStop::new(0.75, 0x00c3d000));
}

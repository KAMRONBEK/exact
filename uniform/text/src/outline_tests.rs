use super::*;

/// The closed outline through `points`, as the pen would collect it.
fn outline(contours: &[&[Point]]) -> Vec<Line> {
    let around = contours.iter().flat_map(|points| {
        let next = points.iter().cycle().skip(1);
        points.iter().zip(next)
    });
    around
        .filter_map(|(from, to)| Line::between(*from, *to))
        .collect()
}

fn square(left: f64, top: f64, side: f64) -> [Point; 4] {
    let (right, bottom) = (left + side, top + side);
    [[left, top], [right, top], [right, bottom], [left, bottom]]
}

fn covered(contours: &[&[Point]]) -> Vec<u8> {
    let mask = fill(&outline(contours), Rule::NonZero, ANYWHERE);
    mask.unwrap().coverage
}

#[test]
fn overlapping_contours_cover_their_union() {
    let (a, b) = (square(0.25, 0., 1.), square(0.5, 0., 1.));
    // The first pixel holds three quarters of one and half of the other, which lies in it.
    assert_eq!(covered(&[&a, &b]), [191, 128]);
    // Two contours that share no area add.
    let (a, b) = (square(0., 0., 0.5), square(0.5, 0.5, 0.5));
    assert_eq!(covered(&[&a, &b]), [128]);
}

#[test]
fn a_contour_wound_the_other_way_is_a_hole() {
    let outer = square(0., 0., 3.);
    let mut hole = square(1., 1., 1.);
    hole.reverse();
    assert_eq!(covered(&[&outer, &hole])[3..6], [255, 0, 255]);
    // Wound the same way it is not.
    hole.reverse();
    assert_eq!(covered(&[&outer, &hole])[3..6], [255; 3]);
}

#[test]
fn lines_that_cross_inside_a_pixel_cover_both_triangles() {
    let bow: [Point; 4] = [[0., 0.], [1., 1.], [1., 0.], [0., 1.]];
    assert_eq!(covered(&[&bow]), [128]);
}

/// A tenth of a pixel is 25.5 steps. The sums give a little less for the first bar and more for the second.
#[test]
fn half_a_step_goes_up_however_its_sum_was_rounded() {
    for left in [0., 0.2] {
        let right = left + 0.1;
        let bar = [[left, 0.], [right, 0.], [right, 1.], [left, 1.]];
        assert_eq!(covered(&[&bar]), [26], "at {left}");
    }
}

#[test]
fn each_rule_says_whether_an_outline_wound_twice_is_full() {
    let (outer, inner) = (
        outline(&[&square(0., 0., 3.)]),
        outline(&[&square(1., 1., 1.)]),
    );
    let both = [outer, inner].concat();
    let middle = |rule| fill(&both, rule, ANYWHERE).unwrap().coverage[3..6].to_vec();
    assert_eq!(middle(Rule::NonZero), [255; 3]);
    assert_eq!(middle(Rule::EvenOdd), [255, 0, 255]);
    assert_eq!(middle(Rule::AtLeast(2)), [0, 255, 0]);
}

fn random() -> impl FnMut() -> f64 {
    let mut seed = 7u32;
    move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed >> 16) / 65536.
    }
}

/// Edges that cross at random, and many in one row, against the winding number at 32 by 32 points
/// of each pixel.
#[test]
fn crossing_outlines_cover_what_they_enclose() {
    let mut random = random();
    let mut shapes = [5, 9, 14, 18].map(|corners| -> Vec<Point> {
        let points = (0..corners).map(|_| [random() * 9., random() * 9.]);
        points.collect()
    });
    // Each line from one end of a row to the other crosses all the others in that row.
    for (i, point) in shapes[3].iter_mut().enumerate() {
        *point = match i % 4 {
            0 | 3 => [i as f64 / 2., 1.1],
            _ => [8.7 - i as f64 / 2., 1.8],
        };
    }
    for points in shapes {
        let (corners, lines) = (points.len(), outline(&[&points]));
        for rule in [Rule::NonZero, Rule::EvenOdd, Rule::AtLeast(2)] {
            let mask = fill(&lines, rule, [0., 0., 9., 9.]).unwrap();
            for (i, &part) in mask.coverage.iter().enumerate() {
                let x = mask.left + i as i32 % mask.width as i32;
                let y = mask.top + i as i32 / mask.width as i32;
                let inside = (0..1024).filter(|sample| {
                    let at = |i: i32, start: i32| f64::from(start) + (f64::from(i) + 0.5) / 32.;
                    let (x, y) = (at(sample % 32, x), at(sample / 32, y));
                    let beyond =
                        |line: &&Line| line.from[1] <= y && line.to[1] > y && line.x(y) < x;
                    let winding: i32 = lines.iter().filter(beyond).map(|line| line.winding).sum();
                    match rule {
                        Rule::NonZero => winding != 0,
                        Rule::EvenOdd => winding % 2 != 0,
                        Rule::AtLeast(times) => winding.abs() >= times,
                    }
                });
                let (part, inside) = (f64::from(part) / 255., inside.count() as f64 / 1024.);
                assert!(
                    (part - inside).abs() < 0.03,
                    "{corners}, {rule:?}, {x}, {y}: {part} is not {inside}"
                );
            }
        }
    }
}

thread_local! {
    /// How often a line was compared with another that it can cross.
    pub static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The outline of a stroke along curves, each from the end of the last one, as the renderer makes it:
/// where the curve turns within `radius`, the lines to its inner side fold over one another.
fn stroked(start: Point, curves: &[[Point; 3]], pieces: usize, radius: f64) -> Vec<Line> {
    let mut path = vec![start];
    for [a, b, to] in curves {
        let from = path[path.len() - 1];
        path.extend((1..=pieces).map(|step| {
            let t = step as f64 / pieces as f64;
            let u = 1. - t;
            let parts = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
            [0, 1]
                .map(|i| parts[0] * from[i] + parts[1] * a[i] + parts[2] * b[i] + parts[3] * to[i])
        }));
    }
    let side = |side: f64| {
        path.windows(2).flat_map(move |part| {
            let by = [0, 1].map(|i| part[1][i] - part[0][i]);
            let radius = side * radius / by[0].hypot(by[1]);
            let beside = |at: Point| [at[0] - by[1] * radius, at[1] + by[0] * radius];
            [part[0], beside(part[0]), beside(part[1]), part[1]]
        })
    };
    let there: Vec<Point> = side(1.).collect();
    let back: Vec<Point> = side(-1.).collect();
    let around: Vec<Point> = there.into_iter().chain(back.into_iter().rev()).collect();
    outline(&[&around])
}

/// How many comparisons a fill takes.
fn steps(lines: &[Line]) -> usize {
    STEPS.set(0);
    fill(lines, Rule::NonZero, ANYWHERE).unwrap();
    STEPS.get()
}

/// A split of the row at each crossing took 45 to 90 times as many.
#[test]
fn a_stroke_that_folds_is_filled_in_few_steps() {
    // It turns within 45 pixels.
    let bend = [[20., 10.], [30., 70.], [40., 50.]];
    let bend = steps(&stroked([50., 50.], &[bend], 100, 45.));
    let mut random = random();
    let mut last = 100.;
    let curves: Vec<_> = (0..100)
        .map(|i| {
            let (x, y) = (f64::from(i) * 4., random() * 200.);
            let from = std::mem::replace(&mut last, y);
            [[x + 2., from], [x + 2., y], [x + 4., y]]
        })
        .collect();
    let chart = steps(&stroked([0., 100.], &curves, 30, 3.));
    // Thin bars that lean over one another in every row and do not cross.
    let bars: Vec<_> = (0..200)
        .map(|i| [0., 0.2, 10.2, 10.].map(|x| x + f64::from(i) / 2.))
        .map(|[a, b, c, d]| [[a, 0.], [b, 0.], [c, 1.], [d, 1.]])
        .collect();
    let bars = steps(&outline(
        &bars.iter().map(|bar| &bar[..]).collect::<Vec<_>>(),
    ));
    assert!(bend < 200_000 && chart < 200_000, "{bend} and {chart}");
    assert_eq!(bars, 0);
}

#[test]
fn a_mask_holds_what_is_within_its_edges_as_it_would_whole() {
    let bow: [Point; 4] = [[0.3, 0.1], [5.6, 4.9], [5.2, 0.4], [0.2, 4.7]];
    let lines = outline(&[&bow]);
    let whole = fill(&lines, Rule::NonZero, ANYWHERE).unwrap();
    let part = fill(&lines, Rule::NonZero, [2., 1., 5., 4.]).unwrap();
    assert_eq!([part.left, part.top], [2, 1]);
    let rows = whole.coverage.chunks(whole.width as usize);
    let same: Vec<u8> = rows
        .skip(1)
        .take(3)
        .flat_map(|row| &row[2..5])
        .copied()
        .collect();
    assert_eq!(part.coverage, same);
    assert_eq!(fill(&lines, Rule::NonZero, [9., 1., 12., 4.]), None);
}

fn key(ch: char, size: f32, weight: u16) -> GlyphKey {
    let glyph = font(0).charmap().map(ch).unwrap();
    GlyphKey {
        face: Face(u32::from(weight)),
        glyph: glyph.to_u32() as u16,
        size: size.to_bits(),
        scale: 1f32.to_bits(),
        quarter: 1,
    }
}

/// The part of each pixel inside an outline by its winding number at a grid of points: slower
/// and less exact than `fill`, and sharing nothing with it.
fn sampled(key: &GlyphKey, mask: &Mask) -> Vec<f64> {
    const SIDE: usize = 24;
    let lines = lines(key).unwrap();
    let inside = |x: f64, y: f64| {
        let left = |line: &&Line| line.from[1] <= y && y < line.to[1] && line.x(y) <= x;
        lines
            .iter()
            .filter(left)
            .map(|line| line.winding)
            .sum::<i32>()
            != 0
    };
    let step = |i: usize| (i as f64 + 0.5) / SIDE as f64;
    let pixel = |i: usize| {
        let x = f64::from(mask.left) + (i % mask.width as usize) as f64;
        let y = f64::from(mask.top) + (i / mask.width as usize) as f64;
        let points = (0..SIDE * SIDE).filter(|p| inside(x + step(p % SIDE), y + step(p / SIDE)));
        points.count() as f64 / (SIDE * SIDE) as f64
    };
    (0..mask.coverage.len()).map(pixel).collect()
}

/// The most a pixel differs from the sampled outline.
fn worst(key: &GlyphKey, mask: &Mask) -> f64 {
    let by = |(byte, part): (&u8, f64)| (f64::from(*byte) / 255. - part).abs();
    mask.coverage
        .iter()
        .zip(sampled(key, mask))
        .map(by)
        .fold(0., f64::max)
}

/// An upright edge falls between two of 24 samples, so a sampled pixel is up to 1/48 wrong.
const WITHIN: f64 = 0.03;

#[test]
fn a_glyph_covers_what_its_outline_encloses() {
    // Letters whose contours overlap, and one with a hole.
    for (ch, size, weight) in [
        ('&', 14., 400),
        ('t', 17., 700),
        ('e', 12., 900),
        ('W', 13., 250),
    ] {
        let key = key(ch, size, weight);
        let worst = worst(&key, &rasterize(&key).unwrap());
        assert!(worst < WITHIN, "{ch}: {worst}");
    }
}

#[test]
fn seeded_glyph_a_quarter_pixel_off_is_refused() {
    let key = key('e', 12., 900);
    let mask = rasterize(&GlyphKey { quarter: 0, ..key }).unwrap();
    assert!(worst(&key, &mask) >= WITHIN);
}

#[test]
fn a_space_has_no_mask_and_a_quarter_pixel_moves_ink() {
    assert_eq!(rasterize(&key(' ', 16., 400)), None);
    let first = key('l', 16., 400);
    let second = GlyphKey {
        quarter: 3,
        ..first
    };
    let ink = |key| -> f64 {
        let mask = rasterize(key).unwrap();
        mask.coverage.iter().map(|byte| f64::from(*byte)).sum()
    };
    assert_ne!(rasterize(&first), rasterize(&second));
    assert!((ink(&first) - ink(&second)).abs() < 30.);
}

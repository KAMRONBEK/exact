use super::*;
use crate::picture::Fit;

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

/// What an image that names "photo" says, with this fit.
pub(super) fn shown(fit: u32) -> exact_painted::Picture {
    exact_painted::Picture {
        kind: 0,
        source: "photo".into(),
        fit,
        tint: None,
        stand_in: None,
    }
}

fn photo(size: [u32; 2], pixels: Vec<u8>) -> Picture {
    Picture {
        size,
        pixels: pixels.into(),
    }
}

pub fn having(photo: &Picture) -> Pictures {
    let mut pictures = Pictures::default();
    pictures.insert("photo", photo.size);
    pictures
}

/// The left half red and the right half blue.
pub fn halves(width: u32, height: u32) -> Picture {
    let row = [RED, BLUE].map(|colour| colour.repeat(width as usize / 2));
    photo([width, height], row.concat().repeat(height as usize))
}

pub fn image(rectangle: exact_painted::Frame, fit: u32) -> Drawing {
    Drawing {
        rectangle,
        paint: None,
        figure: Some(Box::new(Figure::Picture(shown(fit)))),
        ..boxed(Paint::default())
    }
}

/// The picture's raster in a box of `size` that starts at `start`.
fn raster(photo: &Picture, start: [f32; 2], size: [f32; 2], fit: u32) -> Vec<[u8; 4]> {
    let drawing = image((start[0], start[1], size[0], size[1]), fit);
    let page = lower(
        &[drawing],
        &[],
        &having(photo),
        &Vectors::default(),
        Scheme::Light,
        1.,
    )
    .unwrap();
    let [Item::Image(index)] = page.items[..] else {
        panic!("not one picture: {:?}", page.items)
    };
    let image = page.images[index as usize];
    let pixels = image.key.resample(photo);
    // A processor with other instructions gives the same.
    let mut plain = vec![0; pixels.len()];
    let pitch = image.key.size[0] as usize * 4;
    image.key.mean_into(photo, &mut plain, pitch);
    assert!(*pixels == plain);
    let pixels: Vec<[u8; 4]> = pixels.as_chunks().0.to_vec();
    assert_eq!(pixels.len() as u32, image.key.size[0] * image.key.size[1]);
    pixels
}

#[test]
fn only_the_edges_of_a_box_show_under_an_opaque_picture() {
    let mut card = image((4., 4., 56., 56.), 1);
    let round = Paint {
        top_left_x: 8.,
        top_left_y: 8.,
        ..filled()
    };
    card.paint = Some(round);
    let draws = |alpha: u8| {
        let photo = photo([4, 2], [255, 0, 0, alpha].repeat(8));
        let known = having(&photo);
        let page = lower(
            std::slice::from_ref(&card),
            &[],
            &known,
            &Vectors::default(),
            Scheme::Light,
            1.,
        );
        let mut host = Host::new();
        host.show(&page.unwrap(), 0);
        let size = Size {
            width: 64,
            height: 64,
        };
        for key in host.renderer.wanted(size, |_| [0; 2]) {
            host.renderer.give(key, key.resample(&photo));
        }
        let drawn = drawn(&host.draw(0)).into_iter();
        drawn
            .flat_map(|(start, end)| start..end)
            .collect::<Vec<_>>()
    };
    // The inside and the edges of the box, then those of the picture.
    assert_eq!(draws(128), [0, 1, 0, 1]);
    assert_eq!(draws(255), [1, 0, 1]);
}

/// One pixel each of an opaque, a half clear and a clear red, in a box of that size.
pub fn tinted(tint: [u32; 2]) -> (Drawing, Picture) {
    let photo = photo(
        [3, 1],
        [255, 128, 0].map(|alpha| [255, 0, 0, alpha]).concat(),
    );
    let mut drawing = image((4., 4., 3., 1.), 1);
    drawing.figure = Some(Box::new(Figure::Picture(exact_painted::Picture {
        tint: Some(tint),
        ..shown(1)
    })));
    (drawing, photo)
}

#[test]
fn a_tint_is_drawn_as_opaque_as_the_picture_is() {
    let (drawing, photo) = tinted([0x0000ffff, 0x00ff0080]);
    let known = having(&photo);
    for (scheme, tint) in [
        (Scheme::Light, [0, 0, 255, 255]),
        (Scheme::Dark, [0, 255, 0, 128]),
    ] {
        let vectors = Vectors::default();
        let page = lower(&[drawing.clone()], &[], &known, &vectors, scheme, 1.).unwrap();
        assert_eq!(page.images[0].tint, Some(tint));
        let mut host = Host::new();
        host.show(&page, 0);
        let size = Size {
            width: 64,
            height: 64,
        };
        let [key] = host.renderer.wanted(size, |_| [0; 2])[..] else {
            panic!("not one picture");
        };
        // How clear each pixel is, in one byte.
        let raster = key.resample(&photo);
        assert_eq!(*raster, [0, 127, 255]);
        assert_eq!(*key.take(photo.clone()), *raster);
        host.renderer.give(key, raster);
        let frame = host.draw(0);
        let is_mask = |command: &Command| {
            let Command::CreateTexture(_, made) = command else {
                return false;
            };
            made.format == Format::R8Unorm
                && made.size
                    == Size {
                        width: 3,
                        height: 1,
                    }
        };
        assert_eq!(count(&frame, is_mask), 1);
        assert_eq!(drawn(&frame), [(0, 1)]);
    }
}

#[test]
fn a_picture_stands_in_for_another_until_that_is_there_and_has_come() {
    let drawing = Drawing {
        node: 7,
        figure: Some(Box::new(Figure::Picture(exact_painted::Picture {
            source: "own".into(),
            stand_in: Some("other".into()),
            ..shown(1)
        }))),
        ..image((4., 4., 3., 1.), 1)
    };
    let mut known = Pictures::default();
    let comes = [Look::played(7, Other::Arrival(1.))];
    let page = |known: &Pictures, looks: &[Look]| {
        let manner = Manner {
            scheme: Scheme::Light,
            scale: 1.,
            by: [0.; 2],
            looks,
            lines: &[],
            colours: Default::default(),
        };
        let list = std::slice::from_ref(&drawing);
        crate::lower_rest(list, &[], known, &Vectors::default(), manner).0
    };
    let parts = |page: &Page| {
        let lacks: Vec<_> = page.lacks.iter().map(|lack| lack.source.clone()).collect();
        let shown: Vec<_> = page.images.iter().map(|image| image.key.picture).collect();
        (lacks, shown)
    };
    let both = vec!["own".to_string(), "other".to_string()];
    assert_eq!(parts(&page(&known, &[])), (both, vec![]));
    let other = known.insert("other", [3, 1]);
    let only = (vec!["own".to_string()], vec![other]);
    assert_eq!(parts(&page(&known, &[])), only);
    assert_eq!(parts(&page(&known, &comes)), only);
    let own = known.insert("own", [3, 1]);
    assert_eq!(parts(&page(&known, &[])), (vec![], vec![own]));
    let coming = page(&known, &comes);
    assert_eq!(parts(&coming), (vec![], vec![other, own]));
    let fades = |by: f32| coming.clone().turned(|_| by).fades;
    let [Fade { items, opacity, .. }] = &fades(0.4)[..] else {
        panic!("the picture does not fade in");
    };
    assert_eq!((items.clone(), *opacity), (1..2, 102));
    assert_eq!(fades(1.), []);
}

#[test]
fn a_picture_comes_over_the_one_before() {
    let drawing = image((4., 4., 3., 1.), 1);
    let source = match drawing.figure.as_deref() {
        Some(Figure::Picture(picture)) => picture.source.clone(),
        _ => panic!("no picture"),
    };
    let mut known = Pictures::default();
    let last = known.insert(&source, [3, 1]);
    assert_eq!(known.keep_before(&source, drawing.node), Some(last));
    let own = known.insert(&source, [3, 1]);
    let shown = |looks: &[Look]| {
        let manner = Manner {
            scheme: Scheme::Light,
            scale: 1.,
            by: [0.; 2],
            looks,
            lines: &[],
            colours: Default::default(),
        };
        let list = std::slice::from_ref(&drawing);
        let page = crate::lower_rest(list, &[], &known, &Vectors::default(), manner).0;
        let shown: Vec<_> = page.images.iter().map(|image| image.key.picture).collect();
        shown
    };
    let comes = Look::played(drawing.node, Other::Arrival(1.));
    assert_eq!(shown(&[comes]), [last, own]);
    assert_eq!(shown(&[]), [own]);
}

#[test]
fn what_no_image_names_is_let_go_but_for_what_came_last() {
    let mut known = Pictures::default();
    let numbers = ["a", "b", "c", "d", "e", "letter"].map(|source| known.insert(source, [1, 2]));
    let key = LetterKey {
        face: 1,
        size: 2,
        glyph: 3,
    };
    known.letter(key, Letter::Picture(numbers[5], [0.; 4]));
    known.keep_before("a", 7);
    let named = HashSet::from(["c".to_string()]);
    let gone = known.let_go(&named, 3);
    assert_eq!(
        gone,
        [(numbers[3], "d".to_string()), (numbers[1], "b".into())]
    );
    let left = [&before(7), "b", "c", "d", "e", "letter"];
    let left = left.map(|source| known.size(source).is_some());
    assert_eq!(left, [true, false, true, false, true, true]);
}

#[test]
fn a_picture_at_its_own_size_keeps_its_pixels() {
    let pixels: Vec<u8> = (0..6 * 5)
        .flat_map(|at| [at * 7, 255 - at, at * 3 + 9, 255])
        .collect();
    let pictures = photo([6, 5], pixels.clone());
    let drawn = raster(&pictures, [3., 4.], [6., 5.], 1);
    assert_eq!(drawn.as_flattened(), pixels);
}

/// What the shader makes of a picture that it enlarges, in whole numbers as `page.wgsl` has them.
fn enlarge(own: &[[u8; 4]], [width, _]: [u32; 2], by: &Enlarged, x: u32, y: u32) -> [u8; 4] {
    let ([left, right], across) = by.at(0, x);
    let ([above, below], down) = by.at(1, y);
    let texel = |x: u32, y: u32| own[(y * width + x) as usize].map(u32::from);
    let [above, below] = [above, below].map(|y| {
        let (a, b) = (texel(left, y), texel(right, y));
        [0, 1, 2, 3].map(|i| a[i] * (2048 - across) + b[i] * across)
    });
    [0, 1, 2, 3].map(|i| {
        let sum = above[i] * (2048 - down) + below[i] * down;
        ((sum + (1 << 21)) >> 22) as u8
    })
}

#[test]
fn the_shader_enlarges_a_picture_as_the_processor_does() {
    let noise = |at: u32| (at.wrapping_mul(2_654_435_761) >> 13).to_le_bytes();
    let photo = photo([131, 151], (0..131 * 151).flat_map(noise).collect());
    let known = having(&photo);
    let mut checked = 0;
    // The third box is of the picture's own shape, and the last two are little larger than the picture.
    for ([left, top], [width, height], fit) in [
        ([0., 0.], [301., 299.], 1),
        ([0.25, 7.5], [200.5, 170.25], 3),
        ([5., 5.], [262., 302.], 2),
        ([3.75, 0.5], [122.4, 333.3], 3),
        ([5., 5.], [134.2, 154.7], 3),
        ([0.3, 0.6], [132.5, 152.2], 1),
    ] {
        let page = lower(
            &[image((left, top, width, height), fit)],
            &[],
            &known,
            &Vectors::default(),
            Scheme::Light,
            1.,
        );
        let page = page.unwrap();
        let [Item::Image(index)] = page.items[..] else {
            panic!("not one picture")
        };
        let image = page.images[index as usize];
        let by = image.enlarged.expect("a large box");
        assert_eq!(image.key.size, photo.size);
        let own = image.key.resample(&photo);
        let natural = known.size("photo").unwrap();
        let fit = [Fit::Fill, Fit::Fill, Fit::Contain, Fit::Cover][fit as usize];
        let key = RasterKey::new(0, natural, fit, &image.shape, 1.);
        let raster = key.resample(&photo);
        for (at, expected) in raster.as_chunks::<4>().0.iter().enumerate() {
            let [x, y] = [at as u32 % key.size[0], at as u32 / key.size[0]];
            let drawn = enlarge(own.as_chunks().0, photo.size, &by, x, y);
            let near = drawn.iter().zip(expected).all(|(a, b)| a.abs_diff(*b) <= 1);
            assert!(near, "{fit:?} at {x}, {y}: {drawn:?} for {expected:?}");
            checked += 1;
        }
    }
    assert!(checked > 100_000);
}

#[test]
fn only_a_picture_that_fills_a_larger_box_is_enlarged() {
    let shown = |photo: &Picture, size: f32, fit: u32| {
        let page = lower(
            &[image((0., 0., size, size * 1.1), fit)],
            &[],
            &having(photo),
            &Vectors::default(),
            Scheme::Light,
            1.,
        );
        let page = page.unwrap();
        let [Item::Image(index)] = page.items[..] else {
            panic!("not one picture")
        };
        let image = page.images[index as usize];
        (image.enlarged.is_some(), image.key.size)
    };
    let photo = halves(100, 100);
    assert_eq!(shown(&photo, 130., 3), (true, [100, 100]));
    // As large as two of it, but with room beside it.
    assert_eq!(shown(&photo, 200., 2), (false, [200, 220]));
    // Too little to gain.
    assert_eq!(shown(&photo, 120., 3), (false, [120, 132]));
    assert_eq!(shown(&photo, 200., 4), (false, [200, 220]));
    // As large as the box.
    assert_eq!(shown(&halves(200, 220), 200., 3), (false, [200, 220]));
}

#[test]
fn a_translucent_picture_is_multiplied_by_its_alpha() {
    // A clear pixel's colour does not reach the one beside it.
    let pictures = photo([2, 1], vec![200, 100, 50, 128, 255, 255, 255, 0]);
    let drawn = raster(&pictures, [0.; 2], [2., 1.], 1);
    assert_eq!(drawn, [[100, 50, 25, 128], CLEAR]);
    assert_eq!(raster(&pictures, [0.; 2], [1., 1.], 1), [[50, 25, 13, 64]]);
}

#[test]
fn a_picture_fits_its_box_as_object_fit_says() {
    let rows = |fit| {
        let drawn = raster(&halves(4, 2), [0.; 2], [8., 8.], fit);
        let row = |y: usize| [drawn[y * 8], drawn[y * 8 + 2], drawn[y * 8 + 5]];
        [row(0), row(2), row(3)]
    };
    let across = [RED, RED, BLUE];
    // 8 by 8; 8 by 4; 16 by 8, of which the middle shows; 4 by 2; and 4 by 2.
    let none = [[CLEAR; 3], [CLEAR; 3], [CLEAR, RED, BLUE]];
    assert_eq!(rows(1), [across; 3]);
    assert_eq!(rows(2), [[CLEAR; 3], across, across]);
    // Four times its size, an eighth of the picture's other colour shows at these places.
    assert_eq!(rows(3), [[RED, [223, 0, 32, 255], [32, 0, 223, 255]]; 3]);
    assert_eq!(rows(4), none);
    assert_eq!(rows(5), none);
    // Smaller than the picture, scale-down is contain.
    let [contain, down] = [2, 5].map(|fit| raster(&halves(40, 20), [0.; 2], [8., 8.], fit));
    assert_eq!(contain, down);
}

#[test]
fn an_opaque_picture_stays_opaque_at_every_size() {
    for size in [3., 7.25, 19.5, 40., 97.75] {
        for (natural, start) in [([40, 30], 0.), ([7, 90], 0.4)] {
            for fit in [1, 3] {
                let pictures = halves(natural[0] / 2 * 2, natural[1]);
                let drawn = raster(&pictures, [start; 2], [size, size * 0.7], fit);
                assert!(
                    drawn.iter().all(|pixel| pixel[3] == 255),
                    "{size} {natural:?}"
                );
            }
        }
    }
}

/// From nine pixels of the picture for one of the box to three of the box for one of the picture.
#[test]
fn each_pixel_is_the_mean_that_a_triangle_weighs() {
    const SIDE: usize = 36;
    let channel = |at: usize| (at * at / 7 % 256) as u8;
    let opaque = |at: usize| [channel(at), channel(at + 5), channel(at * 3), 255];
    let clear = |at: usize| {
        [
            channel(at),
            channel(at + 5),
            channel(at * 3),
            channel(at + 9),
        ]
    };
    for pixels in [&opaque as &dyn Fn(usize) -> [u8; 4], &clear] {
        let pixels: Vec<_> = (0..SIDE * SIDE).map(pixels).collect();
        let photo = photo([SIDE as u32; 2], pixels.concat());
        for size in [4, 7, 9, 13, 19, 24, 35, 36, 50, 108] {
            let step = SIDE as f64 / size as f64;
            let reach = step.max(1.);
            let weights = |at: usize| {
                let centre = (at as f64 + 0.5) * step;
                let near = (0..SIDE).map(|p| (reach - (p as f64 + 0.5 - centre).abs()).max(0.));
                let sum: f64 = near.clone().sum();
                near.map(|near| near / sum).collect::<Vec<_>>()
            };
            let weights: Vec<_> = (0..size).map(weights).collect();
            let shown = raster(&photo, [0.; 2], [size as f32; 2], 1);
            for (at, shown) in shown.iter().enumerate() {
                let (across, down) = (&weights[at % size], &weights[at / size]);
                let mut mean = [0.; 4];
                for (y, down) in down.iter().enumerate() {
                    for (x, across) in across.iter().enumerate() {
                        let [red, green, blue, alpha] = pixels[y * SIDE + x].map(f64::from);
                        let part = down * across * alpha / 255.;
                        for (mean, value) in mean.iter_mut().zip([red, green, blue, 255.]) {
                            *mean += part * value;
                        }
                    }
                }
                for (mean, shown) in mean.iter().zip(shown) {
                    assert!((mean - f64::from(*shown)).abs() < 1., "{size}: {at}");
                }
            }
        }
    }
}

/// Pictures 40 high, one below another, in a scroller 64 high. Each is 32 pixels wide or more.
fn album(count: usize) -> Page {
    let picture = |at: usize| Drawing {
        within: Some(5),
        ..image((0., at as f32 * 40., 32. + at as f32, 40.), 1)
    };
    let scroller = Clipper {
        node: 5,
        within: None,
        clip: (0., 0., 64., 64.),
        content: Some((64., count as f32 * 40.)),
    };
    let pictures: Vec<_> = (0..count).map(picture).collect();
    lower(
        &pictures,
        &[scroller],
        &having(&halves(4, 2)),
        &Vectors::default(),
        Scheme::Light,
        1.,
    )
    .unwrap()
}

/// Gives the pictures wanted at this position, and says how wide each is.
pub(super) fn give(host: &mut Host, scrolled: i32) -> Vec<u32> {
    let size = Size {
        width: 64,
        height: 64,
    };
    let by = |node| [0, if node == 5 { scrolled } else { 0 }];
    let wanted = host.renderer.wanted(size, by);
    for key in &wanted {
        let pixels = key.resample(&halves(4, 2));
        host.renderer.give(*key, pixels);
    }
    wanted.iter().map(|key| key.size[0]).collect()
}

pub fn made(frame: &Frame) -> [usize; 2] {
    [
        count(frame, |c| matches!(c, Command::CreateTexture(..))),
        count(frame, |c| matches!(c, Command::Destroy(Kind::Texture, _))),
    ]
}

#[test]
fn pictures_can_be_written_before_the_first_draw() {
    let mut host = Host::new();
    let photo = halves(16, 16);
    let boxes = [image((0., 0., 16., 16.), 1)];
    let vectors = Vectors::default();
    let page = lower(&boxes, &[], &having(&photo), &vectors, Scheme::Light, 1.).unwrap();
    host.renderer.show(&page).unwrap();
    let size = Size {
        width: 64,
        height: 64,
    };
    let key = host.renderer.wanted(size, |_| [0; 2])[0];
    host.renderer.give(key, key.resample(&photo));
    let fed = host.renderer.feed().unwrap();
    let valid = validate_native(&fed, &host.table, |_, _| Ok(())).unwrap();
    host.table.commit(valid);
    assert_eq!(drawn(&host.draw(0)), [(0, 1)]);
}

#[test]
fn pictures_are_written_a_part_at_a_time() {
    let mut host = Host::new();
    let boxes = [
        image((0., 0., 700., 800.), 1),
        image((0., 0., 300., 200.), 1),
    ];
    let page = lower(
        &boxes,
        &[],
        &having(&halves(700, 800)),
        &Vectors::default(),
        Scheme::Light,
        1.,
    )
    .unwrap();
    host.show(&page, 0);
    let widths = give(&mut host, 0);
    assert_eq!(widths.len(), 2);
    let mut rows: QuickMap<u32, Vec<[u32; 3]>> = QuickMap::default();
    while let Some(frame) = host.renderer.feed() {
        assert!(frame.bytes.len() <= 2 << 20);
        for command in &frame.commands {
            if let Command::CreateTextureView(_, texture) = command {
                assert!(
                    rows.contains_key(&texture.index),
                    "view before first upload"
                );
            }
            if let Command::WriteTexture(texture, region, ..) = command {
                let region = [region.width, region.y, region.y + region.height];
                rows.entry(texture.index).or_default().push(region);
            }
        }
        let valid = validate_native(&frame, &host.table, |_, _| Ok(())).unwrap();
        host.table.commit(valid);
    }
    let mut rows: Vec<_> = rows.into_values().collect();
    rows.sort();
    // 2 MB are 748 rows of 700 pixels, and the rest of the first part's room is for the second.
    let whole = |parts: &Vec<[u32; 3]>| {
        assert!(parts[0][1] == 0 && parts.windows(2).all(|two| two[0][2] == two[1][1]));
        [parts[0][0], parts[parts.len() - 1][2]]
    };
    assert_eq!(
        rows.iter().map(whole).collect::<Vec<_>>(),
        [[300, 200], [700, 800]]
    );
    assert!(rows.iter().any(|parts| parts.len() > 1));
    // They are drawn, and nothing is written again.
    let frame = host.draw(0);
    assert_eq!((made(&frame), uploads(&frame)), ([0, 0], 0));
    assert_eq!(drawn(&frame).len(), 2);
}

#[test]
fn a_picture_is_wanted_near_the_screen_and_let_go_far_from_it() {
    let mut host = Host::new();
    host.show(&album(20), 0);
    assert_eq!(drawn(&host.draw(0)), [], "drawn before the host gives it");
    // Two on the screen of 64, and two that start within another screen of it.
    assert_eq!(give(&mut host, 0), [32, 33, 34, 35]);
    assert_eq!(give(&mut host, 0), []);
    let frame = host.draw(0);
    assert_eq!((made(&frame), uploads(&frame)), ([4, 0], 4));
    assert_eq!(drawn(&frame), [(0, 1), (1, 2)]);

    // A scroll that brings none near makes and writes none.
    assert_eq!(give(&mut host, -32), [36]);
    host.draw(-32);
    assert_eq!(give(&mut host, -50), []);
    let frame = host.draw(-50);
    assert_eq!((made(&frame), frame.bytes.len()), ([0, 0], 16));

    // Far down, those near the top are let go, and are wanted again on the way back.
    assert_eq!(give(&mut host, -600).len(), 6);
    let frame = host.draw(-600);
    assert_eq!(
        (made(&frame), drawn(&frame)),
        ([6, 5], vec![(15, 16), (16, 17)])
    );
    assert_eq!(give(&mut host, 0), [32, 33, 34, 35]);
    host.draw(0);
}

#[test]
fn a_picture_in_the_hosts_memory_is_not_written_and_is_given_back() {
    let mut host = Host::new();
    host.show(&album(20), 0);
    let lend = |host: &mut Host, scrolled: i32| -> Vec<u32> {
        let size = Size {
            width: 64,
            height: 64,
        };
        let by = |node| [0, if node == 5 { scrolled } else { 0 }];
        let wanted = host.renderer.wanted(size, by);
        let lent = wanted.iter().map(|key| host.renderer.lend(*key, true));
        lent.map(Option::unwrap).collect()
    };
    let near = lend(&mut host, 0);
    assert!(host.renderer.feed().is_none());
    let frame = host.draw(0);
    assert_eq!((made(&frame), uploads(&frame)), ([4, 0], 0));
    assert_eq!(drawn(&frame), [(0, 1), (1, 2)]);

    // One that is let go before its texture is made has the texture made first, which takes the memory.
    let passed = lend(&mut host, -300);
    let far = lend(&mut host, -600);
    host.draw(-600);
    assert_eq!(host.renderer.returned(), near);
    host.draw(-600);
    assert!(passed.len() > 1 && far.len() > 1);
    assert_eq!(host.renderer.returned(), passed);
}

#[test]
fn a_picture_the_host_does_not_have_leaves_its_box() {
    let mut drawing = image((0., 0., 32., 40.), 1);
    drawing.paint = Some(filled());
    let page = lower(
        &[drawing],
        &[],
        &Pictures::default(),
        &Vectors::default(),
        Scheme::Light,
        1.,
    )
    .unwrap();
    assert!(matches!(page.items[..], [Item::Quad(_)]));
}

#[test]
fn a_picture_is_inside_the_borders_of_its_box() {
    let mut drawing = image((10., 20., 100., 40.), 1);
    drawing.paint = Some(Paint {
        top_left_x: 10.,
        top_left_y: 10.,
        ..bordered(4.)
    });
    let page = lower(
        &[drawing],
        &[],
        &having(&halves(4, 2)),
        &Vectors::default(),
        Scheme::Light,
        1.,
    )
    .unwrap();
    let [Item::Quad(border), Item::Image(image)] = page.items[..] else {
        panic!("{:?}", page.items)
    };
    let (border, image) = (page.quads[border as usize], page.images[image as usize]);
    assert_eq!(image.shape, border.hole);
    assert_eq!(image.shape.edges, [14., 24., 106., 56.]);
}

#[cfg(feature = "reduced-pictures")]
#[test]
fn enlarged_reduced_provider_raster() {
    let photo = halves(50, 25);
    let mut pictures = Pictures::default();
    pictures.insert("photo", [100, 50]);
    pictures.reduced("photo", photo.size);
    let page = lower(
        &[
            image((0., 0., 200., 100.), 1),
            image((0., 0., 200., 100.), 4),
        ],
        &[],
        &pictures,
        &Vectors::default(),
        Scheme::Light,
        1.,
    )
    .unwrap();
    let drawn = page.images[0];
    assert!(drawn.enlarged.is_some());
    assert_eq!(drawn.key.size, photo.size);
    assert_eq!(drawn.key.resample(&photo), photo.pixels);
    // With object-fit none the original takes the centre 100 by 50 pixels.
    let original = page.images[1].key.resample(&photo);
    let at = |x: usize| original.as_chunks::<4>().0[50 * 200 + x];
    assert_eq!(
        [at(49), at(50), at(149), at(150)],
        [CLEAR, RED, BLUE, CLEAR]
    );
}

#[cfg(feature = "reduced-pictures")]
#[test]
fn a_picture_that_the_host_draws_is_never_enlarged() {
    let mut pictures = Pictures::default();
    pictures.insert("photo", [100, 50]);
    pictures.reduced("photo", [i32::MAX as u32; 2]);
    let shown = image((0., 0., 900., 700.), 1);
    let light = Scheme::Light;
    let page = lower(&[shown], &[], &pictures, &Vectors::default(), light, 1.);
    let drawn = page.unwrap().images[0];
    assert!(drawn.enlarged.is_none());
    assert_eq!(drawn.key.picture_size(), [900., 700.]);
}

#[test]
fn a_large_picture_has_a_raster_for_each_part_of_its_box() {
    let photo = photo([6, 4], (0..96u8).map(|nth| nth.wrapping_mul(37)).collect());
    let shape = Shape {
        edges: [3.25, 1.5, 40.5, 33.25],
        corners: Corners {
            x: [4., 0., 6., 5.],
            y: [3., 0., 6., 5.],
        },
    };
    for fit in [Fit::Fill, Fit::Contain, Fit::Cover] {
        let whole = RasterKey::new(0, photo.size, fit, &shape, 2.);
        assert_eq!(whole.pieces(&shape, 38), [(whole, shape)]);
        let pixels = whole.resample(&photo);
        let pieces = whole.pieces(&shape, 16);
        assert_eq!(pieces.len(), 3 * 3);
        let corners = |of: fn(&Corners) -> [f32; 4]| -> Vec<f32> {
            let mut radii: Vec<_> = pieces
                .iter()
                .flat_map(|(_, piece)| of(&piece.corners))
                .collect();
            radii.retain(|radius| *radius > 0.);
            radii
        };
        assert_eq!(corners(|corners| corners.x), [4., 5., 6.]);
        assert_eq!(corners(|corners| corners.y), [3., 5., 6.]);
        let mut covered = 0.;
        for (key, piece) in &pieces {
            let [left, top, right, bottom] = piece.edges;
            covered += (right - left) * (bottom - top);
            let from = [left.floor() as usize - 3, top.floor() as usize - 1];
            let part = key.resample(&photo);
            for (nth, pixel) in part.as_chunks::<4>().0.iter().enumerate() {
                let [x, y] = [nth % key.size[0] as usize, nth / key.size[0] as usize];
                let at = (from[1] + y) * whole.size[0] as usize + from[0] + x;
                assert_eq!(*pixel, pixels.as_chunks::<4>().0[at], "{fit:?} at {x}, {y}");
            }
        }
        assert_eq!(covered, (40.5 - 3.25) * (33.25 - 1.5));
    }
}

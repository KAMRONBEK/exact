//! Pages drawn on this machine's GPU. `uniform/README.md` says how to run it.
#![cfg(any(
    target_os = "android",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
))]
#[path = "support/area.rs"]
mod area;
#[path = "support/device.rs"]
mod device;
#[cfg(target_os = "macos")]
#[path = "support/layers.rs"]
mod layers;
#[path = "../../../painted/tests/support/mod.rs"]
mod support;

use area::{Seen, bulge};
use device::{Pages, Screen, Step, Window};
use exact_painted::{Part, Read, read_part};
use exact_scene::{
    BoxShadow, ClipRect, ColourRole, ForegroundBlur, Placed, Producer, ScrollExtent, Snapshot,
    shadow::{ShadowLayer, encode_base64_wire},
};
use exact_uniform::{
    Again, Card, Colours, Corners, Glyph, Item, Manner, Page, Picture, Pictures, Pull, Scheme,
    Texts, Vectors, lower, lower_rest,
};
use exact_uniform_text::BundledShaper;
use exact_vector::{Catalogue, lower::lower_catalogue, shapes::Drawing};
#[cfg(target_os = "macos")]
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceDisplayP3};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

const PAGE: [u8; 3] = [255; 3];
/// The pages of `painted`'s pixel check that are boxes with solid borders.
const BOXES: [&str; 5] = ["border", "overlap", "clip", "round-clip", "hidden"];
/// A page of this check, its size in points, and how far the content of each clipper in it
/// has moved right and down, in points.
struct Own {
    name: &'static str,
    page: &'static str,
    size: [u32; 2],
    moved: &'static [[i32; 2]],
}
const OWN: &[Own] = &[
    Own {
        name: "text",
        page: "text",
        size: [200, 176],
        moved: &[],
    },
    Own {
        name: "underline",
        page: "underline",
        size: [200, 142],
        moved: &[],
    },
    Own {
        name: "runs",
        page: "runs",
        size: [200, 186],
        moved: &[],
    },
    Own {
        name: "vector",
        page: "vector",
        size: [200, 168],
        moved: &[],
    },
    Own {
        name: "drawing",
        page: "drawing",
        size: [200, 82],
        moved: &[],
    },
    Own {
        name: "paint",
        page: "paint",
        size: [200, 82],
        moved: &[],
    },
    Own {
        name: "button",
        page: "button",
        size: [280, 204],
        moved: &[],
    },
    scroll("scroll-start", &[]),
    scroll("scroll-within", &[[0, -29], [-41, -17]]),
    scroll("scroll-end", &[[0, -103], [-60, -53]]),
    picture("picture", &[]),
    picture("picture-end", &[[0, -91]]),
    Own {
        name: "tint",
        page: "tint",
        size: [200, 116],
        moved: &[],
    },
    cut("cut", &[]),
    cut("cut-end", &[[0; 2], [0; 2], [0; 2], [0; 2], [0, -48]]),
    // More rounded clips than one uniform buffer holds.
    Own {
        name: "many",
        page: "many",
        size: [200, 150],
        moved: &[],
    },
    gradient("gradient", &[]),
    gradient("gradient-end", &[[0, -46]]),
    shadow("shadow", &[]),
    shadow("shadow-end", &[[0, -52]]),
    Own {
        name: "sides",
        page: "sides",
        size: [200, 150],
        moved: &[],
    },
    Own {
        name: "dashes",
        page: "dashes",
        size: [200, 192],
        moved: &[],
    },
    Own {
        name: "washes",
        page: "washes",
        size: [200, 304],
        moved: &[],
    },
    Own {
        name: "curve",
        page: "curve",
        size: [200, 148],
        moved: &[],
    },
    fade("fade", &[]),
    fade("fade-end", &[[0; 2], [0, -41]]),
    shade("shade", &[]),
    shade("shade-end", &[[0, -37]]),
    blur("blur", &[]),
    blur("blur-end", &[[0, -31]]),
];
const fn fade(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "fade",
        size: [180, 205],
        moved,
    }
}

const fn gradient(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "gradient",
        size: [200, 246],
        moved,
    }
}

const fn shadow(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "shadow",
        size: [200, 304],
        moved,
    }
}

const fn blur(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "blur",
        size: [200, 260],
        moved,
    }
}

const fn shade(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "shade",
        size: [200, 300],
        moved,
    }
}

const fn cut(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "cut",
        size: [180, 196],
        moved,
    }
}
const fn picture(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "picture",
        size: [200, 206],
        moved,
    }
}
const fn scroll(name: &'static str, moved: &'static [[i32; 2]]) -> Own {
    Own {
        name,
        page: "scroll",
        size: [160, 142],
        moved,
    }
}
/// How far a channel may be from the exact covered area.
const AREA: u8 = 3;
/// How far Core Animation's own round corners, of a box that scrolls, may be from the page's.
#[cfg(target_os = "macos")]
const CORNER: u8 = 32;

type Image = (u32, u32, Vec<u8>);

/// Read when the test runs, so that a built test can be carried to another machine.
fn directory(path: &str) -> PathBuf {
    Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").expect("run by Cargo")).join(path)
}

fn own(name: &str) -> Option<&'static Own> {
    OWN.iter().find(|own| own.name == name)
}

fn list(name: &str) -> Listed {
    let (plan, vectors) = plan(name);
    (with_scene(plan, exact_painted::read).unwrap(), vectors)
}

/// A page for the engine, and the drawings of its vectors.
fn plan(name: &str) -> (exact_plan::Plan, Vectors) {
    let path = match own(name) {
        Some(own) => directory("tests/pages").join(own.page),
        None => directory("../../painted/tests/pixels").join(name),
    };
    let app = path.join("app.contract");
    if app.exists() {
        let plan = contract::compile_path(&app).unwrap();
        let vectors = vectors(&plan).unwrap();
        return (plan, vectors);
    }
    let page = std::fs::read_to_string(path.with_extension("contract")).unwrap();
    let vectors = vectors(&contract::compile(&page).unwrap()).unwrap();
    // The engine here is a Mac app's, which takes no gradient. The drawing has all that is in its `svg`.
    let page = page.split("        defs:").next().unwrap();
    (contract::compile(page).unwrap(), vectors)
}

/// A page's display list, and the drawings of its vectors.
type Listed = (Read, Vectors);

/// A page with its text laid out in the renderer's font. One in a folder has a manifest too.
fn page_list(page: &str) -> Result<Listed, String> {
    plan_list(contract::compile(page).unwrap())
}

fn plan_list(plan: exact_plan::Plan) -> Result<Listed, String> {
    let vectors = vectors(&plan)?;
    Ok((with_scene(plan, exact_painted::read)?, vectors))
}

fn opened(plan: exact_plan::Plan) -> support::Harness {
    support::start_with(plan, |engine| {
        let driver = || {
            let shaper = Rc::new(RefCell::new(BundledShaper::default()));
            exact_core_layout::driver_all_with_inline(shaper)
        };
        engine.set_tier2_layout_factory(Box::new(driver), Box::new(()));
    })
}

fn with_scene<R>(plan: exact_plan::Plan, read: impl FnOnce(&Snapshot) -> R) -> R {
    let session = opened(plan);
    let mut tables = session.snapshot().tables();
    let nodes = session.engine.style_snapshot().unwrap();
    let mut casts = vec![];
    for (name, glyph, [offset_x, offset_y, blur], colour) in CASTS {
        let Some(node) = nodes.find_by_test_id(name) else {
            continue;
        };
        let layer = ShadowLayer {
            drop: true,
            glyph,
            offset_x,
            offset_y,
            blur,
            light_rgba: colour,
            dark_rgba: colour,
            ..ShadowLayer::default()
        };
        casts.push((node, encode_base64_wire(&[layer]).unwrap()));
    }
    let blurs = BLURS.iter().filter_map(|(name, deviation)| {
        let node = nodes.find_by_test_id(name)?;
        let row = (ForegroundBlur::new(node, *deviation), String::new());
        Some((u64::from(node), row))
    });
    tables.sides.foreground_blurs.extend(blurs);
    if casts.is_empty() && tables.sides.foreground_blurs.is_empty() {
        return read(session.snapshot());
    }
    for (node, wire) in casts {
        let row = BoxShadow {
            node,
            ..BoxShadow::default()
        };
        tables.sides.shadows.insert(node.into(), (row, wire));
    }
    let mut scene = Snapshot::default();
    let whole = Producer::new(1, 1).unwrap().walked(tables);
    scene.apply(&whole.unwrap().unwrap()).unwrap();
    read(&scene)
}

/// The deviation of the blur of each element, by its `testId`, which is put into the scene as [`CASTS`] are.
const BLURS: [(&str, f32); 7] = [
    ("cover", 2.),
    ("large", 9.),
    ("faint", 3.),
    ("words", 1.5),
    ("spot", 8.),
    ("framed", 9.),
    ("list", 4.),
];

/// The shadows of a page's texts, and those of the content of other elements, by the `testId` of each. An
/// engine for AppKit has no such styles, so they are put into its scene. After the offset is the deviation.
const CASTS: [(&str, bool, [f32; 3], u32); 14] = [
    ("sharp", true, [2., 2., 0.], 0xffb0_00ff),
    ("glow", true, [0., 0., 4.], 0x0a62_d6ff),
    ("soft", true, [0., 1., 1.5], 0x0000_00ff),
    ("card", false, [0., 4., 5.], 0x0000_0066),
    ("open", false, [3., 4., 3.], 0x0a62_d6ff),
    ("clear", false, [0., 4., 4.], 0x0000_0099),
    ("round", false, [4., 4., 0.], 0xd62a_0aff),
    ("border", false, [0., 3., 2.], 0xd62a_0aff),
    ("twice", false, [5., 5., 0.], 0x0a62_d6ff),
    ("inner", false, [0., 0., 2.], 0x0000_00ff),
    ("scrolled", true, [0., 2., 2.], 0xd62a_0aff),
    ("photo", false, [0., 6., 10.], 0x0000_0080),
    ("end", true, [1., 1., 0.], 0x22a0_6bff),
    ("around", false, [0., 5., 3.], 0x0000_00aa),
];

fn vectors(plan: &exact_plan::Plan) -> Result<Vectors, String> {
    let (records, refused) = lower_catalogue(plan, None, Catalogue::Uikit);
    if let Some(refused) = refused.first() {
        return Err(format!("{}; fix: {}", refused.what, refused.fix));
    }
    let mut vectors = Vectors::default();
    for record in records {
        vectors.insert(record.site, Drawing::read(&record.encode()?)?);
    }
    Ok(vectors)
}

/// A page's width and height in device pixels.
fn size(name: &str, scale: u32) -> [u32; 2] {
    match own(name) {
        Some(own) => own.size.map(|side| side * scale),
        None => {
            let (width, height, _) = exact2(name, scale);
            [width, height]
        }
    }
}

/// How far each node's content has moved, in device pixels.
fn scrolled(name: &str, page: &Page, scale: u32) -> impl Fn(u32) -> [i32; 2] + use<> {
    let moved = own(name).map_or(&[][..], |own| own.moved);
    let clippers = page.groups[1..].iter().map(|group| group.node);
    let moved: Vec<_> = clippers.zip(moved).collect();
    // An odd number of pixels at both scales.
    let pixels = move |by: i32| by * scale as i32 - by.signum() * (scale as i32 - 1);
    move |node| {
        let of = moved.iter().find(|(clipper, _)| *clipper == node);
        of.map_or([0, 0], |(_, by)| by.map(pixels))
    }
}

fn read(path: &Path) -> Image {
    let file = std::fs::File::open(path).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    (info.width, info.height, pixels)
}

fn write(path: &Path, (width, height, pixels): &Image) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, *width, *height);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(pixels)
        .unwrap();
}

/// exact2's image of a page, whose size every other image of it has.
fn exact2(name: &str, scale: u32) -> Image {
    read(&directory("../../painted/tests/pixels").join(format!("{name}-{scale}x.png")))
}

fn page((list, vectors): &Listed, scale: u32) -> Page {
    lower(
        &list.display,
        &list.clippers,
        &named(),
        vectors,
        Scheme::Light,
        scale as f32,
    )
    .unwrap()
}

/// The pictures' names, in the order of `pictures`.
const NAMES: [&str; 2] = ["photo", "clear"];

fn named() -> Pictures {
    let mut known = Pictures::default();
    for (name, picture) in NAMES.iter().zip(pictures()) {
        known.insert(name, picture.size);
    }
    known
}

/// A gradient under rings, and one that fades out to the right.
fn pictures() -> [Picture; 2] {
    let picture = |[width, height]: [u32; 2], pixel: &dyn Fn(u32, u32) -> [u32; 4]| {
        let rows = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let pixels = rows.flat_map(|(x, y)| pixel(x, y).map(|channel| channel as u8));
        Picture {
            size: [width, height],
            pixels: pixels.collect(),
        }
    };
    let ring = |x, y| (x * x + y * y) / 700 % 2;
    [
        picture([120, 150], &|x, y| [x * 2, y, 90 + ring(x, y) * 120, 255]),
        picture([44, 30], &|x, y| [230, y * 8, 40, 255 - x * 5]),
    ]
}

/// The pixels that differ by more than `within` in some channel: where, and by how much.
fn differing(a: &[u8], b: &[u8], width: u32, within: u8) -> Vec<((u32, u32), u8)> {
    assert_eq!(a.len(), b.len());
    let most = |(a, b): (&[u8], &[u8])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let by = a.chunks(4).zip(b.chunks(4)).map(|pair| most(pair).unwrap());
    (0..)
        .zip(by)
        .filter(|(_, by)| *by > within)
        .map(|(i, by)| ((i % width, i / width), by))
        .collect()
}

fn still(_: u32) -> [i32; 2] {
    [0, 0]
}

/// Pages at both scales, on one device.
fn each<'a>(
    pages: impl IntoIterator<Item = &'a str>,
    mut check: impl FnMut(&mut Screen, &str, u32) -> Result<(), String>,
) {
    let mut screen = Screen::open();
    let mut failures = vec![];
    for name in pages {
        for scale in [1, 2] {
            if let Err(why) = check(&mut screen, name, scale) {
                failures.push(format!("{name}@{scale}x: {why}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn all() -> impl Iterator<Item = &'static str> {
    BOXES.into_iter().chain(OWN.iter().map(|own| own.name))
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn every_pixel_holds_its_covered_area() {
    each(all(), |screen, name, scale| {
        let page = page(&list(name), scale);
        let size = size(name, scale);
        let scrolled = scrolled(name, &page, scale);
        let drawn = screen.draw(size, PAGE, &page, &pictures(), &scrolled);
        let seen = Seen {
            page: &page,
            pictures: &pictures(),
            scrolled: &scrolled,
        };
        match differing(&drawn, &seen.draw(size, PAGE), size[0], AREA)[..] {
            [] => Ok(()),
            [first, ..] => Err(format!("differs from the covered area first at {first:?}")),
        }
    });
}

/// How far Core Animation's continuous corner stands in from a side, measured from a `CALayer` with a
/// radius of 400 pixels at every twentieth of it along the other side, less what a circle does.
#[test]
fn a_continuous_corner_is_core_animations() {
    let measured = [
        0.0007, 0.0018, 0.0039, 0.0059, 0.0086, 0.0112, 0.0141, 0.0160, 0.0171, 0.0172, 0.0161,
        0.0137, 0.0109, 0.0088, 0.0071, 0.0059, 0.0047, 0.0036, 0.0026, 0.0016, 0.0007, 0.0001,
    ];
    for (nth, measured) in measured.into_iter().enumerate() {
        let at = 0.45 + nth as f64 * 0.05;
        assert!((bulge(at) - measured).abs() < 0.002, "{at} {measured}");
    }
}

/// exact2 is the oracle for what is drawn where. Its edges are not compared: its rasterizer
/// is up to 31/255 from the area an edge covers.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn pixels_away_from_an_edge_are_exact2s() {
    each(BOXES, |screen, name, scale| {
        let page = page(&list(name), scale);
        let (width, height, expected) = exact2(name, scale);
        let drawn = screen.draw([width, height], PAGE, &page, &pictures(), still);
        let seen = Seen {
            page: &page,
            pictures: &pictures(),
            scrolled: &still,
        };
        let edges = seen.edges([width, height]);
        let stray = differing(&drawn, &expected, width, 0)
            .into_iter()
            .find(|((x, y), _)| !edges[(y * width + x) as usize]);
        stray.map_or(Ok(()), |stray| {
            Err(format!("differs from exact2 at {stray:?}"))
        })
    });
}

/// Compares with a stored picture, or with `EXACT_UNIFORM_WRITE=1` stores this one. The
/// stored pictures were drawn by the pinned software Vulkan driver.
fn stored(
    name: &str,
    image: Image,
    differs: impl Fn((u32, u32), u8) -> bool,
) -> Result<(), String> {
    let path = directory("tests/pictures").join(format!("{name}.png"));
    if std::env::var_os("EXACT_UNIFORM_WRITE").is_some() {
        write(&path, &image);
        return Ok(());
    }
    let mut differing = differing(&image.2, &read(&path).2, image.0, 0);
    let rounded = differing.len();
    differing.retain(|(at, by)| differs(*at, *by));
    eprintln!(
        "{name}: {rounded} pixels differ, {} of them wrongly",
        differing.len()
    );
    let first = differing.first();
    first.map_or(Ok(()), |first| {
        Err(format!(
            "{} pixels differ, first at {first:?}",
            differing.len()
        ))
    })
}

/// The same picture on every device, but for the last step where a colour is blended with the
/// one under it, which devices round differently (LLP 1172.023.007 D3).
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn every_device_draws_the_stored_picture() {
    each(all(), |screen, name, scale| {
        let size @ [width, height] = size(name, scale);
        let page = page(&list(name), scale);
        let scrolled = scrolled(name, &page, scale);
        let drawn = screen.draw(size, PAGE, &page, &pictures(), &scrolled);
        let seen = Seen {
            page: &page,
            pictures: &pictures(),
            scrolled: &scrolled,
        };
        let blended = seen.blended(size);
        stored(
            &format!("{name}-{scale}x"),
            (width, height, drawn),
            |(x, y), by| by > 1 || !blended[(y * width + x) as usize],
        )
    });
}

/// A page whose texts are kept is drawn as the page of all its letters is, the first time and again.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn a_page_of_kept_texts_is_the_page() {
    let mut kept = 0;
    each(all(), |screen, name, scale| {
        let size = size(name, scale);
        let listed @ (list, vectors) = &list(name);
        let page = page(listed, scale);
        let scrolled = scrolled(name, &page, scale);
        let whole = screen.draw(size, PAGE, &page, &pictures(), &scrolled);
        let manner = Manner {
            scheme: Scheme::Light,
            scale: scale as f32,
            by: [0.; 2],
            looks: &[],
            lines: &[],
            colours: Colours::default(),
        };
        for _ in 0..2 {
            let (page, refused) =
                lower_rest(&list.display, &list.clippers, &named(), vectors, manner);
            assert_eq!(refused, [""; 0]);
            kept += page.texts.len();
            let drawn = screen.draw(size, PAGE, &page, &pictures(), &scrolled);
            let differing = differing(&drawn, &whole, size[0], 0);
            if let Some(first) = differing.first() {
                let count = differing.len();
                return Err(format!("{count} pixels differ, first at {first:?}"));
            }
        }
        Ok(())
    });
    assert!(kept > 0);
}

/// Coverage is the same number on every device. White over black shows it: that blend has
/// nothing to round.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn every_device_covers_the_same_part_of_each_pixel() {
    each(all(), |screen, name, scale| {
        let size @ [width, height] = size(name, scale);
        let mut page = page(&list(name), scale);
        let scrolled = scrolled(name, &page, scale);
        let mut all = vec![0; (width * height * 4) as usize];
        // Each box alone. Every other glyph is clear of the last, so two frames show them all.
        let mut frames = vec![vec![], vec![]];
        for mut item in page.items.iter().skip(1).cloned() {
            match &mut item {
                Item::Quad(index) => {
                    page.quads[*index as usize].colour = [255; 4];
                    frames.push(vec![item]);
                }
                Item::Image(index) => {
                    if let Some(tint) = &mut page.images[*index as usize].tint {
                        *tint = [255; 4];
                    }
                    frames.push(vec![item]);
                }
                Item::Gradient(_) => frames.push(vec![item]),
                Item::Shadow(index) => {
                    page.shadows[*index as usize].colour = [255; 4];
                    frames.push(vec![item]);
                }
                // Two of its sides, for with four alike it is one box.
                Item::Border(index) => {
                    page.borders[*index as usize].colours = [[255; 4], [0; 4], [255; 4], [0; 4]];
                    frames.push(vec![item]);
                }
                Item::Shade(index) => {
                    let shade = &mut page.shades[*index as usize];
                    shade.colour = [255; 4];
                    for image in &mut shade.images {
                        image.tint = Some([255; 4]);
                    }
                    frames.push(vec![item]);
                }
                Item::Outlined(outlined) => {
                    outlined.colour = [255; 4];
                    frames.push(vec![item]);
                }
                Item::Glyph(glyph) => {
                    glyph.colour = [255; 4];
                    frames[0].push(item);
                    frames.swap(0, 1);
                }
                Item::Letters(_) => unreachable!("`lower` gives each letter by itself"),
            }
        }
        for items in frames {
            let drawn = screen.draw(
                size,
                [0; 3],
                &Page {
                    items,
                    quads: page.quads.clone(),
                    images: page.images.clone(),
                    gradients: page.gradients.clone(),
                    shadows: page.shadows.clone(),
                    borders: page.borders.clone(),
                    shades: page.shades.clone(),
                    washes: page.washes.clone(),
                    groups: page.groups.clone(),
                    ..Page::default()
                },
                &pictures(),
                &scrolled,
            );
            all.iter_mut()
                .zip(drawn)
                .for_each(|(most, drawn)| *most = drawn.max(*most));
        }
        stored(
            &format!("{name}-{scale}x-coverage"),
            (width, height, all),
            |_, _| true,
        )
    });
}

/// A page as tiles, scrolled there and back, is the page drawn whole. A pixel that is blended in
/// a layer over another is rounded once more.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn tiles_put_together_are_the_page() {
    let mut screen = Screen::open();
    for (own, scale) in OWN.iter().flat_map(|own| [(own, 1), (own, 2)]) {
        let page = page(&list(own.name), scale);
        let size = own.size.map(|side| side * scale);
        let mut window = Window::open();
        window.show(&page);
        let there = scrolled(own.name, &page, scale);
        let still: &dyn Fn(u32) -> [i32; 2] = &still;
        for (step, moved) in [still, &there, still].into_iter().enumerate() {
            let whole = screen.draw(size, PAGE, &page, &pictures(), moved);
            let tiled = window.look(size, PAGE, &pictures(), moved);
            // The corners of a rounded scroller are the window system's.
            let within = if own.page == "cut" { AREA } else { 1 };
            let wrong = differing(&tiled, &whole, size[0], within);
            assert!(
                wrong.is_empty(),
                "{} at {scale}x, step {step}: {} pixels, first {:?}",
                own.name,
                wrong.len(),
                &wrong[..wrong.len().min(4)]
            );
            eprintln!(
                "{} at {scale}x, step {step}: {} pixels a step off, {} tiles drawn",
                own.name,
                differing(&tiled, &whole, size[0], 0).len(),
                window.drawn
            );
        }
    }
}

/// One frame that draws a page and a box in it that has a page of its own is the page, wherever the box
/// is among what the page draws.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn a_frame_of_several_pages_is_the_page() {
    let (mut screen, mut pages) = (Screen::open(), Pages::open());
    let mut count = 0;
    for own in OWN {
        let size = own.size.map(|side| side * 2);
        let (plan, vectors) = plan(own.name);
        with_scene(plan, |scene| {
            let of = |top, apart: &[u32]| {
                let read = read_part(
                    scene,
                    Part {
                        top,
                        apart,
                        ..Part::default()
                    },
                )
                .unwrap();
                page(&(read, vectors.clone()), 2)
            };
            let all = of(None, &[]);
            let there = scrolled(own.name, &all, 2);
            let expected = screen.draw(size, PAGE, &all, &pictures(), &there);
            let read = exact_painted::read(scene).unwrap();
            let mut nodes: Vec<u32> = read.display.iter().map(|drawing| drawing.node).collect();
            nodes.sort_unstable();
            nodes.dedup();
            for node in nodes {
                let apart = [node];
                let around = of(None, &apart);
                // What fades together is one picture.
                if around.apart.is_empty() || !all.fades.is_empty() {
                    continue;
                }
                let parts = [(node, of(Some(node), &[]))];
                let step = [Step {
                    scrolled: &there,
                    pull: None,
                }];
                let drawn = pages.draw(size, PAGE, &around, &parts, &pictures(), &step);
                let Some(drawn) = drawn else { continue };
                let wrong = differing(&drawn[0].0, &expected, size[0], 0);
                assert!(
                    wrong.is_empty(),
                    "{}, node {node}: {} pixels, first {:?}",
                    own.name,
                    wrong.len(),
                    &wrong[..wrong.len().min(4)]
                );
                count += 1;
            }
        });
    }
    eprintln!("{count} boxes apart");
    assert!(count > 80);
}

/// A list of cards between two bars, one of which it shows through.
fn feed() -> String {
    let cards = (0..14).map(|nth| {
        format!(
            "          row gap=8 padding=6 border-radius=10 flex-shrink=0 background-color=\"#fff\":\n            \
             image \"photo\" width=36 height=28 border-radius=4 object-fit=\"cover\" alt=\"\"\n            \
             column:\n              \
             text \"Card {nth}\" font-size=15\n              \
             text \"Under it\" font-size=11 color=\"#777\"\n"
        )
    });
    format!(
        "component Feed:\n  view:\n    \
         box position=\"relative\" width=180 height=240 background-color=\"#efe9dd\":\n      \
         scroll width=180 height=240:\n        \
         column padding=8 gap=8:\n{}      \
         row position=\"absolute\" top=0 left=0 width=180 height=30 background-color=\"#ffffffc0\":\n        \
         text \"Over it\" font-size=15\n      \
         row position=\"absolute\" bottom=0 left=0 width=180 height=26 background-color=\"#1c1b19\":\n        \
         text \"Below\" font-size=13 color=\"#fff\"\n",
        cards.collect::<String>()
    )
}

/// A list with a field below it on a page of a height, as the keyboard leaves it.
fn chat(height: u32) -> exact_plan::Plan {
    let rows = (0..12).map(|nth| {
        format!(
            "          row padding=8 border-radius=8 flex-shrink=0 background-color=\"#fff\":\n            \
             text \"Message {nth}\" font-size=15\n"
        )
    });
    let page = format!(
        "component Chat:\n  view:\n    \
         column width=180 height={height} background-color=\"#efe9dd\":\n      \
         box height=30 flex-shrink=0 background-color=\"#1c1b19\":\n        \
         text \"Anna\" font-size=15 color=\"#fff\"\n      \
         scroll flex-grow=1 flex-basis=0 min-height=0:\n        \
         column padding=8 gap=8:\n{}      \
         row padding=6 flex-shrink=0 border-top-width=1 border-color=\"#777\" background-color=\"#ffffffc0\":\n        \
         text \"Write to Anna\" font-size=13\n",
        rows.collect::<String>()
    );
    contract::compile(&page).unwrap()
}

/// A page with a colour of the platform's in each place, as a host that knows their numbers gives them.
#[test]
fn each_colour_of_the_platforms_is_the_hosts() {
    let page = r##"component App:
  view:
    column background-color="Canvas":
      box width=9 height=9 border="1px solid" background-color="-exact-system-blue"
      text "a" color="-exact-secondary-label"
      text:
        text "b "
        text "c" color="-exact-system-red"
        text "d"
        text "E" color="light-dark(#111111, #222222)" text-transform="uppercase"
        text "f" color="#000000"
      image "photo" width=9 height=9 alt="" -exact-tint-color="-exact-system-green"
"##;
    let plan = contract::compile(page).unwrap();
    let shown = |role: ColourRole| (role as u32) << 8 | 0xff;
    let of = |_, _, role, own| match ColourRole::of(role)? {
        ColourRole::None => Some(own),
        role => Some([shown(role); 2]),
    };
    let (page, refused) = with_scene(plan, |scene| {
        let read = exact_painted::read(scene).unwrap();
        let manner = Manner {
            scheme: Scheme::Dark,
            scale: 1.,
            by: [0.; 2],
            looks: &[],
            lines: &[],
            colours: Colours {
                of: &of,
                all: false,
            },
        };
        let vectors = Vectors::default();
        lower_rest(&read.display, &read.clippers, &named(), &vectors, manner)
    });
    assert_eq!(refused, [""; 0]);
    let colours = page.items.iter().flat_map(|item| match item {
        Item::Quad(index) => vec![page.quads[*index as usize].colour],
        Item::Letters(index) => page.texts[*index as usize].letters.colours(),
        Item::Image(index) => vec![page.images[*index as usize].tint.unwrap()],
        other => panic!("no colour: {other:?}"),
    });
    let mut colours: Vec<_> = colours.map(u32::from_be_bytes).collect();
    colours.dedup();
    let text = shown(ColourRole::CanvasText);
    let expected = [
        shown(ColourRole::Canvas),
        shown(ColourRole::SystemBlue),
        text,
        shown(ColourRole::SecondaryLabel),
        0xffffffff,
        shown(ColourRole::SystemRed),
        0xffffffff,
        0x222222ff,
        0x000000ff,
        shown(ColourRole::SystemGreen),
    ];
    assert_eq!(colours, expected);
}

/// The text around a run is not published again when only the run's background changes. A text whose runs
/// have no background is published as it is on other hosts.
#[test]
fn a_background_that_comes_later_has_its_box() {
    let page = r##"component Late:
  state late = false
  action mark:
    late = !late
  view:
    column width=200:
      button "Mark" appearance="none" press=mark testId="mark"
      text:
        text "Order 1042 is "
        text "late" background-color=(late ? "#ffd60a" : "transparent")
      text:
        text "Read the "
        text "rules" color="#ff0000" opacity=0.5
"##;
    let mut app = opened(contract::compile(page).unwrap());
    let grounds = |app: &support::Harness| {
        let read = exact_painted::read(app.snapshot()).unwrap();
        assert!(read.display.iter().all(|drawing| drawing.unread.is_none()));
        let decors = read.display.iter().filter_map(|it| it.decor.as_ref());
        let runs = decors.flat_map(|decor| &decor.runs);
        let grounds = runs.map(|run| (run.paint.background_light, run.pieces.len()));
        grounds.collect::<Vec<_>>()
    };
    let lines = app.snapshot().rows::<exact_scene::GlyphLines>().values();
    let boxes = lines.map(|(_, wire)| exact_scene::run_boxes::read(wire).unwrap().len());
    // The first is the text of the button.
    assert_eq!(boxes.collect::<Vec<_>>(), [0, 1, 0]);
    assert_eq!(grounds(&app), []);
    support::press(&mut app, "mark");
    assert_eq!(grounds(&app), [(0xffd60aff, 1)]);
    support::press(&mut app, "mark");
    assert_eq!(grounds(&app), []);
}

/// So the page that the keyboard moves has the pixels of one that is laid out at each height.
#[test]
fn a_page_whose_boxes_are_placed_is_the_page_laid_out_so() {
    // What the host's view has read already is kept from one height to the next.
    let mut texts = Texts::default();
    let mut read = |scene: &Snapshot| {
        let read = texts.read(scene, Part::default()).unwrap();
        page(&(read, Vectors::default()), 2)
    };
    let place = |scene: &Snapshot| {
        let places = (0..scene.node_count()).map(|at| {
            let node = scene.item_at(at).unwrap().node;
            let clip = scene.row::<ClipRect>(node.node).map(|(clip, _)| clip);
            let extent = scene.row::<ScrollExtent>(node.node);
            Placed {
                node: node.node,
                frame: [node.x, node.y, node.width, node.height],
                clip: clip.map_or([0.; 4], |clip| [clip.x, clip.y, clip.width, clip.height]),
                content: extent.map_or(0., |(extent, _)| extent.height),
            }
        });
        let read = exact_painted::read(scene).unwrap();
        (
            page(&(read, Vectors::default()), 2),
            places.collect::<Vec<_>>(),
        )
    };
    let mut shown = with_scene(chat(400), Snapshot::clone);
    let first = read(&shown);
    for height in [380, 301, 200, 333] {
        let (page, places) = with_scene(chat(height), place);
        assert!(read(&shown) != page, "{height}");
        for placed in places {
            shown.place(placed);
        }
        assert!(read(&shown) == page, "{height}");
    }
    let (_, places) = with_scene(chat(400), place);
    for placed in places {
        shown.place(placed);
    }
    assert!(read(&shown) == first);
}

/// Frames of a scroll, each of which copies what it can from the one before, are the page drawn in each
/// place.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn a_scroll_that_copies_is_the_page() {
    let (mut screen, mut pages) = (Screen::open(), Pages::open());
    let mut check = |name: &str, page: &Page, size: [u32; 2], end: &dyn Fn(u32) -> [i32; 2]| {
        // To the end, a part of the way back, and no further.
        let places = [0, 1, 3, 8, 5, 5].map(|part| move |node| end(node).map(|by| by * part / 8));
        let steps = places.each_ref().map(|scrolled| Step {
            scrolled,
            pull: None,
        });
        let drawn = pages.draw(size, PAGE, page, &[], &pictures(), &steps);
        let mut copied = vec![];
        for (nth, (drawn, again)) in drawn.unwrap().iter().enumerate() {
            let expected = screen.draw(size, PAGE, page, &pictures(), &places[nth]);
            let wrong = differing(drawn, &expected, size[0], 0);
            assert!(
                wrong.is_empty(),
                "{name}, frame {nth}, which copies {again:?}: {} pixels, first {:?}",
                wrong.len(),
                &wrong[..wrong.len().min(4)]
            );
            copied.push(*again);
        }
        copied
    };
    for own in OWN.iter().filter(|own| !own.moved.is_empty()) {
        let page = page(&list(own.name), 2);
        let end = scrolled(own.name, &page, 2);
        check(own.name, &page, own.size.map(|side| side * 2), &end);
    }
    let page = page(&page_list(&feed()).unwrap(), 2);
    let scroller = page.groups.iter().find(|group| group.scrolls).unwrap();
    let scroller = scroller.node;
    let end = |node| [0, if node == scroller { -347 } else { 0 }];
    let copied = check("feed", &page, [360, 480], &end);
    // Between the bars, but for as much as each scroll brings from under one.
    let between = |top, bottom, by| {
        let clip = [0, top, 360, bottom];
        Some(Again { by: [0, by], clip })
    };
    let expected = [
        between(60, 428 - 43, -43),
        between(60, 428 - 87, -87),
        between(60, 428 - 217, -217),
        between(60 + 131, 428, 131),
        between(0, 480, 0),
    ];
    assert_eq!(copied[1..], expected);
}

/// Where Android shows the content of a scroller from, of a length and pulled at its start, as its
/// `StretchEffect` has it.
fn stretched(at: f64, long: f64, by: f64) -> f64 {
    let left = long - at;
    let scale = 1. + by * (0.3 + 0.7 * left / long);
    long / (1. + by) - left / scale
}

/// Where a finger that goes Back has two pages, each is as large, as far, as round, as dark and as opaque as its
/// card says, and the one beneath shows only in its own box.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn two_pages_show_as_their_cards_say() {
    let (mut screen, mut pages) = (Screen::open(), Pages::open());
    let all = ["gradient", "border"].map(|name| page(&list(name), 2));
    let size @ [width, height] = [240_u32, 200];
    let grounds = [[250_u8, 240, 20], [20, 60, 250]];
    let boxes = [[20., 30., 220., 180.], [8., 10., 230., 190.]];
    let plain = [0, 1].map(|i| screen.draw(size, grounds[i], &all[i], &pictures(), still));
    let card = |page: usize, scale, by, opaque| Card {
        scale,
        pivot: [[100., 75.], [222., 90.]][page],
        by,
        opaque,
        ground: grounds[page].map(|part| f32::from(part) / 255.),
        ..Card::default()
    };
    let moved = Card {
        radius: 24.,
        line: [3., 0., 0.14],
        ..card(1, 0.93, [-7., 5.], 1.)
    };
    let beneath = Card {
        dim: 0.1,
        ..card(0, 0.98, [-11., 0.], 1.)
    };
    let frames = [
        [card(0, 1., [0.; 2], 1.), card(1, 1., [0.; 2], 1.)],
        [beneath, moved],
        [
            beneath,
            Card {
                opaque: 0.4,
                ..moved
            },
        ],
    ];
    let boxed = [0, 1].map(|page| (&all[page], boxes[page]));
    let shown = pages.cards(size, boxed, &frames);
    let sides = [f64::from(width), f64::from(height)];
    let over = |page: usize, card: &Card, here: [f64; 2], behind: f64, channel: usize| {
        let of = f64::from;
        let [left, top, right, bottom] = boxes[page].map(of);
        let at = [0, 1].map(|i| {
            let pivot = [left, top][i] + of(card.pivot[i]);
            (here[i] - pivot - of(card.by[i])) / of(card.scale) + pivot
        });
        let beside = here[0] < left || here[1] < top || here[0] > right || here[1] > bottom;
        if page == 0 && beside {
            return behind;
        }
        let pixel = |x: f64, y: f64| {
            let [x, y] = [x.clamp(0., sides[0] - 1.), y.clamp(0., sides[1] - 1.)];
            f64::from(plain[page][((y as u32 * width + x as u32) * 4) as usize + channel])
        };
        let [x, y] = at.map(|at| at - 0.5);
        let row = |y| {
            let part = x - x.floor();
            pixel(x.floor(), y) * (1. - part) + pixel(x.floor() + 1., y) * part
        };
        let part = y - y.floor();
        let drawn = row(y.floor()) * (1. - part) + row(y.floor() + 1.) * part;
        let radius = of(card.radius);
        let out = [(at[0], left, right), (at[1], top, bottom)];
        let out =
            out.map(|(at, from, to)| (at - (from + to) / 2.).abs() - (to - from) / 2. + radius);
        let corner = out[0].max(0.).hypot(out[1].max(0.));
        let outside = corner + out[0].max(out[1]).min(0.) - radius;
        let edge = |outside: f64| (0.5 - outside * of(card.scale)).clamp(0., 1.);
        let [line, grey, ink] = card.line.map(of);
        let ink = (1. - edge(outside + line)) * ink;
        let (drawn, dim) = match channel {
            3 => (255., 0.),
            _ => (drawn * (1. - ink) + grey * 255. * ink, of(card.dim)),
        };
        let around = match page {
            0 => of(*card.ground.get(channel).unwrap_or(&1.)) * 255.,
            _ => behind,
        };
        let part = edge(outside) * of(card.opaque);
        (drawn * part + around * (1. - part)) * (1. - dim)
    };
    for (shown, cards) in shown.iter().zip(&frames) {
        let mut most: f64 = 0.;
        for (at, seen) in (0..).zip(shown) {
            let (pixel, channel) = (at / 4, at as usize % 4);
            let here = [pixel % width, pixel / width].map(|at| f64::from(at) + 0.5);
            let behind = over(0, &cards[0], here, 0., channel);
            let wanted = over(1, &cards[1], here, behind, channel);
            most = most.max((wanted - f64::from(*seen)).abs());
        }
        eprintln!("at most {most:.1} steps off");
        assert!(most <= 3.);
    }
}

/// The content of a scroller that is pulled past an end shows where Android's formula puts it, over what
/// is behind it, and nothing else moves.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn a_pulled_scroller_is_stretched_as_android_does() {
    let (mut screen, mut pages) = (Screen::open(), Pages::open());
    let name = "gradient";
    let all = page(&list(name), 2);
    let size @ [width, height] = size(name, 2);
    let scroller = all.groups.iter().find(|group| group.scrolls).unwrap();
    let (node, clip) = (scroller.node, scroller.clip.map(|edge| edge.round() as i32));
    let plain = screen.draw(size, PAGE, &all, &pictures(), still);
    let corner = [clip[0] as f32, clip[1] as f32];
    let sides = [clip[2] - clip[0], clip[3] - clip[1]].map(|side| side as f32);
    for by in [[0., 0.03], [0., -0.03], [0.02, 0.], [-0.01, 0.02]] {
        let pull = Pull {
            node,
            corner,
            size: sides,
            by,
            clip,
            again: false,
        };
        // The second stretches what the first has drawn, and the third has nothing to copy.
        let steps = [Some(pull), Some(pull), None].map(|pull| Step {
            scrolled: &still,
            pull,
        });
        let frames = pages.draw(size, PAGE, &all, &[], &pictures(), &steps);
        let [(drawn, _), (again, _), (rested, _)] = &frames.unwrap()[..] else {
            panic!("three frames")
        };
        assert_eq!((drawn == again, rested == &plain), (true, true));
        let from = |at: u32, axis: usize| {
            let (by, long) = (f64::from(by[axis]), f64::from(sides[axis]));
            let here = f64::from(at) + 0.5 - f64::from(corner[axis]);
            let from = match by < 0. {
                true => long - stretched(long - here, long, -by),
                false => stretched(here, long, by),
            };
            from.clamp(0.5, long - 0.5) + f64::from(corner[axis]) - 0.5
        };
        let expected = |x: u32, y: u32, channel: usize| {
            let inside = (0..2).all(|i| {
                let at = [x, y][i] as i32;
                (clip[i]..clip[i + 2]).contains(&at)
            });
            let pixel = |x: u32, y: u32| {
                let (x, y) = (x.min(width - 1), y.min(height - 1));
                f64::from(plain[((y * width + x) * 4) as usize + channel])
            };
            if !inside {
                return pixel(x, y);
            }
            let (at_x, at_y) = (from(x, 0), from(y, 1));
            let row = |y| {
                let part = at_x.fract();
                pixel(at_x as u32, y) * (1. - part) + pixel(at_x as u32 + 1, y) * part
            };
            let part = at_y.fract();
            row(at_y as u32) * (1. - part) + row(at_y as u32 + 1) * part
        };
        let mut most = 0.;
        for (at, seen) in (0..).zip(drawn) {
            let (pixel, channel) = (at / 4, at as usize % 4);
            let wanted = expected(pixel % width, pixel / width, channel);
            most = f64::max(most, (wanted - f64::from(*seen)).abs());
        }
        eprintln!("pulled by {by:?}: at most {most:.1} steps off");
        assert!(most <= 4.);
        assert_ne!(drawn, &plain);
    }
}

/// Core Animation, asked to draw the layers that hold the tiles, draws the page. It may round once
/// more where a tile is over another colour. The GPU draws the page before in the same work.
#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires a GPU and its shader compiler"]
fn layers_of_tiles_show_the_page() {
    let mut screen = Screen::open();
    let each = |own| {
        [
            (own, 1, false),
            (own, 2, false),
            (own, 1, true),
            (own, 2, true),
        ]
    };
    let mut before = None;
    for (own, scale, lends) in OWN.iter().flat_map(each) {
        let page = page(&list(own.name), scale);
        let size = own.size.map(|side| side * scale);
        let mut layers = layers::Layers::open(size, scale);
        layers.lends = lends;
        layers.show(&page);
        if let Some((page, size)) = before.replace((page.clone(), size)) {
            layers.draw_too(&page, size, scale);
        }
        let there = scrolled(own.name, &page, scale);
        let still: &dyn Fn(u32) -> [i32; 2] = &still;
        for (step, moved) in [still, &there, still].into_iter().enumerate() {
            let whole = screen.draw(size, PAGE, &page, &pictures(), moved);
            let shown = layers.look(&pictures(), moved);
            let within = if own.page == "cut" { CORNER } else { 1 };
            let wrong = differing(&shown, &whole, size[0], within);
            let exact = differing(&shown, &whole, size[0], 0).len();
            eprintln!(
                "{} at {scale}x, step {step}: {exact} pixels a step off",
                own.name
            );
            assert!(
                wrong.is_empty(),
                "{} at {scale}x, step {step}: {} pixels, first {:?}",
                own.name,
                wrong.len(),
                &wrong[..wrong.len().min(4)]
            );
        }
    }
}

/// Tiles in the colours of a display look on it as sRGB ones do, which Core Animation converts.
#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires a GPU and its shader compiler"]
fn tiles_in_the_colours_of_a_display_look_the_same_on_it() {
    // SAFETY: Core Graphics' name lives as long as the process.
    let p3 = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceDisplayP3 })).unwrap();
    let mut before = None;
    for own in OWN {
        let page = page(&list(own.name), 2);
        let size = own.size.map(|side| side * 2);
        let [ours, theirs] = [true, false].map(|converted| {
            let mut layers = layers::Layers::on(&p3, converted, size, 2);
            layers.show(&page);
            if let Some((page, size)) = &before {
                layers.draw_too(page, *size, 2);
            }
            layers.look(&pictures(), scrolled(own.name, &page, 2))
        });
        before = Some((page, size));
        let wrong = differing(&ours, &theirs, size[0], 1);
        let exact = differing(&ours, &theirs, size[0], 0).len();
        eprintln!("{} in P3: {exact} pixels a step off", own.name);
        let some = &wrong[..wrong.len().min(4)];
        assert!(
            some.is_empty(),
            "{}: {} pixels, {some:?}",
            own.name,
            wrong.len()
        );
    }
}

/// A page drawn wrongly must fail the check that the right one passes.
fn refused(name: &str, wrong: impl Fn(&mut Read), fault: impl Fn(&mut Page)) {
    refused_at(&[1, 2], name, wrong, fault);
}

fn refused_at(scales: &[u32], name: &str, wrong: impl Fn(&mut Read), fault: impl Fn(&mut Page)) {
    let mut screen = Screen::open();
    for &scale in scales {
        let size = size(name, scale);
        let mut list = list(name);
        let right = page(&list, scale);
        let scrolled = scrolled(name, &right, scale);
        let seen = Seen {
            page: &right,
            pictures: &pictures(),
            scrolled: &scrolled,
        };
        let right = seen.draw(size, PAGE);
        wrong(&mut list.0);
        let mut page = page(&list, scale);
        fault(&mut page);
        let drawn = screen.draw(size, PAGE, &page, &pictures(), &scrolled);
        assert!(
            !differing(&drawn, &right, size[0], AREA).is_empty(),
            "{name}@{scale}x passed"
        );
    }
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_boxes_out_of_order_are_refused() {
    refused("overlap", |list| list.display.swap(1, 2), |_| ());
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_inner_curve_with_the_outer_radii_is_refused() {
    let fault = |page: &mut Page| {
        let border = |quad: &mut exact_uniform::Quad| {
            if quad.hole != Default::default() {
                quad.hole.corners = quad.outer.corners;
                true
            } else {
                false
            }
        };
        assert!(page.quads.iter_mut().any(border));
    };
    refused("border", |_| (), fault);
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_clip_against_the_scrollers_own_box_is_refused() {
    let wrong = |list: &mut Read| list.clippers[0].clip = list.display[1].rectangle;
    refused("clip", wrong, |_| ());
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_scroller_that_stays_when_the_one_around_it_moves_is_refused() {
    refused("scroll-within", |_| (), |page| page.groups[2].within = 0);
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_square_clip_is_refused() {
    for group in [1, 2, 3, 4, 5] {
        let square = |page: &mut Page| page.groups[group].corners = Corners::default();
        refused("cut", |_| (), square);
    }
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_gradient_two_pixels_along_its_line_is_refused() {
    let along = |page: &mut Page| {
        for gradient in &mut page.gradients {
            let [right, down, whole, part] = gradient.line;
            gradient.line = [right, down, whole, part + 2 * (right + down)];
        }
    };
    refused("gradient", |_| (), along);
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_shadow_a_pixel_low_is_refused() {
    let low = |page: &mut Page| {
        for shadow in &mut page.shadows {
            shadow.origin[1] += 1;
        }
    };
    refused("shadow", |_| (), low);
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_opacity_is_refused() {
    refused("fade", |_| (), |page| page.fades[0].opacity += 9);
    refused("fade", |_| (), |page| page.fades.clear());
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_continuous_corner_as_a_circle_is_refused() {
    let round = |page: &mut Page| {
        for quad in &mut page.quads {
            quad.outer.corners = quad.outer.corners.round();
        }
    };
    refused("curve", |_| (), round);
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_picture_with_square_corners_is_refused() {
    let square = |page: &mut Page| {
        for image in &mut page.images {
            image.shape.corners = Corners::default();
        }
    };
    refused("picture", |_| (), square);
}

/// The page's largest picture is enlarged only at twice the size.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_picture_that_is_not_enlarged_is_refused() {
    let same = |page: &mut Page| {
        let mut found = 0;
        for image in page.images.iter_mut().filter(|it| it.enlarged.is_some()) {
            image.enlarged = None;
            found += 1;
        }
        assert_eq!(found, 1);
    };
    refused_at(&[2], "picture", |_| (), same);
}

fn every_glyph(change: impl Fn(&mut Glyph)) -> impl Fn(&mut Page) {
    move |page| {
        for item in &mut page.items {
            if let Item::Glyph(glyph) = item {
                change(glyph);
            }
        }
    }
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_glyphs_on_whole_pixels_are_refused() {
    refused("text", |_| (), every_glyph(|glyph| glyph.key.quarter = 0));
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_glyphs_a_pixel_low_are_refused() {
    refused("text", |_| (), every_glyph(|glyph| glyph.origin[1] += 1));
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_vector_a_pixel_to_the_right_is_refused() {
    let fault = |page: &mut Page| {
        for item in &mut page.items {
            if let Item::Outlined(outlined) = item {
                outlined.origin[0] += 1;
            }
        }
    };
    refused("vector", |_| (), fault);
}

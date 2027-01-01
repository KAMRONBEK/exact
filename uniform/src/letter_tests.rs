use super::*;
use crate::{
    Face, Item, Page, Pictures, Scheme, Vectors, lower,
    tests::{run, written},
};
use exact_layout::FontStyle;
use exact_painted::{Decor, Drawing, Stroke};

/// "II", 9.3 points apart, as the platform's font 7 has it.
fn lent() -> (Drawing, LetterKey) {
    let mut text = written("II", &FontStyle::default());
    let run = run(&mut text);
    run.face_index = Face::lent(7).index();
    (run.glyphs[0].x, run.glyphs[1].x) = (0., 9.3);
    let key = LetterKey {
        face: run.face_index,
        size: run.size_bits,
        glyph: run.glyphs[0].gid,
    };
    (text, key)
}

fn lowered(text: Drawing, pictures: &Pictures) -> Result<Page, String> {
    let vectors = Vectors::default();
    lower(&[text], &[], pictures, &vectors, Scheme::Light, 2.)
}

#[test]
fn a_form_of_the_platforms_font_is_drawn_from_the_pen() {
    let (text, key) = lent();
    let mut pictures = Pictures::default();
    let square = [(1., -8.), (4., -8.), (4., 0.), (1., 0.)];
    let form = std::iter::once(Seg::Move(1., 0.)).chain(square.map(|(x, y)| Seg::Line(x, y)));
    pictures.letter(key, Letter::Form(form.collect()));
    let items = lowered(text, &pictures).unwrap().items;
    let [Item::Outlined(first), Item::Outlined(second)] = &items[..] else {
        panic!("not two outlines: {items:?}")
    };
    let mask = first.outline.rasterize().unwrap();
    assert_eq!(
        (mask.left, mask.top, mask.width, mask.height),
        (2, -16, 6, 16)
    );
    assert!(mask.coverage.iter().all(|&part| part == 255));
    // 9.3 points are 18 and a half device pixels to the nearest quarter, so half of its first
    // column is covered.
    assert_eq!(second.origin[0] - first.origin[0], 18);
    let mask = second.outline.rasterize().unwrap();
    assert_eq!((mask.width, mask.coverage[0]), (7, 128));
    // An outline is known by its glyph and by the part of a pixel that it stands on.
    assert_ne!(first.outline, second.outline);
}

#[test]
fn the_lines_around_all_letters_are_under_the_first() {
    let (text, key) = lent();
    let mut pictures = Pictures::default();
    let square = [(1., -8.), (4., -8.), (4., 0.), (1., 0.)];
    let form = std::iter::once(Seg::Move(1., 0.)).chain(square.map(|(x, y)| Seg::Line(x, y)));
    pictures.letter(key, Letter::Form(form.chain([Seg::Close]).collect()));
    let own = written("II", &FontStyle::default());
    for text in [text, own] {
        let plain = lowered(text.clone(), &pictures).unwrap().items;
        let stroke = Some(Stroke {
            width: 3.,
            colours: [0xff0000ff, 0],
        });
        let decor = Decor {
            stroke,
            ..Decor::default()
        };
        let decor = Some(Box::new(decor));
        let items = lowered(Drawing { decor, ..text }, &pictures).unwrap();
        let (lines, letters) = items.items.split_at(2);
        assert_eq!(letters, plain);
        for (line, letter) in lines.iter().zip(letters) {
            let Item::Outlined(line) = line else {
                panic!("{line:?}")
            };
            let (letter, origin) = match letter {
                Item::Outlined(it) => (it.outline.rasterize().unwrap(), it.origin),
                Item::Glyph(it) => (exact_uniform_text::rasterize(&it.key).unwrap(), it.origin),
                other => panic!("{other:?}"),
            };
            assert_eq!((line.colour, line.origin), ([255, 0, 0, 255], origin));
            let line = line.outline.rasterize().unwrap();
            // Three device pixels to each side.
            let corner = [line.left - letter.left, line.top - letter.top];
            assert_eq!(corner, [-3, -3]);
            let sides = [(line.width, letter.width), (line.height, letter.height)];
            assert!(sides.iter().all(|(line, letter)| *line == letter + 6));
            // They cover the letter's upper edge, and the corners of what is outside are round.
            let middle = (line.width * 2 + line.width / 2) as usize;
            let seen = (line.coverage[middle], line.coverage[0]);
            assert!(seen.0 == 255 && seen.1 < 64, "{seen:?}");
        }
    }
}

#[test]
fn a_letter_with_colours_is_a_picture_from_a_whole_pixel() {
    let (text, key) = lent();
    let mut pictures = Pictures::default();
    let number = pictures.insert("letter", [48, 48]);
    pictures.letter(key, Letter::Picture(number, [0.2, -14., 16.2, 2.]));
    let page = lowered(text, &pictures).unwrap();
    let [Item::Image(first), Item::Image(second)] = &page.items[..] else {
        panic!("not two pictures: {:?}", page.items)
    };
    let (first, second) = (page.images[*first as usize], page.images[*second as usize]);
    // One raster serves both.
    assert_eq!((first.key, first.key.size), (second.key, [32, 32]));
    assert_eq!(second.shape.edges[0] - first.shape.edges[0], 18.);
}

#[test]
fn a_letter_without_ink_draws_nothing_and_one_not_given_is_refused() {
    let (text, key) = lent();
    let mut pictures = Pictures::default();
    let why = lowered(text.clone(), &pictures).unwrap_err();
    assert!(why.contains("a font that the host did not give"), "{why}");
    pictures.letter(key, Letter::Form([].into()));
    assert_eq!(lowered(text, &pictures).unwrap().items, []);
}

//! Letters skip what other items need, and have the instances that they would have without that.
use super::*;
use crate::{Apart, Border, Fade, Letters, Pattern};
use exact_uniform_text::{Face, GlyphKey};
use std::sync::Arc;

struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
        (self.0 >> 33) as usize % end
    }

    fn edges(&mut self) -> [f32; 4] {
        let [x, y, width, height] = [300, 300, 200, 90].map(|end| self.below(end) as f32);
        [x, y, x + 9. + width, y + 9. + height]
    }
}

/// Letters in groups and colours that change, with borders between them, and fades and views around them.
fn page(dice: &mut Dice, groups: usize) -> Page {
    let mut page = Page {
        groups: vec![Group::PAGE],
        ..Page::default()
    };
    for node in 1..groups {
        let radius = [0., 0., 5.][dice.below(3)];
        page.groups.push(Group {
            node: node as u32,
            within: dice.below(node),
            clip: dice.edges(),
            corners: Corners {
                x: [radius; 4],
                y: [radius; 4],
            },
            scrolls: dice.below(2) == 0,
        });
    }
    let (mut group, mut colour) = (0, [0, 0, 0, 255]);
    for nth in 0..4 * groups + 200 {
        if dice.below(if groups > 99 { 2 } else { 9 }) == 0 {
            group = dice.below(groups) as u32;
        }
        if dice.below(9) == 0 {
            colour[0] = dice.below(3) as u8;
        }
        if dice.below(9) == 0 {
            let outer = Shape {
                edges: dice.edges(),
                ..Shape::default()
            };
            let mut inner = outer;
            inner.edges[3] -= 2.;
            page.items.push(Item::Border(page.borders.len() as u32));
            page.borders.push(Border {
                outer,
                inner,
                colours: [colour; 4],
                patterns: [Pattern::Dashed; 4],
                group,
            });
            continue;
        }
        if dice.below(40) == 0 {
            page.fades.push(Fade {
                items: nth..nth + 1 + dice.below(5),
                opacity: 128,
                group,
            });
        }
        if dice.below(40) == 0 {
            page.apart.push(Apart {
                node: 1,
                over: nth,
                group: 0,
                edges: [0.; 4],
            });
        }
        let size = [16f32, 90.][dice.below(2)];
        page.items.push(Item::Glyph(Glyph {
            key: GlyphKey {
                face: Face::of(400),
                glyph: dice.below(60) as u16,
                size: size.to_bits(),
                scale: 1f32.to_bits(),
                quarter: 0,
            },
            origin: [dice.below(400) as i32, dice.below(400) as i32],
            group,
            colour,
        }));
    }
    // One fade is in another or after it.
    let mut ends = vec![page.items.len()];
    for fade in &mut page.fades {
        while ends.len() > 1 && ends.last().is_some_and(|end| *end <= fade.items.start) {
            ends.pop();
        }
        fade.items.end = fade.items.end.min(*ends.last().unwrap());
        ends.push(fade.items.end);
    }
    page
}

/// The same with each letter as a shade of one mask, which looks the same.
fn shaded(page: &Page) -> Page {
    let mut page = page.clone();
    for item in &mut page.items {
        let Item::Glyph(glyph) = *item else { continue };
        *item = Item::Shade(page.shades.len() as u32);
        page.shades.push(Shade {
            masks: vec![(MaskKey::Glyph(glyph.key), glyph.origin)],
            images: vec![],
            group: glyph.group,
            colour: glyph.colour,
        });
    }
    page
}

#[test]
fn letters_have_the_instances_of_other_items() {
    let (mut textures, mut rooms) = (0, 0);
    for seed in 0..40 {
        let page = page(&mut Dice(seed), [12, 600][usize::from(seed % 20 == 0)]);
        let shaded = shaded(&page);
        let [(ours, atlas), (theirs, _)] = [&page, &shaded].map(|page| {
            let mut atlas = Atlas::open(256);
            let made =
                Instances::of(page, &mut atlas, &mut vec![], vec![], KeptTexts::default()).unwrap();
            (made, atlas)
        });
        assert!(ours.data == theirs.data, "{seed}");
        let marks = |made: &Instances| -> Vec<_> {
            let marks = made.marks.iter();
            marks.map(|mark| (mark.edges, mark.hash)).collect()
        };
        assert_eq!(marks(&ours), marks(&theirs), "{seed}");
        assert_eq!(ours.chunks.len(), theirs.chunks.len(), "{seed}");
        for (a, b) in ours.chunks.iter().zip(&theirs.chunks) {
            let place = |of: &Chunk| (of.instances.clone(), of.group, of.mover, of.bounds);
            assert_eq!(place(a), place(b), "{seed}");
            assert!(
                a.shows == b.shows && (a.fade, a.over) == (b.fade, b.over),
                "{seed}"
            );
        }
        textures = textures.max(atlas.textures());
        rooms = rooms.max(ours.rooms.len());
    }
    assert!(textures > 1 && rooms > 1, "{textures} {rooms}");
}

/// The same with the letters that follow each other in one group as a text, and a line in every other one.
fn texts(page: &Page) -> Page {
    let mut page = page.clone();
    page.fades.clear();
    page.apart.clear();
    for item in std::mem::take(&mut page.items) {
        let Item::Glyph(glyph) = item else {
            page.items.push(item);
            continue;
        };
        let is_last = matches!(page.items.last(), Some(Item::Letters(_)));
        if !is_last
            || page
                .texts
                .last()
                .is_some_and(|text| text.group != glyph.group)
        {
            let mut letters = Letters {
                number: page.texts.len() as u64,
                items: vec![],
                quads: vec![],
            };
            if page.texts.len() % 2 == 0 {
                letters.items.push(Item::Quad(0));
                letters.quads.push(Quad {
                    outer: Shape {
                        edges: [glyph.origin[0] as f32, 7.5, 390., 9.],
                        ..Shape::default()
                    },
                    colour: glyph.colour,
                    ..Quad::default()
                });
            }
            page.push_letters(Arc::new(letters), glyph.group);
        }
        let text = page.texts.last_mut().unwrap();
        let letters = Arc::get_mut(&mut text.letters).unwrap();
        letters.items.push(Item::Glyph(Glyph { group: 0, ..glyph }));
    }
    page
}

#[test]
fn a_kept_text_has_the_instances_of_its_letters() {
    let mut rooms = 0;
    for seed in 0..40 {
        let mut dice = Dice(seed);
        let mut page = texts(&page(&mut dice, [12, 600][usize::from(seed % 20 == 0)]));
        let mut atlas = Atlas::open(256);
        let mut kept = KeptTexts::default();
        let mut made = |page: &Page| {
            let known = std::mem::take(&mut kept);
            let ours = Instances::of(page, &mut atlas, &mut vec![], vec![], known).unwrap();
            let spelled = page.clone().spelled();
            let none = KeptTexts::default();
            let theirs = Instances::of(&spelled, &mut atlas, &mut vec![], vec![], none).unwrap();
            assert!(ours.data == theirs.data, "{seed}");
            for (a, b) in ours.marks.iter().zip(&theirs.marks) {
                assert_eq!((a.edges, a.hash), (b.edges, b.hash), "{seed}");
            }
            for chunk in &ours.chunks {
                let around = ours.marks
                    [chunk.instances.start as usize..chunk.instances.end as usize]
                    .iter()
                    .map(|mark| mark.edges)
                    .reduce(around);
                assert_eq!(around, Some(chunk.bounds), "{seed}");
            }
            rooms = rooms.max(ours.rooms.len());
            kept = ours.kept;
        };
        made(&page);
        made(&page);
        // A group before the others gives each another number and place.
        page.groups.insert(1, Group::PAGE);
        let moved = |group: &mut usize| *group += usize::from(*group > 0);
        page.groups[2..]
            .iter_mut()
            .for_each(|group| moved(&mut group.within));
        page.texts
            .iter_mut()
            .for_each(|text| text.group += u32::from(text.group > 0));
        page.borders
            .iter_mut()
            .for_each(|it| it.group += u32::from(it.group > 0));
        made(&page);
        // The same chain with a second copy of its last group, then without it.
        for group in [1, 0] {
            for text in &mut page.texts {
                if text.group <= 1 {
                    text.group = group;
                }
            }
            made(&page);
        }
        for group in &mut page.groups[2..] {
            group.scrolls = !group.scrolls;
        }
        made(&page);
        for group in &mut page.groups[2..] {
            group.corners = Corners {
                x: [40.; 4],
                y: [40.; 4],
            };
        }
        made(&page);
        // One that cuts elsewhere.
        for group in &mut page.groups[2..] {
            group.clip = dice.edges();
        }
        made(&page);
    }
    assert!(rooms > 1);
}

use super::*;

const SCROLLER: u32 = 7;

fn quad(group: u32, top: f32) -> Quad {
    let (edges, corners) = ([0., top, 64., top + 8.], Corners::default());
    Quad {
        outer: Shape { edges, corners },
        hole: Shape::default(),
        group,
        colour: [0, 0, 128, 255],
    }
}

/// A page of boxes, each by its group, where 1 scrolls and 2 is in 1. The parts are in a group and over so
/// many boxes.
fn page_of(boxes: &[u32], parts: &[(usize, usize)]) -> Page {
    let group = |node, within, scrolls| Group {
        node,
        within,
        clip: [0., 0., 64., 64.],
        corners: Corners::default(),
        scrolls,
    };
    let quads: Vec<Quad> = boxes
        .iter()
        .zip(0..)
        .map(|(group, at)| quad(*group, at as f32 * 8.))
        .collect();
    let part = |(node, &(group, over)): (u32, &(usize, usize))| Apart {
        node,
        group,
        over,
        edges: [0.; 4],
    };
    Page {
        items: (0..quads.len() as u32).map(Item::Quad).collect(),
        quads,
        groups: vec![
            group(0, 0, false),
            group(SCROLLER, 0, true),
            group(8, 1, false),
        ],
        apart: (100..).zip(parts).map(part).collect(),
        ..Page::default()
    }
}

const SIZE: Size = Size {
    width: 64,
    height: 64,
};

/// The frame that a page gives after `set`, and which parts are in the stretched content.
fn frame(page: &Page, set: impl Fn(&mut Whole)) -> (Frame, Vec<usize>) {
    let mut tiles = Tiles::new(Renderer::new(ShaderKey([0; 32]), Format::Rgba8Unorm, 1));
    tiles.show(page).unwrap();
    let mut whole = Whole::new(SIZE, [255; 3], &mut tiles);
    set(&mut whole);
    let (mut spans, _) = tiles.whole(&mut whole, [0; 2], [0, 0, 64, 64], |_| [0; 2]);
    let parts = page.apart.len();
    (0..=parts).for_each(|over| tiles.draw(&mut whole, &mut spans, over));
    let held = (0..parts).filter(|part| spans.holds(*part)).collect();
    let mut copier = Copier::new(ShaderKey([1; 32]), Format::Rgba8Unorm, 1 << 16);
    (whole.finish(Handle::new(1 << 20, 1), &mut copier), held)
}

/// How many boxes are drawn after each of the commands that `begins` picks.
fn counts(frame: &Frame, begins: impl Fn(&Command) -> bool) -> Vec<u32> {
    let mut counts = vec![];
    for command in &frame.commands {
        match command {
            it if begins(it) => counts.push(0),
            Command::SetVertexBuffer(_, _, _, bytes) => {
                *counts.last_mut().unwrap() += (*bytes / 108) as u32;
            }
            _ => {}
        }
    }
    counts
}

/// How many boxes each pass draws, the last on the screen, and which parts are in the stretched content.
fn drawn(boxes: &[u32], parts: &[(usize, usize)], pulls: bool) -> (Vec<u32>, Vec<usize>) {
    let pull = Pull {
        node: SCROLLER,
        corner: [0.; 2],
        size: [64.; 2],
        by: [0., 0.02],
        clip: [0, 0, 64, 64],
        again: false,
    };
    let (frame, held) = frame(&page_of(boxes, parts), |whole| {
        if pulls {
            whole.stretch(pull);
        }
    });
    let passes = counts(&frame, |it| matches!(it, Command::BeginRenderPass(_)));
    (passes, held)
}

#[test]
fn beside_what_is_copied_only_what_shows_there_is_drawn() {
    // A bar, what scrolls, and a bar.
    let page = page_of(&[0, 1, 1, 1, 1, 1, 1, 0], &[]);
    let again = Again {
        by: [0, -4],
        clip: [0, 8, 64, 56],
    };
    let (frame, _) = frame(&page, |whole| whole.copy(again, 100));
    // Above, below, and then the copy.
    let boxes = counts(&frame, |it| matches!(it, Command::SetScissor(_)));
    assert_eq!(boxes, [1, 1, 0]);
}

#[test]
fn what_is_in_a_pulled_scroller_is_drawn_apart_from_the_rest() {
    assert_eq!(drawn(&[0, 1, 2, 0], &[], false), (vec![4], vec![]));
    assert_eq!(drawn(&[0, 1, 2, 0], &[], true), (vec![2, 2], vec![]));
    // The one between two that scroll is under the second, so it stretches with them.
    assert_eq!(drawn(&[0, 1, 0, 1, 0], &[], true), (vec![3, 2], vec![]));
    assert_eq!(drawn(&[0, 0], &[], true), (vec![2], vec![]));
}

#[test]
fn a_part_between_what_a_pulled_scroller_holds_is_held_too() {
    let boxes = [0, 1, 0, 1, 0];
    assert_eq!(drawn(&boxes, &[(1, 2)], true).1, [0]);
    assert_eq!(drawn(&boxes, &[(0, 1), (0, 3), (0, 4)], true).1, [1]);
    // Between it and the scroller's last box is one more.
    assert_eq!(drawn(&boxes, &[(1, 0)], true), (vec![4, 1], vec![0]));
    assert_eq!(drawn(&[0, 0], &[(1, 1)], true).1, [0]);
}

#[test]
fn what_fades_has_the_colour_that_covers_the_screen_behind_it() {
    const BLUE: [u8; 4] = [0, 0, 200, 255];
    let mut page = page_of(&[0, 0], &[(0, 1), (0, 2)]);
    // The layout's units end it above the screen's last edge.
    page.quads[0].outer.edges = [0., 0., 64., 63.99];
    page.quads[0].colour = BLUE;
    let mut tiles = Tiles::new(Renderer::new(ShaderKey([0; 32]), Format::Rgba8Unorm, 1));
    tiles.show(&page).unwrap();
    let mut whole = Whole::new(SIZE, [255; 3], &mut tiles);
    let (mut spans, _) = tiles.whole(&mut whole, [0; 2], [0, 0, 64, 64], |_| [0; 2]);
    let mut plain = |over| {
        tiles.draw(&mut whole, &mut spans, over);
        let veil = Page::veil(&whole, [0, 16, 64, 64], 40);
        assert_eq!(veil.quads[0].colour, [0, 0, 200, 40]);
        [0, 8, 16].map(|top| whole.is_plain([0, top, 64, top + 8]))
    };
    assert_eq!(plain(0), [true; 3]);
    // The second box is from 8 to 16.
    assert_eq!(plain(1), [true, false, true]);
}

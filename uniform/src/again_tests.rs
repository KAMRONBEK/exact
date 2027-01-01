use super::*;
use exact_gpu_device::Command;

const SIZE: Size = Size {
    width: 100,
    height: 200,
};
const SCREEN: [i32; 4] = [0, 0, 100, 200];
const SCROLLER: u32 = 7;
const WHITE: [u8; 4] = [255; 4];
/// A colour that what is behind shows through.
const GLASS: [u8; 4] = [255, 255, 255, 200];

fn quad(group: u32, edges: [f32; 4], colour: [u8; 4]) -> Quad {
    let corners = Corners::default();
    Quad {
        outer: Shape { edges, corners },
        hole: Shape::default(),
        group,
        colour,
    }
}

/// A ground, a list of rows in a scroller that is `clip`, and what is over them.
fn list(clip: [f32; 4], corners: Corners, over: &[Quad]) -> Page {
    let group = |node, clip, corners, scrolls| Group {
        node,
        within: 0,
        clip,
        corners,
        scrolls,
    };
    let screen = SCREEN.map(|edge| edge as f32);
    let rows = (0..60u8).map(|row| {
        let top = f32::from(row) * 10.;
        quad(1, [0., top, 100., top + 8.], [row, 0, 0, 255])
    });
    let mut quads = vec![quad(0, screen, WHITE)];
    quads.extend(rows);
    quads.extend_from_slice(over);
    Page {
        items: (0..quads.len() as u32).map(Item::Quad).collect(),
        quads,
        groups: vec![
            group(0, screen, Corners::default(), false),
            group(SCROLLER, clip, corners, true),
        ],
        ..Page::default()
    }
}

fn tiles(page: &Page) -> Tiles {
    let mut tiles = Tiles::new(Renderer::new(ShaderKey([0; 32]), Format::Rgba8Unorm, 1));
    tiles.show(page).unwrap();
    tiles
}

fn stand(tiles: &Tiles, by: i32) -> Stand {
    let scrolled = |node| if node == SCROLLER { [0, -by] } else { [0; 2] };
    tiles.stand(SIZE, [0; 2], SCREEN, scrolled)
}

/// What is copied when the list goes from one place to another.
fn copied(page: &Page, from: i32, to: i32) -> Option<([i32; 2], [i32; 4])> {
    let page = &tiles(page);
    let (now, was) = (&stand(page, to), Some(&stand(page, from)));
    let again = again(SIZE, &[Stood { page, now, was }], &[]);
    again.map(|again| (again.by, again.clip))
}

const FULL: [f32; 4] = [0., 0., 100., 200.];

#[test]
fn a_scroll_copies_what_it_moved_and_not_what_it_brings() {
    let page = list(FULL, Corners::default(), &[]);
    assert_eq!(copied(&page, 0, 30), Some(([0, -30], [0, 0, 100, 170])));
    assert_eq!(copied(&page, 30, 10), Some(([0, 20], [0, 20, 100, 200])));
    assert_eq!(copied(&page, 30, 30), Some(([0; 2], SCREEN)));
    // Little of it is left on the screen.
    assert_eq!(copied(&page, 0, 180), None);
}

#[test]
fn what_stands_over_a_scroller_is_drawn_and_so_is_where_it_was_copied_to() {
    let bars = [
        quad(0, [0., 0., 100., 20.], WHITE),
        quad(0, [0., 180., 100., 200.], GLASS),
    ];
    let page = list(FULL, Corners::default(), &bars);
    assert_eq!(copied(&page, 0, 30), Some(([0, -30], [0, 20, 100, 150])));
    assert_eq!(copied(&page, 30, 0), Some(([0, 30], [0, 50, 100, 180])));
}

#[test]
fn only_what_a_clip_shows_in_both_frames_is_copied() {
    let page = list([0., 20., 100., 190.], Corners::default(), &[]);
    assert_eq!(copied(&page, 0, 30), Some(([0, -30], [0, 20, 100, 160])));
    // The rounded corners of the scroller stay where they are.
    let corners = Corners {
        x: [5., 5., 0., 0.],
        y: [6., 6., 0., 0.],
    };
    let page = list([0., 20., 100., 190.], corners, &[]);
    assert_eq!(copied(&page, 0, 30), Some(([0, -30], [0, 26, 100, 160])));
    assert_eq!(copied(&page, 30, 0), Some(([0, 30], [0, 56, 100, 190])));
}

#[test]
fn what_a_scroller_shows_through_must_be_one_colour() {
    let line = quad(0, [0., 100., 100., 101.], WHITE);
    let mut page = list(FULL, Corners::default(), &[]);
    let index = page.quads.len() as u32;
    page.quads.push(line);
    page.items.insert(1, Item::Quad(index));
    assert_eq!(copied(&page, 0, 10), Some(([0, -10], [0, 0, 100, 90])));
}

#[test]
fn another_drawing_of_a_page_copies_nothing_of_it() {
    let page = list(FULL, Corners::default(), &[]);
    let (before, page) = (tiles(&page), &tiles(&page));
    let (now, was) = (&stand(page, 0), &stand(&before, 0));
    let stood = |was| [Stood { page, now, was }];
    assert_eq!(again(SIZE, &stood(Some(was)), &[]), None);
    assert_eq!(again(SIZE, &stood(None), &[]), None);
    // It is there as it was, with something that is gone.
    assert_eq!(again(SIZE, &stood(Some(now)), &[was]), None);
}

#[test]
fn a_picture_that_arrives_is_drawn() {
    let mut page = list(FULL, Corners::default(), &[]);
    let photo = pictures::halves(4, 2);
    let pictures = pictures::having(&photo);
    let image = pictures::image((0., 100., 100., 40.), 1);
    let vectors = Vectors::default();
    let image = lower(&[image], &[], &pictures, &vectors, Scheme::Light, 1.).unwrap();
    let [Item::Image(index)] = image.items[..] else {
        panic!("not one picture: {:?}", image.items)
    };
    let image = image.images[index as usize];
    page.push_image(Image { group: 1, ..image });
    let mut page = tiles(&page);
    let was = &stand(&page, 0);
    page.renderer.give(image.key, image.key.resample(&photo));
    let copied = |page: &Tiles, to, was| {
        let (now, was) = (&stand(page, to), Some(was));
        again(SIZE, &[Stood { page, now, was }], &[]).map(|again| again.clip)
    };
    assert_eq!(copied(&page, 10, was), Some([0, 0, 100, 90]));
    let was = &stand(&page, 10);
    assert_eq!(copied(&page, 20, was), Some([0, 0, 100, 190]));
    // Other pixels for it are written into the texture that it has, and the page is drawn with them.
    let was = &stand(&page, 20);
    let mut frame = page.renderer.feed().unwrap();
    frame.commands.clear();
    page.repaint(&image.key, image.key.resample(&photo));
    page.renderer.upload(&mut frame);
    assert!(matches!(frame.commands[..], [Command::WriteTexture(..)]));
    assert_eq!(copied(&page, 20, was), None);
}

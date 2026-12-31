//! Words in black or white, whichever differs more from what is behind them, as Android's setting for text of high
//! contrast asks.
use exact_scene::{LinearGradient, Paint, Snapshot};
use exact_uniform::{Scheme, Use};

const BLACK: u32 = 0x0000_00ff;
const WHITE: u32 = 0xffff_ffff;
/// Black and white differ as much from something that is as light as this.
const MIDDLE: f32 = 0.179;
/// Nobody could read words that differ less than this from what is behind them, so they are over a picture.
const LEAST: f32 = 1.5;

type Pair = [u32; 2];

/// The colours of a page as `of` gives them, but those of its words.
pub fn words<'a>(
    scene: &'a Snapshot,
    scheme: Scheme,
    of: impl Fn(u32, Use, u32, Pair) -> Option<Pair> + 'a,
) -> impl Fn(u32, Use, u32, Pair) -> Option<Pair> + 'a {
    move |node, what, role, own| match what {
        Use::Ink => {
            let own = of(node, what, role, own)?[scheme as usize];
            let mut around = std::iter::successors(Some(node), |&node| scene.parent(node));
            let ground = around.find_map(|node| {
                if scene.row::<LinearGradient>(node).is_some() {
                    return Some(None);
                }
                let (paint, _) = scene.row::<Paint>(node)?;
                let own = [paint.background_light, paint.background_dark];
                let ground = of(node, Use::Ground, role_of(scene, node), own)?[scheme as usize];
                (ground & 255 > 127).then_some(Some(ground))
            });
            let page = [WHITE, BLACK][scheme as usize];
            Some([ink(own, ground.unwrap_or(Some(page))); 2])
        }
        // It has the colour of its letters.
        Use::Line => None,
        _ => of(node, what, role, own),
    }
}

/// The number of the platform's colour that a box has as its background, or 0.
#[cfg(not(exact_no_scene_colours))]
fn role_of(scene: &Snapshot, node: u32) -> u32 {
    let row = scene.row::<exact_scene::ColourRoles>(node);
    row.map_or(0, |(row, _)| row.background as u32)
}

// The scene of an app that uses none of these colours has no table of them.
#[cfg(exact_no_scene_colours)]
fn role_of(_: &Snapshot, _: u32) -> u32 {
    0
}

/// The colour of words over `ground` that the app shows in `own`. A gradient has no one colour, so words over it go the
/// way of their own.
fn ink(own: u32, ground: Option<u32>) -> u32 {
    let own = light(own);
    let seen = ground
        .map(light)
        .filter(|ground| (own.max(*ground) + 0.05) / (own.min(*ground) + 0.05) >= LEAST);
    if seen.map_or(own > MIDDLE, |ground| ground < MIDDLE) {
        WHITE
    } else {
        BLACK
    }
}

/// The relative luminance, as WCAG has it.
fn light(colour: u32) -> f32 {
    let [red, green, blue, _] = colour
        .to_be_bytes()
        .map(|part| (f32::from(part) / 255.).powf(2.2));
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

#[cfg(test)]
#[test]
fn words_go_by_the_nearest_box_that_hides_what_is_behind_it() {
    use exact_scene::{GradientRamp, Item, Node, Producer, Side, Tables};
    let mut tables = Tables::default();
    tables.roots.push(1);
    // Each is in the one before: a dark box in the page, one that lets it through, words, a gradient and words in it.
    for node in 1..=6 {
        tables.items.push(Item {
            node: Node {
                node,
                generation: 1,
                ..Node::default()
            },
            children: (node < 6).then_some(node + 1).into_iter().collect(),
        });
    }
    for (node, colour) in [(2, 0x1010_10ff), (3, 0xffff_ff20)] {
        let row = Paint {
            node,
            background_light: colour,
            background_dark: colour,
            ..Paint::default()
        };
        Paint::of_mut(&mut tables.sides).insert(node.into(), (row, String::new()));
    }
    let ramp = GradientRamp::default();
    let gradient = LinearGradient::new(5, 0., 0., 1., 0., ramp, ramp);
    LinearGradient::of_mut(&mut tables.sides).insert(5, (gradient, String::new()));
    let mut producer = Producer::new(1, 1).unwrap();
    let whole = producer.next(tables).unwrap().unwrap();
    let mut scene = Snapshot::default();
    scene.apply(&whole).unwrap();
    let of = words(&scene, Scheme::Light, |_, _, _, own| Some(own));
    let grey = [0x8080_80ff; 2];
    let seen = [1, 2, 4, 6].map(|node| of(node, Use::Ink, 0, [0x4040_40ff; 2]));
    assert_eq!(
        seen,
        [BLACK, WHITE, WHITE, BLACK].map(|colour| Some([colour; 2]))
    );
    assert_eq!(of(4, Use::Edge, 0, grey), Some(grey));
    assert_eq!(of(4, Use::Line, 0, grey), None);
}

#[cfg(test)]
#[test]
fn black_or_white_is_the_one_that_differs_more() {
    let blue = 0x0969_daff;
    assert_eq!(ink(blue, Some(WHITE)), BLACK);
    assert_eq!(ink(blue, Some(0x0d11_17ff)), WHITE);
    assert_eq!(ink(WHITE, Some(blue)), WHITE);
    // White words on a white page are over a dark picture, and black ones on a black page over a light one.
    assert_eq!(
        [ink(WHITE, Some(WHITE)), ink(BLACK, Some(BLACK))],
        [WHITE, BLACK]
    );
}

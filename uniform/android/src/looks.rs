//! What the host shows otherwise of the elements that a pointer is over (LLP 1172.023.007 D20).
use exact_uniform::{Look, Other, Page, State};

/// The bits of the colours that a look has.
const BACKGROUND: u32 = 1;
/// How far left those of the sides of the border are, from the top one round to the left.
const SIDES: u32 = 1;
const TEXT: u32 = 32;
/// Is alone in the numbers for the node 0: Android's setting for text of high contrast is on.
const CONTRAST: u32 = 64;

#[derive(Default)]
pub struct Looks {
    all: Vec<Look>,
    states: Vec<(State, u32)>,
    /// Whether words are to be black or white.
    pub contrast: bool,
}

impl Looks {
    /// Reads eight numbers for each element: its node, the bits of what the look has, and as 0xAARRGGBB the
    /// colours of the background, the top, right, bottom and left side of the border, and the text.
    pub fn read(numbers: &[i32]) -> Self {
        let mut looks = Self::default();
        for &[node, has, ref colours @ ..] in numbers.as_chunks::<8>().0 {
            let (node, has) = (node as u32, has as u32);
            if has == CONTRAST {
                looks.contrast = true;
                continue;
            }
            // The host gives the colour of the scheme that shows.
            let colour = |at: usize| [(colours[at] as u32).rotate_left(8); 2];
            let mut add = |other| {
                looks.all.push(Look {
                    node,
                    state: State::Over,
                    element: node,
                    other,
                })
            };
            if has & BACKGROUND != 0 {
                add(Other::Background(colour(0)));
            }
            let mut left = has >> SIDES & 15;
            while left != 0 {
                let own = |side: &u32| colour(1 + *side as usize);
                let first = own(&left.trailing_zeros());
                let alike = (0..4).filter(|side| left >> side & 1 != 0 && own(side) == first);
                let alike = alike.fold(0, |all, side| all | 1 << side);
                left &= !alike;
                add(Other::Border(alike as u8, first));
            }
            if has & TEXT != 0 {
                add(Other::Ink(colour(5)));
            }
            looks.states.push((State::Over, node));
        }
        looks.all.sort_by_key(|look| look.node);
        looks
    }

    /// For [`exact_uniform::Manner::looks`].
    pub fn all(&self) -> &[Look] {
        &self.all
    }

    /// The page that was lowered with these, as it looks with them.
    pub fn show(&self, page: Page) -> Page {
        match self.all.is_empty() {
            true => page,
            false => page.while_in(&self.states),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use exact_painted::{Clip, Drawing, Roles};
    use exact_scene::Paint;
    use exact_uniform::{Colours, Manner, Pictures, Scheme, Vectors, lower_rest};

    const BLUE: i32 = 0x8000_00ff_u32 as i32;
    const RED: i32 = 0xffff_0000_u32 as i32;

    pub(crate) fn drawing(node: u32, paint: Option<Paint>) -> Drawing {
        Drawing {
            node,
            rectangle: (0., 0., 40., 40.),
            paint,
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            font: None,
            heading: None,
            colour: None,
            roles: Roles::default(),
            figure: None,
            drawn_by_role: None,
            unread: None,
            clip: Clip::Unclipped,
            within: None,
            faded: None,
        }
    }

    /// The colours of what is drawn, in order.
    fn drawn(display: &[Drawing], looks: &Looks) -> Vec<[u8; 4]> {
        let (page, refused) = lower_rest(
            display,
            &[],
            &Pictures::default(),
            &Vectors::default(),
            Manner {
                scheme: Scheme::Dark,
                scale: 2.,
                by: [0.; 2],
                looks: looks.all(),
                lines: &[],
                colours: Colours::default(),
            },
        );
        assert_eq!(refused, Vec::<String>::new());
        let page = looks.show(page);
        page.quads.iter().map(|quad| quad.colour).collect()
    }

    #[test]
    fn an_element_under_a_pointer_has_the_colours_of_the_host() {
        let bordered = Paint {
            node: 3,
            background_light: 0x0102_03ff,
            background_dark: 0x0405_06ff,
            top: 2.,
            right: 2.,
            bottom: 2.,
            left: 2.,
            top_dark: 0x0708_09ff,
            right_dark: 0x0708_09ff,
            bottom_dark: 0x0708_09ff,
            left_dark: 0x0708_09ff,
            ..Paint::default()
        };
        let display = [drawing(7, None), drawing(3, Some(bordered))];
        let (rest, edge) = ([4, 5, 6, 255], [7, 8, 9, 255]);
        assert_eq!(drawn(&display, &Looks::default()), [rest, edge]);
        // The first has no background of its own.
        let over = [7, 1, BLUE, 0, 0, 0, 0, 0, 3, 30, 0, RED, RED, RED, RED, 0];
        let shown = drawn(&display, &Looks::read(&over));
        assert_eq!(shown, [[0, 0, 255, 128], rest, [255, 0, 0, 255]]);
        let filled = [3, 1, RED, 0, 0, 0, 0, 0];
        assert_eq!(
            drawn(&display, &Looks::read(&filled)),
            [[255, 0, 0, 255], edge]
        );
    }
}

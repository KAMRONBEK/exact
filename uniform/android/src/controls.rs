//! The controls that the host draws: a checkbox, a switch, a slider, a progress bar, and what is in the
//! box of a `select` or of an input that a picker fills. The box itself is drawn as any other, and what is
//! in it is a picture that the host draws when it looks different (LLP 1172.023.007 D16).
use crate::fields::Fields;
use exact_painted::{Drawing, RoleDrawing};
use exact_scene::{Kind, flag};
use exact_uniform::{Bytes, Image, Pictures, RasterKey};

#[derive(Default)]
pub struct Controls {
    faces: Fields,
    /// Those that show and have no picture, and whether the host was just asked for some.
    wanted: Vec<u32>,
    asked: bool,
}

/// Whether the host draws what is in the box of it. A text field is a view.
pub fn is_control(drawing: &Drawing) -> bool {
    let role = drawing.drawn_by_role.map(|control| control.role);
    role.is_some_and(|role| role != Kind::Field.role())
}

/// Whether it is a button that opens a picker, whose box the platform fills if the page does not.
fn is_filled(control: RoleDrawing) -> bool {
    let kinds = [
        Kind::Select,
        Kind::Date,
        Kind::Time,
        Kind::DateTimeLocal,
        Kind::File,
    ];
    control.flags & flag::FIELDBARE == 0 && kinds.iter().any(|kind| kind.role() == control.role)
}

impl Controls {
    /// Puts its box and a picture in the place of each control, but for the one that the host draws all of.
    /// `filled` is the light and the dark colour of a picker's box that has no background.
    pub fn show(
        &mut self,
        display: &mut Vec<Drawing>,
        hosts: Option<u32>,
        (scale, by): (f32, [f32; 2]),
        filled: [u32; 2],
        pictures: &mut Pictures,
    ) {
        for mut drawing in std::mem::take(display) {
            if !is_control(&drawing) {
                display.push(drawing);
            } else if hosts != Some(drawing.node) {
                let face = Drawing {
                    // No press or pointer changes it, as those change the box.
                    node: 0,
                    ..self.faces.face(&drawing, (scale, by), pictures)
                };
                if drawing.drawn_by_role.is_some_and(is_filled) && drawing.roles.background == 0 {
                    let paint = drawing.paint.get_or_insert_default();
                    let own = [&mut paint.background_light, &mut paint.background_dark];
                    for (own, filled) in own.into_iter().zip(filled) {
                        if *own & 255 == 0 {
                            *own = filled;
                        }
                    }
                }
                display.push(Drawing {
                    drawn_by_role: None,
                    text: None,
                    glyphs: None,
                    figure: None,
                    ..drawing
                });
                display.push(face);
            }
        }
    }

    /// Takes what a surface shows.
    pub fn place(&mut self, surface: u32, images: &[Image]) {
        self.faces.place(surface, images);
    }

    pub fn holds(&self, node: u32) -> bool {
        self.faces.holds(node)
    }

    /// As [`Fields::replace`], for one that moves.
    pub fn replace(&mut self, node: u32, size: [u32; 2], pixels: Vec<u8>) -> Result<u32, Vec<u8>> {
        self.faces.replace(node, size, pixels)
    }

    /// Takes a picture of one. Whether what shows it is to be lowered again.
    pub fn draw(
        &mut self,
        node: u32,
        size: [u32; 2],
        pixels: Vec<u8>,
        pictures: &mut Pictures,
    ) -> bool {
        self.faces.draw(node, size, pixels, pictures)
    }

    /// Gives a surface the pixels of those that it shows.
    pub fn give(&mut self, surface: u32, to: impl FnMut(RasterKey, Bytes)) {
        self.faces.give(surface, to);
    }

    /// Asks the host for a picture that a surface wants. Whether it is of a control.
    pub fn want(&mut self, key: &RasterKey) -> bool {
        let node = self.faces.of(key);
        self.wanted.extend(node);
        node.is_some()
    }

    /// Whether the host was asked for some since the last call.
    pub fn was_asked(&mut self) -> bool {
        std::mem::take(&mut self.asked)
    }

    /// Whether the host is to draw some before a frame shows. It is asked once for each frame.
    pub fn waits(&mut self) -> bool {
        !self.was_asked() && self.wants()
    }

    pub fn wants(&self) -> bool {
        !self.wanted.is_empty()
    }

    /// Gives the nodes of those that the host is to draw.
    pub fn take_wanted(&mut self) -> Vec<u32> {
        self.asked = true;
        self.wanted.sort_unstable();
        self.wanted.dedup();
        std::mem::take(&mut self.wanted)
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Forgets those that the scene has no more, and gives the numbers of their pictures and of those that
    /// others took the place of.
    pub fn end(&mut self, stays: impl Fn(u32) -> bool, pictures: &mut Pictures) -> Vec<u32> {
        self.faces.keep(stays, pictures);
        self.faces.take_ended()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::{Looks, tests::drawing};
    use exact_scene::Paint;
    use exact_uniform::{Item, Manner, Page, Scheme, Vectors, lower_rest};

    const SWITCH: u32 = 7;
    const TEXT_FIELD: u32 = 8;
    const FILLED: [u32; 2] = [0x1111_11ff, 0x2222_22ff];

    fn control(node: u32, kind: Kind) -> Drawing {
        let role = RoleDrawing {
            role: kind.role(),
            flags: 0,
        };
        let paint = Paint {
            node,
            background_light: 0x0102_03ff,
            ..Paint::default()
        };
        Drawing {
            drawn_by_role: Some(role),
            text: Some("On".into()),
            rectangle: (4.2, 8.4, 52., 32.),
            ..drawing(node, Some(paint))
        }
    }

    /// The page of a dialog that is not on a whole pixel, for the surface `top`.
    const PAGE: u32 = 0;

    fn lowered(
        controls: &mut Controls,
        pictures: &mut Pictures,
        looks: &Looks,
        hosts: Option<u32>,
    ) -> (Page, Vec<String>) {
        let mut display = vec![
            control(SWITCH, Kind::Switch),
            control(TEXT_FIELD, Kind::Field),
        ];
        let (scale, by) = (2.625, [-0.3, 11.7]);
        controls.show(&mut display, hosts, (scale, by), FILLED, pictures);
        let manner = Manner {
            scheme: Scheme::Light,
            scale,
            by,
            looks: looks.all(),
            lines: &[],
            colours: Default::default(),
        };
        let (page, refused) = lower_rest(&display, &[], pictures, &Vectors::default(), manner);
        controls.place(PAGE, &page.images);
        (looks.show(page), refused)
    }

    #[test]
    fn a_control_is_its_box_and_a_picture_that_the_host_draws() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let looks = Looks::default();
        let (page, refused) = lowered(&mut controls, &mut pictures, &looks, None);
        assert_eq!(refused, [""; 0]);
        assert!(matches!(page.items[..], [Item::Quad(_), Item::Image(_)]));
        assert!(controls.holds(SWITCH));
        let key = page.images[0].key;
        assert_eq!(key, RasterKey::whole(key.picture, [137, 84]));

        assert!(controls.want(&key) && controls.want(&key));
        assert!(!controls.want(&RasterKey::whole(key.picture + 1, [1; 2])));
        assert!(controls.waits(), "The frame waits for the host");
        assert_eq!(controls.take_wanted(), [SWITCH]);
        assert!(!controls.draw(SWITCH, key.size, vec![1; 137 * 84 * 4], &mut pictures));
        controls.give(1, |_, _| panic!("It shows on another surface"));
        let mut given = vec![];
        controls.give(0, |key, _| given.push(key));
        assert_eq!(given, [key]);

        controls.want(&key);
        controls.take_wanted();
        controls.want(&key);
        assert!(
            !controls.waits(),
            "One that the host cannot draw holds up nothing"
        );

        assert!(controls.draw(SWITCH, key.size, vec![2; 137 * 84 * 4], &mut pictures));
        assert_eq!(controls.end(|_| true, &mut pictures), [key.picture]);
        assert_eq!(controls.end(|_| false, &mut pictures).len(), 1);
        assert!(controls.is_empty() && !controls.holds(SWITCH));
    }

    #[test]
    fn a_pointer_changes_the_box_of_a_control_and_not_its_picture() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let red = 0xffff_0000_u32 as i32;
        let looks = Looks::read(&[SWITCH as i32, 1, red, 0, 0, 0, 0, 0]);
        let (page, _) = lowered(&mut controls, &mut pictures, &looks, None);
        assert!(matches!(page.items[..], [Item::Quad(_), Item::Image(_)]));
        assert_eq!(page.quads[0].colour, [255, 0, 0, 255]);
    }

    #[test]
    fn a_picker_without_a_background_has_that_of_the_platform() {
        let shown = |kind, change: fn(&mut Drawing)| {
            let mut drawing = control(1, kind);
            drawing.paint = None;
            change(&mut drawing);
            let mut display = vec![drawing];
            let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
            controls.show(&mut display, None, (1., [0.; 2]), FILLED, &mut pictures);
            let paint = display[0].paint;
            paint.map(|paint| [paint.background_light, paint.background_dark])
        };
        let as_it_is = |_: &mut Drawing| ();
        for kind in [
            Kind::Select,
            Kind::Date,
            Kind::Time,
            Kind::DateTimeLocal,
            Kind::File,
        ] {
            assert_eq!(shown(kind, as_it_is), Some(FILLED), "{kind:?}");
        }
        assert_eq!(shown(Kind::Switch, as_it_is), None);
        // The page has a colour for light mode alone, and the platform's own.
        let light = |it: &mut Drawing| {
            it.paint.get_or_insert_default().background_light = 0x0102_0304;
        };
        assert_eq!(shown(Kind::Select, light), Some([0x0102_0304, FILLED[1]]));
        assert_eq!(shown(Kind::Select, |it| it.roles.background = 1), None);
        let bare = |it: &mut Drawing| it.drawn_by_role.as_mut().unwrap().flags |= flag::FIELDBARE;
        assert_eq!(shown(Kind::Select, bare), None);
    }

    #[test]
    fn the_host_draws_all_of_a_control_that_moves_over_tiles() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let looks = Looks::default();
        let (page, refused) = lowered(&mut controls, &mut pictures, &looks, Some(SWITCH));
        assert_eq!((page.items.len(), refused), (0, vec![]));
    }

    #[test]
    fn a_control_that_moves_in_whole_frames_keeps_the_number_of_its_picture() {
        let (mut controls, mut pictures) = (Controls::default(), Pictures::default());
        let looks = Looks::default();
        assert_eq!(controls.replace(SWITCH, [1; 2], vec![]), Err(vec![]));
        let (page, _) = lowered(&mut controls, &mut pictures, &looks, None);
        let key = page.images[0].key;
        let pixels = |grey| vec![grey; (key.size[0] * key.size[1] * 4) as usize];
        assert!(!controls.draw(SWITCH, key.size, pixels(1), &mut pictures));
        assert_eq!(controls.replace(SWITCH, [1; 2], vec![]), Err(vec![]));
        for grey in [2, 3] {
            assert_eq!(controls.replace(SWITCH, key.size, pixels(grey)), Ok(PAGE));
            let mut given = vec![];
            controls.give(PAGE, |key, pixels| given.push((key, pixels[0])));
            assert_eq!(given, [(key, grey)]);
        }
        // At rest another surface shows it, which can have an older picture of that number.
        assert!(controls.draw(SWITCH, key.size, pixels(3), &mut pictures));
        let (page, _) = lowered(&mut controls, &mut pictures, &looks, None);
        assert_ne!(page.images[0].key, key);
    }
}

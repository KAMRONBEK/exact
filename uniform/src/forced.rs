//! What a page shows otherwise where the system's colours take the place of the app's ([CSS Color Adjustment
//! 1, forced colors](https://www.w3.org/TR/css-color-adjust-1/#forced-colors-mode)). [`crate::Colours`] gives
//! those colours.
use exact_painted::Drawing;
use exact_scene::{Role, Snapshot};

/// Takes away gradients and shadows, which tell nothing in colours that are not the app's. A button that only
/// its ground showed gets an edge, because that ground may now be the colour of the page.
pub(crate) fn forced(scene: &Snapshot, drawing: &mut Drawing) {
    if let Some(decor) = &mut drawing.decor {
        decor.gradients.clear();
        decor.shadows.clear();
        (decor.text, decor.stroke) = (None, None);
    }
    let ground = drawing.roles.background != 0;
    let Some(paint) = &mut drawing.paint else {
        return;
    };
    let (light, dark) = (paint.background_light, paint.background_dark);
    let shows = ground || (light | dark) & 255 != 0;
    if !shows || scene.role(drawing.node) != Some(Role::Button) {
        return;
    }
    let sides = [
        (&mut paint.top, &mut paint.top_light, &mut paint.top_dark),
        (
            &mut paint.right,
            &mut paint.right_light,
            &mut paint.right_dark,
        ),
        (
            &mut paint.bottom,
            &mut paint.bottom_light,
            &mut paint.bottom_dark,
        ),
        (&mut paint.left, &mut paint.left_light, &mut paint.left_dark),
    ];
    for (width, light, dark) in sides {
        if *width == 0. {
            // Any colour that shows. The system's takes its place.
            (*width, *light, *dark) = (1., 255, 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::boxed;
    use exact_painted::{Decor, Form, Gradient};
    use exact_scene::{Item, Kind, Node, Paint, Producer, Sides, Tables};

    #[test]
    fn a_button_has_an_edge_and_no_box_has_a_gradient() {
        let item = |id, kind: Kind, children| Item {
            node: Node::new(id, 1, kind as u32, 0, 0., 0., 100., 20.),
            children,
        };
        let tables = Tables {
            roots: vec![1],
            items: vec![
                item(1, Kind::Box, vec![2]),
                item(2, Kind::Pressable, vec![]),
            ],
            sides: Sides::default(),
        };
        let revision = Producer::new(1, 1).unwrap().walked(tables);
        let mut scene = Snapshot::default();
        scene.apply(&revision.unwrap().unwrap()).unwrap();
        let edges = |node, background_dark| {
            let paint = Paint {
                background_dark,
                bottom: 3.,
                bottom_dark: 0x8080_80ff,
                ..Paint::default()
            };
            let mut drawing = boxed(paint);
            drawing.node = node;
            let decor = Decor {
                gradients: vec![Gradient {
                    form: Form::Linear,
                    line: [0., 0., 1., 0.],
                    stops: Default::default(),
                }],
                blur: 2.,
                ..Decor::default()
            };
            drawing.decor = Some(Box::new(decor));
            forced(&scene, &mut drawing);
            let decor = drawing.decor.unwrap();
            assert_eq!((decor.gradients.len(), decor.blur), (0, 2.));
            let paint = drawing.paint.unwrap();
            assert_eq!(paint.bottom_dark, 0x8080_80ff);
            [paint.top, paint.right, paint.bottom, paint.left]
        };
        assert_eq!(edges(1, 0x1020_30ff), [0., 0., 3., 0.]);
        assert_eq!(edges(2, 0x1020_30ff), [1., 1., 3., 1.]);
        assert_eq!(edges(2, 0), [0., 0., 3., 0.]);
    }
}

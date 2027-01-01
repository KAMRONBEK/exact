use super::*;
use exact_motion::gesture::GestureCommitKind::TransformRelease;

fn origin(pose: Pose) -> gesture::Origin {
    gesture::Origin {
        pose,
        deliveries: 0,
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_second_contact_takes_the_photo_button_press() {
    let parent = Fixed::new();
    let button = Button::new();
    parent.put(&button, 0., 0.);
    let window = Window::builder().child(&parent).build();
    window.present();
    let pose = Pose {
        rect: crate::Rect::new(0, 0, 240, 60),
        offset: [0., 0.],
        scale: 1.,
    };
    let target = Target {
        visit: 1,
        node: 1,
        generation: 1,
    };
    let (tx, rx) = mpsc::channel();
    for pinch in [false, true] {
        let mut photo = Photo::new(origin(pose), 0, &parent, 1, "photo-transform").unwrap();
        photo.click = native::aim::click(&button);
        let mut step = |id, phase, x, t| {
            let sample = PointerSample::new(id, phase, x, 30., t);
            photo
                .step(sample, parent.upcast_ref(), target, &tx)
                .unwrap();
            photo.click.is_some()
        };
        assert!(step(1, Phase::Down, 80., 0.));
        assert!(!step(2, Phase::Down, 160., 0.01));
        if pinch {
            step(2, Phase::Move, 200., 0.02);
        }
        assert!(!step(1, Phase::Up, 80., 0.03));
        step(2, Phase::Up, if pinch { 200. } else { 160. }, 0.04);
        if pinch {
            assert!(
                matches!(rx.try_recv(), Ok(Action::Gesture(_, _, TransformRelease { scale, .. })) if scale > 1.)
            );
        }
        assert!(rx.try_recv().is_err());
    }
    window.close();
}

/// Two pans, alone and on a photo that a second finger zooms.
const PANS: &str = "pan(x, slop=12, cross-slop=30); pan(y, slop=30, cross-slop=12)";
const PHOTO: &str = "pan(x, slop=12, cross-slop=30, pointers=1..2);
    pan(y, slop=30, cross-slop=12, pointers=1..2);
    photo-transform(min-scale=1, max-scale=4); pinch(min-delta=0);
    simultaneous(0, 2); simultaneous(1, 2); simultaneous(2, 3); exclusive(3, 0); exclusive(3, 1)";

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_the_first_direction_wins_and_a_pinch_ends_both_pans() {
    let parent = Fixed::new();
    let window = Window::builder().child(&parent).build();
    window.present();
    let pose = Pose {
        rect: crate::Rect::new(0, 0, 240, 240),
        offset: [0., 0.],
        scale: 1.,
    };
    let target = Target {
        visit: 1,
        node: 1,
        generation: 1,
    };
    let (tx, rx) = mpsc::channel();
    let side = [(0., 10.), (44., 10.), (40., 120.), (40., 190.)];
    let down = [(0., 10.), (0., 44.), (40., 120.), (40., 190.)];
    for (spec, photo) in [(PANS, false), (PHOTO, true)] {
        assert!(
            api::gesture_spec(&serde_json::json!({ "exact-gesture": spec }).to_string())
                .is_some_and(|(kind, _)| kind == api::Gesture::Photo)
        );
        // A second finger comes before or after a pan has begun, and leaves with the first.
        for (path, second, pan) in [
            (side, None, (0, -4., 180.)),
            (side, Some(0), (0, -4., 180.)),
            (side, Some(2), (0, -4., 180.)),
            (down, None, (1, 40., 146.)),
            (down, Some(0), (1, 40., 146.)),
            (down, Some(2), (1, 40., 146.)),
        ] {
            // Without a pinch in the declaration, a pan follows its first finger alone.
            let pan = Some(pan).filter(|_| !photo || second.is_none());
            let mut touch = Photo::new(origin(pose), 0, &parent, 1, spec).unwrap();
            let mut time = 0.;
            let mut step = |id, phase, (x, y)| {
                time += 0.02;
                let sample = PointerSample::new(id, phase, 100. + x, 100. + y, time);
                touch
                    .step(sample, parent.upcast_ref(), target, &tx)
                    .unwrap();
            };
            step(1, Phase::Down, (0., 0.));
            for (i, to) in path.into_iter().enumerate() {
                if second == Some(i) {
                    step(2, Phase::Down, (90., 0.));
                    step(2, Phase::Move, (110., 0.));
                }
                step(1, Phase::Move, to);
            }
            if second.is_some() {
                step(2, Phase::Up, (110., 0.));
            }
            step(1, Phase::Up, path[3]);
            let mut pans = Vec::new();
            let mut transforms = 0;
            for action in rx.try_iter() {
                match action {
                    Action::Gesture(_, _, PanRelease { clause, dx, dy, .. }) => {
                        assert_eq!(transforms, 0, "the pan is released first");
                        pans.push((clause, dx, dy));
                    }
                    Action::Gesture(_, _, TransformRelease { .. }) => transforms += 1,
                    _ => panic!("another action"),
                }
            }
            assert_eq!(pans, Vec::from_iter(pan), "{spec} {path:?} {second:?}");
            assert_eq!(transforms, usize::from(photo), "{spec} {path:?} {second:?}");
            // Pans alone leave no transform to keep.
            assert_eq!(touch.committed, photo);
        }
    }
    window.close();
}

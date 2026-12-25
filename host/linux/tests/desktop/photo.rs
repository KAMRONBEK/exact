use super::*;
use exact_motion::gesture::GestureCommitKind::TransformRelease;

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
        let mut photo = Photo::new(1, 0, &parent, pose, 1, "photo-transform").unwrap();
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

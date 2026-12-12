//! expo/exact#3616 on a painted host: `@keyframes` that move a box's
//! `clip-path` reveal it frame by frame, its pixels and its hits inside the
//! clip as it shows, and leave it whole once the animation ends.
use super::*;
use exact_motion::Easing;

const APP: &str = r##"keyframes reveal
  from clip-path="inset(0 100% 0 0)"
  to clip-path="inset(0 0 0 0)"

component App
  view
    main background-color="#ffffff"
      view animation="reveal 600ms ease-out" width=200 height=100 background-color="#0000ff" testId="card"
"##;

fn blue(p: &mut Presenter<()>, x: f32, y: f32) -> bool {
    let c = p.frame().pixel(x as u32, y as u32).unwrap().demultiply();
    [c.red(), c.green(), c.blue()] == [0, 0, 255]
}

#[test]
fn the_reveal_shows_and_hits_the_clip_each_frame_and_ends_whole() {
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(APP),
        (),
        (300., 200.),
        1.,
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let k = p.host().kernel();
    let card = k.node_by_key(k.find_by_test_id("card")[0]).unwrap().id;
    p.frame();
    let (x, y, width, height) = p.rect_of(card).unwrap();
    assert_eq!((width, height), (200., 100.));
    let y = y + height / 2.;
    for ms in [0., 150., 300., 450.] {
        p.tick(ms);
        let shown = width * Easing::EaseOut.progress(ms / 600.) as f32;
        if shown > 4. {
            assert!(blue(&mut p, x + shown - 3., y), "{ms} ms: inside");
            assert_eq!(p.hit(x + shown - 3., y), Some(card), "{ms} ms");
        }
        assert!(!blue(&mut p, x + shown + 3., y), "{ms} ms: clipped");
        assert_ne!(p.hit(x + shown + 3., y), Some(card), "{ms} ms");
    }
    for ms in [600., 700.] {
        p.tick(ms);
        assert!(blue(&mut p, x + width - 2., y), "{ms} ms: whole");
        assert_eq!(p.hit(x + width - 2., y), Some(card), "{ms} ms");
    }
    assert!(!p.needs_animation_frame(), "at rest");
}

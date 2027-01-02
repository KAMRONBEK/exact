//! `-exact-max-zoom` from the plan to the wire: a scroller carries the most that its child grows.

use super::*;

const PHOTO: &str = r#"component App:
  state most = 4
  state zooms = true
  action large:
    most = 1000000000000000000000000000000000000000.0
  action less:
    most = 0
  action plain:
    zooms = false
  view:
    column width=300:
      button "Large" press=large testId="large"
      button "Less" press=less testId="less"
      button "Plain" press=plain testId="plain"
      if zooms:
        scroll height=200 -exact-max-zoom=most testId="photo":
          column width="100%" height="100%"
      else:
        scroll height=200 testId="other":
          column width="100%" height="100%"
"#;

#[test]
fn a_scroller_carries_the_most_that_its_child_grows() {
    let source = PHOTO.replace(
        "-exact-max-zoom=most",
        "-exact-max-zoom=most -exact-initial-zoom=most",
    );
    let plan = contract::compile(&source).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        exact_engine_api::DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    let mut press = |name: Option<&str>| {
        if let Some(id) = name.map(|name| scene.by_test_id(name).unwrap()) {
            let generation = scene.nodes[&id].generation;
            assert!(session.press(scene.revision, id, generation, 1));
        }
        while let Some(delta) = session.take_and_acknowledge_delta() {
            scene.apply(&delta);
        }
        let zoom = |name| {
            let node = &scene.nodes[&scene.by_test_id(name)?];
            assert_eq!(node.zoom_state.map(|state| state[0]), node.max_zoom);
            Some(node.max_zoom)
        };
        (zoom("photo"), zoom("other"))
    };
    assert_eq!(press(None), (Some(Some(4.)), None));
    // Both values have to fit in the floats that the host reads.
    assert_eq!(press(Some("large")), (Some(Some(f32::MAX)), None));
    // A computed maximum has a floor of 1.
    assert_eq!(press(Some("less")), (Some(Some(1.)), None));
    assert_eq!(press(Some("plain")), (None, Some(None)));
}

#[test]
#[cfg(exact_native)]
fn only_the_mounted_photo_can_save_its_zoom() {
    let source = PHOTO.replace("  action less:", r#"  state z = 1
  state x = 0.5
  state y = 0.5
  action save(scale: number, cx: number, cy: number):
    z = scale
    x = cx
    y = cy
  action less:"#).replace("zooms = false", "zooms = !zooms").replace("-exact-max-zoom=most", "-exact-max-zoom=most -exact-initial-zoom=z -exact-zoom-center-x=x -exact-zoom-center-y=y zoomend=save");
    let plan = contract::compile(&source).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        exact_engine_api::DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    let show = |session: &mut Session, scene: &mut wire::Mirror| {
        while let Some(delta) = session.take_and_acknowledge_delta() {
            scene.apply(&delta);
        }
    };
    show(&mut session, &mut scene);
    let id = scene.by_test_id("photo").unwrap();
    let generation = scene.nodes[&id].generation;
    assert_eq!(scene.nodes[&id].zoom_state, Some([1., 0.5, 0.5, 1.]));
    let event = exact_scene::NativeEvent::ZoomEnd as u32;
    assert!(session.native_event(scene.revision, id, generation, event, "2,0.3,0.7".into(), 1));
    show(&mut session, &mut scene);
    for time in [2, 3] {
        let button = scene.by_test_id("plain").unwrap();
        assert!(session.press(
            scene.revision,
            button,
            scene.nodes[&button].generation,
            time
        ));
        show(&mut session, &mut scene);
    }
    assert!(!session.native_event(scene.revision, id, generation, event, "1,0.5,0.5".into(), 4));
    let id = scene.by_test_id("photo").unwrap();
    assert_eq!(scene.nodes[&id].zoom_state, Some([2., 0.3, 0.7, 1.]));
}

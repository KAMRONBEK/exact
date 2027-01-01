use super::*;
use exact_core::SlotId;

#[test]
fn native_view_refreshes_only_an_offer_that_read_the_changed_trait() {
    use std::cell::Cell;
    struct Destination {
        field: Cell<Option<SlotId>>,
        retired: std::rc::Rc<Cell<bool>>,
    }
    impl exact_core::layout_seam::NativeDestination for Destination {
        fn measure(
            &self,
            slot: SlotId,
            _: &str,
            props: &str,
            _: f32,
        ) -> Option<(f32, Option<f32>)> {
            if props.contains("Editor") {
                self.field.replace(Some(slot)).map(|_| (80., None))
            } else {
                Some((20., None))
            }
        }

        fn changed(&self, slot: SlotId) -> bool {
            self.field.get() == Some(slot)
        }
        fn retire(&self, slot: SlotId) {
            assert_eq!(self.field.get(), Some(slot));
            self.retired.set(true);
        }
    }
    let retired = std::rc::Rc::new(Cell::new(false));
    let mut engine = measured_field(
        r#"component App:
  state visible = true
  action hide(value: string):
    visible = false
  view:
    column:
      if visible:
        native-toggle width=130 min-height=1 note="Editor"
      native-toggle width=130 note="Caption" testId="next" message=hide
"#,
    );
    engine.set_native_view_measure(|_, _, _| panic!("missing destination"));
    engine.bind_native_destination(Box::new(Destination {
        field: Cell::new(None),
        retired: retired.clone(),
    }));
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    apply_next(&mut engine, &mut scene);
    let Ok(Answered::Node(Some(id))) = engine.sync(Question::Find {
        test_id: "next".into(),
    }) else {
        panic!("missing caption")
    };
    assert_eq!(scene.item(id).unwrap().node.y, 1.);
    let viewport = Viewport {
        font: 26.,
        width: 260.,
        ..exact_engine_api::DEFAULT_VIEWPORT
    };
    assert_eq!(engine.resize(viewport), Verdict::Accepted);
    assert_eq!(engine.work().unwrap().1.host_measurements, 0);
    apply_next(&mut engine, &mut scene);
    assert!(engine.fonts_changed(exact_core_layout::refresh_native_views));
    assert_eq!(engine.work().unwrap().1.host_measurements, 1);
    apply_next(&mut engine, &mut scene);
    assert_eq!(scene.item(id).unwrap().node.y, 80.);
    assert!(!retired.get());
    let target = Target::new(
        scene.header.revision,
        id,
        scene.item(id).unwrap().node.generation,
    );
    assert_eq!(
        engine.post(Event::Native {
            target,
            kind: NativeEvent::Message,
            request: 0,
            value: "hide".into(),
        }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    apply_next(&mut engine, &mut scene);
    assert!(retired.get());
    assert_eq!(scene.item(id).unwrap().node.y, 0.);
}

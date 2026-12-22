use super::SwiftHooks;

#[test]
fn new_paint_inherits_a_transform_only_in_products_with_both_layers() {
    for (transform, gestures, motion) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        for appearance in [false, true] {
            let mut links = String::new();
            SwiftHooks {
                appearance,
                transform,
                gestures,
                motion,
                ..SwiftHooks::default()
            }
            .emit(&mut links);
            assert_eq!(
                links.contains("func presentsTransforms("),
                appearance && (transform || gestures || motion)
            );
        }
    }
}

#[test]
fn a_gesture_releases_the_box_presenter_only_when_linked() {
    for transform in [false, true] {
        let mut links = String::new();
        SwiftHooks {
            gestures: true,
            transform,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        let face = links.split_once("func gestureFace(").unwrap().1;
        let (before, _) = face.split_once("ExactGestureBridge.sync(").unwrap();
        assert_eq!(
            before.contains("TransformHost.attached(to: self)?.release(id)"),
            transform
        );
    }
}

#[test]
fn outer_shadows_follow_opacity_with_or_without_motion() {
    for (motion, box_shadow) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut links = String::new();
        SwiftHooks {
            motion,
            box_shadow,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func outerShadowLayers("), box_shadow);
    }
}

#[test]
fn gesture_samples_and_motion_channels_link_only_together() {
    for (gestures, motion) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut links = String::new();
        SwiftHooks {
            gestures,
            motion,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func gestureMotionPose("), motion);
        assert_eq!(links.contains("func gestureMotionTarget("), motion);
        assert_eq!(links.contains("func gestureMotionVisual("), gestures);
        assert_eq!(
            links.contains("GestureSessionHost.sample("),
            gestures && motion
        );
        assert_eq!(links.contains(".gestureVisual("), gestures && motion);
    }
}

#[test]
fn box_shadow_transform_hook_is_emitted_only_when_selected() {
    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(!plain.contains("syncBoxShadowTransformHook"));
    assert!(!plain.contains("BoxShadow"));

    let mut wired = String::new();
    SwiftHooks {
        box_shadow: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(wired.contains(
        "@MainActor @inline(__always) func syncBoxShadowTransformHook(_ view: SessionView, _ id: UInt32, _ transform: CATransform3D) { view.syncBoxShadowTransform(id, transform) }"
    ));
    assert!(!wired.contains("syncGestureShadow"));
    for box_shadow in [false, true] {
        let mut links = String::new();
        SwiftHooks {
            gestures: true,
            box_shadow,
            ..SwiftHooks::default()
        }
        .emit(&mut links);
        let (_, sample) = links.split_once("func syncGestureShadow(").unwrap();
        assert_eq!(
            sample.contains("sessionView?.syncBoxShadowTransform(id, transform)"),
            box_shadow
        );
    }
}

#[test]
fn only_gesture_products_with_commit_handlers_dispatch_to_native_input() {
    for gestures in [false, true] {
        for gesture_commits in [false, true] {
            let mut links = String::new();
            SwiftHooks {
                gestures,
                gesture_commits,
                ..Default::default()
            }
            .emit(&mut links);
            let dispatch = gestures && gesture_commits;
            assert_eq!(links.contains("var gestureCommit:"), gestures);
            assert_eq!(links.contains("func dispatchGestureCommit("), dispatch);
            assert_eq!(
                links.matches("self?.dispatchGestureCommit(").count(),
                usize::from(dispatch)
            );
        }
    }
}

#[test]
fn only_reorder_and_reloadable_gestures_link_the_grip_host() {
    for (view, gesture, reorder) in [
        ("view", false, false),
        (r#"view gesture="long-press""#, true, false),
        (r#"view heightDragFor="sheet""#, true, false),
        (r#"view reorderFor="cards""#, true, true),
        (
            r#"list id="cards" virtualized=true height=200 reorderdrop=moved:
      for card in cards key=card:
        text card"#,
            true,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state cards = ["a", "b"]
  state last = ""
  action moved(item: string, before: string?):
    last = item
  view:
    {view}
"#
        ))
        .unwrap();
        for reloadable in [false, true] {
            let mut hooks = SwiftHooks {
                gestures: super::super::needs_gesture_bridge(&plan),
                ..Default::default()
            };
            let mut sources = Vec::new();
            hooks.attach_optional_bridges(
                &crate::root(),
                false,
                &plan,
                reloadable,
                &mut String::new(),
                &mut sources,
            );
            let linked = |file: &str| sources.iter().any(|path| path.ends_with(file));
            assert_eq!(linked("GestureBridge.swift"), gesture);
            let grips = gesture && (reloadable || reorder);
            assert_eq!(linked("GestureEvents.swift"), gesture);
            assert_eq!(linked("AppleReorder.swift"), grips);
            assert_eq!(linked("ReorderGesture.swift"), grips);
            assert_eq!(linked("NoReorder.swift"), gesture && !grips);
        }
    }
}

#[test]
fn grouped_paint_changes_only_the_selected_reorder_and_sheet_hooks() {
    for (opacity, grouped) in [
        ("", false),
        ("-exact-press-opacity=0.5", false),
        ("opacity=0.5", true),
        ("opacity=(busy ? 0.6 : 1)", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App
  state busy = false
  action toggle
    busy = !busy
  view
    button press=toggle background-color="blue" {opacity}
      text "Add to cart"
"#
        ))
        .unwrap();
        let hooks = SwiftHooks {
            appearance: true,
            gestures: true,
            window_host: true,
            modal_sheets: true,
            route_detents: vec![(1, vec!["fit-content".into()])],
            group_opacity: crate::selection::group_opacity(&plan),
            ..Default::default()
        };
        let mut links = String::new();
        hooks.emit(&mut links);
        let paint = if grouped {
            "independentPaint(id)"
        } else {
            "layers[id]"
        };
        assert!(
            links.contains(&format!(
                "func reorderPaintLayer(_ id: UInt32) -> CALayer? {{ {paint} }}"
            )),
            "{opacity}"
        );
        assert!(
            links.contains(&format!(
                "applyFitSheetGround(content, frame, host.{paint} ?? host.views[id]?.layer"
            )),
            "{opacity}"
        );
    }
}

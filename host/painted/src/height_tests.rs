use super::*;
use exact_kernel::{
    Dimension, MonospaceMeasurer, Op, StyleId, StyleProps, TextMeasureRequest, TextMetrics,
};
use exact_motion::{HoldEnd, Value};
use exact_runner::{DataError, Value as DataValue};
use std::{cell::Cell, rc::Rc};

struct Empty;
impl DataSource for Empty {
    fn query(&mut self, name: &str, _: &[DataValue]) -> Result<DataValue, DataError> {
        Err(DataError::UnknownSource(name.into()))
    }
}
fn boot(measurer: Box<dyn TextMeasurer>) -> Host<Empty> {
    Host::boot(&contract::compile("component App\n  view\n    box width=400 height=300\n      box testId=\"panel\" width=300 height=180 box-sizing=\"border-box\" transition=\"height -exact-spring(300,30,1), translate -exact-spring(300,30,1)\"\n        text \"words wrapping in the panel\"\n").unwrap().encode(), Empty, measurer, 400., 300.).unwrap().0
}
fn panel(h: &Host<Empty>) -> ViewId {
    h.kernel()
        .node_by_key(h.kernel().find_by_test_id("panel")[0])
        .unwrap()
        .id
}
fn style(h: &mut Host<Empty>, patch: StyleProps) -> Option<String> {
    let id = panel(h);
    let root = h.roots()[0];
    let receipt = h
        .runner
        .kernel_mut()
        .apply(
            root,
            0,
            &[Op::SetStyle {
                id,
                patch: Box::new(patch),
            }],
        )
        .unwrap();
    h.commit(
        &[Timed {
            at_ms: h.now_ms,
            receipt,
        }],
        None,
    )
}
#[test]
fn unsupported_height_retires_only_height_and_numeric_readoption_keeps_registration() {
    for height in [
        Dimension::Auto,
        Dimension::Percent(50.),
        Dimension::Env(exact_kernel::Edge::Top, 0.),
    ] {
        let mut h = boot(Box::new(MonospaceMeasurer::default()));
        let panel = panel(&h);
        h.set_height_owner(Some(panel)).unwrap();
        let owner = h.height_owner();
        let held = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
        let translate = h
            .hold_begin(panel, Property::Translate, 0.)
            .unwrap()
            .unwrap();
        h.hold_update(held.token, Value::scalar(250.), 0.).unwrap();
        let mut patch = StyleProps::default().with_rows(|rows| {
            rows.height = height;
        });
        patch.mask.set(StyleId::Height);
        assert!(style(&mut h, patch).is_none());
        assert_eq!(h.height_owner(), owner);
        assert!(!h.has_hold(held.token));
        assert!(h.has_hold(translate.token));
        assert!(h.height_projection.is_none());
        assert!(h
            .hold_begin(panel, Property::Height, f64::NAN)
            .unwrap()
            .is_none());
        assert!(!h.hold_end(held.token, HoldEnd::Cancel, f64::NAN).unwrap());
        let mut patch = StyleProps::default().with_rows(|rows| {
            rows.height = Dimension::Points(100.);
        });
        patch.mask.set(StyleId::Height);
        assert!(style(&mut h, patch).is_none());
        assert_eq!(h.kernel().node(panel).unwrap().frame.height, 100.);
        let new = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
        assert_ne!(new.token, held.token);
        assert_eq!(new.value, Value::scalar(100.));
    }
}

#[test]
fn transition_clear_while_held_preserves_presentation_then_snaps_latest_target() {
    let mut h = boot(Box::new(MonospaceMeasurer::default()));
    let panel = panel(&h);
    h.set_height_owner(Some(panel)).unwrap();
    let held = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
    h.hold_update(held.token, Value::scalar(250.), 0.).unwrap();
    let mut patch = StyleProps::default().with_rows(|rows| {
        rows.height = Dimension::Points(100.);
    });
    patch.mask.set(StyleId::Height);
    patch.mask.set(StyleId::Transition);
    assert!(style(&mut h, patch).is_none());
    assert_eq!(h.kernel().node(panel).unwrap().frame.height, 250.);
    h.hold_end(held.token, HoldEnd::Cancel, 0.).unwrap();
    assert_eq!(h.kernel().node(panel).unwrap().frame.height, 100.);
    assert!(h.height_projection.is_none());
    assert!(!h.motion());
}

#[test]
fn raw_nonfinite_height_is_rejected_before_nonnegative_clamp() {
    for raw in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY, f64::MAX] {
        assert!(height_px(raw).is_err(), "{raw}");
    }
    assert_eq!(height_px(-50.).unwrap(), 0.);
    assert_eq!(height_px(-f64::MAX).unwrap(), 0.);
    assert_eq!(height_px(20.).unwrap(), 20.);
}

struct Fallible(Rc<Cell<bool>>);
impl TextMeasurer for Fallible {
    fn measure(&mut self, r: &TextMeasureRequest<'_>) -> TextMetrics {
        let mut metrics = MonospaceMeasurer::default().measure(r);
        if self.0.get() {
            metrics.height = f32::NAN;
        }
        metrics
    }
}
#[test]
fn failed_layout_preserves_publication_and_recovery_reuses_current_projection() {
    let fail = Rc::new(Cell::new(false));
    let mut h = boot(Box::new(Fallible(fail.clone())));
    let panel = panel(&h);
    h.set_height_owner(Some(panel)).unwrap();
    let held = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
    h.hold_update(held.token, Value::scalar(250.), 0.).unwrap();
    let frame = h.kernel().node(panel).unwrap().frame;
    fail.set(true);
    let mut patch = StyleProps::default().with_rows(|rows| {
        rows.width = Dimension::Points(100.);
    });
    patch.mask.set(StyleId::Width);
    assert!(style(&mut h, patch).is_some());
    assert_eq!(h.kernel().node(panel).unwrap().frame, frame);
    assert!(h.has_hold(held.token));
    fail.set(false);
    assert!(h.resize(400., 300.).is_none());
    assert_eq!(h.kernel().node(panel).unwrap().frame.height, 250.);
    assert_eq!(h.kernel().node(panel).unwrap().frame.width, 100.);
    h.set_height_owner(None).unwrap();
    assert_eq!(h.kernel().node(panel).unwrap().frame.height, 180.);
}

#[test]
fn failed_begin_does_not_leave_a_token_the_caller_never_received() {
    let fail = Rc::new(Cell::new(false));
    let mut h = boot(Box::new(Fallible(fail.clone())));
    let panel = panel(&h);
    h.set_height_owner(Some(panel)).unwrap();
    let key = h.height_owner().unwrap();
    fail.set(true);
    let mut patch = StyleProps::default().with_rows(|rows| {
        rows.width = Dimension::Points(100.);
    });
    patch.mask.set(StyleId::Width);
    assert!(style(&mut h, patch).is_some());
    let frame = h.kernel().node(panel).unwrap().frame;
    assert!(h.hold_begin(panel, Property::Height, 0.).is_err());
    assert!(!h.engine.is_held(motion_node(key), Property::Height));
    assert_eq!(h.kernel().node(panel).unwrap().frame, frame);
    fail.set(false);
    assert!(h.resize(400., 300.).is_none());
    assert!(h.hold_begin(panel, Property::Height, 0.).unwrap().is_some());
}

#[test]
fn unchanged_held_height_does_not_layout_during_translate_frames() {
    let mut h = boot(Box::new(MonospaceMeasurer::default()));
    let panel = panel(&h);
    h.set_height_owner(Some(panel)).unwrap();
    let held = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
    h.hold_update(held.token, Value::scalar(250.), 0.).unwrap();
    let calls = h.layout_calls;
    let translate = h
        .hold_begin(panel, Property::Translate, 0.)
        .unwrap()
        .unwrap();
    h.hold_update(translate.token, Value::new(-80., 0.), 0.)
        .unwrap();
    h.hold_end(translate.token, HoldEnd::Cancel, 0.).unwrap();
    assert!(h.motion());
    for i in 1..30 {
        h.tick(i as f64 * 10.);
        h.hold_update(held.token, Value::scalar(250.), i as f64 * 10.)
            .unwrap();
    }
    assert_eq!(
        h.layout_calls, calls,
        "cached text/frames alone do not prove no layout"
    );
    assert!(h.resize(400., 200.).is_none());
    assert_eq!(
        h.layout_calls,
        calls + 1,
        "resize must still run projected layout"
    );
}

#[test]
fn same_live_owner_is_noop_while_hidden_or_unsupported() {
    for hidden in [false, true] {
        let mut h = boot(Box::new(MonospaceMeasurer::default()));
        let panel = panel(&h);
        h.set_height_owner(Some(panel)).unwrap();
        let owner = h.height_owner();
        let mut patch = StyleProps::default();
        if hidden {
            patch.display = exact_kernel::Display::None;
            patch.mask.set(StyleId::Display);
        } else {
            patch.height = Dimension::Auto;
            patch.mask.set(StyleId::Height);
        }
        assert!(style(&mut h, patch).is_none());
        let before = h.kernel().export(None).unwrap();
        let calls = h.layout_calls;
        h.set_height_owner(Some(panel)).unwrap();
        assert_eq!(h.height_owner(), owner);
        assert_eq!(h.layout_calls, calls);
        assert_eq!(h.now(), 0.);
        assert_eq!(h.kernel().export(None).unwrap(), before);
    }
}

fn vp_patch(row: StyleId, unit: exact_kernel::ViewportUnit, n: f32) -> StyleProps {
    use exact_kernel::style::relative::TranslateLength::{Points, Viewport};
    let axes = match unit {
        exact_kernel::ViewportUnit::Vw => [Viewport(unit, n), Points(0.)],
        _ => [Points(0.), Viewport(unit, n)],
    };
    let mut patch = StyleProps::default();
    patch.set_viewport_translate(row, axes).unwrap();
    patch
}

fn commit_style<D: DataSource>(h: &mut Host<D>, id: ViewId, patch: StyleProps) {
    let (root, epoch) = (h.roots()[0], h.kernel().epoch() + 1);
    let op = Op::SetStyle {
        id,
        patch: Box::new(patch),
    };
    let receipt = h.runner.kernel_mut().apply(root, epoch, &[op]).unwrap();
    let timed = [Timed {
        at_ms: h.now_ms,
        receipt,
    }];
    assert_eq!(h.commit(&timed, None), None);
}

#[test]
fn viewport_translate_receipt_free_resize_set_window_display_and_press_present() {
    use crate::presenter::{PainterChoice, Presenter, Window};
    use exact_kernel::ViewportUnit::Vh;
    use exact_runner::viewport::DisplayMode;
    use std::path::PathBuf;

    let src = "component App\n  view\n    column width=\"100%\" height=\"100%\"\n      box testId=\"snap\" width=40 height=40 translate=\"0 10px\"\n      box testId=\"anim\" width=40 height=40 transition=\"translate 1s linear\"\n      button \"Hold\" testId=\"btn\" width=40 height=40\n";
    let (mut p, err) = Presenter::boot_with(
        &crate::test_plan(src),
        (),
        (400., 200.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(err.is_none(), "{err:?}");
    let id_of = |p: &Presenter<()>, name| {
        let k = p.host.kernel();
        k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
    };
    let (snap_id, anim_id, btn_id) = (id_of(&p, "snap"), id_of(&p, "anim"), id_of(&p, "btn"));
    let btn_key = p.host.kernel().node(btn_id).unwrap().key;

    commit_style(&mut p.host, snap_id, vp_patch(StyleId::Translate, Vh, 50.));
    assert_eq!(p.host.presented(snap_id).translate, (0., 100.));
    commit_style(&mut p.host, anim_id, vp_patch(StyleId::Translate, Vh, 50.));
    let _ = p.clock(1000.);
    assert_eq!(p.host.presented(anim_id).translate, (0., 100.));
    commit_style(
        &mut p.host,
        btn_id,
        vp_patch(StyleId::PressTranslate, Vh, 10.),
    );
    p.host
        .press_feedback(btn_key, press::Edge::Down, 1000., false);
    assert_eq!(p.host.presented(btn_id).press_translate, [0., 0., 20., 0.]);
    let _ = p.frame();

    let win = Window {
        size: (400., 600.),
        ..Window::default()
    };
    assert_eq!(p.set_window(win), None);
    assert!(p.host.kernel().restated_is_empty());
    assert_eq!(p.host.presented(snap_id).translate, (0., 300.));
    assert_eq!(p.host.presented(anim_id).translate, (0., 100.));
    assert_eq!(p.host.presented(btn_id).press_translate, [0., 0., 60., 0.]);
    let _ = p.frame();
    let _ = p.clock(1500.);
    assert!((p.host.presented(anim_id).translate.1 - 200.).abs() < 1e-2);
    let _ = p.clock(2000.);
    assert_eq!(p.host.presented(anim_id).translate, (0., 300.));

    assert_eq!(
        p.set_window_display((400., 800.), 2., DisplayMode::Fullscreen, None),
        None
    );
    assert!(p.host.kernel().restated_is_empty());
    assert_eq!(p.host.presented(snap_id).translate, (0., 400.));
    assert_eq!(p.host.presented(anim_id).translate, (0., 300.));
    assert_eq!(p.host.presented(btn_id).press_translate, [0., 0., 80., 0.]);
    let _ = p.frame();
    let _ = p.clock(2500.);
    assert!((p.host.presented(anim_id).translate.1 - 350.).abs() < 1e-2);

    assert!(p.resize(0., 600.).is_some());
    assert!(p.host.kernel().restated_is_empty());
    assert_eq!(p.host.presented(snap_id).translate, (0., 400.));
}

fn resize_with<D: DataSource>(
    h: &mut Host<D>,
    width: f32,
    height: f32,
    commit: impl FnOnce(
        &mut Runner<D>,
    ) -> Result<Option<exact_kernel::CommitReceipt>, exact_runner::RunnerError>,
) -> Option<String> {
    let receipt = h.commit_viewport_basis(Some((width, height)), commit);
    h.fit_viewport(width, height, receipt)
}

#[test]
fn viewport_translate_basis_before_commit_mounts_at_new_size_coalesces_equal_target_and_rolls_back()
{
    use exact_kernel::ViewportUnit::{Vh, Vw};
    use exact_kernel::{NodeType, StyleValue};

    let src = "component App\n  view\n    box width=\"100%\" height=\"100%\"\n      box testId=\"panel\" width=40 height=40 transition=\"translate 1s linear\"\n";
    let mut h = Host::boot(
        &crate::test_plan(src),
        Empty,
        Box::new(MonospaceMeasurer::default()),
        400.,
        800.,
    )
    .unwrap()
    .0;
    let (root, existing, mounted_id) = (h.roots()[0], panel(&h), 999);
    // 1. Mount a `50vh` node during a resize to 1000 px: starts at 500 px with no transition.
    let err = resize_with(&mut h, 400., 1000., |r| {
        let mut s = vp_patch(StyleId::Translate, Vh, 50.);
        s.set_dynamic(
            StyleId::Transition,
            &StyleValue::Text("translate 1s linear".into()),
        )
        .unwrap();
        let ops = [
            Op::CreateView {
                id: mounted_id,
                node_type: NodeType::View,
            },
            Op::SetStyle {
                id: mounted_id,
                patch: Box::new(s),
            },
            Op::SetChildren {
                id: root,
                children: vec![existing, mounted_id],
            },
        ];
        let epoch = r.kernel().epoch() + 1;
        Ok(Some(r.kernel_mut().apply(root, epoch, &ops).unwrap()))
    });
    assert_eq!(err, None);
    assert!(h.kernel().restated_is_empty());
    assert_eq!(h.presented(mounted_id).translate, (0., 500.));
    assert!(!h.motion(), "newly mounted 50vh node must start at 500 px");

    // 2. Switch `50vw` at width 400 to `25vw` at width 800 mid-transition: target stays 200 px.
    commit_style(&mut h, existing, vp_patch(StyleId::Translate, Vw, 50.));
    assert_eq!(h.advance(500.), None);
    assert!((h.presented(existing).translate.0 - 100.).abs() < 1e-2);
    let err = resize_with(&mut h, 800., 1000., |r| {
        let op = Op::SetStyle {
            id: existing,
            patch: Box::new(vp_patch(StyleId::Translate, Vw, 25.)),
        };
        let epoch = r.kernel().epoch() + 1;
        Ok(Some(r.kernel_mut().apply(root, epoch, &[op]).unwrap()))
    });
    assert_eq!(err, None);
    assert!(h.kernel().restated_is_empty());
    assert!((h.presented(existing).translate.0 - 100.).abs() < 1e-2);
    assert_eq!(h.advance(750.), None);
    assert!((h.presented(existing).translate.0 - 150.).abs() < 1e-2);
    assert_eq!(h.advance(1000.), None);
    assert_eq!(h.presented(existing).translate, (200., 0.));

    // 3. Refused `resize_with`, `set_window_view`, and `set_window_display` roll back basis and restates.
    let before_env = h.kernel().env();
    assert!(resize_with(&mut h, 400., 400., |_| {
        Err(exact_runner::RunnerError::InvalidViewport)
    })
    .is_some());
    assert_eq!(h.kernel().env(), before_env);
    assert!(h.kernel().restated_is_empty());
    assert_eq!(h.kernel().node(mounted_id).unwrap().style.translate.y, 500.);

    let guard_src = "shape Viewport\n  width: number\n  height: number\ncomponent App\n  resource v = exactViewport() as shape Viewport\n  derive guard = 1 / (v.height - 500)\n  view\n    box width=\"100%\" height=\"100%\"\n      box testId=\"panel\" width=40 height=40\n      text `${guard}`\n";
    let mut guarded = Host::boot(
        &crate::test_plan(guard_src),
        Empty,
        Box::new(MonospaceMeasurer::default()),
        400.,
        200.,
    )
    .unwrap()
    .0;
    let gid = panel(&guarded);
    commit_style(&mut guarded, gid, vp_patch(StyleId::Translate, Vh, 50.));
    assert!(guarded
        .set_window_view(Some((400., 500.)), None, None, None, None, None)
        .is_err());
    assert!(guarded.kernel().restated_is_empty());
    assert_eq!(guarded.kernel().env().viewport_height, 200.);
    assert_eq!(guarded.kernel().viewport_basis(), (400., 200.));
    assert_eq!(guarded.kernel().node(gid).unwrap().style.translate.y, 100.);
    assert!(guarded
        .set_window_display(
            400.,
            500.,
            2.,
            exact_runner::viewport::DisplayMode::Fullscreen,
            None,
        )
        .is_some());
    assert!(guarded.kernel().restated_is_empty());
    assert_eq!(guarded.kernel().env().viewport_height, 200.);
    assert_eq!(guarded.kernel().viewport_basis(), (400., 200.));
    assert_eq!(guarded.kernel().node(gid).unwrap().style.translate.y, 100.);
}

#[test]
fn viewport_translate_restates_lowered_android_animation_base() {
    use exact_kernel::ViewportUnit::Vh;
    let src = "keyframes slide\n  from translate=\"0 0\"\ncomponent App\n  state go = false\n  action start\n    go = true\n  view\n    box width=400 height=200\n      button \"Go\" testId=\"go\" press=start width=20 height=20\n      box testId=\"panel\" width=40 height=40 animation=(go ? \"slide 1s linear both\" : \"none\")\n";
    let mut h = Host::boot(
        &crate::test_plan(src),
        Empty,
        Box::new(MonospaceMeasurer::default()),
        400.,
        200.,
    )
    .unwrap()
    .0;
    h.lowering = true;
    h.engine
        .set_lowered_properties(&crate::host::lower::LOWERED);
    let id = panel(&h);
    let key = h.kernel().node(id).unwrap().key;
    commit_style(&mut h, id, vp_patch(StyleId::Translate, Vh, 50.));
    assert_eq!(h.presented(id).translate, (0., 100.));

    let go = h
        .kernel()
        .node_by_key(h.kernel().find_by_test_id("go")[0])
        .unwrap()
        .id;
    assert_eq!(h.dispatch_at(go, exact_runner::Event::Press, 0.), None);
    assert_ne!(h.lowered_mask(key), 0);
    let epoch_before = h.lowered_epoch();
    let tracks_before = h.layer_tracks(key, &h.presented(id), (40., 40.));
    assert!(tracks_before.contains(&100.0f32.to_bits()));

    assert_eq!(h.resize(400., 600.), None);
    assert!(h.kernel().restated_is_empty());
    assert!(h.lowered_epoch() > epoch_before);
    assert!(h.lowered_changed_after(key, epoch_before));
    assert_eq!(h.presented(id).translate, (0., 300.));
    let tracks_after = h.layer_tracks(key, &h.presented(id), (40., 40.));
    assert_ne!(tracks_after, tracks_before);
    assert!(tracks_after.contains(&300.0f32.to_bits()));
}

#[test]
fn viewport_translate_seeks_height_projection_with_restate() {
    use exact_kernel::{StyleValue, ViewportUnit::Vh};
    let mut h = boot(Box::new(MonospaceMeasurer::default()));
    let id = panel(&h);
    h.set_height_owner(Some(id)).unwrap();
    let mut patch = vp_patch(StyleId::Translate, Vh, 50.);
    patch.height = Dimension::Points(100.);
    patch.mask.set(StyleId::Height);
    patch
        .set_dynamic(
            StyleId::Transition,
            &StyleValue::Text("height 1s linear, translate 1s linear".into()),
        )
        .unwrap();
    commit_style(&mut h, id, patch);
    assert_eq!(h.advance(1000.), None);
    assert_eq!(h.presented(id).translate, (0., 150.));

    let mut grow = StyleProps::default().with_rows(|rows| {
        rows.height = Dimension::Points(200.);
    });
    grow.mask.set(StyleId::Height);
    commit_style(&mut h, id, grow);
    h.now_ms = 1500.;
    assert_eq!(h.resize(400., 600.), None);
    assert!(h.kernel().restated_is_empty());
    assert!((h.kernel().node(id).unwrap().frame.height - 150.).abs() < 1e-2);
    assert_eq!(h.presented(id).translate, (0., 150.));
    assert_eq!(h.advance(2000.), None);
    assert!((h.presented(id).translate.1 - 225.).abs() < 1e-2);
}

#[test]
fn viewport_translate_press_only_resize_presents_completed_fade() {
    use crate::presenter::{PainterChoice, Presenter};
    use exact_kernel::ViewportUnit::Vh;
    use std::path::PathBuf;

    let src = "component App\n  state faded = false\n  action fade\n    faded = true\n  view\n    column width=\"100%\" height=\"100%\"\n      button \"Fade\" testId=\"go\" press=fade width=40 height=40\n      box testId=\"fader\" width=40 height=40 opacity=(faded ? 0 : 1) transition=\"opacity 1s linear\"\n      button \"Hold\" testId=\"btn\" width=40 height=40\n";
    let (mut p, err) = Presenter::boot_with(
        &crate::test_plan(src),
        (),
        (400., 200.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(err.is_none(), "{err:?}");
    let id_of = |p: &Presenter<()>, name| {
        let k = p.host.kernel();
        k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
    };
    let (go, fader, btn) = (id_of(&p, "go"), id_of(&p, "fader"), id_of(&p, "btn"));
    commit_style(&mut p.host, btn, vp_patch(StyleId::PressTranslate, Vh, 10.));
    assert_eq!(p.host.dispatch_at(go, exact_runner::Event::Press, 0.), None);
    assert_eq!(p.after_commit(), None);
    assert_eq!(p.host.presented(fader).opacity, 1.);
    assert!(p.host.motion());

    assert_eq!(p.host.host_launch("/unmatched", 1000.), Ok(false));
    assert_eq!(p.resize(400., 600.), None);
    assert!(!p.host.motion());
    assert_eq!(
        p.host.presented(fader).opacity,
        0.,
        "completed opacity fade must not stay painted at 1 after press-only restate"
    );
}

#[test]
fn viewport_translate_refused_resize_preserves_inflight_content_region_measurement() {
    use crate::content_region::{test_hooks, test_service, ContentRegionRegistration};
    use crate::presenter::{PainterChoice, Presenter};
    use exact_runner::viewport::DisplayMode;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    let _service = test_service();
    let src = r#"shape Viewport
  width: number
  height: number
component App
  resource v = exactViewport() as shape Viewport
  derive guard = 1 / (v.height - 600)
  view
    column width="100%" height="100%"
      text `${guard}` height=24
      view id="owner" width=400 height=200 overflow-x="hidden" overflow-y="hidden"
        scroll id="content" width=400 height=200
          view height=300
            text "Measuring paragraph" testId="measure" font-size="10vh"
        text "Preparing content" id="pending" position="absolute"
"#;

    #[cfg(windows)]
    struct WakeWaiter(std::sync::Arc<(std::sync::Mutex<u64>, std::sync::Condvar)>);
    #[cfg(windows)]
    impl WakeWaiter {
        fn install() -> Self {
            let signal =
                std::sync::Arc::new((std::sync::Mutex::new(0u64), std::sync::Condvar::new()));
            let cloned = signal.clone();
            crate::wake::install(Some(std::sync::Arc::new(move || {
                let mut count = cloned.0.lock().unwrap();
                *count = count.wrapping_add(1);
                cloned.1.notify_all();
            })));
            Self(signal)
        }
        fn generation(&self) -> u64 {
            *self.0 .0.lock().unwrap()
        }
        fn wait(&self, seen: u64, end: Instant, what: &str) {
            let mut guard = self.0 .0.lock().unwrap();
            while *guard == seen {
                let left = end.saturating_duration_since(Instant::now());
                assert!(!left.is_zero(), "{what}");
                let (next, _) = self.0 .1.wait_timeout(guard, left).unwrap();
                guard = next;
            }
        }
    }
    #[cfg(windows)]
    impl Drop for WakeWaiter {
        fn drop(&mut self) {
            crate::wake::install(None);
        }
    }
    #[cfg(windows)]
    let waiter = WakeWaiter::install();

    let gate = test_hooks::next_text();
    let (mut p, err) = Presenter::boot_region_with_fixture_fonts(
        &crate::test_plan(src),
        (),
        (400., 200.),
        1.,
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/caltrain")),
        PainterChoice::Cpu,
        ContentRegionRegistration {
            activate: None,
            owner: "owner",
            content: "content",
            pending: "pending",
        },
    )
    .unwrap();
    assert!(err.is_none(), "{err:?}");
    #[cfg(unix)]
    #[allow(unsafe_code)]
    fn wait_completion(p: &Presenter<()>, end: Instant, what: &str) {
        assert!(p.host.content_region().unwrap().refusal().is_none());
        let left = end.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "{what}");
        let fd = p.content_region_fd().expect("content region completion fd");
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let timeout_ms = left.as_millis().clamp(1, i32::MAX as u128) as i32;
        let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        assert!(
            ready > 0
                || (ready < 0
                    && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted),
            "{what}: poll returned {ready}"
        );
    }
    let _ = p.frame();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        #[cfg(windows)]
        let seen = waiter.generation();
        if p.host.poll_content_region().unwrap() {
            break;
        }
        #[cfg(unix)]
        wait_completion(&p, end, "catalog initialization watchdog");
        #[cfg(windows)]
        {
            assert!(p.host.content_region().unwrap().refusal().is_none());
            waiter.wait(seen, end, "catalog initialization watchdog");
        }
    }
    gate.entered();
    let measure_id = {
        let k = p.host.kernel();
        k.node_by_key(k.find_by_test_id("measure")[0]).unwrap().id
    };
    let pending = p
        .host
        .kernel()
        .region_text_request()
        .cloned()
        .expect("in-flight measurement request");
    let rev_before = pending.stamp().metric_revision();
    assert_eq!(
        p.host
            .kernel()
            .node(measure_id)
            .unwrap()
            .paragraph_stamp()
            .unwrap()
            .metric_revision(),
        rev_before
    );

    // Repeating refused resizes must leave both the pending request and the
    // paragraph's metric revision intact, so one answer publishes the region.
    for _ in 0..3 {
        assert!(p.resize(400., 600.).is_some());
        assert!(p.host.kernel().region_text_request() == Some(&pending));
        assert!(p
            .host
            .set_window_view(Some((400., 600.)), None, None, None, None, None)
            .is_err());
        assert!(p.host.kernel().region_text_request() == Some(&pending));
        assert!(p
            .set_window_display((400., 600.), 1., DisplayMode::Fullscreen, None)
            .is_some());
        assert!(p.host.kernel().region_text_request() == Some(&pending));
    }
    assert_eq!(
        p.host
            .kernel()
            .node(measure_id)
            .unwrap()
            .paragraph_stamp()
            .unwrap()
            .metric_revision(),
        rev_before,
        "refused resizes must not advance font-size: 10vh paragraph metric revision"
    );

    drop(gate);
    let mut polls_with_work = 0usize;
    let end = Instant::now() + Duration::from_secs(30);
    while !p.host.content_region().unwrap().receipt().unwrap().current {
        #[cfg(windows)]
        let seen = waiter.generation();
        if p.host.poll_content_region().unwrap() {
            polls_with_work += 1;
        } else {
            #[cfg(unix)]
            wait_completion(&p, end, "content region completion watchdog");
            #[cfg(windows)]
            {
                assert!(p.host.content_region().unwrap().refusal().is_none());
                waiter.wait(seen, end, "content region completion watchdog");
            }
        }
    }
    assert_eq!(
        polls_with_work, 1,
        "region must publish from the single in-flight answer without re-measuring"
    );
}

#[test]
fn viewport_translate_height_drag_panel_em_vh_matches_main_on_resize() {
    use crate::presenter::{PainterChoice, Presenter};
    use exact_kernel::ViewportUnit::Vh;
    use std::path::PathBuf;

    let src = r#"component App
  state seen = 0
  action release(h: number, v: number)
    seen = h + v
  view
    box width="100%" height="100%"
      column id="panel" testId="panel" width=300 height="1em" font-size="10vh" box-sizing="border-box" transition="height 1s linear"
        box testId="handle" heightDragFor="panel" heightrelease=release height=20 touch-action="none"
          text "drag"
      box testId="mover" width=20 height=20
        text "m"
"#;
    for with_translate in [false, true] {
        let (mut p, err) = Presenter::boot_with(
            &crate::test_plan(src),
            (),
            (400., 200.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(err.is_none(), "{err:?}");
        let id_of = |p: &Presenter<()>, name| {
            let k = p.host.kernel();
            k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
        };
        let (panel_id, mover_id) = (id_of(&p, "panel"), id_of(&p, "mover"));
        assert!(p.host.page_presented().is_none());
        // Settle the heightDragFor panel at height 20 px (10vh at height 200).
        assert_eq!(p.resize(400., 200.), None);
        let _ = p.clock(1000.);
        assert_eq!(p.host.kernel().node(panel_id).unwrap().frame.height, 20.);
        assert!(!p.host.motion());
        if with_translate {
            commit_style(&mut p.host, mover_id, vp_patch(StyleId::Translate, Vh, 50.));
            assert_eq!(p.host.presented(mover_id).translate.1, 100.);
        }

        assert_eq!(p.resize(400., 600.), None);
        assert_eq!(
            p.host.kernel().node(panel_id).unwrap().frame.height,
            60.,
            "with_translate={with_translate}: height: 1em under font-size: 10vh must snap to 60 px on resize like main"
        );
        assert!(!p.host.motion());
        if with_translate {
            assert_eq!(p.host.presented(mover_id).translate.1, 300.);
        }
        p.tick(1500.);
        assert_eq!(p.host.kernel().node(panel_id).unwrap().frame.height, 60.);
    }
}

#[test]
fn each_accepted_held_height_moves_the_presented_generation() {
    // A held value lays out without a commit (the kernel's epoch stays), so
    // the presented generation is what marks the last paint stale: a host
    // that moves its last paint while it is unchanged would show the old
    // height (Android's reader did, one drag move in two or three).
    let mut h = boot(Box::new(MonospaceMeasurer::default()));
    let panel = panel(&h);
    h.set_height_owner(Some(panel)).unwrap();
    let held = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
    let epoch = h.kernel().epoch();
    let mut was = h.presented_generation;
    for (at, px) in [(16., 200.), (33., 220.), (50., 240.)] {
        assert!(h.hold_update(held.token, Value::scalar(px), at).unwrap());
        assert_ne!(h.presented_generation, was, "held height {px} left the generation");
        was = h.presented_generation;
    }
    assert_eq!(h.kernel().epoch(), epoch, "a held height commits nothing");
}

#[test]
fn a_held_height_that_snaps_back_on_its_end_moves_the_presented_generation() {
    // With no transition the end lays the authored height out at once, with
    // no commit: only the presented generation marks the held paint stale.
    let mut h = boot(Box::new(MonospaceMeasurer::default()));
    let panel = panel(&h);
    let mut patch = StyleProps::default();
    patch.mask.set(StyleId::Transition);
    assert!(style(&mut h, patch).is_none());
    h.set_height_owner(Some(panel)).unwrap();
    let held = h.hold_begin(panel, Property::Height, 0.).unwrap().unwrap();
    assert!(h.hold_update(held.token, Value::scalar(240.), 16.).unwrap());
    assert_eq!(h.kernel().node(panel).unwrap().frame.height, 240.);
    let (was, epoch) = (h.presented_generation, h.kernel().epoch());
    assert!(h.hold_end(held.token, HoldEnd::Cancel, 33.).unwrap());
    assert_eq!(h.kernel().node(panel).unwrap().frame.height, 180.);
    assert_eq!(h.kernel().epoch(), epoch, "the snap commits nothing");
    assert_ne!(h.presented_generation, was, "the snap left the generation");
}

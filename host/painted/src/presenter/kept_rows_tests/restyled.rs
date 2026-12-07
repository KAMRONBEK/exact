//! A kept row holding a box the kernel restyled in place (`LayoutReceipt::restyled`) is recorded
//! again, and no other row is.
use super::*;

fn red(pixel: tiny_skia::PremultipliedColorU8) -> bool {
    pixel.red() > 200 && pixel.green() < 50 && pixel.blue() < 50
}

fn boot_cpu(source: &str, size: (f32, f32)) -> Presenter<()> {
    let (p, error) = Presenter::boot_with_fixture_fonts(
        &crate::test_plan(source),
        (),
        size,
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p
}

/// The reader's corner radius is its bottom safe-area inset (LLP 1123 D9), and it ends at the
/// window's bottom edge, where the session's band lies. The band moves that inset and no frame,
/// so only the receipt's `restyled` names the reader; hit-testing and painted pixels reflect the
/// new radius while the sibling row stays kept.
#[test]
fn a_row_whose_box_an_observation_restyled_is_recorded_again() {
    let source = r##"component App
  view
    column
      scroll testId="port" width=400 height=300 -exact-safe-area-ignore="container bottom"
        column width=400
          box testId="plain" width=200 height=250 background-color="#0000ff"
          box testId="reader" width=200 height=50 overflow="clip" background-color="#ff0000" border-radius="var(--exact-safe-area-inset-bottom)"
            box testId="child" width=200 height=50
"##;
    let mut p = boot_cpu(source, (400., 300.));
    let heard = Rc::new(RefCell::new(Heard::default()));
    p.brush.replace_backend(Box::new(Keeps {
        heard: heard.clone(),
        row: 0,
    }));
    let _ = p.frame();
    let first = std::mem::take(&mut *heard.borrow_mut());
    assert_eq!(first.begun.len(), 2, "each box a kept row");
    let reader = p.host.kernel().find_by_test_id("reader")[0];
    let child_id = p
        .host
        .kernel()
        .node_by_key(p.host.kernel().find_by_test_id("child")[0])
        .unwrap()
        .id;
    let frame = p.host.kernel().node_by_key(reader).unwrap().frame;
    assert_eq!(p.hit(1., 251.), Some(child_id), "square corner hits child");

    assert_eq!(p.set_safe_area([0., 0., 20., 0.]), None);
    let node = p.host.kernel().node_by_key(reader).unwrap();
    assert_eq!(node.frame, frame, "its frame stays");
    let bottom = p.host.kernel().observation(node.id).map(|o| o[2]);
    assert_eq!(bottom, Some(Some(20.)), "and it reads the band");
    // Hit-testing immediately after `set_safe_area`, before `frame()`, clips child at the rounded corner.
    assert_ne!(
        p.hit(1., 251.),
        Some(child_id),
        "rounded corner clips child before frame"
    );
    assert_eq!(
        p.hit(100., 275.),
        Some(child_id),
        "interior still hits child"
    );

    let _ = p.frame();
    let heard = heard.borrow();
    let again: Vec<_> = heard.begun.iter().map(|(_, previous)| *previous).collect();
    assert_eq!(again, [Some(first.begun[1].0)], "the reader's row alone");

    // Verify rendered CPU pixels update at the rounded corner while interior stays red.
    let mut cpu = boot_cpu(source, (400., 300.));
    let before = cpu.frame();
    assert!(red(before.pixel(1, 251).unwrap()), "corner starts red");
    assert_eq!(cpu.set_safe_area([0., 0., 20., 0.]), None);
    let after = cpu.frame();
    assert!(
        !red(after.pixel(1, 251).unwrap()),
        "rounded corner repainted"
    );
    assert!(red(after.pixel(100, 275).unwrap()), "interior stays red");
}

/// A capture above an ordinary scroller (which keeps its default bottom inset) restyles only the
/// reading row when the session band changes without changing `env()`, invalidating `Still` and
/// updating pixels and hits without re-recording sibling rows.
#[test]
fn a_row_reading_a_captured_observation_without_env_change_is_recorded_alone() {
    let source = r##"component App
  view
    column width=400 height=300 --foot="var(--exact-safe-area-inset-bottom)"
      scroll testId="port" width=400 height=300
        column width=400
          box testId="plain" width=200 height=250 background-color="#0000ff"
          box testId="reader" width=200 height=50 overflow="clip" background-color="#ff0000" border-radius="var(--foot)"
            box testId="child" width=200 height=50
"##;
    let mut p = boot_cpu(source, (400., 300.));
    let heard = Rc::new(RefCell::new(Heard::default()));
    p.brush.replace_backend(Box::new(Keeps {
        heard: heard.clone(),
        row: 0,
    }));
    let _ = p.frame();
    let still_before = p.still();
    let first = std::mem::take(&mut *heard.borrow_mut());
    assert_eq!(first.begun.len(), 2, "each box a kept row");
    let reader = p.host.kernel().find_by_test_id("reader")[0];
    let child_id = p
        .host
        .kernel()
        .node_by_key(p.host.kernel().find_by_test_id("child")[0])
        .unwrap()
        .id;
    let frame = p.host.kernel().node_by_key(reader).unwrap().frame;
    assert_eq!(p.hit(1., 251.), Some(child_id));

    // Change only the session band while leaving `env()` at `[0.; 4]`.
    assert_eq!(
        p.host.set_window_view(
            None,
            Some([0.; 4]),
            Some([0., 0., 20., 0.]),
            None,
            None,
            None,
        ),
        Ok(true)
    );
    p.dirty = true;
    assert_eq!(p.after_commit(), None);
    assert_eq!(p.host.kernel().env().bottom, 0.0, "env stayed unchanged");
    assert_eq!(
        p.host.kernel().node_by_key(reader).unwrap().frame,
        frame,
        "its frame stays"
    );
    assert!(
        p.still() != still_before,
        "still frame invalidated for restyled row"
    );
    assert_ne!(
        p.hit(1., 251.),
        Some(child_id),
        "rounded corner clips child"
    );
    assert_eq!(
        p.hit(100., 275.),
        Some(child_id),
        "interior still hits child"
    );
    let _ = p.frame();
    let heard = heard.borrow();
    let again: Vec<_> = heard.begun.iter().map(|(_, previous)| *previous).collect();
    assert_eq!(again, [Some(first.begun[1].0)], "only the reader row");
}

/// `set_env` restyles only the rows that read `env()` through `LayoutReceipt::restyled`, leaving
/// sibling rows kept without invalidating the whole scroller.
#[test]
fn a_row_reading_env_is_recorded_alone_and_siblings_stay_kept() {
    let source = r##"component App
  view
    column
      scroll testId="port" width=400 height=300
        column width=400
          box testId="plain" width=200 height=250 background-color="#0000ff"
          box testId="reader" width=200 height=50 background-color="#ff0000" border-radius="env(safe-area-inset-bottom)"
"##;
    let mut p = boot_cpu(source, (400., 300.));
    let heard = Rc::new(RefCell::new(Heard::default()));
    p.brush.replace_backend(Box::new(Keeps {
        heard: heard.clone(),
        row: 0,
    }));
    let _ = p.frame();
    let first = std::mem::take(&mut *heard.borrow_mut());
    assert_eq!(first.begun.len(), 2);
    assert_eq!(p.set_safe_area([0., 0., 20., 0.]), None);
    let _ = p.frame();
    let heard = heard.borrow();
    let again: Vec<_> = heard.begun.iter().map(|(_, previous)| *previous).collect();
    assert_eq!(again, [Some(first.begun[1].0)], "only the env reader row");
}

/// Scrolling a list when no reader's observation changes re-records zero rows and keeps `Still`.
#[test]
fn a_scroll_that_moves_no_readers_observation_keeps_all_rows_and_still() {
    let rows =
        "          box width=390 height=44 flex-shrink=0 background-color=\"#dddddd\"\n".repeat(40);
    let source = format!(
        "component App\n  view\n    column width=390 height=600 --head=\"var(--exact-safe-area-inset-top)\"\n      scroll testId=\"port\" width=390 height=600\n        column width=390\n          box testId=\"reader\" width=390 height=44 flex-shrink=0 background-color=\"#ff0000\" border-radius=\"var(--head)\"\n{rows}"
    );
    let mut p = boot_cpu(&source, (390., 600.));
    let heard = Rc::new(RefCell::new(Heard::default()));
    p.brush.replace_backend(Box::new(Keeps {
        heard: heard.clone(),
        row: 0,
    }));
    let port = {
        let k = p.host.kernel();
        k.node_by_key(k.find_by_test_id("port")[0]).unwrap().id
    };
    let _ = p.frame();
    let still = p.still();
    assert!(still.is_some());
    heard.borrow_mut().begun.clear();
    for step in 1..=20 {
        p.scroll_to(port, (0., step as f32 * 24.));
        let _ = p.frame();
    }
    assert!(
        heard.borrow().begun.is_empty(),
        "no row re-recorded while observations stay steady"
    );
    assert!(p.still() == still, "still frame stays reusable on scroll");
}

/// Timed comparison of scrolling a long list under a collapsing top band: targeted
/// `LayoutReceipt::restyled` invalidation (re-recording only the reader row) versus marking every
/// kept row stale on each step. Ignored because it times; run with
/// `cargo test --profile host-dev -p exact-painted --lib collapsing_title_scroll_kept_rows_cost -- --ignored --nocapture`.
#[test]
#[ignore = "times; run with --profile host-dev --ignored --nocapture"]
fn collapsing_title_scroll_kept_rows_cost() {
    use std::time::Instant;
    let before_rows =
        "          box width=390 height=44 flex-shrink=0 background-color=\"#dddddd\"\n".repeat(9);
    let after_rows =
        "          box width=390 height=44 flex-shrink=0 background-color=\"#dddddd\"\n"
            .repeat(391);
    let source = format!(
        "component App\n  view\n    column width=390 height=844 --head=\"var(--exact-safe-area-inset-top)\"\n      scroll testId=\"port\" width=390 height=844\n        column width=390\n{before_rows}          box testId=\"reader\" width=390 height=44 flex-shrink=0 background-color=\"#ff0000\" border-radius=\"var(--head)\"\n{after_rows}"
    );
    let measure = |invalidate_all: bool| {
        let mut p = boot_cpu(&source, (390., 844.));
        let heard = Rc::new(RefCell::new(Heard::default()));
        p.brush.replace_backend(Box::new(Keeps {
            heard: heard.clone(),
            row: 0,
        }));
        let port = {
            let k = p.host.kernel();
            k.node_by_key(k.find_by_test_id("port")[0]).unwrap().id
        };
        let _ = p.frame();
        // Warm one step.
        assert_eq!(
            p.host.set_window_view(
                None,
                Some([0.; 4]),
                Some([96., 0., 0., 0.]),
                None,
                None,
                None,
            ),
            Ok(true)
        );
        p.dirty = true;
        assert_eq!(p.after_commit(), None);
        let _ = p.frame();
        heard.borrow_mut().begun.clear();
        let mut samples = Vec::new();
        for step in 1..=25 {
            let top = 96.0 - step as f32 * 2.0;
            let t = Instant::now();
            assert_eq!(
                p.host.set_window_view(
                    None,
                    Some([0.; 4]),
                    Some([top, 0., 0., 0.]),
                    None,
                    None,
                    None,
                ),
                Ok(true)
            );
            p.dirty = true;
            assert_eq!(p.after_commit(), None);
            if invalidate_all {
                p.brush.forget_rows();
            }
            p.scroll_to(port, (0., step as f32 * 16.0));
            let _ = p.frame();
            samples.push(t.elapsed());
        }
        samples.sort();
        let recordings = heard.borrow().begun.len();
        (samples[samples.len() / 2], recordings)
    };
    let (targeted_med, targeted_rows) = measure(false);
    let (all_med, all_rows) = measure(true);
    eprintln!(
        "collapsing-title scroll (401 rows, 25 steps): targeted median {targeted_med:?} ({targeted_rows} row recordings), invalidate-all median {all_med:?} ({all_rows} row recordings)"
    );
    assert_eq!(targeted_rows, 25, "1 reader row per step");
    assert!(all_rows > targeted_rows * 10);
}

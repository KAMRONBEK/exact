//! Windowed lists beside other list and arm edits.
use super::*;

/// Bring the window to `at` and let its measurements settle.
fn scrolled(s: &mut Session, id: SlotId, mut at: f64) {
    for _ in 0..10 {
        let f = s.report_window(id, at).unwrap();
        shown(s);
        if f.measured && f.offset == at {
            return;
        }
        at = f.offset;
    }
    panic!("fixed rows did not settle");
}

/// The same reply into a windowed list: the changed row is the only one read, mounted or
/// not, and the window brought to it shows the reply's title.
#[test]
fn a_windowed_list_reads_the_changed_row_alone() {
    for n in [10usize, 100, 1_000] {
        for at in [0, n / 2, n - 1] {
            let mut s = boot(WINDOW, LINKED);
            land(&mut s, &body(&base(n)));
            let id = s.target("list").unwrap();
            scrolled(&mut s, id, 0.);
            let mut rows = base(n);
            rows[at].1.push('x');
            let landing = land(&mut s, &body(&rows));
            if cfg!(debug_assertions) {
                assert_eq!(landing.positions, Some(vec![at as u32]), "{n} at {at}");
                assert_eq!(landing.visits, 1, "{n} at {at}");
            }
            let top = (24 * at.min(n - 4)) as f64;
            scrolled(&mut s, id, top);
            for row in at.min(n - 4)..at.min(n - 4) + 4 {
                let node = s
                    .target(&format!("row-{}", row + 1))
                    .expect("a mounted row");
                let text = s.reader().get(node).unwrap().text.try_string().unwrap();
                assert_eq!(text, rows[row].1, "{n} at {at}: row {row}");
            }
        }
    }
}

fn list_regression(source: &str) -> (Plan, Session) {
    let plan = contract::compile(source).unwrap();
    let session = crate::boot(&plan, 1, Constraints::new(120 * 64, 250 * 64)).unwrap();
    (plan, session)
}

#[test]
fn sibling_edits_prepare_a_window_once_before_same_width_scroll() {
    let (_, mut s) = list_regression(
        r#"component App
  state count = 1
  action grow
    count = 2
  view
    column position="relative"
      for group in [1] key=group
        column position="relative"
          column position="relative"
            for first in [1] key=first
              list virtualized=true estimated-item-height=24 height=24 width=120 testId=`window-${count}`
                for i in range(count) key=i
                  view height=24 testId=`item-${i}`
          column position="relative"
            for second in range(count) key=second
              view height=24 testId=`sibling-${second}`
"#,
    );
    let id = s.target("window-1").unwrap();
    scrolled(&mut s, id, 0.);
    s.action(exact_plan::ActionsId(0), &[]).unwrap();
    assert_eq!(s.target("window-2"), Some(id));
    assert!(s.target("sibling-1").is_some());
    scrolled(&mut s, id, 24.);
    assert_eq!(s.window_position(id), Some((24., 24.)));
    assert!(s.target("item-1").is_some());
}

#[test]
fn closing_the_first_siblings_conditional_window_keeps_the_second_sibling() {
    let (_, mut s) = list_regression(
        r#"component App
  state shown = true
  action close
    shown = false
  view
    column position="relative"
      for group in [1] key=group
        column position="relative"
          column position="relative"
            for first in [1] key=first
              column position="relative"
                if shown
                  list virtualized=true estimated-item-height=24 height=96 width=120 testId="window"
                    for i in range(shown ? 32 : 0) key=i
                      view height=24
          column position="relative"
            for second in [1] key=second
              view height=24 testId=(shown ? "before" : "after")
"#,
    );
    let window = s.target("window").unwrap();
    let sibling = s.target("before").unwrap();
    s.action(exact_plan::ActionsId(0), &[]).unwrap();
    assert!(s.target("window").is_none());
    assert!(s.window_position(window).is_none());
    assert_eq!(s.target("after"), Some(sibling));
}

#[test]
fn the_earlier_group_window_refuses_before_the_later_group_region() {
    use exact_core_eval::ReadSite;
    let source = r#"component App
  state divisor = 1
  action zero
    divisor = 0
  view
    column position="relative"
      for group in [1, 2] key=group
        column position="relative"
          list virtualized=true estimated-item-height=24 height=96 width=120 testId=`window-${group}`
            for i in range(32) key=(i / (group == 1 ? divisor : 1))
              view height=24
          column
            for i in [3, 5] key=(i / (group == 2 ? divisor : 1))
              view height=24
"#;
    // The later group can be present already or arrive on the refusing turn.
    for groups in ["[1, 2]", "(divisor == 1 ? [1] : [1, 2])"] {
        let (plan, mut s) = list_regression(&source.replace("[1, 2]", groups));
        let first = plan
            .regions
            .iter()
            .position(|r| r.parent.is_some_and(|id| crate::lists::enabled(&plan, id)))
            .unwrap() as u32;
        shown(&mut s);
        let epoch = s.reader().epoch();
        let refused = s.action(exact_plan::ActionsId(0), &[]).unwrap_err();
        assert!(
            matches!(refused, ActionError::Trap(Trap::Reader {
                site: ReadSite::Region(region), ref cause,
            }) if region == first && matches!(**cause, Trap::NonFiniteKey { .. })),
            "{refused:?}"
        );
        assert_eq!(s.reader().epoch(), epoch);
        assert!(s.take_revision().is_none());
    }
}

#[test]
fn the_second_window_crosses_the_shared_limit_before_the_third_checks_keys() {
    use exact_core_eval::ReadSite;
    let (plan, mut s) = list_regression(
        r#"component App
  state name = "short"
  state divisor = 1
  action fail(id: string)
    name = id
    divisor = 0
  view
    column
      list virtualized=true estimated-item-height=24 height=96 width=120 testId="first"
        for i in range(32) key=i
          view height=24 testId=name
      list virtualized=true estimated-item-height=24 height=96 width=120 testId="second"
        for i in range(32) key=i
          view height=24 testId=name
      list virtualized=true estimated-item-height=24 height=96 width=120 testId="third"
        for i in range(32) key=(i / divisor)
          view height=24
"#,
    );
    let second = plan
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.parent.is_some_and(|id| crate::lists::enabled(&plan, id)))
        .nth(1)
        .unwrap()
        .0 as u32;
    shown(&mut s);
    let epoch = s.reader().epoch();
    let before = ["first", "second", "third"].map(|name| s.target(name).unwrap());
    let refused = s
        .action(
            exact_plan::ActionsId(0),
            &[Value::str(&"x".repeat(3 * 1024 * 1024))],
        )
        .unwrap_err();
    assert!(
        matches!(refused, ActionError::Trap(Trap::Reader {
        site: ReadSite::Region(region), ref cause,
    }) if region == second && matches!(**cause, Trap::ValueTooLarge { .. })),
        "{refused:?}"
    );
    assert_eq!(s.reader().epoch(), epoch);
    assert!(s.take_revision().is_none());
    for id in before {
        assert_eq!(s.window_position(id), Some((0., 672.)));
    }
}

#[test]
fn editing_a_retired_row_reader_keeps_the_replacements_measured_zeroes() {
    let (_, mut s) = list_regression(
        r#"component App
  state rows = [0, 1, 2, 3, 4, 5, 6, 7]
  state tall = true
  action replace
    rows = [8, 9, 10, 11, 12, 13, 14, 15]
  action edit
    tall = false
  view
    column
      list virtualized=true estimated-item-height=24 height=24 width=120 testId="window"
        for i in rows key=i
          column
            if i < 8
              if tall
                view height=24 testId=`item-${i}`
              else
                view height=48 testId=`item-${i}`
            else
              view height=0 testId=`item-${i}`
"#,
    );
    let id = s.target("window").unwrap();
    scrolled(&mut s, id, 0.);
    assert!(s.target("item-0").is_some());
    s.action(exact_plan::ActionsId(0), &[]).unwrap();
    assert!(s.target("item-0").is_none());
    for _ in 0..8 {
        scrolled(&mut s, id, 0.);
    }
    assert_eq!(s.window_position(id), Some((0., 0.)));
    let before = s.reader().epoch();
    s.action(exact_plan::ActionsId(1), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((0., 0.)));
    assert_eq!(s.reader().epoch(), before);
}

#[test]
fn mount_and_realization_stop_charging_rows_at_the_byte_limit() {
    use exact_core_eval::ReadSite;
    let input = Value::str(&"x".repeat(24 * 1024 * 1024));
    for initial in ["true", "false"] {
        let (plan, mut s) = list_regression(&format!(
            r#"component App
  state shown = {initial}
  state name = ""
  action show(id: string)
    shown = true
    name = id
  view
    column
      if shown
        list virtualized=true estimated-item-height=24 height=96 width=120 testId="window"
          for i in range(128) key=i
            column height=24 testId=name
              if i == 3 && name != ""
                for j in [1] key=(j / (i - 3))
                  view height=12
"#,
        ));
        let window = plan
            .regions
            .iter()
            .position(|r| r.parent.is_some_and(|id| crate::lists::enabled(&plan, id)))
            .unwrap() as u32;
        shown(&mut s);
        let epoch = s.reader().epoch();
        let before = s.target("window");
        let refused = s
            .action(exact_plan::ActionsId(0), &[input.clone()])
            .unwrap_err();
        assert!(
            matches!(refused, ActionError::Trap(Trap::Reader {
            site: ReadSite::Region(region), ref cause,
        }) if region == window && matches!(**cause, Trap::ValueTooLarge { .. })),
            "{initial}: {refused:?}"
        );
        assert_eq!(s.target("window"), before);
        assert_eq!(s.reader().epoch(), epoch);
        assert!(s.take_revision().is_none());
    }
}

#[test]
fn an_unselected_window_never_reads_the_parent_bindings() {
    let plan = contract::compile(
        "component App\n  view\n    list virtualized=true height=24\n      for i in [1] key=i\n        view height=24\n",
    )
    .unwrap();
    let parent = exact_plan::NodesId(
        (0..plan.nodes.len() as u32)
            .find(|&n| crate::lists::enabled(&plan, exact_plan::NodesId(n)))
            .unwrap(),
    );
    assert!(mount::windowed_parent::<{ crate::WINDOWS }>(&plan, parent));
    assert!(!mount::windowed_parent::<0>(
        &plan,
        exact_plan::NodesId(u32::MAX)
    ));
}

#[test]
fn an_offscreen_measurement_still_subscribes_to_its_rows_readers() {
    let (_, mut s) = list_regression(
        r#"component App
  state collapsed = true
  action expand
    collapsed = false
  view
    column
      list virtualized=true estimated-item-height=24 height=96 width=120 testId="window"
        for i in range(100) key=i
          column
            if i == 0
              if collapsed
                view height=0 testId="zero"
              else
                view height=24
            else
              view height=24
"#,
    );
    let id = s.target("window").unwrap();
    scrolled(&mut s, id, 0.);
    assert_eq!(s.window_position(id), Some((0., 2280.)));
    scrolled(&mut s, id, 1200.);
    assert!(s.target("zero").is_none());
    assert_eq!(s.window_position(id), Some((1200., 2280.)));
    s.action(exact_plan::ActionsId(0), &[]).unwrap();
    assert_eq!(s.window_position(id).unwrap().1, 2304.);
}

#[test]
fn a_window_under_a_shown_arm_reads_only_a_changed_reply_row() {
    let source = ROWS.replace(
        "  resource list",
        "  state shown = true\n  resource list",
    ).replace(
        "FOR",
        r#"if shown
        list listStyle="none" virtualized=true estimated-item-height=24 height=96 width=120 testId="list"
          for item in list key=item.id
            text item.title height=24 testId=`row-${item.id}`"#,
    );
    let plan = compiled(&source);
    let at = exact_core_regions::template::delivered::resource(plan.code(plan.regions[1].subject))
        .unwrap();
    assert_eq!(crate::delivered_regions(&plan), [(1, at)]);
    for n in [1_000, 10_000] {
        let initial = base(n);
        let mut next = initial.clone();
        next[3].1 = "Updated".into();
        for (link, sparse, seed) in [
            (LINKED, true, false),
            (LINKED, true, true),
            (BLIND, false, false),
        ] {
            let mut s = boot_plan(&plan, link, DELIVERING);
            assert!(land(&mut s, &body(&initial)).taken);
            #[cfg(debug_assertions)]
            if seed {
                s.compare_unchanged_window_items(s.target("list").unwrap());
            }
            let row = s.target("row-4").unwrap();
            let before = s.reader().get(row).unwrap().text;
            assert_eq!(before, "Note 4");
            let comparisons = s.core().table_work().read().window_item_comparisons;
            let now = std::time::Instant::now();

            let reply = land(&mut s, &body(&next));
            assert!(reply.taken);
            assert_eq!(s.target("row-4"), Some(row));
            assert_eq!(s.reader().get(row).unwrap().text, "Updated");
            let comparisons = s.core().table_work().read().window_item_comparisons - comparisons;
            eprintln!(
                "{n} rows, sparse={sparse}, seed={seed}: {} post-decode visits and {comparisons} item comparisons in {:?}",
                reply.visits,
                now.elapsed()
            );
            if cfg!(debug_assertions) {
                if sparse {
                    assert_eq!(reply.positions, Some(vec![3]));
                    assert_eq!(reply.visits, 1);
                    assert_eq!(comparisons == 1, !seed, "{comparisons} comparisons");
                } else {
                    assert!(reply.visits >= n as u64);
                }
            }
        }
    }
}

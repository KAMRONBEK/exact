use super::*;
use crate::AdmissionHost as Host;

const CHAT: &str = r#"component App:
  state count = 8
  state pane = 1
  state finding = false
  state folded = false
  action append:
    count = count + 1
  action searchAndAppend:
    finding = !finding
    count = count + 1
  action fold:
    folded = !folded
  action select(next: number):
    pane = next
  view:
    list listStyle="none" virtualized=true scrollFollowEnd=(pane == 1 && !finding && !folded) estimated-item-height=20 height=100 width=120 testId="chat":
      for i in range(count) key=i:
        view height=20
"#;

fn plan(source: &str) -> Plan {
    Plan::decode(&contract::compile(source).unwrap().encode()).unwrap()
}

fn chat(source: &str) -> (Session, SlotId) {
    let mut s = crate::boot(&plan(source), 1, Constraints::new(120 * 64, 100 * 64)).unwrap();
    let id = s.target("chat").unwrap();
    settle(&mut s, id, 60.);
    (s, id)
}

fn settle(s: &mut Session, id: SlotId, mut at: f64) {
    for _ in 0..10 {
        let feedback = s.report_window(id, at).unwrap();
        if feedback.measured && feedback.offset == at {
            return;
        }
        at = feedback.offset;
    }
    panic!("fixed rows did not settle");
}

#[test]
fn policy_precedes_the_append_and_leaves_a_reader_away_from_the_end_alone() {
    let (mut s, id) = chat(CHAT);
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((80., 80.)));
    s.action(ActionsId(1), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((80., 100.)));
    assert_eq!(s.list_rows(id).unwrap().end_slack, 0.);
    settle(&mut s, id, 100.);
    s.action(ActionsId(1), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((120., 120.)));
    settle(&mut s, id, 25.);
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((25., 140.)));
    settle(&mut s, id, 140.);
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((160., 160.)));
}

#[test]
fn seeded_non_boolean_follow_reader_is_refused() {
    let mut p = plan(CHAT);
    let follow = p
        .bindings
        .to_mut()
        .iter_mut()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == crate::vocab::PropId::ScrollFollowEnd as u16
        })
        .unwrap();
    follow.expr = p.regions[0].subject;
    let gaps = crate::tests::DYNAMIC.admit_appkit(&p).unwrap().missing;
    assert_eq!(gaps.get("list.follow-end"), Some(&1));
    let gaps = crate::tests::DYNAMIC
        .admit_linked::<true, { !crate::COMPONENTS }>(&p)
        .unwrap()
        .missing;
    assert_eq!(gaps.get("list.follow-end"), Some(&1));
}

const CONDITION: &str = "(pane == 1 && !finding && !folded)";

fn following(s: &Session, id: SlotId) -> bool {
    s.list_rows(id).unwrap().end_slack > 0.
}

#[test]
fn literals_have_no_reader_or_policy_subscription() {
    for enabled in [true, false] {
        let (mut s, id) = chat(&CHAT.replace(CONDITION, &enabled.to_string()));
        let list = s.list(id).unwrap();
        assert!(list.options.policy.is_none());
        assert_eq!(list.subject.len(), 1);
        s.action(ActionsId(1), &[]).unwrap();
        assert_eq!(following(&s, id), enabled);
        assert_eq!(
            s.window_position(id),
            Some((if enabled { 80. } else { 60. }, 80.))
        );
    }
}

#[test]
fn pane_and_fold_changes_update_only_the_live_policy_reads() {
    let (mut s, id) = chat(CHAT);
    let work = |s: &Session| {
        let w = s.core().table_work().read();
        (
            w.rows_visited,
            w.keys_compared,
            w.rows_rendered,
            s.list(id).unwrap().whole_invalidations,
        )
    };
    let before = work(&s);
    s.action(ActionsId(3), &[Value::Number(2.)]).unwrap();
    assert!(!following(&s, id));
    assert_eq!(
        s.list(id)
            .unwrap()
            .options
            .policy
            .as_ref()
            .unwrap()
            .reads
            .len(),
        1
    );
    s.action(ActionsId(2), &[]).unwrap();
    s.action(ActionsId(3), &[Value::Number(1.)]).unwrap();
    assert!(!following(&s, id));
    s.action(ActionsId(2), &[]).unwrap();
    assert!(following(&s, id));
    assert_eq!(work(&s), before);
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((80., 80.)));
}

#[test]
fn each_mounted_pane_owns_its_derived_policy() {
    let source = r#"component App:
  state pane = 1
  state count = 8
  derive active = pane == 1
  action switchAndAppend:
    pane = 2
    count = count + 1
  view:
    column:
      for group in [1, 2] key=group:
        list listStyle="none" virtualized=true scrollFollowEnd=(group == 1 ? active : !active) estimated-item-height=20 height=100 width=120 testId=`pane-${group}`:
          for i in range(count) key=i:
            view height=20
"#;
    let p = plan(source);
    check_panes(&p);
    let paged = with_paged_code(p);
    check_panes(&paged);
    assert!(!paged.is_code_materialized());
}

fn check_panes(p: &Plan) {
    let admission = crate::tests::DYNAMIC
        .admit_linked::<true, { !crate::COMPONENTS }>(p)
        .unwrap();
    assert!(admission.missing.is_empty(), "{:?}", admission.missing);
    let mut s = crate::boot(p, 1, Constraints::new(120 * 64, 200 * 64)).unwrap();
    let a = s.target("pane-1").unwrap();
    let b = s.target("pane-2").unwrap();
    let reader = |id| s.list(id).unwrap().options.policy.as_deref().unwrap();
    assert!(Rc::ptr_eq(
        reader(a).follow.as_ref().unwrap(),
        reader(b).follow.as_ref().unwrap()
    ));
    for id in [a, b] {
        settle(&mut s, id, 60.);
    }
    assert!(following(&s, a) && !following(&s, b));
    s.action(ActionsId(0), &[]).unwrap();
    assert!(!following(&s, a) && following(&s, b));
    assert_eq!(s.window_position(a), Some((60., 80.)));
    assert_eq!(s.window_position(b), Some((80., 80.)));
}

#[test]
fn host_admission_keeps_unrelated_window_refusals() {
    for expr in [CONDITION, "folded", "true"] {
        let p = plan(&CHAT.replace(CONDITION, expr));
        for host in [
            Host::AppKit,
            Host::Portable,
            Host::UIKit,
            Host::AndroidCanvas,
            Host::Gtk,
        ] {
            let gaps = crate::tests::DYNAMIC
                .admit_on(host, &p, |_, _| {})
                .unwrap()
                .missing;
            if expr == "true" || matches!(host, Host::AppKit | Host::Portable) {
                assert!(gaps.is_empty(), "{gaps:?}");
            } else {
                assert_eq!(gaps.get("list.follow-end"), Some(&1), "{gaps:?}");
            }
        }
    }
    for (option, reason) in [
        ("scroll-restoration=\"manual\"", "list.window-policy"),
        ("padding-left=3", "list.window-insets"),
    ] {
        let p = plan(&CHAT.replace("virtualized=true", &format!("virtualized=true {option}")));
        let gaps = crate::tests::DYNAMIC.admit_appkit(&p).unwrap().missing;
        assert_eq!(gaps.get(reason), Some(&1), "{gaps:?}");
        assert!(!gaps.contains_key("list.follow-end"));
    }
}

#[test]
fn a_refused_pause_and_append_restores_the_policy_and_subscriptions() {
    let (mut s, id) = chat(CHAT);
    let mut staged = false;
    s.action_with(ActionsId(1), &[], |_, _| {
        staged = true;
        Err(CoreFault::BudgetExceeded)
    })
    .unwrap_err();
    assert!(staged);
    assert!(following(&s, id));
    assert_eq!(s.window_position(id), Some((60., 60.)));
    s.action(ActionsId(2), &[]).unwrap();
    assert!(!following(&s, id));
    s.action(ActionsId(2), &[]).unwrap();
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(s.window_position(id), Some((80., 80.)));
}

#[test]
fn follow_and_padding_change_in_the_same_turn() {
    let source = CHAT.replace(
        "width=120",
        r#"width=120 box-sizing="border-box" padding-top=(finding ? 10 : 0) padding-bottom=(finding ? 12 : 0)"#,
    );
    let mut s = crate::boot_selected(
        &plan(&source),
        1,
        Constraints::new(120 * 64, 100 * 64),
        "/",
        0.,
        crate::tests::DYNAMIC.in_column(crate::StyleColumn::Ios),
    )
    .unwrap();
    let id = s.target("chat").unwrap();
    settle(&mut s, id, 60.);
    s.action(ActionsId(1), &[]).unwrap();
    settle(&mut s, id, 60.);
    assert_eq!(s.window_position(id), Some((70., 102.)));
    settle(&mut s, id, 102.);
    s.action(ActionsId(1), &[]).unwrap();
    let at = s.window_position(id).unwrap().0;
    settle(&mut s, id, at);
    assert_eq!(s.window_position(id), Some((100., 100.)));
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas, target_family = "wasm")))]
#[test]
fn pausing_preserves_the_issued_sequence_and_late_answers_cannot_retire_a_newer_end() {
    use exact_scroll_placement::{Ack, Payload};
    let (mut s, id) = chat(CHAT);
    let place = |s: &mut Session, changed: bool| {
        settle(s, id, s.window_position(id).unwrap().0);
        assert_eq!(s.publish_list(id, PLACEMENT_PIXEL, false), changed);
        assert!(!s.placements_moved(false));
        s.list_request(id).unwrap()
    };
    assert!(!s.publish_list(id, PLACEMENT_PIXEL, false));
    s.report_list(id, 60., 60., true, PLACEMENT_PIXEL);
    s.report_list(id, 60., 60., false, PLACEMENT_PIXEL);
    s.action(ActionsId(0), &[]).unwrap();
    let first = place(&mut s, true);
    assert_eq!(first.payload, Payload::End);
    s.action(ActionsId(1), &[]).unwrap();
    assert_eq!(place(&mut s, false), first);
    assert!(s.list_preparation(id).is_none());
    assert_eq!(s.window_position(id), Some((80., 100.)));
    settle(&mut s, id, 100.);
    s.action(ActionsId(1), &[]).unwrap();
    let second = place(&mut s, true);
    assert_eq!(second.payload, Payload::End);
    assert!(second.sequence > first.sequence);
    let answer = |sequence, offset| Ack {
        sequence,
        epoch: 0,
        run: 0,
        applied: 0.,
        offset,
        cancelled: false,
    };
    assert!(!s.acknowledge_list(id, answer(first.sequence, 80.)).0);
    assert_eq!(s.list_request(id), Some(second));
    assert!(!s.placements_moved(false));
    assert!(s.acknowledge_list(id, answer(second.sequence, 120.)).0);
    assert!(!s.acknowledge_list(id, answer(first.sequence, 80.)).0);
    assert_eq!(s.list_request(id), None);
    assert!(s.placements_moved(false));
    assert!(s.publish_list(id, PLACEMENT_PIXEL, false));
    assert!(!s.placements_moved(false));
}

#[cfg(not(any(exact_host_appkit, exact_android_canvas, target_family = "wasm")))]
#[test]
fn a_visible_reveal_withdraws_the_end_on_the_next_projection() {
    let source = CHAT.replace("view height=20", "view height=20 testId=`row-${i}`");
    let (mut s, id) = chat(&source);
    assert!(!s.publish_list(id, PLACEMENT_PIXEL, false));
    s.report_list(id, 60., 60., true, PLACEMENT_PIXEL);
    s.report_list(id, 60., 60., false, PLACEMENT_PIXEL);
    s.action(ActionsId(0), &[]).unwrap();
    settle(&mut s, id, 80.);
    assert!(s.publish_list(id, PLACEMENT_PIXEL, false));
    assert!(s.list_request(id).is_some());

    let target = s.target("row-6").unwrap();
    s.reveal_list_ancestors(target);
    assert!(s.placements_moved(false));
    assert!(s.publish_list(id, PLACEMENT_PIXEL, false));
    assert_eq!(s.list_request(id), None);
    assert!(!s.placements_moved(false));
}

fn with_paged_code(mut p: Plan) -> Plan {
    p.code_mut().resize(64 * 1024, 0);
    let paged = Plan::decode_admitted::<{ exact_plan::table_id::ALL_MASK }>(&p.encode()).unwrap();
    assert!(paged.is_code_paged());
    paged
}

#[test]
fn a_follow_reader_keeps_bytecode_paged_through_admission_and_mount() {
    let paged = with_paged_code(plan(CHAT));
    let mut s = crate::boot(&paged, 1, Constraints::new(120 * 64, 100 * 64)).unwrap();
    let id = s.target("chat").unwrap();
    settle(&mut s, id, 60.);
    assert!(following(&s, id));
    s.action(ActionsId(1), &[]).unwrap();
    assert!(!following(&s, id));
    assert!(!s.plan.is_code_materialized());
}

#[test]
fn a_follow_reader_uses_the_selected_body() {
    let p = plan(&CHAT.replace(CONDITION, "finding"));
    let mut links = crate::DYNAMIC;
    links.body.lower = |_| Err("unlinked".into());
    let gaps = links.admit_appkit(&p).unwrap().missing;
    assert_eq!(gaps.get("list.follow-end"), Some(&1));

    links.body.lower = |wire| {
        let mut steps = exact_core_eval::lower(wire)?;
        if wire.first() == Some(&(exact_plan::Opcode::LoadSlot as u8)) && steps.len() == 2 {
            steps[0].run = exact_core_eval::op::boolean;
            steps[0].operand = 1;
        }
        Ok(steps)
    };
    let mut s =
        crate::boot_selected(&p, 1, Constraints::new(120 * 64, 100 * 64), "/", 0., links).unwrap();
    let id = s.target("chat").unwrap();
    settle(&mut s, id, 60.);
    assert!(following(&s, id));
}

#[test]
fn admission_names_a_selection_that_the_engine_does_not_link() {
    let app = plan(
        r#"component App:
  state selected: number[] = []
  view:
    list virtualized=true bind=selected height=120:
      for i in [0, 1, 2] key=i:
        text `Row ${i}`
"#,
    );
    let linked = cfg!(exact_list_selection);
    for (host, follows) in [
        (Host::UIKit, linked),
        (Host::AndroidCanvas, false),
        (Host::Gtk, false),
    ] {
        let gaps = crate::tests::DYNAMIC
            .admit_on(host, &app, |_, _| {})
            .unwrap()
            .missing;
        assert_eq!(gaps.contains_key("list.bind"), !follows, "{gaps:?}");
    }
}

#[cfg(exact_list_selection)]
#[path = "selection_tests.rs"]
mod selection_tests;

#[cfg(all(exact_host_appkit, exact_list_text))]
#[path = "words_tests.rs"]
mod words_tests;

#[path = "choices_tests.rs"]
mod choices_tests;

fn pinned(source: &str, session: u64) -> (Session, SlotId) {
    let mut links = crate::tests::DYNAMIC.in_column(crate::StyleColumn::Ios);
    links.native = Some(&crate::native_tables::NativeTables::UIKIT_TEST);
    let mut s = crate::boot_selected(
        &plan(source),
        session,
        Constraints::new(120 * 64, 100 * 64),
        "/",
        0.,
        links,
    )
    .unwrap();
    let id = s.target("chat").unwrap();
    settle(&mut s, id, 60.);
    (s, id)
}

const PINNED: &str = r#"component App:
  state editing = -1
  state rows: number[] = range(200)
  action begin:
    editing = 150
  action prepend:
    rows = [999].concat(rows)
  action finish:
    editing = -1
  action remove:
    rows = rows.filter(n => n != 150)
  view:
    list virtualized=true height=100 width=120 estimated-item-height=20 keep-mounted=[some(editing), some(editing), some(500), rows.at(501)] testId="chat":
      for i in rows key=i:
        view height=20 testId=`row-${i}`
"#;

#[test]
fn sparse_pins_track_identity_across_insertions() {
    let (mut s, id) = pinned(PINNED, 1);
    let count = |s: &Session| s.list(id).unwrap().mounted_row_indices().count();
    let ordinary = count(&s);
    assert!(ordinary < 30 && s.target("row-150").is_none());
    s.action(ActionsId(0), &[]).unwrap();
    let row = s.target("row-150").unwrap();
    assert_eq!(count(&s), ordinary + 1);
    let (mut other, _) = pinned(PINNED, 2);
    assert!(other.target("row-150").is_none());
    other.action(ActionsId(0), &[]).unwrap();
    let second = other.target("row-150").unwrap();
    s.action(ActionsId(1), &[]).unwrap();
    assert_eq!(s.target("row-150"), Some(row));
    assert!(count(&s) < 30);
    settle(&mut s, id, 3000.);
    assert_eq!(s.target("row-150"), Some(row));
    settle(&mut s, id, 0.);
    assert_eq!(s.target("row-150"), Some(row));
    s.action(ActionsId(2), &[]).unwrap();
    assert!(s.target("row-150").is_none());
    assert_eq!(other.target("row-150"), Some(second));
    other.action(ActionsId(3), &[]).unwrap();
    assert!(other.target("row-150").is_none());
    assert!(other.target("row-151").is_none());
}

#[test]
fn sparse_pins_limit_is_atomic() {
    let source = PINNED.replace(
        "[some(editing), some(editing), some(500), rows.at(501)]",
        "range(editing + 65)",
    );
    let (mut s, id) = pinned(&source, 1);
    let mounted = |s: &Session| {
        s.list(id)
            .unwrap()
            .mounted_row_indices()
            .collect::<Vec<_>>()
    };
    assert_eq!(mounted(&s), (0..64).collect::<Vec<_>>());
    let error = s.action(ActionsId(0), &[]).unwrap_err();
    assert!(format!("{error:?}").contains("64 keys"), "{error:?}");
    assert_eq!(mounted(&s), (0..64).collect::<Vec<_>>());
}

#[test]
fn sparse_pins_admission_names_the_unsupported_policy() {
    let app = plan(PINNED);
    let display = crate::Links {
        native: Some(
            &const { crate::native_tables::NativeTables::DYNAMIC.with_windows_display(false) },
        ),
        ..crate::tests::DYNAMIC
    };
    for (links, host, keeps) in [
        (crate::tests::DYNAMIC, Host::AppKit, true),
        (crate::tests::DYNAMIC, Host::UIKit, true),
        (crate::tests::DYNAMIC, Host::Gtk, true),
        (display, Host::Portable, true),
        (crate::tests::DYNAMIC, Host::Portable, false),
        (crate::tests::DYNAMIC, Host::AndroidCanvas, false),
        (crate::tests::DYNAMIC, Host::AndroidHybrid, true),
    ] {
        let gaps = links.admit_on(host, &app, |_, _| {}).unwrap().missing;
        if keeps {
            assert!(gaps.is_empty(), "{gaps:?}");
        } else {
            assert_eq!(gaps.get("list.keep-mounted"), Some(&1), "{gaps:?}");
        }
    }
}

#[test]
fn sparse_pins_scroll_reports() {
    let scroll = |key: Option<usize>| {
        let source = match key {
            Some(key) => PINNED.replace("editing = -1", &format!("editing = {key}")),
            None => PINNED.replace(
                " keep-mounted=[some(editing), some(editing), some(500), rows.at(501)]",
                "",
            ),
        };
        let (mut s, id) = pinned(&source, 1);
        let mut reports = Vec::new();
        for step in 1..=200 {
            let at = 60. + f64::from(step) * 5.;
            if !s
                .window_quiet_interval(id)
                .is_some_and(|(lo, hi)| lo <= at && at <= hi)
            {
                settle(&mut s, id, at);
                let list = s.list(id).unwrap();
                reports.push((step, list.contiguous_rows(), list.lead_mult));
            }
        }
        if let Some(key) = key {
            assert!(s.target(&format!("row-{key}")).is_some());
        }
        reports
    };
    let normal = scroll(None);
    assert!((1..100).contains(&normal.len()));
    for key in [150, 0] {
        let pinned = scroll(Some(key));
        assert_eq!(pinned.len(), normal.len());
        assert_eq!(pinned, normal);
    }
}

#[test]
fn sparse_pins_skip_measured_zero() {
    let (mut s, id) = pinned(
        &PINNED.replace("view height=20", "view height=(i == 150 ? 0 : 20)"),
        1,
    );
    s.action(ActionsId(0), &[]).unwrap();
    settle(&mut s, id, 60.);
    assert_eq!(s.list(id).unwrap().index.borrow().height(150), Some(0.));
    assert!(s.target("row-150").is_none());
}

#[test]
fn sparse_pins_count_distinct_keys() {
    let mut entries = vec!["some(150)"; 65];
    entries.push("rows.at(500)");
    let (s, _) = pinned(
        &PINNED.replace(
            "some(editing), some(editing), some(500), rows.at(501)",
            &entries.join(", "),
        ),
        1,
    );
    assert!(s.target("row-150").is_some());
}

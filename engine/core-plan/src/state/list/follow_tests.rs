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
        assert!(list.options.follow_reader.is_none());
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
            .follow_reader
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
    let reader = |id| {
        s.list(id)
            .unwrap()
            .options
            .follow_reader
            .as_deref()
            .unwrap()
    };
    assert!(Rc::ptr_eq(&reader(a).body, &reader(b).body));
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
        ("keep-mounted=[2]", "list.window-policy"),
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
fn selection_keeps_only_current_keys_even_when_neither_row_is_mounted() {
    let source = r#"component Cards:
  state selected: string[]? = none
  state cards = range(100).map(i => i == 0 ? "A" : i == 2 ? "C" : `item-${i}`)
  state opened = ""
  state batch = ""
  derive keys = match selected { case some(ids) => ids.join(","), case none => "off" }
  action choose:
    selected = some([])
  action finish:
    selected = none
  action open(id: string):
    opened = id
  action update:
    cards = ["new"].concat(cards.filter(id => id != "C"))
  action apply:
    batch = keys
  action reorder:
    cards = ["C", "A"].concat(cards.filter(id => id != "C" && id != "A"))
  action prepend:
    cards = ["head"].concat(cards)
  view:
    list virtualized=true bind=selected height=100 estimated-item-height=20 testId="cards":
      for card in cards key=card:
        button card press=open(card) testId=card height=20
"#;
    let mut s = selection_session(source);
    let list = s.target("cards").unwrap();
    let check = |s: &Session, keys| assert_eq!(s.derive(DerivesId(0)), Some(&Value::str(keys)));
    let selected = |s: &Session, key| {
        let row = s.reader().get(s.target(key).unwrap()).unwrap();
        row.properties
            .flag(crate::vocab::PropId::AccessibilitySelected as u16)
            == Some(true)
    };
    select_row(&mut s, "A", 0);
    check(&s, "off");
    assert!(!selected(&s, "A"));
    s.action(ActionsId(0), &[]).unwrap();
    check(&s, "");
    select_row(&mut s, "C", 0);
    select_row(&mut s, "A", 1);
    check(&s, "A,item-1,C");
    select_row(&mut s, "item-1", 8);
    check(&s, "A,C");
    assert!(selected(&s, "A") && selected(&s, "C") && !selected(&s, "item-1"));
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str("A")));
    settle(&mut s, list, 1600.);
    assert!(s.target("A").is_none() && s.target("C").is_none());
    s.action(ActionsId(6), &[]).unwrap();
    check(&s, "A,C");
    s.action(ActionsId(5), &[]).unwrap();
    check(&s, "C,A");
    s.action(ActionsId(3), &[]).unwrap();
    check(&s, "A");
    s.action(ActionsId(4), &[]).unwrap();
    assert_eq!(s.slot(SlotsId(3)), Some(&Value::str("A")));
    settle(&mut s, list, 0.);
    check(&s, "A");
    assert!(selected(&s, "A") && !selected(&s, "new"));
    select_row(&mut s, "A", 8);
    check(&s, "");
    assert!(!selected(&s, "A"));
    s.action(ActionsId(1), &[]).unwrap();
    select_row(&mut s, "new", 0);
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str("new")));
    check(&s, "off");
}

#[test]
fn selection_normalizes_initial_keys_and_leaves_unbound_presses_alone() {
    let source = r#"component App:
  state selected: number[] = [2, 7, 0, 0]
  state picked = -1
  action pick(id: number):
    picked = id
  view:
    list virtualized=true bind=selected height=120:
      for i in [0, 1, 2] key=i:
        button "Open" press=pick(i) testId=`row-${i}` height=40
"#;
    let app = plan(source);
    assert!(!crate::tests::DYNAMIC
        .admit_on(Host::UIKit, &app, |_, _| {})
        .unwrap()
        .missing
        .contains_key("list.bind"));
    for host in [Host::AndroidCanvas, Host::Gtk] {
        let gaps = crate::tests::DYNAMIC
            .admit_on(host, &app, |_, _| {})
            .unwrap()
            .missing;
        assert_eq!(gaps.get("list.bind"), Some(&1));
    }
    for bound in [false, true] {
        let p = if bound {
            app.clone()
        } else {
            plan(&source.replace(" bind=selected", ""))
        };
        assert_eq!(crate::lists::uses_selection(&p), bound);
        let mut s = crate::boot(&p, 1, Constraints::new(120 * 64, 120 * 64)).unwrap();
        let original = s.slot(SlotsId(0)).unwrap().clone();
        s.dispatch_at(s.target("row-1").unwrap(), EventKind::Press, None, None)
            .unwrap();
        if bound {
            assert_eq!(
                original,
                Value::list(vec![Value::Number(0.), Value::Number(2.)])
            );
            assert_eq!(s.slot(SlotsId(1)), Some(&Value::Number(-1.)));
        } else {
            assert_eq!(s.slot(SlotsId(0)), Some(&original));
            assert_eq!(s.slot(SlotsId(1)), Some(&Value::Number(1.)));
        }
    }
}

fn selection_session(source: &str) -> Session {
    crate::boot(&plan(source), 1, Constraints::new(120 * 64, 160 * 64)).unwrap()
}

fn select_row(s: &mut Session, key: &str, flags: u8) {
    s.dispatch_press_at(s.target(key).unwrap(), None, &|_| {
        mouse_record(flags, 0., 0., 1., [0.; 2])
    })
    .unwrap();
}

#[test]
fn selection_when_a_list_appears() {
    let mut s = selection_session(
        r#"component App:
  state selected: number[] = [2, 7, 0, 0]
  state show = false
  action reveal:
    show = true
  view:
    column:
      if show:
        list virtualized=true bind=selected height=120:
          for i in [0, 1, 2] key=i:
            button "Open" testId=`row-${i}` height=40
"#,
    );
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(
        s.slot(SlotsId(0)),
        Some(&Value::list(vec![Value::Number(0.), Value::Number(2.)]))
    );
    let row = s.reader().get(s.target("row-2").unwrap()).unwrap();
    assert_eq!(
        row.properties
            .flag(crate::vocab::PropId::AccessibilitySelected as u16),
        Some(true)
    );
}

#[test]
fn selection_follows_the_new_match_payload_with_or_without_a_root_read() {
    let source = r#"component App:
  state selected: number[] = [0, 2]
  state data: number[]? = some([0, 1, 2])
  state last = 4
  action update:
    data = some([1, 0])
    last = 5
  action replaceTail:
    last = 6
  view:
    column:
      match data:
        case some(items):
          list virtualized=true bind=selected height=120:
            for i in items key=i:
              button "Open" testId=`row-${i}` height=40
        case none:
          text "Empty"
"#;

    for items in ["items", "items.concat([last])"] {
        let mut s = selection_session(&source.replace("in items key", &format!("in {items} key")));
        s.action(ActionsId(0), &[]).unwrap();
        assert_eq!(
            s.slot(SlotsId(0)),
            Some(&Value::list(vec![Value::Number(0.)]))
        );
        assert!(s.target("row-2").is_none());
        if items != "items" {
            s.action(ActionsId(1), &[]).unwrap();
            assert!(s.target("row-6").is_some());
        }
    }
}

const LETTERS: &str = r#"component App:
  state selected: string[2] = []
  state cards = ["A", "B", "C", "D"]
  action remove:
    cards = ["A", "B", "D"]
  action undo:
    cards = ["A", "B", "C", "D"]
  view:
    list virtualized=true bind=selected height=160:
      for card in cards key=card:
        button card testId=card height=40
"#;

#[test]
fn selection_rejects_an_oversized_gesture_without_moving_the_anchor() {
    for init in ["string[2] = []", "string[2]? = some([])"] {
        let mut s = selection_session(&LETTERS.replace("string[2] = []", init));
        select_row(&mut s, "A", 0);
        let before = s.slot(SlotsId(0)).unwrap().clone();
        select_row(&mut s, "D", 1);
        assert_eq!(s.slot(SlotsId(0)), Some(&before));
        select_row(&mut s, "B", 1);
        let pair = Value::list(vec![Value::str("A"), Value::str("B")]);
        let expected = if init.contains('?') {
            Value::some(pair)
        } else {
            pair
        };
        assert_eq!(s.slot(SlotsId(0)), Some(&expected));
        select_row(&mut s, "C", 8);
        assert_eq!(s.slot(SlotsId(0)), Some(&expected));
    }
}

#[test]
fn selection_forgets_a_deleted_anchor() {
    let mut s = selection_session(LETTERS);
    select_row(&mut s, "A", 0);
    select_row(&mut s, "C", 8);
    s.action(ActionsId(0), &[]).unwrap();
    s.action(ActionsId(1), &[]).unwrap();
    select_row(&mut s, "D", 1);
    assert_eq!(
        s.slot(SlotsId(0)),
        Some(&Value::list(vec![Value::str("D")]))
    );
}

#[test]
fn selection_follows_the_settled_derive_order() {
    let expression = "(selected.length == 2 ? [2, 1, 0] : [0, 1, 2])";
    for (derive, subject) in [
        (format!("  derive rows = {expression}"), "rows"),
        (String::new(), expression),
    ] {
        let mut s = selection_session(&format!(
            r#"component App:
  state selected: number[] = []
{derive}
  action restore:
    selected = [2, 0, 7]
  view:
    list virtualized=true bind=selected height=120:
      for i in {subject} key=i:
        button "Open" testId=`row-${{i}}` height=40
"#
        ));
        s.action(ActionsId(0), &[]).unwrap();
        for id in ["row-0", "row-2"] {
            let row = s.reader().get(s.target(id).unwrap()).unwrap();
            assert_eq!(
                row.properties
                    .flag(crate::vocab::PropId::AccessibilitySelected as u16),
                Some(true),
                "{id}"
            );
        }
        assert_eq!(
            s.slot(SlotsId(0)),
            Some(&Value::list(vec![Value::Number(2.), Value::Number(0.)]))
        );
    }
}

#[test]
fn selection_normalizes_before_the_first_resource_call() {
    struct Restored;
    impl crate::RootSettings for Restored {
        fn load(&self, _: &Plan, _: SlotsId) -> Option<Value> {
            Some(Value::list([2., 7., 0., 0.].map(Value::Number).to_vec()))
        }
        fn save(&self, _: &Plan, _: SlotsId, value: &Value) {
            assert_eq!(
                value,
                &Value::list(vec![Value::Number(0.), Value::Number(2.)])
            );
        }
    }
    let p = plan(
        r#"type Result = { count: number }
component App:
  state selected: number[] = [] persist
  resource summary = read(selected) as shape Result
  view:
    column:
      text summary.count
      list virtualized=true bind=selected height=120:
        for i in [0, 1, 2] key=i:
          button "Open" height=40
"#,
    );
    let mut admitted = Admitted::<true, { u32::MAX }>::new(&p, crate::tests::DYNAMIC).unwrap();
    admitted.set_root_settings(std::sync::Arc::new(Restored));
    let mut s = admitted
        .boot(1, Constraints::new(120 * 64, 160 * 64), "/", 0.)
        .unwrap();
    let calls = s.take_calls();
    let args: Vec<_> = calls
        .iter()
        .map(|c| Value::from_bytes(&c.call.args).unwrap())
        .collect();
    let selected = Value::list(vec![Value::Number(0.), Value::Number(2.)]);
    assert_eq!(s.slot(SlotsId(0)), Some(&selected));
    assert_eq!(args, [Value::list(vec![selected])]);
}

#[test]
fn selection_tracks_a_clock_only_change() {
    let mut s = selection_session(
        r#"component App:
  state selected: number[] = [2]
  view:
    list virtualized=true bind=selected height=120:
      for i in (performanceNow() < 100 ? [0, 1, 2] : [0, 1]) key=i:
        button "Open" testId=`row-${i}` height=40
"#,
    );
    assert!(s.target("row-2").is_some());
    s.advance(101.).unwrap();
    s.settle_intents(ActionIntents::default()).unwrap();
    assert!(s.target("row-2").is_none());
    assert_eq!(s.slot(SlotsId(0)), Some(&Value::list(vec![])));
}

#[test]
fn selection_refuses_a_cycle_without_publishing_it() {
    let mut s = selection_session(
        r#"component App:
  state selected: number[] = []
  derive rows = selected.at(0) == some(0) ? [1, 0] : [0, 1]
  action restore:
    selected = [0, 1]
  view:
    list virtualized=true bind=selected height=120:
      for i in rows key=i:
        button "Open" height=40
"#,
    );
    assert!(s.action(ActionsId(0), &[]).is_err());
    assert_eq!(s.slot(SlotsId(0)), Some(&Value::list(vec![])));
}

#[test]
fn selection_drag_sets_membership_without_opening_the_row() {
    let mut s = selection_session(
        r#"component Cards:
  state selected: number[2]? = none
  state opened = -1
  action open(id: number):
    opened = id
  view:
    list virtualized=true bind=selected height=150:
      for i in range(3) key=i:
        button `Card ${i}` press=open(i) height=40 testId=`row-${i}`
"#,
    );
    for (id, on, expected) in [
        (2, true, &[2.][..]),
        (0, true, &[0., 2.]),
        (0, true, &[0., 2.]),
        (1, true, &[0., 2.]),
        (0, false, &[2.]),
        (0, false, &[2.]),
        (2, false, &[]),
    ] {
        let row = s.target(&format!("row-{id}")).unwrap();
        s.set_row_selected(row, on, None).unwrap().unwrap();
        assert_eq!(
            s.slot(SlotsId(0)),
            Some(&Value::some(Value::list(
                expected.iter().copied().map(Value::Number).collect()
            )))
        );
        assert_eq!(s.slot(SlotsId(1)), Some(&Value::Number(-1.)));
    }
}

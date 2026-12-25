//! Selection in a list whose rows stay unmounted outside its window.
use super::*;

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

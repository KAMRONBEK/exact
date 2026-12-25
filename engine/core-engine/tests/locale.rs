//! The same baked catalogs can serve two independently settled sessions.
use exact_core::layout_seam::Constraints;
use exact_core_plan::{host_facts::HostFacts, Session, StyleColumn};
use exact_plan::{ActionsId, DerivesId, Plan, Value};

fn compiled(tables: &[(&str, &str)], source: &str) -> Plan {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("strings")).unwrap();
    for (tag, table) in tables {
        std::fs::write(dir.path().join(format!("strings/{tag}.json")), table).unwrap();
    }
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap()
}

fn plan(place: bool) -> Plan {
    let tables = [
        ("en", r#"{"title":"Count {count}","extra":"Base"}"#),
        ("de", r#"{"title":"Anzahl {$count}"}"#),
        ("ar", r#"{"title":"العدد {count}"}"#),
    ];
    let source = r#"
component App:
  state initial = t("title", count=3)
  state divisor = 1
  derive label = t("title", count=3)
  derive fallback = t("extra")
  derive day = formatDate(0, 0, "medium")
  derive clock = formatTime(46800000, 0, "short")
  derive quotient = 1 / divisor
  action english:
    setLocale("en-US")
  action arabic:
    setLocale("ar")
  action restore:
    setLocale("")
  action choose(tag: string):
    setLocale(tag)
  action refuse:
    setLocale("ar")
    divisor = 0
  view:
    column:
      text initial
      text quotient.toString()
      text label testId="title"
      text fallback
      text day
      text clock
      button "English" press=english
      button "Arabic" press=arabic
      button "System" press=restore
"#;
    let source = if place {
        source.replace("component App:", "type Place = { locale: string, formatLocale: string, resolvedLocale: string }\ncomponent App:\n  resource place = exactTime() as shape Place")
            .replace("      text initial", "      text place.resolvedLocale\n      text initial")
    } else {
        source.into()
    };
    compiled(&tables, &source)
}

fn open(p: &Plan, id: u64, requested: &str, format: &str) -> Session {
    let facts = HostFacts {
        locale: requested.into(),
        resolved_locale: requested.into(),
        format_locale: format.into(),
        ..Default::default()
    };
    exact_core_link::boot_at_with_facts(
        p,
        id,
        Constraints::new(400 * 64, 700 * 64),
        "/",
        0.,
        StyleColumn::Web,
        Some(facts),
    )
    .unwrap()
}

fn present(session: &mut Session) {
    let revision = session.take_revision().expect("a visible change");
    session.acknowledge(revision.epoch).unwrap();
}

fn check(s: &Session, locale: &str, format: &str, label: &str, day: &str, time: &str) {
    assert_eq!(s.slot_by_name("#locale"), Some(&Value::str(locale)));
    assert_eq!(s.slot_by_name("#format"), Some(&Value::str(format)));
    for (i, text) in [label, "Base", day, time].into_iter().enumerate() {
        assert_eq!(s.derive(DerivesId(i as u32)), Some(&Value::str(text)));
    }
    assert!(s.commands().is_empty());
}

#[test]
fn locale_and_format_settle_together_and_restore_the_device_per_session() {
    let p = plan(false);
    let mut first = open(&p, 1, "DE-at", "de-AT-u-hc-h23");
    let mut second = open(&p, 2, "zz", "");
    present(&mut first);
    present(&mut second);
    check(&first, "de", "de h23", "Anzahl 3", "01.01.1970", "13:00");
    check(&second, "en", "en", "Count 3", "Jan 1, 1970", "1:00 PM");
    assert_eq!(
        first.locale(),
        Some(("de", exact_core_plan::Direction::Ltr))
    );
    assert_eq!(first.slot_by_name("initial"), Some(&Value::str("Anzahl 3")));
    assert!(!first
        .update_host_facts(HostFacts {
            locale: "de-CH".into(),
            format_locale: "de-CH-u-hc-h23".into(),
            ..Default::default()
        })
        .unwrap());
    first.action(ActionsId(0), &[]).unwrap();
    present(&mut first);
    check(&first, "en", "en h23", "Count 3", "Jan 1, 1970", "13:00");
    first.action(ActionsId(0), &[]).unwrap();
    assert!(first.take_revision().is_none());
    first.action(ActionsId(1), &[]).unwrap();
    present(&mut first);
    assert_eq!(
        first.locale(),
        Some(("ar", exact_core_plan::Direction::Rtl))
    );
    assert_eq!(first.slot_by_name("initial"), Some(&Value::str("Anzahl 3")));
    assert_eq!(first.derive(DerivesId(0)), Some(&Value::str("العدد 3")));
    first.action(ActionsId(2), &[]).unwrap();
    present(&mut first);
    check(&first, "de", "de h23", "Anzahl 3", "01.01.1970", "13:00");
    assert!(second.take_revision().is_none());
    check(&second, "en", "en", "Count 3", "Jan 1, 1970", "1:00 PM");
}

#[test]
fn resolved_place_rolls_back_with_the_turn_and_follows_device_changes() {
    let p = plan(true);
    let mut session = open(&p, 3, "de-DE", "de-DE");
    let place = |s: &Session, language: &str, format: &str, table: &str| {
        let Some(Value::Record(fields)) = s.resource_by_name("place") else {
            panic!("missing exactTime result");
        };
        assert_eq!(
            &fields[..],
            [Value::str(language), Value::str(format), Value::str(table)]
        );
        assert_eq!(s.host_facts().unwrap().resolved_locale, table);
    };
    present(&mut session);
    place(&session, "de-DE", "de-DE", "de");
    for bad in ["de--AT", "-en", "ar_", "fr-", "ä", &"a".repeat(65)] {
        assert!(
            session.action(ActionsId(3), &[Value::str(bad)]).is_err(),
            "{bad}"
        );
    }
    assert!(session.action(ActionsId(4), &[]).is_err());
    assert!(session.take_revision().is_none());
    place(&session, "de-DE", "de-DE", "de");
    check(&session, "de", "de", "Anzahl 3", "01.01.1970", "13:00");
    session
        .action(ActionsId(3), &[Value::str("EN-gb")])
        .unwrap();
    present(&mut session);
    place(&session, "de-DE", "de-DE", "en");
    let mut facts = session.host_facts().unwrap().clone();
    facts.locale = "fr-CA".into();
    facts.preferred_languages = vec!["fr-CA".into(), "ar-EG".into()];
    facts.format_locale = "de-DE-u-hc-h23".into();
    session.update_host_facts(facts).unwrap();
    present(&mut session);
    check(&session, "en", "en h23", "Count 3", "Jan 1, 1970", "13:00");
    session.action(ActionsId(2), &[]).unwrap();
    present(&mut session);
    place(&session, "fr-CA", "de-DE-u-hc-h23", "ar");
    let mut facts = session.host_facts().unwrap().clone();
    facts.locale = "en-GB".into();
    facts.preferred_languages.clear();
    session.update_host_facts(facts).unwrap();
    present(&mut session);
    place(&session, "en-GB", "de-DE-u-hc-h23", "en");
}

#[test]
fn a_plural_follows_the_count_in_the_language_of_its_table() {
    let tables = [
        (
            "en",
            r#"{"due":".input {$count :number}\n.match $count\none {{1 card due}}\n* {{{count} cards due}}",
                "left":".input {$n :number} .match $n 0 {{None of {of}}} one {{{n} of {of}}} other {{{n} in {of}}} * {{?}}"}"#,
        ),
        ("ja", r#"{"due":"{count}枚のカード"}"#),
        (
            "ru",
            r#"{"due":".input {$count :number} .match $count one {{{count} one}} few {{{count} few}} * {{{count} *}}"}"#,
        ),
        (
            "hr",
            r#"{"due":".input {$count :number} .match $count one {{{count} one}} other {{{count} other}} * {{{count} *}}"}"#,
        ),
        (
            "ar",
            r#"{"due":".input {$count :number} .match $count zero {{zero}} two {{two}} few {{few}} many {{many}} * {{*}}"}"#,
        ),
    ];
    let source = r#"
component App:
  state due = 2
  derive label = t("due", count=due)
  derive rest = t("left", of="ten", n=due)
  action set(n: number):
    due = n
  view:
    column:
      text label
      text rest
"#;
    let p = compiled(&tables, source);
    let shown = |tag: &str, counts: &[f64]| {
        let mut session = open(&p, 1, tag, tag);
        let show = |session: &Session, row| match session.derive(DerivesId(row)) {
            Some(text) => text.as_str().unwrap().to_owned(),
            None => panic!("no text"),
        };
        let mut texts = vec![show(&session, 0)];
        for &count in counts {
            session
                .action(ActionsId(0), &[Value::Number(count)])
                .unwrap();
            texts.push(show(&session, 0));
        }
        (texts.join("; "), show(&session, 1))
    };
    let (due, left) = shown("en-US", &[1.0, 0.0]);
    assert_eq!(due, "2 cards due; 1 card due; 0 cards due");
    assert_eq!(left, "None of ten");
    assert_eq!(
        shown("en", &[1.5, -1.0]),
        (
            "2 cards due; 1.5 cards due; 1 card due".into(),
            "-1 of ten".into()
        )
    );
    // The base's text keeps the base's plural.
    assert_eq!(
        shown("ja-JP", &[1.0]),
        ("2枚のカード; 1枚のカード".into(), "1 of ten".into())
    );
    let (ru, _) = shown("ru", &[21.0, 11.0, 24.0, 1.5]);
    assert_eq!(ru, "2 few; 21 one; 11 *; 24 few; 1.5 *");
    // Croatian has a form for 2 that the message lacks, so 2 is not `other`.
    let (hr, _) = shown("hr", &[1.1, 5.0, 11.0]);
    assert_eq!(hr, "2 *; 1.1 one; 5 other; 11 other");
    let (ar, _) = shown("ar-EG", &[0.0, 1.0, 105.0, 111.0, 100.0]);
    assert_eq!(ar, "two; zero; *; few; many; *");
}

#[test]
fn a_message_can_choose_by_a_word() {
    let message = r#"{"hi":".match $role admin {{Administrator {name}}} true {{Yes}} 1 {{One}} * {{Member {name}}}"}"#;
    let source = r#"
component App:
  state role = "admin"
  derive word = t("hi", name="Ada", role=role)
  derive flag = t("hi", name="Ada", role=role == "admin")
  derive count = t("hi", name="Ada", role=role.length)
  action set(r: string):
    role = r
  view:
    column:
      text word
      text flag
      text count
"#;
    let p = compiled(&[("en", message)], source);
    let mut session = open(&p, 1, "en", "en");
    let shown = |session: &Session| {
        (0..3)
            .map(|i| {
                session
                    .derive(DerivesId(i))
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&session), ["Administrator Ada", "Yes", "Member Ada"]);
    session.action(ActionsId(0), &[Value::str("x")]).unwrap();
    assert_eq!(shown(&session), ["Member Ada", "Member Ada", "One"]);
}

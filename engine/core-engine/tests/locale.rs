//! The same baked catalogs can serve two independently settled sessions.
use exact_core::layout_seam::Constraints;
use exact_core::scene_delta::{StringProperty, Text};
use exact_core_plan::{host_facts::HostFacts, Session, StyleColumn};
use exact_plan::{ActionsId, DerivesId, EventKind, Plan, Value};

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
fn ordinal_rules_can_use_the_integer_part_of_the_absolute_value() {
    let message = r#"{"rank":".input {$n :number select=ordinal} .match $n one {{one}} two {{two}} few {{few}} many {{many}} * {{other}}"}"#;
    let cases = [
        ("en", "other"),
        ("af", "few"),
        ("az", "one"),
        ("bg", "two"),
        ("blo", "few"),
        ("ka", "many"),
        ("mk", "two"),
    ];
    let source = r#"
component App:
  state place = -2.5
  derive label = t("rank", n=place)
  view:
    text label
"#;
    let plan = compiled(&cases.map(|(tag, _)| (tag, message)), source);
    for (tag, expected) in cases {
        let session = open(&plan, 1, tag, tag);
        let label = session.derive(DerivesId(0)).unwrap();
        assert_eq!(label.as_str(), Some(expected), "{tag}");
    }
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

#[test]
fn the_week_starts_on_the_day_of_the_region_or_of_the_person() {
    let p = contract::compile(
        "component App:\n  resource clock = exactTime()\n  view:\n    text `${clock.firstDayOfWeek}`\n",
    )
    .unwrap();
    // `Intl.Locale.prototype.getWeekInfo().firstDay` in ICU 78.1.
    let mut session = open(&p, 1, "en-US", "");
    let first = |session: &Session| match session.resource_by_name("clock") {
        Some(Value::Record(clock)) => clock.last().and_then(Value::as_number),
        _ => None,
    };
    assert_eq!(first(&session), Some(7.0));
    for (tag, day) in [
        ("en-GB", 1.0),
        ("de-DE", 1.0),
        ("ja-JP", 7.0),
        ("zh-Hant-TW", 7.0),
        ("pt-PT", 7.0),
        ("ar-EG-u-nu-latn", 6.0),
        ("fa", 6.0),
        ("fil", 7.0),
        ("ckb", 6.0),
        ("hsb", 1.0),
        ("dv-MV", 5.0),
        ("es-419", 1.0),
        ("en-US-u-fw-mon", 1.0),
        ("en-GB-u-fw-sun-hc-h12", 7.0),
    ] {
        session
            .update_host_facts(HostFacts {
                locale: "en-US".into(),
                format_locale: tag.into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(first(&session), Some(day), "{tag}");
    }
}

#[test]
fn a_catalog_needs_no_explicit_language_attribute() {
    let tables = [
        ("en", r#"{"title":"Title"}"#),
        ("ar", r#"{"title":"عنوان"}"#),
    ];
    let translated = compiled(&tables, "component App:\n  view:\n    text t(\"title\")\n");
    assert!(exact_core_plan::text_language(&translated));
    contract::check_plan_target(
        &translated,
        "windows",
        None,
        std::path::Path::new("app.contract"),
    )
    .unwrap();
}

#[test]
fn direction_is_that_of_the_layout_and_turns_with_the_table() {
    let source = r#"component App:
  resource clock = exactTime()
  action english:
    setLocale("en")
  action reset:
    setLocale("")
  view:
    column:
      text clock.direction
      text t("title") testId="greeting"
      text "Example" lang="de" direction="ltr" testId="example"
      button "English" press=english
      button "System" press=reset
"#;
    let tables = [
        ("en", r#"{"title":"Title"}"#),
        ("ar", r#"{"title":"عنوان"}"#),
    ];
    let p = compiled(&tables, source);
    // A host links the start at the right for the table alone.
    assert!(exact_core_plan::lists::scrolls_left(&p));
    let mut session = open(&p, 1, "ar-EG", "");
    let read = |session: &Session, name: &str, layout: exact_core_plan::Direction| {
        let Some(Value::Record(clock)) = session.resource_by_name("clock") else {
            panic!("missing clock");
        };
        assert_eq!(clock.last(), Some(&Value::str(name)));
        let (tag, direction) = session.locale().unwrap();
        assert_eq!(direction, layout);
        let scene = session.reader();
        for (id, expected, language) in [
            ("greeting", layout, tag),
            ("example", exact_core_plan::Direction::Ltr, "de"),
        ] {
            let slot = session.target(id).unwrap();
            assert_eq!(
                scene.get(slot).unwrap().layout.unwrap().direction(),
                expected,
                "{id}"
            );
            let bytes = scene.extended(slot).unwrap().typography.language.bytes();
            assert_eq!(
                bytes.split(|b| *b == 0).next().unwrap(),
                language.as_bytes(),
                "{id}"
            );
        }
    };
    read(&session, "rtl", exact_core_plan::Direction::Rtl);
    session.action(ActionsId(0), &[]).unwrap();
    read(&session, "ltr", exact_core_plan::Direction::Ltr);

    session.action(ActionsId(1), &[]).unwrap();
    read(&session, "rtl", exact_core_plan::Direction::Rtl);
    session
        .update_host_facts(HostFacts {
            locale: "en-GB".into(),
            ..Default::default()
        })
        .unwrap();
    read(&session, "ltr", exact_core_plan::Direction::Ltr);

    // Without a table the layout runs from left to right in every language.
    let plain =
        "component App:\n  resource clock = exactTime()\n  view:\n    text clock.direction\n";
    let p = contract::compile(plain).unwrap();
    let session = open(&p, 1, "ar-EG", "");
    let Some(Value::Record(clock)) = session.resource_by_name("clock") else {
        panic!("missing clock");
    };
    assert_eq!(clock.last(), Some(&Value::str("ltr")));
}

#[test]
fn a_cleared_root_direction_follows_the_catalog_again() {
    let tables = [("en", r#"{"hi":"Hello"}"#), ("ar", r#"{"hi":"مرحبا"}"#)];
    let p = compiled(
        &tables,
        r#"component App:
  state override = false
  action flip:
    override = !override
  action english:
    setLocale("en")
  action arabic:
    setLocale("ar")
  action clear:
    override = false
    setLocale("ar")
  view:
    column direction=(override ? "ltr" : none):
      text t("hi") testId="inherited"
      button "Flip" press=flip
      button "Clear" press=clear
      button "English" press=english
      button "Arabic" press=arabic
"#,
    );
    let mut session = open(&p, 1, "ar", "");
    let read = |s: &Session| {
        let slot = s.target("inherited").unwrap();
        s.reader().get(slot).unwrap().layout.unwrap().direction()
    };
    use exact_core_plan::Direction::{Ltr, Rtl};
    assert_eq!(read(&session), Rtl);
    for (action, direction) in [
        (0, Ltr),
        (1, Ltr),
        (2, Ltr),
        (0, Rtl),
        (1, Ltr),
        (0, Ltr),
        (3, Rtl),
    ] {
        session.action(ActionsId(action), &[]).unwrap();
        assert_eq!(read(&session), direction);
    }
}

#[test]
fn a_format_in_a_named_zone_follows_the_format_locale() {
    let p = compiled(
        &[("en", "{}"), ("de", "{}")],
        r#"component App:
  state then = 1772944200000
  state now = 1772955000000
  derive label = formatDay(then, now, "America/New_York", "day-time")
  derive day = formatDate(then, "America/New_York", "full")
  derive clock = formatTime(now, "America/New_York", "2-digit")
  view:
    column:
      text label
      text day
      text clock
"#,
    );
    let session = open(&p, 1, "de-DE", "de-DE");
    for (i, text) in ["Gestern, 23:30", "Samstag, 7. März 2026", "03:30"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(session.derive(DerivesId(i as u32)), Some(&Value::str(text)));
    }
}

fn field_value(s: &Session, id: &str) -> Text {
    let row = s.reader().get(s.target(id).unwrap()).unwrap();
    row.properties.string(StringProperty::Value).unwrap()
}

#[test]
fn decimal_binding_keeps_the_draft_until_commit() {
    let plan = compiled(
        &[("fr", "{}"), ("en", "{}")],
        r#"component App:
  state speed = 1.25
  view:
    input bind=speed inputmode="decimal" aria-label="Playback speed" testId="speed"
"#,
    );
    for (locale, initial, partial, typed, committed, event) in [
        ("fr", "1,25", "1,", "2,50", "2,5", EventKind::Blur),
        ("en", "1.25", "1.", "2.50", "2.5", EventKind::Submit),
    ] {
        let mut session = open(&plan, 1, locale, locale);
        present(&mut session);
        let field = session.target("speed").unwrap();
        let check = |s: &Session, text: &str, number| {
            assert_eq!(field_value(s, "speed"), text);
            assert_eq!(s.slot_by_name("speed"), Some(&Value::Number(number)));
        };
        check(&session, initial, 1.25);
        for (draft, speed) in [(partial, 1.), (typed, 2.5), ("", 2.5), ("3x", 2.5)] {
            session
                .dispatch(field, EventKind::Input, Some(Value::str(draft)))
                .unwrap();
            present(&mut session);
            check(&session, draft, speed);
        }
        session.dispatch(field, event, None).unwrap();
        present(&mut session);
        check(&session, committed, 2.5);
    }
}

#[test]
fn decimal_edits_round_trip() {
    let plan = compiled(
        &[
            ("ar-EG", "{}"),
            ("fa", "{}"),
            ("ccp", "{}"),
            ("fr", "{}"),
            ("en", "{}"),
        ],
        r#"component App:
  state speed = -1.5
  view:
    input type="text" bind=speed inputmode="decimal" aria-label="Speed" testId="speed"
"#,
    );
    for (tag, native, shown) in [
        ("ccp", "𑄸.𑄻", "2.5"),
        ("ar-EG", "٢٫٥", "2٫5"),
        ("fa", "۲٫۵", "2٫5"),
        ("fr", "2,5", "2,5"),
        ("en", "2.5", "2.5"),
    ] {
        let mut s = open(&plan, 1, tag, tag);
        present(&mut s);
        let field = s.target("speed").unwrap();
        for (draft, value) in [
            (native, 2.5),
            ("1,234,5", 2.5),
            ("1,250", 1.25),
            ("1e2", 100.),
            ("3.5", 3.5),
            (shown, 2.5),
        ] {
            s.dispatch(field, EventKind::Input, Some(Value::str(draft)))
                .unwrap();
            assert_eq!(
                s.slot_by_name("speed"),
                Some(&Value::Number(value)),
                "{tag} {draft}"
            );
            s.dispatch(field, EventKind::Blur, None).unwrap();
            if let Some(revision) = s.take_revision() {
                s.acknowledge(revision.epoch).unwrap();
            }
            if value == 2.5 {
                assert_eq!(field_value(&s, "speed"), shown, "{tag}");
            }
        }
    }
}

#[test]
fn decimal_drafts_follow_other_writers() {
    let plan = compiled(
        &[("en", "{}")],
        r#"component App:
  state speed: number = 1 + 0.25
  action reset:
    speed = 1
  view:
    column:
      input bind=speed inputmode="decimal" aria-label="First" testId="first"
      input bind=speed inputmode="decimal" aria-label="Second" testId="second"
"#,
    );
    let mut s = open(&plan, 1, "en", "en");
    present(&mut s);
    let first = s.target("first").unwrap();
    let second = s.target("second").unwrap();
    let check = |s: &Session, a: &str, b: &str| {
        assert_eq!(field_value(s, "first"), a);
        assert_eq!(field_value(s, "second"), b);
    };
    for (field, draft, a, b) in [
        (first, "1,250", "1,250", "1.25"),
        (second, "", "1,250", ""),
        (second, "2,50", "2.5", "2,50"),
    ] {
        s.dispatch(field, EventKind::Input, Some(Value::str(draft)))
            .unwrap();
        present(&mut s);
        check(&s, a, b);
    }
    s.action(ActionsId(0), &[]).unwrap();
    present(&mut s);
    check(&s, "1", "1");
    s.dispatch(first, EventKind::Input, Some(Value::str("abc")))
        .unwrap();
    present(&mut s);
    s.action(ActionsId(0), &[]).unwrap();
    check(&s, "abc", "1");
}

#[test]
fn decimal_writes_keep_the_last_assignment() {
    let plan = compiled(
        &[("en", "{}")],
        r#"component App:
  state speed = 0
  action reset:
    speed = 1
  action twice:
    speed = 1
    speed = 2
  action choose(fast: bool):
    speed = 1
    if fast:
      speed = 3
  action afterReset:
    reset()
    speed = 4
  view:
    input bind=speed inputmode="decimal" aria-label="Speed" testId="speed"
"#,
    );
    let mut s = open(&plan, 1, "en", "en");
    present(&mut s);
    let field = s.target("speed").unwrap();
    for (action, args, speed) in [
        (1, &[][..], 2.),
        (2, &[Value::Bool(false)], 1.),
        (2, &[Value::Bool(true)], 3.),
        (3, &[], 4.),
    ] {
        s.dispatch(field, EventKind::Input, Some(Value::str("bad")))
            .unwrap();
        present(&mut s);
        s.action(ActionsId(action), args).unwrap();
        present(&mut s);
        assert_eq!(s.slot_by_name("speed"), Some(&Value::Number(speed)));
        assert_eq!(field_value(&s, "speed"), speed.to_string().as_str());
    }
}

#[test]
fn decimal_read_after_write_names_only_the_authored_assignment() {
    let err = contract::compile(
        r#"component App:
  state speed = 1
  state copy = 0
  action change:
    speed = 2
    copy = speed
  view:
    input bind=speed inputmode="decimal" aria-label="Speed"
"#,
    )
    .unwrap_err();
    assert_eq!(err.id, "analyze-read-after-assign");
    assert!(!format!("{err:?}").contains("@__"), "{err:?}");
    assert_eq!(err.related[0].span.line, 5);
}

#[test]
fn decimal_commit_preserves_small_and_large_values() {
    let plan = compiled(
        &[("en", "{}"), ("fr", "{}")],
        r#"component App:
  state speed = 1
  view:
    input bind=speed inputmode="decimal" aria-label="Speed" testId="speed"
"#,
    );
    let mut s = open(&plan, 1, "fr", "fr");
    present(&mut s);
    let field = s.target("speed").unwrap();
    for (typed, number, shown) in [
        ("-0", 0., "0"),
        ("0.00000012", 1.2e-7, "0,00000012"),
        ("1000000000000000000000", 1e21, "1000000000000000000000"),
        ("bad", 1e21, "1000000000000000000000"),
    ] {
        s.dispatch(field, EventKind::Input, Some(Value::str(typed)))
            .unwrap();
        present(&mut s);
        s.dispatch(field, EventKind::Blur, None).unwrap();
        if let Some(revision) = s.take_revision() {
            s.acknowledge(revision.epoch).unwrap();
        }
        assert_eq!(s.slot_by_name("speed"), Some(&Value::Number(number)));
        assert_eq!(field_value(&s, "speed"), shown);
    }
}

#[test]
fn decimal_binding_selection() {
    let source = r#"component App:
  state speed = -1.5
  action finish
  view:
    input bind=speed inputmode="decimal" aria-label="Speed" type="text"
"#;
    for event in ["blur", "submit"] {
        let err = contract::compile(&source.replace("type=", &format!("{event}=finish type=")))
            .unwrap_err();
        assert!(
            err.message.contains(&format!("Remove `{event}`")),
            "{err:?}"
        );
    }
    let unsupported = contract::compile(&source.replace(r#""text""#, r#""number""#)).unwrap_err();
    assert!(
        unsupported.message.contains("does not support"),
        "{unsupported:?}"
    );
    contract::compile(&source.replace("decimal", "DeCiMaL")).unwrap();
}

#[test]
fn decimal_loop_needs_row_drafts() {
    let err = contract::compile(
        r#"component App:
  state speed = 1
  state items = [1, 2]
  view:
    column:
      for item, i in items key=i:
        input bind=speed inputmode="decimal" aria-label="Speed"
"#,
    )
    .unwrap_err();
    assert!(err.message.contains("draft"), "{err:?}");
}

#[test]
fn decimal_record_field() {
    let plan = compiled(
        &[("en", "{}")],
        r#"type Settings = { speed: number, title: string }
component App:
  state settings = Settings(speed=1, title="Keep")
  derive speed = settings.speed
  derive title = settings.title
  action rename:
    settings = settings with { title: "New" }
  action update:
    settings = settings with { title: "Changed" }
    settings = settings with { speed: 2 }
  view:
    input bind=settings.speed inputmode="decimal" aria-label="Speed" testId="speed"
"#,
    );
    let mut s = open(&plan, 1, "en", "en");
    present(&mut s);
    s.dispatch(
        s.target("speed").unwrap(),
        EventKind::Input,
        Some(Value::str("2,5")),
    )
    .unwrap();
    assert_eq!(s.derive(DerivesId(0)), Some(&Value::Number(2.5)));
    assert_eq!(s.derive(DerivesId(1)), Some(&Value::str("Keep")));
    s.action(ActionsId(0), &[]).unwrap();
    assert_eq!(s.derive(DerivesId(1)), Some(&Value::str("New")));
    assert_eq!(field_value(&s, "speed"), "2,5");
    s.action(ActionsId(1), &[]).unwrap();
    assert_eq!(s.derive(DerivesId(0)), Some(&Value::Number(2.)));
    assert_eq!(s.derive(DerivesId(1)), Some(&Value::str("Changed")));
    assert_eq!(field_value(&s, "speed"), "2");
}

#[test]
fn decimal_keyboard_keeps_string_binding() {
    let plan = compiled(
        &[("en", "{}")],
        r#"component App:
  state draft = ""
  action finish
  view:
    input bind=draft inputmode="decimal" blur=finish aria-label="Speed" testId="speed"
"#,
    );
    let mut s = open(&plan, 1, "en", "en");
    present(&mut s);
    let field = s.target("speed").unwrap();
    s.dispatch(field, EventKind::Input, Some(Value::str("2,50")))
        .unwrap();
    s.dispatch(field, EventKind::Blur, None).unwrap();
    assert_eq!(s.slot_by_name("draft"), Some(&Value::str("2,50")));
}

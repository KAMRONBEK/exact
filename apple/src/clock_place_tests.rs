use super::*;

#[cfg(target_vendor = "apple")]
#[test]
fn the_format_tag_names_hours_that_the_region_does_not_have() {
    for (device, region, expected) in [
        ("en_US", "en-US", None),
        ("ja_JP", "ja-JP", None),
        ("en_US@hours=h23", "en-US", Some("en-US-u-hc-h23")),
        ("ja_JP@hours=h12", "ja-JP", Some("ja-JP-u-hc-h12")),
    ] {
        assert_eq!(
            hours::forced(hours::locale(device), region).as_deref(),
            expected
        );
    }
}

#[test]
fn mac_locale_requires_both_tags() {
    let good = "en-US-u-hc-h23";
    assert_eq!(
        locale_pair("de-AT", good),
        Some(("de-AT".into(), good.into()))
    );
    for bad in ["de--AT", "bad tag", "12-CA", "", "abcdefghijk"] {
        assert_eq!(locale_pair(bad, good), None);
        assert_eq!(locale_pair("de-AT", bad), None);
    }
}

#[cfg(all(target_vendor = "apple", exact_localized))]
#[test]
fn preferred_languages_survive_an_invalid_locale() {
    let mut facts = exact_core_plan::host_facts::HostFacts::default();
    let languages = cf::languages();
    assert!(!languages.is_empty());
    for identifier in ["", "en_JP"] {
        apply(&mut facts, "UTC", identifier);
        assert_eq!(facts.preferred_languages, languages);
    }
    assert_eq!(facts.locale, "en-JP");
}

#[cfg(unix)]
#[test]
fn formats_use_the_language_and_the_hours_of_the_device() {
    use crate::tests::{presented, Measured};
    use exact_core_plan::host_facts::HostFacts;
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../semantics/corpus/localized-formats/formats.contract");
    let plan = contract::compile_path_source(
        &app,
        r#"component App:
  derive day = `${formatDate("2026-12-24", 0, "weekday-narrow")} ${formatDate("2026-12-24", 0, "weekday")}`
  derive days = formatDateRange("2026-12-24", "2026-12-26", "medium")
  view:
    text `${day} ${formatTime(46800000, 0, "short")} ${days}`
"#,
    )
    .unwrap()
    .encode();
    type Place = fn(&mut HostFacts) -> Result<(f64, f64), &'static str>;
    fn put(
        facts: &mut HostFacts,
        language: &str,
        format: &str,
    ) -> Result<(f64, f64), &'static str> {
        facts.preferred_languages = vec![language.into()];
        facts.format_locale = format.into();
        Ok((0., 0.))
    }
    let places: [(Place, &str); 3] = [
        (
            |facts| put(facts, "de-DE", "de-DE"),
            "D Donnerstag 13:00 24.–26.12.2026",
        ),
        (
            |facts| put(facts, "de-DE", "de-DE-u-hc-h12"),
            "D Donnerstag 01:00 PM 24.–26.12.2026",
        ),
        (
            |facts| put(facts, "fr-FR", "fr-FR"),
            "J jeudi 13:00 24–26 déc. 2026",
        ),
    ];
    for (place, expected) in places {
        let mut session =
            crate::Session::boot::<false>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
        let loaded = session.engine().unwrap();
        loaded.engine.set_wall_clock(place);
        assert!(session.open("/"), "{}", session.error);
        let shown = presented(&mut session);
        assert_eq!(String::from_utf8_lossy(&shown.utf8), expected);
    }
}

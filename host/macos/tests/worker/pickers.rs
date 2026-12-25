use super::*;

#[test]
fn appkit_date_picker_links_with_its_bounds_reader() {
    let config = MacosAppConfig::defaults_for("Calendar");
    let reloadable = exact_macos::select::dynamic_dev_selection(&config.minimum_os);
    let (_, swift) = emit_links(&reloadable);
    assert!(swift.contains("MacTimePicker") && swift.contains("MacDatePicker"));
    let dir = tempfile::tempdir().unwrap();
    for (kind, expected) in [
        ("date", true),
        ("time", true),
        ("range", false),
        ("text", false),
    ] {
        let input = if kind == "time" {
            r#"input type="time" bind=reminder aria-label="Reminder""#.to_owned()
        } else {
            format!(r#"input type="{kind}" aria-label="Entry""#)
        };
        let list = r#"
      list virtualized=true height=200:
        for i in range(40) key=i:
          text "Row""#;
        for suffix in ["", list] {
            let plan = contract::compile(&format!(
                "component App:\n  state reminder = \"\"\n  view:\n    column:\n      {input}{suffix}\n"
            ))
            .unwrap();
            exact_macos::admit_plan(&plan, dir.path(), false).unwrap();
            for release in [true, false] {
                let selected = select_for_plan(&plan, &config, release);
                assert_eq!(selected.archive_plan.date_picker, expected, "{kind}");
                let worker = release && !suffix.is_empty();
                assert_eq!(selected.worker_engine, worker);
                let (header, swift) = emit_links(&selected);
                let symbol = "exact_worker_picker_accepts";
                assert_eq!(header.contains(symbol), worker && expected, "{kind}");
                assert_eq!(swift.contains(symbol), worker && expected, "{kind}");
                assert_eq!(swift.contains("NSDatePicker"), expected, "{kind}");
                assert_eq!(swift.contains("MacTimePicker"), kind == "time", "{kind}");
                assert_eq!(swift.contains("MacDatePicker"), kind == "date", "{kind}");
                if expected {
                    assert!(
                        swift.contains("snapshot.acceptsTarget(nodeId, generation: generation)")
                    );
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_date_picker_round_trips_native_actions_after_reuse() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    std::fs::write(&main, include_str!("../DatePickerHarness.swift")).unwrap();
    let build = |name: &str, picker: &std::path::Path| {
        let bin = dir.path().join(name);
        let built = Command::new("xcrun")
            .args([
                "swiftc",
                "../../apple/scene/PickerValue.swift",
                "swift/MacDatePicker.swift",
            ])
            .args([picker, main.as_path()])
            .arg("-o")
            .arg(&bin)
            .status()
            .unwrap();
        assert!(built.success(), "{name}");
        bin
    };
    let bin = build("picker", "swift/MacTimePicker.swift".as_ref());
    let french = dir.path().join("fr.lproj");
    std::fs::create_dir(&french).unwrap();
    std::fs::create_dir(dir.path().join("en.lproj")).unwrap();
    std::fs::write(
        french.join("Localizable.strings"),
        r#""Cancel" = "Annuler"; "Done" = "Terminé";"#,
    )
    .unwrap();
    let run = |bin: &std::path::Path, zone: &str, language: &str, locale: &str| {
        Command::new(bin)
            .args(["-AppleLanguages", language, "-AppleLocale", locale])
            .env("TZ", zone)
            .output()
            .unwrap()
    };
    for (zone, language, locale) in [
        ("America/Los_Angeles", "(en)", "en_US"),
        ("Pacific/Kiritimati", "(fr)", "fr_FR"),
    ] {
        let out = run(&bin, zone, language, locale);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let source = std::fs::read_to_string("swift/MacTimePicker.swift").unwrap();
    let halves = "[.oneToTwelve, .zeroToEleven].contains(Locale.current.hourCycle)";
    for (name, find, replacement, sent) in [
        ("limits", ">= 86_400", "< 0", "change 3 23:00"),
        ("arrows", " && typed", "", "change 3 00:45"),
        ("typed", " && typed", " && false", "change 3 20:00"),
        ("halves", halves, "false", "change 3 23:00"),
    ] {
        assert_eq!(source.matches(find).count(), 1, "{name}");
        let seeded = dir.path().join("Seeded.swift");
        std::fs::write(&seeded, source.replace(find, replacement)).unwrap();
        let bin = build(name, &seeded);
        let out = run(&bin, "UTC", "(en)", "en_US");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && error.contains(sent),
            "{name}: {error}"
        );
    }
}

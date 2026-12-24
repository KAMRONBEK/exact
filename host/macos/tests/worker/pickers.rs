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
    let bin = dir.path().join("picker");
    std::fs::write(&main, include_str!("../DatePickerHarness.swift")).unwrap();
    assert!(Command::new("xcrun")
        .args([
            "swiftc",
            "../../apple/scene/PickerValue.swift",
            "swift/MacDatePicker.swift",
            "swift/MacTimePicker.swift"
        ])
        .arg(main)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap()
        .success());
    let french = dir.path().join("fr.lproj");
    std::fs::create_dir(&french).unwrap();
    std::fs::create_dir(dir.path().join("en.lproj")).unwrap();
    std::fs::write(
        french.join("Localizable.strings"),
        r#""Cancel" = "Annuler"; "Done" = "Terminé";"#,
    )
    .unwrap();
    for (zone, language) in [
        ("America/Los_Angeles", "(en)"),
        ("Pacific/Kiritimati", "(fr)"),
    ] {
        assert!(Command::new(&bin)
            .args(["-AppleLanguages", language, "-AppleLocale", "en_US"])
            .env("TZ", zone)
            .status()
            .unwrap()
            .success());
    }
}

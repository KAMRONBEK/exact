//! Which formats of times, dates and sizes an app links.
use super::*;

#[test]
fn only_an_app_that_writes_or_shows_times_links_the_chosen_hours() {
    use exact_plan::code_links::FORMAT_HOURS;
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../semantics/corpus/localized-formats/app.contract");
    let clock = "  resource clock = exactTime()\n";
    for (state, text, linked) in [
        ("", r#"formatDate("2026-12-24", 0, "weekday")"#, false),
        ("", r#"formatNumber(1, "decimal")"#, false),
        (clock, "clock.resolvedLocale", false),
        ("", r#"formatTime(0, 0, "short")"#, true),
        ("", r#"formatDay(0, 0, 0, "list")"#, true),
        (clock, "clock.formatLocale", true),
    ] {
        let source = format!("component App:\n{state}  view:\n    text {text}\n");
        // Without tables, only the tag needs the regional settings.
        let plain = contract::compile(&source).unwrap();
        assert_eq!(
            exact_origin_state::time::reads_region(&plain),
            text == "clock.formatLocale",
            "{text}"
        );
        let links = emit_uikit(&plain, false, false, true, false).unwrap();
        assert_eq!(
            links.contains(FORMAT_HOURS),
            text == "clock.formatLocale",
            "{text}"
        );
        let plan = contract::compile_path_source(&app, &source).unwrap();
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(FORMAT_HOURS), linked, "{text}");
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(FORMAT_HOURS).count(), 1, "{text}");
    }
}

#[test]
fn only_an_app_that_reads_the_first_day_of_the_week_has_it() {
    use exact_plan::code_links::{Archive, FIRST_DAY};
    let source =
        "component App:\n  resource clock = exactTime()\n  view:\n    text `${clock.FIELD}`\n";
    for (field, linked) in [("utcOffset", false), ("firstDayOfWeek", true)] {
        let plan = contract::compile(&source.replace("FIELD", field)).unwrap();
        let clock = plan.resources[0].ty;
        assert_eq!(plan.field_index(clock, "firstDayOfWeek").is_some(), linked);
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(FIRST_DAY), linked, "{field}");
        let archive = crate::archive_code(&plan).to_string();
        assert_eq!(Archive::parse(&archive).unwrap().links(FIRST_DAY), linked);
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(FIRST_DAY).count(), 1, "{field}");
    }
}

#[test]
fn only_an_app_that_chooses_its_language_links_the_choice() {
    use exact_plan::code_links::{Archive, LOCALE_CHOICE};
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../semantics/corpus/localized/texts.contract");
    let source = "component App:\n  state n = 0\n  action go:\n    STEP\n  view:\n    button t(\"plain\") press=go\n";
    for (step, linked) in [("n = 1", false), ("setLocale(\"fr\")", true)] {
        let plan = contract::compile_path_source(&app, &source.replace("STEP", step)).unwrap();
        assert_eq!(plan.root_settings_required(), linked, "{step}");
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(LOCALE_CHOICE), linked, "{step}");
        let archive = crate::archive_code(&plan).to_string();
        assert_eq!(
            Archive::parse(&archive).unwrap().links(LOCALE_CHOICE),
            linked
        );
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(LOCALE_CHOICE).count(), 1, "{step}");
    }
}

#[test]
fn an_app_that_takes_updates_can_start_to_read_its_visits() {
    use exact_plan::code_links::{VISIT_STATUS, VISIT_VISIBLE};
    let plan = contract::compile("component App:\n  view:\n    text \"Plain\"\n").unwrap();
    let plain = emit_uikit(&plan, false, false, true, false).unwrap();
    let mut updated = plain.clone();
    enable_plan_updates(&mut updated);
    for marker in [VISIT_VISIBLE, VISIT_STATUS] {
        assert!(!plain.contains(marker));
        assert_eq!(updated.matches(marker).count(), 1);
    }
}

#[test]
fn only_an_app_that_prints_a_whole_date_with_its_weekday_links_that_form() {
    use exact_plan::code_links::{Archive, DATE_STYLES, FULL_DATES};
    for (style, names, full) in [
        ("medium", false, false),
        ("weekday-short", true, false),
        ("full", true, true),
    ] {
        let source = format!(
            "component App:\n  view:\n    text formatDate(\"2026-12-24\", 0, \"{style}\")\n"
        );
        let plan = contract::compile(&source).unwrap();
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(DATE_STYLES), names, "{style}");
        assert_eq!(links.contains(FULL_DATES), full, "{style}");
        let archive = crate::archive_code(&plan).to_string();
        assert_eq!(Archive::parse(&archive).unwrap().links(FULL_DATES), full);
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(FULL_DATES).count(), 1, "{style}");
    }
}

#[test]
fn only_an_app_that_prints_a_file_size_links_its_units() {
    use exact_plan::code_links::{Archive, FILE_SIZES};
    for (call, used) in [
        ("formatNumber(1500000, \"decimal\")", false),
        ("formatNumber(1500000, \"currency\", \"USD\")", false),
        (
            "[\"file\", \"\", formatNumber(1, \"percent\")].join(\"\")",
            false,
        ),
        ("formatNumber(1500000, \"file\")", true),
    ] {
        let source = format!("component App:\n  view:\n    text {call}\n");
        let plan = contract::compile(&source).unwrap();
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(FILE_SIZES), used, "{call}");
        let archive = crate::archive_code(&plan).to_string();
        assert_eq!(Archive::parse(&archive).unwrap().links(FILE_SIZES), used);
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(FILE_SIZES).count(), 1, "{call}");
    }
}

#[test]
fn an_app_links_file_sizes_and_times_in_either_order() {
    use exact_plan::code_links::{FILE_SIZES, FORMAT_HOURS};
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../semantics/corpus/localized-formats/app.contract");
    let size = "    text formatNumber(1500000, \"file\")\n";
    let time = "    text formatTime(0, 0, \"short\")\n";
    for lines in [[size, time], [time, size]] {
        let source = format!(
            "component App:\n  view:\n    column:\n  {}  {}",
            lines[0], lines[1]
        );
        let plan = contract::compile_path_source(&app, &source).unwrap();
        let links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert!(links.contains(FILE_SIZES), "{source}");
        assert!(links.contains(FORMAT_HOURS), "{source}");
        assert!(crate::archive_code(&plan).file_sizes, "{source}");
        assert!(crate::plan_uses_format_hours(&plan), "{source}");
    }
}

#[test]
fn only_a_plan_that_shares_shapes_or_can_be_replaced_links_their_reader() {
    use exact_plan::code_links::{header, Archive, CODE_SHAPES};
    // 40 long bodies of one shape, or 40 of 40 shapes. Both have over 64 KiB of code.
    let app = |alike: bool| {
        let actions: String = (0..40)
            .map(|i| {
                let arms = (0..if alike { 90 } else { 50 + i })
                    .map(|arm| format!("(n > {arm} ? n + {i} : {arm})"));
                let sum = arms.collect::<Vec<_>>().join(" + ");
                format!("  action a{i}:\n    n = {sum}\n")
            })
            .collect();
        let source =
            format!("component App:\n  state n = 1\n{actions}  view:\n    text `${{n}}`\n");
        let mut plan = contract::compile(&source).unwrap();
        plan.share_code_shapes();
        plan
    };
    for alike in [false, true] {
        let plan = app(alike);
        assert!(plan.code_len() > 64 * 1024 && plan.shares_code_shapes() == alike);
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert!(links.starts_with(header(true)));
        assert_eq!(links.contains(CODE_SHAPES), alike);
        let archive = crate::archive_code(&plan).to_string();
        assert_eq!(Archive::parse(&archive).unwrap().links(CODE_SHAPES), alike);
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(CODE_SHAPES).count(), 1);
        let edited = emit_uikit_development(&plan, false, false, true, false).unwrap();
        assert_eq!(edited.matches(CODE_SHAPES).count(), 1);
    }
}

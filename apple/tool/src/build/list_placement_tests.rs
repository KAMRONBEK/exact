fn source(list: &str) -> String {
    format!(
        "component App\n  view\n    list virtualized=true listStyle=\"none\" height=200 {list}\n      for i in range(40) key=i\n        row height=40\n          text `Row ${{i}}`\n"
    )
}

fn plan(list: &str) -> exact_plan::Plan {
    contract::compile(&source(list)).unwrap()
}

fn list_app() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"com.example.list","name":"List"}}"#,
    )
    .unwrap();
    dir
}

#[test]
fn windowed_lists_link_the_native_consumer_for_anchor_and_end_placement() {
    let eager = source("").replace("virtualized=true", "virtualized=false");
    let hello = include_str!("../../../../apps/hello/app.contract");
    for (plan, places) in [
        (plan(""), true),
        (plan("scrollFollowEnd=true"), true),
        (plan("scroll-start=\"end\""), true),
        (contract::compile(&eager).unwrap(), false),
        (contract::compile(hello).unwrap(), false),
    ] {
        let mut sources = Vec::new();
        let selected = super::select(&plan, true, false, &mut sources).unwrap();
        assert_eq!(selected, places);
        assert_eq!(
            super::super::swift_hooks::owner_policy(&plan).scroll_completion,
            places
        );
        assert_eq!(
            sources
                .iter()
                .any(|s| s.ends_with("apple/list-placement/ListPlacement.swift")),
            places
        );
        assert_eq!(
            sources
                .iter()
                .any(|s| s.ends_with("apple/list-placement/AppliedPlacement.swift")),
            places
        );
        assert_eq!(crate::selection::native_hints(&plan), places);
    }
}

#[test]
fn an_image_list_opens_at_the_end_with_its_own_publisher() {
    let source = include_str!("../../../images/tests/scroll/placement.contract");
    let plan = contract::compile(source).unwrap();
    let dir = list_app();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    crate::admit_ios_plan(&plan, dir.path(), false).unwrap();
    let companion = crate::selection::native(&plan, "Image");
    let reports = crate::selection::reports(&plan);
    let native = crate::selection::native_hints(&plan);
    assert!(companion && reports && native);
    let inputs = super::CapturedInputs::for_plan(&plan, false, reports, companion, false);
    let mut sources = Vec::new();
    assert!(super::select(&plan, inputs.is_some(), false, &mut sources).unwrap());
    assert!(sources[0].ends_with("apple/list-placement/ListPlacement.swift"));
    let (header, swift) = super::scene_headers(false, false, native, true, companion, false);
    assert!(header.contains("ExactSceneScrollPlacement"));
    assert!(swift.contains("case `scrollplacement`"));
    let (mut header, mut swift) = super::images::image_api(false, false).unwrap();
    let publisher = super::CapturedInputs::publisher(companion);
    super::emit(publisher, inputs.unwrap().prefix(), &mut header, &mut swift);
    assert!(header.contains("bool exact_images_clock_shown_placed("));
    assert!(swift.contains("let exact_snapshot_row = exact_images_snapshot_row\n"));
    assert!(
        header.contains("bool exact_clock_shown_list_coast(void *, uint32_t, double *, double *);")
    );
    assert!(header.contains("bool exact_clock_shown_windowed_list(void *, uint32_t);"));
    assert!(swift.contains("let exact_session_windowed_list = exact_clock_shown_windowed_list"));
    assert!(swift.contains("let exact_session_list_coast = exact_clock_shown_list_coast"));
    assert!(swift.contains("let exact_session_placed = exact_images_clock_shown_placed\n"));
    assert!(swift.contains("let exact_session_place_lists = exact_clock_shown_place_lists\n"));
}

#[test]
fn an_app_with_a_canvas_or_a_collection_places_its_lists() {
    let dir = list_app();
    for list in ["", "scrollFollowEnd=true", "scroll-start=\"end\""] {
        let plan = plan(list);
        let mut sources = Vec::new();
        assert!(super::select(&plan, false, false, &mut sources).unwrap());
        assert_eq!(sources.len(), 2);
        std::fs::write(dir.path().join("app.contract"), source(list)).unwrap();
        crate::admit_ios_plan(&plan, dir.path(), true).unwrap();
        super::super::resident::Resident::preflight("list", dir.path()).unwrap();
    }
    for prefix in [
        "exact_session_",
        "exact_origin_view_",
        "exact_account_view_",
    ] {
        let (mut header, mut swift) = (String::new(), String::new());
        super::emit(prefix, prefix, &mut header, &mut swift);
        for call in ["placed", "place_lists", "windowed_list", "list_coast"] {
            assert!(header.contains(&format!(" {prefix}{call}(")), "{call}");
            // The session of a Canvas app has the names that Swift calls.
            let alias = swift.contains(&format!("exact_session_{call} = {prefix}{call}\n"));
            assert_eq!(alias, prefix != "exact_session_", "{prefix}{call}");
        }
    }
}

#[test]
fn a_prebuilt_host_places_the_lists_of_the_apps_it_will_run() {
    let host = include_str!("../../../development/app.contract");
    let host = contract::compile(host).unwrap();
    assert!(!exact_core_plan::lists::places(&host));
    let mut sources = Vec::new();
    assert!(super::select(&host, true, true, &mut sources).unwrap());
    let names: Vec<_> = sources.iter().map(|s| s.file_name().unwrap()).collect();
    assert_eq!(names, ["ListPlacement.swift", "AppliedPlacement.swift"]);
}

#[test]
fn an_app_with_a_collection_refuses_only_a_strip() {
    let app = list_app();
    let plan = contract::compile(
        r#"component App
  view
    list virtualized=true display="flex" height=96 estimated-item-width=96
      for i in range(2000) key=i
        text `${i}` width=96
"#,
    )
    .unwrap();
    let errors = crate::admit_ios_plan(&plan, app.path(), true).unwrap_err();
    let keys: Vec<_> = errors.iter().filter_map(|e| e.key.as_deref()).collect();
    assert_eq!(keys, ["list.window-axis"]);
    let build = super::select(&plan, false, false, &mut Vec::new()).unwrap_err();
    assert!(build.to_string().contains("list.window-axis"), "{build}");
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_late_gesture_callbacks_cannot_move_a_recycled_list() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("main.swift");
    let harness = include_str!("../../tests/list/Placement.swift");
    let hooks = super::HOOKS
        .lines()
        .filter(|line| line.contains("Hook("))
        .collect::<Vec<_>>()
        .join("\n");
    let progress = include_str!("../../../list-placement/AppliedPlacement.swift");
    let host =
        include_str!("../../../list-placement/ListPlacement.swift").replace("import UIKit", "");
    std::fs::write(&script, format!("{harness}\n{hooks}\n{progress}\n{host}")).unwrap();
    let mut args = crate::strings(&["swift", "-swift-version", "6", "-warnings-as-errors"]);
    args.push(script.display().to_string());
    crate::run("xcrun", &args).unwrap();
}

#[test]
fn the_hooks_call_the_captured_entries() {
    let (mut header, mut swift) = (String::new(), String::new());
    let prefix = super::CapturedInputs::CLOCK_SHOWN.prefix();
    super::emit(prefix, prefix, &mut header, &mut swift);
    assert!(header.contains("bool exact_clock_shown_placed(void *, uint64_t, uint32_t, const ExactSceneTarget *, uint32_t, uint32_t, uint32_t, double, double, bool);"));
    assert!(swift.contains("let exact_session_place_lists = exact_clock_shown_place_lists\n"));
    assert!(swift.contains(
        "func applyListPlacementsHook(_ view: SessionView) { view.applyListPlacements() }"
    ));
}

#[test]
fn a_scroll_that_opens_at_its_end_selects_the_native_catalogue_by_itself() {
    for (start, wanted) in [("end", true), ("start", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    scroll overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-start={start:?}:\n      view width=600 height=80\n"
        ))
        .unwrap();
        assert_eq!(crate::selection::native_hints(&plan), wanted, "{start}");
    }
}

use exact_apple_tool::{
    build::{self, Options},
    root, run,
    simulator::Simulator,
    strings, Result,
};
use std::{fs, time::Instant};

#[path = "support/ui.rs"]
mod ui;

#[test]
#[ignore = "opens a list menu on an owned iOS simulator"]
fn list_menu_targets_the_held_row_or_its_selection() -> Result<()> {
    drag_test(
        "gestures/list-menu",
        "w3-swipe-shared-action",
        "testListMenu",
    )
}

#[test]
#[ignore = "pinches a grid and scrolls it on an owned simulator"]
fn pinch_grid() -> Result<()> {
    drag_test("gestures/d2-pinch-rest", "d2-pinch-rest", "testPinchGrid")
}

#[test]
#[ignore = "checks accessible zoom and fitted image geometry on an owned simulator"]
fn a_zoomed_photo_keeps_its_name_and_focus() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("main.swift");
    let binary = dir.path().join("zoom");
    let mut swift = String::new();
    let plan = contract::compile(
        r#"component App:
  state scale = 1
  action save(z: number, x: number, y: number):
    scale = z
  view:
    scroll height=200 -exact-max-zoom=4 zoomend=save:
      column height=200
"#,
    )
    .unwrap();
    build::scroll_zoom::emit_ios(&plan, false, false, &mut String::new(), &mut swift);
    let mut sources = vec![root().join("apple/scroll/ScrollZoom.swift")];
    build::link_moments(dir.path(), &mut sources)?;
    for path in sources {
        swift += &fs::read_to_string(path)?;
    }
    swift += include_str!("gestures/ScrollZoom.swift");
    fs::write(&source, swift)?;
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    run(
        "xcrun",
        &strings(&[
            "--sdk",
            "iphonesimulator",
            "swiftc",
            "-target",
            &format!("{arch}-apple-ios17.0-simulator"),
            source.to_str().unwrap(),
            "-o",
            binary.to_str().unwrap(),
        ]),
    )?;
    let mut device = Simulator::named("scroll-zoom")?;
    let result = device.run_probe(&binary);
    device.delete()?;
    let output = result?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
#[ignore = "pinches and pages through photos on an owned simulator"]
fn a_scroll_zooms_its_photo_before_turning_the_page() -> Result<()> {
    drag_test("gestures/scroll-zoom", "scroll-zoom", "testScrollZoom")
}

#[test]
#[ignore = "selects variable-height rows with real touches on an owned iOS simulator"]
fn list_selection_tracks_keys_across_recycling() -> Result<()> {
    drag_test("list/cards", "x-select-ios", "testListSelection")
}

#[test]
#[ignore = "uses Shift and Command with a pointer on an owned iPad simulator"]
fn list_selection_reserves_modified_clicks() -> Result<()> {
    drag_test_on(
        "list/cards",
        "x-select-pad",
        "testListModifiers",
        Simulator::pad,
    )
}

#[test]
#[ignore = "selects one row at a time with real touches on an owned iOS simulator"]
fn one_optional_key_selects_one_row() -> Result<()> {
    drag_test("gestures/one-key", "one-key", "testOneKey")
}

#[test]
#[ignore = "reverses and completes keyboard dismissal with real touches on the iOS simulator"]
fn textarea_dismisses_the_keyboard_on_short_and_long_notes() -> Result<()> {
    drag_test("s2_textarea", "textarea-dismissal", "testTextAreaDismissal")
}

#[test]
#[ignore = "holds the keyboard part way down with real touches on an owned iOS simulator"]
fn a_field_below_a_list_stays_on_the_keyboard_under_the_finger() -> Result<()> {
    drag_test("gestures/docked-field", "docked-field", "testDockedField")
}

#[test]
#[ignore = "holds a swiped card part way with real touches on an owned simulator"]
fn an_indicator_fades_under_the_finger_that_swipes_a_card() -> Result<()> {
    drag_test(
        "gestures/drag-timeline",
        "drag-timeline",
        "testDragTimeline",
    )
}

#[test]
#[ignore = "grades a card with swipe feedback on and off on an owned iOS simulator"]
fn swipe_feedback_keeps_both_release_actions() -> Result<()> {
    drag_test(
        "../../../apps/apple-gestures/review",
        "review-cues",
        "testReviewCues",
    )
}

#[test]
#[ignore = "swipes a card and the page behind it with real touches on an owned simulator"]
fn a_card_swipe_takes_the_drag_from_full_width_back() -> Result<()> {
    drag_test("gestures/swipe-back", "swipe-back", "testSwipeBack")
}

#[test]
#[ignore = "swipes cards in a scrolling page to their Delete with real touches on an owned iOS simulator"]
fn a_card_is_swiped_to_delete_like_a_list_row() -> Result<()> {
    drag_test("gestures/card-delete", "card-delete", "testCardDelete")
}

#[test]
#[ignore = "opens and closes swipe actions in every way with real touches on an owned iOS simulator"]
fn a_row_says_when_its_swipe_actions_open_and_close() -> Result<()> {
    drag_test("gestures/swipe-state", "swipe-state", "testSwipeState")
}

#[test]
#[ignore = "flips, chooses and drags controls that call a module on an owned iOS simulator"]
fn a_choice_starts_a_presenting_call_and_a_drag_does_not() -> Result<()> {
    drag_test("gestures/activation", "activation", "testChoiceActivates")
}

#[test]
#[ignore = "swipes and holds whole-row grips with real touches on an owned iOS simulator"]
fn a_swipe_scrolls_a_row_grip_and_a_hold_lifts_it() -> Result<()> {
    drag_test("gestures/row-grip", "row-grip", "testRowGrip")
}

#[test]
#[ignore = "drags a row far past its own place with real touches on an owned iOS simulator"]
fn a_drag_outlives_the_row_it_started_from() -> Result<()> {
    drag_test("gestures/long-order", "long-order", "testLongOrder")
}

#[test]
#[ignore = "drags sheets, drawers and photos by their buttons with real touches on an owned iOS simulator"]
fn a_drag_takes_the_press_under_it() -> Result<()> {
    drag_test("gestures/drag-press", "drag-press", "testDragTakesThePress")
}

#[test]
#[ignore = "turns and grades a flashcard with real touches on an owned iOS simulator"]
fn a_flashcard_ends_its_press_at_the_knee() -> Result<()> {
    drag_test("gestures/flashcard", "flashcard", "testFlashcard")
}

#[test]
#[ignore = "pinches across nested buttons with real touches on an owned iOS simulator"]
fn a_photo_measures_both_touches_in_its_own_space() -> Result<()> {
    drag_test(
        "gestures/photo-contacts",
        "photo-contacts",
        "testPhotoContacts",
    )
}

#[test]
#[ignore = "taps a button and types in a field in a release app on an owned simulator"]
fn event_facts_in_a_release_app() -> Result<()> {
    drag_test("gestures/event-facts", "event-facts", "testEventFacts")
}

#[test]
#[ignore = "samples the mounted photo and gesture layers on an owned simulator"]
fn gesture_timing_follows_the_current_style() -> Result<()> {
    let source = root().join("apple/tool/tests/gestures/gesture-timing/app.contract");
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, "gesture-timing", &source)?;
    let mut device = Simulator::named(&format!("gesture-timing-{}", std::process::id()))?;
    let result = device
        .install(&product)
        .and_then(|_| device.launch_once(&product, "timing.json", &["--gesture-timing-suite"]));
    device.delete()?;
    let samples = result?;
    eprintln!("{samples}");
    assert_eq!(
        samples["styled"],
        serde_json::json!([[100, 10, 2, 0.5], [100, 10, 2, 0.5]])
    );
    assert_eq!(
        samples["unstyled"],
        serde_json::json!([[0, 0, 1, 1], [0, 0, 1, 1]])
    );
    assert_eq!(
        samples["photos"],
        serde_json::json!([[25, 25], [25, 25], [25, 25]])
    );
    assert_eq!(samples["rotation"], serde_json::json!([1, 0]));
    assert_eq!(samples["ends"], "a150a100b100");
    assert_eq!(samples["blocks"], true);
    let destinations = &samples["destinations"];
    for name in [
        "pan",
        "swipe",
        "cancelSheet",
        "cancelPhoto",
        "sheet",
        "photo",
        "still",
        "addTravel",
    ] {
        let frames = destinations[name].as_array().unwrap();
        // Before and after the edit, then another move at the same point.
        assert_eq!(&frames[..3], &[220, 220, 220], "{name}");
        let released: i32 = if name == "still" { 40 } else { 220 };
        assert_eq!(frames[3], released, "{name}");
        let next = frames[4].as_f64().unwrap();
        let target = match name {
            "still" => 40,
            "addTravel" | "photo" => 220,
            "sheet" => 240,
            _ => 40,
        };
        if released == target {
            assert_eq!(next, f64::from(target), "{name}");
        } else {
            assert!(
                (next - f64::from(target)).abs() < f64::from((released - target).abs()),
                "{name}"
            );
        }
        assert_eq!(frames[5], target, "{name}");
    }
    let pair = samples["pair"].as_array().unwrap();
    assert_eq!(pair.len(), 2);
    for drag in pair {
        // The hint stays with the displayed photo across a sync, whichever handle moved it.
        assert_eq!(drag[1], drag[2]);
        assert_eq!(drag[2].as_f64().unwrap(), drag[0].as_f64().unwrap() / 64.);
    }
    assert_eq!(samples["handle"], samples["direct"]);
    assert_eq!(
        samples["direct"],
        serde_json::json!([32, 0.5, 0.5, 0, 0, 32, 0.5, 0.5, 64, 1, 64, 1])
    );
    assert_eq!(samples["detached"], serde_json::json!([64, 0]));
    assert_eq!(samples["mounted"], 50.0);
    assert_eq!(samples["competing"], false);
    assert_eq!(samples["fade"], true);
    assert!((samples["midpoint"].as_f64().unwrap() - 100.).abs() < 2.);
    assert_eq!(samples["stopped"], 50.0);
    assert_eq!(samples["card"], 150.0);
    assert_eq!(samples["swipe"], serde_json::json!([150, 150, 40, 160]));
    Ok(())
}

#[test]
#[ignore = "drags in four directions on an owned iOS simulator"]
fn touch_action_keeps_the_initial_direction() -> Result<()> {
    drag_test(
        "gestures/touch-directions",
        "touch-directions",
        "testDirections",
    )
}

#[test]
#[ignore = "drives two fingers, a scroll and a sheet on an owned iOS simulator"]
fn a_pointer_hold_has_one_end() -> Result<()> {
    drag_test("gestures/pointer", "pointer", "testPointer")
}

#[test]
#[ignore = "drags a card and holds a label on an owned iOS simulator"]
fn a_touch_reports_its_target_size_and_travel() -> Result<()> {
    drag_test("gestures/touch-facts", "touch-facts", "testTouchFacts")
}

#[test]
#[ignore = "draws two strokes on a fresh iPad simulator"]
fn a_pointer_pad_separates_two_strokes() -> Result<()> {
    drag_test_on(
        "gestures/strokes",
        "strokes",
        "testPointerPad",
        Simulator::pad,
    )
}

#[test]
#[ignore = "presses the same cards as the browser on an owned simulator"]
fn three_listeners_hear_the_down_before_the_button() -> Result<()> {
    drag_test("gestures/down-capture", "down-capture", "testDownCapture")
}

#[test]
#[ignore = "presses a scrolled button on an owned iOS simulator"]
fn down_capture_in_a_scrolled_list_without_target_fields() -> Result<()> {
    drag_test(
        "gestures/capture-scroll",
        "capture-scroll",
        "testCaptureScroll",
    )
}

fn drag_test(dir: &str, app: &str, test: &str) -> Result<()> {
    drag_test_on(dir, app, test, Simulator::named_for_automation)
}

fn drag_test_on(
    dir: &str,
    app: &str,
    test: &str,
    create: fn(&str) -> Result<Simulator>,
) -> Result<()> {
    let source = root()
        .join("apple/tool/tests")
        .join(dir)
        .join("app.contract");
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, app, &source)?;
    let observer = concat!(
        include_str!("gestures/Drags.swift"),
        include_str!("gestures/TouchDirections.swift"),
        include_str!("gestures/DownCapture.swift"),
        include_str!("gestures/RowGrip.swift"),
        include_str!("gestures/ListModifiers.swift")
    )
    .replace("PRODUCT_IDENTIFIER", &product.identifier);
    let name = format!("{app}-{}", std::process::id());
    let mut device = create(&name)?;
    let result = device
        .install(&product)
        .and_then(|_| ui::run_xctest(&device, test, &observer));
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "interrupts settling pagers with real touches on an owned simulator"]
fn a_list_keeps_a_drag_that_starts_while_its_pager_settles() -> Result<()> {
    let lost = |case: &&str| format!("the wrong scroller took the drag: {case}:");
    seeded_drag_test(
        "settling-pager",
        ["testListKeepsItsDrag", "testSeededListLosesItsDrag"],
        &[
            "paged",
            "snapped",
            "dismissing",
            "refreshing",
            "resized",
            "diagonal",
        ]
        .iter()
        .map(lost)
        .collect::<Vec<_>>(),
    )
}

#[test]
#[ignore = "flicks snapping rails with real touches on an owned simulator"]
fn a_flick_turns_a_rail_to_the_next_stop() -> Result<()> {
    seeded_drag_test(
        "snap-rails",
        ["testFlicksTurn", "testSeededFlicksReturn"],
        &[
            "narrow after five flicks",
            "narrow after turned back",
            "padded after five flicks",
            "mirrored after five flicks",
            "upright after five flicks",
        ]
        .map(String::from),
    )
}

#[test]
#[ignore = "turns a pager beside a side safe area with real touches on an owned simulator"]
fn a_pager_beside_a_safe_area_rests_on_its_pages() -> Result<()> {
    seeded_drag_test(
        "side-pager",
        ["testPagerRests", "testSeededPagerRestsBetweenPages"],
        &["the pager rests between two pages".to_owned()],
    )
}

#[test]
#[ignore = "turns an owned simulator on its side while its pagers rest"]
fn a_pager_keeps_its_page_when_the_phone_turns() -> Result<()> {
    let lost = |rail: &str| format!("{rail} on its side: its page is");
    seeded_drag_test(
        "turned-pager",
        ["testPagerKeepsItsPage", "testSeededPagerLosesItsPage"],
        &[lost("pager"), lost("cards"), lost("mirrored")],
    )
}

#[test]
#[ignore = "swipes a strip and drags a clip with real touches on an owned simulator"]
fn reorder_a_horizontal_strip() -> Result<()> {
    drag_test(
        "gestures/strip-reorder",
        "w2-strip-reorder",
        "testStripReorder",
    )
}

#[test]
#[ignore = "scrolls right-to-left rails to their ends with real touches on an owned simulator"]
fn a_right_to_left_rail_reaches_its_last_card() -> Result<()> {
    drag_test(
        "gestures/right-to-left",
        "right-to-left",
        "testRightToLeftReachesItsEnd",
    )
}

/// Runs the first test on the product and the second one, with its seed, on a development build.
/// The second must fail with each of `refusals`.
fn seeded_drag_test(app: &str, tests: [&str; 2], refusals: &[String]) -> Result<()> {
    let name = format!("{app}-{}", std::process::id());
    let source = root()
        .join("apple/tool/tests/gestures")
        .join(app)
        .join("app.contract");
    let mut device = Simulator::named_for_automation(&name)?;
    let result = (|| -> Result<()> {
        for (development, test) in [(false, tests[0]), (true, tests[1])] {
            let options = Options {
                simulator: true,
                development,
                reference: false,
            };
            let product = build::build_app_core_from(options, app, &source)?;
            device.install(&product)?;
            let observer = include_str!("gestures/Drags.swift")
                .replace("PRODUCT_IDENTIFIER", &product.identifier);
            let outcome = ui::run_xctest(&device, test, &observer);
            if !development {
                outcome?;
            } else {
                let refusal = outcome.expect_err("the seed changes nothing").to_string();
                for expected in refusals {
                    assert!(refusal.contains(expected), "{expected}\n{refusal}");
                }
            }
        }
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "links the UIKit reorder bridge against image snapshots"]
fn reorder_with_row_images_builds_in_both_flavors() -> Result<()> {
    let source = root().join("apple/tool/tests/list/row_recycle/reorder.contract");
    for development in [false, true] {
        build::build_app_from(
            Options {
                simulator: true,
                development,
                reference: false,
            },
            "reorder-images",
            &source,
        )?;
    }
    Ok(())
}

#[test]
#[ignore = "drives gesture commits, two-way sync and a spring-loaded drop and map panning on iOS Simulator through XCTest"]
fn apple_gestures_commit_and_two_way_sync_in_uikit() -> Result<()> {
    let tests = root().join("apple/tool/tests");
    let fixture = tests.join("gestures");
    let scratch = root()
        .join("target/apple-gestures-xctest")
        .join(std::process::id().to_string());
    let project = scratch.join("Observe.xcodeproj");
    let scheme = "xcshareddata/xcschemes/Observe.xcscheme";
    fs::create_dir_all(project.join(scheme).parent().unwrap()).map_err(|e| e.to_string())?;
    let template = tests.join("dialog_access/Observe.xcodeproj");
    for file in ["project.pbxproj", scheme] {
        fs::copy(template.join(file), project.join(file)).map_err(|e| e.to_string())?;
    }
    fs::copy(fixture.join("Observe.swift"), scratch.join("Observe.swift"))
        .map_err(|e| e.to_string())?;

    let app_dir = root().join("apps/apple-gestures");
    let source = app_dir.join("app.contract");
    let mut products = Vec::new();
    for development in [true, false] {
        products.push(build::build_app_from(
            Options {
                simulator: true,
                development,
                reference: false,
            },
            "apple-gestures",
            &source,
        )?);
    }

    for name in [
        "spring-links",
        "map-overlay",
        "hold-press",
        "delete-rows",
        "lift-selection",
    ] {
        let mut source = fixture.join(name).join("app.contract");
        let photo = include_bytes!("list/row_recycle/assets/card.png");
        if name == "spring-links" {
            let app = scratch.join(name);
            fs::create_dir_all(app.join("assets")).map_err(|e| e.to_string())?;
            fs::copy(&source, app.join("app.contract")).map_err(|e| e.to_string())?;
            fs::write(app.join("assets/card.png"), photo).map_err(|e| e.to_string())?;
            source = app.join("app.contract");
        }
        let product = build::build_app_core_from(
            Options {
                simulator: true,
                development: false,
                reference: false,
            },
            name,
            &source,
        )?;
        if name == "spring-links" {
            assert_eq!(
                fs::read(product.bundle.join("assets/card.png")).unwrap(),
                photo
            );
        }
        products.push(product);
    }

    // Holding the connection in the listen queue keeps Archive pending through both drags.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let archive = scratch.join("archive-rows/app.contract");
    fs::create_dir_all(archive.parent().unwrap()).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let source =
        fs::read_to_string(root().join("engine/core-engine/tests/support/archive.contract"))
            .map_err(|e| e.to_string())?;
    fs::write(
        &archive,
        source.replace("127.0.0.1:18392", &address.to_string()),
    )
    .map_err(|e| e.to_string())?;
    products.push(build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "archive-rows",
        &archive,
    )?);

    let started = Instant::now();
    let mut device =
        Simulator::named_for_automation(&format!("apple-gestures-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        for product in &products {
            device.install(product)?;
        }
        let destination = format!("id={}", device.id);
        let derived = scratch.join("build");
        let command = strings(&[
            "-project",
            project
                .to_str()
                .ok_or("XCTest project path must be UTF-8")?,
            "-scheme",
            "Observe",
            "-derivedDataPath",
            derived
                .to_str()
                .ok_or("XCTest products path must be UTF-8")?,
            "-destination",
            &destination,
            "-jobs",
            "8",
            "-parallel-testing-enabled",
            "NO",
            "ARCHS=arm64",
            "CODE_SIGNING_ALLOWED=NO",
            "test",
        ]);
        let report = run("xcodebuild", &command)?;
        for line in report
            .lines()
            .filter(|line| line.contains("Test Case") || line.contains("Executed "))
        {
            eprintln!("{line}");
        }
        Ok(())
    })();
    let deleted = device.delete();
    let _ = fs::remove_dir_all(&scratch);
    eprintln!("UIKit gestures XCTest: {:.2?}", started.elapsed());
    result?;
    deleted
}

#[test]
#[ignore = "measures a dragged card on an owned iPhone and iPad"]
fn tilt_in_a_list() -> Result<()> {
    use exact_apple_tool::simulator::simctl;
    let source = root().join("apple/tool/tests/gestures/tilt/app.contract");
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "tilt-list",
        &source,
    )?;
    let observer = concat!(
        include_str!("gestures/Drags.swift"),
        include_str!("gestures/tilt/Observe.swift")
    )
    .replace("PRODUCT_IDENTIFIER", &product.identifier);
    for create in [Simulator::fresh_named, Simulator::pad] {
        let mut device = create(&format!("f3-tilt-box-ios-lists-{}", std::process::id()))?;
        device.install(&product)?;
        for (setting, label) in [("NO", "Full"), ("YES", "Reduced")] {
            simctl(&[
                "spawn",
                &device.id,
                "defaults",
                "write",
                "com.apple.Accessibility",
                "ReduceMotionEnabled",
                "-bool",
                setting,
            ])?;
            ui::run_xctest(
                &device,
                "testTilt",
                &observer.replace("MOTION_SETTING", label),
            )?;
        }
        device.delete()?;
    }
    Ok(())
}

#[test]
#[ignore = "reads the offset of a virtualized strip on an owned iOS simulator"]
fn a_windowed_strip_from_the_right() -> Result<()> {
    for create in [Simulator::named_for_automation, Simulator::pad] {
        drag_test_on(
            "gestures/rtl-window",
            "f3-rtl-strips-apple",
            "testRightToLeftWindow",
            create,
        )?;
    }
    Ok(())
}

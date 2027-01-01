#[test]
fn optional_host_sources_follow_their_own_inputs() {
    let script = include_str!("../../host-sources.sh");
    let (_, choices) = script.split_once("case \"$base\" in").unwrap();
    let choices = choices.split_once("esac").unwrap().0;
    let select = format!(
        r#"set -eu
host_dir=host
f=$host_dir/$base
case "$base" in {choices} esac
echo "$f"
"#
    );
    let stage = tempfile::tempdir().unwrap();
    let src = stage.path().join("src");
    std::fs::create_dir(&src).unwrap();
    for (aliases, expected) in [(false, "IconBackStub.kt"), (true, "icons/IconBack.kt")] {
        if aliases {
            std::fs::write(src.join("LauncherIcons.kt"), "").unwrap();
        }
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &select])
            .env("base", "IconBackStub.kt")
            .env("nv_stage", stage.path())
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            format!("host/{expected}")
        );
    }
    for (base, flag, alternate) in [
        (
            "TapPositionsStub.kt",
            "tap_positions",
            "gestures/TapPositions.kt",
        ),
        (
            "GestureController.kt",
            "stub_gestures",
            "gestures/GestureControllerStub.kt",
        ),
        (
            "KeyboardMotionStub.kt",
            "has_keyboard",
            "keyboard/KeyboardMotion.kt",
        ),
        (
            "KeyboardDismissalStub.kt",
            "has_keyboard_dismissal",
            "keyboard/KeyboardDismissal.kt",
        ),
        (
            "ScrollClipStub.kt",
            "has_scroll_clip",
            "scroll/ScrollClip.kt",
        ),
        (
            "ScrollDragsStub.kt",
            "has_scroll_drags",
            "scroll/ScrollDrags.kt",
        ),
        ("SwipeRowsStub.kt", "has_swipe_rows", "scroll/SwipeRows.kt"),
        (
            "PointerFactsStub.kt",
            "has_pointer_facts",
            "press/PointerFacts.kt",
        ),
        (
            "PointerInputStub.kt",
            "has_pointer_events",
            "press/PointerInput.kt",
        ),
        ("PointersStub.kt", "has_pointers", "window/Pointers.kt"),
        (
            "TileReorderStub.kt",
            "has_tile_reorder",
            "gestures/TileReorder.kt",
        ),
        (
            "SnapChangesStub.kt",
            "has_snap_changes",
            "scroll/SnapChanges.kt",
        ),
        ("PinchesStub.kt", "has_pinch", "gestures/Pinches.kt"),
        ("RtlStripStub.kt", "has_rtl_strip", "placement/RtlStrip.kt"),
        (
            "LoadSizesStub.kt",
            "has_load_sizes",
            "geometry/LoadSizes.kt",
        ),
        (
            "PullRefreshStub.kt",
            "has_pull_refresh",
            "scroll/PullRefresh.kt",
        ),
        (
            "RevealResultsStub.kt",
            "has_reveal_results",
            "lists/RevealResults.kt",
        ),
        (
            "MotionResultsStub.kt",
            "has_motion_results",
            "motion/MotionResults.kt",
        ),
        ("ImageFadeStub.kt", "has_image_fade", "paint/ImageFade.kt"),
        (
            "PictureCacheStub.kt",
            "picture_cache",
            "kept/PictureCache.kt",
        ),
        (
            "SourcePicturesStub.kt",
            "has_source_pictures",
            "images/SourcePictures.kt",
        ),
        (
            "ScrollZoomStub.kt",
            "has_scroll_zoom",
            "scroll/ScrollZoom.kt",
        ),
        (
            "KeySurfaceStub.kt",
            "has_key_routes",
            "keyboard/KeySurface.kt",
        ),
        (
            "EventFactsStub.kt",
            "has_event_facts",
            "press/EventFacts.kt",
        ),
        (
            "ChoiceKeysStub.kt",
            "has_choice_keys",
            "keyboard/ChoiceKeys.kt",
        ),
        (
            "FocusGroupsStub.kt",
            "has_focus_groups",
            "keyboard/FocusGroups.kt",
        ),
        (
            "FocusStopsStub.kt",
            "has_focus_stops",
            "keyboard/FocusStops.kt",
        ),
        (
            "FocusPairsStub.kt",
            "has_focus_pairs",
            "fields/FocusPairs.kt",
        ),
        (
            "ReminderClicksStub.kt",
            "has_reminder_clicks",
            "local/ReminderClicks.kt",
        ),
        (
            "ShortcutsStub.kt",
            "has_key_shortcuts",
            "keyboard/Shortcuts.kt",
        ),
        (
            "DisclosureStub.kt",
            "has_disclosures",
            "fields/Disclosure.kt",
        ),
        (
            "DialogBackdropStub.kt",
            "has_dialog_backdrop",
            "dialogs/DialogBackdrop.kt",
        ),
        (
            "FullSizeSheetsStub.kt",
            "has_full_size_sheets",
            "dialogs/FullSizeSheets.kt",
        ),
        (
            "SheetStopsStub.kt",
            "has_sheet_stops",
            "dialogs/SheetStops.kt",
        ),
        (
            "NativeSlotsStub.kt",
            "has_native_slots",
            "slots/NativeSlots.kt",
        ),
        (
            "PageKeyframesStub.kt",
            "has_page_keyframes",
            "motion/PageKeyframes.kt",
        ),
        (
            "RouteSheetsStub.kt",
            "has_route_sheets",
            "dialogs/RouteSheets.kt",
        ),
        (
            "LayerPlacesStub.kt",
            "has_point_reads",
            "dialogs/LayerPlaces.kt",
        ),
        ("NodeViewsStub.kt", "has_keyboard", "order/NodeViews.kt"),
        ("NodeViewsStub.kt", "has_frames", "order/NodeViews.kt"),
    ] {
        for (value, expected) in [("0", base), ("1", alternate)] {
            let output = std::process::Command::new("/bin/sh")
                .args(["-c", &select])
                .env("base", base)
                .envs(["has_keyboard", "has_frames"].map(|f| (f, "0")))
                .env("has_dialogs", "1")
                .env(flag, value)
                .output()
                .unwrap();
            assert!(output.status.success(), "{flag}={value}");
            assert_eq!(
                String::from_utf8(output.stdout).unwrap().trim(),
                format!("host/{expected}")
            );
        }
    }
}

#[test]
fn reminder_taps_are_queued_after_boot_and_omitted_from_plain_hosts() {
    let activity = include_str!("../../app/src/main/java/exact/android/ExactActivity.kt");
    let omissions = include_str!("../../compile/compile-only.txt");
    assert!(omissions
        .lines()
        .any(|name| name == "ReminderClicksStubKt.class"));
    let (_, after_boot) = activity.split_once("sessionHandle = h").unwrap();
    assert!(after_boot.contains("queueReminder(intent, savedInstanceState != null)"));
    let (_, reused) = activity.split_once("override fun onNewIntent").unwrap();
    let (_, updated) = reused.split_once("setIntent(intent)").unwrap();
    assert!(updated.contains("queueReminder(intent, false)"));
}

#[test]
fn navigation_takes_back_before_the_launcher() {
    let activity = include_str!("../../app/src/main/java/exact/android/ExactActivity.kt");
    let sync = activity
        .split_once("private fun syncBackCallback()")
        .unwrap()
        .1
        .split_once("\n    }")
        .unwrap()
        .0;
    assert!(sync.contains("val shouldIntercept = !activityPaused && scene.predictiveBackEnabled()"));
    assert!(
        sync.contains("if (ICON_BACK) syncIconBack(first = !activityPaused && !shouldIntercept)")
    );
    let legacy = activity
        .split_once("override fun onBackPressed()")
        .unwrap()
        .1
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(legacy.contains("if (!shouldInterceptBack(scene.predictiveBackEnabled())) { super.onBackPressed() return } dispatchInvokedBack()"));
}

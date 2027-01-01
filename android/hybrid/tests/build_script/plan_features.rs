//! The flags that the build script takes from what a plan uses.

#[test]
fn kept_folder_selection_leaves_hello_out_and_separates_development() {
    let sources = include_str!("../../host-sources.sh");
    let start = sources
        .find("    if [ \"$base\" = KeptMutationsStub.kt ]")
        .unwrap();
    let selection = &sources[start..];
    let selection = &selection[..selection.find("    fi\n").unwrap() + 7];
    let query = include_str!("../../plan-features.sh");
    assert!(query.contains("has_kept_mutations:--has-kept-mutations"));
    assert!(super::BUILD.contains("\"$has_kept_mutations:kept_mutations\""));
    assert!(query.contains("if [ \"$has_kept_mutations\" = 1 ]; then has_clock=1; fi"));
    assert!(super::BUILD.contains("Java_exact_android_KeptMutationsNative_*;"));
    let dir = tempfile::tempdir().unwrap();
    for (used, profile, development, expected) in [
        (0, "release", 0, "stub:0"),
        (0, "host-dev", 1, "stub:0"),
        (1, "release", 0, "host/kept/KeptMutations.kt:1:false"),
        (1, "release", 1, "host/kept/KeptMutations.kt:1:true"),
        (1, "host-dev", 0, "host/kept/KeptMutations.kt:1:false"),
        (1, "host-dev", 1, "host/kept/KeptMutations.kt:1:true"),
    ] {
        let constant = dir.path().join("KeptBuild.kt");
        let _ = std::fs::remove_file(&constant);
        let script = format!(
            r#"set -eu
host_dir=host
base=KeptMutationsStub.kt
f=stub
set --
{selection}
printf '%s:%s' "$f" "$#"
if [ -f "$stage/KeptBuild.kt" ]; then printf ':%s' "$(sed -n 's/.* = //p' "$stage/KeptBuild.kt")"; fi
"#
        );
        let output = std::process::Command::new("sh")
            .args(["-c", &script])
            .env("has_kept_mutations", used.to_string())
            .env("profile", profile)
            .env("development", development.to_string())
            .env("stage", dir.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

/// The script asks about the plan once and reads the answers in the same order.
#[test]
fn a_plan_with_sizing_titles_selects_their_layout() {
    let script = super::BUILD;
    assert!(script.contains("\n. \"$root/android/hybrid/plan-features.sh\"\n"));
    let questions = include_str!("../../plan-features.sh");
    let flags = &script[script.find("for option in").unwrap()..];
    let flags = &flags[..flags.find("\ndone").unwrap()];
    let stage = std::env::temp_dir().join(format!("exact-plan-flags-{}", std::process::id()));
    std::fs::create_dir(&stage).unwrap();
    let build = |asked: &str| {
        let probe = format!(
            r#"set -eu
plan_answers() {{
    for question in "$@"; do
        case "$question" in --*) [ "$question" = "{asked}" ] && printf '1 ' || printf '0 ' ;; esac
    done
    echo
}}
rustflags= app_dir=app gestures=0 links_records=0 has_audio_level=0 has_event_streams=0 has_socket_streams=0 has_canvas_capture=0 has_show_file=0 has_share_files=0 has_live_updates=0 has_reminder_clicks=0
{questions}
{flags}
done
printf '%s' "$rustflags""#
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .env("stage", &stage)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let built = [
        "--has-video-cuts",
        "--has-frame-forms",
        "--has-field-commands",
        "--has-set-range-text",
        "--has-visibility",
        "--has-file-drops",
        "--has-sizing-titles",
        "--has-file-folders",
        "--has-select",
        "--has-live-options",
        "--has-option-groups",
        "--has-option-lines",
        "--has-toggles",
        "--has-slider",
        "--has-pull-refresh",
        "--has-scroll-zoom",
        "--has-image-fade",
        "--has-source-pictures",
        "--has-forget",
        "--has-reveal-results",
        "--has-motion-results",
        "--has-scroll-metrics",
        "--has-point-reads",
        "--has-event-facts",
        "--has-pointer-facts",
        "--has-pointers",
        "--has-page-scroll",
        "--has-own-spinbutton",
        "--has-text-selection",
        "--has-selection-events",
        "--has-text-groups",
        "--has-resize",
        "--has-load-sizes",
        "--has-list-strip",
        "--has-list-marks",
        "--has-list-pins",
        "--has-list-transitions",
        "",
    ]
    .map(build);
    std::fs::remove_dir_all(&stage).unwrap();
    assert_eq!(
        built,
        [
            "--cfg exact_video_cuts ",
            "--cfg exact_android_frame_forms ",
            "--cfg exact_field_commands ",
            "--cfg exact_set_range_text ",
            "--cfg exact_canvas_visibility ",
            "--cfg exact_file_error --cfg exact_android_file_drops ",
            "--cfg exact_sizing_titles ",
            "--cfg exact_file_folders ",
            "--cfg exact_select_control ",
            "--cfg exact_live_options ",
            "--cfg exact_option_groups ",
            "--cfg exact_option_lines ",
            "--cfg exact_android_toggles --cfg exact_control_label ",
            "--cfg exact_android_slider --cfg exact_slider_text ",
            "--cfg exact_pull_refresh ",
            "--cfg exact_scroll_zoom ",
            "--cfg exact_image_fade ",
            "--cfg exact_source_pictures ",
            "--cfg exact_forget ",
            "--cfg exact_reveal_results ",
            "--cfg exact_motion_results --cfg exact_reveal_results ",
            "--cfg exact_scroll_metrics ",
            "--cfg exact_point_reads ",
            "--cfg exact_event_facts ",
            "--cfg exact_event_facts --cfg exact_android_pointer_facts ",
            "--cfg exact_pointers ",
            "--cfg exact_page_scroll ",
            "--cfg exact_own_spinbutton --cfg exact_slider_text ",
            "--cfg exact_android_selection ",
            "--cfg exact_selection_events ",
            "--cfg exact_android_groups ",
            "--cfg exact_geometry_observers ",
            "--cfg exact_load_sizes ",
            "--cfg exact_list_strip ",
            "--cfg exact_list_marks ",
            "--cfg exact_list_pins ",
            "--cfg exact_list_transitions ",
            ""
        ]
    );
}

#[test]
fn only_an_inline_reader_with_navigation_compiles_the_form_client() {
    assert!(include_str!("../../compile/compile-only.txt").contains("FrameFormsStubKt.class"));
    let start = super::BUILD.find("if [ \"$has_frames\" = 1 ]").unwrap();
    let (selection, _) = super::BUILD[start..].split_once("\nfi\n").unwrap();
    let script = format!("{selection}\nfi\nprintf '%s\\n' \"$@\"");
    for (enabled, file) in [("0", "FrameFormsStub.kt"), ("1", "FrameForms.kt")] {
        let output = std::process::Command::new("/bin/sh")
            .args(["-euc", &script])
            .env("host_dir", "app/src/main/java/exact/android")
            .env("has_frames", "1")
            .env("has_frame_forms", enabled)
            .env("has_frame_tabs", "0")
            .env("has_video", "0")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let selected = String::from_utf8(output.stdout).unwrap();
        let forms: Vec<_> = selected
            .lines()
            .filter_map(|path| path.split_once("/frames/forms/").map(|(_, name)| name))
            .collect();
        assert_eq!(forms, [file]);
    }
}

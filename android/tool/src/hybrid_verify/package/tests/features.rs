//! Which Kotlin files and link flags a plan selects.
use super::*;

#[test]
fn geometry_listeners_select_the_android_observers() {
    for handler in ["", "truncationchange=cut", "resize=size"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state clipped = false
  action cut(value: bool):
    clipped = value
  action size(width: number, height: number):
    clipped = width < height
  view:
    text "Hello" line-clamp=2 {handler}
"#
        ))
        .unwrap();
        let flags = Features::for_plan(&plan).link_flags;
        assert_eq!(
            flags.contains(&"--cfg=exact_geometry_observers"),
            !handler.is_empty(),
            "{handler}"
        );
    }
}

#[test]
fn only_translucent_glass_selects_the_backdrop_renderer() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, expected) in [
        (r#"text "Hello""#, false),
        (r#"box backgroundMaterial="glass""#, false),
        (
            r##"box backgroundMaterial="glass" -exact-glass-tint="#345678""##,
            false,
        ),
        (
            r##"box backgroundMaterial="glass" -exact-glass-tint="#34567880""##,
            true,
        ),
        (
            r##"box backgroundMaterial="glass-clear" -exact-glass-tint="light-dark(#345678, #34567880)""##,
            true,
        ),
    ] {
        let plan = hello_plan(dir.path(), body);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("MaterialBackdrop.kt"), expected, "{body}");
        assert_eq!(has("MaterialBackdropStub.kt"), !expected, "{body}");
    }
}

#[test]
fn only_a_drag_listener_selects_the_drag_reports() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (event, drags) in [
        ("scrollend", false),
        ("scrolldragstart", true),
        ("scrolldragend", true),
    ] {
        let plan = contract::compile(&format!(
            "component Hello:\n  state moves = 0\n  action moved:\n    moves = moves + 1\n  view:\n    scroll height=80 {event}=moved:\n      text \"Hello\"\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("scroll/ScrollDrags.kt"), drags, "{event}");
        assert_eq!(has("ScrollDragsStub.kt"), !drags, "{event}");
        let flag = "--cfg=exact_scroll_drags";
        assert_eq!(features.link_flags.contains(&flag), drags, "{event}");
    }
}

#[test]
fn only_a_selection_listener_selects_the_selection_reports() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (handler, reports) in [("", false), (" selectionchange=moved", true)] {
        let plan = contract::compile(&format!(
            "component Hello:\n  state moves = 0\n  action moved:\n    moves = moves + 1\n  view:\n    text \"Hello\" user-select=\"text\"{handler}\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("text/SelectionEvents.kt"), reports, "{handler}");
        assert_eq!(has("SelectionEventsStub.kt"), !reports, "{handler}");
        let flag = "--cfg=exact_selection_events";
        assert_eq!(features.link_flags.contains(&flag), reports, "{handler}");
    }
}

#[test]
fn only_a_row_with_delete_selects_the_code_that_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (row, swipes) in [("", false), (" delete=remove", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  state shown = true\n  action remove:\n    shown = false\n  view:\n    column:\n      if shown:\n        row height=48{row}:\n          text \"Oats\"\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("scroll/SwipeRows.kt"), swipes, "{row}");
        assert_eq!(has("SwipeRowsStub.kt"), !swipes, "{row}");
        // The row closes at the stop of its content.
        assert_eq!(has("scroll/ScrollSnap.kt"), swipes, "{row}");
        let flag = "--cfg=exact_swipe_rows";
        assert_eq!(features.link_flags.contains(&flag), swipes, "{row}");
    }
}

#[test]
fn only_a_grid_of_tiles_selects_the_tile_reorder() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (layout, grid) in [
        ("display=\"flex\" flex-wrap=\"wrap\"", true),
        ("virtualized=true height=300", false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state last = \"\"\n  action move(item: string, before: string?):\n    last = item\n  view:\n    list id=\"tiles\" {layout} reorderdrop=move:\n      for tile in [\"a\", \"b\"] key=tile:\n        column width=100 height=100 reorderFor=\"tiles\"\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("gestures/TileReorder.kt"), grid, "{layout}");
        assert_eq!(has("TileReorderStub.kt"), !grid, "{layout}");
        assert!(has("GestureController.kt"), "{layout}");
        let flag = "--cfg=exact_tile_reorder";
        assert_eq!(features.link_flags.contains(&flag), grid, "{layout}");
    }
}

#[test]
fn only_a_listening_scroller_that_snaps_selects_the_snap_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let snaps = r#"scroll-snap-type="y mandatory""#;
    for (attrs, selected) in [
        (format!("scrollend=moved {snaps}"), false),
        ("scrollsnapchange=moved".into(), false),
        (format!("scrollsnapchange=moved {snaps}"), true),
    ] {
        let plan = contract::compile(&format!(
            "component Hello:\n  state moves = 0\n  action moved:\n    moves = moves + 1\n  view:\n    scroll height=80 {attrs}:\n      text \"Hello\"\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("scroll/SnapChanges.kt"), selected, "{attrs}");
        assert_eq!(has("SnapChangesStub.kt"), !selected, "{attrs}");
        let flag = "--cfg=exact_snap_changes";
        assert_eq!(features.link_flags.contains(&flag), selected, "{attrs}");
    }
}

#[test]
fn only_an_app_that_hears_a_pinch_selects_its_reports() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (attrs, selected) in [
        (r#"gesture="pinch(min-delta=0.05)""#, false),
        (r#"gesture="tap(taps=2)""#, false),
        (r#"gesture="pinch" pinch=heard"#, true),
        (r#"gesture="pinch" pinchrelease=heard"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component Hello:\n  state scale = 1\n  action heard(by: number, x: number, y: number):\n    scale = by\n  view:\n    column height=80 {attrs}:\n      text \"Hello\"\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("gestures/Pinches.kt"), selected, "{attrs}");
        assert_eq!(has("PinchesStub.kt"), !selected, "{attrs}");
        let flag = "--cfg=exact_pinch";
        assert_eq!(features.link_flags.contains(&flag), selected, "{attrs}");
    }
}

#[test]
fn a_markdown_text_selects_its_runs_and_faces_select_the_pills() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let text = r#"text "Ask [Sam](who:1)" markup="markdown" atoms="who""#;
    for (body, markdown, faces) in [
        ("text \"Ask Sam\"".to_owned(), false, false),
        (text.to_owned(), true, false),
        (format!("{text} atomFaces=[]"), true, true),
    ] {
        let source = format!("atom who link=\"who:\"\ncomponent Hello:\n  view:\n    {body}\n");
        let plan = contract::compile(&source).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("atoms/Atoms.kt"), faces, "{body}");
        assert_eq!(has("atoms/FieldAtoms.kt"), faces, "{body}");
        assert_eq!(features.jni_map().contains("AtomNative"), faces, "{body}");
        assert_eq!(has("atoms/MarkdownLabels.kt"), markdown && !faces, "{body}");
        assert_eq!(has("AtomsStub.kt"), !markdown, "{body}");
        assert_eq!(has("images/ImageStore.kt"), faces, "{body}");
        for name in ["atoms/TextRuns.kt", "paragraph/Paragraph.kt"] {
            assert_eq!(has(name), markdown, "{body}: {name}");
        }
    }
}

#[test]
fn only_a_gap_between_lines_selects_the_line_room() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (height, room) in [("24px", false), ("-exact-gap(4px)", true)] {
        let plan = contract::compile(&format!(
            "component Hello:\n  view:\n    text \"Hello\" line-height=\"{height}\"\n"
        ))
        .unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("text/LineRoom.kt"), room, "{height}");
        assert_eq!(has("LineRoomStub.kt"), !room, "{height}");
    }
}

#[test]
fn seeded_source_selects_visuals_independently() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, gradient, tier2) in [
        (r#"text "Hello""#, false, false),
        (
            r##"view background-image="linear-gradient(#fff, #000)""##,
            true,
            false,
        ),
        (r#"text "Title" text-wrap="balance""#, false, true),
        (r#"text "Words" text-align="justify""#, false, true),
        (r#"text "Long" overflow-wrap="anywhere""#, false, true),
        (VISUALS, true, true),
    ] {
        let plan = hello_plan(dir.path(), body);
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("ExactGradientsStub.kt"), !gradient);
        assert_eq!(has("gradients/ExactGradients.kt"), gradient);
        assert_eq!(has("gradients/BackgroundLayersStub.kt"), gradient);
        assert!(!has("gradients/BackgroundLayers.kt"));
        assert_eq!(has("Tier2HostStub.kt"), !tier2);
        for name in [
            "Tier2Shaper.kt",
            "tier2/Tier2Host.kt",
            "tier2/ExglWire.kt",
            "tier2/GlyphTextRenderer.kt",
        ] {
            assert_eq!(has(name), tier2, "{body}: {name}");
        }
        for flag in ["--cfg=exact_tier2_text", "--cfg=exact_typography"] {
            assert_eq!(features.link_flags.contains(&flag), tier2, "{body}");
        }
    }
    for body in [
        format!("{PARAGRAPH}\n      text \"Title\" text-wrap=\"balance\""),
        format!("{PARAGRAPH} background-image=\"linear-gradient(#fff, #000)\""),
        r##"text "Title" background-image="linear-gradient(#fff, #000)""##.into(),
        r##"view background-image="conic-gradient(#fff, #000)""##.into(),
    ] {
        check_resource_plan(None, &hello_plan(dir.path(), &body)).unwrap_err();
    }
    for (image, layered) in [
        ("linear-gradient(#fff, #000)", false),
        ("radial-gradient(#fff, #000)", true),
        (
            "linear-gradient(#fff, #000), linear-gradient(#000, #fff)",
            true,
        ),
    ] {
        let body = format!("view background-image=\"{image}\"");
        let plan = hello_plan(dir.path(), &body);
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let flag = "--cfg=exact_background_layers";
        assert_eq!(features.link_flags.contains(&flag), layered, "{image}");
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |file: &str| sources.iter().any(|path| path.ends_with(file));
        assert_eq!(has("gradients/BackgroundLayers.kt"), layered, "{image}");
        assert_eq!(
            has("gradients/BackgroundLayersStub.kt"),
            !layered,
            "{image}"
        );
    }
}

#[test]
fn seeded_source_selects_link_flags_independently() {
    let dir = tempfile::tempdir().unwrap();
    for (body, typography, scene, colours) in [
        (r#"text "Hello""#, false, false, false),
        (CARD, true, false, false),
        (
            r#"text:
      text "Plain "
      text "runs""#,
            true,
            false,
            false,
        ),
        (TITLE, true, false, false),
        (r#"text "Code" font-family="monospace""#, true, false, false),
        (ROLE, false, false, true),
        (r#"text "Scheme" color-scheme="dark""#, false, true, false),
        (THEME, true, true, true),
    ] {
        let plan = hello_plan(dir.path(), body);
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let map = features.jni_map();
        assert!(!map.contains("Java_exact_android_images_ImageNative_report;"));
        assert_eq!(
            map.contains("Java_exact_android_DynamicPaletteNative_*;"),
            colours
        );
        let flags = features.link_flags;
        assert_eq!(
            flags.contains(&"--cfg=exact_typography"),
            typography,
            "{body}"
        );
        assert_eq!(
            flags.contains(&"--cfg=exact_scene_admission"),
            scene,
            "{body}"
        );
        assert_eq!(
            flags.contains(&"--cfg=exact_no_scene_colours"),
            !colours,
            "{body}"
        );
        assert_eq!(flags.contains(&"--cfg=exact_canvas_images"), body == CARD);
    }
}

#[test]
fn a_status_bar_style_and_a_shadow_select_the_parts_that_build_sh_selects() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let script = concat!(
        include_str!("../../../../../hybrid/build.sh"),
        include_str!("../../../../../hybrid/host-sources.sh")
    );
    assert!(script.contains(r#""$has_status_bar:--cfg exact_android_bar_styles""#));
    let windows = include_str!("../../../../../hybrid/compile/windows.rs");
    assert!(windows.contains(r#"(features.status_bar, "--cfg=exact_android_bar_styles")"#));
    let status = r#" status-bar-style="light-content""#;
    let shadow = r##" box-shadow="0 2px 4px #000000""##;
    for (styles, bar, shade) in [
        (String::new(), false, false),
        (status.into(), true, false),
        (
            r#" -exact-navigation-bar-style="light-content""#.into(),
            true,
            false,
        ),
        (shadow.into(), false, true),
        (format!("{status}{shadow}"), true, true),
    ] {
        let body = format!("column{styles}:\n      text \"Hello\"");
        let plan = hello_plan(dir.path(), &body);
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        for (selected, variable, feature, folder, name) in [
            (bar, "has_status_bar", "status-bar", "window", "StatusBar"),
            (shade, "has_shadows", "box-shadows", "paint", "BoxShadow"),
        ] {
            for line in [
                format!("\"${variable}:{feature}\""),
                format!("{name}Stub.kt) [ \"${variable}\" = 0 ] || f=\"$host_dir/{folder}/{name}.kt\" ;;"),
            ] {
                assert!(script.contains(&line), "build.sh lacks {line}");
            }
            let linked = features.cargo_features().any(|f| f == feature);
            assert_eq!(linked, selected, "{feature}: {body}");
            for (file, chosen) in [
                (root.join(folder).join(format!("{name}.kt")), selected),
                (root.join(format!("{name}Stub.kt")), !selected),
            ] {
                assert_eq!(sources.contains(&file), chosen, "{file:?}: {body}");
            }
        }
    }
}

#[test]
fn decorations_select_the_encoder_and_drawing_paint_together() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, selected) in [
        (r#"text "Price" text-decoration="line-through""#, true),
        (
            "text:\n      text \"Detail\" text-decoration=\"underline\"",
            true,
        ),
        (r#"text "Price" line-height=24"#, false),
        (r#"text "Price" text-decoration="none""#, false),
        ("column user-select=\"text\":\n      text \"Price\"", false),
        (r#"text "Price" user-select="text""#, false),
        (
            r#"text "Price" user-select="text" overflow-wrap="anywhere""#,
            false,
        ),
        (PARAGRAPH, false),
    ] {
        let features = Features::for_plan(&hello_plan(dir.path(), body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_text_decoration"),
            selected,
            "{body}"
        );
        assert_eq!(has("TextDecoration.kt"), selected, "{body}");
        assert_eq!(has("TextDecorationStub.kt"), !selected, "{body}");
        let group = body.starts_with("column user-select");
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_android_groups"),
            group
        );
        assert_eq!(has("TextGroups.kt"), group);
        assert_eq!(has("TextGroupsStub.kt"), !group);
        let selects = body.contains("user-select");
        assert_eq!(
            features
                .link_flags
                .contains(&"--cfg=exact_android_selection"),
            selects,
            "{body}"
        );
        assert_eq!(has("TextSelection.kt"), selects, "{body}");
        assert_eq!(has("TextSelectionStub.kt"), !selects, "{body}");
        let shaped = body.contains("overflow-wrap");
        assert_eq!(has("ShapedSelection.kt"), shaped, "{body}");
        assert_eq!(has("ShapedSelectionStub.kt"), !shaped, "{body}");
    }
}

#[test]
fn a_language_selects_its_scene_row_and_the_paint_that_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, selected) in [(r#"text "骨" lang="ja""#, true), (r#"text "骨""#, false)] {
        let features = Features::for_plan(&hello_plan(dir.path(), body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        for (flag, with) in [
            ("--cfg=exact_text_language", selected),
            ("--cfg=exact_typography", selected),
            // A language brings no colour roles, which this build could not draw.
            ("--cfg=exact_no_scene_colours", true),
        ] {
            assert_eq!(features.link_flags.contains(&flag), with, "{body} {flag}");
        }
        for name in ["TextLanguage", "Paragraph"] {
            let has = |file: String| sources.iter().any(|p| p.ends_with(&file));
            assert_eq!(has(format!("{name}.kt")), selected, "{body} {name}");
            assert_eq!(has(format!("{name}Stub.kt")), !selected, "{body} {name}");
        }
    }
    // The scene calls a function of this file, so its class belongs in the package.
    assert!(!compile_only_classes(&root).any(|name| name == "TextLanguageKt"));
}

#[test]
fn a_scroll_clip_margin_selects_its_scene_row_and_the_canvas_that_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let scroll = "scroll overflow-x=\"scroll\" overflow-y=\"hidden\"";
    for (body, selected) in [
        (format!("{scroll} -exact-scroll-clip-margin=8"), true),
        (scroll.into(), false),
    ] {
        let body = format!("{body}:\n      text \"Card\"");
        let features = Features::for_plan(&hello_plan(dir.path(), &body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        for (flag, with) in [
            ("--cfg=exact_scroll_clip", selected),
            ("--cfg=exact_no_scene_colours", true),
        ] {
            assert_eq!(features.link_flags.contains(&flag), with, "{body} {flag}");
        }
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("ScrollClip.kt"), selected, "{body}");
        assert_eq!(has("ScrollClipStub.kt"), !selected, "{body}");
    }
    assert!(!compile_only_classes(&root).any(|name| name == "ScrollClipKt"));
}

#[test]
fn a_line_colour_or_underlined_parent_selects_the_line_painter() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, selected) in [
        (r##"text "Read" text-decoration="underline #245c46""##, true),
        (r#"text "Read" text-decoration="underline""#, false),
        (
            r#"column text-decoration="underline":
      text "Read" font-size=20 text-decoration="underline""#,
            true,
        ),
    ] {
        let features = Features::for_plan(&hello_plan(dir.path(), body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_text_line_ink"),
            selected
        );
        assert_eq!(has("TextLineInk.kt"), selected);
        assert_eq!(has("TextLineInkStub.kt"), !selected);
        assert!(has("TextDecoration.kt"));
    }
    assert!(!compile_only_classes(&root).any(|name| name == "TextLineInkKt"));
}

#[test]
fn a_hover_look_selects_its_scene_row_and_brings_the_roles_that_it_names() {
    let dir = tempfile::tempdir().unwrap();
    for (look, selected, plain) in [
        ("", false, true),
        (":\n      :hover:\n        color=\"#ff0000\"", true, true),
        (
            ":\n      :hover:\n        background-color=\"AccentColor\"",
            true,
            false,
        ),
    ] {
        let body = format!("button \"Add\" background-color=\"red\"{look}");
        let flags = Features::for_plan(&hello_plan(dir.path(), &body)).link_flags;
        assert_eq!(
            flags.contains(&"--cfg=exact_hover_look"),
            selected,
            "{look}"
        );
        assert_eq!(
            flags.contains(&"--cfg=exact_no_scene_colours"),
            plain,
            "{look}"
        );
    }
}

#[test]
fn set_scheme_selects_its_bridge_in_kotlin_and_rust() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (command, selected) in [("setScheme(\"dark\")", true), ("focus(\"name\")", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    {command}\n  view:\n    button press=go:\n      text \"Go\"\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.contains(&root.join(name));
        assert_eq!(has("scheme/AppScheme.kt"), selected);
        assert_eq!(has("AppSchemeStub.kt"), !selected);
        assert_eq!(features.jni_map().contains("SchemeNative_take;"), selected);
    }
}

#[test]
fn a_context_menu_selects_the_long_press_and_the_place_it_reports() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (event, selected) in [("contextmenu", true), ("press", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 0\n  action go:\n    n = n + 1\n  view:\n    button `${{n}}` {event}=go\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let flag = features.link_flags.contains(&"--cfg=exact_context_events");
        assert_eq!(flag, selected, "{event}");
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.contains(&root.join(name));
        assert_eq!(has("press/ContextPress.kt"), selected);
        assert_eq!(has("ContextPressStub.kt"), !selected);
        assert_eq!(has("gestures/TapPositions.kt"), selected);
    }
}

#[test]
fn only_a_hover_that_takes_a_pointer_selects_pointer_input() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (args, down, pointer) in [
        ("", "", false),
        ("", " pointerdown=press", true),
        (", e: PointerEvent", "", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  action go(inside: bool{args}):\n    on = inside\n  action press(e: PointerEvent):\n    on = e.shiftKey\n  view:\n    box width=40 height=40 hover=go{down}\n"
        )).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        assert!(!sources.contains(&root.join("press/EventFacts.kt")));
        assert!(!features.link_flags.contains(&"--cfg=exact_event_facts"));
        for file in ["press/PointerInput.kt", "gestures/TapPositions.kt"] {
            assert_eq!(sources.contains(&root.join(file)), pointer, "{file}");
        }
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_pointer_events"),
            pointer
        );
    }
}

#[test]
fn pointer_measurements_are_optional_even_in_a_pointer_app() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (field, selected) in [
        ("isPrimary", false),
        ("shiftKey", false),
        ("width", true),
        ("target", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state log = ""
  action show(e: PointerEvent):
    log = `${{e.{field}}}`
  view:
    box width=40 height=40 pointerdown=show
"#
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        assert!(!sources.contains(&root.join("press/EventFacts.kt")));
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_event_facts"),
            selected
        );
        assert_eq!(
            features
                .link_flags
                .contains(&"--cfg=exact_android_pointer_facts"),
            selected
        );
        assert_eq!(
            sources.contains(&root.join("press/PointerFacts.kt")),
            selected
        );
        assert_eq!(
            sources.contains(&root.join("PointerFactsStub.kt")),
            !selected
        );
    }
}

#[test]
fn a_pointer_handler_selects_the_hold_and_the_place_it_reports() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (event, selected) in [
        ("press", false),
        ("pointerdown", true),
        ("pointermove", true),
        ("pointerup", true),
        ("pointercancel", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 0\n  action go:\n    n = n + 1\n  view:\n    button `${{n}}` {event}=go\n"
        ))
        .unwrap();
        let features = Features::for_plan(&plan);
        let flag = features.link_flags.contains(&"--cfg=exact_pointer_events");
        assert_eq!(flag, selected, "{event}");
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.contains(&root.join(name));
        assert_eq!(has("press/PointerInput.kt"), selected, "{event}");
        assert_eq!(has("PointerInputStub.kt"), !selected, "{event}");
        assert_eq!(has("gestures/TapPositions.kt"), selected, "{event}");
    }
}

#[test]
fn a_button_that_names_its_titles_selects_their_layout() {
    let dir = tempfile::tempdir().unwrap();
    for (titles, selected) in [("", false), (r#" -exact-sizing-titles=["Hide"]"#, true)] {
        let plan = hello_plan(dir.path(), &format!(r#"button "Show"{titles}"#));
        let flags = Features::for_plan(&plan).link_flags;
        assert_eq!(flags.contains(&"--cfg=exact_sizing_titles"), selected);
    }
}

#[test]
fn only_changing_options_link_support_for_them() {
    let dir = tempfile::tempdir().unwrap();
    let option = r#"option "Small" value="s""#;
    let changing = format!("if shown:\n        {option}");
    for (options, selected) in [(option, false), (&changing, true)] {
        let body = format!("select aria-label=\"Size\":\n      {options}");
        let source = format!("component App:\n  state shown = true\n  view:\n    {body}\n");
        write_contract(dir.path(), &source);
        let plan = android::compile(dir.path(), Some(dir.path()), false).unwrap();
        let flags = Features::for_plan(&plan).link_flags;
        assert_eq!(flags.contains(&"--cfg=exact_live_options"), selected);
    }
}

#[test]
fn only_a_section_that_closes_selects_the_host_code_that_puts_its_editors_away() {
    use crate::hybrid_fixture::compile_android_plan_bytes;
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (view, closes) in [
        (
            "details open=shown toggle=heard:\n      summary \"Note\"\n      input aria-label=\"Note\"",
            true,
        ),
        // The content of this button leaves the scene.
        (
            "column:\n      button \"Note\" aria-expanded=shown press=flip\n      text \"Below\"\n      if shown:\n        input aria-label=\"Note\"",
            false,
        ),
        // Nothing tells what opens this content.
        (
            "column:\n      button \"Note\" press=flip\n      column display=(shown ? \"flex\" : \"none\"):\n        input aria-label=\"Note\"",
            false,
        ),
    ] {
        let plan = compile_android_plan_bytes(&format!(
            "component App:\n  state shown = false\n  action flip:\n    shown = !shown\n  \
             action heard(e: ToggleEvent):\n    shown = e.newState == \"open\"\n  view:\n    {view}\n"
        ));
        let features = Features::for_plan(&Plan::decode(&plan).unwrap());
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("fields/Disclosure.kt"), closes, "{view}");
        assert_eq!(has("DisclosureStub.kt"), !closes, "{view}");
    }
}

#[test]
fn only_a_row_that_hears_its_swipe_links_the_report() {
    for (toggle, selected) in [("", false), (" toggle=swiped", true)] {
        let source = format!(
            "component App:\n  state shown = true\n  action remove:\n    shown = false\n  action swiped(e: ToggleEvent):\n    shown = e.newState == \"open\"\n  view:\n    column:\n      row delete=remove{toggle}:\n        text `${{shown}}`\n"
        );
        let plan = contract::compile(&source).unwrap();
        let flags = Features::for_plan(&plan).link_flags;
        assert_eq!(flags.contains(&"--cfg=exact_swipe_toggles"), selected);
    }
}

#[test]
fn a_document_head_selects_the_scene_that_admits_it() {
    let dir = tempfile::tempdir().unwrap();
    for (body, selected) in [(r#"text "Cart""#, false), (r#"head title="Cart""#, true)] {
        let flags = Features::for_plan(&hello_plan(dir.path(), body)).link_flags;
        assert_eq!(flags.contains(&"--cfg=exact_scene_admission"), selected);
    }
}

#[test]
fn a_link_selects_inline_geometry_only_inside_the_paragraph() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (indent, inline) in [(6, false), (8, true)] {
        let body = format!("{PARAGRAPH}\n{:indent$}text \"Next\" href=\"/next\"", "");
        let plan = hello_plan(dir.path(), &body);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert!(has("Paragraph.kt"));
        assert!(has("links/LinkRole.kt"));
        assert!(!has("LinkRoleStub.kt"));
        assert_eq!(has("InlineControls.kt"), inline, "{body}");
        assert_eq!(has("InlineControlsStub.kt"), !inline, "{body}");
    }
}

#[test]
fn seeded_source_selects_kotlin_sources_by_plan() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let scroll = r#"scroll height=72:
      text "Row" height=144"#;
    let list = r#"list listStyle="none":
      for label in ["One", "Two"] key=label:
        text label"#;
    let overflow = r#"column height=72 overflow-y="auto":
      text "Row" height=144"#;
    let snap = r#"scroll height=72 scroll-snap-type="y mandatory":
      text "Row" height=144 scroll-snap-align="start""#;
    let rounded = r#"column border-radius=12 overflow="hidden":
      text "Row""#;
    let mixed =
        format!("{PARAGRAPH}\n      image \"assets/sample.png\" width=96 height=48 alt=\"\"");
    for body in [
        r#"text "Card""#,
        r#"input aria-label="Name""#,
        r#"textarea aria-label="Notes""#,
        r#"textarea aria-label="Limited notes" maxlength=0"#,
        r#"input aria-label="Code" maxlength=4"#,
        CARD,
        THEME,
        TITLE,
        ROLE,
        PARAGRAPH,
        rounded,
        scroll,
        list,
        overflow,
        snap,
        &mixed,
    ] {
        let images = body == CARD || body == mixed;
        let paragraphs = body == PARAGRAPH || body == mixed;
        let colours = matches!(body, THEME | ROLE);
        let named = matches!(body, THEME | TITLE);
        let plan = hello_plan(dir.path(), body);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        let input = body.starts_with("input ");
        assert!(has("LinkRoleStub.kt"), "{body}");
        assert!(!has("links/LinkRole.kt"), "{body}");
        let limited = body.contains("maxlength=");
        assert_eq!(has("FieldLength.kt"), limited);
        assert_eq!(has("FieldLengthStub.kt"), !limited);
        assert_eq!(has("InputEditText.kt"), input);
        assert_eq!(has("InputEditTextStub.kt"), !input);
        let scrollable = [scroll, list, overflow, snap].contains(&body);
        for (name, selected) in [
            ("TapPositions", false),
            ("ScrollSnap", body == snap),
            ("WheelScroll", scrollable),
            ("SceneOverflow", scrollable),
            ("RoundedClips", body == rounded),
            ("VirtualHitTest", true),
        ] {
            assert_eq!(has(&format!("{name}.kt")), selected, "{name} for {body}");
            assert_eq!(
                has(&format!("{name}Stub.kt")),
                !selected,
                "{name} for {body}"
            );
        }
        assert_eq!(has("Paragraph.kt"), paragraphs);
        assert_eq!(has("ParagraphStub.kt"), !paragraphs);
        for name in [
            "ImageStore.kt",
            "AppFiles.kt",
            "AppImages.kt",
            "ImageDiskCache.kt",
            "ExactSymbolRenderer.kt",
            "ImageResultsStub.kt",
        ] {
            assert_eq!(has(name), images, "{name}");
        }
        for name in ["ImageStoreStub.kt", "ExactSymbolStub.kt"] {
            assert_eq!(has(name), !images, "{name}");
        }
        assert_eq!(has("ExactDynamicPalette.kt"), colours);
        assert_eq!(has("ExactDynamicPaletteStub.kt"), !colours);
        let generated = dir.path().join("WindowFont.kt");
        assert_eq!(sources.contains(&generated), named);
        assert_eq!(sources.contains(&root.join("WindowFont.kt")), !named);
        if named {
            let font = fs::read_to_string(generated).unwrap();
            let samples = exact_core_link::material_sp(&plan).unwrap();
            assert!(font.contains(&format!("intArrayOf({samples})")));
        }
        assert!(!has("ImageEvents.kt") && !has("ImageResults.kt"));
        assert!(sources.iter().all(|p| p.is_file()));
    }
}

#[test]
fn each_box_feature_ships_only_its_own_reader() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let solid = r#" border="1px solid red""#;
    let dashed = r#" border="1px solid red" border-top-style="dashed""#;
    let shadow = r#" box-shadow="0 1px 2px red""#;
    let slop = r#" -exact-hit-slop="0 0 0 4px""#;
    let features = [
        ("geometry/HitSlop.kt", "HitSlopStub.kt"),
        ("paint/BorderPattern.kt", "BorderPatternStub.kt"),
        ("paint/BoxShadow.kt", "BoxShadowStub.kt"),
        ("press/PressFeedback.kt", "PressFeedbackStub.kt"),
        ("paint/ImageBlur.kt", "ImageBlurStub.kt"),
        ("keyframes/Keyframes.kt", "KeyframesStub.kt"),
        ("hover/HoverLook.kt", "HoverLookStub.kt"),
        ("motion/ExitMotion.kt", "ExitMotionStub.kt"),
    ];
    for (style, selected) in [
        ("", None),
        (solid, None),
        (slop, Some(0)),
        (dashed, Some(1)),
        (shadow, Some(2)),
        (" -exact-press-opacity=0.5", Some(3)),
        (
            ":\n      :active:\n        #dot:\n          opacity=0.5\n      view#dot",
            Some(3),
        ),
        (
            "\n      image \"assets/a.png\" filter=\"blur(4px)\" alt=\"\"",
            Some(4),
        ),
        (r#" animation="none""#, None),
        (
            " animation=\"show 200ms\"\n\nkeyframes show:\n  to opacity=1",
            Some(5),
        ),
        (
            " padding=8 background-color=\"red\":\n      :hover:\n        opacity=0.5",
            Some(6),
        ),
        // No native host draws an outline.
        (
            " padding=8 background-color=\"red\":\n      :hover:\n        outline=\"1px solid red\"",
            None,
        ),
        (
            " -exact-exit-animation=\"hide 200ms\"\n\nkeyframes hide:\n  to opacity=0",
            Some(7),
        ),
    ] {
        let body = format!("button \"Add\"{style}");
        let sources = Features::for_plan(&hello_plan(dir.path(), &body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        for (i, (source, stub)) in features.into_iter().enumerate() {
            assert_eq!(has(source), selected == Some(i), "{source}{style}");
            assert_eq!(has(stub), selected != Some(i), "{stub}{style}");
        }
    }
}

#[test]
fn aria_actions_and_a_rows_delete_ship_the_actions_of_an_element() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (actions, ships) in [
        ("", false),
        (r#" aria-actions="reset""#, true),
        ("\n      row delete=reset:\n        text \"Row\"", true),
    ] {
        let source = format!(
            r#"component App:
  state quantity = 2
  action reset:
    quantity = 2
  view:
    column:
      text `${{quantity}} boxes`{actions}
      button "Reset" id="reset" press=reset
"#
        );
        write_contract(app, &source);
        let plan = android::compile(app, Some(app), false).unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, app)
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("press/ElementActions.kt"), ships);
        assert_eq!(has("ElementActionsStub.kt"), !ships);
    }
}

#[test]
fn only_an_apps_own_set_ships_its_collection() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (attributes, ships) in [
        (r#"role="group""#, false),
        (r#"role="list""#, false),
        (r#"role="tree""#, true),
        (r#"role="table""#, true),
        (r#"role=(open ? "grid" : "group")"#, true),
        (r#"role="group" aria-roledescription="slide""#, true),
    ] {
        let source = format!(
            r#"component App:
  state open = true
  view:
    column {attributes} aria-label="Files":
      text "One"
"#
        );
        write_contract(app, &source);
        let plan = android::compile(app, Some(app), false).unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, app)
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("controls/AccessSets.kt"), ships, "{attributes}");
        assert_eq!(has("AccessSetsStub.kt"), !ships, "{attributes}");
    }
    let table = "table:\n      tr:\n        td:\n          text \"One\"";
    let sources = Features::for_plan(&hello_plan(app, table))
        .kotlin_sources(&root, app)
        .unwrap();
    assert!(sources
        .iter()
        .any(|p| p.ends_with("controls/AccessSets.kt")));
}

#[test]
fn only_an_app_with_two_states_ships_their_words() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (control, ships) in [
        (r#"text "One""#, false),
        (r#"button "One" role="tab""#, false),
        (r#"button "One" role="checkbox" aria-checked=on"#, true),
        (r#"button "One" role="radio" aria-checked=on"#, true),
        (
            r#"button "One" role="custom checkbox" aria-checked=on"#,
            true,
        ),
        (r#"button "One" role="Switch" aria-checked=on"#, true),
        (r#"button "One" role=(on ? "switch" : "button")"#, true),
        (r#"input type="radio" value="a" aria-label="One""#, true),
    ] {
        let source = format!("component App:\n  state on = true\n  view:\n    {control}\n");
        write_contract(app, &source);
        let plan = android::compile(app, Some(app), false).unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, app)
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("controls/StateWords.kt"), ships, "{control}");
        assert_eq!(has("StateWordsStub.kt"), !ships, "{control}");
        for (class, right) in [("StateWordsKt", ships), ("StateWordsStubKt", false)] {
            let dex = [format!("exact.android.{class}")].into();
            let verdict = crate::hybrid_verify::jni::verify(&plan, false, &dex, "");
            assert_eq!(verdict.is_ok(), right, "{control}, {class}: {verdict:?}");
        }
    }
}

#[test]
fn only_aria_keyshortcuts_ship_the_keys_of_a_button() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (keys, ships) in [("", false), (r#" aria-keyshortcuts="Mod+K""#, true)] {
        let plan = hello_plan(dir.path(), &format!(r#"button "Search"{keys}"#));
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("keyboard/Shortcuts.kt"), ships);
        assert_eq!(has("keyboard/KeyNames.kt"), ships);
        assert_eq!(has("ShortcutsStub.kt"), !ships);
    }
}

#[test]
fn only_an_own_spinbutton_ships_its_steps() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (role, ships) in [("group", false), ("spinbutton", true)] {
        let source = format!(
            r#"component App:
  state boxes = 2
  action adjust(key: string):
    boxes = key == "ArrowUp" ? boxes + 1 : boxes - 1
  view:
    column role="{role}" tabindex=0 keydown=adjust aria-label="Boxes" aria-valuenow=boxes:
      text `${{boxes}}`
"#
        );
        write_contract(app, &source);
        let plan = android::compile(app, Some(app), false).unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, app)
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("controls/Spinbutton.kt"), ships);
        assert_eq!(has("SpinbuttonStub.kt"), !ships);
        for (class, right) in [
            ("SpinbuttonKt", ships),
            ("TextKt", !ships),
            ("SpinbuttonStubKt", false),
        ] {
            let dex = [format!("exact.android.{class}")].into();
            let verdict = crate::hybrid_verify::jni::verify(&plan, false, &dex, "");
            assert_eq!(verdict.is_ok(), right, "{role}, {class}: {verdict:?}");
        }
    }
}

#[test]
fn interestfor_selects_the_android_hint_reader() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for attr in ["", "aria-describedby=\"tip\"", "interestfor=\"tip\""] {
        write_contract(
            app,
            &format!(
                r#"component App:
  view:
    column:
      button "Save" {attr}
      text "Save this draft" id="tip" role="tooltip" popover="hint"
"#
            ),
        );
        let plan = android::compile(app, Some(app), false).unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, app)
            .unwrap();
        let ships = attr.starts_with("interestfor");
        assert_eq!(
            sources.iter().any(|p| p.ends_with("controls/Interest.kt")),
            ships
        );
        assert_eq!(
            sources.iter().any(|p| p.ends_with("InterestStub.kt")),
            !ships
        );
        let dex = ["exact.android.InterestKt".to_owned()].into();
        assert_eq!(
            crate::hybrid_verify::jni::verify(&plan, false, &dex, "").is_ok(),
            ships
        );
    }
}

#[test]
fn a_value_and_a_description_ship_their_readers() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (attribute, value, description) in [
        ("title=reading", false, false),
        ("-exact-accessibility-value=reading", true, false),
        ("aria-describedby=\"note\"", false, true),
        ("aria-description=reading", false, true),
    ] {
        let source = format!(
            r#"component App:
  state reading = "a"
  action edit:
    reading = "b"
  view:
    column:
      button "Edit" press=edit {attribute}
      text "Opens the reading" id="note"
"#
        );
        write_contract(app, &source);
        let plan = android::compile(app, Some(app), false).unwrap();
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, app)
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        for (class, ships) in [("ButtonValue", value), ("Description", description)] {
            assert_eq!(has(&format!("controls/{class}.kt")), ships, "{attribute}");
            assert_eq!(has(&format!("{class}Stub.kt")), !ships, "{attribute}");
            for (class, right) in [
                (format!("{class}Kt"), ships),
                (format!("{class}StubKt"), false),
            ] {
                let dex = [format!("exact.android.{class}")].into();
                let verdict = crate::hybrid_verify::jni::verify(&plan, false, &dex, "");
                assert_eq!(verdict.is_ok(), right, "{attribute}, {class}: {verdict:?}");
            }
        }
    }
}

#[test]
fn only_a_select_ships_its_menu() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let select = r#"select aria-label="Size":
      option "Small" value="s""#;
    let group = r#"select aria-label="Size":
      optgroup label="Common":
        option "Small" value="s""#;
    let lines = r#"select aria-label="Size":
      option value="s":
        text "Small"
        text "Fits a pocket""#;
    let hello = r#"text "Hello""#;
    let bodies = [
        (hello, [false; 3]),
        (select, [true, false, false]),
        (group, [true, true, false]),
        (lines, [true, false, true]),
    ];
    for (body, [opens, grouped, lined]) in bodies {
        let sources = Features::for_plan(&hello_plan(dir.path(), body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("SelectMenuStub.kt"), !opens);
        assert_eq!(has("pickers/SelectMenu.kt"), opens);
        for (name, linked) in [("OptionGroups", grouped), ("OptionLines", lined)] {
            assert_eq!(has(&format!("pickers/{name}.kt")), linked, "{body}");
            assert_eq!(has(&format!("pickers/{name}Stub.kt")), opens && !linked);
        }
    }
}

#[test]
fn only_a_refresh_ships_its_indicator() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (attributes, ships) in [("", false), ("refreshing=true ", true)] {
        let body = format!("scroll {attributes}height=200:\n      text \"Hello\"");
        let sources = Features::for_plan(&hello_plan(dir.path(), &body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("PullRefreshStub.kt"), !ships);
        assert_eq!(has("scroll/PullRefresh.kt"), ships);
    }
}

#[test]
fn only_a_zooming_scroll_ships_its_zoom() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (attributes, ships) in [("", false), ("-exact-max-zoom=4 ", true)] {
        let body = format!("scroll {attributes}height=200:\n      text \"Hello\"");
        let sources = Features::for_plan(&hello_plan(dir.path(), &body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("ScrollZoomStub.kt"), !ships);
        assert_eq!(has("scroll/ScrollZoom.kt"), ships);
    }
}

#[test]
fn only_an_image_with_a_stand_in_or_a_fade_ships_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (attributes, ships) in [
        ("", false),
        (" fadeDuration=250", true),
        (" placeholder=\"https://example.com/b.png\"", true),
    ] {
        let body =
            format!(r#"image "https://example.com/a.png" alt="" width=40 height=40{attributes}"#);
        let sources = Features::for_plan(&hello_plan(dir.path(), &body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("ImageFadeStub.kt"), !ships);
        assert_eq!(has("paint/ImageFade.kt"), ships);
    }
}

#[test]
fn source_catalog_selects_the_clock_and_language_list() {
    let root = crate::workspace().unwrap();
    let src = root.join(android::KOTLIN);
    let dir = tempfile::tempdir().unwrap();
    let file = root.join("semantics/corpus/localized/texts.contract");
    let app = "component App:\n  view:\n    text \"Hello\"\n";
    for plan in [
        contract::compile(app).unwrap(),
        contract::compile_path_source(&file, app).unwrap(),
    ] {
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&src, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        let localized = plan.locale.is_some();
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_localized"),
            localized
        );
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_wall_clock"),
            localized
        );
        assert_eq!(features.jni_map().contains("WallClockNative"), localized);
        assert_eq!(has("clock/ExactWallClock.kt"), localized);
        assert_eq!(has("ExactWallClockStub.kt"), !localized);
        assert_eq!(has("clock/PreferredLanguages.kt"), localized);
        assert_eq!(has("clock/ChosenHoursStub.kt"), localized);
    }
    for body in [
        "  resource clock = exactTime()\n  view:\n    text clock.formatLocale\n",
        "  view:\n    text formatTime(0, 0, \"short\")\n",
        "  state time = formatTime(0, 0, \"short\")\n  view:\n    text time\n",
    ] {
        let plan = contract::compile_path_source(&file, &format!("component App:\n{body}"));
        assert!(check_resource_plan(None, &plan.unwrap()).is_err(), "{body}");
    }
    assert!(compile_only_classes(&src).any(|name| name == "PreferredLanguagesStubKt"));
}

#[test]
fn only_an_animation_on_a_drag_links_the_code_that_follows_one() {
    let dir = tempfile::tempdir().unwrap();
    for (animation, timeline, flags) in [
        ("show 1s", "auto", [true, false]),
        ("show 1s", "--grade", [true, true]),
        // The follower is part of the player, which this app does not link.
        ("none", "--grade", [false, false]),
    ] {
        let source = format!(
            "keyframes show:\n  from opacity=0\n  to opacity=1\ncomponent App:\n  view:\n    box gesture=\"swipe(right)\" -exact-drag-timeline=\"--grade x\":\n      text \"Good\" animation=\"{animation}\" animation-timeline=\"{timeline}\" animation-range=\"0px 64px\"\n"
        );
        write_contract(dir.path(), &source);
        let plan = android::compile(dir.path(), Some(dir.path()), false).unwrap();
        let linked = Features::for_plan(&plan).link_flags;
        let has = ["keyframes", "drag_timelines"]
            .map(|part| linked.contains(&&*format!("--cfg=exact_android_{part}")));
        assert_eq!(has, flags, "{animation} on {timeline}");
    }
}

#[test]
fn only_a_run_time_dial_limits_the_paints_kept_for_its_colours() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for runtime in ["", " runtime"] {
        let design = format!("forma tints\n\ndials\n  hue: number = 295  in 0..360  step=1{runtime}\n\ntheme\n  ink = oklch(0.6 0.1 hue)\n");
        std::fs::write(dir.path().join("app.forma"), design).unwrap();
        let plan = hello_plan(dir.path(), r#"text "Title" color="ink""#);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("DialPaintsStub.kt"), runtime.is_empty());
        assert_eq!(has("text/DialPaints.kt"), !runtime.is_empty());
    }
}

#[test]
fn windows_build_links_forget_only_when_used() {
    for (action, expected) in [("forget units", true), ("units = 0", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  state units = 0 persist\n  action clear:\n    {action}\n  view:\n    text units\n"
        )).unwrap();
        let flags = Features::for_plan(&plan).link_flags;
        assert_eq!(flags.contains(&"--cfg=exact_forget"), expected);
    }
}

fn keyframe_plan(timed: bool) -> exact_plan::Plan {
    let start = if timed {
        " -exact-animation-start-time=1000"
    } else {
        ""
    };
    contract::compile(&format!(
        "keyframes show:\n  to opacity=1\ncomponent App:\n  view:\n    box animation=\"show 1s\"{start}\n"
    )).unwrap()
}

#[test]
fn timed_keyframes_select_the_clock_on_windows() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for timed in [false, true] {
        let plan = keyframe_plan(timed);
        let features = Features::for_plan(&plan);
        assert!(features.link_flags.contains(&"--cfg=exact_clock"));
        assert_eq!(
            exact_core_link::command::answer(&plan, "--has-clock"),
            Some(true)
        );
        let files = features.kotlin_sources(&root, dir.path()).unwrap();
        assert_eq!(
            files.contains(&root.join("keyframes/AnimationStart.kt")),
            timed
        );
        assert_eq!(files.contains(&root.join("AnimationStartStub.kt")), !timed);
        assert_eq!(
            features
                .link_flags
                .contains(&"--cfg=exact_android_animation_start"),
            timed
        );
    }
}

#[test]
fn timed_keyframes_require_the_clock_in_dex() {
    let exports = "00000100 T Java_exact_android_KeyframesNative_play\n\
                   00000200 T Java_exact_android_KeyframesNative_fill\n";
    for timed in [true, false] {
        let plan = keyframe_plan(timed);
        for class in [None, Some("AnimationStartKt"), Some("AnimationStartStubKt")] {
            let dex = std::iter::once("KeyframesNative")
                .chain(class)
                .map(|name| format!("exact.android.{name}"))
                .collect();
            let result = crate::hybrid_verify::jni::verify(&plan, false, &dex, exports);
            assert_eq!(
                result.is_ok(),
                class == timed.then_some("AnimationStartKt"),
                "{timed} {class:?} {result:?}"
            );
        }
    }
}

#[test]
fn windows_build_links_fixed_views_only_when_used() {
    for mark in ["", "view height=17"] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    list listStyle="none" virtualized=true height=100 estimated-item-height=20:
      {mark}
      for i in range(100) key=i:
        view height=20
"#
        ))
        .unwrap();
        let flags = Features::for_plan(&plan).link_flags;
        assert_eq!(flags.contains(&"--cfg=exact_list_marks"), !mark.is_empty());
    }
}

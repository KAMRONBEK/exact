//! Which image files and size reports a plan selects.
use super::*;

#[test]
fn only_image_sources_with_a_raster_header_select_the_data_decoder() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (source, selected) in [
        (r#""assets/photo.png""#, false),
        (r#""https://example.com/photo.png""#, false),
        (r#"" DATA:IMAGE/PNG;BASE64,AA== ""#, true),
        (r#"`data:image/webp;base64,${body}`"#, true),
    ] {
        let app = format!("component App:\n  state body = \"\"\n  view:\n    image ({source})\n");
        let plan = contract::compile(&app).unwrap();
        let files = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        for (file, expected) in [("ImageData.kt", selected), ("ImageDataStub.kt", !selected)] {
            assert_eq!(
                files.iter().any(|p| p.ends_with(file) && p.is_file()),
                expected,
                "{source} {file}"
            );
        }
    }
}

#[test]
fn images_select_natural_size_reporting_only_when_layout_needs_it() {
    let dir = tempfile::tempdir().unwrap();
    for (dimensions, needs_size) in [
        ("width=150 height=36", false),
        ("width=150 height=36 min-width=20 max-height=90", false),
        (r#"width=80 height=36 min-width="max-content""#, true),
        (r#"width=150 height=36 aspect-ratio="0 / 1""#, false),
        ("height=36 aspect-ratio=2", false),
        (r#"height=36 aspect-ratio="2 / 1""#, false),
        (r#"width="100%" aspect-ratio="3 / 4""#, false),
        (r#"width="100%" height=36"#, false),
        (r#"width="100%" height="52%" aspect-ratio="4 / 3""#, false),
        (r#"width="100%" height="52%""#, true),
        (r#"width=150 height="52%""#, true),
        (r#"width=150 height="calc(52% - 1px)""#, true),
        ("height=36", true),
        ("width=150", true),
        ("", true),
        (r#"width="auto" height=36"#, true),
        (r#"width="AUTO" height=36"#, true),
        (r#"height=36 aspect-ratio="AUTO""#, true),
        (r#"height=36 aspect-ratio="0 / 1""#, true),
        (r#"width=150 aspect-ratio="1 / 0""#, true),
        ("height=36 aspect-ratio=0", true),
        (r#"width=" min-content " height=36"#, true),
        (r#"height=36 aspect-ratio="Auto 2 / 1""#, true),
    ] {
        let body = format!("column:\n      image \"assets/logo.png\" {dimensions}");
        let plan = hello_plan(dir.path(), &body);
        let features = Features::for_plan(&plan);
        let root = crate::workspace().unwrap().join(android::KOTLIN);
        let files = features.kotlin_sources(&root, dir.path()).unwrap();
        assert_eq!(
            files.iter().any(|p| p.ends_with("ImageSizes.kt")),
            needs_size,
            "{dimensions}"
        );
        assert_eq!(
            files.iter().any(|p| p.ends_with("ImageSizesStub.kt")),
            !needs_size
        );
        assert_eq!(
            features
                .link_flags
                .contains(&"--cfg=exact_android_image_sizes"),
            needs_size
        );
        assert_eq!(
            features
                .jni_map()
                .contains("Java_exact_android_images_ImageNative_report;"),
            needs_size,
            "{dimensions}"
        );
    }
}

#[test]
fn percentage_images_only_follow_explicit_heights_in_normal_flow() {
    let root = r#"main height="100%""#;
    for (outer, container, measure) in [
        (root, "column flex=1", true),
        (root, r#"column position="absolute" top=0 bottom=0"#, true),
        (root, r#"column position="absolute" height="100%""#, true),
        (root, r#"dialog id="sheet" height="100%""#, true),
        (root, r#"column popover="auto" height="100%""#, true),
        (r#"row height=100 flex-wrap="wrap""#, "column", true),
        (r#"view height=100 display="grid""#, "column", true),
        (root, r#"column width="100%" aspect-ratio="4 / 3""#, true),
        (root, r#"column height=(fixed ? 100 : "auto")"#, true),
        (root, "column height=(fixed ? 100 : 150)", true),
        (root, r#"column height="calc(50% + 10px)""#, true),
        (root, r#"column height="100%""#, false),
        (root, "column height=100", false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state fixed = false
  view:
    {outer}:
      {container}:
        image "assets/card.jpg" width="100%" height="52%"
        text "Caption"
"#,
        ))
        .unwrap();
        assert_eq!(
            Features::for_plan(&plan)
                .link_flags
                .contains(&"--cfg=exact_android_image_sizes"),
            measure,
            "{outer} / {container}"
        );
    }
}

#[test]
fn numeric_image_expressions_skip_sizing_even_inside_loops_and_components() {
    let plan = contract::compile(
        r#"component App:
  state w = 150
  state large = false
  view:
    column:
      for i in range(50) key=i:
        image "assets/logo.png" width=(i + 1) height=36
      image "assets/logo.png" width=(w + 1) height=36
      image "assets/logo.png" width=(large ? (w + 1) : (w * 2)) height=36
      image "assets/logo.png" height=36 aspect-ratio=(large ? 2 : 3)
      Logo(width=w)
component Logo(width: number):
  view:
    image "assets/logo.png" width=(width * 2) height=36
"#,
    )
    .unwrap();
    assert!(!Features::for_plan(&plan)
        .link_flags
        .contains(&"--cfg=exact_android_image_sizes"));
}

#[test]
fn fixed_images_skip_natural_sizes_for_length_bounds() {
    let plan = contract::compile(
        r#"component App:
  state w = 100
  state gap = 2
  view:
    column:
      image "assets/logo.png" width=150 height=36 max-width=`${w}px`
      image "assets/logo.png" width=150 height=36 min-width=`calc(50% - ${gap}px)`
      image "assets/logo.png" width=150 height=36 min-height=(w > 10 ? w + 1 : w * 2)
      image "assets/logo.png" width=150 height=36 max-height=(w > 10 ? `${w}px` : "none")
"#,
    )
    .unwrap();
    assert!(!Features::for_plan(&plan)
        .link_flags
        .contains(&"--cfg=exact_android_image_sizes"));
}

#[test]
fn image_sizing_can_become_automatic() {
    for style in [
        r#"width=(fixed ? 150 : "AUTO")"#,
        "aspect-ratio=(fixed ? 2 : 0)",
        r#"width=100 max-height=(fixed ? "fit-content" : "none")"#,
        r#"width=100 min-width=`${fixed ? "min" : "max"}-content`"#,
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state fixed = true
  action flip:
    fixed = !fixed
  view:
    column:
      image "assets/logo.png" {style} height=36
      button "Toggle" press=flip
"#,
        ))
        .unwrap();
        assert!(
            Features::for_plan(&plan)
                .link_flags
                .contains(&"--cfg=exact_android_image_sizes"),
            "{style}"
        );
    }
}

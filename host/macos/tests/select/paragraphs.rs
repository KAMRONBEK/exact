use super::{select_for_plan, MacosAppConfig};

#[test]
fn word_backgrounds_link_only_for_shaped_paragraphs_that_use_them() {
    let config = MacosAppConfig::defaults_for("Board");
    for (style, colour, linked) in [
        ("balance", "red", true),
        ("balance", "", false),
        ("auto", "dot", false),
        ("balance", "dot", true),
    ] {
        let fill = if colour.is_empty() {
            String::new()
        } else {
            format!(r#" background-color="{colour}""#)
        };
        let plan = contract::compile(&format!(
            r#"theme:
  dot="-exact-platform-color(macos systemTealColor, red)"
component Board:
  view:
    text text-wrap-style="{style}":
      text "Grid"{fill}
      text " dots"
"#
        ))
        .unwrap();
        let (_, swift) = super::emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(swift.contains("class GlyphBackgrounds"), linked);
        assert_eq!(
            swift.contains("exact_snapshot_platform_paint"),
            colour == "dot"
        );
    }
}

#[test]
fn article_readers_skip_unsupported_paragraphs() {
    use exact_core_plan::{selectable_text, AdmissionHost};
    for (body, expected) in [
        ("text \"Read\"", true),
        ("scroll height=30:\n        text \"Read\"", true),
        ("text:\n        text \"Read\" font-weight=700", true),
        (
            "text:\n        time datetime=0 format=\"date-medium\":\n          text \"Unknown\"",
            false,
        ),
        ("text:\n        text \"Read\" user-select=\"none\"", false),
        ("text \"Read\" overflow-wrap=\"anywhere\"", false),
        ("text \"Read\" user-select=\"none\"", false),
    ] {
        let source =
            format!("component App:\n  view:\n    article user-select=\"text\":\n      {body}\n");
        let plan = contract::compile(&source).unwrap();
        let report = exact_core_link::DYNAMIC.admit_appkit(&plan).unwrap();
        let selected = (0..plan.nodes.len()).any(|i| {
            selectable_text::<{ u32::MAX }>(
                &plan,
                exact_plan::NodesId(i as u32),
                AdmissionHost::AppKit,
            )
        });
        assert!(report.missing.is_empty(), "{body} {:?}", report.missing);
        assert_eq!(selected, expected, "{body}");
    }
}

#[test]
fn appkit_only_groups_paragraphs_that_can_inherit_selection() {
    let config = MacosAppConfig::defaults_for("Reader");
    for (view, grouped, readers) in [
        (
            ":\n      text:\n        text \"One\"\n        text \"Two\"",
            true,
            1,
        ),
        (
            ":\n      text \"Read\" overflow-wrap=\"anywhere\"",
            false,
            0,
        ),
        (":\n      text \"Read\" user-select=\"text\"", false, 1),
        (":\n      text \"Read\" user-select=\"none\"", false, 0),
        (
            ":\n      scroll height=30:\n        text \"Read\"",
            false,
            0,
        ),
        (":\n      button \"Open\"", false, 0),
        ("", false, 0),
        (" contextmenu=mark:\n      text \"Read\"", false, 0),
    ] {
        let source = format!(
            "component App:\n  state seen = false\n  action mark:\n    seen = true\n  view:\n    column user-select=\"text\"{view}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let features = select_for_plan(&plan, &config, true);
        assert_eq!(features.selection_groups, grouped, "{view}");
        let selected = exact_core_plan::paragraph_readers::<{ u32::MAX }>(
            &plan,
            exact_core_plan::AdmissionHost::AppKit,
        );
        assert_eq!(selected.count(), readers, "{view}");
    }
}

#[test]
fn a_platform_colour_on_the_box_does_not_link_a_gradient_mixer() {
    let mut cfg = MacosAppConfig::defaults_for("Board");
    for (stop, mixes) in [("blue", false), ("dot", true)] {
        let plan = contract::compile(&format!(
            r#"theme:
  dot="-exact-platform-color(macos systemTealColor, red)"
component Board:
  view:
    box height=40 background-color="dot" background-image="linear-gradient({stop}, white)"
"#
        ))
        .unwrap();
        for uniform in [false, true] {
            cfg.uniform = uniform;
            let (_, swift) = super::emit_links(&select_for_plan(&plan, &cfg, true));
            assert_eq!(
                swift.contains("exact_apple_mix_gradient"),
                mixes,
                "uniform={uniform}"
            );
        }
    }
}

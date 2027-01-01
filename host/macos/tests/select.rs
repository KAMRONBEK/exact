use exact_macos::{
    admit_plan,
    build::{compile_app_plan, emit_links, select_for_plan},
    MacosAppConfig,
};
use std::path::Path;

#[path = "select/header.rs"]
mod header;

#[path = "select/drags.rs"]
mod drags;

#[path = "select/atoms.rs"]
mod atoms;
#[path = "select/motion.rs"]
mod motion;
#[path = "select/paragraphs.rs"]
mod paragraphs;
#[cfg(target_os = "macos")]
#[path = "select/switch_width.rs"]
mod switch_width;
#[path = "select/worlds.rs"]
mod worlds;

#[test]
fn single_archive_links_paint_order_and_its_matching_session_constructor() {
    let config = MacosAppConfig::defaults_for("badge");
    for (style, stacking) in [
        ("", false),
        (r#" position="absolute" top=0 left=0"#, true),
        (" opacity=0.5", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column position="relative":
      box height=80
      column height=40:
        text "Badge"{style}
"#
        ))
        .unwrap();
        let (selected, args) =
            exact_macos::build::preview_recipe_args(&plan, &config, true).unwrap();
        let (_, swift) = emit_links(&selected);
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_core_no_std")),
            !stacking,
            "{style}"
        );
        assert_eq!(
            swift.contains("exact_session_create_styled("),
            stacking,
            "{style}"
        );
    }
}

#[test]
fn macos_field_submit_links_on_every_archive_piece() {
    let config = MacosAppConfig::defaults_for("composer");
    let scroll = "\n      scroll height=40:\n        text \"Log\"";
    let hinted_scroll = format!(r#" title="Send"{scroll}"#);
    // Without a handler, only the inputs piece keeps the site, as before,
    // so a plan update can add one there.
    for (handler, extra, piece, post, install) in [
        (" submit=send", "", "shown", true, true),
        (" submit=send", r#" title="Send""#, "shown", true, true),
        (" submit=send", scroll, "inputs", true, true),
        ("", "", "shown", false, false),
        ("", r#" title="Send""#, "shown", true, false),
        ("", scroll, "inputs", false, false),
        ("", &hinted_scroll, "inputs", true, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state draft = ""
  state count = 0
  action send:
    count = count + 1
  view:
    column:
      input bind=draft{handler} aria-label="Draft"{extra}
      text `Count ${{count}}`
"#
        ))
        .unwrap();
        for release in [false, true] {
            let case = format!("{handler:?} {extra:?} release={release}");
            let selected = select_for_plan(&plan, &config, release);
            assert_eq!(selected.archive_plan.piece, piece, "{case}");
            let (header, links) = emit_links(&selected);
            assert_eq!(
                header.contains("install_field_submit(void *)"),
                install,
                "{case}"
            );
            assert_eq!(
                links.contains("install_field_submit(session)"),
                install,
                "{case}"
            );
            assert_eq!(
                links.contains("@inline(__always) func postAppFieldSubmit("),
                !post,
                "{case}"
            );
        }
    }
}

#[test]
fn a_slider_and_a_field_link_their_own_suggestions() {
    let config = MacosAppConfig::defaults_for("Level");
    for (marks, fields) in [(false, false), (true, false), (false, true), (true, true)] {
        let list = |used| if used { r#" list="levels""# } else { "" };
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column:
      input type="range" aria-label="Level"{}
      input aria-label="Name"{}
      datalist id="levels":
        option value="0"
        option value="100"
"#,
            list(marks),
            list(fields)
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (header, links) = emit_links(&selected);
        assert_eq!(
            header.contains("exact_snapshot_suggestion"),
            marks || fields
        );
        assert_eq!(links.contains("func sliderMarkCount("), marks);
        assert_eq!(links.contains("class MacSuggestions:"), fields);
    }
}

#[test]
fn seeded_popup_measurement_and_changing_options_are_linked_only_where_used() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/select");
    let (plan, _) = compile_app_plan(&app).unwrap();
    admit_plan(&plan, &app, false).unwrap();
    let plain = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let slider = contract::compile(
        "component App:\n  view:\n    input type=\"range\" aria-label=\"Level\"\n",
    )
    .unwrap();
    let changing = contract::compile(include_str!("select/types.contract")).unwrap();
    let grouped = contract::compile(include_str!("select/groups.contract")).unwrap();
    let config = MacosAppConfig::load(&app).unwrap();
    for release in [false, true] {
        for plan in [&changing, &grouped] {
            let (_, links) = emit_links(&select_for_plan(plan, &config, release));
            for name in ["OptionGroups", "OptionLines"] {
                let used = std::ptr::eq(plan, &grouped);
                assert!(
                    links.contains(&format!("macosHas{name}: Bool = {used}")),
                    "{name}"
                );
            }
        }
        for (plan, controls, popup, live) in [
            (&plan, true, true, false),
            (&grouped, true, true, true),
            (&changing, true, true, true),
            (&plain, false, false, false),
            (&slider, true, false, false),
        ] {
            let selected = select_for_plan(plan, &config, release);
            let (_, links) = emit_links(&selected);
            assert_eq!(links.contains("MacMenuView("), controls && !live);
            assert_eq!(links.contains("LiveSelectView("), live);
            for path in [None, Some("links.rs")] {
                let args = exact_apple_tool::build::core_archive_recipe(
                    "target",
                    &selected.archive_plan,
                    path,
                )
                .unwrap();
                let linked = |cfg: &str| args.iter().any(|a| a.contains(cfg));
                assert_eq!(linked("exact_select_control"), popup);
                assert_eq!(linked("exact_live_options"), live);
            }
        }
    }
}

fn opened(source: &str) -> (exact_core_engine::CoreEngine, exact_scene::Snapshot) {
    use exact_core_engine::{CoreEngine, HostInputs};
    use exact_engine_api::{Engine, Metrics, StyledPlatform, Viewport};

    struct Measure;
    impl StyledPlatform for Measure {
        fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
            let chars: usize = r.runs.iter().map(|run| run.text.chars().count()).sum();
            Metrics::new(chars as f32 * 8., 16., 12.)
        }
    }
    let host = HostInputs {
        viewport: Viewport {
            width: 360.,
            height: 400.,
            font: 16.,
        },
        platform: Box::new(Measure),
        column: exact_core_plan::StyleColumn::Web,
    };
    let mut engine = CoreEngine::new(&contract::compile(source).unwrap(), 1, host).unwrap();
    engine.open("/").unwrap();
    let mut scene = exact_scene::Snapshot::default();
    present(&mut engine, &mut scene);
    (engine, scene)
}

fn present(engine: &mut exact_core_engine::CoreEngine, scene: &mut exact_scene::Snapshot) {
    use exact_engine_api::{Acknowledgement, Engine, Verdict};
    let revision = engine.take_revision().unwrap().unwrap();
    scene.apply(&revision).unwrap();
    let h = revision.header;
    let shown = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
}

#[test]
fn pickup_choices_keep_distinct_values_and_follow_the_hours() {
    use exact_engine_api::{Engine, Event, Verdict};
    use exact_scene::{flag, Snapshot, Text};

    let (mut engine, mut scene) = opened(include_str!("select/app.contract"));
    let named = |label: &str| {
        scene
            .reading_order()
            .into_iter()
            .find(|&id| scene.name(id).as_deref() == Some(label))
            .unwrap()
    };
    let popup = named("Pickup");
    let hours = named("Hours");
    let park = named("park");
    for option in [named("west"), named("east")] {
        assert_eq!(scene.parent(option), Some(popup));
        assert_eq!(scene.row::<Text>(option).unwrap().1, "Library");
    }
    let disabled = |scene: &Snapshot| scene.item(park).unwrap().node.flags & flag::DISABLED != 0;
    assert!(disabled(&scene));
    assert_eq!(engine.post(Event::Press { node: hours }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    present(&mut engine, &mut scene);
    assert!(!disabled(&scene));
    assert_eq!(scene.row::<Text>(park).unwrap().1, "Park open");
}

#[test]
fn grouped_options_reach_the_scene_with_their_headings_and_lines() {
    use exact_scene::Text;
    let (_, scene) = opened(include_str!("select/groups.contract"));
    let select = (scene.reading_order().into_iter())
        .find(|&id| scene.name(id).as_deref() == Some("Note type"))
        .unwrap();
    let text = |id| scene.row::<Text>(id).map_or("", |(_, text)| text);
    let children = |id| scene.item(id).unwrap().children.clone();
    let shown: Vec<_> = (children(select).into_iter())
        .map(|id| (scene.name(id).unwrap_or_default(), text(id), children(id)))
        .collect();
    let [(installed, _, two), (any, title, none), (suggested, _, lines)] = &shown[..] else {
        panic!("{shown:?}");
    };
    assert_eq!((&**installed, &**suggested), ("Installed", "Suggested"));
    assert_eq!((&**any, *title, none.len()), ("any", "Any", 0));
    let texts = |ids: &[u32]| ids.iter().map(|&id| text(id)).collect::<Vec<_>>();
    assert_eq!(texts(two), ["Basic", "Cloze"]);
    assert_eq!(texts(lines)[1], "Listening\t\nA transcript on the front");
    assert!(lines.iter().all(|&id| children(id).is_empty()));
}

#[test]
fn a_field_without_a_value_links_the_flags_that_say_so() {
    let config = MacosAppConfig::defaults_for("Draft");
    for (attrs, needed) in [
        ("value=note input=hear", false),
        ("input=hear", true),
        ("", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state note = \"\"\n  action hear(value: string):\n    note = value\n  view:\n    input aria-label=\"Note\" {attrs}\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.native_hints, needed, "{attrs}");
    }
}

#[test]
fn only_an_inspector_plan_links_the_native_split() {
    let config = MacosAppConfig::defaults_for("Window");
    let source = include_str!("mail/inspector.contract");
    let plain = source.replace(" navigationInspector=true", "");
    let static_panel = source
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("list ") {
                "            column:".to_owned()
            } else {
                line.replace(r#" navigationScroll="info-list""#, "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let single = source.replace(r#" navigationSplit="split""#, "");
    for (source, inspector, scroll) in [
        (source, true, true),
        (plain.as_str(), false, true),
        (single.as_str(), false, true),
        (static_panel.as_str(), true, false),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut selected = select_for_plan(&plan, &config, false);
        for worker in [false, true] {
            selected.worker_engine = worker;
            let (_, links) = emit_links(&selected);
            assert!(links.contains("final class MacRouteSheet"));
            assert_eq!(links.contains("NSSplitViewController"), inspector);
            assert_eq!(selected.scroll, scroll);
            assert_eq!(links.contains("func saveMacInspectorReader("), inspector);
            assert_eq!(
                links.contains("scroll.inspectorReader.beforeResize("),
                inspector && scroll
            );
            assert_eq!(
                links.contains("exact_worker_attach_inspector"),
                inspector && worker
            );
            assert_eq!(
                links.contains("exact_worker_inspector_column"),
                inspector && worker
            );
            assert_eq!(
                links.contains("exact_worker_update_column"),
                inspector && worker
            );
        }
    }
}

#[test]
fn sharing_requires_an_appkit_picker_only_when_used() {
    let app = tempfile::tempdir().unwrap();
    let plan = contract::compile(
        r##"component App:
  action sendPicture:
    share(title="Mountain", text="Look", url="https://example.org/", files=["#hero"])
  view:
    column:
      text "Photo" id="hero"
      button press=sendPicture:
        text "Send"
"##,
    )
    .unwrap();
    admit_plan(&plan, app.path(), false).unwrap();
    let plain = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    exact_core_link::emit_uikit(&plan, true, true, true, true).unwrap();
    assert!(exact_core_link::emit_native(&plan, true, true, true, true)
        .unwrap_err()
        .contains("command.share"));
    let rich = contract::compile(
        "component App:\n  action send:\n    share(text=\"Hi\", html=\"<b>Hi</b>\")\n  view:\n    button \"Send\" press=send\n",
    )
    .unwrap();
    let sent = contract::compile(
        "component App:\n  mutation outcome as shape string\n  action send:\n    send outcome = share(url=\"https://example.org/\")\n  view:\n    button \"Send\" press=send\n",
    )
    .unwrap();
    admit_plan(&sent, app.path(), false).unwrap();
    let links = exact_core_link::emit_uikit(&sent, true, true, true, true).unwrap();
    assert!(links.contains("exact_core_plan::CALL_SENDS"));
    let export = contract::compile(
        r#"component App:
  action send:
    share(files=["app:/data/words.csv"])
  view:
    button "Send" press=send
"#,
    )
    .unwrap();
    let report = contract::compile(
        "component App:\n  view:\n    template id=\"report\" width=360:\n      text \"Today\"\n",
    )
    .unwrap();
    admit_plan(&report, app.path(), false).unwrap();
    assert!(admit_plan(&report, app.path(), true)
        .unwrap_err()
        .iter()
        .any(|error| error.key.as_deref() == Some("node.template")));
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Report","id":"org.example.report"},"renderer":"uniform"}"#,
    )
    .unwrap();
    admit_plan(&report, app.path(), false).unwrap();
    let chosen = contract::compile(include_str!("mail/share.contract")).unwrap();
    let policies = exact_core_plan::presentation::resolve_for(
        &chosen,
        None,
        exact_core_plan::AdmissionHost::AppKit,
    );
    assert!(policies.iter().any(|(_, row)| row.grouped_edges == 2 << 14));
    let toolbar = contract::compile(include_str!("mail/share-toolbar.contract")).unwrap();
    let config = MacosAppConfig::defaults_for("Share");
    for release in [false, true] {
        for (plan, expected, html, anchor, preview, answers, files) in [
            (&plan, true, false, false, false, false, false),
            (&plain, false, false, false, false, false, false),
            (&rich, true, true, false, false, false, false),
            (&sent, true, false, false, false, true, false),
            (&export, true, false, false, false, false, true),
            (&chosen, true, true, false, true, true, true),
            (&toolbar, true, false, true, false, false, false),
        ] {
            let selected = select_for_plan(plan, &config, release);
            assert_eq!(selected.archive_plan.share_html, html);
            assert_eq!(selected.archive_plan.share_preview, preview);
            let (_, swift) = emit_links(&selected);
            assert_eq!(swift.contains("NSSharingServicePicker"), expected);
            assert_eq!(
                swift.contains("func macTemplatePixels("),
                std::ptr::eq(plan, &chosen)
            );
            assert_eq!(selected.archive_plan.share_files, files);
            assert_eq!(swift.contains("class ShareCopies"), files);
            assert_eq!(swift.contains("didFailToShareItems"), answers || files);
            assert_eq!(swift.contains("registerDataRepresentation"), html);
            assert_eq!(swift.contains("if kind == 105"), preview);
            assert_eq!(swift.contains("toolbar.delegate is MacToolbarHost"), anchor);
        }
    }
}

#[test]
fn linear_background_uses_native_paint_and_refuses_unrepresented_stops() {
    let config = MacosAppConfig::defaults_for("Cards");
    for (css, accepted, selected) in [
        ("linear-gradient(to top, rgba(0,0,0,0.8) 0%, transparent 50%)", true,true),
        ("linear-gradient(30deg, light-dark(red, blue), white, black)",true,true),
        ("none",true,false),
        ("linear-gradient(red 5px, green)",true,true),
        ("linear-gradient(AccentColor, green)",false,false),
        ("linear-gradient(red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue,red,blue)",false,false),
        ("conic-gradient(red, green)",true,true),
        ("radial-gradient(red, green)",true,true),
        ("linear-gradient(red, green), linear-gradient(red, blue)",true,true),
        ("radial-gradient(red, green), repeating-linear-gradient(red, blue 9%)",true,true),
    ] {
        let source = format!("component App:\n  view:\n    view width=120 height=60 background-image=\"{css}\"\n");
        let plan = contract::compile(&source).unwrap();
        let report = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web).admit_appkit(&plan).unwrap();
        assert_eq!(report.missing.is_empty(),accepted,"{css}: {:?}",report.missing);
        if !accepted { continue; }
        let layers = selected && !css.starts_with("linear")
            || css.contains("px")
            || css.matches("-gradient(").count() > 1;
        for release in [false,true] {
            let features = select_for_plan(&plan,&config,release);
            let (_,links) = emit_links(&features);
            assert_eq!(links.contains("CAGradientLayer"),selected,"{css}");
            assert_eq!(links.contains("layer.type = "),layers,"{css}");
            if selected { assert!(features.native_hints); }
        }
    }
}

#[test]
fn textarea_selection_links_only_for_an_observed_editor() {
    let config = MacosAppConfig::defaults_for("Draft");
    for handler in [
        "",
        "selectionchange=moved",
        "compositionend=confirmed",
        "compositionstart=confirmed",
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state report = ""
  action moved(e: InputEvent):
    report = e.value
  action confirmed(value: string, e: CompositionEvent):
    report = e.data
  view:
    textarea aria-label="Draft" {handler}
"#
        ))
        .unwrap();
        exact_core_link::admit_ios(&plan, false).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, links) = emit_links(&selected);
        let completion = handler.starts_with("composition");
        let start = handler.starts_with("compositionstart");
        assert_eq!(links.contains("class MacComposition:"), completion);
        assert_eq!(links.contains("struct MacComposition {"), !completion);
        assert_eq!(links.contains("struct ComposedDraft"), start);
        assert_eq!(
            selected.field_selection,
            handler.starts_with("selectionchange")
        );
        if !handler.is_empty() {
            assert!(selected.native_hints && selected.captured.is_some_and(|c| c.shown));
        }
    }
}

#[test]
fn selectable_paragraph_only_links_the_native_reader_when_needed() {
    let config = MacosAppConfig::defaults_for("Reader");
    for (view, on, linked) in [
        (
            r#"text "Read" markup="markdown" user-select="text" data-markdown-links="true""#,
            true,
            true,
        ),
        (
            r#"text "Read" markup="markdown" user-select="text" data-markdown-links="false""#,
            true,
            false,
        ),
        (
            r#"text "Read" markup="markdown" user-select="text" data-topic="map""#,
            true,
            false,
        ),
        (
            "article user-select=\"text\":\n      text \"First\"\n      text \"Last\"",
            true,
            false,
        ),
        (
            r#"article user-select="text":
      text "[Read](https://example.org)" markup="markdown" data-markdown-links="true""#,
            true,
            true,
        ),
        (
            "row user-select=\"text\":\n      text \"First\"\n      text \"Last\"",
            true,
            false,
        ),
        (
            r#"row user-select="text":
      text "[Read](https://example.org)" markup="markdown" data-markdown-links="true""#,
            true,
            true,
        ),
        (r#"text "Read" user-select="none""#, false, false),
        (r#"text "Read" user-select="text""#, true, false),
        (r#"text "Read" tabindex=0 user-select="none""#, false, false),
        (
            "column user-select=\"none\":\n      button:\n        text \"Go\"",
            false,
            false,
        ),
    ] {
        let source = format!("component App:\n  view:\n    {view}\n");
        let plan = contract::compile(&source).unwrap();
        let report = exact_core_link::DYNAMIC.admit_appkit(&plan).unwrap();
        assert!(report.missing.is_empty(), "{view}: {:?}", report.missing);
        for release in [false, true] {
            let features = select_for_plan(&plan, &config, release);
            let (_, links) = emit_links(&features);
            assert_eq!(
                links.contains("class MacParagraph: MacParagraphBase"),
                on,
                "{view}"
            );
            assert_eq!(links.contains("text.enabledTextCheckingTypes = 0"), on);
            assert_eq!(links.contains("func replaceParagraph("), on, "{view}");
            assert_eq!(
                links.contains("func accessibilitySharedTextUIElements("),
                view.starts_with("article "),
                "{view}"
            );
            assert_eq!(
                links.contains("class MacGroupReader"),
                view.starts_with("row "),
                "{view}"
            );
            assert_eq!(links.contains("struct ParagraphLinks:"), on, "{view}");
            assert_eq!(
                links.contains("SceneTable.paragraphlinks"),
                linked,
                "{view}"
            );
            assert_eq!(links.contains("content.textStorage = NSTextStorage("), on);
            if on {
                assert!(features.native_hints);
            }
        }
    }
}

#[test]
fn mac_inline_runs_link_for_text_containers_and_markdown_readers() {
    let config = MacosAppConfig::defaults_for("Inline");
    for (view, expected) in [
        ("column:\n      text \"A\"\n      text \"B\"", false),
        ("text:\n      text \"A\"\n      text \"B\"", true),
        (r#"text "A" href="https://example.test/""#, false),
        (
            "text:\n      text \"A\" href=\"https://example.test/\"\n      text \"B\"",
            true,
        ),
        (r#"text "**Updated**" markup="markdown""#, true),
        (r#"text "Today" markup="none""#, false),
        ("text \"A\" background-color=\"red\"", false),
        ("text background-color=\"red\":\n      text \"A\"", true),
        (
            "text:\n      text background-color=\"red\":\n        text \"A\"",
            true,
        ),
        ("text:\n      Pill()", true),
        (
            "text:\n      text \"A\" role=\"link\" press=go\n      text \"B\"",
            true,
        ),
        (
            "text:\n      text \"A\" role=\"link\"\n      text \"B\"",
            true,
        ),
        (r#"text "A" role="link" press=go"#, false),
    ] {
        let source = format!("component App:\n  state n = 0\n  action go:\n    n = n + 1\n  view:\n    {view}\ncomponent Pill:\n  view:\n    text \"A\" background-color=\"red\"\n");
        let plan = contract::compile(&source).unwrap();
        for release in [false, true] {
            let features = select_for_plan(&plan, &config, release);
            assert_eq!(features.inline_paragraphs, expected);
            if view.contains("role=") {
                assert_eq!(features.native_hints, view.contains("press=go"), "{view}");
            }
            let reader = view.contains("markdown");
            assert_eq!(features.archive_plan.markdown_runs, reader);
            if reader {
                assert!(features.native_hints && features.font_families && !features.no_std);
            }
            let (_, links) = emit_links(&features);
            assert_eq!(
                links.contains(include_str!("../../../apple/scene/MarkdownWire.swift")),
                reader
            );
            assert_eq!(
                links.contains(include_str!("../swift/MarkdownRuns.swift")),
                reader
            );
            assert_eq!(
                links.contains(include_str!("../swift/InlineLinks.swift")),
                expected && (view.contains("href=") || view.contains("press=go")),
                "{view}"
            );
            assert_eq!(
                links.contains(include_str!("../swift/InlineRuns.swift")),
                expected
            );
            assert_eq!(
                links.contains(include_str!("../swift/InlinePills.swift")),
                view.contains(":\n      text background") || view.contains("Pill()"),
                "{view}"
            );
        }
    }
}

#[test]
fn tooltips_on_inline_links_link_for_a_titled_link_beside_runs() {
    let config = MacosAppConfig::defaults_for("Inline");
    let link = r#"text "A" href="https://example.test/""#;
    let role = r#"text "A" role="link" press=go"#;
    for (view, expected) in [
        (format!("text:\n      {link} title=\"More\"\n      text \"B\""), true),
        (format!("text:\n      {role} title=\"More\"\n      text \"B\""), true),
        (format!("text:\n      {link}\n      text \"B\""), false),
        (format!("column:\n      text \"B\" title=\"More\"\n      text:\n        {link}\n        text \"C\""), false),
        (format!("{link} title=\"More\""), false),
    ] {
        let plan = contract::compile(&format!("component App:\n  state n = 0\n  action go:\n    n = n + 1\n  view:\n    {view}\n")).unwrap();
        for release in [false, true] {
            let (_, links) = emit_links(&select_for_plan(&plan, &config, release));
            let tooltips = include_str!("../swift/InlineToolTips.swift");
            assert_eq!(links.contains(tooltips), expected, "{view}");
        }
    }
}

#[test]
fn image_results_link_only_the_events_the_image_reads() {
    let config =
        MacosAppConfig::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/select")).unwrap();
    for (handlers, parameter) in [
        ("", ""),
        ("load=loaded", ""),
        ("load=loaded", "(e: ImageLoadEvent)"),
        ("error=failed", ""),
        ("load=loaded error=failed", ""),
    ] {
        let source = format!(
            r#"component App:
  state status = ""
  action loaded{parameter}:
    status = "loaded"
  action failed(message: string):
    status = message
  view:
    column:
      image "assets/sample.png" {handlers}
      text status
"#
        );
        let plan = contract::compile(source.trim_end()).unwrap();
        for release in [true, false] {
            let selected = select_for_plan(&plan, &config, release);
            let (_, swift) = emit_links(&selected);
            let reads = !parameter.is_empty();
            assert_eq!(
                selected
                    .archive_plan
                    .product_rustflags()
                    .contains(&"exact_load_sizes"),
                reads
            );
            assert_eq!(swift.contains("let size: CGSize?"), reads);
            assert_eq!(swift.contains("class ImageLoadHost"), !handlers.is_empty());
            assert_eq!(
                swift.contains("scene.sideText(id, .imagesource)"),
                !handlers.is_empty()
            );
            assert_eq!(
                swift.contains("ImageLoadResult(.load,"),
                handlers.contains("load=")
            );
            assert_eq!(
                swift.contains("ImageLoadResult(.imageerror,"),
                handlers.contains("error=")
            );
            if !handlers.is_empty() {
                assert!(selected.native_hints && selected.captured.unwrap().shown);
            }
        }
    }
}

#[test]
fn seeded_bound_vector_shapes_select_bound_path_only_when_used() {
    let vectors = include_str!("../swift/Vectors.swift");
    assert!(vectors.contains("guard key != drawing else { return }"));
    let outline = vectors
        .split_once("func setOutline(")
        .unwrap()
        .1
        .split("func setPath(")
        .next()
        .unwrap();
    assert!(outline.contains("bindings[node, default: BoundShape()].path = path"));
    assert!(outline.contains("layer.path = path"));
    let path = vectors.split_once("func setPath(").unwrap().1;
    assert!(path
        .split("func setRadius(")
        .next()
        .unwrap()
        .contains("setOutline(node, CGMutablePath())"));
    let cfg = MacosAppConfig::defaults_for("Icons");
    let dir = tempfile::tempdir().unwrap();

    let owned = contract::compile(include_str!("bound_vectors.contract")).unwrap();
    let mapped = exact_plan::input::PlanInput::decode_mapped::<{ exact_plan::table_id::ALL_MASK }>(
        owned.encode().leak(),
    )
    .unwrap();
    let bound_plan = mapped.plan();
    assert_eq!(
        exact_vector::bake_uikit(bound_plan).unwrap(),
        exact_vector::bake_uikit(&owned).unwrap()
    );
    admit_plan(bound_plan, dir.path(), false).unwrap();
    for release in [false, true] {
        let (selected, args) =
            exact_macos::build::preview_recipe_args(bound_plan, &cfg, release).unwrap();
        assert!(selected.vectors);
        assert!(selected.archive_plan.bound_path);
        assert!(
            args.iter().any(|a| a.contains("exact_bound_path")),
            "bound vector path must enable --cfg exact_bound_path: {args:?}"
        );
        let emit = if release {
            exact_core_link::emit_appkit
        } else {
            exact_core_link::emit_appkit_development
        };
        emit(
            bound_plan,
            selected.archive_plan.images,
            selected.archive_plan.tier2,
            selected.native_hints,
            selected.scene_admission,
        )
        .unwrap();
        let (_, links) = emit_links(&selected);
        assert!(links.contains("SceneTable.vectorpaint.rawValue"));
        assert!(links.contains("val.stroke_width"));
        assert!(links.contains("val.stroke_opacity"));
        assert!(links.contains("val.radius"));
    }
    for bake in [exact_vector::bake, exact_vector::bake_android] {
        assert_eq!(bake(bound_plan), exact_vector::bake_appkit(bound_plan));
    }

    let static_plan = contract::compile(
        r#"component App:
  view:
    svg width=24 height=24 viewBox="0 0 24 24":
      path d="M0 0 L24 24" stroke-width=2 stroke="currentColor" fill="none"
"#,
    )
    .unwrap();
    let (sel_static, args_static) =
        exact_macos::build::preview_recipe_args(&static_plan, &cfg, true).unwrap();
    assert!(sel_static.vectors);
    let (_, links) = emit_links(&sel_static);
    assert!(!links.contains("SceneTable.vectorpaint.rawValue"));
    assert!(!links.contains("val.radius"));
    assert!(!sel_static.archive_plan.bound_path);
    assert!(
        !args_static.iter().any(|a| a.contains("exact_bound_path")),
        "static svg must not pass exact_bound_path: {args_static:?}"
    );
    assert_eq!(
        exact_vector::bake_uikit(&static_plan).unwrap(),
        exact_vector::bake(&static_plan).unwrap()
    );

    let metric_plan = contract::compile(
        r#"component App:
  state w = 2
  state rad = 5
  view:
    svg width=24 height=24 viewBox="0 0 24 24":
      circle cx=12 cy=12 r=rad stroke-width=w stroke="currentColor" fill="none"
"#,
    )
    .unwrap();
    let (sel_metric, args_metric) =
        exact_macos::build::preview_recipe_args(&metric_plan, &cfg, true).unwrap();
    assert!(sel_metric.vectors);
    let (_, links) = emit_links(&sel_metric);
    assert!(!links.contains("SceneTable.vectorpaint.rawValue"));
    assert!(links.contains("val.radius"));
    assert!(!sel_metric.archive_plan.bound_path);
    assert!(!args_metric.iter().any(|a| a.contains("exact_bound_path")));
    assert!(exact_vector::bake_uikit(&metric_plan).is_ok());
    exact_core_link::emit_appkit(
        &metric_plan,
        sel_metric.archive_plan.images,
        sel_metric.archive_plan.tier2,
        sel_metric.native_hints,
        sel_metric.scene_admission,
    )
    .unwrap();

    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let sel_hello = select_for_plan(&hello, &cfg, true);
    assert!(!sel_hello.vectors && !sel_hello.archive_plan.bound_path);
    let (_, links_hello) = emit_links(&sel_hello);
    assert!(!links_hello.contains("SceneTable.vectorpaint"));
}

#[test]
fn seeded_appkit_sheet_check_and_build_agree_on_every_branch() {
    let app = tempfile::tempdir().unwrap();
    let config = MacosAppConfig::defaults_for("Sheets");
    let plan = contract::compile(include_str!("mail/fullscreen.contract")).unwrap();
    let check = |plan: &exact_plan::Plan, expected: bool| {
        let report = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Web)
            .admit_appkit(plan)
            .unwrap();
        assert_eq!(report.missing.is_empty(), expected, "{:?}", report.missing);
        let result = admit_plan(plan, app.path(), false);
        assert_eq!(result.is_ok(), expected, "{result:?}");
        for release in [false, true] {
            let selected = select_for_plan(plan, &config, release);
            assert!(selected.dialogs && selected.native_hints);
            let emit = if release {
                exact_core_link::emit_appkit
            } else {
                exact_core_link::emit_appkit_development
            };
            let result = emit(
                plan,
                selected.archive_plan.images,
                selected.archive_plan.tier2,
                selected.native_hints,
                selected.scene_admission,
            );
            assert_eq!(result.is_ok(), expected, "{:?}", result.err());
        }
    };
    check(&plan, true);
    for (valid, invalid) in [("75% large", "101%"), ("visible", "shown")] {
        let mut bad = plan.clone();
        let index = bad.strings.iter().position(|s| s == valid).unwrap();
        bad.strings.set(index, invalid);
        check(&bad, false);
    }
    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let selected = select_for_plan(&hello, &config, true);
    assert!(!selected.dialogs);
    let (_, swift) = emit_links(&selected);
    assert!(!swift.contains("dialogAttributes("));
    assert!(!swift.contains("MacSheetHeight"));
}

#[test]
fn only_an_app_with_controls_links_the_first_click() {
    let config = MacosAppConfig::defaults_for("Click");
    for (view, linked) in [
        ("text \"Hello\"", false),
        ("column cursor=\"pointer\" width=10 height=10", false),
        ("button \"Go\"", true),
        (r#"button "Good" -exact-accepts-first-click=false"#, true),
        (r#"button "Good" -exact-accepts-first-click=true"#, true),
        ("text \"Go\" href=\"\"", false),
        ("text \"Go\" href=\"https://example.test/\"", true),
        ("text \"Go\" role=\"button\" press=go", true),
        ("column role=\"button\" aria-label=\"Go\" press=go", true),
    ] {
        let source = format!(
            "component App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    {view}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("acceptsFirstMouse"), linked, "{view}");
        let policy = view.contains("-exact-accepts-first-click");
        assert_eq!(selected.archive_plan.mac_first_click, policy, "{view}");
        assert_eq!(links.contains("hints.flags & 16"), policy, "{view}");
    }
}

#[test]
fn only_a_plan_that_cuts_a_line_in_its_middle_says_so() {
    let config = MacosAppConfig::defaults_for("Middle");
    for (cut, middle) in [("ellipsis", false), ("-exact-middle", true)] {
        let source = format!(
            "component App:\n  view:\n    text \"01.pdf\" white-space=\"nowrap\" text-overflow=\"{cut}\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        let says = format!("macosHasMiddleEllipsis: Bool = {middle}");
        assert!(links.contains(&says), "{cut}");
    }
}

#[test]
fn only_a_plan_with_room_between_lines_links_it() {
    let config = MacosAppConfig::defaults_for("Room");
    for (height, room, leading) in [
        ("1.5", false, false),
        ("\"-exact-gap(4px)\"", true, false),
        ("\"-exact-tight\"", false, true),
        ("\"-exact-loose\"", false, true),
    ] {
        let source = format!("component App:\n  view:\n    text \"One\" line-height={height}\n");
        let plan = contract::compile(&source).unwrap();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(links.contains("func lineBits("), room, "{height}");
        assert_eq!(links.contains("func fontLine("), leading, "{height}");
    }
}

#[test]
fn only_a_frame_reader_links_the_zero_counts_in_a_release() {
    let config = MacosAppConfig::defaults_for("Clock");
    let clock = "component App:\n  resource wall = exactTime()\n  view:\n    text wall.timeZone\n";
    let frames = "type Frames = { late: number }\ncomponent App:\n  resource frames = exactFrames() as shape Frames\n  view:\n    text `${frames.late}`\n";
    for (source, reads) in [(clock, false), (frames, true)] {
        let plan = contract::compile(source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let flags = selected.archive_plan.product_rustflags();
        assert_eq!(flags.contains(&"exact_zero_frames"), reads);
        assert!(!flags.contains(&"exact_frame_counts"));
    }
}

#[test]
fn wall_clock_follows_the_resource_even_without_a_timer() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/select");
    let config = MacosAppConfig::load(&app).unwrap();
    for source in [
        "component App:\n  resource wall = exactTime()\n  view:\n    text wall.timeZone\n",
        "component App:\n  view:\n    text \"Hello\"\n",
    ] {
        let plan = contract::compile(source).unwrap();
        admit_plan(&plan, &app, false).unwrap();
        for release in [true, false] {
            let mut selected = select_for_plan(&plan, &config, release);
            let enabled = !plan.resources.is_empty();
            let (header, links) = emit_links(&selected);
            assert_eq!(selected.archive_plan.wall_clock, enabled);
            assert_eq!(header.contains("exact_session_refresh_wall_clock"), enabled);
            for event in [
                "didWakeNotification",
                "NSSystemTimeZoneDidChange",
                "NSSystemClockDidChange",
            ] {
                assert_eq!(links.contains(event), enabled);
            }
            assert_eq!(links.contains("observeWallClock(host)"), enabled);
            for path in [None, Some("links.rs")] {
                let recipe = exact_apple_tool::build::core_archive_recipe(
                    "target",
                    &selected.archive_plan,
                    path,
                )
                .unwrap();
                assert_eq!(
                    recipe.iter().any(|a| a.contains("exact_wall_clock")),
                    enabled
                );
            }
            selected.worker_engine = true;
            let (header, _) = emit_links(&selected);
            assert_eq!(header.contains("exact_worker_refresh_wall_clock"), enabled);
            assert!(!header.contains("exact_session_refresh_wall_clock"));
            selected.worker_engine = false;
            selected.origin = true;
            let (header, _) = emit_links(&selected);
            assert_eq!(
                header.contains("exact_origin_view_refresh_wall_clock"),
                enabled
            );
            assert!(!header.contains("exact_session_refresh_wall_clock"));
        }
    }
}

#[test]
fn dialog_owner_does_not_require_a_router_or_programmatic_commands() {
    let config = MacosAppConfig::defaults_for("Review");
    for (role, sheet) in [("", true), ("role=\"alertdialog\"", false)] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Ask" commandfor="sheet" command="show-modal"
      dialog id="sheet" {role}:
        text "Content"
        button "Done" commandfor="sheet" command="close"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(!selected.router && !selected.dialog_commands);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("let exact_session_update_owner ="), sheet);
        assert_eq!(links.contains("final class AppRoutePane"), sheet);
        assert!(!links.contains("class MacRouteSheet"));
        assert!(!links.contains("func attachRoute("));
    }
}

#[test]
fn alerts_link_only_the_requested_severity_and_quit_policy() {
    let config = MacosAppConfig::defaults_for("Quit");
    for (word, critical, quit) in [
        ("", false, false),
        (r#"-exact-severity="critical""#, true, false),
        ("-exact-prevents-app-termination=false", false, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column:
      button "Quit" commandfor="lost" command="show-modal"
      dialog id="lost" role="alertdialog" aria-label="Quit?" {word}:
        text "The last save failed."
        button "Cancel" commandfor="lost" command="close"
"#
        ))
        .unwrap();
        for release in [false, true] {
            let (_, swift) = emit_links(&select_for_plan(&plan, &config, release));
            assert_eq!(
                swift.contains("preventsApplicationTerminationWhenModal"),
                quit,
                "{word}"
            );
            assert_eq!(swift.contains("critical: (snapshot"), critical, "{word}");
        }
    }
}

#[test]
fn only_a_picture_in_an_alert_links_the_icon_of_alerts() {
    let config = MacosAppConfig::defaults_for("Decks");
    let page = r#"component App:
  view:
    column:
      image "symbol:delete" alt=""
      button "Delete" commandfor="ask" command="show-modal"
      dialog id="ask" role="alertdialog" aria-label="Delete?":
        text "This can't be undone."
        button "Cancel" commandfor="ask" command="close"
"#;
    let text = "        text \"This";
    let picture = format!("        image \"symbol:delete\" alt=\"\"\n{text}");
    for (page, icon) in [
        (page.to_owned(), false),
        (page.replace(text, &picture), true),
    ] {
        let plan = contract::compile(&page).unwrap();
        for release in [false, true] {
            let (_, swift) = emit_links(&select_for_plan(&plan, &config, release));
            assert_eq!(swift.contains("alert.icon = "), icon);
        }
    }
}

#[test]
fn only_a_window_region_links_the_drag_of_its_window() {
    let config = MacosAppConfig::defaults_for("Player");
    for (word, drags) in [("", false), (r#"app-region="drag""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column {word}:\n      text \"Episode one\"\n"
        ))
        .unwrap();
        for release in [false, true] {
            let (_, swift) = emit_links(&select_for_plan(&plan, &config, release));
            assert_eq!(swift.contains("performDrag(with: event)"), drags, "{word}");
        }
    }
}

#[test]
fn macos_only_show_file_links_quick_look() {
    let config = MacosAppConfig::defaults_for("Plans");
    for (command, shows) in [
        ("openURL(\"https://example.org/\")", false),
        (r#"showFile("app:/data/plan.pdf", title="Plan")"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  action open:\n    {command}\n  view:\n    button \"Open\" press=open\n"
        )).unwrap();
        for release in [true, false] {
            let (links, args) =
                exact_macos::build::preview_recipe_args(&plan, &config, release).unwrap();
            assert_eq!(args.iter().any(|a| a.contains("exact_show_file")), shows);
            assert_eq!(emit_links(&links).1.contains("import QuickLookUI"), shows);
            assert!(links.host_commands);
        }
    }
}

#[test]
fn only_a_callable_text_export_links_the_panel_and_the_native_press() {
    let config = MacosAppConfig::defaults_for("Exporter");
    let action = r#"  action save:
    saveFile("note", text="Tea", suggestedName="Tea.md")
"#;
    for (declaration, view, selected) in [
        ("", r#"text "saveFile""#, false),
        (action, r#"text "Draft""#, false),
        (action, r#"button "Save" press=save"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n{declaration}  view:\n    {view}\n"
        ))
        .unwrap();
        for release in [false, true] {
            let (links, args) =
                exact_macos::build::preview_recipe_args(&plan, &config, release).unwrap();
            let (_, swift) = emit_links(&links);
            assert_eq!(links.archive_plan.mac_text_export, selected);
            assert_eq!(
                args.iter().any(|s| s.contains("exact_mac_export_check")),
                !declaration.is_empty(),
                "the bundled plan checker must recognize even unbound actions"
            );
            assert_eq!(links.host_commands, selected);
            assert_eq!(
                args.iter().any(|s| s.contains("exact_mac_text_export")),
                selected
            );
            assert_eq!(swift.contains("NSSavePanel()"), selected);
            if selected {
                assert!(links.native_events && links.captured.is_some_and(|c| c.shown));
                assert!(exact_core_link::admit_ios(&plan, false).is_err());
            }
        }
    }
}

#[test]
fn admit_appkit_matches_emit_appkit_and_tracks_svg_rect_dimensions() {
    let gradient = contract::compile(
        r##"component App:
  view:
    view width=80 height=40 background-image="linear-gradient(#ff0000, #0000ff)"
"##,
    )
    .unwrap();
    for native in [false, true] {
        assert_eq!(
            exact_core_link::admit_appkit(&gradient, false, native, false),
            exact_core_link::emit_appkit(&gradient, false, false, native, false).map(drop)
        );
    }
    assert!(exact_core_link::admit_appkit(&gradient, false, false, false).is_err());
    let svg = contract::compile(
        r##"component App:
  state wide = false
  view:
    svg width=100 height=40 viewBox="0 0 100 40":
      rect x=0 y=0 width=(wide ? 80 : 40) height=(wide ? 30 : 20) fill="#336699"
"##,
    )
    .unwrap();
    let emitted = exact_core_link::emit_appkit(&svg, true, false, true, false).unwrap();
    assert!(exact_core_link::admit_appkit(&svg, true, true, false).is_ok());
    let (w, h) = (
        exact_schema::StyleId::Width as u16,
        exact_schema::StyleId::Height as u16,
    );
    assert!(
        emitted.contains(&format!("bound_edges: &[{w}, {h}]"))
            || emitted.contains(&format!("bound_edges: &[{h}, {w}]"))
    );
}

#[test]
fn only_an_app_that_follows_the_regional_settings_samples_them() {
    let app = tempfile::tempdir().unwrap();
    let strings = app.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    std::fs::write(strings.join("en.json"), r#"{"title":"Title"}"#).unwrap();
    let source = app.path().join("app.contract");
    std::fs::write(
        &source,
        r#"component App:
  action system:
    setLocale("")
  view:
    button t("title") press=system
"#,
    )
    .unwrap();
    let localized = contract::compile_path(&source).unwrap();
    std::fs::write(strings.join("de.json"), r#"{"title":"Titel"}"#).unwrap();
    let clock_source = "component App:\n  view:\n    text formatTime(46800000, 0, \"short\")\n";
    let formatted = contract::compile_path_source(&source, clock_source).unwrap();
    assert!(formatted.texts.is_empty() && formatted.format.is_some());
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let clock = contract::compile(clock_source).unwrap();
    let weekly = contract::compile(
        "component App:\n  resource clock = exactTime()\n  view:\n    text `${clock.firstDayOfWeek}`\n",
    )
    .unwrap();
    let hours = contract::compile(
        "component App:\n  resource clock = exactTime()\n  view:\n    text clock.formatLocale\n",
    )
    .unwrap();
    let config = MacosAppConfig::defaults_for("locale");
    for release in [false, true] {
        for (plan, expected) in [
            (&plain, false),
            (&clock, false),
            (&localized, true),
            (&formatted, true),
            (&weekly, true),
            (&hours, true),
        ] {
            let (selected, args) =
                exact_macos::build::preview_recipe_args(plan, &config, release).unwrap();
            let (_, links) = emit_links(&selected);
            for flag in ["exact_localized", "exact_wall_clock"] {
                assert_eq!(
                    args.iter().any(|arg| arg.contains(flag)),
                    expected,
                    "{flag}"
                );
            }
            assert_eq!(links.contains("exact_mac_locale"), expected);
            assert_eq!(
                links.contains("NSLocale.currentLocaleDidChangeNotification"),
                expected
            );
        }
    }
}

#[test]
fn a_button_that_names_its_titles_selects_their_layout() {
    let config = MacosAppConfig::defaults_for("Exercise");
    for (titles, selected) in [("", false), (r#" -exact-sizing-titles=["Hide"]"#, true)] {
        let source = format!("component App:\n  view:\n    button \"Show\"{titles}\n");
        let plan = contract::compile(&source).unwrap();
        let product = select_for_plan(&plan, &config, true);
        assert_eq!(product.archive_plan.sizing_titles, selected);
    }
}

#[test]
fn a_selection_action_links_without_the_menu_host() {
    for (menu, action, host) in [
        ("none", false, false),
        ("selection", true, false),
        ("status", false, true),
        ("app", false, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state n = 0
  action act:
    n = 1
  view:
    column:
      input id="word" aria-label="Word"
      button "Act" aria-controls="word" -exact-menu="{menu}" press=act
"#
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("words"), true);
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("class MacSelectionOffer"), action, "{menu}");
        assert_eq!(swift.contains("MacMenuHost()"), host, "{menu}");
    }
}

#[test]
fn marked_input_links_only_the_observed_draft() {
    let config = MacosAppConfig::defaults_for("Draft");
    let app = tempfile::tempdir().unwrap();
    for (handler, extra, observes, record) in [
        ("change=save", "", false, false),
        (
            "change=save",
            r#"input type="color" input=edit aria-label="Tint""#,
            false,
            false,
        ),
        ("bind=draft", "", true, false),
        ("input=edit", "", true, true),
        (
            "bind=draft",
            r#"input type="range" min=1 max=5 value=2 input=slide aria-label="Level""#,
            true,
            false,
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state draft = ""
  action save(value: string):
    draft = value
  action edit(value: string, e: InputEvent):
    draft = e.value
  action slide(value: number, e: InputEvent):
    draft = e.value
  view:
    column:
      input aria-label="Draft" {handler}
      {extra}
"#
        ))
        .unwrap();
        admit_plan(&plan, app.path(), false).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, links) = emit_links(&selected);
        assert_eq!(selected.marked_input, observes);
        assert_eq!(links.contains("class MacComposition:"), observes);
        assert_eq!(links.contains("struct MacComposition {"), !observes);
        assert_eq!(links.contains("func postComposition("), record);
        assert_eq!(
            links.contains(include_str!("../swift/CompositionEventsStub.swift")),
            observes && !record
        );
        assert_eq!(selected.archive_plan.composition, record);
    }
}

#[test]
fn macos_field_decorations_select_the_scene_rows_and_reader_together() {
    let config = MacosAppConfig::defaults_for("Mentions");
    for decorated in [false, true] {
        let paint = if decorated {
            " decorations=TextDecorations(value=note, spans=[])"
        } else {
            ""
        };
        let source = format!(
            "decoration mention color=\"red\"\ncomponent App:\n  state note = \"\"\n  action edit(value: string):\n    note = value\n  view:\n    input aria-label=\"Note\" value=note input=edit{paint}\n"
        );
        let plan = contract::compile(&source).unwrap();
        for release in [false, true] {
            let selected = select_for_plan(&plan, &config, release);
            assert_eq!(selected.archive_plan.field_decorations, decorated);
            assert!(!selected.text_decorations);
            let (_, links) = emit_links(&selected);
            assert!(!decorated || links.contains("func sideText("));
            for name in [
                "ExactSceneFieldSpan",
                "MacPaintedArea",
                "paintMacLine(line)",
                "paintMacField(area, area)",
            ] {
                assert_eq!(links.contains(name), decorated, "{name}");
            }
        }
    }
    let plan = contract::compile(include_str!("mail/highlights.contract")).unwrap();
    let selected = select_for_plan(&plan, &config, true);
    assert!(selected.text_decorations && selected.archive_plan.field_decorations);
    let (_, links) = emit_links(&selected);
    assert!(links.contains("ExactSceneFieldSpan"));
    assert!(!links.contains("paintMacLine(line)"));
}

#[test]
fn only_selection_roles_link_window_emphasis() {
    let cfg = MacosAppConfig::defaults_for("Selection");
    let folder = contract::compile(
        r#"component App:
  state on = true
  view:
    button aria-label="Folder" color=(on ? "SelectedItemText" : "black"):
      svg width=20 height=20:
        rect width=20 height=20 fill="currentColor"
"#,
    )
    .unwrap();
    assert!(select_for_plan(&folder, &cfg, true).vector_colours);
    for (attribute, expected) in [
        (
            r#"background-color="Highlight" color="HighlightText""#,
            false,
        ),
        (r#"background-color="SelectedItem""#, true),
        (r#"color=(on ? "SelectedItemText" : "CanvasText")"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = true\n  view:\n    text \"Deck\" {attribute}\n"
        ))
        .unwrap();
        assert_eq!(
            select_for_plan(&plan, &cfg, true).selection_colours,
            expected
        );
    }
}

#[test]
fn only_named_surfaces_and_drawings_link_system_colours() {
    let cfg = MacosAppConfig::defaults_for("Colours");
    for (background, ink, panel, drawing) in [
        ("#fff", "#fff", false, false),
        ("Canvas", "#fff", true, false),
        ("#fff", "AccentColor", false, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state on = true
  view:
    column background-color="{background}":
      text "Name" color="-exact-secondary-label"
      svg width=20 height=20 color=(on ? "{ink}" : "red"):
        rect width=20 height=20 fill="currentColor"
"#
        ))
        .unwrap();
        let selection = select_for_plan(&plan, &cfg, true);
        assert_eq!(
            (selection.system_backgrounds, selection.vector_colours),
            (panel, drawing)
        );
    }
}

#[test]
fn combobox_links_the_reader_only_for_a_combobox() {
    let config = MacosAppConfig::defaults_for("Fruit");
    for (attr, linked) in [("", false), (r#"role="combobox""#, true)] {
        let source = format!("component App:\n  view:\n    input aria-label=\"Fruit\" {attr}\n");
        let plan = contract::compile(&source).unwrap();
        let (selection, args) =
            exact_macos::build::preview_recipe_args(&plan, &config, true).unwrap();
        let (header, swift) = emit_links(&selection);
        let compiled = args.iter().any(|s| s.contains("exact_mac_combobox"));
        assert_eq!(compiled, linked);
        assert_eq!(header.contains("exact_snapshot_combo_reference"), linked);
        assert_eq!(swift.contains("exact_snapshot_combo_reference"), linked);
    }
}

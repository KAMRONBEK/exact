use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

#[test]
fn style_choices_activate_only_when_their_inputs_can_change() {
    let app = tempfile::tempdir().unwrap();
    std::fs::copy(
        root().join("apps/hello/app.json"),
        app.path().join("app.json"),
    )
    .unwrap();
    let render = |source: &str, name: &str| {
        std::fs::write(app.path().join("app.contract"), source).unwrap();
        let out = app.path().join(name);
        let result = exact_static_web::build(&exact_static_web::Build {
            app: app.path().into(),
            out: out.clone(),
            development: false,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        std::fs::read_to_string(out.join("index.html")).unwrap()
    };
    for (flag, filter, opacity) in [(true, "blur(2px)", 0.5), (false, "none", 1.0)] {
        let literal = format!(
            r#"component App:
  view:
    text "Diary" filter="{filter}" opacity={opacity}
"#
        );
        let bound = format!(
            r#"component App:
  state flag = {flag}
  view:
    text "Diary" filter=(flag ? "blur(2px)" : "none") opacity=(flag ? 0.5 : 1)
"#
        );
        let expected = render(&literal, &format!("literal-{flag}"));
        assert!(!expected.contains("<script"));
        assert_eq!(render(&bound, &format!("bound-{flag}")), expected);
    }
    let live = render(
        r#"component App:
  state flag = true
  action toggle:
    flag = !flag
  view:
    column:
      text "Diary" filter=(flag ? "blur(2px)" : "none")
      button "Toggle" press=toggle
"#,
        "live",
    );
    assert!(live.contains("<script") && live.contains("blur(2px)"));
}

#[test]
fn root_style_choices() {
    let source = include_str!("root-styles.contract");
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        root().join("apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let result = exact_static_web::build(&exact_static_web::Build {
        app: dir.path().into(),
        out: dir.path().join("site"),
        development: false,
        fragment: None,
    });
    let awaited: Vec<String> = serde_json::from_str(include_str!("root-awaited.json")).unwrap();
    if awaited.iter().any(|s| s == "style choices") {
        assert_ne!(
            result.exit_code, 0,
            "remove the passing style class from the awaited list"
        );
        assert!(
            result
                .findings
                .iter()
                .any(|d| d.id == "web.static-required"),
            "{:?}",
            result.findings
        );
        return;
    }
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(dir.path().join("site/index.html")).unwrap();
    let plan = contract::compile_path(&dir.path().join("app.contract")).unwrap();
    let mut states = vec![];
    for step in 0..3 {
        let snapshot = exact_core_engine::project_static_snapshot(
            &plan,
            &[("step", exact_plan::Value::Number(f64::from(step)))],
        )
        .unwrap();
        let tree = snapshot.tree();
        let mut styles = serde_json::Map::new();
        for id in ["choice", "row-red", "row-blue"] {
            let key = tree.find_by_test_id(id)[0];
            let node = tree.node_by_key(key).unwrap();
            let exact_kernel_style::RowValue::ColorValue(exact_kernel_style::ColorValue::Fixed(
                color,
            )) = node.computed(exact_kernel_style::StyleId::TextColor)
            else {
                panic!("fixed color fixture")
            };
            styles.insert(
                id.into(),
                serde_json::json!({
                    "color": format!("#{:08x}", color.0),
                    "width": format!("{:?}", node.style.width),
                }),
            );
        }
        states.push(styles);
    }
    println!("STYLE_STATES={}", serde_json::to_string(&states).unwrap());
    if let Ok(path) = std::env::var("EXACT_ROOT_STYLES") {
        std::fs::write(
            path,
            serde_json::to_string(&serde_json::json!({"html":html,"states":states})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn seeded_style_alternative_is_checked_before_publication() {
    for replacement in ["\"not-a-colour\"", "`${step}`"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            root().join("apps/hello/app.json"),
            dir.path().join("app.json"),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("app.contract"),
            include_str!("root-styles.contract").replace("\"inherit\"", replacement),
        )
        .unwrap();
        let out = dir.path().join("site");
        let result = exact_static_web::build(&exact_static_web::Build {
            app: dir.path().into(),
            out: out.clone(),
            development: false,
            fragment: None,
        });
        assert_ne!(
            result.exit_code, 0,
            "{replacement} must refuse even in the inactive arm"
        );
        assert!(!out.exists(), "a refused style must publish nothing");
        println!(
            "style alternative seed refused: {replacement}: {}",
            result.findings[0].message
        );
    }
}

#[test]
fn root_font_command_publishes_only_for_the_document_it_owns() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::copy(root().join("apps/hello/app.json"), app.join("app.json")).unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"component App:
  state count = 0
  state divisor = 0
  state invalid = "0%"
  action relative:
    setRootFontSize("135%")
  action fixed:
    setRootFontSize(21)
  action reset:
    setRootFontSize("medium")
  action invalidSize:
    setRootFontSize(invalid)
  action refused:
    setRootFontSize(30)
    count = 1 / divisor
  view:
    column:
      text count.toString() width="2rem" testId="sample"
      button "Relative" press=relative
      button "Fixed" press=fixed
      button "Reset" press=reset
      button "Invalid" press=invalidSize
      button "Refuse" press=refused
"#,
    )
    .unwrap();
    let output = std::env::var_os("EXACT_ROOT_FONT_SITE")
        .map(PathBuf::from)
        .unwrap_or_else(|| temp.path().join("sites"));
    for development in [false, true] {
        let out = output.join(if development { "dev" } else { "release" });
        let result = exact_static_web::build(&exact_static_web::Build {
            app: app.clone(),
            out,
            development,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    }
    let result = exact_static_web::build(&exact_static_web::Build {
        app,
        out: temp.path().join("guest"),
        development: false,
        fragment: Some("guest".into()),
    });
    assert!(
        result.findings.iter().any(|f| f
            .message
            .contains("setRootFontSize on a live standalone document")),
        "{:?}",
        result.findings
    );
}

#[test]
fn root_document_head_cases() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        root().join("apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("app.contract"),
        include_str!("root-head.contract"),
    )
    .unwrap();
    let out = dir.path().join("site");
    let built = exact_static_web::build(&exact_static_web::Build {
        app: dir.path().into(),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    let awaited: Vec<String> = serde_json::from_str(include_str!("root-awaited.json")).unwrap();
    if awaited.iter().any(|c| c == "document head") {
        assert_ne!(
            built.exit_code, 0,
            "remove the passing head class from awaited"
        );
        assert!(
            built
                .findings
                .iter()
                .any(|d| d.message.contains("Head projection")),
            "{:?}",
            built.findings
        );
        return;
    }
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let plan = contract::compile_path(&dir.path().join("app.contract")).unwrap();
    #[path = "support/core_engine.rs"]
    mod core_engine;
    let mut runner = core_engine::TestRunner::boot(plan, (), Default::default(), "/").unwrap();
    let frame = |runner: &core_engine::TestRunner, url, press| {
        let head = runner.head();
        serde_json::json!({
            "url": url,
            "press": press,
            "title": head.title,
            "description": head.description,
            "image": head.image,
            "canonical": head.canonical,
            "robots": head.robots,
            "status": head.status,
        })
    };
    let press_change = |runner: &mut core_engine::TestRunner| {
        let key = runner.kernel().find_by_test_id("change")[0];
        let view = runner.kernel().node_by_key(key).unwrap().id;
        runner
            .dispatch(view, core_engine::TestEvent::Press)
            .unwrap();
    };
    let mut frames = vec![];
    for (url, press) in [
        ("/", false),
        ("/", true),
        ("/detail", false),
        ("/empty", false),
        ("/missing", false),
        ("/", false),
    ] {
        if press {
            press_change(&mut runner);
        } else {
            runner.host_go(url).unwrap();
        }
        frames.push(frame(&runner, url, press));
    }
    let mut pages = serde_json::Map::new();
    for (url, file, title) in [
        ("/", "index.html", "Home &amp; room"),
        ("/detail", "detail/index.html", "Deep &lt;title&gt;"),
        ("/empty", "empty/index.html", "Hello"),
        ("/missing", "404.html", "Missing"),
    ] {
        let html = std::fs::read_to_string(out.join(file)).unwrap();
        assert!(
            html.contains(&format!("<title>{title}</title>")),
            "{url}: cold head is in HTML"
        );
        assert_eq!(html.matches("<title>").count(), 1);
        pages.insert(url.into(), html.into());
    }
    let routes: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("routes.json")).unwrap()).unwrap();
    assert!(routes
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["document"] == "404.html" && r["status"] == 404));
    assert!(routes
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["document"] == "detail/index.html" && r["status"] == 503));
    drop(runner);
    let embedded_out = dir.path().join("embedded");
    let embedded = exact_static_web::build(&exact_static_web::Build {
        app: dir.path().into(),
        out: embedded_out.clone(),
        development: false,
        fragment: Some("embed".into()),
    });
    assert_eq!(embedded.exit_code, 0, "{:?}", embedded.findings);
    let fragment = std::fs::read_to_string(embedded_out.join("index.html")).unwrap();
    assert!(!fragment.contains("documentHead"));
    use exact_static_web::route_embed::HistoryMode;
    for history in [HistoryMode::Memory, HistoryMode::Hash] {
        let options = exact_static_web::Build {
            app: dir.path().into(),
            out: dir.path().join(format!("{history:?}")),
            development: false,
            fragment: None,
        };
        let bundle = exact_static_web::build_embed(
            &options,
            &exact_static_web::EmbedBuild {
                history,
                custom_element: None,
            },
        );
        assert_eq!(bundle.exit_code, 0, "{:?}", bundle.findings);
        let module = std::fs::read_to_string(options.out.join("index.js")).unwrap();
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, &module, oxc_span::SourceType::mjs()).parse();
        assert!(
            parsed.diagnostics.is_empty(),
            "{history:?}: {:?}",
            parsed.diagnostics
        );
        assert!(
            !module.contains("documentHead"),
            "{history:?} linked the document updater"
        );
    }
    let source = include_str!("standalone-head.contract");
    let routes = "routes nav:\n  home \"/\" render=build\n  about \"/about\" render=build\n\n";
    let routed = format!("{routes}{source}");
    let counter = include_str!("counter-head.contract");
    let formatted = counter.replace("`Count ${count}`", "count.toFixed(1)");
    let derived = counter
        .replace("  view:", "  derive label = `Count ${count}`\n  view:")
        .replace(
            "title=`Count ${count}`",
            r#"title=label description=`Total ${count}` robots=(count > 1 ? "noindex" : "all")"#,
        );
    let derived = format!("{routes}{derived}");
    let cases = [
        ("release", source, false),
        ("development", source, true),
        ("routed", &routed, false),
        ("counter", counter, false),
        ("formatted", &formatted, false),
        ("derived", &derived, false),
    ];
    let publish = |name: &str, development| {
        let out = dir.path().join(name);
        let built = exact_static_web::build_unmeasured(&exact_static_web::Build {
            app: dir.path().into(),
            out: out.clone(),
            development,
            fragment: None,
        });
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        std::fs::read_to_string(out.join("index.html")).unwrap()
    };
    let entry = dir.path().join("app.contract");
    let standalone = cases.map(|(name, source, development)| {
        std::fs::write(&entry, source).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let mut runner = core_engine::TestRunner::boot(plan, (), Default::default(), "/").unwrap();
        let mut presses = vec![frame(&runner, "/", false)];
        for _ in 0..2 {
            press_change(&mut runner);
            presses.push(frame(&runner, "/", true));
        }
        let html = publish(name, development);
        serde_json::json!({"name": name, "html": html, "presses": presses})
    });
    let editor = r#"component App:
  state s = "ok"
  state previous = ""
  action edit(value: string):
    previous = s
    s = value
  view:
    main:
      head title=escapeHtml(s)
      input aria-label="Title" input=edit value=s
      text previous testId="previous"
"#;
    let editors = [
        ("escape", "escapeHtml(s)"),
        ("concat", "`${s}${s}`"),
        ("encoded", "encodeURIComponent(s)"),
    ]
    .map(|(name, title)| {
        std::fs::write(&entry, editor.replace("escapeHtml(s)", title)).unwrap();
        publish(name, false)
    });
    if let Ok(path) = std::env::var("EXACT_ROOT_HEAD") {
        let data = serde_json::json!({
            "pages": pages,
            "frames": frames,
            "embedded": fragment,
            "standalone": standalone,
            "editors": editors,
        });
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}

#[test]
fn root_table_scope_cases() {
    for scope in ["col", "row"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            root().join("apps/hello/app.json"),
            dir.path().join("app.json"),
        )
        .unwrap();
        std::fs::write(dir.path().join("app.contract"),format!("component Scope\n  view\n    table\n      tbody\n        tr\n          th scope=\"{scope}\"\n            text \"Header\"\n")).unwrap();
        let result = exact_static_web::build(&exact_static_web::Build {
            app: dir.path().into(),
            out: dir.path().join("site"),
            development: false,
            fragment: None,
        });
        if include_str!("root-awaited.json").contains("table scope") {
            assert_ne!(result.exit_code, 0);
            assert!(result.findings[0].message.contains("scope"));
            continue;
        }
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(dir.path().join("site/index.html")).unwrap();
        assert!(html.contains(&format!("scope=\"{scope}\"")));
        assert!(!html.contains("<script"));
    }
}

#[test]
fn root_table_caption_is_native_markup() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        root().join("apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .unwrap();
    std::fs::write(dir.path().join("app.contract"),"component Table\n  view\n    table\n      caption\n        text \"Table caption\"\n      tbody\n        tr\n          td\n            text \"Cell\"\n").unwrap();
    let out = dir.path().join("site");
    let built = exact_static_web::build(&exact_static_web::Build {
        app: dir.path().into(),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    if include_str!("root-awaited.json").contains("table caption") {
        assert_ne!(built.exit_code, 0);
        assert!(built.findings[0].message.contains("caption"));
        return;
    }
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains("<caption"));
    assert!(!html.contains("<script"));
    if let Ok(path) = std::env::var("EXACT_ROOT_CAPTION") {
        std::fs::write(path, html).unwrap();
    }
}

#[test]
fn standalone_viewport_publishes_the_root_interactive_widget_policy() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        root().join("apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .unwrap();
    let source = dir.path().join("app.contract");
    let write = |policy| {
        std::fs::write(&source, format!("component App\n  view\n    main viewport-fit=\"cover\" interactive-widget=\"{policy}\"\n      text \"width=device-width,initial-scale=1\"\n")).unwrap();
    };
    for development in [false, true] {
        for policy in ["resizes-content", "resizes-visual", "overlays-content"] {
            write(policy);
            let out = dir.path().join(format!("site-{development}-{policy}"));
            let options = exact_static_web::Build {
                app: dir.path().into(),
                out: out.clone(),
                development,
                fragment: None,
            };
            let accepted = exact_static_web::build(&options);
            assert_eq!(accepted.exit_code, 0, "{:?}", accepted.findings);
            let html = std::fs::read_to_string(out.join("index.html")).unwrap();
            assert_eq!(html.matches("<meta name=\"viewport\"").count(), 1);
            assert!(html.contains(&format!("viewport-fit=cover,interactive-widget={policy}\"")));
            assert!(html.contains(">width=device-width,initial-scale=1</"));
            write("unknown-policy");
            let refused = exact_static_web::build(&options);
            assert_ne!(refused.exit_code, 0);
            assert!(
                refused.findings.iter().any(|finding| {
                    finding.id == "web.static-required"
                        && finding.message.contains("interactive-widget")
                }),
                "{:?}",
                refused.findings
            );
            assert_eq!(
                std::fs::read_to_string(out.join("index.html")).unwrap(),
                html
            );
        }
    }
}

#[test]
fn seeded_unsupported_head_fields_refuse_publication_in_mounted_and_unmounted_arms() {
    for guard in ["true", "false"] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(
            root().join("apps/hello/app.json"),
            dir.path().join("app.json"),
        )
        .unwrap();
        std::fs::write(dir.path().join("app.contract"), format!("component App:\n  state visible = {guard}\n  action flip:\n    visible = !visible\n  view:\n    column:\n      head title=\"Valid\" description=\"Metadata\" status=503\n      button press=flip:\n        text \"Flip\"\n      if visible:\n        head interactive-widget=\"resizes-content\"\n")).unwrap();
        let out = dir.path().join("site");
        let options = exact_static_web::Build {
            app: dir.path().into(),
            out: out.clone(),
            development: true,
            fragment: None,
        };
        let refused = exact_static_web::build(&options);
        assert_ne!(
            refused.exit_code, 0,
            "an unsupported head field must refuse"
        );
        assert!(
            refused
                .findings
                .iter()
                .any(|d| d.message.contains("interactiveWidget")
                    || d.message.contains("interactive-widget")),
            "{:?}",
            refused.findings
        );
        assert!(!out.exists());
    }
}

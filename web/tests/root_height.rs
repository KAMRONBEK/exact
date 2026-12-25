const _: &str = include_str!("../ratchets/root_height_css.toml");
#[allow(dead_code)]
#[path = "support/records.rs"]
mod recorded;
use exact_plan_analysis::viewport::Viewport;
#[path = "support/core_engine.rs"]
mod core_engine;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

fn fixture(source: &str, fragment: Option<&str>) -> (tempfile::TempDir, exact_op::Envelope) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"name":"Root height","app":{"id":"dev.exact.root-height","name":"Root height"}}"#,
    )
    .unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let result = exact_static_web::build(&exact_static_web::Build {
        app: dir.path().into(),
        out: dir.path().join("site"),
        development: false,
        fragment: fragment.map(str::to_string),
    });
    (dir, result)
}

fn model(source: &str, width: f32, height: f32) -> Value {
    model_after(source, width, height, false)
}

fn model_after(source: &str, width: f32, height: f32, press: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let plan = contract::compile_path(&path).unwrap();
    let mut runner = core_engine::TestRunner::boot(
        plan,
        (),
        Viewport {
            width: width.into(),
            height: height.into(),
            ..Default::default()
        },
        "/",
    )
    .unwrap();
    if press {
        let key = runner.kernel().find_by_test_id("toggle")[0];
        let id = runner.kernel().node_by_key(key).unwrap().id;
        runner.dispatch(id, core_engine::TestEvent::Press).unwrap();
    }
    if source.contains("env(safe-area-inset-bottom)") {
        let mut env = runner.kernel().env();
        env.bottom = 24.;
        runner.kernel_mut().set_env(env);
    }
    let mut frames = std::collections::HashMap::new();
    for root in runner.kernel().roots() {
        contract::testing::compute_layout(runner.kernel(), root, width, height, &mut frames)
            .unwrap();
    }
    let mut boxes = serde_json::Map::new();
    for id in ["root", "content", "footer", "fill"] {
        if let Some(&key) = runner.kernel().find_by_test_id(id).first() {
            let frame = frames.get(&key).copied().unwrap_or_default();
            boxes.insert(
                id.into(),
                json!([frame.x, frame.y, frame.width, frame.height]),
            );
        }
    }
    json!(boxes)
}

#[test]
fn root_height_alternatives_and_nonusers() {
    let source = "component App:\n  state full = false\n  derive extent = full ? \"100%\" : \"auto\"\n  action toggle:\n    full = !full\n  task once mount:\n    after(100000, toggle)\n  view:\n    column height=extent testId=\"root\":\n      box height=40 flex-shrink=0 testId=\"content\"\n      button press=toggle width=0 height=0 aria-label=\"Resize\" testId=\"toggle\"\n";
    let (dir, result) = fixture(source, None);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let files = result.result["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            let name = file["file"].as_str().unwrap();
            (
                name.to_owned(),
                Value::String(std::fs::read_to_string(dir.path().join("site").join(name)).unwrap()),
            )
        })
        .collect::<serde_json::Map<String, Value>>();
    assert!(
        files["index.html"]
            .as_str()
            .unwrap()
            .contains("height:100dvh"),
        "an inactive percentage alternative needs its basis before its first turn"
    );
    let (fresh, result) = fixture(&source.replace("full = false", "full = true"), None);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let fresh_files = result.result["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            let name = file["file"].as_str().unwrap();
            (
                name.to_owned(),
                Value::String(
                    std::fs::read_to_string(fresh.path().join("site").join(name)).unwrap(),
                ),
            )
        })
        .collect::<serde_json::Map<String, Value>>();
    for source in [
        include_str!("root-height.contract").replace("height=\"100%\"", "height=40"),
        "component App\n  view\n    column height=200\n      box height=\"100%\"\n".into(),
        "component App\n  view\n    column\n      box height=\"100%\"\n".into(),
    ] {
        let (dir, result) = fixture(&source, None);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert!(!std::fs::read_to_string(dir.path().join("site/index.html"))
            .unwrap()
            .contains("100dvh"));
    }
    let states = [
        model_after(source, 800., 600., false),
        model_after(source, 800., 600., true),
    ];
    if let Some(path) = std::env::var_os("EXACT_ROOT_HEIGHT_ACTIVE") {
        std::fs::write(
            path,
            json!({"files":files,"fresh":fresh_files,"states":states}).to_string(),
        )
        .unwrap();
    }
}

#[test]
fn root_height_publication_and_kernel_cases() {
    let base = include_str!("root-height.contract");
    let mut cases = vec![];
    for (name, source) in [
        ("height", base.to_string()),
        ("component", "component App\n  view\n    Surface(extent=\"100%\")\ncomponent Surface\n  props\n    extent: string\n  view\n    column height=extent testId=\"root\"\n      box height=40 flex-shrink=0 testId=\"content\"\n".into()),
        ("fraction", base.replace("height=\"100%\"", "height=\"50%\"")),
        ("calculation", base.replace("height=\"100%\"", "height=\"calc(100% - 20px)\"")),
        ("min-height", base.replace("height=\"100%\"", "min-height=\"100%\"")),
        ("max-height", base.replace("height=\"100%\"", "max-height=\"100%\"")),
        ("child", base.replace("height=40", "height=\"100%\"")),
        ("automatic-parent", base.replace("column height=\"100%\"", "column").replace("height=40", "height=\"100%\"")),
        ("flex", base.replace("      box", "      column flex-grow=1 min-height=0 testId=\"fill\"\n        box")),
        ("minimum-flex", base.replace("height=\"100%\"", "min-height=\"100%\"").replace("      box", "      column flex-grow=1 min-height=0 testId=\"fill\"\n        box")),
        ("scroller", base.replace("column height", "scroll height")),
        ("footer", base.replace("column height", "column position=\"relative\" height").replace("      box", "      scroll flex-grow=1 min-height=0\n        box") + "      box position=\"absolute\" bottom=0 height=20 width=30 testId=\"footer\"\n"),
        ("safe-area", base.replace("testId=\"root\"", "padding-bottom=\"env(safe-area-inset-bottom)\" box-sizing=\"border-box\" testId=\"root\"")),
    ] {
        for tall in [false, true] {
            let source = if tall { source.replace("height=40", "height=1200") } else { source.clone() };
            let (dir, result) = fixture(&source, None);
            if include_str!("root-height-awaited.json").contains("root height") {
                assert_eq!(result.exit_code, 1);
                assert!(format!("{:?}", result.findings).contains("percentage-height root containing block"));
                return;
            }
            assert_eq!(result.exit_code, 0, "{name}: {:?}", result.findings);
            let html = std::fs::read_to_string(dir.path().join("site/index.html")).unwrap();
            let (embed, result) = fixture(&source, Some("mount"));
            assert_eq!(result.exit_code, 0, "{name} embedded: {:?}", result.findings);
            let fragment = std::fs::read_to_string(embed.path().join("site/index.html")).unwrap();
            let frames = [[320., 480.], [800., 600.], [1280., 900.]].map(|[w,h]| {
                json!({"width":w, "height":h, "boxes":model(&source,w,h)})
            });
            println!("ROOT_MODEL {name} tall={tall}: {}", json!(frames));
            cases.push(json!({"name":name,"tall":tall,"html":html,"fragment":fragment,"frames":frames}));
        }
    }
    if let Some(path) = std::env::var_os("EXACT_ROOT_HEIGHT_CASES") {
        std::fs::write(Path::new(&path), json!(cases).to_string()).unwrap();
    }
}

#[test]
fn root_height_css_bytes_and_seed() {
    let (dir, result) = fixture(include_str!("root-height.contract"), None);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(dir.path().join("site/index.html")).unwrap();
    let css = html
        .split_once("<style>")
        .unwrap()
        .1
        .split_once("body{margin")
        .unwrap()
        .0;
    let cost = |bytes: &[u8]| {
        let mut encoded = vec![];
        {
            let mut encoder = brotli::CompressorWriter::new(&mut encoded, 4096, 11, 22);
            encoder.write_all(bytes).unwrap();
        }
        (bytes.len(), encoded.len())
    };
    let limits: toml::Value = recorded::ratchets();
    let accepts = |bytes: &[u8]| {
        let (raw, brotli) = cost(bytes);
        raw <= limits["root_height_css"]["raw"].as_integer().unwrap() as usize
            && brotli <= limits["root_height_css"]["brotli"].as_integer().unwrap() as usize
    };
    let (raw, brotli) = cost(css.as_bytes());
    println!("ROOT_HEIGHT_CSS raw={raw} brotli={brotli} script=0");
    assert!(accepts(css.as_bytes()));
    let mut seed = css.as_bytes().to_vec();
    seed.resize(
        limits["root_height_css"]["raw"].as_integer().unwrap() as usize + 1,
        b' ',
    );
    assert!(
        !accepts(&seed),
        "one excess byte must refuse through the same cost check"
    );
}

#[test]
fn root_height_static_routes_select_only_their_own_css() {
    let source = "routes nav\n  home \"/\" render=build\n  away \"/away\" render=build\n  notfound render=build\ncomponent App\n  view\n    column height=(top(nav).name == \"away\" ? \"100%\" : \"auto\")\n      text \"Route document\"\n";
    let (dir, result) = fixture(source, None);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let home = std::fs::read_to_string(dir.path().join("site/index.html")).unwrap();
    let away = std::fs::read_to_string(dir.path().join("site/away/index.html")).unwrap();
    assert!(
        !home.contains("100dvh"),
        "an independent cold page must not pay for another route's root percentages"
    );
    assert!(away.contains("100dvh"));
}

#[test]
#[ignore = "compares the recorded main publications with the final root-sizing tree"]
fn root_height_main_artifacts_differ_only_in_selected_css() {
    use sha2::{Digest, Sha256};
    let path = std::env::var_os("EXACT_ROOT_HEIGHT_MAIN")
        .expect("record current main's publication hashes first");
    let baseline: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>> =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut total = 0;
    let mut changed = vec![];
    for (app, files) in &baseline {
        let dir = tempfile::tempdir().unwrap();
        let result = exact_static_web::build(&exact_static_web::Build {
            app: repository.join(app),
            out: dir.path().join("site"),
            development: false,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{app}: {:?}", result.findings);
        assert_eq!(
            result.result["files"].as_array().unwrap().len(),
            files.len(),
            "{app}"
        );
        for (name, expected) in files {
            let bytes = std::fs::read(dir.path().join("site").join(name)).unwrap();
            total += 1;
            if format!("{:x}", Sha256::digest(&bytes)) == *expected {
                continue;
            }
            let html = String::from_utf8(bytes).unwrap();
            let chain = "html{height:100%;height:100dvh}body{height:100%}";
            assert_eq!(html.matches(chain).count(), 1, "{app}/{name}");
            let previous = html.replacen(chain, "html,body{height:100%}", 1);
            assert_eq!(
                format!("{:x}", Sha256::digest(previous.as_bytes())),
                *expected,
                "only selected root CSS may change: {app}/{name}"
            );
            changed.push(format!("{app}/{name}"));
        }
    }
    assert_eq!(changed.len(), 6, "{changed:?}");
    println!(
        "ROOT_ARTIFACTS apps={} artifacts={total} identical={} css_only={} changed={changed:?}",
        baseline.len(),
        total - changed.len(),
        changed.len()
    );
}

#[test]
fn fixed_boxes_use_the_viewport_or_the_nearest_transform() {
    let source = r#"component App:
  view:
    column position="relative" height=3000 testId="root":
      header position="fixed" top=0 inset-inline-start=0 inset-inline-end=0 height=56 z-index=10 testId="header"
      button "Add" position="fixed" right=16 bottom=16 width=48 height=48 appearance="none" testId="add"
      box position="fixed" top=4000 left=0 width=20 height=20 testId="below"
      box translate="17px 23px" width=200 height=120 testId="card":
        column position="relative" width=100 height=60:
          box position="fixed" direction="rtl" bottom=7 inset-inline-start=5 width=40 height=20 testId="badge"
      box transition="translate 120ms" width=200 height=120 testId="panel":
        box position="fixed" inset=10 testId="inside"
      box filter="none" width=200 height=120:
        box position="fixed" right=0 top=56 width=10 height=10 testId="outside"
"#;
    let boxes = fixed_frames(
        source,
        "/",
        &[
            ("header", (0., 0., 800., 56.)),
            ("add", (736., 536., 48., 48.)),
            ("below", (0., 4000., 20., 20.)),
            ("badge", (155., 93., 40., 20.)),
            ("inside", (10., 130., 180., 100.)),
            ("outside", (790., 56., 10., 10.)),
        ],
    );
    if let Some(path) = std::env::var_os("EXACT_FIXED_CASE") {
        std::fs::write(path, boxes.to_string()).unwrap();
    }
}

type Rect = (f32, f32, f32, f32);

fn published(source: &str, url: &str) -> String {
    let (dir, result) = fixture(source, None);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    std::fs::read_to_string(dir.path().join(format!("site{url}/index.html"))).unwrap()
}

fn fixed_frames(source: &str, url: &str, expected: &[(&str, Rect)]) -> Value {
    let html = published(source, url);
    let plan = contract::compile(source).unwrap();
    let snapshot =
        exact_core_engine::style_snapshot::project_static_snapshot_at(&plan, url, None, &[])
            .unwrap();
    let tree = snapshot.tree();
    let mut frames = std::collections::HashMap::new();
    contract::testing::compute_layout(tree, tree.roots()[0], 800., 600., &mut frames).unwrap();
    // The portable scene has no rotation painter. The web snapshot still measures it.
    let rotating = plan.bindings.iter().any(|b| {
        b.kind == exact_plan::BindingKind::Style
            && b.id == exact_kernel_style::StyleId::Rotate as u16
    });
    let scene = (!rotating).then(|| {
        core_engine::TestRunner::boot(
            plan,
            (),
            Viewport {
                width: 800.,
                height: 600.,
                ..Default::default()
            },
            url,
        )
        .unwrap()
    });
    let mut boxes = serde_json::Map::new();
    for &(id, expected) in expected {
        let key = tree.find_by_test_id(id)[0];
        let f = frames[&key];
        assert_eq!((f.x, f.y, f.width, f.height), expected, "{id} in {source}");
        if let Some(runner) = &scene {
            let key = runner.kernel().find_by_test_id(id)[0];
            let frame = runner.scene().window_frame(runner.core_node(key)).unwrap();
            assert_eq!(frame, expected, "scene {id} in {source}");
        }
        boxes.insert(id.into(), json!([f.x, f.y, f.width, f.height]));
    }
    json!({"html":html,"boxes":boxes})
}

#[test]
fn only_viewport_fixed_children_need_an_outer_box() {
    let page = r#"component App:
  view:
    column height="100%" margin-top=20 testId="root":
      box height=40 testId="content"
      box translate="0px" height=120:
        box position="fixed" top=0
      box position="fixed" display="none"
"#;
    let baseline = page.replace("position=\"fixed\"", "position=\"absolute\"");
    assert_eq!(model(page, 800., 600.), model(&baseline, 800., 600.));
}

#[test]
fn fixed_containers_in_regions_and_top_layer() {
    let mut cases = Vec::new();
    for effect in [
        r#"translate="0% 0%""#,
        r#"transform="translateX(0px)""#,
        r#"scale=1"#,
        r#"rotate="0deg""#,
        r#"perspective="400px""#,
        r#"perspective="none""#,
        "perspective=0",
        r#"filter="blur(2px)""#,
        r#"backdrop-filter="blur(2px)""#,
        r#"transition="filter 120ms""#,
        r#"transition=(visible ? "translate 120ms" : "translate 240ms")"#,
    ] {
        let source = format!(
            r#"component App:
  state visible = true
  view:
    column height=3000 testId="root":
      if visible:
        box {effect} width=200 height=120 testId="card":
          box position="fixed" bottom=7 right=5 width=40 height=20 testId="badge"
      box transition="translate 120ms" testId="unrelated"
      dialog aria-label="Other" testId="other"
"#
        );
        let badge = if matches!(effect, r#"perspective="none""# | "perspective=0") {
            (755., 573., 40., 20.)
        } else {
            (155., 93., 40., 20.)
        };
        cases.push(fixed_frames(&source, "/", &[("badge", badge)]));
    }
    // A component hands its content on to another one, whose box contains it.
    let forwarded = r#"component App:
  view:
    column height=3000 testId="root":
      Outer():
        box position="fixed" bottom=7 right=5 width=40 height=20 testId="badge"
      Outer():
        text "Plain"
component Outer:
  slot
  view:
    column:
      Inner():
        children
      Inner():
        text "Beside"
component Inner:
  slot
  view:
    box transition="translate 120ms" width=200 height=120:
      children
"#;
    let badge = ("badge", (155., 93., 40., 20.));
    cases.push(fixed_frames(forwarded, "/", &[badge]));
    for surface in [r#"dialog aria-label="Notice""#, r#"box popover="manual""#] {
        let source = format!(
            r#"component App:
  view:
    column height=3000 testId="root":
      box height=60
      {surface} width=200 height=120 padding=0 border-width=0 testId="surface":
        box position="fixed" bottom=7 right=5 width=40 height=20 testId="badge"
      box height=30 testId="content"
"#
        );
        cases.push(fixed_frames(
            &source,
            "/",
            &[
                ("badge", (155., 93., 40., 20.)),
                ("content", (0., 60., 800., 30.)),
            ],
        ));
    }
    for kind in ["sheet", "modal", "fullscreen"] {
        let source = format!(
            r#"routes nav:
  home "/" render=build
  sheet "/sheet" render=build
  notfound render=build
component App:
  action open:
    nav = push(nav, "/sheet")
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${{top(nav).id}}` navigate=follow position="relative" height=500 testId="root":
      for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          column navigationKey=`${{visit.id}}` position="absolute" inset=0:
            button "Sheet" press=open
        if visit.name == "sheet":
          column navigationKey=`${{visit.id}}` navigationPresentation="{kind}" position="absolute" left=0 right=0 top=160 bottom=0:
            box position="fixed" bottom=16 right=16 width=48 height=48 testId="badge"
"#
        );
        let y = if kind == "fullscreen" { 536. } else { 436. };
        cases.push(fixed_frames(
            &source,
            "/sheet",
            &[("badge", (736., y, 48., 48.))],
        ));
    }
    // One pane serves every visit. Only the presented one contains its fixed box.
    let shared = r#"routes nav:
  home "/" render=build
  sheet "/sheet" render=build
  notfound render=build
component App:
  action open:
    nav = push(nav, "/sheet")
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow position="relative" height=500 testId="root":
      for visit in stack(nav) key=visit.id:
        column navigationKey=`${visit.id}` navigationPresentation=(visit.name == "sheet" ? "modal" : "") position="absolute" left=0 right=0 top=160 bottom=0:
          if visit.name == "home":
            button "Sheet" press=open
          box position="fixed" bottom=16 right=16 width=48 height=48 testId="badge"
"#;
    let ordinary = ("badge", (736., 536., 48., 48.));
    cases.push(fixed_frames(shared, "/", &[ordinary]));
    // The scene reads literal presentations only, so the browser alone measures this visit.
    cases
        .push(json!({"html": published(shared, "/sheet"), "boxes": {"badge": [736, 436, 48, 48]}}));
    if let Some(path) = std::env::var_os("EXACT_FIXED_CONTAINERS") {
        std::fs::write(path, json!(cases).to_string()).unwrap();
    }
}

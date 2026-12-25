use super::*;
use std::fs;

#[test]
fn document_head_brotli_and_raw_bytes_follow_the_bound_fields() {
    let script = |source| {
        let compiled = contract::compile(source).unwrap();
        let plan = Plan::new(&compiled);
        let mut census = crate::census::Census::default();
        census.title = "Hello".into();
        helper(&plan, &census) + patch_end(&plan, &census)
    };
    let basic = script(
        r#"component App:
  view:
    head title="Home" description="Summary"
"#,
    );
    let tagged = script(include_str!("../tests/root-head.contract"));
    let robots = script("component App:\n  view:\n    head robots=\"noindex\"\n");
    assert!(robots.contains("robots"));
    assert!(!robots.contains("og:image") && !robots.contains("canonical"));
    assert!(basic.contains("documentHead") && !basic.contains("headTags"));
    assert!(tagged.contains("headTags"));
    let limits: toml::Value = toml::from_str(concat!(
        include_str!("../ratchets/root_head.toml"),
        include_str!("../ratchets/root_head_tags.toml"),
    ))
    .unwrap();
    for (row, source) in [("root_head", basic), ("root_head_tags", tagged)] {
        let raw = source.len();
        let brotli = crate::output_measure::brotli_bytes(source.as_bytes()).unwrap();
        println!("{row}={raw}/{brotli} raw/Brotli");
        for (key, size) in [("raw", raw), ("brotli", brotli)] {
            let limit = limits[row][key].as_integer().unwrap() as usize;
            assert!(size <= limit, "{row} {key} {size} exceeds {limit}");
        }
    }
}

#[test]
fn declared_samples_leave_room_for_explicit_cold_entries() {
    use std::fmt::Write;
    let dir = tempfile::tempdir().unwrap();
    let mut source = String::from("routes nav\n  home \"/\" render=build\n");
    for i in 0..63 {
        writeln!(source, "  item{i} \"/items{i}/:id\" render=request").unwrap();
    }
    source.push_str("component App\n  view\n    column\n      head title=\"Catalog\"\n      text top(nav).url\n");
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
    fs::write(app.join("app.json"), r#"{"name":"Catalog","app":{"id":"dev.exact.catalog","name":"Catalog"},"web_entries":["/items0/concrete"]}"#).unwrap();
    let out = dir.path().join("out");
    let built = crate::build_unmeasured(&crate::Build {
        app,
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(out.join("routes.json")).unwrap()).unwrap();
    let entry = rows
        .iter()
        .find(|row| row["url"] == "/items0/concrete")
        .unwrap();
    let html = fs::read_to_string(out.join(entry["document"].as_str().unwrap())).unwrap();
    assert!(html.contains(">/items0/concrete<"));
}

#[test]
fn seeded_head_hooks_refuse_missing_and_duplicate_anchors() {
    let plan = contract::compile(include_str!("../tests/root-head.contract")).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let census = crate::census::Census::default();
    let anchor = "/*head.patch-end*/";
    let template = crate::resource::RUNTIME;
    assert!(simple_patch(&plan, template, &census)
        .unwrap()
        .contains("if(parent===r)documentHead();"));
    for replacement in [String::new(), anchor.repeat(2)] {
        assert!(
            simple_patch(&plan, &template.replace(anchor, &replacement), &census)
                .unwrap_err()
                .contains(anchor)
        );
    }
}

#[test]
fn authored_notfound_does_not_spend_a_concrete_url() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.contract"),
        "routes nav\n  home \"/\" render=build\n  item \"/items/:id\" render=request\n  notfound render=build\ncomponent App\n  view\n    text top(nav).name\n",
    )
    .unwrap();
    for (count, development) in [(63, false), (64, false), (63, true)] {
        let entries = (0..count)
            .map(|i| format!("/items/{i}"))
            .collect::<Vec<_>>();
        fs::write(
            app.join("app.json"),
            serde_json::json!({
                "name": "Entry budget",
                "app": {"id": "dev.exact.entry-budget", "name": "Entry budget"},
                "web_closure_limit": 64,
                "web_entries": entries,
            })
            .to_string(),
        )
        .unwrap();
        let out = dir.path().join(format!("{count}-{development}"));
        let result = crate::build_unmeasured(&crate::Build {
            app: app.clone(),
            out: out.clone(),
            development,
            fragment: None,
        });
        if count == 64 {
            assert_ne!(result.exit_code, 0);
            assert!(result
                .findings
                .iter()
                .any(|d| d.message.contains("exceeds 64 URLs")));
            assert!(!out.exists());
        } else {
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let rows: Vec<serde_json::Value> =
                serde_json::from_slice(&fs::read(out.join("routes.json")).unwrap()).unwrap();
            assert_eq!(
                rows.iter().filter(|row| row["url"].is_string()).count(),
                count
            );
            assert!(out.join("404.html").is_file());
        }
    }
}

#[test]
fn seeded_cold_entry_declarations_refuse_invalid_urls_and_growth() {
    let compiled=contract::compile("routes nav\n  home \"/\" render=build\n  away \"/away\" render=build\ncomponent App\n  view\n    text top(nav).name\n").unwrap();
    let plan = Plan::new(&compiled);
    let entries = serde_json::json!(["/away"]);
    let mut docs = vec![("/".into(), "index.html".into())];
    let mut table = b"[]".to_vec();
    let mut known = KnownUrls::new(&plan, &docs, &BTreeSet::new());
    entry_documents(&plan, Some(&entries), &mut docs, &mut table, &mut known).unwrap();
    assert_eq!(docs.len(), 2);
    for value in [
        serde_json::json!({}),
        serde_json::json!([false]),
        serde_json::json!(["/%61way"]),
    ] {
        assert!(entry_documents(
            &plan,
            Some(&value),
            &mut docs.clone(),
            &mut table.clone(),
            &mut known
        )
        .is_err());
    }
    let mut full = (0..DEFAULT_LIMIT)
        .map(|i| (format!("/entry-{i}"), format!("entry-{i}.html")))
        .collect::<Vec<_>>();
    let mut known = KnownUrls::new(&plan, &full, &BTreeSet::new());
    assert!(entry_documents(&plan, Some(&entries), &mut full, &mut table, &mut known).is_err());
}

#[test]
fn seeded_closure_limit_default_512_and_override() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    let mut links = String::new();
    for i in 0..70 {
        links.push_str(&format!(
            "        link href=\"/items/{i}\"\n          text \"Item {i}\"\n"
        ));
    }
    let src = format!(
        "routes nav\n  home \"/\" render=build\n  item \"/items/:id\" render=request\ncomponent App\n  view\n    column\n      head title=`Catalog ${{top(nav).url}}`\n      if top(nav).name == \"home\"\n{links}      if top(nav).name == \"item\"\n        text top(nav).params.id\n"
    );
    fs::write(app.join("app.contract"), src).unwrap();

    // 1. 70-link static catalog builds under the default 512 ceiling.
    fs::write(
        app.join("app.json"),
        r#"{"name":"Catalog","app":{"id":"dev.exact.catalog70","name":"Catalog"}}"#,
    )
    .unwrap();
    let out_ok = dir.path().join("ok");
    let ok = crate::build_unmeasured(&crate::Build {
        app: app.clone(),
        out: out_ok,
        development: false,
        fragment: None,
    });
    assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);

    // 2. Explicit web_closure_limit: 5 refuses the 70-link catalog loudly.
    fs::write(
        app.join("app.json"),
        r#"{"name":"Catalog","app":{"id":"dev.exact.catalog70","name":"Catalog"},"web_closure_limit":5}"#,
    )
    .unwrap();
    let low = crate::build_unmeasured(&crate::Build {
        app: app.clone(),
        out: dir.path().join("low"),
        development: false,
        fragment: None,
    });
    assert_ne!(low.exit_code, 0);
    assert!(
        low.findings
            .iter()
            .any(|d| d.message.contains("exceeds 5 URLs")),
        "{:?}",
        low.findings
    );

    // 3. Out-of-range or non-integer web_closure_limit refuses with INPUT diagnostic.
    for bad in [
        serde_json::json!(0),
        serde_json::json!(4097),
        serde_json::json!("bad"),
    ] {
        assert!(parse_closure_limit(Some(&bad)).is_err(), "{bad}");
    }
    assert_eq!(
        parse_closure_limit(Some(&serde_json::json!(4096))).unwrap(),
        4096
    );
}

#[test]
fn head_urls_follow_the_web_url_rules_before_publication() {
    let dir = tempfile::tempdir().unwrap();
    let build = crate::Build {
        app: dir.path().into(),
        out: dir.path().join("site"),
        development: false,
        fragment: None,
    };
    fs::write(
        dir.path().join("app.json"),
        include_str!("../../apps/hello/app.json"),
    )
    .unwrap();
    let publish = |attributes: &str| {
        let source = format!(
            "component App:\n  view:\n    column:\n      head {attributes}\n      text \"Home\"\n"
        );
        fs::write(dir.path().join("app.contract"), source).unwrap();
        crate::build_unmeasured(&build)
    };
    for field in ["canonical", "image"] {
        let result = publish(&format!(r#"{field}="file:///preview""#));
        assert_ne!(result.exit_code, 0, "{field} must refuse a file URL");
        assert!(
            result.findings.iter().any(|d| d.message.contains("scheme")),
            "{:?}",
            result.findings
        );
        assert!(!build.out.exists());
    }
    let result = publish(r#"canonical="/home?a=1&b=2" image="/cover.png" robots="noindex""#);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = fs::read_to_string(build.out.join("index.html")).unwrap();
    assert!(html.contains(r#"<link rel="canonical" href="/home?a=1&amp;b=2">"#));
    assert!(html.contains(r#"<meta property="og:image" content="/cover.png">"#));
    assert!(html.contains(r#"<meta name="robots" content="noindex">"#));
    assert!(!html.contains("<script"));
}

fn publish_head(source: &str, fragment: Option<&str>) -> tempfile::TempDir {
    let (dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    request.fragment = fragment.map(str::to_owned);
    let result = crate::build_unmeasured(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    dir
}

const ROUTES: &str = "routes nav:\n  home \"/\" render=build\n  about \"/about\" render=build\n\n";

#[test]
fn changing_metadata_only_activates_the_document_with_the_field_and_its_writer() {
    let app = r#"component App:
  state n = 0
  action change:
    n = n + 1
  view:
    main:
      if top(nav).name == "home":
        text "Home"
      else:
        head canonical=`/counts/${n}`
        button press=change:
          text `${n}`
"#;
    let head = "head canonical=`/counts/${n}`";
    let shared = app
        .replace(&format!("        {head}\n"), "")
        .replace("    main:", &format!("    main:\n      {head}"));
    for source in [app, &shared] {
        let dir = publish_head(&format!("{ROUTES}{source}"), None);
        let read = |file| fs::read_to_string(dir.path().join("site").join(file)).unwrap();
        assert!(
            !read("index.html").contains("<script"),
            "the home page is static"
        );
        assert!(read("about/index.html").contains("documentHead"));
    }
}

#[test]
fn standalone_pages_update_a_changing_head() {
    let publish = |source: &str, fragment: Option<&str>| {
        let dir = publish_head(source, fragment);
        fs::read_to_string(dir.path().join("site/index.html")).unwrap()
    };
    let source = include_str!("../tests/standalone-head.contract");
    assert!(publish(source, None).contains("if(parent===r)documentHead();"));
    let lone = include_str!("../tests/counter-head.contract");
    let formatted = lone.replace("`Count ${count}`", "count.toFixed(1)");
    let list = lone
        .replace("  state count", "  state names = [\"zero\"]\n  state count")
        .replace("Count ${count}", "Count ${count} ${names.length}");
    assert!(publish(&list, None).contains("if(parent===r)documentHead();"));
    for app in [lone, &formatted, &format!("{ROUTES}{lone}")] {
        let html = publish(app, None);
        assert!(html.contains("document.head"), "missing the title update");
        assert!(!html.contains("$fits"), "a numeric title has a known bound");
        assert!(
            !html.contains("documentHead"),
            "the action script can write a title directly"
        );
    }
    let fixed = lone.replace("Count ${count}", "Count");
    let html = publish(&fixed, None);
    assert!(!html.contains("document.head") && !html.contains("documentHead"));
    let hidden = lone.replace("      head", "      if false:\n        head");
    assert_eq!(
        publish(&hidden, None),
        publish(&hidden.replace("Count ${count}", "Count"), None),
    );
    let mounted = |source: &str| publish(source, Some("embed"));
    assert_eq!(
        mounted(lone),
        mounted(&fixed),
        "a mounted fragment pays nothing for a head it never writes"
    );
}

#[test]
fn embedded_counters_leave_the_host_head_alone() {
    let embed = |source: &str| {
        let (_dir, mut request) = crate::regressions_tests::fixture(source);
        request.development = false;
        let result = crate::build_embed(&request, &Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        fs::read_to_string(request.out.join("index.js")).unwrap()
    };
    let lone = include_str!("../tests/counter-head.contract");
    assert_eq!(embed(lone), embed(&lone.replace("Count ${count}", "Count")));
    assert!(!embed(include_str!("../tests/standalone-head.contract")).contains("documentHead"));
}

#[test]
fn shared_link_names_a_published_image_at_the_site_origin() {
    let source = r#"component App:
  view:
    head title="Home" image="assets/red.png?size=2#top"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    fs::create_dir(request.app.join("assets")).unwrap();
    fs::write(request.app.join("assets/red.png"), "red").unwrap();
    let missing = crate::build_unmeasured(&request);
    assert_eq!(missing.exit_code, 1);
    assert!(missing.findings[0].message.contains("app.origin"));
    assert!(!request.out.exists());
    fs::write(request.app.join("app.json"), r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test","origin":"https://example.com/"}}"#).unwrap();
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let html = fs::read_to_string(request.out.join("index.html")).unwrap();
    let (_, tag) = html
        .split_once(r#"property="og:image" content="https://example.com/"#)
        .unwrap();
    let (path, _) = tag.split_once("?size=2#top\"").unwrap();
    assert_eq!(fs::read(request.out.join(path)).unwrap(), b"red");
    assert!(!request.out.join("assets/red.png").exists());
}

#[test]
fn local_previews_need_an_origin_on_every_branch() {
    let routed = |image: &str| {
        format!(
            r#"routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state k = "red"
  action swap:
    k = "blue"
  view:
    column:
      if top(nav).name == "home":
        text "Home"
      else:
        head image={image}
      button "Swap" press=swap
"#
        )
    };
    let refused = [
        "\"assets/red.png\"",
        "(k == \"red\" ? \"https://example.com/a.png\" : \"./assets/red.png\")",
        "(k == \"red\" ? \"https://example.com/a.png\" : `/assets/${k}.png`)",
        "`assets/${k}.png`",
    ];
    for image in refused {
        let source = routed(image);
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        fs::create_dir(request.app.join("assets")).unwrap();
        fs::write(request.app.join("assets/red.png"), "red").unwrap();
        for development in [false, true] {
            request.development = development;
            let built = crate::build_unmeasured(&request);
            assert_eq!(built.exit_code, 1, "{image}");
            let [finding] = &built.findings[..] else {
                panic!("{image}: {:?}", built.findings)
            };
            assert!(finding.message.contains("app.origin"), "{finding:?}");
            assert_eq!(finding.range.as_ref().unwrap().line, 13, "{image}");
            assert!(!request.out.exists());
        }
        let checked = crate::check_source(&request.app.join("app.contract"), &source);
        assert!(checked.iter().any(|d| d.message.contains("app.origin")));
    }
    let (_dir, request) = crate::regressions_tests::fixture(&routed(
        r#"(k == "assets/red.png" ? "https://example.com/a.png" : "/b.png")"#,
    ));
    let built = crate::build_unmeasured(&request);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
}

#[test]
fn a_local_preview_from_state_keeps_the_last_image_without_an_origin() {
    let source = r#"component App:
  state cover = "https://example.com/a.png"
  action edit(value: string):
    cover = value
  view:
    column:
      head image=cover
      input aria-label="Cover" input=edit value=cover
"#;
    let dir = publish_head(source, None);
    let html = fs::read_to_string(dir.path().join("site/index.html")).unwrap();
    let (_, update) = html.split_once("'data-head':true,").unwrap();
    let (update, _) = update.split_once("($image(").unwrap();
    let run = crate::tests::bun::run(&format!(
        r#"let last = {{content: 'https://example.com/a.png'}};
const document = {{head: {{querySelector: s => s === 'meta[property="og:image"]' ? last : null}}}};
const attrs = value => ({{{update}(value)}});
const is = (value, image) => {{
  const found = attrs(value);
  if (JSON.stringify(found) !== JSON.stringify(image === undefined ? {{}} : {{'data-head-image': image}})) throw Error(value + ' gives ' + JSON.stringify(found));
}};
is('https://example.com/b.png', 'https://example.com/b.png');
is('/b.png', '/b.png');
for (const local of ['assets/b.png', '/assets/b.png', './assets/b.png']) is(local, last.content);
last = null;
is('assets/b.png');"#
    ));
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn mounted_pages_ignore_a_local_preview_without_an_origin() {
    let source = r#"component App:
  state count = 0
  action change:
    count = count + 1
  view:
    column:
      head image="assets/red.png"
      if count > 1:
        text "Many"
      button press=change:
        text `${count}`
"#;
    publish_head(source, Some("embed"));
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let result = crate::build_embed(&request, &Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
}

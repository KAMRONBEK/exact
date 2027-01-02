use super::*;
use exact_op::Verdict;
use std::path::Path;

#[path = "../tests/support/bun.rs"]
pub(crate) mod bun;
#[path = "../tests/support/forms.rs"]
mod forms;
pub(crate) use forms::form;

#[path = "mode_census_tests.rs"]
mod mode_census_tests;

#[path = "swatch_tests.rs"]
mod swatch_tests;

struct Mono;
impl exact_engine_api::StyledPlatform for Mono {
    fn measure(&self, r: &exact_engine_api::Measurement<'_>) -> exact_engine_api::Metrics {
        let len: usize = r.runs.iter().map(|run| run.text.len()).sum();
        let size = r.runs[0].style.font_size;
        exact_engine_api::Metrics::new(len as f32 * size / 2., size, size * 0.8)
    }
}

pub(crate) fn host() -> exact_core_engine::HostInputs {
    exact_core_engine::HostInputs {
        viewport: exact_engine_api::DEFAULT_VIEWPORT,
        platform: Box::new(Mono),
        column: exact_kernel_style::style::metrics::column(),
    }
}

#[track_caller]
pub(crate) fn run_js(script: &str) -> Vec<u8> {
    let output = bun::run(script);
    assert!(
        output.status.success(),
        "Bun exited with {}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

pub(crate) fn copy_fixture(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let dest = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_fixture(&path, &dest);
        } else {
            std::fs::copy(path, dest).unwrap();
        }
    }
}

pub(crate) fn build_with_work(
    build: &Build,
    cold: ColdEntries,
    measure: Measure,
    work: census::PublicationWork,
) -> Envelope {
    let mut census = census::Census::default();
    census.publication_work = std::rc::Rc::new(work);
    build_for(
        build,
        None,
        cold,
        drawing::Transport::Worker,
        measure,
        &mut census,
    )
}

pub(crate) fn options(app: &Path, out: &Path) -> Build {
    Build {
        app: app.into(),
        out: out.into(),
        development: false,
        fragment: None,
    }
}

/// The published file that `pattern` names, where `*` stands for the digest of its contents.
pub(crate) fn addressed(out: &std::path::Path, pattern: &str) -> Option<std::path::PathBuf> {
    let (before, after) = pattern.split_once('*').unwrap();
    let (directory, stem) = before.rsplit_once('/').unwrap_or(("", before));
    let mut entries = std::fs::read_dir(out.join(directory)).ok()?;
    entries.find_map(|entry| {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let digest = name.strip_prefix(stem)?.get(..12)?;
        let path = out.join(format!("{before}{digest}{after}"));
        let bytes = std::fs::read(&path).ok()?;
        let whole = after.contains('/') || digest == crate::modules::digest([("", &*bytes)]);
        whole.then_some(path)
    })
}

#[track_caller]
pub(crate) fn publish(app: &Path, out: &Path) -> String {
    let result = build(&options(app, out));
    assert_eq!(result.exit_code, 0, "{app:?}: {:?}", result.findings);
    assert_eq!(
        result.verdict,
        Verdict::Pass,
        "{app:?}: {:?}",
        result.findings
    );
    std::fs::read_to_string(out.join("index.html")).unwrap()
}

pub(crate) fn app_index(name: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../apps")
        .join(name);
    publish(&app, &dir.path().join("site"))
}

pub(crate) fn build_app(
    manifest: &str,
    source: &str,
    development: bool,
) -> (tempfile::TempDir, Envelope) {
    let dir = tempfile::tempdir().unwrap();
    let mut request = options(dir.path(), &dir.path().join("out"));
    request.development = development;
    std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let result = build_unmeasured(&request);
    (dir, result)
}

fn hello() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello")
}

#[test]
fn source_to_document_and_provenance() {
    let temp = tempfile::tempdir().unwrap();
    let mut dev = options(&hello(), &temp.path().join("dev"));
    dev.development = true;
    let result = build(&dev);
    assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
    let release = options(&hello(), &temp.path().join("release"));
    let published = publish(&release.app, &release.out);
    assert_eq!(published.len(), 286, "{published}");
    for marker in [
        "<script",
        "worldExact",
        "data-exact-world",
        "mediaSync",
        "mediaDestroyAll",
        "$modHost",
        "exact-modules.",
        "exact-motion.",
        "keptPersist",
        "exact:kept:v1:",
    ] {
        assert!(!published.contains(marker), "Hello includes {marker}");
    }
    for asset in ["motion.*.wasm", "exact-motion.*.mjs", "exact-modules.*.mjs"] {
        assert!(
            addressed(&release.out, asset).is_none(),
            "Hello ships {asset}"
        );
    }
    assert!(!release.out.join("exact-pkg").exists());
    let bytes = std::fs::read(dev.out.join("index.html")).unwrap();
    assert_ne!(bytes, published.as_bytes());
    assert!(!release.out.join("provenance.json").exists());
    let html = String::from_utf8(bytes).unwrap();
    assert!(html.contains("Hello world</div>"), "{html}");
    assert!(html.contains("r.sessionHost="));
    eprintln!(
        "HELLO_SURFACE_BYTES={} development={} release={}",
        html.len() - published.len(),
        html.len(),
        published.len()
    );
    let source = std::fs::read_to_string(hello().join("app.contract")).unwrap();
    let range = why(&dev.out, "/#0").unwrap();
    assert_eq!(&source[range.start..range.end], "text \"Hello world\"");
    assert_eq!(range.file, "hello/app.contract");
    assert!(why(&release.out, "/#0").unwrap_err().contains("--dev"));
    assert_eq!(
        result.receipt.input["inputs_sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    assert_eq!(result.artifacts.len(), 3);
}

#[test]
fn icons_and_install_manifest_publish_with_or_without_an_empty_head() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let request = options(app, &app.join("site"));
    std::fs::copy(hello().join("app.contract"), app.join("app.contract")).unwrap();
    std::fs::create_dir(app.join("assets")).unwrap();
    let icon = br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;
    std::fs::write(app.join("assets/icon.svg"), icon).unwrap();
    let publish = |web: serde_json::Value| {
        let manifest = json!({
            "app": {"id": "dev.exact.test", "name": "Test"},
            "start_url": "/",
            "icons": [{"src": "assets/icon.svg"}],
            "host": {"web": web},
        });
        std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        prepare(&request).unwrap().files
    };
    let files = publish(json!({}));
    let empty = publish(json!({"head": []}));
    assert!(
        files == empty,
        "omitted head produced {:?}, empty head produced {:?}",
        files.keys(),
        empty.keys()
    );

    let html = std::str::from_utf8(&files["index.html"]).unwrap();
    let href = |rel: &str| {
        let prefix = format!(r#"rel="{rel}" href="/"#);
        let (_, url) = html.split_once(&prefix).unwrap();
        url.split_once('"').unwrap().0
    };
    assert_eq!(files[href("icon")], icon);
    let install: serde_json::Value = serde_json::from_slice(&files[href("manifest")]).unwrap();
    assert_eq!(install["icons"][0]["src"], format!("/{}", href("icon")));

    // The start of a PNG, as an interrupted copy leaves it.
    std::fs::write(app.join("assets/icon.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let manifest = json!({
        "app": {"id": "dev.exact.test", "name": "Test"},
        "icons": [{"src": "assets/icon.png"}],
    });
    std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let Err(refused) = prepare(&request) else {
        panic!("published a damaged icon");
    };
    let message = &refused[0].message;
    assert!(
        message.contains("\"assets/icon.png\" cannot be decoded"),
        "{message}"
    );
}

#[test]
fn handler_refusal_names_command_range_and_fix_and_preserves_output() {
    let temp = tempfile::tempdir().unwrap();
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/active");
    let request = options(&app, &temp.path().join("site"));
    let result = build(&request);
    assert_eq!(result.verdict, Verdict::Findings);
    let d = &result.findings[0];
    assert_eq!(d.id, "web.static-required", "{d:?}");
    assert!(d.message.contains("Command hideWindow"), "{d:?}");
    assert_eq!(d.actual.as_deref(), Some("handler:0"));
    let range = d.range.as_ref().unwrap();
    assert!(range.file.ends_with("active.contract"));
    let imported = std::fs::read_to_string(app.join("active.contract")).unwrap();
    assert_eq!(&imported[range.start..range.end], "hideWindow");
    assert!(!d.fixes.is_empty());
    assert!(!request.out.exists());
    let repaired = temp.path().join("app");
    std::fs::create_dir(&repaired).unwrap();
    std::fs::copy(app.join("app.json"), repaired.join("app.json")).unwrap();
    std::fs::copy(app.join("repaired.contract"), repaired.join("app.contract")).unwrap();
    assert_eq!(
        build(&options(&repaired, &request.out)).verdict,
        Verdict::Pass
    );
    std::fs::copy(app.join("app.contract"), repaired.join("app.contract")).unwrap();
    std::fs::write(
        repaired.join("active.contract"),
        "component Active\n  view\n    text missing\n",
    )
    .unwrap();
    let invalid = build(&options(&repaired, &temp.path().join("invalid")));
    assert_eq!(invalid.verdict, Verdict::Findings);
    assert_eq!(
        invalid.findings[0].range.as_ref().unwrap().file,
        "active.contract"
    );
}

#[test]
fn authored_css_stays_css_and_markup_is_escaped() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"<Title>","lang":"fr","app":{"id":"dev.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    std::fs::write(app.join("app.contract"), "component App\n  view\n    column width=\"50%\" padding=12\n      text \"<script> & hello\" font-size=\"2rem\"\n").unwrap();
    let request = options(&app, &temp.path().join("out"));
    let result = build(&request);
    assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    for expected in [
        "width:50%;",
        "padding:12px;",
        "font-size:2rem;",
        "&lt;script&gt; &amp; hello",
        "lang=\"fr\"",
        "&lt;Title&gt;",
    ] {
        assert!(html.contains(expected), "{expected}: {html}");
    }
}

#[test]
fn refusal_precedes_existing_output_and_invalid_mount_changes() {
    let temp = tempfile::tempdir().unwrap();
    let mut request = options(&hello(), &temp.path().join("out"));
    std::fs::create_dir(&request.out).unwrap();
    std::fs::write(request.out.join("keep"), "kept").unwrap();
    assert_eq!(build(&request).verdict, Verdict::Environment);
    request.fragment = Some("x){}body{display:none}".into());
    assert_eq!(build(&request).verdict, Verdict::Usage);
    assert_eq!(
        std::fs::read_to_string(request.out.join("keep")).unwrap(),
        "kept"
    );
}

#[test]
fn a_fragment_looks_for_the_focus_in_its_own_tree() {
    let rows =
        "for k in (n > 0 ? [\"b\", \"a\"] : [\"a\", \"b\"]) key=k:\n        input aria-label=k";
    let words = "text (n > 0 ? \"document.activeElement\" : \"\")";
    for (body, asks) in [(rows, true), (words, false)] {
        let source = format!(
            "component App:\n  state n = 0\n  action step:\n    n = n + 1\n  view:\n    column:\n      button \"Step\" press=step\n      {body}\n"
        );
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        (request.development, request.fragment) = (false, Some("mount".into()));
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.contains("function focusHere("), asks, "{body}");
        assert_eq!(html.contains("\"document.activeElement\""), !asks, "{body}");
    }
}

#[test]
fn shared_components_on_a_static_page_ship_no_script() {
    let source = r#"component App:
  view:
    main:
      Badge(label="First", open=false)
      section:
        Badge(label="Second", open=true)
component Badge(label: string, open: bool):
  view:
    text label aria-hidden=!open aria-expanded=open aria-pressed=open
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let html = publish(&request.app, &request.out);
    for (label, open) in [("First", false), ("Second", true)] {
        let (before, _) = html.split_once(&format!(">{label}</div>")).unwrap();
        let (_, tag) = before.rsplit_once('<').unwrap();
        for (name, value) in [("hidden", !open), ("expanded", open), ("pressed", open)] {
            let attr = format!(r#"aria-{name}="{value}""#);
            assert!(tag.contains(&attr), "{label} needs {attr} in <{tag}>");
            assert_eq!(html.matches(&attr).count(), 1, "{attr}");
        }
    }
    assert!(!html.contains("<script"));
}

#[test]
fn literal_static_routes_have_their_own_documents() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::copy(hello().join("app.json"), app.join("app.json")).unwrap();
    std::fs::write(app.join("app.contract"), "routes nav\n  tab home \"/\" render=build\n  tab about \"/about\" render=build\n  notfound render=build\ncomponent App\n  view\n    text \"Hello world\"\n").unwrap();
    let request = options(&app, &temp.path().join("site"));
    let result = build(&request);
    assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
    assert_eq!(
        std::fs::read(request.out.join("index.html")).unwrap(),
        std::fs::read(request.out.join("about/index.html")).unwrap()
    );
    assert!(request.out.join("404.html").is_file());
}

#[path = "../tests/support/standalone-actions.rs"]
mod standalone_actions;

#[path = "../tests/support/standalone-values.rs"]
mod standalone_values;

#[test]
fn an_app_name_titles_a_package_free_publication() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::copy(hello().join("app.contract"), app.join("app.contract")).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.hello","name":"Nested title"}}"#,
    )
    .unwrap();
    for (mode, development) in [("release", false), ("development", true)] {
        let out = app.join(mode);
        let mut request = options(app, &out);
        request.development = development;
        let result = build(&request);
        assert_eq!(result.verdict, Verdict::Pass, "{:?}", result.findings);
        assert!(std::fs::read_to_string(out.join("index.html"))
            .unwrap()
            .contains("<title>Nested title</title>"));
    }
}

#[test]
fn counter_closure_ratchet() {
    use std::io::Write;
    let temp = tempfile::tempdir().unwrap();
    let app = recorded::root().join("apps/web-fixture/counter");
    let site = temp.path().join("site");
    let result = build(&options(&app, &site));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    recorded::assert_script_free(&std::fs::read(site.join("index.html")).unwrap());
    let html = std::fs::read_to_string(site.join("counter/index.html")).unwrap();
    assert_eq!(html.matches("<script>").count(), 2);
    let script = recorded::inline_scripts(&html);
    let limits = &recorded::ratchets()["counter"];
    for (raw, brotli, source, bound) in [
        ("raw", "brotli", &html, 3072),
        ("script", "script_brotli", &script, 1024),
    ] {
        let mut compressed = Vec::new();
        brotli::CompressorWriter::new(&mut compressed, 4096, 11, 22)
            .write_all(source.as_bytes())
            .unwrap();
        for (key, count) in [(raw, source.len()), (brotli, compressed.len())] {
            let limit = limits[key].as_integer().unwrap() as usize;
            println!("counter.{key} = {count}");
            assert!(count <= limit, "counter.{key} = {count} exceeds {limit}");
        }
        assert!(compressed.len() < bound);
    }
}

#[test]
fn read_only_bindings_omit_unused_transaction_helpers() {
    let temp = tempfile::tempdir().unwrap();
    let app = recorded::root().join("apps/web-fixture/state-inputs");
    let site = temp.path().join("site");
    let result = build_unmeasured(&options(&app, &site));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(site.join("index.html")).unwrap();
    assert!(html.contains("function deliver(") && html.contains("function derived("));
    let dead = ["function region(", "function schedule(", "const equal="]
        .into_iter()
        .filter(|helper| html.contains(helper))
        .collect::<Vec<_>>();
    assert!(dead.is_empty(), "unused helpers {dead:?}");
}

#[test]
fn seeded_web_head_refusals_name_the_entry_and_remedy() {
    let check = |web: serde_json::Value, field: &str| {
        let manifest = json!({"app":{"id":"dev.example.test","name":"Test"},"host":{"web":web}});
        let (_, result) = build_app(
            &manifest.to_string(),
            "component App:\n  view:\n    text \"Home\"\n",
            false,
        );
        assert!(
            result
                .findings
                .iter()
                .any(|d| d.message.contains("host.web.") && d.message.contains(field)),
            "{web}: {:?}",
            result.findings
        );
    };
    for (entry, field) in [
        (json!({"meta":{"charset":"utf-8"}}), "web build"),
        (json!({"meta":{"NAME":" ViewPort "}}), "web build"),
        (json!({"meta":{"name":"Description"}}), "head.description"),
        (json!({"meta":{"name":"robots"}}), "head.robots"),
        (json!({"meta":{"property":"OG:image"}}), "head.image"),
        (json!({"meta":{"name":"twitter:title"}}), "head.title"),
        (json!({"meta":{"name":"theme-color"}}), "theme_color"),
        (
            json!({"meta":{"name":"color-scheme"}}),
            "userInterfaceStyle",
        ),
        (json!({"meta":{"name":"exact-native"}}), "web build"),
        (json!({"meta":{"http-equiv":"refresh"}}), "narrow"),
        (json!({"link":{"REL":"shortcut ICON"}}), "icons"),
        (json!({"link":{"rel":"manifest"}}), "start_url"),
        (json!({"link":{"rel":"canonical"}}), "head.canonical"),
        (json!({"script":{"text":"<!--"}}), "text"),
        (json!({"script":{"text":"</SCRIPT>"}}), "text"),
        (json!({"style":{"text":"</style>"}}), "text"),
        (json!({"meta":{"name":"foo","NAME":"bar"}}), "name"),
    ] {
        check(json!({"head":[entry]}), field);
    }
    check(
        json!({"head":[{"script":{"type":"module","text":"x"}},{"script":{"type":"importmap","text":{}}}]}),
        "before",
    );
    for web in [
        json!({"csp":false}),
        json!({"cspReportOnly":{}}),
        json!({"csp":{"connect-src":"'self'"}}),
        json!({"csp":{"img-src":["https://*.example.com"]}}),
        json!({"csp":{"img-src":["https://abc.example/path"]}}),
        json!({"csp":{"connect-src":["https://a,b"]}}),
    ] {
        check(web, "the web build takes a list of origins per directive");
    }
}

#[test]
fn web_head_manifest_rules_agree() {
    let bad = [
        json!({"head":[{"meta":{"name":"og:title"}}]}),
        json!({"head":[{"meta":{"property":"twitter:card"}}]}),
        json!({"head":[{"meta":{"name":"charset"}}]}),
        json!({"head":[{"script":{"src":"https://example.com/a.js","text":"x"}}]}),
        json!({"head":[{"script":{"type":"importmap","text":{"imports":{"regions/":"/other/"}}}}]}),
        json!({"head":[{"script":{"type":"importmap","text":r#"{"imports":{"regions/url":"/x"}}"#}}]}),
        json!({"head":[{"script":{"type":"importmap","text":{"scopes":{"/":{"regions/x":"/x"}}}}}]}),
        json!({"csp":{"connect-src":["https://example.com:"]}}),
        json!({"head":[{"script":{"type":"importmap","text":[]}}]}),
        json!({"head":[{"script":{"src":"relative.js"}}]}),
        json!({"csp":{"unknown-src":[]}}),
        json!({"csp":{"style-src":["https://example.com"]}}),
    ];
    let good = [
        json!({"head":[{"script":{"type":"importmap","text":{"imports":{"lib":"/lib.js"}}}}]}),
        json!({"csp":{"connect-src":["wss://example.com:443"],"img-src":["https://example.com"]}}),
    ];
    let cases: Vec<_> = bad.iter().chain(&good).collect();
    let results = run_js(&format!(
        r#"
        import {{webHeadProblems, webCspProblems}} from '../tools/browser/web-head.mjs';
        console.log(JSON.stringify({}.map(web => {{
            const m = {{host:{{web}}}};
            return !webHeadProblems(m).length && !webCspProblems(m).length;
        }})));
    "#,
        json!(cases)
    ));
    let script: Vec<bool> = serde_json::from_slice(&results).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let check_web = |web: &serde_json::Value| {
        let m = json!({"app":{"id":"dev.example.test","name":"Test"},"host":{"web":web}});
        std::fs::write(app.join("app.json"), m.to_string()).unwrap();
        check(&options(app, &app.join("out")))
    };
    let source = app.join("app.contract");
    std::fs::write(&source, "component App:\n  view:\n    text \"Home\"\n").unwrap();
    for (i, web) in cases.into_iter().enumerate() {
        let findings = check_web(web);
        assert_eq!(
            (script[i], findings.is_empty()),
            (i >= bad.len(), i >= bad.len()),
            "{web}: {findings:?}"
        );
        if web.pointer("/head/0/script/type") == Some(&json!("importmap")) && i < bad.len() {
            assert!(findings[0].message.contains("host.web.head[0]"));
        }
    }
    std::fs::write(
        &source,
        "component App:\n  view:\n    remote-surface:\n      text \"Waiting\"\n",
    )
    .unwrap();
    std::fs::create_dir(app.join("assets")).unwrap();
    std::fs::write(app.join("assets/setup.js"), "").unwrap();
    for web in [
        json!({"head":[{"style":{"text":"body{}"}}]}),
        json!({"head":[{"link":{"rel":"stylesheet","href":"https://example.com/site.css"}}]}),
        json!({"head":[{"script":{"type":"application/ld+json","text":{}}}]}),
        json!({"head":[{"script":{"type":"application/ld+json","src":"assets/setup.js"}}]}),
        json!({"head":[{"script":{"text":"start()"}}]}),
        json!({"head":[{"script":{"src":"https://example.com/a.js"}}]}),
        json!({"head":[{"script":{"type":"importmap","text":{"imports":{"lib":"/lib.js"}}}}]}),
        json!({"csp":{}}),
    ] {
        assert!(
            check_web(&web).iter().any(|d| {
                d.message.contains("server-driven")
                    && d.message.contains("Remove")
                    && d.fixes[0].title.contains("scripts from assets/ files")
            }),
            "{web}"
        );
    }
    let head = json!([{"meta":{"name":"verification"}}, {"script":{"src":"assets/setup.js"}}]);
    assert!(check_web(&json!({"head":head})).is_empty());
}
